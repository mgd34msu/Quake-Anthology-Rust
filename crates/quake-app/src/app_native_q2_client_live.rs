// NEEDS-LIB-REGISTRATION: pub mod app_native_q2_client_live; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Native Q2 client presentation live layer.
//! Port of `NativeQ2ClientPresentation` in
//! `src/app/bootstrap/native-q2-client.ts`: client presentation
//! state decoded from the source host's recipient-filtered guest
//! messages — configstrings, inventory, layout, fog target, and
//! the pending presentation-event ring.
//!
//! Existing seams are reused, not re-declared: the
//! `quake_network::q2_server_messages::Q2ServerMessageReader`
//! record decode, [`crate::net_q2_client::q2_application_layout`]
//! dialect offsets,
//! [`crate::net_q2_client::translate_q2_service_records`] /
//! [`crate::net_q2_client::q2_service_print`] service translation
//! over [`crate::net_q2_client::Q2ServicePresentationHost`], the
//! `quake_content::q2_fog` create/wire-merge fog kernels, the
//! foundation `EventRing`, and the scores kernels
//! ([`crate::scores::NATIVE_Q2_RING`],
//! [`crate::scores::NATIVE_Q2_SEQ_INIT`],
//! [`crate::scores::Q2_INVENTORY_SLOTS`],
//! [`crate::scores::q2_protocol`]).
//!
//! Divergences: the world (`Q2NativeWorld` union in TS) is the
//! [`NativeQ2ClientWorld`] seam with an associated player-state
//! type (classic and rerelease states differ in TS too) and a
//! staged entity pose (the service layer reads only
//! origin/angles). Emitted events keep the net seam's staged
//! [`Q2ServicePresentationEvent`] payload shape (the TS full
//! `SimulationPresentationEvent` envelopes carry the same
//! sequence/content/seconds the host counters consume here), and
//! their `i32` actor fields carry `ActorId::slot()` per that seam;
//! the full [`ActorId`] stays on the presentation itself.
//! Configstrings use `BTreeMap` like the rest of the Q2 net layer
//! (TS `Map` insertion order is not retained).

use std::cell::RefCell;
use std::collections::BTreeMap;

use quake_content::q2_fog::{
    create_q2_fog, q2_fog_from_wire, Q2FogState as ContentQ2FogState,
    SvcFogData as ContentSvcFogData,
};
use quake_contracts::identity::ActorId;
use quake_contracts::protocol::Q2ProtocolIdentity;
use quake_foundation::{EventCursor, EventRing};
use quake_network::q2_channel::{Q2ChannelProtocol, Q2ChannelProtocolKind};
use quake_network::q2_server_messages::{
    Q2ServerMessageOptions, Q2ServerMessageReader, Q2ServerRecord, SvcFogData,
};

use crate::net_q2_client::{
    q2_application_layout, q2_service_print, translate_q2_service_records, Q2ApplicationLayout,
    Q2FogState as NetQ2FogState, Q2ServiceEdition, Q2ServicePresentationEvent,
    Q2ServicePresentationHost,
};
use crate::scores;
use crate::sim_guest_services::ClassicGuestMessage;

/// Constructor admission error (`Native client presentation
/// requires its admitted source player`).
pub const NATIVE_Q2_ADMISSION_MESSAGE: &str =
    "Native client presentation requires its admitted source player";

/// Edition name (`"classic" | "rerelease"`), for the scores
/// protocol kernel and diagnostics.
pub fn native_q2_edition_name(edition: Q2ServiceEdition) -> &'static str {
    match edition {
        Q2ServiceEdition::Classic => "classic",
        Q2ServiceEdition::Rerelease => "rerelease",
    }
}

/// Wire identity by edition (constructor in TS): game imports
/// produce multicast FLOAT records independently of the selected
/// client wire protocol, so the edition alone picks rerelease
/// 1038 vs classic 34.
pub fn native_q2_protocol_identity(edition: Q2ServiceEdition) -> Q2ProtocolIdentity {
    let version = scores::q2_protocol(native_q2_edition_name(edition)) as i32;
    match edition {
        Q2ServiceEdition::Rerelease => Q2ProtocolIdentity::Q2Rerelease { version },
        Q2ServiceEdition::Classic => Q2ProtocolIdentity::Q2Classic { version },
    }
}

/// Channel protocol matching [`native_q2_protocol_identity`], for
/// the reader and layout seams.
pub fn native_q2_channel_protocol(edition: Q2ServiceEdition) -> Q2ChannelProtocol {
    let version = scores::q2_protocol(native_q2_edition_name(edition)) as u16;
    let kind = match edition {
        Q2ServiceEdition::Rerelease => Q2ChannelProtocolKind::Rerelease,
        Q2ServiceEdition::Classic => Q2ChannelProtocolKind::Classic,
    };
    Q2ChannelProtocol { kind, version }
}

/// Net-seam actor handle for an identity (staged `i32` shape).
pub fn native_q2_actor_handle(actor: &ActorId) -> i32 {
    actor.slot() as i32
}

/// Entity pose read by the service layer (`entityState` origin /
/// angles projection).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeQ2EntityPose {
    pub origin: [f64; 3],
    pub angles: [f64; 3],
}

/// Native world seam (`Q2NativeWorld` in TS: the classic or
/// rerelease guest world). Player state keeps its edition type
/// through the associated type.
pub trait NativeQ2ClientWorld {
    /// Edition player state (`Q2PlayerState` /
    /// `Q2RereleasePlayerState`).
    type PlayerState;

    /// World edition (`world.edition`).
    fn edition(&self) -> Q2ServiceEdition;
    /// Admitted actor at `slot` (`world.actor`).
    fn actor(&self, slot: i32) -> Option<ActorId>;
    /// Whether the entity at `slot` is active
    /// (`world.entityInfo(slot).active`).
    fn entity_active(&self, slot: i32) -> bool;
    /// Entity pose at `slot` (`world.entityState` projection).
    fn entity_pose(&self, slot: i32) -> NativeQ2EntityPose;
    /// Player state at `slot` (`world.playerState`).
    fn player_state(&self, slot: i32) -> Self::PlayerState;
    /// Current configstrings (`world.configstrings()`).
    fn configstrings(&self) -> Vec<(i32, String)>;
}

/// Network wire fog as the content fog kernel's wire shape.
fn content_fog_wire(value: &SvcFogData) -> ContentSvcFogData {
    ContentSvcFogData {
        bits: value.bits,
        density: f64::from(value.density),
        skyfactor: value.skyfactor,
        red: value.red,
        green: value.green,
        blue: value.blue,
        time: i64::from(value.time),
        hf_falloff: f64::from(value.hf_falloff),
        hf_density: f64::from(value.hf_density),
        hf_start_r: value.hf_start_r,
        hf_start_g: value.hf_start_g,
        hf_start_b: value.hf_start_b,
        hf_start_dist: i64::from(value.hf_start_dist),
        hf_end_r: value.hf_end_r,
        hf_end_g: value.hf_end_g,
        hf_end_b: value.hf_end_b,
        hf_end_dist: i64::from(value.hf_end_dist),
    }
}

/// Merged fog target in the net seam's wire units (bits/time stay
/// the wire record's, as the net translation reads the transition
/// from them; colors return to bytes with rounding, the inverse
/// of the wire merge's `/ 255`).
fn net_fog_from_target(target: &ContentQ2FogState, value: &SvcFogData) -> NetQ2FogState {
    let byte = |fraction: f32| (fraction * 255.0).round() as i32;
    NetQ2FogState {
        bits: value.bits,
        density: target.density,
        skyfactor: byte(target.sky_factor),
        red: byte(target.color[0]),
        green: byte(target.color[1]),
        blue: byte(target.color[2]),
        time: value.time,
        hf_falloff: target.height_falloff,
        hf_density: target.height_density,
        hf_start_r: byte(target.height_start_color[0]),
        hf_start_g: byte(target.height_start_color[1]),
        hf_start_b: byte(target.height_start_color[2]),
        hf_start_dist: target.height_start_distance as i32,
        hf_end_r: byte(target.height_end_color[0]),
        hf_end_g: byte(target.height_end_color[1]),
        hf_end_b: byte(target.height_end_color[2]),
        hf_end_dist: target.height_end_distance as i32,
    }
}

/// `NativeQ2ClientPresentation`: presentation state for one
/// admitted native player, decoded from guest messages.
pub struct NativeQ2ClientPresentation<W: NativeQ2ClientWorld> {
    world: W,
    source_slot: i32,
    actor: ActorId,
    content: String,
    protocol: Q2ProtocolIdentity,
    source_layout: Q2ApplicationLayout,
    reader: Q2ServerMessageReader,
    configs: BTreeMap<i32, String>,
    pending: EventRing<Q2ServicePresentationEvent>,
    pending_cursor: EventCursor,
    sequence: u64,
    counts: Vec<i32>,
    layout_text: String,
    fog_target: RefCell<ContentQ2FogState>,
}

impl<W: NativeQ2ClientWorld> NativeQ2ClientPresentation<W> {
    /// Construct for the admitted source player: the world's
    /// actor at `source_slot` must be `actor`, configstrings are
    /// copied from the world, and the reader/layout follow the
    /// world edition's protocol.
    pub fn new(
        world: W,
        source_slot: i32,
        actor: ActorId,
        content: String,
    ) -> Result<Self, String> {
        if world.actor(source_slot).as_ref().map(|found| found.equals(&actor)) != Some(true) {
            return Err(NATIVE_Q2_ADMISSION_MESSAGE.to_string());
        }
        let configs: BTreeMap<i32, String> = world.configstrings().into_iter().collect();
        let edition = world.edition();
        let protocol = native_q2_protocol_identity(edition);
        let channel = native_q2_channel_protocol(edition);
        let source_layout = q2_application_layout(channel.kind);
        let reader = Q2ServerMessageReader::new(
            channel,
            Q2ServerMessageOptions::new(
                source_layout.max_config_strings,
                scores::Q2_INVENTORY_SLOTS as i32,
            )?,
        );
        let mut pending = EventRing::new(scores::NATIVE_Q2_RING);
        let pending_cursor = pending.open_cursor(false);
        Ok(Self {
            world,
            source_slot,
            actor,
            content,
            protocol,
            source_layout,
            reader,
            configs,
            pending,
            pending_cursor,
            sequence: scores::NATIVE_Q2_SEQ_INIT as u64,
            counts: Vec::new(),
            layout_text: String::new(),
            fog_target: RefCell::new(create_q2_fog()),
        })
    }

    /// Borrow the native world (`world` in TS).
    pub fn world(&self) -> &W {
        &self.world
    }

    /// Admitted source slot (`sourceSlot` in TS).
    pub fn source_slot(&self) -> i32 {
        self.source_slot
    }

    /// Admitted source player (`actor` in TS).
    pub fn actor(&self) -> &ActorId {
        &self.actor
    }

    /// Content identity (`content` in TS).
    pub fn content(&self) -> &str {
        &self.content
    }

    /// Edition wire identity selected at construction.
    pub fn protocol(&self) -> Q2ProtocolIdentity {
        self.protocol
    }

    /// Configstring dialect layout for the edition protocol.
    pub fn source_layout(&self) -> Q2ApplicationLayout {
        self.source_layout
    }

    /// Current configstrings (`configstrings` getter).
    pub fn configstrings(&self) -> &BTreeMap<i32, String> {
        &self.configs
    }

    /// Current inventory counts (`inventory` getter).
    pub fn inventory(&self) -> &[i32] {
        &self.counts
    }

    /// Current layout text (`layout` getter).
    pub fn layout(&self) -> &str {
        &self.layout_text
    }

    /// Live player state from the world (`playerState` getter).
    pub fn player_state(&self) -> W::PlayerState {
        self.world.player_state(self.source_slot)
    }

    /// Merged fog target (`fogTarget`, retained across wire
    /// updates that flag only some components).
    pub fn fog_target(&self) -> ContentQ2FogState {
        self.fog_target.borrow().clone()
    }

    /// Decode and translate guest messages (`receive` in TS):
    /// service records update this presentation and emit pending
    /// events; records the service layer does not consume are
    /// returned in order.
    pub fn receive(
        &mut self,
        messages: &[ClassicGuestMessage],
        seconds: f64,
    ) -> Result<Vec<Q2ServerRecord>, String> {
        let mut remaining: Vec<Q2ServerRecord> = Vec::new();
        for message in messages {
            let records = self.reader.read(&message.bytes)?;
            remaining.extend(translate_q2_service_records(
                &records,
                &mut self.presentation_host(seconds),
            )?);
        }
        Ok(remaining)
    }

    /// Service print for this player (`print` in TS).
    pub fn print(&mut self, level: i32, text: &str, seconds: f64) {
        q2_service_print(&mut self.presentation_host(seconds), level, text);
    }

    /// Drain pending presentation events (`takeEvents` in TS:
    /// take through the owned cursor, then retire).
    pub fn take_events(&mut self) -> Vec<Q2ServicePresentationEvent> {
        let taken = self.pending.take(&mut self.pending_cursor);
        self.pending.retire();
        taken
    }

    /// Service host bound to this presentation at `seconds`
    /// (`presentationHost` in TS).
    fn presentation_host(&mut self, seconds: f64) -> NativeQ2PresentationHost<'_, W> {
        NativeQ2PresentationHost {
            world: &self.world,
            actor: &self.actor,
            source_slot: self.source_slot,
            content: &self.content,
            seconds,
            layout: self.source_layout,
            sequence: &mut self.sequence,
            configs: &mut self.configs,
            counts: &mut self.counts,
            layout_text: &mut self.layout_text,
            pending: &mut self.pending,
            fog_target: &self.fog_target,
        }
    }
}

/// Service-presentation host over one
/// [`NativeQ2ClientPresentation`] (`presentationHost` return in
/// TS). The fog target sits behind a `RefCell` because the net
/// seam's `fog` takes `&self` while the TS closure mutates
/// `fogTarget`.
struct NativeQ2PresentationHost<'a, W: NativeQ2ClientWorld> {
    world: &'a W,
    actor: &'a ActorId,
    source_slot: i32,
    content: &'a str,
    seconds: f64,
    layout: Q2ApplicationLayout,
    sequence: &'a mut u64,
    configs: &'a mut BTreeMap<i32, String>,
    counts: &'a mut Vec<i32>,
    layout_text: &'a mut String,
    pending: &'a mut EventRing<Q2ServicePresentationEvent>,
    fog_target: &'a RefCell<ContentQ2FogState>,
}

impl<W: NativeQ2ClientWorld> Q2ServicePresentationHost for NativeQ2PresentationHost<'_, W> {
    fn edition(&self) -> Q2ServiceEdition {
        self.world.edition()
    }

    fn content(&self) -> String {
        self.content.to_string()
    }

    fn seconds(&self) -> f64 {
        self.seconds
    }

    fn next_sequence(&mut self) -> u64 {
        let sequence = *self.sequence;
        *self.sequence += 1;
        sequence
    }

    fn player(&self) -> Option<(i32, i32)> {
        Some((native_q2_actor_handle(self.actor), self.source_slot))
    }

    fn actor(&self, source_entity: i32) -> Option<i32> {
        self.world.actor(source_entity).as_ref().map(native_q2_actor_handle)
    }

    fn entity(&self, source_entity: i32) -> Option<([f64; 3], [f64; 3])> {
        if !self.world.entity_active(source_entity) {
            return None;
        }
        let pose = self.world.entity_pose(source_entity);
        Some((pose.origin, pose.angles))
    }

    fn sound_config_offset(&self) -> i32 {
        self.layout.sounds
    }

    fn image_config_offset(&self) -> i32 {
        self.layout.images
    }

    fn player_skin_config_offset(&self) -> i32 {
        self.layout.player_skins
    }

    fn fog(&self, value: &SvcFogData) -> NetQ2FogState {
        let mut target = self.fog_target.borrow_mut();
        *target = q2_fog_from_wire(&target, &content_fog_wire(value));
        net_fog_from_target(&target, value)
    }

    fn config_string(&self, index: i32) -> Option<String> {
        self.configs.get(&index).cloned()
    }

    fn set_config_string(&mut self, index: i32, value: &str) {
        self.configs.insert(index, value.to_string());
    }

    fn set_inventory(&mut self, counts: &[i32]) {
        *self.counts = counts.to_vec();
    }

    fn set_layout(&mut self, text: &str) {
        *self.layout_text = text.to_string();
    }

    fn emit(&mut self, event: Q2ServicePresentationEvent) {
        self.pending.admit(event);
    }
}

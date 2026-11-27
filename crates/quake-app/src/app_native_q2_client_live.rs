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
//! Also ported here, from the sole TS consumer in
//! `src/app/bootstrap/application.ts`: the `NativeQ2SeatClient`
//! record and `prepareNativeQ2Seat` admission (with its HUD
//! descriptor `frame()`), the per-frame remaining-record local
//! service dispatch over [`NativeQ2ClientPresentation::receive`]
//! results, the source-message fallback feeding it, and the
//! userinfo republish when seat cvars change.
//!
//! Divergences: the world (`Q2NativeWorld` union in TS) is the
//! [`NativeQ2ClientWorld`] seam with an associated player-state
//! type (classic and rerelease states differ in TS too) and a
//! staged entity pose (the service layer reads only
//! origin/angles). Pending events carry the TS
//! `SimulationPresentationEvent` envelope facts this layer owns
//! (kind, sequence, content, seconds, source-entity) in
//! [`NativeQ2PresentationEvent`], stamped at `emit` from the
//! host's last issued sequence; the payload keeps the net seam's
//! staged [`Q2ServicePresentationEvent`] shape, whose `i32` actor
//! fields carry `ActorId::slot()` per that seam and whose
//! sound/muzzleflash variants dropped the wire entity number
//! (their source-entity stays absent here), and the full
//! [`ActorId`] stays on the presentation itself. Configstrings
//! use `BTreeMap` like the rest of the Q2 net layer (TS `Map`
//! insertion order is not retained). The TS seat preparation and
//! localized-print paths are `async`; this layer is synchronous,
//! effects creation/preload and message localization stay behind
//! seams, and the `AggregateError` cleanup failure collapses to
//! one `String` like the rest of the app layer.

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
    Q2ServerEvent, Q2ServerMessageOptions, Q2ServerMessageReader, Q2ServerRecord, SvcFogData,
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

/// Seat preparation admission error (`Native local player has no
/// userinfo registry` in `prepareNativeQ2Seat`).
pub const NATIVE_Q2_NO_USERINFO_REGISTRY_MESSAGE: &str =
    "Native local player has no userinfo registry";

/// Seat effects cleanup failure message (`Native seat effects
/// preparation failed`, the TS `AggregateError` message).
pub const NATIVE_Q2_SEAT_EFFECTS_FAILED_MESSAGE: &str = "Native seat effects preparation failed";

/// Frame-loop guard error when the recording host no longer owns
/// the source messages (`Native Q2 presentation lost its source
/// message owner` in `application.ts`).
pub const NATIVE_Q2_LOST_SOURCE_OWNER_MESSAGE: &str =
    "Native Q2 presentation lost its source message owner";

/// Frame-loop guard error when a presented seat has no native
/// client (`Native Q2 presentation has no recipient state`).
pub const NATIVE_Q2_NO_RECIPIENT_STATE_MESSAGE: &str =
    "Native Q2 presentation has no recipient state";

/// Console text for a source-game disconnect record
/// (`Disconnected by the source game.\n`).
pub const NATIVE_Q2_DISCONNECTED_MESSAGE: &str = "Disconnected by the source game.\n";

/// Remaining-record dispatch error prefix (`Unsupported native
/// Q2 local service ${event.kind}`).
pub const NATIVE_Q2_UNSUPPORTED_SERVICE_PREFIX: &str = "Unsupported native Q2 local service ";

/// Script origin name for game-issued client commands (`q2-game`,
/// the `command-text` enqueue origin in `application.ts`).
pub const NATIVE_Q2_GAME_COMMAND_ORIGIN: &str = "q2-game";

/// Simulation client-event kind for a republished userinfo
/// (`notifyClientEvent("userinfo", actor)`).
pub const NATIVE_Q2_USERINFO_EVENT_KIND: &str = "userinfo";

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
    /// Republish the userinfo at `slot` (`world.userinfo`, the
    /// guest `ClientUserinfoChanged` leg).
    fn userinfo(&self, slot: i32, value: &str);
    /// Rerelease services server frame
    /// (`world.services.serverFrame`); only read for rerelease
    /// worlds, as in the TS descriptor ternary.
    fn server_frame(&self) -> i64;
    /// Rerelease frame cadence in milliseconds
    /// (`world.services.options.frameMilliseconds`); only read
    /// for rerelease worlds.
    fn frame_milliseconds(&self) -> f64;
}

/// Player-state stats projection (`playerState.stats`, the TS
/// `readonly number[]` stat array read by the HUD frame).
pub trait NativeQ2PlayerStats {
    /// Stat values in wire order.
    fn stats(&self) -> Vec<i32>;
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

/// Envelope kind of a staged service event (the TS
/// `SimulationPresentationEvent` discriminant each emit site in
/// `q2-service-presentation.ts` / `q2-rerelease-hud-events.ts`
/// stamps: `q2` / `q2-player` / `q2-weapon` / `q2-rerelease`).
pub fn native_q2_event_kind(event: &Q2ServicePresentationEvent) -> &'static str {
    match event {
        Q2ServicePresentationEvent::Userinfo { .. } => "q2-player",
        Q2ServicePresentationEvent::Print { .. } => "q2-player",
        Q2ServicePresentationEvent::Centerprint { .. } => "q2",
        Q2ServicePresentationEvent::Sound { .. } => "q2",
        Q2ServicePresentationEvent::MonsterMuzzleflash { .. } => "q2",
        Q2ServicePresentationEvent::Effect { .. } => "q2",
        Q2ServicePresentationEvent::Muzzleflash { .. } => "q2-weapon",
        Q2ServicePresentationEvent::Beam { .. } => "q2-weapon",
        Q2ServicePresentationEvent::Fog { .. } => "q2-rerelease",
        Q2ServicePresentationEvent::Achievement { .. } => "q2-rerelease",
        Q2ServicePresentationEvent::HelpPath { .. } => "q2-rerelease",
        Q2ServicePresentationEvent::Hud(_) => "q2-rerelease",
    }
}

/// Envelope source entity of a staged service event for the
/// player at `source_slot`, mirroring each TS emit site's
/// `sourceEntity`: the outer `None` is an absent field (the
/// achievement and rerelease-HUD stamps carry none), the inner
/// `None` is the explicit `null` of temporary-entity events.
/// Sound and muzzleflash events name the wire entity in TS, but
/// the staged payloads dropped that number, so theirs stays
/// absent here.
pub fn native_q2_event_source_entity(
    event: &Q2ServicePresentationEvent,
    source_slot: i32,
) -> Option<Option<i32>> {
    match event {
        Q2ServicePresentationEvent::Userinfo { slot, .. } => Some(Some(*slot + 1)),
        Q2ServicePresentationEvent::Print { .. } => Some(Some(source_slot)),
        Q2ServicePresentationEvent::Centerprint { .. } => Some(Some(source_slot)),
        Q2ServicePresentationEvent::Fog { .. } => Some(Some(source_slot)),
        Q2ServicePresentationEvent::HelpPath { .. } => Some(Some(source_slot)),
        Q2ServicePresentationEvent::Effect { .. } => Some(None),
        Q2ServicePresentationEvent::Beam { .. } => Some(None),
        Q2ServicePresentationEvent::Sound { .. } => None,
        Q2ServicePresentationEvent::MonsterMuzzleflash { .. } => None,
        Q2ServicePresentationEvent::Muzzleflash { .. } => None,
        Q2ServicePresentationEvent::Achievement { .. } => None,
        Q2ServicePresentationEvent::Hud(_) => None,
    }
}

/// One pending presentation event (`SimulationPresentationEvent`
/// as the service translation emits it): the envelope facts the
/// TS object literals stamp (`sequence`, `content`, `seconds`,
/// `sourceEntity`) over the staged payload. The envelope `kind`
/// is derived by [`NativeQ2PresentationEvent::kind`]; the
/// optional `owner` / `recipient` envelope fields are never set
/// by this translation in TS.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeQ2PresentationEvent {
    pub sequence: u64,
    pub content: String,
    pub seconds: f64,
    pub source_entity: Option<Option<i32>>,
    pub event: Q2ServicePresentationEvent,
}

impl NativeQ2PresentationEvent {
    /// Envelope kind (`kind` in TS).
    pub fn kind(&self) -> &'static str {
        native_q2_event_kind(&self.event)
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
    pending: EventRing<NativeQ2PresentationEvent>,
    pending_cursor: EventCursor,
    sequence: u64,
    issued_sequence: Option<u64>,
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
        if world
            .actor(source_slot)
            .as_ref()
            .map(|found| found.equals(&actor))
            != Some(true)
        {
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
            issued_sequence: None,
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
    /// returned in order. The TS parameter is the byte-carrying
    /// pick of the guest message (`Pick<ClassicGuestMessage,
    /// "bytes">[]`), so this reads only each message's bytes and
    /// delegates to [`Self::receive_bytes`].
    pub fn receive(
        &mut self,
        messages: &[ClassicGuestMessage],
        seconds: f64,
    ) -> Result<Vec<Q2ServerRecord>, String> {
        let slices: Vec<&[u8]> = messages
            .iter()
            .map(|message| message.bytes.as_slice())
            .collect();
        self.receive_bytes(&slices, seconds)
    }

    /// Byte-slice form of [`Self::receive`] for carriers other
    /// than [`ClassicGuestMessage`] (the rerelease guest message
    /// carries the same `bytes` field).
    pub fn receive_bytes(
        &mut self,
        messages: &[&[u8]],
        seconds: f64,
    ) -> Result<Vec<Q2ServerRecord>, String> {
        let mut remaining: Vec<Q2ServerRecord> = Vec::new();
        for &bytes in messages {
            let records = self.reader.read(bytes)?;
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
    pub fn take_events(&mut self) -> Vec<NativeQ2PresentationEvent> {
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
            issued_sequence: &mut self.issued_sequence,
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
    issued_sequence: &'a mut Option<u64>,
    configs: &'a mut BTreeMap<i32, String>,
    counts: &'a mut Vec<i32>,
    layout_text: &'a mut String,
    pending: &'a mut EventRing<NativeQ2PresentationEvent>,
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
        *self.issued_sequence = Some(sequence);
        sequence
    }

    fn player(&self) -> Option<(i32, i32)> {
        Some((native_q2_actor_handle(self.actor), self.source_slot))
    }

    fn actor(&self, source_entity: i32) -> Option<i32> {
        self.world
            .actor(source_entity)
            .as_ref()
            .map(native_q2_actor_handle)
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
        // Every TS emit site stamps `host.nextSequence()` inline;
        // the net seam issues that sequence just before `emit`,
        // so the envelope takes the last issued value (allocating
        // one if a seam path ever emits without issuing).
        let sequence = match self.issued_sequence.take() {
            Some(sequence) => sequence,
            None => {
                let sequence = *self.sequence;
                *self.sequence += 1;
                sequence
            }
        };
        let source_entity = native_q2_event_source_entity(&event, self.source_slot);
        self.pending.admit(NativeQ2PresentationEvent {
            sequence,
            content: self.content.to_string(),
            seconds: self.seconds,
            source_entity,
            event,
        });
    }
}

/// One native HUD frame (`NativeQ2HudFrame` in
/// `src/ui/hud/q2-native.ts`, as the seat descriptor's `frame()`
/// in `application.ts` builds it). The TS producer always sets
/// `frameTimeMilliseconds`, so it is not optional here; the
/// configstrings are a snapshot (the TS frame aliases the live
/// map).
pub struct NativeQ2HudFrame {
    pub protocol: Q2ProtocolIdentity,
    pub stats: Vec<i32>,
    pub configstrings: BTreeMap<i32, String>,
    pub layout: String,
    pub inventory: Vec<i32>,
    pub player_number: i32,
    pub server_frame: i64,
    pub time_milliseconds: f64,
    pub frame_time_milliseconds: f64,
}

impl<W: NativeQ2ClientWorld> NativeQ2ClientPresentation<W>
where
    W::PlayerState: NativeQ2PlayerStats,
{
    /// HUD frame for this player (the descriptor `frame()`
    /// closure in `prepareNativeQ2Seat`): the server frame is
    /// the rerelease services frame or, for classic worlds, the
    /// simulation snapshot frame (`classic_server_frame`); the
    /// frame time is the classic 100 ms or the rerelease
    /// services cadence. Only the selected branch reads the
    /// world, as in the TS ternaries.
    pub fn hud_frame(&self, classic_server_frame: i64, time_seconds: f64) -> NativeQ2HudFrame {
        let server_frame = match self.world.edition() {
            Q2ServiceEdition::Rerelease => self.world.server_frame(),
            Q2ServiceEdition::Classic => classic_server_frame,
        };
        let frame_time_milliseconds = match self.world.edition() {
            Q2ServiceEdition::Classic => 100.0,
            Q2ServiceEdition::Rerelease => self.world.frame_milliseconds(),
        };
        NativeQ2HudFrame {
            protocol: self.protocol,
            stats: self.player_state().stats(),
            configstrings: self.configs.clone(),
            layout: self.layout_text.clone(),
            inventory: self.counts.clone(),
            player_number: self.source_slot - 1,
            server_frame,
            time_milliseconds: time_seconds * 1000.0,
            frame_time_milliseconds,
        }
    }

    /// Seat HUD descriptor over this presentation (the
    /// `descriptor` field of `NativeQ2SeatClient`).
    pub fn descriptor(&self) -> NativeQ2SeatDescriptor<'_, W> {
        NativeQ2SeatDescriptor { client: self }
    }
}

/// Seat HUD descriptor (`NativeQ2SeatClient["descriptor"]` in
/// `application.ts`): owns the seat's effects and produces its
/// HUD frame on demand.
pub struct NativeQ2SeatDescriptor<'a, W: NativeQ2ClientWorld> {
    client: &'a NativeQ2ClientPresentation<W>,
}

impl<'a, W: NativeQ2ClientWorld> NativeQ2SeatDescriptor<'a, W> {
    /// The seat effects are owned by the seat client
    /// (`ownsEffects: true` literal in TS).
    pub const OWNS_EFFECTS: bool = true;

    /// Presentation behind the descriptor.
    pub fn client(&self) -> &'a NativeQ2ClientPresentation<W> {
        self.client
    }

    /// Whether the descriptor owns its seat effects
    /// (`ownsEffects`).
    pub fn owns_effects(&self) -> bool {
        Self::OWNS_EFFECTS
    }
}

impl<'a, W: NativeQ2ClientWorld> NativeQ2SeatDescriptor<'a, W>
where
    W::PlayerState: NativeQ2PlayerStats,
{
    /// Current HUD frame (`frame()` in TS).
    pub fn frame(&self, classic_server_frame: i64, time_seconds: f64) -> NativeQ2HudFrame {
        self.client.hud_frame(classic_server_frame, time_seconds)
    }
}

/// Seat cvar registry seam (`CvarRegistry` as the seat code
/// reads it: the `CvarFlag.UserInfo` info string only).
pub trait NativeQ2UserinfoCvars {
    /// Current userinfo string (`cvars.infoString`).
    fn userinfo_string(&self) -> String;
}

/// Seat effects seam (`ApplicationEffects` as seat preparation
/// drives it: preload, then close on failure).
pub trait NativeQ2SeatEffects {
    /// Preload the world effects (`preloadWorldEffects`).
    fn preload(&mut self) -> Result<(), String>;
    /// Close the effects (`effects.close()` cleanup leg).
    fn close(&mut self) -> Result<(), String>;
}

/// One graphical seat's native client bundle
/// (`NativeQ2SeatClient` in `application.ts`). The TS record
/// also carries the HUD descriptor; here it is derived on
/// demand by [`NativeQ2ClientPresentation::descriptor`].
pub struct NativeQ2SeatClient<W: NativeQ2ClientWorld, E, C> {
    /// Last published userinfo (`userinfo`, mutable in TS).
    pub userinfo: String,
    pub cvars: C,
    pub client: NativeQ2ClientPresentation<W>,
    pub effects: E,
}

impl<W: NativeQ2ClientWorld, E, C: NativeQ2UserinfoCvars> NativeQ2SeatClient<W, E, C> {
    /// Republish the seat userinfo when its cvars changed (the
    /// per-frame `nativeQ2` loop in `application.ts`): push the
    /// new string with the loopback address appended through
    /// the world, notify the simulation for the still-admitted
    /// actor, and retain the string. Returns whether a
    /// republish happened. The TS `q2GameCallback` error wrapper
    /// around the world call stays with the seam implementor.
    pub fn refresh_userinfo(&mut self, notify: &mut dyn FnMut(&str, &ActorId)) -> bool {
        let userinfo = self.cvars.userinfo_string();
        if userinfo == self.userinfo {
            return false;
        }
        let source_slot = self.client.source_slot();
        self.client
            .world()
            .userinfo(source_slot, &format!("{}\\ip\\localhost", userinfo));
        if let Some(actor) = self.client.world().actor(source_slot) {
            notify(NATIVE_Q2_USERINFO_EVENT_KIND, &actor);
        }
        self.userinfo = userinfo;
        true
    }
}

/// Prepare one native seat client (`prepareNativeQ2Seat` in
/// `application.ts`): no native world yields `Ok(None)` (the TS
/// `null`), a native player without a cvar registry is the
/// userinfo-registry error, and effects are created only after
/// both checks and the client construction, then preloaded; a
/// preload failure closes the effects, and a close failure on
/// top collapses the TS `AggregateError` into one message.
/// `client_slot` is the seat's zero-based client slot — the
/// presentation's source slot is `client_slot + 1`, as in TS.
pub fn prepare_native_q2_seat<
    W: NativeQ2ClientWorld,
    E: NativeQ2SeatEffects,
    C: NativeQ2UserinfoCvars,
>(
    world: Option<W>,
    client_slot: i32,
    actor: ActorId,
    content: String,
    cvars: Option<C>,
    create_effects: impl FnOnce() -> E,
) -> Result<Option<NativeQ2SeatClient<W, E, C>>, String> {
    let Some(world) = world else {
        return Ok(None);
    };
    let Some(cvars) = cvars else {
        return Err(NATIVE_Q2_NO_USERINFO_REGISTRY_MESSAGE.to_string());
    };
    let client = NativeQ2ClientPresentation::new(world, client_slot + 1, actor, content)?;
    let mut effects = create_effects();
    if let Err(error) = effects.preload() {
        return match effects.close() {
            Ok(()) => Err(error),
            Err(cleanup) => Err(format!(
                "{}: [{}; {}]",
                NATIVE_Q2_SEAT_EFFECTS_FAILED_MESSAGE, error, cleanup
            )),
        };
    }
    let userinfo = cvars.userinfo_string();
    Ok(Some(NativeQ2SeatClient {
        userinfo,
        cvars,
        client,
        effects,
    }))
}

/// Source-message selection feeding
/// [`NativeQ2ClientPresentation::receive`] each frame (the
/// `localMessages?.(player) ?? sourceMessages?.(player) ??
/// rawMessages(player)` fallback in `application.ts`): the
/// first supplied batch wins, with the raw batch as the
/// required final leg.
pub fn native_q2_source_messages<T>(local: Option<T>, source: Option<T>, raw: T) -> T {
    match local {
        Some(messages) => messages,
        None => match source {
            Some(messages) => messages,
            None => raw,
        },
    }
}

/// TS record discriminant of a server event (`event.kind` in
/// `src/network/q2/server-messages.ts`), for the
/// unsupported-service error. The Rust reader has no
/// `server-data` variant (it arrives as an undecoded record),
/// whose name here is `raw`.
pub fn native_q2_server_event_kind(event: &Q2ServerEvent) -> &'static str {
    match event {
        Q2ServerEvent::Nop => "nop",
        Q2ServerEvent::Disconnect => "disconnect",
        Q2ServerEvent::Reconnect => "reconnect",
        Q2ServerEvent::LevelRestart => "level-restart",
        Q2ServerEvent::Print { .. } => "print",
        Q2ServerEvent::CenterPrint { .. } => "center-print",
        Q2ServerEvent::CommandText { .. } => "command-text",
        Q2ServerEvent::Layout { .. } => "layout",
        Q2ServerEvent::ConfigString { .. } => "config-string",
        Q2ServerEvent::Baseline { .. } => "baseline",
        Q2ServerEvent::Frame { .. } => "frame",
        Q2ServerEvent::Sound { .. } => "sound",
        Q2ServerEvent::TemporaryEntity { .. } => "temporary-entity",
        Q2ServerEvent::Download { .. } => "download",
        Q2ServerEvent::Setting { .. } => "setting",
        Q2ServerEvent::Seat { .. } => "seat",
        Q2ServerEvent::Inventory { .. } => "inventory",
        Q2ServerEvent::MuzzleFlash { .. } => "muzzle-flash",
        Q2ServerEvent::Fog { .. } => "fog",
        Q2ServerEvent::Damage { .. } => "damage",
        Q2ServerEvent::LocalizedPrint { .. } => "localized-print",
        Q2ServerEvent::Poi { .. } => "poi",
        Q2ServerEvent::HelpPath { .. } => "help-path",
        Q2ServerEvent::Achievement { .. } => "achievement",
        Q2ServerEvent::Private { .. } => "private",
        Q2ServerEvent::Raw { .. } => "raw",
        Q2ServerEvent::ServerData { .. } => "server-data",
    }
}

/// Per-seat local services for the records the service
/// translation did not consume (the seat console, application
/// quit request, rerelease message localization, and client
/// command enqueue in `application.ts`). The host is bound to
/// one seat by its implementor, so the TS `localizeMessage`
/// seat argument is not repeated here; game client commands
/// carry the script origin named by
/// [`NATIVE_Q2_GAME_COMMAND_ORIGIN`], constructed by the
/// implementor. Localization is synchronous here (TS awaits).
pub trait NativeQ2LocalServiceHost {
    /// Print to the seat console (`local.console.print`).
    fn console_print(&mut self, text: &str);
    /// Request application quit (`this.requestQuit()`).
    fn request_quit(&mut self);
    /// Localize a rerelease message
    /// (`rerelease.localizeMessage`).
    fn localize_message(&mut self, content: &str, base: &str, args: &[String]) -> String;
    /// Enqueue a game-issued client command
    /// (`input.enqueueClientCommand`).
    fn enqueue_client_command(&mut self, text: &str);
}

impl<W: NativeQ2ClientWorld> NativeQ2ClientPresentation<W> {
    /// Dispatch the records [`Self::receive`] returned (the
    /// per-frame loop over them in `application.ts`): `nop`
    /// records are skipped, prints go to the seat console, a
    /// disconnect prints the notice and requests quit, a
    /// localized print is localized and re-printed through
    /// [`Self::print`] at `seconds`, and command text is
    /// enqueued as a client command; any other record is the
    /// unsupported-service error.
    pub fn dispatch_remaining(
        &mut self,
        records: &[Q2ServerRecord],
        seconds: f64,
        host: &mut dyn NativeQ2LocalServiceHost,
    ) -> Result<(), String> {
        for record in records {
            match &record.event {
                Q2ServerEvent::Nop => {}
                Q2ServerEvent::Print { text, .. } => host.console_print(text),
                Q2ServerEvent::Disconnect => {
                    host.console_print(NATIVE_Q2_DISCONNECTED_MESSAGE);
                    host.request_quit();
                }
                Q2ServerEvent::LocalizedPrint { value } => {
                    let text = host.localize_message(self.content(), &value.base, &value.args);
                    self.print(value.flags, &text, seconds);
                }
                Q2ServerEvent::CommandText { text } => host.enqueue_client_command(text),
                other => {
                    return Err(format!(
                        "{}{}",
                        NATIVE_Q2_UNSUPPORTED_SERVICE_PREFIX,
                        native_q2_server_event_kind(other)
                    ));
                }
            }
        }
        Ok(())
    }
}

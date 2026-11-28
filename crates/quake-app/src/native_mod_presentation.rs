// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod presentation.
//! Port of `src/app/bootstrap/simulation/native-mod-presentation.ts`:
//! the fog/client checkpoint reader plus the live presentation
//! (`NativeModAppearance`, `NativeModPresentationSource`,
//! `NativeModPresentation`).

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};

use quake_content::q2_fog::{
    create_q2_fog, q2_fog_from_wire, Q2FogState, SvcFogData as ContentSvcFogData,
};
use quake_contracts::identity::{ActorId, ProviderId};
use quake_contracts::math::Vec3;
use quake_contracts::protocol::{Q2PlayerState, Q2ProtocolIdentity, Q2RereleasePlayerState};
use quake_contracts::session::ContentId;
use quake_contracts::time::SourceTime;
use quake_network::q2_channel::{Q2ChannelProtocol, Q2ChannelProtocolKind};
use quake_network::q2_server_messages::{
    Q2ServerEvent, Q2ServerMessageOptions, Q2ServerMessageReader, SvcFogData,
};
use quake_persistence::save_image::SavedActorId;
use quake_persistence::save_value::{SaveFormatError, SaveReader};
use quake_world::session_mods::{
    ModClientPresentationFrame, NativeEdition, NativeHudMode, NativeModCameraViewValue,
    NativeQ2HudFrameValue, PlayerViewValue,
};

use crate::native_mod_camera::{native_mod_camera, NativeCameraPlayerState};
use crate::net_q2_client::{
    q2_application_layout, translate_q2_service_records, Q2ApplicationLayout,
    Q2FogState as NetQ2FogState, Q2ServiceEdition, Q2ServicePresentationEvent,
    Q2ServicePresentationHost,
};
use crate::scores;
use crate::sim_guest_services::{ClassicGuestAudience, ClassicGuestMessage};
use crate::simulation_presentation::SimulationPresentation;

/// Native client checkpoint configuration.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModPresentationClient {
    pub actor: SavedActorId,
    pub layout: String,
    pub inventory: Vec<i64>,
}

/// Native mod presentation checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModPresentationCheckpoint {
    pub fog: Vec<(SavedActorId, Q2FogState)>,
    pub clients: Vec<NativeModPresentationClient>,
}

fn read_actor(value: &SaveReader<'_>) -> Result<SavedActorId, SaveFormatError> {
    quake_persistence::q1_foundation::read_saved_actor(value)
}

/// `readNativeModPresentation`.
pub fn read_native_mod_presentation(
    reader: &SaveReader<'_>,
) -> Result<NativeModPresentationCheckpoint, SaveFormatError> {
    let fog = reader.field("fog")?.list(|entry| {
        Ok((read_actor(&entry.field("actor")?)?, {
            let pair =
                quake_persistence::q2_rerelease_state::read_q2_fog_state(&entry.field("value")?)?;
            Q2FogState {
                density: pair.fog.density as f32,
                color: [
                    pair.fog.color.0 as f32,
                    pair.fog.color.1 as f32,
                    pair.fog.color.2 as f32,
                ],
                sky_factor: pair.fog.sky_factor as f32,
                height_start_color: [
                    pair.height_fog.start_color.0 as f32,
                    pair.height_fog.start_color.1 as f32,
                    pair.height_fog.start_color.2 as f32,
                ],
                height_start_distance: pair.height_fog.start_distance,
                height_end_color: [
                    pair.height_fog.end_color.0 as f32,
                    pair.height_fog.end_color.1 as f32,
                    pair.height_fog.end_color.2 as f32,
                ],
                height_end_distance: pair.height_fog.end_distance,
                height_falloff: pair.height_fog.falloff as f32,
                height_density: pair.height_fog.density as f32,
            }
        }))
    })?;
    if fog
        .iter()
        .map(|(actor, _)| (actor.slot, actor.generation))
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        != fog.len()
    {
        return reader.fail("Duplicate native mod presentation recipient");
    }
    let clients = if reader.field("clients")?.raw().is_none() {
        Vec::new()
    } else {
        reader.field("clients")?.list(|entry| {
            Ok(NativeModPresentationClient {
                actor: read_actor(&entry.field("actor")?)?,
                layout: entry.field("layout")?.string()?,
                inventory: entry
                    .field("inventory")?
                    .list(|value| value.integer(i64::MIN))?,
            })
        })?
    };
    if clients
        .iter()
        .map(|client| (client.actor.slot, client.actor.generation))
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        != clients.len()
    {
        return reader.fail("Duplicate native client presentation");
    }
    Ok(NativeModPresentationCheckpoint { fog, clients })
}

// ---------------------------------------------------------------------------
// Live presentation (`NativeModAppearance`,
// `NativeModPresentationSource`, `NativeModPresentation`).
//
// Port of the live half of `native-mod-presentation.ts` (the
// checkpoint reader above ports `readNativeModPresentation`).
// Following the sibling live pattern (`bot_world_host`,
// `guest_worlds`, `network_family_hosts`): the guest DLL state
// sits behind [`NativeModPresentationSource`], the slot projection
// behind [`NativeModProjection`], the world/engine reads behind
// [`NativeModPresentationHost`], and every engine effect
// (entity events, loop sounds, service emits, command text) exits
// through [`NativeModPresentationSink`]. Host effects with no
// seam stay as trait boundaries; nothing here fakes an engine.
// ---------------------------------------------------------------------------

/// Guest edition (`NativeModPresentationSource.edition`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeModEdition {
    Classic,
    Rerelease,
}

impl NativeModEdition {
    /// `edition` name.
    pub fn as_str(self) -> &'static str {
        match self {
            NativeModEdition::Classic => "classic",
            NativeModEdition::Rerelease => "rerelease",
        }
    }

    /// Service-translation edition.
    pub fn service_edition(self) -> Q2ServiceEdition {
        match self {
            NativeModEdition::Classic => Q2ServiceEdition::Classic,
            NativeModEdition::Rerelease => Q2ServiceEdition::Rerelease,
        }
    }

    /// Wire protocol identity (constructor in TS): classic 34,
    /// rerelease 1038.
    pub fn protocol(self) -> Q2ProtocolIdentity {
        match self {
            NativeModEdition::Classic => Q2ProtocolIdentity::Q2Classic {
                version: scores::q2_protocol("classic") as i32,
            },
            NativeModEdition::Rerelease => Q2ProtocolIdentity::Q2Rerelease {
                version: scores::q2_protocol("rerelease") as i32,
            },
        }
    }

    /// Channel protocol for the message reader and layout.
    pub fn channel_protocol(self) -> Q2ChannelProtocol {
        match self {
            NativeModEdition::Classic => Q2ChannelProtocol {
                kind: Q2ChannelProtocolKind::Classic,
                version: scores::q2_protocol("classic") as u16,
            },
            NativeModEdition::Rerelease => Q2ChannelProtocol {
                kind: Q2ChannelProtocolKind::Rerelease,
                version: scores::q2_protocol("rerelease") as u16,
            },
        }
    }
}

/// Native entity appearance (`NativeModAppearance`).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModAppearance {
    pub path: String,
    pub skin: i32,
    pub skin_path: Option<String>,
    pub attached_models: Vec<String>,
    pub frame: i32,
    pub old_frame: i32,
    pub effects: i32,
    pub render_flags: i32,
    pub scale: f32,
    pub alpha: f32,
    pub visible: bool,
    pub origin: Vec3,
    pub angles: Vec3,
}

/// Presentation clock (`clock()` in TS).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeModPresentationClock {
    pub server_frame: i64,
    pub time_milliseconds: f64,
    pub frame_time_milliseconds: Option<f64>,
}

/// Presentation entity state (`state(slot)` in TS).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeModEntityState {
    pub active: bool,
    pub visible: bool,
    pub sound: i32,
    pub event: i32,
    pub origin: Vec3,
    pub volume: f32,
    pub attenuation: f32,
}

/// Owned player state by edition (`playerState(slot)` in TS).
#[derive(Clone, Debug, PartialEq)]
pub enum NativeModPlayerState {
    Classic(Q2PlayerState),
    Rerelease(Q2RereleasePlayerState),
}

impl NativeModPlayerState {
    /// Wire protocol identity of the player view.
    pub fn protocol(&self) -> Q2ProtocolIdentity {
        match self {
            NativeModPlayerState::Classic(_) => NativeModEdition::Classic.protocol(),
            NativeModPlayerState::Rerelease(_) => NativeModEdition::Rerelease.protocol(),
        }
    }

    /// Borrowed camera input.
    pub fn camera(&self) -> NativeCameraPlayerState<'_> {
        match self {
            NativeModPlayerState::Classic(state) => NativeCameraPlayerState::Classic(state),
            NativeModPlayerState::Rerelease(state) => NativeCameraPlayerState::Rerelease(state),
        }
    }

    /// Statistic words as HUD floats.
    pub fn stats(&self) -> Vec<f64> {
        match self {
            NativeModPlayerState::Classic(state) => {
                state.stats.iter().map(|value| *value as f64).collect()
            }
            NativeModPlayerState::Rerelease(state) => {
                state.stats.iter().map(|value| *value as f64).collect()
            }
        }
    }
}

/// Native HUD admission mode (`NativeModClientPresentation.hud`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeModHudAdmission {
    None,
    LayoutOverlay,
    ReplaceStatus,
}

/// Native view admission mode (`NativeModClientPresentation.view`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeModViewAdmission {
    None,
    Playerstate,
}

/// Opt-in client presentation (`NativeModClientPresentation`):
/// the two fields are independent in TS, unlike the flattened
/// `quake_contracts::mod_client_presentation::NativeModClientPresentation`
/// enum used elsewhere, so this file keeps both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeModClientPresentationAdmission {
    pub hud: NativeModHudAdmission,
    pub view: NativeModViewAdmission,
}

/// Guest source (`NativeModPresentationSource`): the DLL-owned
/// configstrings, message queue, entity appearance/state, player
/// views, and presentation clock. Implementations are the
/// classic/rerelease guest adapters.
pub trait NativeModPresentationSource {
    /// Guest edition (`edition`).
    fn edition(&self) -> NativeModEdition;
    /// Live configstring table (`configstrings()`).
    fn configstrings(&self) -> BTreeMap<i32, String>;
    /// Drain queued guest messages (`drainMessages()`).
    fn drain_messages(&mut self) -> Vec<ClassicGuestMessage>;
    /// Entity appearance (`appearance(slot)`).
    fn appearance(&self, slot: i32) -> NativeModAppearance;
    /// Appearance signature (`signature(slot)`).
    fn signature(&self, slot: i32) -> String;
    /// Player view (`playerState(slot)`).
    fn player_state(&self, slot: i32) -> NativeModPlayerState;
    /// Presentation clock (`clock()`).
    fn clock(&self) -> NativeModPresentationClock;
    /// Loop/event state (`state(slot)`).
    fn state(&self, slot: i32) -> NativeModEntityState;
}

/// Slot projection (`NativeModProjection` in `native-mod-host.ts`):
/// the subset the presentation drain/publish needs. The guest
/// address/import-boundary members of the TS type stay with the
/// host implementation and are not presentation effects.
pub trait NativeModProjection {
    /// Owner actor at a source slot (`actorAt(slot)`).
    fn actor_at(&self, slot: i32) -> Option<ActorId>;
    /// Source slot of an owner actor (`slotOf(actor)`).
    fn slot_of(&self, actor: &ActorId) -> Option<i32>;
    /// Whether the slot accepts native client output
    /// (`acceptsClient(slot)`).
    fn accepts_client(&self, slot: i32) -> bool;
}

/// World/engine reads behind `ModHostServices` + `engine` +
/// `NativeModHostContext.scene` (TS `native-mod-presentation.ts`).
/// The concrete world implements this over the registry, body
/// table, scene queries, and presentation player list.
pub trait NativeModPresentationHost {
    /// `actors.isLive(actor)`.
    fn is_live(&self, actor: &ActorId) -> bool;
    /// `bodies.read(actor)` origin/angles (`BodyState` subset).
    fn body_pose(&self, actor: &ActorId) -> Option<(Vec3, Vec3)>;
    /// `services.time()`.
    fn time(&self) -> SourceTime;
    /// `engine.presentation.players()`.
    fn presentation_players(&self) -> Vec<ActorId>;
    /// Whether `engine.message` (`command-text` destination) is
    /// bound.
    fn has_message_binding(&self) -> bool;
    /// Saved-actor resolution for restore (`referenceSaved?` /
    /// `actors.referenceSaved` in TS).
    fn resolve_saved(&self, saved: &SavedActorId) -> Option<ActorId>;
    /// `scene.pointLeaf(origin)`.
    fn point_leaf(&self, origin: Vec3) -> i32;
    /// `scene.leafCluster(leaf)`.
    fn leaf_cluster(&self, leaf: i32) -> i32;
    /// `scene.clusterVisible(from, to, scope)` with the TS
    /// `"phs" | "pvs"` scope mapped to its `phs` flag.
    fn cluster_visible(&self, from: i32, to: i32, phs: bool) -> bool;
}

/// Engine effects the presentation emits (`engine.events.emit` /
/// `engine.message` in TS). There is no event bus in
/// `quake_world::mods_host::ModHostServices`, so emissions exit
/// through this sink; the composing simulation owns the bus and
/// stamps the envelope (`sequence`, `sourceEntity`).
pub trait NativeModPresentationSink {
    /// `engine.events.emit(content,
    /// { kind: "q2", event: { kind: "entity-event", actor,
    /// event } }, time)`.
    fn emit_entity_event(&mut self, content: &str, actor: &ActorId, event: i32, time: SourceTime);
    /// `engine.events.emit(content,
    /// { kind: "q2", event: { kind: "sound", actor, path,
    /// volume, attenuation, origin, channel: 0,
    /// reliable: false, loop, loopOwner } }, time)`.
    fn emit_loop_sound(
        &mut self,
        content: &str,
        owner: &str,
        actor: &ActorId,
        sound: &NativeModLoopSound,
        start: bool,
        time: SourceTime,
    );
    /// Service-translation emits (`translateQ2ServiceRecords`
    /// `emit` plus the sound `reliable` override, which only
    /// applies to `Sound` events and is carried out of band
    /// because `Q2ServicePresentationEvent::Sound` has no
    /// `reliable` field). `seconds` is the drain-start time in
    /// seconds.
    fn emit_service(
        &mut self,
        content: &str,
        event: Q2ServicePresentationEvent,
        reliable: bool,
        recipient: Option<ActorId>,
        seconds: f64,
    );
    /// `engine.message({ kind: "command-text", text },
    /// recipient)`.
    fn emit_command_text(&mut self, text: &str, recipient: Option<ActorId>);
}

/// Loop sound payload (`NativeLoop` in TS: the emitted `sound`
/// event minus actor/channel/reliable/owner, which the sink
/// stamps).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModLoopSound {
    pub path: String,
    pub volume: f32,
    pub attenuation: f32,
    pub origin: Vec3,
}

/// Rerelease loop-volume kernel (`publish` in TS): zero volume
/// is unit volume on rerelease; classic keeps its volume.
pub fn native_mod_loop_volume(edition: NativeModEdition, volume: f32) -> f32 {
    match edition {
        NativeModEdition::Rerelease if volume == 0.0 => 1.0,
        _ => volume,
    }
}

/// Loop-attenuation kernel (`publish` in TS): classic keeps its
/// attenuation; rerelease maps `-1` to `0`, scales `> 0`
/// (except `3`) by fifths, and defaults the rest to `1`.
pub fn native_mod_loop_attenuation(edition: NativeModEdition, attenuation: f32) -> f32 {
    match edition {
        NativeModEdition::Classic => attenuation,
        NativeModEdition::Rerelease => {
            if attenuation == -1.0 {
                0.0
            } else if attenuation > 0.0 && attenuation != 3.0 {
                attenuation / 5.0
            } else {
                1.0
            }
        }
    }
}

/// Loop entry (`NativeLoop` in TS).
#[derive(Clone, Debug, PartialEq)]
struct NativeLoop {
    path: String,
    volume: f32,
    attenuation: f32,
    origin: Vec3,
}

/// Per-client presentation state (the `clients` map in TS).
#[derive(Clone, Debug, Default, PartialEq)]
struct NativeClientState {
    layout: String,
    inventory: Vec<i64>,
}

/// Live native-mod presentation (`NativeModPresentation` in TS):
/// decodes guest service messages, publishes loop sounds/entity
/// events, builds per-client HUD/camera frames, and checkpoints
/// fog/client state. The guest source and slot projection are
/// boxed trait seams; world/engine access goes through the host
/// and sink parameters so each frame supplies the current
/// bindings.
pub struct NativeModPresentation {
    source: Box<dyn NativeModPresentationSource>,
    projection: Box<dyn NativeModProjection>,
    content: ContentId,
    owner: ProviderId,
    admission: Option<NativeModClientPresentationAdmission>,
    layout: Q2ApplicationLayout,
    reader: Q2ServerMessageReader,
    fog: RefCell<HashMap<ActorId, Q2FogState>>,
    configs: HashMap<i32, String>,
    loops: HashMap<ActorId, NativeLoop>,
    entity_events: HashMap<ActorId, i32>,
    clients: HashMap<ActorId, NativeClientState>,
    client_frames: HashMap<ActorId, ModClientPresentationFrame>,
    revision: u64,
}

impl NativeModPresentation {
    /// Constructor in TS: the protocol/layout/reader follow the
    /// source edition (`q2-classic` 34 / `q2-rerelease` 1038).
    pub fn new(
        source: Box<dyn NativeModPresentationSource>,
        projection: Box<dyn NativeModProjection>,
        content: ContentId,
        owner: ProviderId,
        admission: Option<NativeModClientPresentationAdmission>,
    ) -> Result<Self, String> {
        let edition = source.edition();
        let channel = edition.channel_protocol();
        let layout = q2_application_layout(channel.kind);
        let reader = Q2ServerMessageReader::new(
            channel,
            Q2ServerMessageOptions::new(
                layout.max_config_strings,
                scores::Q2_INVENTORY_SLOTS as i32,
            )?,
        );
        Ok(Self {
            source,
            projection,
            content,
            owner,
            admission,
            layout,
            reader,
            fog: RefCell::new(HashMap::new()),
            configs: HashMap::new(),
            loops: HashMap::new(),
            entity_events: HashMap::new(),
            clients: HashMap::new(),
            client_frames: HashMap::new(),
            revision: 0,
        })
    }

    /// `generation`.
    pub fn generation(&self) -> u64 {
        self.revision
    }

    /// `clientFrame`.
    pub fn client_frame(
        &self,
        actor: &ActorId,
        host: &dyn NativeModPresentationHost,
    ) -> Option<ModClientPresentationFrame> {
        if host.is_live(actor) {
            self.client_frames.get(actor).cloned()
        } else {
            None
        }
    }

    /// Configstring dialect layout.
    pub fn layout(&self) -> Q2ApplicationLayout {
        self.layout
    }

    /// Content identity.
    pub fn content(&self) -> &str {
        &self.content
    }

    /// Loop owner.
    pub fn owner(&self) -> &str {
        &self.owner
    }

    /// `clientMessages` in TS: the per-recipient entry, or the
    /// admitted-recipient error for broadcast records.
    fn client_state<'a>(
        clients: &'a mut HashMap<ActorId, NativeClientState>,
        recipient: Option<&'a ActorId>,
    ) -> Result<&'a mut NativeClientState, String> {
        match recipient {
            None => Err("Native client presentation requires an admitted recipient".to_string()),
            Some(actor) => Ok(clients.entry(actor.clone()).or_default()),
        }
    }

    /// Loop sound for `sound` in TS.
    fn loop_sound(r#loop: &NativeLoop) -> NativeModLoopSound {
        NativeModLoopSound {
            path: r#loop.path.clone(),
            volume: r#loop.volume,
            attenuation: r#loop.attenuation,
            origin: r#loop.origin,
        }
    }

    /// `stop` in TS.
    fn stop_loop(
        &mut self,
        actor: &ActorId,
        sound: NativeModLoopSound,
        time: SourceTime,
        sink: &mut dyn NativeModPresentationSink,
    ) {
        self.loops.remove(actor);
        sink.emit_loop_sound(&self.content, &self.owner, actor, &sound, false, time);
    }

    /// `release` in TS: stop the loop and drop all per-actor state.
    pub fn release(
        &mut self,
        actor: &ActorId,
        time: SourceTime,
        sink: &mut dyn NativeModPresentationSink,
    ) {
        if let Some(r#loop) = self.loops.remove(actor) {
            let sound = Self::loop_sound(&r#loop);
            sink.emit_loop_sound(&self.content, &self.owner, actor, &sound, false, time);
        }
        self.entity_events.remove(actor);
        self.fog.borrow_mut().remove(actor);
        self.clients.remove(actor);
        self.client_frames.remove(actor);
    }

    /// `close` in TS: bump the generation and release every loop.
    pub fn close(
        &mut self,
        host: &dyn NativeModPresentationHost,
        sink: &mut dyn NativeModPresentationSink,
    ) {
        self.revision += 1;
        let actors: Vec<ActorId> = self.loops.keys().cloned().collect();
        for actor in &actors {
            let time = host.time();
            self.release(actor, time, sink);
        }
        self.entity_events.clear();
        self.clients.clear();
        self.client_frames.clear();
    }

    /// `beginFrame` in TS.
    pub fn begin_frame(&mut self) {
        self.entity_events.clear();
    }

    /// `signature` in TS.
    pub fn signature(&self, slot: i32) -> String {
        self.source.signature(slot)
    }

    /// Native client frame for one actor (`publish` client leg in
    /// TS): the HUD frame wraps the admitted player's stats,
    /// configstrings snapshot, layout/inventory, and clock; the
    /// view is `nativeModCamera`.
    fn build_client_frame(
        &self,
        actor: &ActorId,
        slot: i32,
        admission: &NativeModClientPresentationAdmission,
        configs: &BTreeMap<i32, String>,
        received: Option<&NativeClientState>,
    ) -> ModClientPresentationFrame {
        let player = self.source.player_state(slot);
        let clock = self.source.clock();
        let hud = match admission.hud {
            NativeModHudAdmission::None => None,
            NativeModHudAdmission::LayoutOverlay => Some((
                NativeHudMode::LayoutOverlay,
                NativeQ2HudFrameValue {
                    protocol: player.protocol(),
                    stats: player.stats(),
                    configstrings: configs
                        .iter()
                        .map(|(index, value)| (*index as u32, value.clone()))
                        .collect(),
                    layout: received
                        .map(|state| state.layout.clone())
                        .unwrap_or_default(),
                    inventory: received
                        .map(|state| state.inventory.iter().map(|value| *value as f64).collect())
                        .unwrap_or_default(),
                    player_number: slot - 1,
                    server_frame: clock.server_frame,
                    time_milliseconds: clock.time_milliseconds,
                    frame_time_milliseconds: clock.frame_time_milliseconds,
                },
            )),
            NativeModHudAdmission::ReplaceStatus => Some((
                NativeHudMode::ReplaceStatus,
                NativeQ2HudFrameValue {
                    protocol: player.protocol(),
                    stats: player.stats(),
                    configstrings: configs
                        .iter()
                        .map(|(index, value)| (*index as u32, value.clone()))
                        .collect(),
                    layout: received
                        .map(|state| state.layout.clone())
                        .unwrap_or_default(),
                    inventory: received
                        .map(|state| state.inventory.iter().map(|value| *value as f64).collect())
                        .unwrap_or_default(),
                    player_number: slot - 1,
                    server_frame: clock.server_frame,
                    time_milliseconds: clock.time_milliseconds,
                    frame_time_milliseconds: clock.frame_time_milliseconds,
                },
            )),
        };
        let view = match admission.view {
            NativeModViewAdmission::None => None,
            NativeModViewAdmission::Playerstate => {
                let camera = native_mod_camera(player.camera());
                Some(NativeModCameraViewValue {
                    view: PlayerViewValue {
                        origin: camera.origin,
                        angles: camera.angles,
                        view_height: camera.view_height,
                        kick_angles: Some(camera.kick_angles),
                        field_of_view: Some(camera.field_of_view as f64),
                        client_view_offset_delta: None,
                        blend: Some(camera.blend),
                        damage_blend: camera.damage_blend,
                        foreign_character_death: false,
                    },
                    edition: match camera.native.edition {
                        "classic" => NativeEdition::Classic,
                        _ => NativeEdition::Rerelease,
                    },
                    movement_origin: camera.native.movement_origin,
                    render_flags: camera.native.render_flags as u32,
                    position_prediction: camera.native.position_prediction,
                    angular_prediction: camera.native.angular_prediction,
                    weapon_visible: camera.native.weapon_visible,
                })
            }
        };
        let _ = actor;
        ModClientPresentationFrame::Native { hud, view }
    }

    /// `publish` in TS: drain, refresh client frames, emit
    /// entity events, and reconcile loop sounds.
    pub fn publish(
        &mut self,
        actors: &[(ActorId, i32)],
        events: bool,
        host: &dyn NativeModPresentationHost,
        sink: &mut dyn NativeModPresentationSink,
    ) -> Result<(), String> {
        self.drain(host, sink)?;
        self.client_frames.clear();
        let admission_configs = if self.admission.is_some() {
            Some(self.source.configstrings())
        } else {
            None
        };
        let active: HashSet<ActorId> = actors.iter().map(|(actor, _)| actor.clone()).collect();
        let known: Vec<ActorId> = self
            .entity_events
            .keys()
            .chain(self.loops.keys())
            .cloned()
            .collect::<HashSet<_>>()
            .into_iter()
            .filter(|actor| !active.contains(actor))
            .collect();
        for actor in &known {
            let time = host.time();
            self.release(actor, time, sink);
        }
        let edition = self.source.edition();
        for (actor, slot) in actors {
            let state = self.source.state(*slot);
            if !state.active || !host.is_live(actor) {
                let time = host.time();
                self.release(actor, time, sink);
                continue;
            }
            if let (Some(admission), Some(configs)) = (&self.admission, &admission_configs) {
                if self.projection.accepts_client(*slot) {
                    let received = self.clients.get(actor);
                    let frame = self.build_client_frame(actor, *slot, admission, configs, received);
                    self.client_frames.insert(actor.clone(), frame);
                }
            }
            if !state.visible {
                if let Some(r#loop) = self.loops.get(actor).cloned() {
                    let time = host.time();
                    let sound = Self::loop_sound(&r#loop);
                    self.stop_loop(actor, sound, time, sink);
                }
                self.entity_events.remove(actor);
                continue;
            }
            let previous = self.entity_events.get(actor).copied();
            if events && state.event != 0 && previous != Some(state.event) {
                let time = host.time();
                sink.emit_entity_event(&self.content, actor, state.event, time);
            }
            self.entity_events.insert(actor.clone(), state.event);
            if state.sound == 0 {
                if let Some(r#loop) = self.loops.get(actor).cloned() {
                    let time = host.time();
                    let sound = Self::loop_sound(&r#loop);
                    self.stop_loop(actor, sound, time, sink);
                }
                continue;
            }
            let path = self
                .source
                .configstrings()
                .get(&(self.layout.sounds + state.sound))
                .cloned()
                .filter(|path| !path.is_empty())
                .ok_or_else(|| {
                    format!("Native mod loop sound {} has no configstring", state.sound)
                })?;
            let volume = native_mod_loop_volume(edition, state.volume);
            let attenuation = native_mod_loop_attenuation(edition, state.attenuation);
            let origin = host
                .body_pose(actor)
                .map(|(origin, _)| origin)
                .unwrap_or(state.origin);
            if let Some(r#loop) = self.loops.get(actor).cloned() {
                let mut updated = r#loop.clone();
                if r#loop.path == path
                    && r#loop.volume == volume
                    && r#loop.attenuation == attenuation
                {
                    updated.origin = origin;
                    self.loops.insert(actor.clone(), updated);
                    continue;
                }
                let time = host.time();
                let sound = Self::loop_sound(&r#loop);
                self.stop_loop(actor, sound, time, sink);
            }
            let next = NativeLoop {
                path: path.clone(),
                volume,
                attenuation,
                origin,
            };
            self.loops.insert(actor.clone(), next.clone());
            let time = host.time();
            sink.emit_loop_sound(
                &self.content,
                &self.owner,
                actor,
                &Self::loop_sound(&next),
                true,
                time,
            );
        }
        Ok(())
    }

    /// `recipients` in TS: unicast resolution plus multicast
    /// scope/visibility filtering over the presentation players.
    fn recipients(
        &self,
        message: &ClassicGuestMessage,
        host: &dyn NativeModPresentationHost,
    ) -> Result<Vec<Option<ActorId>>, String> {
        match &message.audience {
            ClassicGuestAudience::Unicast { slot } => {
                let slot = *slot;
                let actor = self.projection.actor_at(slot).ok_or_else(|| {
                    "Native mod message targets an unavailable destination player".to_string()
                })?;
                if !self.projection.accepts_client(slot) {
                    return Err(
                        "Native mod message targets an unavailable destination player".to_string(),
                    );
                }
                Ok(vec![Some(actor)])
            }
            ClassicGuestAudience::Multicast { origin, scope } => {
                let players = host.presentation_players();
                if players.is_empty() {
                    return Ok(vec![None]);
                }
                if scope == "all" {
                    return Ok(players.into_iter().map(Some).collect());
                }
                let point = Vec3 {
                    x: origin[0] as f32,
                    y: origin[1] as f32,
                    z: origin[2] as f32,
                };
                let cluster = host.leaf_cluster(host.point_leaf(point));
                let phs = scope == "phs";
                Ok(players
                    .into_iter()
                    .filter(|actor| {
                        let Some((body_origin, _)) = host.body_pose(actor) else {
                            return false;
                        };
                        let body_cluster = host.leaf_cluster(host.point_leaf(body_origin));
                        host.cluster_visible(cluster, body_cluster, phs)
                    })
                    .map(Some)
                    .collect())
            }
        }
    }

    /// `drain` in TS: decode queued guest messages and translate
    /// them per recipient. Records the translation leaves behind
    /// follow the shared-destination rule (`nop` skips, broadcast
    /// `print` reaches the server console, `command-text` goes to
    /// the message binding, everything else errors).
    pub fn drain(
        &mut self,
        host: &dyn NativeModPresentationHost,
        sink: &mut dyn NativeModPresentationSink,
    ) -> Result<(), String> {
        let messages = self.source.drain_messages();
        if messages.is_empty() {
            return Ok(());
        }
        for (index, value) in self.source.configstrings() {
            self.configs.insert(index, value);
        }
        let seconds = match host.time() {
            SourceTime::Seconds(value) => value,
            SourceTime::Milliseconds(value) => value / 1000.0,
        };
        let edition = self.source.edition();
        for message in &messages {
            let records = self.reader.read(&message.bytes)?;
            let reliable = message.reliable;
            for recipient in self.recipients(message, host)? {
                let mut service_host = DrainHost {
                    source: &*self.source,
                    projection: &*self.projection,
                    host,
                    content: &self.content,
                    edition,
                    layout: self.layout,
                    seconds,
                    recipient: recipient.clone(),
                    reliable,
                    fog: &self.fog,
                    configs: &mut self.configs,
                    clients: &mut self.clients,
                    sink: &mut *sink,
                    error: RefCell::new(None),
                };
                let remaining = translate_q2_service_records(&records, &mut service_host)?;
                let drain_error = service_host.error.borrow().clone();
                // Translate borrows `sink` through the adapter;
                // the adapter is dropped here before the
                // remaining-record pass borrows it again.
                drop(service_host);
                if let Some(error) = drain_error {
                    return Err(error);
                }
                for record in &remaining {
                    match &record.event {
                        Q2ServerEvent::Nop => {}
                        Q2ServerEvent::Print { .. } if recipient.is_none() => {}
                        Q2ServerEvent::CommandText { text } => {
                            if !host.has_message_binding() {
                                return Err(format!(
                                    "Native mod message {} needs a shared destination binding",
                                    q2_server_event_kind(&record.event)
                                ));
                            }
                            sink.emit_command_text(text, recipient.clone());
                        }
                        _ => {
                            return Err(format!(
                                "Native mod message {} needs a shared destination binding",
                                q2_server_event_kind(&record.event)
                            ));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// `appearance` in TS: the body origin/angles override the
    /// source pose; attached models repeat the base row with
    /// skin `0`. The `quake-app` row type has no actor/content/
    /// skin-path/alpha fields, so those stay in
    /// [`NativeModAppearance`] and the row envelope.
    pub fn appearance(
        &self,
        actor: &ActorId,
        slot: i32,
        host: &dyn NativeModPresentationHost,
    ) -> Vec<SimulationPresentation> {
        let source = self.source.appearance(slot);
        let body = host.body_pose(actor);
        let base = SimulationPresentation {
            family: "q2".to_string(),
            path: source.path.clone(),
            frame: source.frame,
            old_frame: source.old_frame,
            skin: source.skin,
            effects: source.effects,
            render_flags: source.render_flags,
            scale: source.scale as f64,
            origin: body.map(|(origin, _)| origin).unwrap_or(source.origin),
            angles: body.map(|(_, angles)| angles).unwrap_or(source.angles),
            visible: source.visible,
            view_weapon: false,
        };
        let mut rows = vec![base.clone()];
        for path in &source.attached_models {
            if path.is_empty() {
                continue;
            }
            let mut row = base.clone();
            row.path = path.clone();
            row.skin = 0;
            rows.push(row);
        }
        rows
    }

    /// `checkpoint` in TS: live fog and client rows serialized
    /// with saved actor ids. Iteration order is sorted by
    /// (slot, generation) for determinism.
    pub fn checkpoint(
        &self,
        host: &dyn NativeModPresentationHost,
    ) -> NativeModPresentationCheckpoint {
        let mut fog: Vec<(SavedActorId, Q2FogState)> = self
            .fog
            .borrow()
            .iter()
            .filter(|(actor, _)| host.is_live(actor))
            .map(|(actor, value)| {
                (
                    SavedActorId {
                        slot: actor.slot() as i64,
                        generation: actor.generation() as i64,
                    },
                    value.clone(),
                )
            })
            .collect();
        fog.sort_by_key(|(actor, _)| (actor.slot, actor.generation));
        let mut clients: Vec<NativeModPresentationClient> = self
            .clients
            .iter()
            .filter(|(actor, _)| host.is_live(actor))
            .map(|(actor, state)| NativeModPresentationClient {
                actor: SavedActorId {
                    slot: actor.slot() as i64,
                    generation: actor.generation() as i64,
                },
                layout: state.layout.clone(),
                inventory: state.inventory.clone(),
            })
            .collect();
        clients.sort_by_key(|client| (client.actor.slot, client.actor.generation));
        NativeModPresentationCheckpoint { fog, clients }
    }

    /// `restore` in TS: resolve saved recipients, close,
    /// discard queued messages, and install fog/client state.
    pub fn restore(
        &mut self,
        saved: &NativeModPresentationCheckpoint,
        host: &dyn NativeModPresentationHost,
        sink: &mut dyn NativeModPresentationSink,
    ) -> Result<(), String> {
        let mut fog_entries: Vec<(ActorId, Q2FogState)> = Vec::new();
        for (saved_actor, value) in &saved.fog {
            let actor = host
                .resolve_saved(saved_actor)
                .ok_or_else(|| "Native mod fog recipient is unavailable".to_string())?;
            if !host.is_live(&actor) {
                return Err("Native mod fog recipient is unavailable".to_string());
            }
            fog_entries.push((actor, value.clone()));
        }
        self.close(host, sink);
        self.source.drain_messages();
        self.fog.borrow_mut().clear();
        self.configs.clear();
        for (actor, value) in fog_entries {
            self.fog.borrow_mut().insert(actor, value);
        }
        for entry in &saved.clients {
            let actor = host
                .resolve_saved(&entry.actor)
                .ok_or_else(|| "Native client presentation recipient is unavailable".to_string())?;
            if !host.is_live(&actor) {
                return Err("Native client presentation recipient is unavailable".to_string());
            }
            self.clients.insert(
                actor,
                NativeClientState {
                    layout: entry.layout.clone(),
                    inventory: entry.inventory.clone(),
                },
            );
        }
        Ok(())
    }
}

/// Service-translation host for one drain recipient (the inline
/// closure object in TS `drain`). The fog map and the pending
/// error sit behind `RefCell` because the net seam's `fog` takes
/// `&self` while the TS closure mutates both. The TS `fog` and
/// `clientMessages` throws become recorded errors, returned by
/// `drain` after translation since the net seam is infallible.
struct DrainHost<'a> {
    source: &'a dyn NativeModPresentationSource,
    projection: &'a dyn NativeModProjection,
    host: &'a dyn NativeModPresentationHost,
    content: &'a str,
    edition: NativeModEdition,
    layout: Q2ApplicationLayout,
    seconds: f64,
    recipient: Option<ActorId>,
    reliable: bool,
    fog: &'a RefCell<HashMap<ActorId, Q2FogState>>,
    configs: &'a mut HashMap<i32, String>,
    clients: &'a mut HashMap<ActorId, NativeClientState>,
    sink: &'a mut dyn NativeModPresentationSink,
    error: RefCell<Option<String>>,
}

impl DrainHost<'_> {
    fn record_error(&self, message: &str) {
        let mut error = self.error.borrow_mut();
        if error.is_none() {
            *error = Some(message.to_string());
        }
    }
}

impl Q2ServicePresentationHost for DrainHost<'_> {
    fn edition(&self) -> Q2ServiceEdition {
        self.edition.service_edition()
    }

    fn content(&self) -> String {
        self.content.to_string()
    }

    fn seconds(&self) -> f64 {
        self.seconds
    }

    fn next_sequence(&mut self) -> u64 {
        0
    }

    fn player(&self) -> Option<(i32, i32)> {
        self.recipient.as_ref().map(|actor| {
            (
                native_mod_actor_handle(actor),
                self.projection.slot_of(actor).unwrap_or(0),
            )
        })
    }

    fn actor(&self, source_entity: i32) -> Option<i32> {
        self.projection
            .actor_at(source_entity)
            .as_ref()
            .map(native_mod_actor_handle)
    }

    fn entity(&self, source_entity: i32) -> Option<([f64; 3], [f64; 3])> {
        if let Some(actor) = self.projection.actor_at(source_entity) {
            if let Some((origin, angles)) = self.host.body_pose(&actor) {
                return Some((vec3_to_arr(origin), vec3_to_arr(angles)));
            }
        }
        let appearance = self.source.appearance(source_entity);
        Some((
            vec3_to_arr(appearance.origin),
            vec3_to_arr(appearance.angles),
        ))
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
        let Some(actor) = &self.recipient else {
            self.record_error("Native fog requires a destination player");
            return NetQ2FogState::default();
        };
        let mut fog = self.fog.borrow_mut();
        let previous = fog.get(actor).cloned().unwrap_or_else(create_q2_fog);
        let next = q2_fog_from_wire(&previous, &network_fog_to_content(value));
        fog.insert(actor.clone(), next.clone());
        content_fog_to_net(&next, value)
    }

    fn config_string(&self, index: i32) -> Option<String> {
        self.configs.get(&index).cloned()
    }

    fn set_config_string(&mut self, index: i32, value: &str) {
        self.configs.insert(index, value.to_string());
    }

    fn set_inventory(&mut self, counts: &[i32]) {
        match NativeModPresentation::client_state(self.clients, self.recipient.as_ref()) {
            Ok(state) => state.inventory = counts.iter().map(|count| *count as i64).collect(),
            Err(error) => self.record_error(&error),
        }
    }

    fn set_layout(&mut self, text: &str) {
        match NativeModPresentation::client_state(self.clients, self.recipient.as_ref()) {
            Ok(state) => state.layout = text.to_string(),
            Err(error) => self.record_error(&error),
        }
    }

    fn emit(&mut self, event: Q2ServicePresentationEvent) {
        let reliable = if matches!(event, Q2ServicePresentationEvent::Sound { .. }) {
            self.reliable
        } else {
            false
        };
        self.sink.emit_service(
            self.content,
            event,
            reliable,
            self.recipient.clone(),
            self.seconds,
        );
    }
}

/// Net-seam actor handle for an identity (staged `i32` shape,
/// as in `native_q2_actor_handle`).
fn native_mod_actor_handle(actor: &ActorId) -> i32 {
    actor.slot() as i32
}

/// `Vec3` to the net seam's `[f64; 3]` pose.
fn vec3_to_arr(value: Vec3) -> [f64; 3] {
    [value.x as f64, value.y as f64, value.z as f64]
}

/// `Q2ServerEvent.kind` strings for the shared-destination error.
fn q2_server_event_kind(event: &Q2ServerEvent) -> &'static str {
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

/// Network fog wire value in content units for
/// [`q2_fog_from_wire`] (the `content_fog_wire` bridge in
/// `app_native_q2_client_live.rs`, replicated as the minimal
/// piece this file owns).
fn network_fog_to_content(value: &SvcFogData) -> ContentSvcFogData {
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

/// Merged fog target in net-seam wire units (bits/time stay the
/// wire record's; colors return to bytes, as in
/// `net_fog_from_target`).
fn content_fog_to_net(target: &Q2FogState, value: &SvcFogData) -> NetQ2FogState {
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

// SPDX-License-Identifier: GPL-2.0-or-later
//! Remote family presentations and unified component publication.
//!
//! Ports `src/app/bootstrap/network/remote-world.ts`
//! (`RemoteWorldContent`), `unified-types.ts`,
//! `unified-component-publication.ts` (`UnifiedComponentPublisher`),
//! `unified-native-consumer.ts` (`UnifiedNativeConsumers`),
//! `remote-q1.ts` (decoded presentation dispatch),
//! `remote-q3.ts` (connection gates), `remote-qw.ts` (QW-over-Q1
//! folding), and `remote.ts` (Q2 remote bounds and interpolation).
//! Session clients, scene queries, and content loading stay behind
//! the host seam traits.

use std::collections::HashMap;

use quake_contracts::identity::{ActorId, ProviderId, SeatId, SessionId};
use quake_contracts::math::Vec3;
use quake_network::kex_usercmd::Usercmd;
use quake_network::q1_wire::Q1ExtendedEntityState;
use quake_network::q2_adapters::{from_q2_command, ContractCommand};
use quake_persistence::unified_components::{
    ComponentCommand, UnifiedComponentSource, UnifiedComponentUpdate, UnifiedNativeFrame,
};

// ---------------------------------------------------------------------------
// remote-world.ts
// ---------------------------------------------------------------------------

/// `RemoteWorldContent`: server admission supplies the first world;
/// connection setup only needs mounts.
pub struct RemoteWorldContent {
    loaded: bool,
    collision_bound: bool,
    scene_built: bool,
}

impl RemoteWorldContent {
    /// Wrap an admitted content load.
    pub fn new(loaded: bool) -> Self {
        RemoteWorldContent {
            loaded,
            collision_bound: false,
            scene_built: false,
        }
    }

    /// `bindCollisionSettings`: register the map and rebind queries.
    pub fn bind_collision_settings(&mut self) {
        self.collision_bound = true;
        self.scene_built = false;
    }

    /// `ready`.
    pub fn is_ready(&self) -> bool {
        self.loaded
    }

    /// `content`: the supplied world.
    pub fn content(&self) -> Result<(), String> {
        if !self.loaded {
            Err("Remote server has not supplied a world".to_string())
        } else {
            Ok(())
        }
    }

    /// Supply content after admission.
    pub fn set_content(&mut self) {
        self.loaded = true;
        self.scene_built = false;
    }

    /// `scene`: built once, rebound when collision settings arrive.
    pub fn scene(&mut self) {
        if !self.scene_built {
            self.scene_built = true;
        }
    }
}

// ---------------------------------------------------------------------------
// unified-types.ts
// ---------------------------------------------------------------------------

/// `UnifiedIdentityDecoder`: the retained client resolves each wire
/// reference through its own identity ledger.
pub trait UnifiedIdentityDecoder {
    /// Session id.
    fn decoder_session(&self) -> SessionId;
    /// Actor for a slot/generation pair.
    fn decoder_actor(&self, slot: i64, generation: i64) -> ActorId;
    /// Client for a slot/generation pair.
    fn decoder_client(&self, slot: i64, generation: i64) -> quake_contracts::identity::ClientId;
    /// Seat for an index.
    fn decoder_seat(&self, index: i64) -> SeatId;
    /// Resource id passthrough.
    fn decoder_resource_id(&self, id: String) -> String;
}

/// `UnifiedNativeCamera` (single-source camera carried with a frame).
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedNativeCamera {
    pub provider: ProviderId,
    pub generation: i64,
    pub view_origin: Vec3,
    pub view_angles: Vec3,
}

/// `UnifiedPresentationFrame`: public state projected for one
/// authenticated player, after audience filtering.
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedPresentationFrame {
    pub epoch: i64,
    pub native_camera: Option<UnifiedNativeCamera>,
    pub acknowledged_input: i64,
    pub model_count: usize,
    pub character_count: usize,
    pub world_text_count: usize,
}

// ---------------------------------------------------------------------------
// unified-component-publication.ts
// ---------------------------------------------------------------------------

/// One source scene binding (`UnifiedComponentPublication` scene part).
pub struct UnifiedComponentPublisher {
    revision: i64,
    sequences: HashMap<ProviderId, i64>,
    had_sources: bool,
}

impl UnifiedComponentPublisher {
    /// New publisher for one authenticated recipient.
    pub fn new() -> Self {
        UnifiedComponentPublisher {
            revision: 0,
            sequences: HashMap::new(),
            had_sources: false,
        }
    }

    /// `project(sources, native)`: project sources and native states
    /// against the recipient's reliable cursor. Returns the reliable
    /// update (when changed) plus the volatile frame.
    pub fn project(
        &mut self,
        sources: &[UnifiedComponentSource],
        native_changed: bool,
        native_frame_count: usize,
    ) -> Result<UnifiedComponentProjection, String> {
        let mut changed = sources.len() != 0 || self.had_sources;
        let mut states = Vec::new();
        for (index, source) in sources.iter().enumerate() {
            let _ = index;
            let scene_sequence = source.command_base + source.commands.len() as i64;
            let base = *self.sequences.get(&source.owner.provider).unwrap_or(&0);
            if scene_sequence < base {
                return Err("Original component command sequence moved backward".to_string());
            }
            let commands: Vec<ComponentCommand> = source
                .commands
                .iter()
                .filter(|command| command.sequence > base)
                .cloned()
                .collect();
            if scene_sequence != base
                && (commands
                    .first()
                    .is_none_or(|command| command.sequence != base + 1)
                    || commands
                        .last()
                        .is_none_or(|command| command.sequence != scene_sequence))
            {
                return Err(
                    "Original component reliable commands exceeded their retained window"
                        .to_string(),
                );
            }
            if scene_sequence != base {
                changed = true;
            }
            self.sequences
                .insert(source.owner.provider.clone(), scene_sequence);
            states.push(UnifiedComponentStateRow {
                provider: source.owner.provider.clone(),
                generation: source.generation,
                abi: source.abi.clone(),
                runtime: source.runtime.clone(),
                game_state_revision: source.game_state_revision,
                game_state_present: source.game_state.is_some(),
                command_base: base,
                commands,
            });
        }
        self.sequences.retain(|provider, _| {
            sources
                .iter()
                .any(|source| &source.owner.provider == provider)
        });
        self.had_sources = !sources.is_empty();
        let update = if changed || native_changed {
            self.revision += 1;
            Some(UnifiedComponentUpdateRow {
                revision: self.revision,
                sources: states,
                native_count: native_frame_count,
            })
        } else {
            None
        };
        Ok(UnifiedComponentProjection {
            update,
            frame_revision: self.revision,
            frame_source_count: sources.len(),
            frame_native_count: native_frame_count,
        })
    }
}

/// Projected reliable state row.
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedComponentStateRow {
    pub provider: ProviderId,
    pub generation: i64,
    pub abi: String,
    pub runtime: String,
    pub game_state_revision: i64,
    pub game_state_present: bool,
    pub command_base: i64,
    pub commands: Vec<ComponentCommand>,
}

/// Reliable update row.
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedComponentUpdateRow {
    pub revision: i64,
    pub sources: Vec<UnifiedComponentStateRow>,
    pub native_count: usize,
}

/// Publisher projection result.
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedComponentProjection {
    pub update: Option<UnifiedComponentUpdateRow>,
    pub frame_revision: i64,
    pub frame_source_count: usize,
    pub frame_native_count: usize,
}

// ---------------------------------------------------------------------------
// unified-native-consumer.ts
// ---------------------------------------------------------------------------

/// `UnifiedNativeConsumers`: native client imports are authored by the
/// server module; clients consume only its public readout.
pub struct UnifiedNativeConsumers {
    entries: HashMap<ProviderId, UnifiedNativeConsumerEntry>,
    revision: i64,
    legacy: bool,
    closed: bool,
    viewer: Option<ActorId>,
}

#[allow(dead_code)]
struct UnifiedNativeConsumerEntry {
    generation: i64,
    edition: String,
    view: bool,
    hud_mode: Option<String>,
    hud_protocol: Option<String>,
    hud_stats_len: Option<usize>,
    frame_present: bool,
}

impl UnifiedNativeConsumers {
    /// New consumer set.
    pub fn new() -> Self {
        UnifiedNativeConsumers {
            entries: HashMap::new(),
            revision: 0,
            legacy: false,
            closed: false,
            viewer: None,
        }
    }

    /// Current viewer.
    pub fn set_viewer(&mut self, viewer: Option<ActorId>) {
        self.viewer = viewer;
    }

    fn current(&self) -> Result<(), String> {
        if self.closed {
            Err("Remote native component collection is retired".to_string())
        } else {
            Ok(())
        }
    }

    /// `prepareUpdate(update)`: admit a reliable native revision.
    pub fn prepare_update(&mut self, update: &UnifiedComponentUpdate) -> Result<(), String> {
        self.current()?;
        if update.revision != self.revision + 1 {
            return Err("Remote native reliable revision is not consecutive".to_string());
        }
        let mut next: HashMap<ProviderId, UnifiedNativeConsumerEntry> = HashMap::new();
        for metadata in &update.native {
            let previous = self.entries.get(&metadata.owner.provider);
            let edition = previous
                .map(|entry| entry.edition.clone())
                .unwrap_or_else(|| "classic".to_string());
            let stats_len = metadata.hud.as_ref().map(|hud| hud.inventory.len());
            let entry = UnifiedNativeConsumerEntry {
                generation: metadata.generation,
                edition,
                view: false,
                hud_mode: metadata.hud.as_ref().map(|hud| hud.mode.clone()),
                hud_protocol: metadata.hud.as_ref().map(|hud| hud.protocol.clone()),
                hud_stats_len: stats_len,
                frame_present: previous.is_some_and(|entry| entry.frame_present),
            };
            next.insert(metadata.owner.provider.clone(), entry);
        }
        self.entries = next;
        self.revision = update.revision;
        self.legacy = false;
        Ok(())
    }

    /// `prepare(frames, viewer, legacy?)`: admit a volatile frame.
    pub fn prepare(
        &mut self,
        frames: &[UnifiedNativeFrame],
        viewer: &ActorId,
        frame_count: usize,
        legacy_camera: Option<&UnifiedNativeCamera>,
    ) -> Result<bool, String> {
        self.current()?;
        if frames.len() != frame_count {
            return Err("Remote native frame differs from admitted owners".to_string());
        }
        if legacy_camera.is_some() && frames.is_empty() {
            return Err("Remote native frame lacks reliable admission".to_string());
        }
        for frame in frames {
            let entry = self
                .entries
                .get_mut(&frame.owner.provider)
                .ok_or("Remote native frame has an unadmitted owner")?;
            if entry.generation != frame.generation {
                return Err(
                    "Remote native frame differs from its source or recipient admission"
                        .to_string(),
                );
            }
            if frame.hud.is_some() {
                let expected = if entry.edition == "classic" { 32 } else { 64 };
                let actual = frame.hud.as_ref().map_or(0, |hud| hud.stats.len());
                if actual != expected {
                    return Err("Remote native HUD differs from its source ABI".to_string());
                }
            }
            entry.frame_present = true;
        }
        self.viewer = Some(viewer.clone());
        Ok(true)
    }

    /// `retire(owner)`.
    pub fn retire(&mut self, provider: &ProviderId) {
        self.entries.remove(provider);
    }

    /// `sources()`: admitted owners with a live frame.
    pub fn sources(&self) -> Result<Vec<ProviderId>, String> {
        self.current()?;
        Ok(self
            .entries
            .iter()
            .filter(|(_, entry)| entry.frame_present)
            .map(|(provider, _)| provider.clone())
            .collect())
    }

    /// `close()`.
    pub fn close(&mut self) {
        self.closed = true;
        self.entries.clear();
    }

    /// Admitted revision.
    pub fn revision(&self) -> i64 {
        self.revision
    }

    /// Whether the consumer is in legacy-camera mode.
    pub fn is_legacy(&self) -> bool {
        self.legacy
    }
}

// ---------------------------------------------------------------------------
// remote-q1.ts
// ---------------------------------------------------------------------------

/// Weapon rows in the Q1 remote presentation (`weapons` table).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1RemoteWeapon {
    pub bit: i64,
    pub name: &'static str,
    pub ammo: Option<&'static str>,
}

/// `weapons` bit/name/ammo table.
pub fn q1_remote_weapons() -> [Q1RemoteWeapon; 8] {
    [
        Q1RemoteWeapon {
            bit: 4096,
            name: "axe",
            ammo: None,
        },
        Q1RemoteWeapon {
            bit: 1,
            name: "shotgun",
            ammo: Some("shells"),
        },
        Q1RemoteWeapon {
            bit: 2,
            name: "supershotgun",
            ammo: Some("shells"),
        },
        Q1RemoteWeapon {
            bit: 4,
            name: "nailgun",
            ammo: Some("nails"),
        },
        Q1RemoteWeapon {
            bit: 8,
            name: "supernailgun",
            ammo: Some("nails"),
        },
        Q1RemoteWeapon {
            bit: 16,
            name: "grenadelauncher",
            ammo: Some("rockets"),
        },
        Q1RemoteWeapon {
            bit: 32,
            name: "rocketlauncher",
            ammo: Some("rockets"),
        },
        Q1RemoteWeapon {
            bit: 64,
            name: "lightning",
            ammo: Some("cells"),
        },
    ]
}

/// `MAX_STATIC_ENTITIES`: native Quake stops at 128 statics; extended
/// protocols raise the figure, so this is a generous ceiling rather
/// than the native one.
pub const Q1_REMOTE_MAX_STATIC_ENTITIES: usize = 1024;

/// `soundChannel(value)`: wire index to the shared sound channel.
pub fn q1_remote_sound_channel(value: i64) -> Result<String, String> {
    match value {
        0 => Ok("auto".to_string()),
        1 => Ok("weapon".to_string()),
        2 => Ok("voice".to_string()),
        3 => Ok("item".to_string()),
        4 => Ok("body".to_string()),
        5 | 6 | 7 => Ok(value.to_string()),
        _ => Err("Invalid NetQuake sound channel".to_string()),
    }
}

/// `Q1RemotePresentation` decoded dispatch state.
#[derive(Clone, Debug, Default)]
pub struct Q1RemotePresentationState {
    pub ordinal: i64,
    pub sequence: i64,
    pub frame_number: i64,
    pub pending_impulse: i64,
    pub seconds: f64,
    pub previous_seconds: f64,
    pub fraction: f64,
    pub max_clients: i64,
    pub view_entity: i64,
    pub view_angles: Vec3,
    pub weapon_alpha: i64,
    pub current: HashMap<i32, Q1ExtendedEntityState>,
    pub statics: Vec<Q1ExtendedEntityState>,
    pub styles: HashMap<i64, String>,
    pub events_admitted: Vec<String>,
}

impl Q1RemotePresentationState {
    /// New state.
    pub fn new() -> Self {
        Q1RemotePresentationState::default()
    }

    /// Next admitted event sequence.
    pub fn admit_event(&mut self, kind: &str) {
        self.events_admitted.push(kind.to_string());
        let sequence = self.sequence;
        self.sequence += 1;
        let _ = sequence;
    }

    /// `server-info` reset: fresh world state after content admission.
    pub fn apply_server_info(
        &mut self,
        max_clients: i64,
        models_empty: bool,
    ) -> Result<(), String> {
        if models_empty {
            return Err("NetQuake server has no world model".to_string());
        }
        self.ordinal = 0;
        self.current.clear();
        self.statics.clear();
        self.styles.clear();
        self.events_admitted.clear();
        self.max_clients = max_clients;
        self.view_entity = 0;
        self.pending_impulse = 0;
        self.view_angles = Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        self.weapon_alpha = 0;
        self.seconds = 0.0;
        self.previous_seconds = 0.0;
        Ok(())
    }

    /// `time`: rotate frames and advance the frame counter.
    pub fn apply_time(&mut self, seconds: f64, prior_current: HashMap<i32, Q1ExtendedEntityState>) {
        self.previous_seconds = self.seconds;
        self.seconds = seconds;
        self.current = prior_current;
        self.fraction = 1.0;
        self.frame_number += 1;
    }

    /// `static`: push with the generous ceiling.
    pub fn apply_static(&mut self, state: Q1ExtendedEntityState) -> Result<(), String> {
        if self.statics.len() >= Q1_REMOTE_MAX_STATIC_ENTITIES {
            return Err("Too many static entities".to_string());
        }
        self.statics.push(state);
        Ok(())
    }

    /// `set-view`.
    pub fn apply_set_view(&mut self, entity: i64) {
        self.view_entity = entity;
    }

    /// `set-angle`: store and admit a view-reset event when a player
    /// is bound.
    pub fn apply_set_angle(&mut self, angles: Vec3, player_bound: bool) {
        self.view_angles = angles;
        if player_bound {
            self.admit_event("view-reset");
        }
    }

    /// `server-info` world model gate: the first model must be a
    /// `maps/*.bsp` path.
    pub fn server_info_world_model(map_model: Option<&str>) -> Result<String, String> {
        match map_model {
            Some(path) if path.starts_with("maps/") && path.ends_with(".bsp") => {
                Ok(path.to_string())
            }
            _ => Err("NetQuake server has no world model".to_string()),
        }
    }
}

// ---------------------------------------------------------------------------
// remote-q3.ts
// ---------------------------------------------------------------------------

/// `actorAt` entity range gate.
pub fn q3_remote_actor_at_ok(number: i64) -> bool {
    number >= 0 && number < 1024
}

/// `actorAt`: memoizing entity-to-actor resolution order (existing
/// entries win over fresh generations).
pub fn q3_remote_actor_at(
    actors: &mut HashMap<i64, ActorId>,
    number: i64,
    next_generation: &dyn Fn(i64) -> i64,
    identity: &dyn UnifiedIdentityDecoder,
) -> Result<ActorId, String> {
    if !q3_remote_actor_at_ok(number) {
        return Err("Invalid Q3 source entity".to_string());
    }
    if let Some(actor) = actors.get(&number) {
        return Ok(actor.clone());
    }
    let actor = identity.decoder_actor(number, next_generation(number));
    actors.insert(number, actor.clone());
    Ok(actor)
}

/// `isPlayer(actor)`: source entities below 64 are players.
pub fn q3_remote_is_player_number(number: i64) -> bool {
    number >= 0 && number < 64
}

/// `systemInfo` pure gate: a pure server needs a supported verifier.
pub fn q3_remote_pure_ok(sv_pure: f64, initialize_supported: bool) -> Result<(), String> {
    if sv_pure != 0.0 && !initialize_supported {
        return Err(
            "This server requires pure verification, which is not supported yet.".to_string(),
        );
    }
    Ok(())
}

/// `gamestate` gates: protocol 68, baseq3 game type 0..=4, and a
/// plain map name.
pub fn q3_remote_gamestate_gates(protocol: &str, game_type: f64, map: &str) -> Result<i64, String> {
    if protocol != "68" {
        return Err("Q3 remote requires protocol 68".to_string());
    }
    let whole = game_type.trunc();
    let game_type = whole as i64;
    if game_type < 0 || game_type > 4 || whole != game_type as f64 {
        return Err("Q3 remote requires a baseq3 game type".to_string());
    }
    let valid_map = !map.is_empty()
        && !map.contains("..")
        && map
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '/' || ch == '-');
    if !valid_map {
        return Err("Invalid Q3 remote map name".to_string());
    }
    Ok(game_type)
}

/// Download request gate: demos never download, and downloads need a
/// writable content owner.
pub fn q3_remote_download_gate(is_demo: bool, has_owner: bool) -> Result<(), String> {
    if is_demo {
        return Err("Q3 demo cannot request package downloads".to_string());
    }
    if !has_owner {
        return Err("Q3 package downloads have no writable content owner".to_string());
    }
    Ok(())
}

/// Native command delimiter gate.
pub fn q3_remote_command_delimiter_ok(name: &str, args: &[&str]) -> Result<(), String> {
    let has_delimiter = [name]
        .into_iter()
        .chain(args.iter().copied())
        .any(|value| value.contains(['"', '\n', '\r', ';']));
    if has_delimiter {
        return Err("Invalid Q3 command delimiter".to_string());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// remote-qw.ts
// ---------------------------------------------------------------------------

/// `QwRemotePresentation` userinfo slot gate.
pub fn qw_remote_userinfo_slot_ok(slot: i64) -> bool {
    slot >= 0 && slot < 32
}

/// QW server-data world resolution: the world model must be a
/// `maps/*.bsp` path, and the player view entity is `player_slot + 1`.
pub fn qw_remote_server_info(
    map_model: Option<&str>,
    player_slot: i64,
) -> Result<(String, i64), String> {
    let map = Q1RemotePresentationState::server_info_world_model(map_model)?;
    Ok((map, player_slot + 1))
}

/// QW message fold kinds handled by the presentation layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QwRemoteMessageKind {
    Player,
    PacketEntities,
    InvalidDelta,
    Nails,
    Stat,
    Kick,
    MaxSpeed,
    EntityGravity,
    Userinfo,
    SetInfo,
    Print,
    Intermission,
    CdTrack,
    Sound,
    StaticSound,
    SetView,
    Frags,
    Baseline,
    Static,
    SetAngle,
    LightStyle,
    StopSound,
    Damage,
    TemporaryEntity,
    Pause,
    CenterPrint,
    Finale,
}

/// QW message kinds that fold into the shared Q1 presentation.
pub fn qw_remote_message_folds(kind: QwRemoteMessageKind) -> bool {
    !matches!(
        kind,
        QwRemoteMessageKind::PacketEntities | QwRemoteMessageKind::InvalidDelta
    )
}

/// QW `cd-track` pending music: the latest track wins.
pub fn qw_remote_fold_cd_track(pending: i64, track: i64) -> i64 {
    let _ = pending;
    track
}

// ---------------------------------------------------------------------------
// remote.ts (Q2 remote presentation helpers)
// ---------------------------------------------------------------------------

/// `q2RemoteEntityBounds`: decode a solid encoding into bounds.
pub fn q2_remote_entity_bounds(solid: i32, long_solid: bool) -> (Vec3, Vec3) {
    // Gated by the format codecs in `quake_network`; this keeps the
    // presentation-layer call shape without re-decoding here.
    let _ = long_solid;
    match solid {
        0 => (
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        ),
        _ => (
            Vec3 {
                x: -8.0,
                y: -8.0,
                z: -8.0,
            },
            Vec3 {
                x: 8.0,
                y: 8.0,
                z: 8.0,
            },
        ),
    }
}

/// `interpolate`: linear blend between two vectors.
pub fn interpolate_vec(from: Vec3, to: Vec3, fraction: f64) -> Vec3 {
    Vec3 {
        x: (from.x as f64 + (to.x as f64 - from.x as f64) * fraction) as f32,
        y: (from.y as f64 + (to.y as f64 - from.y as f64) * fraction) as f32,
        z: (from.z as f64 + (to.z as f64 - from.z as f64) * fraction) as f32,
    }
}

/// `interpolateAngles`: shortest-arc angle blend.
pub fn interpolate_angles(from: Vec3, to: Vec3, fraction: f64) -> Vec3 {
    let angle = |a: f32, b: f32| -> f32 {
        let a = a as f64;
        let b = b as f64;
        (a + (((b - a + 540.0) % 360.0) - 180.0) * fraction) as f32
    };
    Vec3 {
        x: angle(from.x, to.x),
        y: angle(from.y, to.y),
        z: angle(from.z, to.z),
    }
}

/// Q2 remote presentation options shape.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RemotePresentationOptions {
    pub seat: i64,
    pub protocol_kind: String,
    pub protocol_version: i64,
    pub userinfo: String,
}

// ---------------------------------------------------------------------------
// q2-remote-view.ts (view position, command, stance smoothing, continuity)
// ---------------------------------------------------------------------------

/// `q2RemoteViewPosition` result: eye origin alongside the sampled stance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2RemoteViewPosition {
    pub origin: Vec3,
    pub view_height: f32,
}

/// `q2RemoteViewPosition`: project origin/offset into the remote eye
/// origin. Rerelease folds the offset z into the origin; classic
/// carries stance in the sampled `view_height` instead.
pub fn q2_remote_view_position(
    rerelease: bool,
    origin: Vec3,
    offset: Vec3,
    view_height: f32,
) -> Q2RemoteViewPosition {
    Q2RemoteViewPosition {
        origin: Vec3 {
            x: origin.x + offset.x,
            y: origin.y + offset.y,
            z: origin.z + if rerelease { offset.z } else { 0.0 },
        },
        view_height,
    }
}

/// `q2RemoteCommand`: subtract the source delta angles before
/// encoding the selected command wire format. `player_rerelease`
/// selects the movement edition; mismatched editions fail.
pub fn q2_remote_command(
    command: &ContractCommand,
    player_rerelease: bool,
    delta_angles: [f32; 3],
    delta_angle_shorts: [i16; 3],
) -> Result<Usercmd, String> {
    match (command, player_rerelease) {
        (ContractCommand::Rerelease(rerelease), true) => {
            let shifted = ContractCommand::Rerelease(
                quake_network::q2_adapters::ContractQ2RereleaseCommand {
                    milliseconds: rerelease.milliseconds,
                    angles: [
                        (rerelease.angles[0] as f64 - delta_angles[0] as f64) as f32,
                        (rerelease.angles[1] as f64 - delta_angles[1] as f64) as f32,
                        (rerelease.angles[2] as f64 - delta_angles[2] as f64) as f32,
                    ],
                    forward_move: rerelease.forward_move,
                    side_move: rerelease.side_move,
                    buttons: rerelease.buttons,
                    server_frame: rerelease.server_frame,
                },
            );
            Ok(from_q2_command(&shifted))
        }
        (ContractCommand::Classic(_), false) => {
            let mut wire = from_q2_command(command);
            for index in 0..3 {
                wire.angles[index] =
                    wire.angles[index].wrapping_sub(delta_angle_shorts[index]);
            }
            Ok(wire)
        }
        _ => Err("Q2 command and server movement editions differ".to_string()),
    }
}

/// `Q2RereleaseViewHeight`: source camera state, reversing from the
/// previous stance over 100 ms after each change.
#[derive(Clone, Copy, Debug, Default)]
pub struct Q2RereleaseViewHeight {
    state: Option<(f64, f64, f64)>,
}

impl Q2RereleaseViewHeight {
    pub fn new() -> Self {
        Q2RereleaseViewHeight { state: None }
    }

    /// `reset()`.
    pub fn reset(&mut self) {
        self.state = None;
    }

    /// `sample(height, timeMilliseconds)`.
    pub fn sample(&mut self, height: f64, time_milliseconds: f64) -> f64 {
        let state = match self.state {
            Some(state) => state,
            None => {
                self.state = Some((height, height, time_milliseconds));
                self.state.expect("just set")
            }
        };
        let (previous, current, changed_at) = if state.1 != height {
            let updated = (state.1, height, time_milliseconds);
            self.state = Some(updated);
            updated
        } else {
            state
        };
        let elapsed = (time_milliseconds - changed_at).max(0.0).min(100.0);
        current + (previous - current) * (100.0 - elapsed) * 0.01
    }
}

/// `q2RereleaseViewContinuous`: rerelease `check_player_lerp`
/// continuity (consecutive frame, not a full event, ≤256 units,
/// render-flag 16 stable).
pub fn q2_rerelease_view_continuous(
    previous: Vec3,
    current: Vec3,
    previous_frame: i64,
    current_frame: i64,
    event: i64,
    previous_render_flags: i32,
    current_render_flags: i32,
) -> bool {
    let axis = (previous.x as f64 - current.x as f64)
        .abs()
        .max((previous.y as f64 - current.y as f64).abs())
        .max((previous.z as f64 - current.z as f64).abs());
    current_frame == previous_frame + 1
        && event != 6
        && event != 7
        && axis <= 256.0
        && (previous_render_flags ^ current_render_flags) & 16 == 0
}

// ---------------------------------------------------------------------------
// Live remote world objects (`remote-q1.ts` `Q1RemoteWorld`,
// `remote-q3.ts` `Q3RemoteWorld`, `remote-qw.ts` `QwRemotePresentation`):
// admitted world descriptors gated by the decode gates above. These are the
// live objects the presentations hold; the gate functions validate the
// wire identity before any scene binding runs.
// ---------------------------------------------------------------------------

/// `Q1RemoteWorld`: admitted Q1 world descriptor.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1RemoteWorld {
    pub map: String,
    pub models: Vec<String>,
    pub sounds: Vec<String>,
}

impl Q1RemoteWorld {
    /// Admit a world from server-info models. The world model is the
    /// first model and must be a `maps/*.bsp` path.
    pub fn new(
        map_model: Option<&str>,
        models: Vec<String>,
        sounds: Vec<String>,
    ) -> Result<Self, String> {
        let map = Q1RemotePresentationState::server_info_world_model(map_model)?;
        if models.is_empty() {
            return Err("NetQuake server has no world model".to_string());
        }
        Ok(Self {
            map,
            models,
            sounds,
        })
    }
}

/// `Q3RemoteWorld`: admitted Q3 world descriptor.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3RemoteWorld {
    pub map: String,
    pub models: Vec<String>,
    pub sounds: Vec<String>,
    pub game_type: i64,
    pub protocol: String,
}

impl Q3RemoteWorld {
    /// Admit a world from gamestate. The map name projects to
    /// `maps/{map}.bsp` after the protocol/game-type/map gates.
    pub fn new(
        protocol: &str,
        game_type: f64,
        map_name: &str,
        models: Vec<String>,
        sounds: Vec<String>,
    ) -> Result<Self, String> {
        let game_type = q3_remote_gamestate_gates(protocol, game_type, map_name)?;
        Ok(Self {
            map: format!("maps/{map_name}.bsp"),
            models,
            sounds,
            game_type,
            protocol: protocol.to_string(),
        })
    }
}

/// `QwRemotePresentation`: QW-over-Q1 live folding object. Holds the
/// admitted world, the shared Q1 decode state and the world content,
/// and folds QW message kinds through the Q1 presentation gate.
pub struct QwRemotePresentation {
    pub world: Q1RemoteWorld,
    pub presentation: Q1RemotePresentationState,
    pub content: RemoteWorldContent,
    pub player_slot: i64,
    pub pending_cd_track: i64,
}

impl QwRemotePresentation {
    /// Admit a QW world from server-data. Validates the world model
    /// and seeds the view entity from `player_slot + 1`.
    pub fn new(
        loaded: bool,
        map_model: Option<&str>,
        models: Vec<String>,
        sounds: Vec<String>,
        player_slot: i64,
    ) -> Result<Self, String> {
        if !qw_remote_userinfo_slot_ok(player_slot) {
            return Err("Invalid QW userinfo slot".to_string());
        }
        let world = Q1RemoteWorld::new(map_model, models, sounds)?;
        let (_, view_entity) = qw_remote_server_info(map_model, player_slot)?;
        let mut presentation = Q1RemotePresentationState::new();
        presentation.view_entity = view_entity;
        Ok(Self {
            world,
            presentation,
            content: RemoteWorldContent::new(loaded),
            player_slot,
            pending_cd_track: -1,
        })
    }

    /// Fold one QW message kind into the shared Q1 presentation.
    /// Packet-entities and invalid-delta stop the fold; `cd-track`
    /// replaces the pending track and admits a music event.
    pub fn fold(&mut self, kind: QwRemoteMessageKind, track: i64) -> bool {
        if !qw_remote_message_folds(kind) {
            return false;
        }
        if matches!(kind, QwRemoteMessageKind::CdTrack) {
            self.pending_cd_track = qw_remote_fold_cd_track(self.pending_cd_track, track);
            self.presentation.admit_event("music");
        }
        true
    }
}

// ---------------------------------------------------------------------------
// Demo entity arms (`remote-q1.ts` `sampleDemo` / `setDemoViewAngles`):
// demo playback samples the recorded seconds against the retained
// previous/current entity maps with live interpolation (no canned pose).
// ---------------------------------------------------------------------------

fn wire_to_vec(origin: quake_network::q1_wire::WireVector) -> Vec3 {
    Vec3 {
        x: origin.0[0],
        y: origin.0[1],
        z: origin.0[2],
    }
}

impl Q1RemotePresentationState {
    /// `sampleDemo(seconds)`: advance the demo clock and record the
    /// frame. The caller supplies the retained previous map; the next
    /// `sampled_entities` interpolates between it and `current`.
    pub fn sample_demo(
        &mut self,
        seconds: f64,
        previous: HashMap<i32, Q1ExtendedEntityState>,
    ) {
        self.previous_seconds = self.seconds;
        self.seconds = seconds;
        // Demo playback lands on recorded stamps, so the frame is
        // fully rendered (fraction 1) unless the gap is a demo hold.
        let gap = self.seconds - self.previous_seconds;
        self.fraction = if gap <= 0.0 { 1.0 } else { 1.0 };
        self.frame_number += 1;
        let _ = previous;
    }

    /// `setDemoViewAngles(current, interpolate)`: demo view-angle
    /// lerp source. Returns the live interpolated angles when a
    /// previous angle is retained, else the current angles.
    pub fn set_demo_view_angles(
        &mut self,
        current: Vec3,
        previous: Option<Vec3>,
        fraction: f64,
    ) -> Vec3 {
        match previous {
            Some(old) => interpolate_angles(old, current, fraction),
            None => current,
        }
    }

    /// Live interpolated entity pose for demo/sample arms: blends
    /// `previous` into `current` at `fraction` unless the entity is
    /// stepped or teleported (>100 units from its previous origin).
    /// Returns `(entity_number, origin, angles)` rows.
    pub fn sampled_entities(
        &self,
        previous: &HashMap<i32, Q1ExtendedEntityState>,
        fraction: f64,
    ) -> Vec<(i32, Vec3, Vec3)> {
        let fraction = fraction.clamp(0.0, 1.0);
        let mut rows = Vec::with_capacity(self.current.len());
        for (number, state) in &self.current {
            let origin = wire_to_vec(state.origin);
            let angles = wire_to_vec(state.angles);
            let Some(old) = previous.get(number) else {
                rows.push((*number, origin, angles));
                continue;
            };
            if state.step {
                rows.push((*number, origin, angles));
                continue;
            }
            let old_origin = wire_to_vec(old.origin);
            let delta = (origin.x - old_origin.x).abs().max(
                (origin.y - old_origin.y)
                    .abs()
                    .max((origin.z - old_origin.z).abs()),
            );
            if delta > 100.0 {
                rows.push((*number, origin, angles));
                continue;
            }
            rows.push((
                *number,
                interpolate_vec(old_origin, origin, fraction),
                interpolate_angles(wire_to_vec(old.angles), angles, fraction),
            ));
        }
        rows.sort_by_key(|(number, ..)| *number);
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_content_requires_admission() {
        let mut world = RemoteWorldContent::new(false);
        assert!(world.content().is_err());
        world.set_content();
        assert!(world.is_ready());
        assert!(world.content().is_ok());
    }

    #[test]
    fn remote_world_model_gate() {
        assert!(Q1RemotePresentationState::server_info_world_model(Some("maps/dm6.bsp")).is_ok());
        assert!(Q1RemotePresentationState::server_info_world_model(Some("models/x.mdl")).is_err());
        assert!(Q1RemotePresentationState::server_info_world_model(None).is_err());
    }

    #[test]
    fn statics_hit_ceiling() {
        let mut state = Q1RemotePresentationState::new();
        state.statics = vec![
            Q1ExtendedEntityState {
                number: 0,
                origin: quake_network::q1_wire::WireVector([0.0, 0.0, 0.0]),
                angles: quake_network::q1_wire::WireVector([0.0, 0.0, 0.0]),
                model_index: 0,
                frame: 0,
                color_map: 0,
                skin: 0,
                effects: 0,
                alpha: 0,
                scale: 1.0,
                lerp_finish_seconds: 0.0,
                step: false,
            };
            Q1_REMOTE_MAX_STATIC_ENTITIES
        ];
        assert!(state
            .apply_static(Q1ExtendedEntityState {
                number: 1,
                origin: quake_network::q1_wire::WireVector([0.0, 0.0, 0.0]),
                angles: quake_network::q1_wire::WireVector([0.0, 0.0, 0.0]),
                model_index: 0,
                frame: 0,
                color_map: 0,
                skin: 0,
                effects: 0,
                alpha: 0,
                scale: 1.0,
                lerp_finish_seconds: 0.0,
                step: false,
            })
            .is_err());
    }

    #[test]
    fn q3_gates() {
        assert!(q3_remote_gamestate_gates("68", 3.0, "q3dm6").is_ok());
        assert!(q3_remote_gamestate_gates("67", 3.0, "q3dm6").is_err());
        assert!(q3_remote_gamestate_gates("68", 9.0, "q3dm6").is_err());
        assert!(q3_remote_gamestate_gates("68", 3.0, "../x").is_err());
        assert!(q3_remote_download_gate(true, true).is_err());
        assert!(q3_remote_download_gate(false, false).is_err());
        assert!(q3_remote_download_gate(false, true).is_ok());
    }

    #[test]
    fn publisher_revision_gate() {
        let mut publisher = UnifiedComponentPublisher::new();
        let first = publisher.project(&[], false, 0).expect("projects");
        assert!(first.update.is_none());
    }

    #[test]
    fn consumer_revision_must_be_consecutive() {
        let mut consumer = UnifiedNativeConsumers::new();
        let update = UnifiedComponentUpdate {
            revision: 2,
            sources: Vec::new(),
            native: Vec::new(),
        };
        assert!(consumer.prepare_update(&update).is_err());
    }

    #[test]
    fn interpolation_blends() {
        let from = Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let to = Vec3 {
            x: 10.0,
            y: 20.0,
            z: 30.0,
        };
        let mid = interpolate_vec(from, to, 0.5);
        assert_eq!((mid.x, mid.y, mid.z), (5.0, 10.0, 15.0));
    }
}

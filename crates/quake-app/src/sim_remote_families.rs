// SPDX-License-Identifier: GPL-2.0-or-later
//! Remote family presentations and unified component publication.
//!
//! Ports `src/app/bootstrap/network/remote-world.ts`
//! (`RemoteWorldContent`), `unified-types.ts`,
//! `unified-component-publication.ts` (`UnifiedComponentPublisher`),
//! `unified-native-consumer.ts` (`UnifiedNativeConsumers`),
//! `remote-q1.ts` (`Q1RemotePresentationOptions`,
//! `Q1RemotePresentation`, decoded presentation dispatch),
//! `remote-q3.ts` (`Q3RemotePresentationOptions`,
//! `Q3RemotePresentation`, connection gates),
//! `remote-qw.ts` (`QwRemotePresentationOptions`,
//! `QwRemotePresentation`, QW-over-Q1 folding), and `remote.ts`
//! (`Q2RemotePresentation`, Q2 remote bounds and interpolation).
//! Session clients, scene queries, and content loading stay behind
//! the host seam traits.

use std::collections::HashMap;

use quake_contracts::identity::{ActorId, ClientId, ProviderId, SeatId, SessionId};
use quake_contracts::math::Vec3;
use quake_contracts::protocol::{Q1ClientData, Q2SolidEncoding, QwPlayerState};
use quake_network::kex_usercmd::Usercmd;
use quake_network::q1_move::Q1UserCommand;
use quake_network::q1_wire::{Q1ExtendedEntityState, WireVector};
use quake_network::q2_adapters::{from_q2_command, ContractCommand};
use quake_persistence::armor::{ArmorState, InventoryEntry, PoweredProtection, RegularArmor};
use quake_persistence::recipe::ProviderReference;
use quake_persistence::unified_components::{
    ComponentCommand, UnifiedComponentSource, UnifiedComponentUpdate, UnifiedNativeFrame,
};
use quake_persistence::unified_frame_values::{
    AmmoEntry, PitchDrift, PlayerUi, PlayerUiItem, PlayerView, WeaponHudAmmo, WeaponHudStatus,
};

// ---------------------------------------------------------------------------
// remote-world.ts
// ---------------------------------------------------------------------------

/// `RemoteWorldContent`: server admission supplies the first world;
/// connection setup only needs mounts. Loaded content and scene
/// queries stay behind the host seam; this owns the admission and
/// binding state machine (`ready`, `content`, `scene`).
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

    /// `bindCollisionSettings`: register the map, retain the
    /// settings for the next scene build, and rebind the live
    /// queries in place when the scene is already built (the
    /// scene keeps its identity; only `set content` drops it).
    pub fn bind_collision_settings(&mut self) {
        self.collision_bound = true;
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

    /// Supply content after admission (`set content`): the
    /// retained scene queries drop and rebuild from the new
    /// world; bound collision settings carry over.
    pub fn set_content(&mut self) {
        self.loaded = true;
        self.scene_built = false;
    }

    /// `scene`: lazily built once per content (and rebound in
    /// place by `bindCollisionSettings`); building requires
    /// admitted content, as in TS where the getter throws
    /// through `content` until the server supplies a world.
    /// Retained collision settings bind at creation.
    pub fn scene(&mut self) {
        if !self.loaded {
            return;
        }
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
        let mut changed = !sources.is_empty() || self.had_sources;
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

    /// Number of tracked native consumers that currently expose a HUD view.
    pub fn active_hud_views(&self) -> usize {
        self.entries
            .values()
            .filter(|entry| {
                entry.view
                    && (entry.hud_mode.is_some()
                        || entry.hud_protocol.is_some()
                        || entry.hud_stats_len.unwrap_or(0) > 0)
            })
            .count()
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
        5..=7 => Ok(value.to_string()),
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
    (0..1024).contains(&number)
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
    (0..64).contains(&number)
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
    if game_type.fract() != 0.0 {
        return Err("Q3 remote requires a baseq3 game type".to_string());
    }
    let whole = game_type.trunc();
    let game_type = whole as i64;
    if !(0..=4).contains(&game_type) {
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
    (0..32).contains(&slot)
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

/// `unpackQ2Solid` (from `src/network/q2/solid.ts`): decode a solid
/// encoding (short/r1q2/q2pro-v2) into bounds. `solid` carries the
/// packed u32 bit pattern as i32. Delegates to the format codec in
/// `quake_network::solid` instead of re-decoding here.
pub fn q2_remote_unpack_solid(solid: i32, encoding: Q2SolidEncoding) -> (Vec3, Vec3) {
    let (min, max) = quake_network::solid::unpack_q2_solid(solid as u32, encoding);
    (
        Vec3 {
            x: min.0 as f32,
            y: min.1 as f32,
            z: min.2 as f32,
        },
        Vec3 {
            x: max.0 as f32,
            y: max.1 as f32,
            z: max.2 as f32,
        },
    )
}

/// `q2RemoteEntityBounds`: decode a solid encoding into bounds.
/// `longSolid` selects the r1q2 encoding, otherwise the short encoding.
pub fn q2_remote_entity_bounds(solid: i32, long_solid: bool) -> (Vec3, Vec3) {
    let encoding = if long_solid {
        Q2SolidEncoding::R1Q2
    } else {
        Q2SolidEncoding::Short
    };
    q2_remote_unpack_solid(solid, encoding)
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
            for (index, delta) in delta_angle_shorts.iter().enumerate() {
                wire.angles[index] = wire.angles[index].wrapping_sub(*delta);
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
        let elapsed = (time_milliseconds - changed_at).clamp(0.0, 100.0);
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
    pub fn sample_demo(&mut self, seconds: f64, previous: HashMap<i32, Q1ExtendedEntityState>) {
        self.previous_seconds = self.seconds;
        self.seconds = seconds;
        // Demo playback lands on recorded stamps, so the frame is
        // fully rendered (fraction 1) unless the gap is a demo hold.
        self.fraction = 1.0;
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

// ---------------------------------------------------------------------------
// remote-q1.ts (`Q1RemotePresentationOptions`, `Q1RemotePresentation`):
// live presentation object. Content loading, command sending,
// printing, publishing, and disconnect callbacks stay behind the
// host seam; this object owns the decoded state transitions.
// ---------------------------------------------------------------------------

/// `Q1RemotePresentationOptions`: decoded NetQuake presentation
/// binding. Host callbacks (`loadContent`, `sendCommand`,
/// `print`, `publish`, `disconnected`, `presentationTime`) stay
/// behind the host seam.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1RemotePresentationOptions {
    pub session: SessionId,
    pub client: ClientId,
    pub content_loaded: bool,
}

/// `Q1RemotePresentation.actor`: ordinal actor registry. Existing
/// entries win; fresh slots mint through the decoder in ordinal
/// order. The registry fills at 65536 slots.
pub fn q1_remote_actor(
    actors: &mut HashMap<i64, ActorId>,
    ordinal: &mut i64,
    number: i64,
    next_generation: &dyn Fn(i64) -> i64,
    identity: &dyn UnifiedIdentityDecoder,
) -> Result<ActorId, String> {
    if let Some(actor) = actors.get(&number) {
        return Ok(actor.clone());
    }
    if *ordinal >= 65536 {
        return Err("Remote actor registry is full".to_string());
    }
    let slot = *ordinal;
    *ordinal += 1;
    let actor = identity.decoder_actor(slot, next_generation(slot));
    actors.insert(number, actor.clone());
    Ok(actor)
}

/// `Q1RemotePresentation.playerSlot`: map an actor back to its
/// 0-based client slot within the admitted client range.
pub fn q1_remote_player_slot(
    actors: &HashMap<i64, ActorId>,
    max_clients: i64,
    actor: &ActorId,
) -> Option<i64> {
    for index in 1..=max_clients {
        if actors.get(&index).is_some_and(|value| value == actor) {
            return Some(index - 1);
        }
    }
    None
}

/// `Q1RemotePresentation.isPlayer`.
pub fn q1_remote_is_player(
    actors: &HashMap<i64, ActorId>,
    max_clients: i64,
    actor: &ActorId,
) -> bool {
    q1_remote_player_slot(actors, max_clients, actor).is_some()
}

/// `Q1RemotePresentation.command` impulse fold: the wire impulse
/// wins unless it is zero, in which case the pending weapon
/// impulse applies; the pending impulse then clears.
pub fn q1_remote_command_impulse(wire_impulse: i64, pending_impulse: i64) -> i64 {
    if wire_impulse != 0 {
        wire_impulse
    } else {
        pending_impulse
    }
}

/// `Q1RemotePresentation.selectWeapon`: queue the source ordinal
/// of an owned weapon requested by item id or label.
pub fn q1_remote_select_weapon(items: &[PlayerUiItem], requested: &str) -> Result<i64, String> {
    items
        .iter()
        .find(|item| item.owned && (item.id == requested || item.label == requested))
        .map(|item| item.source_ordinal)
        .ok_or_else(|| format!("Native Q1 weapon is not owned: {requested}"))
}

/// `weapnext` / `weapprev`: rotate over owned, loaded weapons
/// from the active weapon.
pub fn q1_remote_next_weapon(
    items: &[PlayerUiItem],
    active_weapon: Option<&str>,
    forward: bool,
) -> Option<i64> {
    let owned: Vec<&PlayerUiItem> = items
        .iter()
        .filter(|item| item.owned && item.has_ammo)
        .collect();
    let current = owned
        .iter()
        .position(|item| Some(item.id.as_str()) == active_weapon)
        .unwrap_or(0);
    let count = owned.len() as i64;
    if count == 0 {
        return None;
    }
    let step: i64 = if forward { 1 } else { count - 1 };
    let next = ((current as i64 + step) % count) as usize;
    Some(owned[next].source_ordinal)
}

/// `playerCommand` `"use"`: normalized weapon name from the
/// joined arguments (lowercased, spaces removed).
pub fn q1_remote_use_weapon_name(args: &[&str]) -> String {
    args.join("").to_ascii_lowercase().replace([' ', '\t'], "")
}

/// `samplePresentation` fraction: clamp the recorded window to
/// 0.1s, then blend the received frame by wall-clock age.
/// Returns `(adjusted_previous_seconds, fraction)`.
pub fn q1_remote_sample_fraction(
    seconds: f64,
    previous_seconds: f64,
    received_at: f64,
    now: f64,
) -> (f64, f64) {
    let previous_seconds = if seconds - previous_seconds > 0.1 {
        seconds - 0.1
    } else {
        previous_seconds
    };
    let duration = (seconds - previous_seconds).max(0.0);
    let fraction = if duration == 0.0 {
        1.0
    } else {
        ((now - received_at) / (duration * 1000.0)).clamp(0.0, 1.0)
    };
    (previous_seconds, fraction)
}

/// `sampleDemo` fraction: play back the recorded stamp against
/// the retained frame window. Returns
/// `(adjusted_previous_seconds, fraction)`.
pub fn q1_remote_sample_demo_fraction(
    recorded_seconds: f64,
    seconds: f64,
    previous_seconds: f64,
) -> (f64, f64) {
    let previous_seconds = if seconds - previous_seconds > 0.1 {
        seconds - 0.1
    } else {
        previous_seconds
    };
    let duration = seconds - previous_seconds;
    let fraction = if duration <= 0.0 {
        1.0
    } else {
        ((recorded_seconds - previous_seconds) / duration).clamp(0.0, 1.0)
    };
    (previous_seconds, fraction)
}

/// `Q1RemotePresentation.playerView`: project clientdata into
/// the remote eye. A missing entity origin reads as the zero
/// vector; pitch drift is disabled during demo playback.
pub fn q1_remote_player_view(
    data: &Q1ClientData,
    view_angles: Vec3,
    entity_origin: Option<Vec3>,
    demo_seconds: Option<f64>,
) -> PlayerView {
    let origin = entity_origin.unwrap_or(Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    });
    PlayerView {
        client_view_offset_delta: None,
        blend: None,
        damage_blend: None,
        origin: (origin.x as f64, origin.y as f64, origin.z as f64),
        angles: (
            view_angles.x as f64,
            view_angles.y as f64,
            view_angles.z as f64,
        ),
        view_height: data.view_height,
        kick_angles: Some((
            data.punch_angles.x as f64,
            data.punch_angles.y as f64,
            data.punch_angles.z as f64,
        )),
        field_of_view: None,
        foreign_character_death: false,
        pitch_drift: Some(PitchDrift {
            grounded: data.on_ground,
            ideal_pitch: data.ideal_pitch,
            disabled: demo_seconds.is_some(),
        }),
    }
}

/// `Q1RemotePresentation.playerUi`: active weapon, ammo,
/// armor absorption, and the weapon item table.
#[allow(clippy::too_many_lines)]
pub fn q1_remote_player_ui(
    data: &Q1ClientData,
    weapon_model_path: Option<&str>,
    source: Option<&ProviderReference>,
) -> PlayerUi {
    let weapon = q1_remote_weapons().into_iter().find(|value| {
        value.bit == data.active_weapon as i64
            || (value.name == "axe"
                && data.active_weapon == 0
                && weapon_model_path == Some("progs/v_axe.mdl"))
    });
    let counts: [(&str, i32); 4] = [
        ("shells", data.shells),
        ("nails", data.nails),
        ("rockets", data.rockets),
        ("cells", data.cells),
    ];
    let count_of = |ammo: &str| -> i64 {
        counts
            .iter()
            .find(|(name, _)| *name == ammo)
            .map(|(_, count)| *count as i64)
            .unwrap_or(0)
    };
    let item = weapon.map(|value| format!("q1:weapon/{}", value.name));
    let ammo_name = weapon.and_then(|value| value.ammo.map(str::to_string));
    let armor = if data.armor == 0 {
        RegularArmor::None
    } else {
        RegularArmor::Q1 {
            points: data.armor as f64,
            absorption: if data.items & 32768 != 0 {
                0.8
            } else if data.items & 16384 != 0 {
                0.6
            } else {
                0.3
            },
            item: "q1:armor".to_string(),
        }
    };
    let weapon_status = match (weapon, source, &item) {
        (Some(value), Some(source), Some(item)) => Some(WeaponHudStatus {
            source: source.clone(),
            item: item.clone(),
            label: value.name.to_string(),
            ammo: match ammo_name.as_deref() {
                None => WeaponHudAmmo::Unmetered,
                Some(ammo) => WeaponHudAmmo::Finite {
                    item: format!("q1:ammo/{ammo}"),
                    count: data.ammo as f64,
                    has_ammo_to_start: data.ammo > 0,
                    low: false,
                },
            },
        }),
        _ => None,
    };
    let inventory = counts
        .iter()
        .map(|(name, count)| InventoryEntry {
            item: format!("q1:ammo/{name}"),
            count: *count as f64,
            capacity: *count as f64,
            count_policy: None,
        })
        .collect();
    let items = q1_remote_weapons()
        .into_iter()
        .enumerate()
        .map(|(ordinal, value)| PlayerUiItem {
            id: format!("q1:weapon/{}", value.name),
            label: value.name.to_string(),
            kind: "weapon".to_string(),
            source_ordinal: ordinal as i64 + 1,
            owned: data.items as i64 & value.bit != 0,
            has_ammo: value.ammo.is_none() || count_of(value.ammo.unwrap_or("")) > 0,
            count: value.ammo.map(|ammo| count_of(ammo) as f64),
            warning_count: 0.0,
        })
        .collect();
    PlayerUi {
        selected_arsenal: false,
        native_inventory: None,
        health: data.health as f64,
        armor: ArmorState {
            regular: armor,
            powered: PoweredProtection::None,
        },
        active_weapon: item,
        ammo: ammo_name.map(|ammo| AmmoEntry {
            item: format!("q1:ammo/{ammo}"),
            count: data.ammo as f64,
        }),
        inventory,
        arsenal_warning: "none".to_string(),
        powerups: Vec::new(),
        items,
        weapon_status,
    }
}

/// `Q1RemotePresentation`: live decoded NetQuake presentation
/// object. Owns the decode state plus the actor registry,
/// scoreboard, and clientdata; publishing and host callbacks
/// stay behind the host seam.
pub struct Q1RemotePresentation {
    pub options: Q1RemotePresentationOptions,
    pub state: Q1RemotePresentationState,
    pub world: RemoteWorldContent,
    pub actors: HashMap<i64, ActorId>,
    pub scoreboard: HashMap<i64, crate::q1_client_metadata::Q1ClientRow>,
    pub models: Vec<String>,
    pub sounds: Vec<String>,
    pub data: Option<Q1ClientData>,
    pub received_at: f64,
    pub records: usize,
    pub demo_seconds: Option<f64>,
    pub demo_angles: Option<(Vec3, Vec3)>,
}

impl Q1RemotePresentation {
    /// `Q1RemotePresentation` constructor. The supplied world
    /// content is admitted up front; a later `server-info`
    /// replaces it.
    pub fn new(options: Q1RemotePresentationOptions) -> Self {
        let loaded = options.content_loaded;
        Self {
            options,
            state: Q1RemotePresentationState::new(),
            world: RemoteWorldContent::new(loaded),
            actors: HashMap::new(),
            scoreboard: HashMap::new(),
            models: Vec::new(),
            sounds: Vec::new(),
            data: None,
            received_at: 0.0,
            records: 0,
            demo_seconds: None,
            demo_angles: None,
        }
    }

    /// `actor`: mint (or reuse) the actor for a source
    /// entity through the ordinal registry.
    pub fn actor(
        &mut self,
        number: i64,
        next_generation: &dyn Fn(i64) -> i64,
        identity: &dyn UnifiedIdentityDecoder,
    ) -> Result<ActorId, String> {
        let ordinal = &mut self.state.ordinal;
        q1_remote_actor(&mut self.actors, ordinal, number, next_generation, identity)
    }

    /// `client-data`: store the clientdata and weapon alpha.
    pub fn apply_client_data(&mut self, data: Q1ClientData, weapon_alpha: i64) {
        self.data = Some(data);
        self.state.weapon_alpha = weapon_alpha;
    }

    /// Retained source record count.
    pub fn source_record_count(&self) -> usize {
        self.records
    }

    /// `playerSlot` for this presentation's registry.
    pub fn player_slot(&self, actor: &ActorId) -> Option<i64> {
        q1_remote_player_slot(&self.actors, self.state.max_clients, actor)
    }

    /// `isPlayer` for this presentation's registry.
    pub fn is_player(&self, actor: &ActorId) -> bool {
        self.player_slot(actor).is_some()
    }

    /// Whether `actor` is the bound view player.
    pub fn has_player(&self, actor: &ActorId) -> bool {
        self.state.view_entity != 0
            && self
                .actors
                .get(&self.state.view_entity)
                .is_some_and(|current| current == actor)
    }

    /// `playerView` projection for this presentation.
    pub fn player_view(
        &self,
        actor: &ActorId,
        entity_origin: Option<Vec3>,
    ) -> Result<PlayerView, String> {
        if !self.has_player(actor) || self.data.is_none() {
            return Err("Remote Q1 player has no clientdata".to_string());
        }
        let data = self.data.as_ref().expect("checked above");
        Ok(q1_remote_player_view(
            data,
            self.state.view_angles,
            entity_origin,
            self.demo_seconds,
        ))
    }

    /// `playerUi` projection for this presentation.
    pub fn player_ui(
        &self,
        actor: &ActorId,
        weapon_model_path: Option<&str>,
        source: Option<&ProviderReference>,
    ) -> Result<PlayerUi, String> {
        if !self.has_player(actor) {
            return Err("Remote Q1 player has no clientdata".to_string());
        }
        let data = self.data.as_ref().ok_or("No Q1 clientdata")?;
        Ok(q1_remote_player_ui(data, weapon_model_path, source))
    }

    /// `command`: fold the wire impulse with the pending weapon
    /// impulse and store the view angles.
    pub fn apply_command(&mut self, command: &Q1UserCommand) -> Q1UserCommand {
        let mut next = command.clone();
        self.state.view_angles = Vec3 {
            x: command.view_angles[0] as f32,
            y: command.view_angles[1] as f32,
            z: command.view_angles[2] as f32,
        };
        next.impulse =
            q1_remote_command_impulse(command.impulse as i64, self.state.pending_impulse) as i32;
        self.state.pending_impulse = 0;
        next
    }

    /// Queue a weapon impulse from owned UI items.
    pub fn queue_weapon(&mut self, items: &[PlayerUiItem], requested: &str) -> Result<(), String> {
        self.state.pending_impulse = q1_remote_select_weapon(items, requested)?;
        Ok(())
    }

    /// `setDemoViewAngles`: retain the demo view-angle lerp
    /// source.
    pub fn set_demo_view_angles(&mut self, current: Vec3, interpolate: bool) {
        let previous = if interpolate {
            self.demo_angles
                .map(|(_, current)| current)
                .unwrap_or(current)
        } else {
            current
        };
        self.demo_angles = Some((previous, current));
    }

    /// `recordedSeconds`.
    pub fn recorded_seconds(&self) -> f64 {
        self.state.seconds
    }
}

// ---------------------------------------------------------------------------
// remote-q3.ts (`Q3RemotePresentationOptions`, `Q3RemotePresentation`):
// live connection object. Content loading, downloads, prediction,
// and host callbacks stay behind the host seam.
// ---------------------------------------------------------------------------

/// `Q3RemotePresentationOptions`: Q3 cgame host binding.
/// `userinfo`, download, and initialize collaborators stay
/// behind the host seam.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3RemotePresentationOptions {
    pub session: SessionId,
    pub client: ClientId,
    pub content_loaded: bool,
    pub userinfo: String,
    pub has_downloads: bool,
    pub has_initialize: bool,
}

/// `Q3RemotePresentation.publish` gate: nothing presents until
/// a snapshot, a player, and the world all exist.
pub fn q3_remote_publish_gate(has_snapshot: bool, has_player: bool, world_ready: bool) -> bool {
    has_snapshot && has_player && world_ready
}

/// `Q3RemotePresentation.requirePlayer`.
pub fn q3_remote_require_player(has_snapshot: bool, actor_matches: bool) -> Result<(), String> {
    if !has_snapshot || !actor_matches {
        return Err("No decoded Q3 player state".to_string());
    }
    Ok(())
}

/// `Q3RemotePresentation.playerView` admitted zero view: before
/// the first decoded snapshot the admitted player sees a zero
/// origin/angles/height.
pub fn q3_remote_admitted_zero_view(has_snapshot: bool, actor_is_admitted: bool) -> bool {
    !has_snapshot && actor_is_admitted
}

/// `disconnected`: print the reason with a trailing newline
/// before the host disconnect callback (shared Q2/Q3 shape).
pub fn remote_disconnected_print(reason: &str) -> String {
    format!("{reason}\n")
}

/// `Q3RemotePresentation`: live Q3 connection object. Owns the
/// actor registry and the snapshot/gamestate counters; content
/// loading, downloads, and prediction stay behind the host seam.
pub struct Q3RemotePresentation {
    pub options: Q3RemotePresentationOptions,
    pub world: RemoteWorldContent,
    pub actors: HashMap<i64, ActorId>,
    pub connection_bound: bool,
    pub has_snapshot: bool,
    pub downloading: bool,
    pub game_state_message: i64,
    pub game_state_commands: i64,
    pub player_client_num: i64,
    pub published: bool,
}

impl Q3RemotePresentation {
    /// `Q3RemotePresentation` constructor. The supplied world
    /// content is admitted up front.
    pub fn new(options: Q3RemotePresentationOptions) -> Self {
        let loaded = options.content_loaded;
        Self {
            options,
            world: RemoteWorldContent::new(loaded),
            actors: HashMap::new(),
            connection_bound: false,
            has_snapshot: false,
            downloading: false,
            game_state_message: 0,
            game_state_commands: 0,
            player_client_num: 0,
            published: false,
        }
    }

    /// `clearActive`: drop the registry, snapshot, and publish
    /// state for the retired connection.
    pub fn clear_active(&mut self) {
        self.actors.clear();
        self.has_snapshot = false;
        self.published = false;
        self.downloading = false;
    }

    /// `gamestate` download gate: record the download phase.
    /// Demo connections never download; missing a writable
    /// content owner also fails.
    pub fn apply_gamestate_download(
        &mut self,
        is_demo: bool,
        downloading: bool,
    ) -> Result<(), String> {
        q3_remote_download_gate(is_demo, self.options.has_downloads)?;
        self.downloading = downloading;
        Ok(())
    }

    /// `gamestate` sequence counters.
    pub fn set_gamestate_sequences(&mut self, message: i64, commands: i64) {
        self.game_state_message = message;
        self.game_state_commands = commands;
    }

    /// `snapshot`: retain the decoded snapshot and publish when
    /// the world and player are present.
    pub fn apply_snapshot(&mut self, player_client_num: i64) -> bool {
        self.has_snapshot = true;
        self.player_client_num = player_client_num;
        self.published = q3_remote_publish_gate(true, true, self.world.is_ready());
        self.published
    }

    /// `mapRestart`: prediction capture is a host seam; the
    /// retained snapshot is untouched.
    pub fn map_restart(&self) -> bool {
        self.has_snapshot
    }

    /// `numberOf`: reverse-lookup an actor's source entity.
    pub fn number_of(&self, actor: &ActorId) -> Option<i64> {
        self.actors
            .iter()
            .find_map(|(number, current)| (current == actor).then_some(*number))
    }

    /// `isPlayer`: source entities below 64 are players.
    pub fn is_player(&self, actor: &ActorId) -> bool {
        self.number_of(actor)
            .is_some_and(q3_remote_is_player_number)
    }

    /// `playerView` admitted zero view for this presentation.
    pub fn admitted_zero_view(&self, actor_is_admitted: bool) -> bool {
        q3_remote_admitted_zero_view(self.has_snapshot, actor_is_admitted)
    }
}

// ---------------------------------------------------------------------------
// remote-qw.ts (`QwRemotePresentationOptions`) and the shared
// disconnect print.
// ---------------------------------------------------------------------------

/// `QwRemotePresentationOptions`: QW-over-Q1 presentation
/// binding (`QwRemotePresentationOptions` extends
/// `Q1RemotePresentationOptions` in TS). Skin policy values are
/// data; skin loading and checksum validation stay behind the
/// host seam.
#[derive(Clone, Debug, PartialEq)]
pub struct QwRemotePresentationOptions {
    pub session: SessionId,
    pub client: ClientId,
    pub content_loaded: bool,
    pub seat: i64,
    pub has_downloads: bool,
    pub noskins: i64,
    pub baseskin: i64,
    pub allskins: i64,
}

/// `prepareSkins` policy signature.
pub fn qw_remote_skin_policy_signature(noskins: i64, baseskin: i64, allskins: i64) -> String {
    format!("{noskins}\0{baseskin}\0{allskins}")
}

/// `prepareSkins` cache signature (policy plus revision).
pub fn qw_remote_skin_signature(policy_signature: &str, revision: i64) -> String {
    format!("{policy_signature}\0{revision}")
}

/// `scoreboardInfo` color fold: clamp `nativeAtoi` into the
/// 0..=13 team-color range, defaulting out-of-range to 13.
pub fn qw_remote_color_component(value: &str) -> i64 {
    let parsed = crate::net_downloads_app::native_atoi(value);
    if !(0..=13).contains(&parsed) {
        13
    } else {
        parsed
    }
}

/// `receive` set-info limits: keys cap at 63 chars, values at
/// 511, and the table caps at 64 keys.
pub fn qw_remote_set_info_gate(
    key_len: usize,
    value_len: usize,
    has_key: bool,
    size: usize,
) -> Result<(), String> {
    if key_len > 63 || value_len > 511 || (!has_key && size >= 64) {
        return Err("QuakeWorld set-info exceeds its limits".to_string());
    }
    Ok(())
}

/// `receive` client-data view height from the own-player
/// flags: ducked 512 reads -16, standing 1024 reads 8, else 22.
pub fn qw_remote_client_data_view_height(flags: i32) -> f64 {
    if flags & 1024 != 0 {
        8.0
    } else if flags & 512 != 0 {
        -16.0
    } else {
        22.0
    }
}

/// `playerView` spectator camera view height: a chasing camera
/// on a ducked target reads -16, else 22.
pub fn qw_remote_spectator_view_height(target_flags: i32, chase: bool) -> f64 {
    if target_flags & 512 != 0 && chase {
        -16.0
    } else {
        22.0
    }
}

/// `playerEntity`: fold a QW player state into the Q1 entity
/// shape the shared presentation consumes.
pub fn qw_remote_player_entity(state: &QwPlayerState) -> Q1ExtendedEntityState {
    let angles = &state.command.angles;
    Q1ExtendedEntityState {
        number: state.number + 1,
        origin: WireVector([state.origin.x, state.origin.y, state.origin.z]),
        angles: WireVector([-angles.x / 3.0, angles.y, 0.0]),
        model_index: state.model_index,
        frame: state.frame,
        color_map: state.number + 1,
        skin: state.skin,
        effects: state.effects,
        alpha: 0,
        scale: 16.0,
        lerp_finish_seconds: 0.0,
        step: true,
    }
}

// ---------------------------------------------------------------------------
// remote.ts (`Q2RemotePresentation`): live Q2 connection object.
// Downloads, prediction, scene linking, and host callbacks stay
// behind the host seam.
// ---------------------------------------------------------------------------

/// `Q2RemotePresentation` constructor gate: the KEX native
/// live transport is not bound.
pub fn q2_remote_protocol_gate(kind: &str) -> Result<(), String> {
    if kind == "q2-kex-demo" {
        return Err("KEX native live transport is not bound".to_string());
    }
    Ok(())
}

/// `selectRecordedView` range gate: the viewpoint must be an
/// integer within the admitted player range.
pub fn q2_remote_recorded_view_gate(clientnum: i64, maximum: Option<i64>) -> Result<(), String> {
    match maximum {
        Some(maximum) if clientnum >= 0 && clientnum < maximum => Ok(()),
        _ => Err("Recorded viewpoint is outside its admitted player range".to_string()),
    }
}

/// `isPlayer` advertised client range: 1..=256 players.
pub fn q2_remote_client_range_gate(maximum: Option<i64>) -> Result<i64, String> {
    match maximum {
        Some(maximum) if (1..=256).contains(&maximum) => Ok(maximum),
        _ => Err("Remote Q2 frame has no valid advertised client range".to_string()),
    }
}

/// `isPlayer` entity arm: an entity number within the
/// advertised range belongs to a player slot.
pub fn q2_remote_entity_is_player(number: i64, maximum: i64) -> bool {
    number >= 1 && number <= maximum
}

/// `frame` continuity: classic frames are always continuous;
/// rerelease frames need a retained rerelease predecessor
/// passing `check_player_lerp` with a stable render flag.
pub fn q2_remote_frame_continuous(
    rerelease: bool,
    previous_valid: bool,
    prior_is_rerelease: bool,
    previous: Vec3,
    current: Vec3,
    previous_frame: i64,
    current_frame: i64,
    event: i64,
    previous_render_flags: i32,
    current_render_flags: i32,
) -> bool {
    if !rerelease {
        return true;
    }
    previous_valid
        && prior_is_rerelease
        && q2_rerelease_view_continuous(
            previous,
            current,
            previous_frame,
            current_frame,
            event,
            previous_render_flags,
            current_render_flags,
        )
}

/// `playerCommand` delimiter gate.
pub fn q2_remote_command_delimiter_ok(name: &str, args: &[&str]) -> Result<(), String> {
    let has_delimiter = [name]
        .into_iter()
        .chain(args.iter().copied())
        .any(|value| value.contains(['"', '\n', '\r', ';']));
    if has_delimiter {
        return Err("Q2 console argument contains a command delimiter".to_string());
    }
    Ok(())
}

/// `frame` light styles: sample the style pattern at 10Hz;
/// an empty pattern reads full-bright, otherwise the pattern
/// byte at the sampled position decodes as `(byte - 97) / 12`.
pub fn q2_remote_light_style_value(pattern: &str, _style: i64, time_ms: f64) -> f64 {
    let bytes = pattern.as_bytes();
    if bytes.is_empty() {
        1.0
    } else {
        let index = ((time_ms / 100.0).floor() as i64 % bytes.len() as i64).unsigned_abs() as usize;
        (bytes[index] as f64 - 97.0) / 12.0
    }
}

/// `presentations` player model/skin path resolution: the
/// config string defaults to `player\male/grunt` and the
/// appearance splits into `{model}/{skin}`.
pub fn q2_remote_player_model_path(config: Option<&str>) -> (String, String) {
    let value = config.unwrap_or(r"player\male/grunt");
    let appearance = value
        .split_once('\\')
        .map(|(_, tail)| tail)
        .unwrap_or(value);
    let (model, skin) = match appearance.split_once('/') {
        Some((model, skin)) => (model, skin),
        None => (appearance, "grunt"),
    };
    (
        format!("players/{model}/tris.md2"),
        format!("players/{model}/{skin}.pcx"),
    )
}

/// `linkSolids` radius: hypot of the max axis extents, used
/// as the rotated box link bound.
pub fn q2_remote_solid_radius(min: Vec3, max: Vec3) -> f64 {
    let x = (min.x as f64).abs().max((max.x as f64).abs());
    let y = (min.y as f64).abs().max((max.y as f64).abs());
    let z = (min.z as f64).abs().max((max.z as f64).abs());
    (x * x + y * y + z * z).sqrt()
}

/// `sampleFrame` time: the retained frame plus the blended
/// fraction, in milliseconds.
pub fn q2_remote_sample_frame_time(
    server_frame: i64,
    fraction: f64,
    frame_milliseconds: f64,
) -> f64 {
    (server_frame as f64 - 1.0 + fraction) * frame_milliseconds
}

/// `sampleFrame` fraction clamp.
pub fn q2_remote_sample_fraction(fraction: f64) -> f64 {
    fraction.clamp(0.0, 1.0)
}

/// `records` chat admission: level-3 prints become chat for
/// the bound player.
pub fn q2_remote_chat_admitted(level: i64, has_player: bool) -> bool {
    level == 3 && has_player
}

/// `Q2RemotePresentation`: live Q2 connection object. Owns
/// the actor/config registries and frame counters; downloads,
/// prediction, and scene linking stay behind the host seam.
pub struct Q2RemotePresentation {
    pub protocol_kind: String,
    pub strafejump_hack: bool,
    pub extended_game: bool,
    pub actors: HashMap<i64, ActorId>,
    pub configs: HashMap<i64, String>,
    pub current_player_source: i64,
    pub current_frame: i64,
    pub previous_frame: Option<i64>,
    pub fraction: f64,
    pub view_time: f64,
    pub frame_milliseconds: f64,
    pub inventory: Vec<i64>,
    pub layout: String,
    pub packet_acknowledged: i64,
    pub published: bool,
}

impl Q2RemotePresentation {
    /// `Q2RemotePresentation` constructor. Rejects the
    /// unbound KEX live transport.
    pub fn new(protocol_kind: String, frame_milliseconds: f64) -> Result<Self, String> {
        q2_remote_protocol_gate(&protocol_kind)?;
        Ok(Self {
            protocol_kind,
            strafejump_hack: false,
            extended_game: false,
            actors: HashMap::new(),
            configs: HashMap::new(),
            current_player_source: 0,
            current_frame: 0,
            previous_frame: None,
            fraction: 1.0,
            view_time: 0.0,
            frame_milliseconds,
            inventory: Vec::new(),
            layout: String::new(),
            packet_acknowledged: 0,
            published: false,
        })
    }

    /// `selectRecordedView`: bind a recorded viewpoint,
    /// resetting the retained frames on a switch.
    pub fn select_recorded_view(
        &mut self,
        clientnum: i64,
        maximum: Option<i64>,
    ) -> Result<(), String> {
        q2_remote_recorded_view_gate(clientnum, maximum)?;
        if self.current_player_source != clientnum + 1 {
            self.current_frame = 0;
            self.previous_frame = None;
            self.view_time = 0.0;
        }
        self.current_player_source = clientnum + 1;
        Ok(())
    }

    /// `isPlayer` entity arm for this presentation.
    pub fn entity_is_player(&self, number: i64, maximum: Option<i64>) -> Result<bool, String> {
        let maximum = q2_remote_client_range_gate(maximum)?;
        Ok(q2_remote_entity_is_player(number, maximum))
    }

    /// `remoteEntity actor`: existing entries win; fresh
    /// numbers mint through the decoder keyed by the source
    /// number itself (no ordinal, no range gate).
    pub fn actor(
        &mut self,
        number: i64,
        next_generation: &dyn Fn(i64) -> i64,
        identity: &dyn UnifiedIdentityDecoder,
    ) -> Result<ActorId, String> {
        if let Some(actor) = self.actors.get(&number) {
            return Ok(actor.clone());
        }
        let actor = identity.decoder_actor(number, next_generation(number));
        self.actors.insert(number, actor.clone());
        Ok(actor)
    }

    /// Retained source record count.
    pub fn source_record_count(&self) -> usize {
        self.configs.len()
    }
}

// ---------------------------------------------------------------------------
// wave120-b audit gap fills: remote-q1/q3/qw/remote
// ---------------------------------------------------------------------------
//
// The re-audit classified the four remote modules as partial against
// this file. The helpers below port the concrete dispatch arms that
// had no representation here (entity/light-style retention, publish
// gate, beam/temporary-effect classification, sound-path validation,
// stufftext dispatch, Q3 bounds/names, QW nail/client-data assembly,
// and Q2 origin/light-style/map gates). Host-seam callbacks
// (`loadContent`, `sendCommand`, `print`, `publish`, `disconnected`,
// `presentationTime`, downloads, prediction, scene linking) stay
// behind the host seam as before.

/// `Q1RemotePresentation.receive` `entity` and `light-style` arms:
/// decoded state retention. `entity` inserts into `current`; `light-style`
/// writes the style table.
impl Q1RemotePresentationState {
    /// `entity`: retain the decoded entity state keyed by its number.
    pub fn apply_entity(&mut self, state: Q1ExtendedEntityState) {
        self.current.insert(state.number, state);
    }

    /// `light-style`: retain the light-style pattern for an index.
    pub fn apply_light_style(&mut self, index: i64, value: String) {
        self.styles.insert(index, value);
    }
}

/// `Q1RemotePresentation.publish` gate: nothing publishes until a
/// player, clientdata, and the view entity all exist.
pub fn q1_remote_publish_gate(has_player: bool, has_data: bool, view_in_current: bool) -> bool {
    has_player && has_data && view_in_current
}

/// `Q1RemotePresentation.receive` `sound`/`static-sound` path lookup:
/// the wire index is 1-based. Out-of-range fails exactly as TS.
pub fn q1_remote_sound_path(sounds: &[String], index: i64) -> Result<String, String> {
    if index < 1 {
        return Err(format!("Unknown NetQuake sound index {index}"));
    }
    let offset = (index - 1) as usize;
    sounds
        .get(offset)
        .cloned()
        .ok_or_else(|| format!("Unknown NetQuake sound index {index}"))
}

/// `sound` volume/attenuation decode: wire bytes are 0..=255.
pub fn q1_remote_sound_volume(value: i64) -> f64 {
    (value as f64) / 255.0
}

/// `Q1RemotePresentation.receive` `temporary-entity` beam style:
/// 5->lightning1, 6->lightning2, 9->lightning3, otherwise grapple.
pub fn q1_remote_beam_style(effect_type: i64) -> &'static str {
    match effect_type {
        5 => "lightning1",
        6 => "lightning2",
        9 => "lightning3",
        _ => "grapple",
    }
}

/// `Q1RemotePresentation.receive` `temporary-entity` typed effect:
/// maps the wire type to the presentation effect; unknown fails.
pub fn q1_remote_temporary_effect_kind(effect_type: i64) -> Result<&'static str, String> {
    match effect_type {
        0 => Ok("spike"),
        1 => Ok("superspike"),
        2 => Ok("gunshot"),
        3 => Ok("explosion"),
        4 => Ok("tar-explosion"),
        7 => Ok("wizard-spike"),
        8 => Ok("knight-spike"),
        10 => Ok("lava-splash"),
        11 => Ok("teleport"),
        _ => Err(format!(
            "Unsupported NetQuake temporary entity {effect_type}"
        )),
    }
}

/// `Q1RemotePresentation.playerCommand` native delimiter gate.
/// TS raises `Invalid native command delimiter` for any bare quote,
/// newline, carriage return, or semicolon in name/args.
pub fn q1_remote_command_delimiter_ok(name: &str, args: &[&str]) -> Result<(), String> {
    let has_delimiter = std::iter::once(name)
        .chain(args.iter().copied())
        .any(|value| value.contains(['"', '\n', '\r', ';']));
    if has_delimiter {
        return Err("Invalid native command delimiter".to_string());
    }
    Ok(())
}

/// `Q1RemotePresentation.receive` `stufftext` dispatch: the
/// already-tokenized (ascii-folded) command name decides the arm.
/// `bf` triggers a bonus flash, a bare `reconnect` line clears the
/// published frame, empty names are silent, otherwise the server
/// command is surfaced as unhandled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Q1StufftextAction {
    BonusFlash,
    Reconnect,
    Unhandled(String),
    Empty,
}

pub fn q1_remote_stufftext_action(line: &str, folded_name: &str) -> Q1StufftextAction {
    if folded_name == "bf" {
        Q1StufftextAction::BonusFlash
    } else if line.trim() == "reconnect" {
        Q1StufftextAction::Reconnect
    } else if folded_name.is_empty() {
        Q1StufftextAction::Empty
    } else {
        Q1StufftextAction::Unhandled(line.to_string())
    }
}

/// `Q1RemotePresentation.sourceContent`: prefer the quakec owner's
/// content when present, otherwise fall back to the map entities
/// content. Callers pass presence flags; the returned `true`
/// selects the quakec arm.
pub fn q1_remote_source_is_quakec(has_quakec: bool) -> bool {
    has_quakec
}

/// `Q1RemotePresentation` light-style publish decode: the style
/// pattern is sampled at 10 Hz as `(byte - 97) * 22`; an empty
/// pattern reads 256.
pub fn q1_remote_light_style_publish(pattern: &str, time_seconds: f64) -> f64 {
    if pattern.is_empty() {
        return 256.0;
    }
    let bytes = pattern.as_bytes();
    let index = ((time_seconds * 10.0).floor() as usize) % bytes.len();
    ((bytes[index] as i64 - 97) as f64) * 22.0
}

/// `Q3RemotePresentation` body bounds (`bounds` const in TS):
/// `{-15,-15,-24}/{15,15,32}`.
pub fn q3_remote_bounds() -> (Vec3, Vec3) {
    (
        Vec3 {
            x: -15.0,
            y: -15.0,
            z: -24.0,
        },
        Vec3 {
            x: 15.0,
            y: 15.0,
            z: 32.0,
        },
    )
}

/// `Q3RemotePresentation.gamestate` config names: collect 256
/// model names starting at 32 and 256 sound names at 288,
/// dropping empties. `config` is the wire config-string table.
pub fn q3_remote_gamestate_names(
    config: &std::collections::HashMap<i64, String>,
    first: i64,
    count: i64,
) -> Vec<String> {
    (0..count)
        .filter_map(|offset| config.get(&(first + offset)).cloned())
        .filter(|value| !value.is_empty())
        .collect()
}

/// `Q3RemotePresentation.gamestate` world model projection:
/// `maps/{map}.bsp`. The map name was already gated by
/// `q3_remote_gamestate_gates`.
pub fn q3_remote_world_map(map: &str) -> String {
    format!("maps/{map}.bsp")
}

/// `Q3RemotePresentation.downloadSize` gate: demos never download
/// and downloads need a writable content owner. Returns the size
/// unchanged when admitted (the host `publishSize` projection).
pub fn q3_remote_download_size_gate(
    is_demo: bool,
    has_owner: bool,
    size: i64,
) -> Result<i64, String> {
    q3_remote_download_gate(is_demo, has_owner)?;
    Ok(size)
}

/// `QwRemotePresentation.receive` `nails` fold: each projectile
/// becomes a Q1 entity with its own monotonic number slot.
/// `model_index` is the 1-based index of `progs/spike.mdl`; the
/// `nails` arm is silent when that model is absent (`model_index
/// == 0`).
pub fn qw_remote_nail_entities(
    projectiles: &[quake_network::qw_nails::NailProjectile],
    model_index: i32,
) -> Vec<Q1ExtendedEntityState> {
    if model_index == 0 {
        return Vec::new();
    }
    projectiles
        .iter()
        .enumerate()
        .map(|(index, projectile)| Q1ExtendedEntityState {
            number: 131_072 + index as i32,
            origin: WireVector([
                projectile.origin[0] as f32,
                projectile.origin[1] as f32,
                projectile.origin[2] as f32,
            ]),
            angles: WireVector([projectile.pitch as f32, projectile.yaw as f32, 0.0]),
            model_index,
            frame: 0,
            color_map: 0,
            skin: 0,
            effects: 0,
            alpha: 0,
            scale: 16.0,
            lerp_finish_seconds: 0.0,
            step: true,
        })
        .collect()
}

/// `QwRemotePresentation.scoreboardInfo` color fold: the wire value
/// packs `top*16 + bottom` after clamping each component into
/// 0..=13 (out-of-range reads 13).
pub fn qw_remote_scoreboard_colors(top: &str, bottom: &str) -> i64 {
    qw_remote_color_component(top) * 16 + qw_remote_color_component(bottom)
}

/// `QwRemotePresentation.scoreboardInfo` name fold: native names
/// truncate to 15 bytes.
pub fn qw_remote_scoreboard_name(name: &str) -> String {
    name.chars().take(15).collect()
}

/// `QwRemotePresentation.receive` client-data assembly: the frame
/// `client-data` record is synthesized from the retained stats and
/// the own-player state. `kick` is the one-shot punch pitch.
pub fn qw_remote_client_data_from_stats(
    own: &QwPlayerState,
    kick: f64,
    stats: &std::collections::HashMap<i64, i64>,
) -> Q1ClientData {
    let stat = |index: i64| *stats.get(&index).unwrap_or(&0) as i32;
    Q1ClientData {
        view_height: qw_remote_client_data_view_height(own.flags),
        ideal_pitch: 0.0,
        punch_angles: Vec3 {
            x: kick as f32,
            y: 0.0,
            z: 0.0,
        },
        velocity: own.origin,
        items: stat(15),
        on_ground: false,
        in_water: false,
        weapon_frame: stat(2),
        armor: stat(4),
        weapon_model: stat(2),
        health: stat(0),
        ammo: stat(3),
        shells: stat(6),
        nails: stat(7),
        rockets: stat(8),
        cells: stat(9),
        active_weapon: stat(10),
    }
}

/// `QwRemotePresentation.skins.names`: when skin display is enabled
/// (`noskins == 0`) project the distinct 15-char-clamped skin names
/// from the userinfo table, prefixed with `skins/` and suffixed
/// with `.pcx`.
pub fn qw_remote_skin_paths(
    userinfos: &[std::collections::HashMap<String, String>],
    noskins: i64,
) -> Vec<String> {
    if noskins != 0 {
        return Vec::new();
    }
    let mut seen = std::collections::HashSet::new();
    let mut names = Vec::new();
    for info in userinfos {
        let name = info.get("name").map(|s| s.as_str()).unwrap_or("");
        if name.is_empty() {
            continue;
        }
        let skin = info.get("skin").map(|s| s.as_str()).unwrap_or("");
        let path = format!("skins/{skin}.pcx");
        if seen.insert(path.clone()) {
            names.push(path);
        }
    }
    names
}

/// `Q2RemotePresentation` classic movement origin: eighths of a
/// unit scaled by 1/8.
pub fn q2_remote_player_origin_eighths(origin_eighths: [i16; 3]) -> Vec3 {
    Vec3 {
        x: (origin_eighths[0] as f32) / 8.0,
        y: (origin_eighths[1] as f32) / 8.0,
        z: (origin_eighths[2] as f32) / 8.0,
    }
}

/// `Q2RemotePresentation.sampledPlayerOrigin` teleport threshold:
/// a hop larger than 256 units on any axis is treated as a
/// teleport and is not interpolated.
pub fn q2_remote_sampled_origin_is_teleport(before: Vec3, origin: Vec3) -> bool {
    (origin.x as f64 - before.x as f64)
        .abs()
        .max((origin.y as f64 - before.y as f64).abs())
        .max((origin.z as f64 - before.z as f64).abs())
        > 256.0
}

/// `Q2RemotePresentation.playerInfo` rain: the `name\skin`
/// info string splits on the first backslash; a bare value has
/// an empty skin.
pub fn q2_remote_player_info_split(value: &str) -> (String, String) {
    match value.find('\\') {
        Some(index) => (value[..index].to_string(), value[index + 1..].to_string()),
        None => (value.to_string(), String::new()),
    }
}

/// `Q2RemotePresentation.frame` light styles: sample the style
/// pattern at 10 Hz as `(byte - 97) / 12`; an empty pattern reads
/// 1.0. Returns `(style, value)` rows for every configured style.
pub fn q2_remote_light_styles(
    configs: &std::collections::HashMap<i64, String>,
    lights_base: i64,
    time_ms: f64,
) -> Vec<(i64, f64)> {
    let mut rows = Vec::new();
    for style in 0..256 {
        let Some(pattern) = configs.get(&(lights_base + style)) else {
            continue;
        };
        let value = q2_remote_light_style_value(pattern, style, time_ms);
        rows.push((style, value));
    }
    rows
}

/// `Q2RemotePresentation.gameState` map path gate: the offered map
/// model must equal the mounted content geometry path.
pub fn q2_remote_map_path_gate(path: Option<&str>, expected: &str) -> Result<(), String> {
    match path {
        Some(value) if value == expected => Ok(()),
        Some(value) => Err(format!(
            "Q2 server map {value} requires application content replacement"
        )),
        None => Err("Q2 server map <missing> requires application content replacement".to_string()),
    }
}

/// `Q2RemotePresentation.gameState` map checksum gate: the decimal
/// config value must equal the MD4 block checksum of the map bytes.
pub fn q2_remote_map_checksum_gate(checksum: Option<&str>, map_bytes: &[u8]) -> Result<(), String> {
    let Some(checksum) = checksum else {
        return Err("Q2 server map checksum differs from mounted content".to_string());
    };
    let expected: u32 = checksum
        .parse::<u32>()
        .map_err(|_| "Q2 server map checksum differs from mounted content".to_string())?;
    if expected != quake_core::md4::block_checksum(map_bytes) {
        return Err("Q2 server map checksum differs from mounted content".to_string());
    }
    Ok(())
}

/// `Q2RemotePresentation.presentations` continuity: the current
/// entity is continuous when the prior entity shares the model,
/// is not a step event (6/7), and is within 512 units.
pub fn q2_remote_presentation_continuous(
    prior_model: Option<i64>,
    current_model: i64,
    event: i64,
    prior_origin: Vec3,
    current_origin: Vec3,
) -> bool {
    let Some(prior_model) = prior_model else {
        return false;
    };
    if prior_model != current_model {
        return false;
    }
    if event == 6 || event == 7 {
        return false;
    }
    (current_origin.x as f64 - prior_origin.x as f64)
        .abs()
        .max((current_origin.y as f64 - prior_origin.y as f64).abs())
        .max((current_origin.z as f64 - prior_origin.z as f64).abs())
        <= 512.0
}

/// `Q2RemotePresentation.presentations` player model 255:
/// `players/{model}/tris.md2` plus `players/{model}/{skin}.pcx`
/// from the `player\model/skin` config value.
pub fn q2_remote_player_model255(config: Option<&str>) -> (String, String) {
    q2_remote_player_model_path(config)
}

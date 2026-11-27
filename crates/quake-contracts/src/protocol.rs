// SPDX-License-Identifier: GPL-2.0-or-later
//! Wire protocol command shapes.
//! Port of `src/contracts/protocol.ts`.
//!
//! `NetworkEvent` already lives in [`crate::session`]; the
//! snapshot/entity types below complete this file's surface.

use crate::content::{CharacterSelection, ExecutableRecipe, ProviderReference};
use crate::gameplay::ArsenalIntent;
use crate::identity::ProviderId;
use crate::math::Vec3;
use crate::presentation::PresentationOwner;

/// `AngleWords` in `src/contracts/protocol.ts`.
pub type AngleWords = [i32; 3];

/// Unified user command across families (`UserCommand` in
/// `src/contracts/protocol.ts`); the kind tag selects the bounds the
/// transport must satisfy.
#[derive(Clone, Debug, PartialEq)]
pub enum UnifiedUserCommand {
    Q1Netquake(Q1UserCommand),
    Q1Quakeworld(QwUserCommand),
    Q2Classic(Q2UserCommand),
    Q2Rerelease(Q2RereleaseUserCommand),
    Q3(Q3UserCommand),
}

/// `unifiedCommandInBounds` in
/// `src/app/bootstrap/network/unified-control.ts`: every movement field
/// satisfies the authoritative provider for its family.
pub fn unified_command_in_bounds(command: &UnifiedUserCommand) -> bool {
    fn duration(milliseconds: f64) -> bool {
        milliseconds.fract() == 0.0 && (0.0..=255.0).contains(&milliseconds)
    }
    match command {
        UnifiedUserCommand::Q3(q3) => [q3.forward_move, q3.right_move, q3.up_move]
            .iter()
            .all(|axis| axis.fract() == 0.0 && *axis >= -128.0 && *axis <= 127.0),
        UnifiedUserCommand::Q1Quakeworld(qw) => duration(qw.milliseconds),
        UnifiedUserCommand::Q2Classic(q2) => duration(q2.milliseconds),
        UnifiedUserCommand::Q2Rerelease(rerelease) => duration(rerelease.milliseconds),
        UnifiedUserCommand::Q1Netquake(_) => true,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q1UserCommand {
    pub acknowledged_server_time_seconds: f64,
    pub view_angles: Vec3,
    pub forward_move: f64,
    pub side_move: f64,
    pub up_move: f64,
    pub buttons: f64,
    pub impulse: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QwUserCommand {
    pub milliseconds: f64,
    pub angles: Vec3,
    pub forward_move: f64,
    pub side_move: f64,
    pub up_move: f64,
    pub buttons: f64,
    pub impulse: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q2UserCommand {
    pub milliseconds: f64,
    pub angle_shorts: AngleWords,
    pub forward_move: f64,
    pub side_move: f64,
    pub up_move: f64,
    pub buttons: f64,
    pub impulse: f64,
    pub light_level: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseUserCommand {
    pub milliseconds: f64,
    pub angles: Vec3,
    pub forward_move: f64,
    pub side_move: f64,
    pub buttons: f64,
    pub server_frame: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q3UserCommand {
    pub server_time_milliseconds: f64,
    pub angle_words: AngleWords,
    pub buttons: f64,
    pub weapon: f64,
    pub forward_move: f64,
    pub right_move: f64,
    pub up_move: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2ProtocolIdentity {
    Q2Classic { version: i32 },
    Q2R1Q2 { version: i32, revision: i32 },
    Q2Q2Pro { version: i32, revision: i32 },
    Q2Rerelease { version: i32 },
    Q2Kex { version: i32 },
    Q2KexDemo { version: i32 },
    Q2PrivateClassic { version: i32 },
}

impl Q2ProtocolIdentity {
    pub fn kind(self) -> &'static str {
        match self {
            Q2ProtocolIdentity::Q2Classic { .. } => "q2-classic",
            Q2ProtocolIdentity::Q2R1Q2 { .. } => "q2-r1q2",
            Q2ProtocolIdentity::Q2Q2Pro { .. } => "q2-q2pro",
            Q2ProtocolIdentity::Q2Rerelease { .. } => "q2-rerelease",
            Q2ProtocolIdentity::Q2Kex { .. } => "q2-kex",
            Q2ProtocolIdentity::Q2KexDemo { .. } => "q2-kex-demo",
            Q2ProtocolIdentity::Q2PrivateClassic { .. } => "q2-private-classic",
        }
    }

    pub fn version(self) -> i32 {
        match self {
            Q2ProtocolIdentity::Q2Classic { version }
            | Q2ProtocolIdentity::Q2R1Q2 { version, .. }
            | Q2ProtocolIdentity::Q2Q2Pro { version, .. }
            | Q2ProtocolIdentity::Q2Rerelease { version }
            | Q2ProtocolIdentity::Q2Kex { version }
            | Q2ProtocolIdentity::Q2KexDemo { version }
            | Q2ProtocolIdentity::Q2PrivateClassic { version } => version,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2SolidEncoding {
    Short,
    R1Q2,
    Q2ProV2,
}

#[derive(Clone, Debug, PartialEq)]
pub enum UserCommand {
    Q1Netquake(Q1UserCommand),
    Q1Quakeworld(QwUserCommand),
    Q2Classic(Q2UserCommand),
    Q2Rerelease(Q2RereleaseUserCommand),
    Q3(Q3UserCommand),
}

impl UserCommand {
    pub fn kind(&self) -> &'static str {
        match self {
            UserCommand::Q1Netquake(_) => "q1-netquake",
            UserCommand::Q1Quakeworld(_) => "q1-quakeworld",
            UserCommand::Q2Classic(_) => "q2-classic",
            UserCommand::Q2Rerelease(_) => "q2-rerelease",
            UserCommand::Q3(_) => "q3",
        }
    }
}

// ---------------------------------------------------------------------------
// Unified wire controls (`src/app/bootstrap/network/unified-control.ts`).
//
// Data shapes for the `qts-control`, `qts-input`, and `qts-connect`
// envelopes. Envelope encode/decode executes in `quake-app`, where the
// checkpoint-value codec and the persistence-side payload types are
// reachable (`network_hosts::{encode,decode}_control`,
// `network_hosts::{encode,decode}_inputs`,
// `network_hosts::{encode,decode}_handshake`, and the events/components
// legs in `network_unified`); this crate stays a type-only boundary.

/// `UnifiedActorReference` in
/// `src/app/bootstrap/network/unified-control.ts`. On read, `slot` is
/// bounded to `0..=1048575` and `generation` is a non-negative integer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnifiedActorReference {
    pub slot: u32,
    pub generation: u32,
}

/// `UnifiedResourceKey` in
/// `src/app/bootstrap/network/unified-frame-codec.ts`; its execution twin
/// lives in `quake_app::network_unified::UnifiedResourceKey`. On read,
/// `path` is a relative member path (no leading `/`, no backslash, no
/// drive prefix, no empty/`.`/`..` segments) and `byte_length` is a
/// non-negative integer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnifiedResourceKey {
    pub content: String,
    pub path: String,
    pub digest: String,
    pub byte_length: i64,
}

/// `UnifiedMapSidecar` in
/// `src/app/bootstrap/network/unified-content.ts`: one observed map
/// sidecar row carried by the unified composition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnifiedMapSidecar {
    pub content: String,
    pub path: String,
    pub resource: Option<UnifiedResourceKey>,
}

/// One `actorConfigurations` entry of `SessionComposition` in
/// `src/network/common/session.ts`: `{ slot, generation, configuration }`
/// where the configuration is `Omit<ActorConfiguration, "actor">` in
/// `src/contracts/session.ts` (see [`ActorConfiguration`](crate::session::ActorConfiguration)),
/// flattened to its four fields.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionActorConfiguration {
    pub slot: u32,
    pub generation: u32,
    pub movement: ProviderReference,
    pub character: CharacterSelection,
    pub weapons: Vec<ProviderReference>,
    pub inventory: ProviderReference,
}

/// `SessionComposition` in `src/network/common/session.ts`, with the
/// unified `sidecars` extension projected by
/// `UnifiedCompositionIdentity` in
/// `src/app/bootstrap/network/unified-content.ts` (the form the offer
/// leg decodes through `readUnifiedComposition`). `recipe` is the full
/// [`ExecutableRecipe`]; `snapshot_schema` is the composition's
/// snapshot-schema [`ProviderId`] (literally `"qts:snapshot-v10"` on
/// unified reads); `schema_version` is the literal `1`. `Clone`/`Debug`
/// only because [`ExecutableRecipe`] carries `FrameOrdering`, which has
/// no `PartialEq`.
#[derive(Clone, Debug)]
pub struct SessionComposition {
    pub schema_version: u32,
    pub recipe: ExecutableRecipe,
    pub snapshot_schema: ProviderId,
    pub actor_configurations: Vec<SessionActorConfiguration>,
    pub sidecars: Vec<UnifiedMapSidecar>,
}

/// `CompositionIdentity` in `src/network/common/session.ts`: the content
/// digest over the full composition object, which is what the offer leg
/// carries (see `UnifiedControl::Offer.composition`). The initial offer
/// carries the complete canonical composition; it is never a legacy
/// packet. `Clone`/`Debug` only because the composition does not derive
/// `PartialEq`.
#[derive(Clone, Debug)]
pub struct CompositionIdentity {
    pub digest: String,
    pub composition: SessionComposition,
}

/// `UnifiedControl` in
/// `src/app/bootstrap/network/unified-control.ts`.
///
/// Every variant but `disconnect` carries an `epoch` in `1..=u32::MAX`.
/// `Offer.mode` is one of `"singleplayer" | "coop" | "deathmatch"` and its
/// `composition` is the full [`CompositionIdentity`] (the composition
/// digest plus the whole composition object). `Clone`/`Debug` only:
/// [`ExecutableRecipe`] carries `FrameOrdering`, which has no `PartialEq`.
/// The `components` leg of the TS
/// union carries
/// `quake_persistence::unified_components::UnifiedComponentUpdate`, which
/// sits outside this crate's layer; that leg is carried by
/// `quake_app::network_unified::UnifiedWireControl` at the execution
/// layer, following the `network_hosts` split.
#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)]
pub enum UnifiedControl {
    Offer {
        epoch: u32,
        composition: CompositionIdentity,
        mode: String,
        max_clients: u32,
    },
    Ready {
        epoch: u32,
        composition: String,
        userinfo: String,
    },
    Admitted {
        epoch: u32,
        client: UnifiedActorReference,
        actor: UnifiedActorReference,
        source_entity: u32,
    },
    Resources {
        epoch: u32,
        resources: Vec<UnifiedResourceKey>,
    },
    Events {
        epoch: u32,
        frame: i64,
        payload: Vec<u8>,
        simulation: Vec<u8>,
    },
    ComponentCommand {
        epoch: u32,
        owner: PresentationOwner,
        generation: u64,
        args: Vec<String>,
    },
    Command {
        epoch: u32,
        name: String,
        args: Vec<String>,
    },
    Userinfo {
        epoch: u32,
        value: String,
    },
    Disconnect {
        reason: String,
    },
}

impl UnifiedControl {
    pub fn kind(&self) -> &'static str {
        match self {
            UnifiedControl::Offer { .. } => "offer",
            UnifiedControl::Ready { .. } => "ready",
            UnifiedControl::Admitted { .. } => "admitted",
            UnifiedControl::Resources { .. } => "resources",
            UnifiedControl::Events { .. } => "events",
            UnifiedControl::ComponentCommand { .. } => "component-command",
            UnifiedControl::Command { .. } => "command",
            UnifiedControl::Userinfo { .. } => "userinfo",
            UnifiedControl::Disconnect { .. } => "disconnect",
        }
    }
}

/// `UnifiedInput` in
/// `src/app/bootstrap/network/unified-control.ts`. On read, `sequence` is
/// a non-negative integer and `command` satisfies
/// [`unified_command_in_bounds`] by construction; `arsenal` is absent
/// when the decoded input carries none.
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedInput {
    pub sequence: u64,
    pub command: UserCommand,
    pub arsenal: Option<ArsenalIntent>,
}

/// `UnifiedInputBatch` in
/// `src/app/bootstrap/network/unified-control.ts`. On read, `epoch` is in
/// `1..=u32::MAX` and `commands` holds at most 64 entries.
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedInputBatch {
    pub epoch: u32,
    pub commands: Vec<UnifiedInput>,
}

/// `UnifiedHandshake` in
/// `src/app/bootstrap/network/unified-control.ts`. `nonce` and `token`
/// satisfy [`is_unified_connection_token`]; malformed datagrams never
/// acquire storage (`decodeUnifiedHandshake` returns `null`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnifiedHandshake {
    Hello { nonce: String },
    Challenge { nonce: String, token: String },
    Connect { nonce: String, token: String },
}

impl UnifiedHandshake {
    pub fn kind(&self) -> &'static str {
        match self {
            UnifiedHandshake::Hello { .. } => "hello",
            UnifiedHandshake::Challenge { .. } => "challenge",
            UnifiedHandshake::Connect { .. } => "connect",
        }
    }
}

/// `token` in `src/app/bootstrap/network/unified-control.ts`: exactly 32
/// lowercase hexadecimal characters (`/^[a-f0-9]{32}$/`).
pub fn is_unified_connection_token(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// `command` leg of `decodeUnifiedControl` in
/// `src/app/bootstrap/network/unified-control.ts`:
/// `/^[a-zA-Z_+][a-zA-Z0-9_+-]*$/` over at most 128 characters.
pub fn is_unified_command_name(value: &str) -> bool {
    if value.is_empty() || value.len() > 128 {
        return false;
    }
    let mut bytes = value.bytes();
    let first = bytes.next().unwrap_or(0);
    (first.is_ascii_alphabetic() || first == b'_' || first == b'+')
        && bytes.all(|byte| {
            byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'+' || byte == b'-'
        })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q2MovementState {
    pub state_type: i32,
    pub origin_eighths: [i32; 3],
    pub velocity_eighths: [i32; 3],
    pub flags: i32,
    pub time_eight_milliseconds: i32,
    pub gravity: f64,
    pub delta_angle_shorts: [i32; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseMovementState {
    pub state_type: i32,
    pub origin: crate::math::Vec3,
    pub velocity: crate::math::Vec3,
    pub flags: i32,
    pub time_milliseconds: i32,
    pub gravity: f64,
    pub delta_angles: crate::math::Vec3,
    pub view_height: f64,
}

/// `Q3Trajectory` in `src/contracts/protocol.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3Trajectory {
    pub kind: String,
    pub time_milliseconds: i32,
    pub duration_milliseconds: i32,
    pub base: Vec3,
    pub delta: Vec3,
}

/// `Q3EntityState` in `src/contracts/protocol.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3EntityState {
    pub number: i32,
    pub state_type: i32,
    pub flags: i32,
    pub position: Q3Trajectory,
    pub angular_position: Q3Trajectory,
    pub time_milliseconds: i32,
    pub time2_milliseconds: i32,
    pub origin: Vec3,
    pub origin2: Vec3,
    pub angles: Vec3,
    pub angles2: Vec3,
    pub other_entity_number: i32,
    pub other_entity_number2: i32,
    pub ground_entity_number: i32,
    pub constant_light: i32,
    pub loop_sound: i32,
    pub model_index: i32,
    pub model_index2: i32,
    pub client_number: i32,
    pub frame: i32,
    pub solid: i32,
    pub event: i32,
    pub event_parameter: i32,
    pub powerups: i32,
    pub weapon: i32,
    pub legs_animation: i32,
    pub torso_animation: i32,
    pub generic1: i32,
}

/// `Q3PlayerState` in `src/contracts/protocol.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3PlayerState {
    pub command_time_milliseconds: i32,
    pub movement_type: i32,
    pub bob_cycle: i32,
    pub movement_flags: i32,
    pub movement_time_milliseconds: i32,
    pub origin: Vec3,
    pub velocity: Vec3,
    pub weapon_time_milliseconds: i32,
    pub gravity: f32,
    pub speed: i32,
    pub delta_angle_words: AngleWords,
    pub ground_entity_number: i32,
    pub legs_timer_milliseconds: i32,
    pub legs_animation: i32,
    pub torso_timer_milliseconds: i32,
    pub torso_animation: i32,
    pub movement_direction: i32,
    pub grapple_point: Vec3,
    pub flags: i32,
    pub event_sequence: i32,
    pub events: [i32; 2],
    pub event_parameters: [i32; 2],
    pub external_event: i32,
    pub external_event_parameter: i32,
    pub external_event_time_milliseconds: i32,
    pub client_number: i32,
    pub weapon: i32,
    pub weapon_state: i32,
    pub view_angles: Vec3,
    pub view_height: f32,
    pub damage_event: i32,
    pub damage_yaw: f32,
    pub damage_pitch: f32,
    pub damage_count: i32,
    pub stats: Vec<i32>,
    pub persistent: Vec<i32>,
    pub powerups: Vec<i32>,
    pub ammo: Vec<i32>,
    pub generic1: i32,
    pub loop_sound: i32,
    pub jump_pad_entity: i32,
    pub ping_milliseconds: i32,
    pub movement_frame_count: i32,
    pub jump_pad_frame: i32,
    pub entity_event_sequence: i32,
}

/// Q2 classic player view (`Q2PlayerState` in
/// `src/contracts/protocol.ts`): movement block, classic view vectors,
/// gun fields, blend, fov, and 64 statistic shorts.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PlayerState {
    pub movement: Q2MovementState,
    pub view_angles: Vec3,
    pub view_offset: Vec3,
    pub kick_angles: Vec3,
    pub gun_angles: Vec3,
    pub gun_offset: Vec3,
    pub gun_index: i32,
    pub gun_frame: i32,
    pub fov: f32,
    pub render_flags: u8,
    pub stats: Vec<i16>,
    pub blend: crate::math::Vec4,
}

/// Q2 rerelease player view (`Q2RereleasePlayerState` in
/// `src/contracts/protocol.ts`): movement block, view vectors, gun
/// fields, color blends, fov, and 64 statistic shorts.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleasePlayerState {
    pub movement: Q2RereleaseMovementState,
    pub view_angles: Vec3,
    pub view_offset: Vec3,
    pub kick_angles: Vec3,
    pub gun_angles: Vec3,
    pub gun_offset: Vec3,
    pub gun_index: i32,
    pub gun_skin: i32,
    pub gun_frame: i32,
    pub gun_rate: i32,
    pub screen_blend: crate::math::Vec4,
    pub damage_blend: crate::math::Vec4,
    pub fov: f32,
    pub render_flags: u8,
    pub stats: Vec<i16>,
    pub team_id: u8,
}

// ---------------------------------------------------------------------------
// Protocol identities, entity states, and network snapshots.
// Port of the remaining `src/contracts/protocol.ts` surfaces.

/// `Q1ProtocolIdentity` in `src/contracts/protocol.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1ProtocolIdentity {
    Netquake,
    Fitzquake,
    Rmq { flags: i64 },
}

impl Q1ProtocolIdentity {
    pub fn kind(self) -> &'static str {
        match self {
            Q1ProtocolIdentity::Netquake => "q1-netquake",
            Q1ProtocolIdentity::Fitzquake => "q1-fitzquake",
            Q1ProtocolIdentity::Rmq { .. } => "q1-rmq",
        }
    }

    pub fn version(self) -> i64 {
        match self {
            Q1ProtocolIdentity::Netquake => 15,
            Q1ProtocolIdentity::Fitzquake => 666,
            Q1ProtocolIdentity::Rmq { .. } => 999,
        }
    }
}

/// `QwProtocolIdentity` in `src/contracts/protocol.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QwProtocolIdentity {
    Quakeworld,
    DonorWide { flags: i64 },
}

impl QwProtocolIdentity {
    pub fn kind(self) -> &'static str {
        match self {
            QwProtocolIdentity::Quakeworld => "q1-quakeworld",
            QwProtocolIdentity::DonorWide { .. } => "q1-quakeworld-donor-wide",
        }
    }

    pub fn version(self) -> i64 {
        match self {
            QwProtocolIdentity::Quakeworld => 28,
            QwProtocolIdentity::DonorWide { .. } => 29,
        }
    }
}

/// `Q2ProRevision` in `src/contracts/protocol.ts` (1015..=1026).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q2ProRevision(pub i32);

impl Q2ProRevision {
    pub fn from_value(value: i32) -> Option<Q2ProRevision> {
        if (1015..=1026).contains(&value) {
            Some(Q2ProRevision(value))
        } else {
            None
        }
    }

    pub fn value(self) -> i32 {
        self.0
    }
}

/// `Q2ProtocolIdentity::kind` name of the q2-pro revision field.
/// The identity enum itself stays the existing [`Q2ProtocolIdentity`]
/// (its `revision` field is the raw `i32`); this mirrors the TS
/// literal set without breaking construction sites.
pub fn q2_pro_revision_in_range(value: i32) -> bool {
    Q2ProRevision::from_value(value).is_some()
}

/// `Q3ProtocolIdentity` in `src/contracts/protocol.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3ProtocolIdentity {
    pub version: i32,
}

impl Q3ProtocolIdentity {
    pub fn new() -> Q3ProtocolIdentity {
        Q3ProtocolIdentity { version: 68 }
    }

    pub fn kind(self) -> &'static str {
        "q3"
    }

    pub fn version(self) -> i32 {
        self.version
    }
}

impl Default for Q3ProtocolIdentity {
    fn default() -> Q3ProtocolIdentity {
        Q3ProtocolIdentity::new()
    }
}

/// `ProtocolIdentity` in `src/contracts/protocol.ts` ("Wire versions
/// select codecs. They do not select game APIs or frame cadence.").
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProtocolIdentity {
    Q1(Q1ProtocolIdentity),
    Qw(QwProtocolIdentity),
    Q2(Q2ProtocolIdentity),
    Q3(Q3ProtocolIdentity),
}

/// `IntegerTriple` in `src/contracts/protocol.ts`.
pub type IntegerTriple = [i32; 3];

/// `Q1EntityState` in `src/contracts/protocol.ts` ("Source numbers
/// identify wire slots, never generation-checked shared actors.").
#[derive(Clone, Debug, PartialEq)]
pub struct Q1EntityState {
    pub number: i32,
    pub origin: Vec3,
    pub angles: Vec3,
    pub model_index: i32,
    pub frame: i32,
    pub color_map: i32,
    pub skin: i32,
    pub effects: i32,
}

/// `Q1ExtendedEntityState` in `src/contracts/protocol.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1ExtendedEntityState {
    pub number: i32,
    pub origin: Vec3,
    pub angles: Vec3,
    pub model_index: i32,
    pub frame: i32,
    pub color_map: i32,
    pub skin: i32,
    pub effects: i32,
    pub alpha: f64,
    pub scale: f64,
    pub lerp_finish_seconds: f64,
    pub step: bool,
}

/// `Q1ClientData` in `src/contracts/protocol.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1ClientData {
    pub view_height: f64,
    pub ideal_pitch: f64,
    pub punch_angles: Vec3,
    pub velocity: Vec3,
    pub items: i32,
    pub on_ground: bool,
    pub in_water: bool,
    pub weapon_frame: i32,
    pub armor: i32,
    pub weapon_model: i32,
    pub health: i32,
    pub ammo: i32,
    pub shells: i32,
    pub nails: i32,
    pub rockets: i32,
    pub cells: i32,
    pub active_weapon: i32,
}

/// `QwPlayerState` in `src/contracts/protocol.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QwPlayerState {
    pub number: i32,
    pub flags: i32,
    pub origin: Vec3,
    pub velocity: Vec3,
    pub model_index: i32,
    pub frame: i32,
    pub skin: i32,
    pub effects: i32,
    pub weapon_frame: i32,
    pub milliseconds: i32,
    pub command: QwUserCommand,
}

/// `Q2EntityState` in `src/contracts/protocol.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2EntityState {
    pub number: i32,
    pub origin: Vec3,
    pub angles: Vec3,
    pub old_origin: Vec3,
    pub model_indexes: [i32; 4],
    pub frame: i32,
    pub skin: i32,
    pub effects: i32,
    pub render_effects: i32,
    pub solid: i32,
    pub sound: i32,
    pub event: i32,
}

/// `Q2RereleaseEntityState` in `src/contracts/protocol.ts` (effects
/// is `bigint` there, `i64` here).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseEntityState {
    pub number: i32,
    pub origin: Vec3,
    pub angles: Vec3,
    pub old_origin: Vec3,
    pub model_indexes: [i32; 4],
    pub frame: i32,
    pub skin: i32,
    pub effects: i64,
    pub render_effects: i32,
    pub solid: i32,
    pub sound: i32,
    pub event: i32,
    pub alpha: f64,
    pub scale: f64,
    pub instance_bits: i32,
    pub loop_volume: i32,
    pub loop_attenuation: i32,
    pub owner: i32,
    pub old_frame: i32,
}

/// Shared `Q2Frame` fields of `Q2Snapshot` /
/// `Q2RereleaseSnapshot` in `src/contracts/protocol.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Frame {
    pub protocol: Q2ProtocolIdentity,
    pub server_frame: i32,
    pub delta_frame: Option<i32>,
    pub suppressed_count: i32,
    pub area_bits: Vec<u8>,
}

/// `Q1Snapshot` in `src/contracts/protocol.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1Snapshot {
    Netquake {
        server_time_seconds: f64,
        client: Q1ClientData,
        entities: Vec<Q1EntityState>,
    },
    Enhanced {
        server_time_seconds: f64,
        client: Q1ClientData,
        entities: Vec<Q1ExtendedEntityState>,
    },
}

impl Q1Snapshot {
    pub fn server_time_seconds(&self) -> f64 {
        match self {
            Q1Snapshot::Netquake {
                server_time_seconds,
                ..
            } => *server_time_seconds,
            Q1Snapshot::Enhanced {
                server_time_seconds,
                ..
            } => *server_time_seconds,
        }
    }

    pub fn entity_count(&self) -> usize {
        match self {
            Q1Snapshot::Netquake { entities, .. } => entities.len(),
            Q1Snapshot::Enhanced { entities, .. } => entities.len(),
        }
    }
}

/// `QwSnapshot` in `src/contracts/protocol.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QwSnapshot {
    pub protocol: QwProtocolIdentity,
    pub sequence: i64,
    pub delta_sequence: Option<i64>,
    pub players: Vec<QwPlayerState>,
    pub entities: Vec<Q1EntityState>,
}

/// `Q2Snapshot` in `src/contracts/protocol.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Snapshot {
    pub frame: Q2Frame,
    pub player: Q2PlayerState,
    pub entities: Vec<Q2EntityState>,
}

/// `Q2RereleaseSnapshot` in `src/contracts/protocol.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseSnapshot {
    pub frame: Q2Frame,
    pub player: Q2RereleasePlayerState,
    pub entities: Vec<Q2RereleaseEntityState>,
}

/// `Q3Snapshot` in `src/contracts/protocol.ts` ("Snapshot storage is
/// an owned copy, including arrays borrowed from a guest.").
#[derive(Clone, Debug, PartialEq)]
pub struct Q3Snapshot {
    pub protocol: Q3ProtocolIdentity,
    pub flags: i32,
    pub ping_milliseconds: i32,
    pub server_time_milliseconds: i32,
    pub area_mask: Vec<u8>,
    pub player: Q3PlayerState,
    pub entities: Vec<Q3EntityState>,
    pub server_command_count: i32,
    pub server_command_sequence: i32,
}

/// `NetworkSnapshot` in `src/contracts/protocol.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum NetworkSnapshot {
    Q1(Q1Snapshot),
    Qw(QwSnapshot),
    Q2(Q2Snapshot),
    Q2Rerelease(Q2RereleaseSnapshot),
    Q3(Q3Snapshot),
}

impl NetworkSnapshot {
    pub fn entity_count(&self) -> usize {
        match self {
            NetworkSnapshot::Q1(snapshot) => snapshot.entity_count(),
            NetworkSnapshot::Qw(snapshot) => snapshot.entities.len(),
            NetworkSnapshot::Q2(snapshot) => snapshot.entities.len(),
            NetworkSnapshot::Q2Rerelease(snapshot) => snapshot.entities.len(),
            NetworkSnapshot::Q3(snapshot) => snapshot.entities.len(),
        }
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Wire protocol command shapes.
//! Port of `src/contracts/protocol.ts`.
//!
//! `NetworkEvent` already lives in [`crate::session`]; the
//! snapshot/entity types below complete this file's surface.

use crate::math::Vec3;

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
        milliseconds.fract() == 0.0 && milliseconds >= 0.0 && milliseconds <= 255.0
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
            Q1Snapshot::Netquake { server_time_seconds, .. } => *server_time_seconds,
            Q1Snapshot::Enhanced { server_time_seconds, .. } => *server_time_seconds,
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

#[cfg(test)]
mod protocol_tests {
    use super::*;

    fn zero(x: f32) -> Vec3 {
        Vec3 { x, y: 0.0, z: 0.0 }
    }

    #[test]
    fn protocol_identity_versions() {
        let q1 = Q1ProtocolIdentity::Netquake;
        assert_eq!(q1.version(), 15);
        assert_eq!(Q1ProtocolIdentity::Fitzquake.version(), 666);
        assert_eq!(Q1ProtocolIdentity::Rmq { flags: 0 }.version(), 999);
        assert_eq!(QwProtocolIdentity::Quakeworld.version(), 28);
        assert_eq!(QwProtocolIdentity::DonorWide { flags: 1 }.version(), 29);
        assert_eq!(Q2ProtocolIdentity::Q2Classic { version: 34 }.version(), 34);
        assert_eq!(Q2ProtocolIdentity::Q2Rerelease { version: 1038 }.version(), 1038);
        assert_eq!(Q2ProtocolIdentity::Q2PrivateClassic { version: 4038 }.version(), 4038);
        assert_eq!(Q3ProtocolIdentity::new().version(), 68);
        assert_eq!(Q3ProtocolIdentity::new().kind(), "q3");
        // Q2Pro revisions span 1015..=1026.
        assert!(Q2ProRevision::from_value(1015).is_some());
        assert!(Q2ProRevision::from_value(1026).is_some());
        assert!(Q2ProRevision::from_value(1027).is_none());
        let triple: IntegerTriple = [1, 2, 3];
        assert_eq!(triple, [1, 2, 3]);
    }

    #[test]
    fn snapshot_shapes() {
        let entity = Q1EntityState {
            number: 1,
            origin: zero(0.0),
            angles: zero(0.0),
            model_index: 0,
            frame: 0,
            color_map: 0,
            skin: 0,
            effects: 0,
        };
        assert_eq!(entity.number, 1);
        let snapshot = Q1Snapshot::Netquake {
            server_time_seconds: 1.5,
            client: Q1ClientData {
                view_height: 0.0,
                ideal_pitch: 0.0,
                punch_angles: zero(0.0),
                velocity: zero(0.0),
                items: 0,
                on_ground: false,
                in_water: false,
                weapon_frame: 0,
                armor: 0,
                weapon_model: 0,
                health: 100,
                ammo: 0,
                shells: 0,
                nails: 0,
                rockets: 0,
                cells: 0,
                active_weapon: 0,
            },
            entities: vec![entity],
        };
        assert!(matches!(snapshot, Q1Snapshot::Netquake { .. }));
    }

    #[test]
    fn unified_bounds() {
        let axes = |forward: f64, right: f64, up: f64| {
            UnifiedUserCommand::Q3(Q3UserCommand {
                server_time_milliseconds: 0.0,
                angle_words: [0, 0, 0],
                buttons: 0.0,
                weapon: 0.0,
                forward_move: forward,
                right_move: right,
                up_move: up,
            })
        };
        assert!(unified_command_in_bounds(&axes(127.0, -128.0, 0.0)));
        assert!(!unified_command_in_bounds(&axes(128.0, 0.0, 0.0)));
        assert!(!unified_command_in_bounds(&axes(-129.0, 0.0, 0.0)));
        assert!(!unified_command_in_bounds(&axes(1.5, 0.0, 0.0)));
        let qw = UnifiedUserCommand::Q1Quakeworld(QwUserCommand {
            milliseconds: 200.0,
            angles: zero(0.0),
            forward_move: 0.0,
            side_move: 0.0,
            up_move: 0.0,
            buttons: 0.0,
            impulse: 0.0,
        });
        assert!(unified_command_in_bounds(&qw));
        let q2 = UnifiedUserCommand::Q2Classic(Q2UserCommand {
            milliseconds: 256.0,
            angle_shorts: [0, 0, 0],
            forward_move: 0.0,
            side_move: 0.0,
            up_move: 0.0,
            buttons: 0.0,
            impulse: 0.0,
            light_level: 0.0,
        });
        assert!(!unified_command_in_bounds(&q2));
        let nq = UnifiedUserCommand::Q1Netquake(Q1UserCommand {
            acknowledged_server_time_seconds: 0.0,
            view_angles: zero(0.0),
            forward_move: 0.0,
            side_move: 0.0,
            up_move: 0.0,
            buttons: 0.0,
            impulse: 0.0,
        });
        assert!(unified_command_in_bounds(&nq));
    }
}

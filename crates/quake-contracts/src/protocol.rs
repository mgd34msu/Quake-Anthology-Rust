// SPDX-License-Identifier: GPL-2.0-or-later
//! Wire protocol command shapes.
//! Port of `src/contracts/protocol.ts` (user command subset).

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

#[cfg(test)]
mod protocol_tests {
    use super::*;

    fn zero(x: f32) -> Vec3 {
        Vec3 { x, y: 0.0, z: 0.0 }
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

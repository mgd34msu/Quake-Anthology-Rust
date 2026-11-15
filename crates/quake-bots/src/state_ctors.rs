// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot state constructors.
//! Port of `newAimState` / `newAwareness` / `newPathState` /
//! `emptyUsercmd` / `emptyInfo` in `bots/behavior/rerelease/` +
//! `bots/behavior/q3/observations.ts`.

use quake_contracts::math::Vec3;

/// `BotAimStateT` in `bots/behavior/rerelease/aim.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct BotAimState {
    pub pitch: f64,
    pub yaw: f64,
    pub pitch_velocity: f64,
    pub yaw_velocity: f64,
    pub modifier_until: f64,
}

/// `newAimState` in `bots/behavior/rerelease/aim.ts`.
pub fn new_aim_state(pitch: f64, yaw: f64) -> BotAimState {
    BotAimState {
        pitch,
        yaw,
        pitch_velocity: 0.0,
        yaw_velocity: 0.0,
        modifier_until: 0.0,
    }
}

/// `BotAwarenessT` in `bots/behavior/rerelease/senses.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct BotAwareness {
    pub id: i64,
    pub sight: f64,
    pub weapon: f64,
    pub last_contact: f64,
    pub last_seen: f64,
    pub last_heard: f64,
    pub last_known_origin: Vec3,
}

/// `newAwareness` in `bots/behavior/rerelease/senses.ts`.
pub fn new_awareness(id: i64, now: f64, origin: Vec3) -> BotAwareness {
    BotAwareness {
        id,
        sight: 0.0,
        weapon: 0.0,
        last_contact: now,
        last_seen: -1.0,
        last_heard: -1.0,
        last_known_origin: origin,
    }
}

/// `BotPathStateT` in `bots/behavior/rerelease/path-follow.ts`
/// (path handle carried by the caller).
#[derive(Clone, Debug, PartialEq)]
pub struct BotPathState {
    pub index: usize,
    pub stuck_origin: Vec3,
    pub stuck_since: f64,
    pub stuck_count: i64,
    pub jump_ready_at: f64,
    pub planned_at: f64,
    pub lift_wait_since: f64,
    pub lift_wait_z: f64,
}

/// `newPathState` in `bots/behavior/rerelease/path-follow.ts`.
pub fn new_path_state() -> BotPathState {
    BotPathState {
        index: 0,
        stuck_origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
        stuck_since: 0.0,
        stuck_count: 0,
        jump_ready_at: 0.0,
        planned_at: 0.0,
        lift_wait_since: -1.0,
        lift_wait_z: 0.0,
    }
}

/// `BotUsercmdT` in `bots/behavior/rerelease/world.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct BotUsercmd {
    pub forwardmove: i16,
    pub sidemove: i16,
    pub upmove: i16,
    pub buttons: i32,
    pub impulse: i32,
    pub view_angles: Vec3,
}

/// `BotAimStateT` button bits in `bots/behavior/rerelease/world.ts`.
pub const BOT_BUTTON_ATTACK: i32 = 1;
/// `BOT_BUTTON_JUMP`.
pub const BOT_BUTTON_JUMP: i32 = 2;
/// `BOT_BUTTON_USE`.
pub const BOT_BUTTON_USE: i32 = 4;

/// `emptyUsercmd` in `bots/behavior/rerelease/world.ts`.
pub fn empty_usercmd() -> BotUsercmd {
    BotUsercmd {
        forwardmove: 0,
        sidemove: 0,
        upmove: 0,
        buttons: 0,
        impulse: 0,
        view_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
    }
}

/// `AasEntityInfo` in `bots/behavior/q3/observations.ts` (staged).
#[derive(Clone, Debug, PartialEq)]
pub struct AasEntityInfo {
    pub valid: bool,
    pub number: i64,
    pub kind: i64,
    pub origin: Vec3,
}

/// `emptyInfo` in `bots/behavior/q3/observations.ts`.
pub fn empty_info(number: i64) -> AasEntityInfo {
    AasEntityInfo {
        valid: false,
        number,
        kind: 0,
        origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aim_default() {
        let state = new_aim_state(0.5, -0.5);
        assert_eq!(state.pitch, 0.5);
        assert_eq!(state.modifier_until, 0.0);
    }

    #[test]
    fn awareness_and_path() {
        let awareness = new_awareness(7, 42.0, Vec3 { x: 1.0, y: 2.0, z: 3.0 });
        assert_eq!(awareness.last_contact, 42.0);
        assert_eq!(awareness.last_seen, -1.0);
        let path = new_path_state();
        assert_eq!(path.lift_wait_since, -1.0);
        assert_eq!(path.index, 0);
    }

    #[test]
    fn empty_command() {
        let command = empty_usercmd();
        assert_eq!(command.buttons, 0);
        assert_eq!(empty_info(3).number, 3);
        assert!(!empty_info(3).valid);
    }
}

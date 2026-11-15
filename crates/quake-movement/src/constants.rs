// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 source values from bg_public.h and q_shared.h.
//! Port of `src/movement/q3/constants.ts` (enums) + physics presets.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveType {
    PMNormal = 0,
    PMNoclip = 1,
    PMSpectator = 2,
    PMDead = 3,
    PMFreeze = 4,
    PMIntermission = 5,
    PMSpIntermission = 6,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponState {
    Ready = 0,
    Raising = 1,
    Dropping = 2,
    Firing = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Powerup {
    None = 0,
    Quad = 1,
    Battlesuit = 2,
    Haste = 3,
    Invis = 4,
    Regen = 5,
    Flight = 6,
    RedFlag = 7,
    BlueFlag = 8,
    NeutralFlag = 9,
    Scout = 10,
    Guard = 11,
    Doubler = 12,
    AmmoRegen = 13,
    Invulnerability = 14,
    NumPowerups = 15,
}

/// Movement preset consumed by the walk kernels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicsPreset {
    pub friction: f32,
    pub accelerate: f32,
    pub stop_speed: f32,
    pub max_speed: f32,
    pub air_accelerate: f32,
    pub gravity: f32,
    pub jump_velocity: f32,
    pub edge_friction: f32,
}

impl PhysicsPreset {
    pub fn q1() -> Self {
        Self {
            friction: 4.0,
            accelerate: 10.0,
            stop_speed: 100.0,
            max_speed: 320.0,
            air_accelerate: 1.0,
            gravity: 800.0,
            jump_velocity: 270.0,
            edge_friction: 2.0,
        }
    }
    pub fn q2() -> Self {
        Self {
            friction: 6.0,
            accelerate: 10.0,
            stop_speed: 100.0,
            max_speed: 300.0,
            air_accelerate: 1.0,
            gravity: 800.0,
            jump_velocity: 270.0,
            edge_friction: 1.0,
        }
    }
    pub fn q3() -> Self {
        Self {
            friction: 5.0,
            accelerate: 10.0,
            stop_speed: 100.0,
            max_speed: 320.0,
            air_accelerate: 8.0,
            gravity: 800.0,
            jump_velocity: 270.0,
            edge_friction: 1.0,
        }
    }
    pub fn quakeworld() -> Self {
        Self {
            friction: 4.0,
            accelerate: 10.0,
            stop_speed: 100.0,
            max_speed: 320.0,
            air_accelerate: 1.0,
            gravity: 800.0,
            jump_velocity: 270.0,
            edge_friction: 2.0,
        }
    }
}

/// Q1 movetypes (`src/movement/q1/types.ts`).
pub const Q1_MOVE_NONE: u32 = 0;
pub const Q1_MOVE_WALK: u32 = 3;
pub const Q1_MOVE_STEP: u32 = 4;
pub const Q1_MOVE_FLY: u32 = 5;
pub const Q1_MOVE_TOSS: u32 = 6;
pub const Q1_MOVE_PUSH: u32 = 7;
pub const Q1_MOVE_NOCLIP: u32 = 8;
pub const Q1_MOVE_FLYMISSILE: u32 = 9;
pub const Q1_MOVE_BOUNCE: u32 = 10;
pub const Q1_MOVE_GIB: u32 = 11;

/// Q1 state flags.
pub const Q1_FLAG_FLY: u32 = 1;
pub const Q1_FLAG_SWIM: u32 = 2;
pub const Q1_FLAG_ONGROUND: u32 = 512;
pub const Q1_FLAG_WATERJUMP: u32 = 2048;
pub const Q1_FLAG_JUMPRELEASED: u32 = 4096;

/// Q1 point contents.
pub const Q1_CONTENTS_EMPTY: i32 = -1;
pub const Q1_CONTENTS_SOLID: i32 = -2;
pub const Q1_CONTENTS_WATER: i32 = -3;
pub const Q1_CONTENTS_SLIME: i32 = -4;
pub const Q1_CONTENTS_LAVA: i32 = -5;

/// Q1 step height.
pub const Q1_STEP_HEIGHT: f64 = 18.0;

#[cfg(test)]
mod q1_types_tests {
    use super::*;

    #[test]
    fn q1_movetypes() {
        assert_eq!(Q1_MOVE_NONE, 0);
        assert_eq!(Q1_MOVE_WALK, 3);
        assert_eq!(Q1_MOVE_STEP, 4);
        assert_eq!(Q1_MOVE_FLY, 5);
        assert_eq!(Q1_MOVE_TOSS, 6);
        assert_eq!(Q1_MOVE_PUSH, 7);
        assert_eq!(Q1_MOVE_NOCLIP, 8);
        assert_eq!(Q1_MOVE_FLYMISSILE, 9);
        assert_eq!(Q1_MOVE_BOUNCE, 10);
        assert_eq!(Q1_MOVE_GIB, 11);
    }

    #[test]
    fn q1_flags_contents() {
        assert_eq!(Q1_FLAG_FLY, 1);
        assert_eq!(Q1_FLAG_SWIM, 2);
        assert_eq!(Q1_FLAG_ONGROUND, 512);
        assert_eq!(Q1_FLAG_WATERJUMP, 2048);
        assert_eq!(Q1_FLAG_JUMPRELEASED, 4096);
        assert_eq!(Q1_CONTENTS_EMPTY, -1);
        assert_eq!(Q1_CONTENTS_SOLID, -2);
        assert_eq!(Q1_CONTENTS_WATER, -3);
        assert_eq!(Q1_CONTENTS_SLIME, -4);
        assert_eq!(Q1_CONTENTS_LAVA, -5);
        assert_eq!(Q1_STEP_HEIGHT, 18.0);
    }
}

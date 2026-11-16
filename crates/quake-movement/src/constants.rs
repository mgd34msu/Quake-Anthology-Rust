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

/// Holdable items (`Holdable` in `src/movement/q3/constants.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holdable {
    None = 0,
    Teleporter = 1,
    Medkit = 2,
    Kamikaze = 3,
    Portal = 4,
    Invulnerability = 5,
    NumHoldable = 6,
}

impl Holdable {
    pub fn from_i32(value: i32) -> Option<Self> {
        match value {
            0 => Some(Holdable::None),
            1 => Some(Holdable::Teleporter),
            2 => Some(Holdable::Medkit),
            3 => Some(Holdable::Kamikaze),
            4 => Some(Holdable::Portal),
            5 => Some(Holdable::Invulnerability),
            6 => Some(Holdable::NumHoldable),
            _ => None,
        }
    }
}

/// Weapons (`Weapon` in `src/movement/q3/constants.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weapon {
    None = 0,
    Gauntlet = 1,
    Machinegun = 2,
    Shotgun = 3,
    GrenadeLauncher = 4,
    RocketLauncher = 5,
    Lightning = 6,
    Railgun = 7,
    Plasmagun = 8,
    Bfg = 9,
    GrapplingHook = 10,
    Nailgun = 11,
    ProxLauncher = 12,
    Chaingun = 13,
}

impl Weapon {
    pub fn from_i32(value: i32) -> Option<Self> {
        match value {
            0 => Some(Weapon::None),
            1 => Some(Weapon::Gauntlet),
            2 => Some(Weapon::Machinegun),
            3 => Some(Weapon::Shotgun),
            4 => Some(Weapon::GrenadeLauncher),
            5 => Some(Weapon::RocketLauncher),
            6 => Some(Weapon::Lightning),
            7 => Some(Weapon::Railgun),
            8 => Some(Weapon::Plasmagun),
            9 => Some(Weapon::Bfg),
            10 => Some(Weapon::GrapplingHook),
            11 => Some(Weapon::Nailgun),
            12 => Some(Weapon::ProxLauncher),
            13 => Some(Weapon::Chaingun),
            _ => None,
        }
    }
}

/// Entity events (`EntityEvent` in `src/movement/q3/constants.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityEvent {
    None = 0,
    Footstep = 1,
    FootstepMetal = 2,
    Footsplash = 3,
    Footwade = 4,
    Swim = 5,
    Step4 = 6,
    Step8 = 7,
    Step12 = 8,
    Step16 = 9,
    FallShort = 10,
    FallMedium = 11,
    FallFar = 12,
    JumpPad = 13,
    Jump = 14,
    WaterTouch = 15,
    WaterLeave = 16,
    WaterUnder = 17,
    WaterClear = 18,
    ItemPickup = 19,
    GlobalItemPickup = 20,
    NoAmmo = 21,
    ChangeWeapon = 22,
    FireWeapon = 23,
    UseItem0 = 24,
    UseItem1 = 25,
    UseItem2 = 26,
    UseItem3 = 27,
    UseItem4 = 28,
    UseItem5 = 29,
    UseItem6 = 30,
    UseItem7 = 31,
    UseItem8 = 32,
    UseItem9 = 33,
    UseItem10 = 34,
    UseItem11 = 35,
    UseItem12 = 36,
    UseItem13 = 37,
    UseItem14 = 38,
    UseItem15 = 39,
    ItemRespawn = 40,
    ItemPop = 41,
    PlayerTeleportIn = 42,
    PlayerTeleportOut = 43,
    GrenadeBounce = 44,
    GeneralSound = 45,
    GlobalSound = 46,
    GlobalTeamSound = 47,
    BulletHitFlesh = 48,
    BulletHitWall = 49,
    MissileHit = 50,
    MissileMiss = 51,
    MissileMissMetal = 52,
    Railtrail = 53,
    Shotgun = 54,
    Bullet = 55,
    Pain = 56,
    Death1 = 57,
    Death2 = 58,
    Death3 = 59,
    Obituary = 60,
    PowerupQuad = 61,
    PowerupBattlesuit = 62,
    PowerupRegen = 63,
    GibPlayer = 64,
    Scoreplum = 65,
    ProximityMineStick = 66,
    ProximityMineTrigger = 67,
    Kamikaze = 68,
    ObeliskExplode = 69,
    ObeliskPain = 70,
    InvulImpact = 71,
    Juiced = 72,
    LightningBolt = 73,
    DebugLine = 74,
    StopLoopingSound = 75,
    Taunt = 76,
    TauntYes = 77,
    TauntNo = 78,
    TauntFollowMe = 79,
    TauntGetFlag = 80,
    TauntGuardBase = 81,
    TauntPatrol = 82,
}

impl EntityEvent {
    pub fn from_i32(value: i32) -> Option<Self> {
        match value {
            0 => Some(EntityEvent::None),
            1 => Some(EntityEvent::Footstep),
            2 => Some(EntityEvent::FootstepMetal),
            3 => Some(EntityEvent::Footsplash),
            4 => Some(EntityEvent::Footwade),
            5 => Some(EntityEvent::Swim),
            6 => Some(EntityEvent::Step4),
            7 => Some(EntityEvent::Step8),
            8 => Some(EntityEvent::Step12),
            9 => Some(EntityEvent::Step16),
            10 => Some(EntityEvent::FallShort),
            11 => Some(EntityEvent::FallMedium),
            12 => Some(EntityEvent::FallFar),
            13 => Some(EntityEvent::JumpPad),
            14 => Some(EntityEvent::Jump),
            15 => Some(EntityEvent::WaterTouch),
            16 => Some(EntityEvent::WaterLeave),
            17 => Some(EntityEvent::WaterUnder),
            18 => Some(EntityEvent::WaterClear),
            19 => Some(EntityEvent::ItemPickup),
            20 => Some(EntityEvent::GlobalItemPickup),
            21 => Some(EntityEvent::NoAmmo),
            22 => Some(EntityEvent::ChangeWeapon),
            23 => Some(EntityEvent::FireWeapon),
            24 => Some(EntityEvent::UseItem0),
            25 => Some(EntityEvent::UseItem1),
            26 => Some(EntityEvent::UseItem2),
            27 => Some(EntityEvent::UseItem3),
            28 => Some(EntityEvent::UseItem4),
            29 => Some(EntityEvent::UseItem5),
            30 => Some(EntityEvent::UseItem6),
            31 => Some(EntityEvent::UseItem7),
            32 => Some(EntityEvent::UseItem8),
            33 => Some(EntityEvent::UseItem9),
            34 => Some(EntityEvent::UseItem10),
            35 => Some(EntityEvent::UseItem11),
            36 => Some(EntityEvent::UseItem12),
            37 => Some(EntityEvent::UseItem13),
            38 => Some(EntityEvent::UseItem14),
            39 => Some(EntityEvent::UseItem15),
            40 => Some(EntityEvent::ItemRespawn),
            41 => Some(EntityEvent::ItemPop),
            42 => Some(EntityEvent::PlayerTeleportIn),
            43 => Some(EntityEvent::PlayerTeleportOut),
            44 => Some(EntityEvent::GrenadeBounce),
            45 => Some(EntityEvent::GeneralSound),
            46 => Some(EntityEvent::GlobalSound),
            47 => Some(EntityEvent::GlobalTeamSound),
            48 => Some(EntityEvent::BulletHitFlesh),
            49 => Some(EntityEvent::BulletHitWall),
            50 => Some(EntityEvent::MissileHit),
            51 => Some(EntityEvent::MissileMiss),
            52 => Some(EntityEvent::MissileMissMetal),
            53 => Some(EntityEvent::Railtrail),
            54 => Some(EntityEvent::Shotgun),
            55 => Some(EntityEvent::Bullet),
            56 => Some(EntityEvent::Pain),
            57 => Some(EntityEvent::Death1),
            58 => Some(EntityEvent::Death2),
            59 => Some(EntityEvent::Death3),
            60 => Some(EntityEvent::Obituary),
            61 => Some(EntityEvent::PowerupQuad),
            62 => Some(EntityEvent::PowerupBattlesuit),
            63 => Some(EntityEvent::PowerupRegen),
            64 => Some(EntityEvent::GibPlayer),
            65 => Some(EntityEvent::Scoreplum),
            66 => Some(EntityEvent::ProximityMineStick),
            67 => Some(EntityEvent::ProximityMineTrigger),
            68 => Some(EntityEvent::Kamikaze),
            69 => Some(EntityEvent::ObeliskExplode),
            70 => Some(EntityEvent::ObeliskPain),
            71 => Some(EntityEvent::InvulImpact),
            72 => Some(EntityEvent::Juiced),
            73 => Some(EntityEvent::LightningBolt),
            74 => Some(EntityEvent::DebugLine),
            75 => Some(EntityEvent::StopLoopingSound),
            76 => Some(EntityEvent::Taunt),
            77 => Some(EntityEvent::TauntYes),
            78 => Some(EntityEvent::TauntNo),
            79 => Some(EntityEvent::TauntFollowMe),
            80 => Some(EntityEvent::TauntGetFlag),
            81 => Some(EntityEvent::TauntGuardBase),
            82 => Some(EntityEvent::TauntPatrol),
            _ => None,
        }
    }
}

/// Move flags (`MoveFlags` in `src/movement/q3/constants.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveFlags {
    Ducked = 1,
    JumpHeld = 2,
    BackwardsJump = 8,
    BackwardsRun = 16,
    TimeLand = 32,
    TimeKnockback = 64,
    TimeWaterjump = 256,
    Respawned = 512,
    UseItemHeld = 1024,
    GrapplePull = 2048,
    Follow = 4096,
    Scoreboard = 8192,
    InvulExpand = 16384,
    None = 0,
}

impl MoveFlags {
    pub fn from_i32(value: i32) -> Option<Self> {
        match value {
            0 => Some(MoveFlags::None),
            1 => Some(MoveFlags::Ducked),
            2 => Some(MoveFlags::JumpHeld),
            8 => Some(MoveFlags::BackwardsJump),
            16 => Some(MoveFlags::BackwardsRun),
            32 => Some(MoveFlags::TimeLand),
            64 => Some(MoveFlags::TimeKnockback),
            256 => Some(MoveFlags::TimeWaterjump),
            512 => Some(MoveFlags::Respawned),
            1024 => Some(MoveFlags::UseItemHeld),
            2048 => Some(MoveFlags::GrapplePull),
            4096 => Some(MoveFlags::Follow),
            8192 => Some(MoveFlags::Scoreboard),
            16384 => Some(MoveFlags::InvulExpand),
            _ => None,
        }
    }
}

/// Command buttons (`CommandButtons` in `src/movement/q3/constants.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandButtons {
    None = 0,
    Attack = 1,
    Talk = 2,
    UseHoldable = 4,
    Gesture = 8,
    Walking = 16,
    Affirmative = 32,
    Negative = 64,
    GetFlag = 128,
    GuardBase = 256,
    Patrol = 512,
    FollowMe = 1024,
    Any = 2048,
}

impl CommandButtons {
    pub fn from_i32(value: i32) -> Option<Self> {
        match value {
            0 => Some(CommandButtons::None),
            1 => Some(CommandButtons::Attack),
            2 => Some(CommandButtons::Talk),
            4 => Some(CommandButtons::UseHoldable),
            8 => Some(CommandButtons::Gesture),
            16 => Some(CommandButtons::Walking),
            32 => Some(CommandButtons::Affirmative),
            64 => Some(CommandButtons::Negative),
            128 => Some(CommandButtons::GetFlag),
            256 => Some(CommandButtons::GuardBase),
            512 => Some(CommandButtons::Patrol),
            1024 => Some(CommandButtons::FollowMe),
            2048 => Some(CommandButtons::Any),
            _ => None,
        }
    }
}

/// Player animations (`PlayerAnimation` in `src/movement/q3/constants.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerAnimation {
    BothDeath1 = 0,
    BothDead1 = 1,
    BothDeath2 = 2,
    BothDead2 = 3,
    BothDeath3 = 4,
    BothDead3 = 5,
    TorsoGesture = 6,
    TorsoAttack = 7,
    TorsoAttack2 = 8,
    TorsoDrop = 9,
    TorsoRaise = 10,
    TorsoStand = 11,
    TorsoStand2 = 12,
    LegsWalkCr = 13,
    LegsWalk = 14,
    LegsRun = 15,
    LegsBack = 16,
    LegsSwim = 17,
    LegsJump = 18,
    LegsLand = 19,
    LegsJumpB = 20,
    LegsLandB = 21,
    LegsIdle = 22,
    LegsIdleCr = 23,
    LegsTurn = 24,
    TorsoGetFlag = 25,
    TorsoGuardBase = 26,
    TorsoPatrol = 27,
    TorsoFollowMe = 28,
    TorsoAffirmative = 29,
    TorsoNegative = 30,
    LegsBackCr = 32,
    LegsBackWalk = 33,
    FlagRun = 34,
    FlagStand = 35,
    FlagStand2Run = 36,
}

impl PlayerAnimation {
    pub fn from_i32(value: i32) -> Option<Self> {
        match value {
            0 => Some(PlayerAnimation::BothDeath1),
            1 => Some(PlayerAnimation::BothDead1),
            2 => Some(PlayerAnimation::BothDeath2),
            3 => Some(PlayerAnimation::BothDead2),
            4 => Some(PlayerAnimation::BothDeath3),
            5 => Some(PlayerAnimation::BothDead3),
            6 => Some(PlayerAnimation::TorsoGesture),
            7 => Some(PlayerAnimation::TorsoAttack),
            8 => Some(PlayerAnimation::TorsoAttack2),
            9 => Some(PlayerAnimation::TorsoDrop),
            10 => Some(PlayerAnimation::TorsoRaise),
            11 => Some(PlayerAnimation::TorsoStand),
            12 => Some(PlayerAnimation::TorsoStand2),
            13 => Some(PlayerAnimation::LegsWalkCr),
            14 => Some(PlayerAnimation::LegsWalk),
            15 => Some(PlayerAnimation::LegsRun),
            16 => Some(PlayerAnimation::LegsBack),
            17 => Some(PlayerAnimation::LegsSwim),
            18 => Some(PlayerAnimation::LegsJump),
            19 => Some(PlayerAnimation::LegsLand),
            20 => Some(PlayerAnimation::LegsJumpB),
            21 => Some(PlayerAnimation::LegsLandB),
            22 => Some(PlayerAnimation::LegsIdle),
            23 => Some(PlayerAnimation::LegsIdleCr),
            24 => Some(PlayerAnimation::LegsTurn),
            25 => Some(PlayerAnimation::TorsoGetFlag),
            26 => Some(PlayerAnimation::TorsoGuardBase),
            27 => Some(PlayerAnimation::TorsoPatrol),
            28 => Some(PlayerAnimation::TorsoFollowMe),
            29 => Some(PlayerAnimation::TorsoAffirmative),
            30 => Some(PlayerAnimation::TorsoNegative),
            32 => Some(PlayerAnimation::LegsBackCr),
            33 => Some(PlayerAnimation::LegsBackWalk),
            34 => Some(PlayerAnimation::FlagRun),
            35 => Some(PlayerAnimation::FlagStand),
            36 => Some(PlayerAnimation::FlagStand2Run),
            _ => None,
        }
    }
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
    fn q3_holdable_weapon() {
        assert_eq!(Holdable::from_i32(0), Some(Holdable::None));
        assert_eq!(Holdable::from_i32(5), Some(Holdable::Invulnerability));
        assert_eq!(Holdable::from_i32(6), Some(Holdable::NumHoldable));
        assert_eq!(Holdable::from_i32(7), None);
        assert_eq!(Weapon::from_i32(1), Some(Weapon::Gauntlet));
        assert_eq!(Weapon::from_i32(9), Some(Weapon::Bfg));
        assert_eq!(Weapon::from_i32(13), Some(Weapon::Chaingun));
        assert_eq!(Weapon::from_i32(14), None);
    }

    #[test]
    fn q3_entity_events() {
        assert_eq!(EntityEvent::from_i32(0), Some(EntityEvent::None));
        assert_eq!(EntityEvent::from_i32(14), Some(EntityEvent::Jump));
        assert_eq!(EntityEvent::from_i32(60), Some(EntityEvent::Obituary));
        assert_eq!(EntityEvent::from_i32(82), Some(EntityEvent::TauntPatrol));
        assert_eq!(EntityEvent::from_i32(83), None);
    }

    #[test]
    fn q3_move_flags_buttons() {
        assert_eq!(MoveFlags::from_i32(1), Some(MoveFlags::Ducked));
        assert_eq!(MoveFlags::from_i32(16384), Some(MoveFlags::InvulExpand));
        assert_eq!(MoveFlags::from_i32(4), None);
        assert_eq!(CommandButtons::from_i32(1), Some(CommandButtons::Attack));
        assert_eq!(CommandButtons::from_i32(2048), Some(CommandButtons::Any));
        assert_eq!(CommandButtons::from_i32(4096), None);
    }

    #[test]
    fn q3_player_animation() {
        assert_eq!(PlayerAnimation::from_i32(0), Some(PlayerAnimation::BothDeath1));
        assert_eq!(PlayerAnimation::from_i32(30), Some(PlayerAnimation::TorsoNegative));
        assert_eq!(PlayerAnimation::from_i32(31), None);
        assert_eq!(PlayerAnimation::from_i32(36), Some(PlayerAnimation::FlagStand2Run));
    }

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

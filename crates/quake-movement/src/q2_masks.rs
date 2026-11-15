// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 constants table (masks, flags, enums).
//! Pure core of `src/movement/q2/types.ts` (ContentsT, PmflagsT,
//! ButtonT, PmTypeT, mask definitions) plus the trace-mask selector
//! from `src/movement/q2/index.ts`.
//!
//! Interface/struct shapes (`ClassicPmove`, `TraceT`, …) stay type-level;
//! this module ports the numeric contract.

/// Axis indices for angle arrays.
pub const PITCH: usize = 0;
pub const YAW: usize = 1;
pub const ROLL: usize = 2;
pub const SURF_SLICK: i32 = 2;
pub const STEP_SIZE: i32 = 18;
pub const MAX_TOUCH: usize = 32;

// Contents.
pub const CONTENTS_SOLID: i32 = 1;
pub const CONTENTS_WINDOW: i32 = 2;
pub const CONTENTS_LAVA: i32 = 8;
pub const CONTENTS_SLIME: i32 = 16;
pub const CONTENTS_WATER: i32 = 32;
pub const CONTENTS_CURRENT_0: i32 = 1 << 18;
pub const CONTENTS_CURRENT_90: i32 = 1 << 19;
pub const CONTENTS_CURRENT_180: i32 = 1 << 20;
pub const CONTENTS_CURRENT_270: i32 = 1 << 21;
pub const CONTENTS_CURRENT_UP: i32 = 1 << 22;
pub const CONTENTS_CURRENT_DOWN: i32 = 1 << 23;
pub const CONTENTS_LADDER: i32 = 1 << 29;
pub const CONTENTS_NO_WATERJUMP: i32 = 1 << 13;
pub const CONTENTS_PLAYERCLIP: i32 = 1 << 16;
pub const CONTENTS_MONSTER: i32 = 1 << 25;
pub const CONTENTS_PLAYER: i32 = 1 << 30;

// Masks.
pub const MASK_SOLID: i32 = CONTENTS_SOLID | CONTENTS_WINDOW;
pub const MASK_DEADSOLID: i32 = MASK_SOLID | CONTENTS_PLAYERCLIP;
pub const MASK_PLAYERSOLID: i32 =
    MASK_DEADSOLID | CONTENTS_MONSTER | CONTENTS_PLAYER;
pub const MASK_CLASSIC_PLAYERSOLID: i32 = MASK_DEADSOLID | CONTENTS_MONSTER;
pub const MASK_WATER: i32 = CONTENTS_WATER | CONTENTS_LAVA | CONTENTS_SLIME;
pub const MASK_CURRENT: i32 = CONTENTS_CURRENT_0
    | CONTENTS_CURRENT_90
    | CONTENTS_CURRENT_180
    | CONTENTS_CURRENT_270
    | CONTENTS_CURRENT_UP
    | CONTENTS_CURRENT_DOWN;

// Move flags.
pub const PMF_DUCKED: i32 = 1;
pub const PMF_JUMP_HELD: i32 = 2;
pub const PMF_ON_GROUND: i32 = 4;
pub const PMF_TIME_WATERJUMP: i32 = 8;
pub const PMF_TIME_LAND: i32 = 16;
pub const PMF_TIME_TELEPORT: i32 = 32;
pub const PMF_NO_POSITIONAL_PREDICTION: i32 = 64;
pub const PMF_ON_LADDER: i32 = 128;
pub const PMF_NO_ANGULAR_PREDICTION: i32 = 256;
pub const PMF_IGNORE_PLAYER_COLLISION: i32 = 512;
pub const PMF_TIME_TRICK: i32 = 1024;

// Buttons.
pub const BUTTON_ATTACK: i32 = 1;
pub const BUTTON_USE: i32 = 2;
pub const BUTTON_HOLSTER: i32 = 4;
pub const BUTTON_JUMP: i32 = 8;
pub const BUTTON_CROUCH: i32 = 16;
pub const BUTTON_ANY: i32 = 128;

// Refdef flags.
pub const RDF_UNDERWATER: i32 = 1;

// Classic pmove types.
pub const PM_NORMAL: i32 = 0;
pub const PM_SPECTATOR: i32 = 1;
pub const PM_DEAD: i32 = 2;
pub const PM_GIB: i32 = 3;
pub const PM_FREEZE: i32 = 4;

// Kex/rerelease types (extra grapple + noclip).
pub const KEX_PM_GRAPPLE: i32 = 1;
pub const KEX_PM_NOCLIP: i32 = 2;

// Stuck results.
pub const STUCK_GOOD_POSITION: i32 = 0;
pub const STUCK_FIXED: i32 = 1;
pub const STUCK_NO_GOOD_POSITION: i32 = 2;

// Water levels.
pub const WATER_NONE: i32 = 0;
pub const WATER_FEET: i32 = 1;
pub const WATER_WAIST: i32 = 2;
pub const WATER_UNDER: i32 = 3;

/// Trace mask selector from `moveQ2ClassicPhysics`:
/// authoritative dead players use DEADSOLID, all else CLASSIC_PLAYERSOLID.
pub fn trace_mask(authoritative: bool, dead: bool) -> i32 {
    if authoritative && dead {
        MASK_DEADSOLID
    } else {
        MASK_CLASSIC_PLAYERSOLID
    }
}

/// Leaf-contents mode: classic keeps stored, rerelease merges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeafContents {
    Stored,
    Merged,
}

/// `element` bounds check: index accessor returning `None` out of range.
pub fn element<'a, T>(values: &'a [T], index: usize) -> Option<&'a T> {
    values.get(index)
}

#[cfg(test)]
mod q2_masks_tests {
    use super::*;

    #[test]
    fn mask_values() {
        assert_eq!(CONTENTS_SOLID, 1);
        assert_eq!(CONTENTS_WATER, 32);
        assert_eq!(CONTENTS_CURRENT_0, 1 << 18);
        assert_eq!(CONTENTS_LADDER, 1 << 29);
        assert_eq!(CONTENTS_MONSTER, 1 << 25);
        assert_eq!(CONTENTS_PLAYER, 1 << 30);
        assert_eq!(MASK_SOLID, 3);
        assert_eq!(MASK_DEADSOLID, 65539);
        assert_eq!(MASK_PLAYERSOLID, 1107361795);
        assert_eq!(MASK_CLASSIC_PLAYERSOLID, 33619971);
        assert_eq!(MASK_WATER, 56);
        assert_eq!(MASK_CURRENT, 16515072);
    }

    #[test]
    fn flags_and_enums() {
        assert_eq!((PITCH, YAW, ROLL), (0, 1, 2));
        assert_eq!(STEP_SIZE, 18);
        assert_eq!(MAX_TOUCH, 32);
        assert_eq!(PMF_DUCKED, 1);
        assert_eq!(PMF_ON_GROUND, 4);
        assert_eq!(PMF_TIME_TELEPORT, 32);
        assert_eq!(PMF_TIME_TRICK, 1024);
        assert_eq!((BUTTON_ATTACK, BUTTON_USE, BUTTON_JUMP, BUTTON_ANY), (1, 2, 8, 128));
        assert_eq!(RDF_UNDERWATER, 1);
        assert_eq!((PM_NORMAL, PM_SPECTATOR, PM_FREEZE), (0, 1, 4));
        assert_eq!((KEX_PM_GRAPPLE, KEX_PM_NOCLIP), (1, 2));
        assert_eq!((STUCK_GOOD_POSITION, STUCK_NO_GOOD_POSITION), (0, 2));
        assert_eq!((WATER_NONE, WATER_UNDER), (0, 3));
    }

    #[test]
    fn selectors() {
        assert_eq!(trace_mask(true, true), MASK_DEADSOLID);
        assert_eq!(trace_mask(true, false), MASK_CLASSIC_PLAYERSOLID);
        assert_eq!(trace_mask(false, true), MASK_CLASSIC_PLAYERSOLID);
        assert_eq!(LeafContents::Stored, LeafContents::Stored);
        assert_ne!(LeafContents::Stored, LeafContents::Merged);
        let values = [10.0, 20.0, 30.0];
        assert_eq!(element(&values, 1), Some(&20.0));
        assert_eq!(element(&values, 3), None);
    }
}

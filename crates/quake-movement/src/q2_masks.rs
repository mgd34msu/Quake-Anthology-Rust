// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 constants table (masks, flags, enums).
//! Pure core of `src/movement/q2/types.ts` (ContentsT, PmflagsT,
//! ButtonT, PmTypeT, mask definitions) plus the trace-mask selector
//! from `src/movement/q2/index.ts`.
//!
//! Interface/struct shapes (`ClassicPmove`, `TraceT`, …) stay type-level;
//! this module ports the numeric contract.

use crate::q2_types::{CsurfaceT, TraceT, Vec3};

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
pub const MASK_PLAYERSOLID: i32 = MASK_DEADSOLID | CONTENTS_MONSTER | CONTENTS_PLAYER;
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
pub fn element<T>(values: &[T], index: usize) -> Option<&T> {
    values.get(index)
}

// Missing `src/movement/q2/types.ts` type aliases (ported over the
// `q2_types.rs` shapes; the `SURF_SLICK` value is defined above).

/// `Vec4`: `[number, number, number, number]`.
pub type Vec4 = [f64; 4];

/// `KexCsurfaceT`: `CsurfaceT` alias for the rerelease path.
pub type KexCsurfaceT = CsurfaceT;

/// `KexTraceT`: `TraceT` alias for the rerelease path.
pub type KexTraceT = TraceT;

/// `PmTraceFn`: hull trace `(start, mins, maxs, end) -> TraceT`, used as `Box<PmTraceFn>`.
pub type PmTraceFn = dyn FnMut(Vec3, Vec3, Vec3, Vec3) -> TraceT;

/// `SurfflagsT` namespace: `{ SURF_SLICK }`.
pub struct SurfflagsT;

impl SurfflagsT {
    pub const SURF_SLICK: i32 = 2;
}

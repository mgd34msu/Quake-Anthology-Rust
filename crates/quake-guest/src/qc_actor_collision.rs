// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC actor collision.
//! Port of `src/compat/qc/actor-state.ts`
//! (`QcActorState.collision` / `QcActorState.motion`): solid,
//! model, owner, and movetype projection kernels.
//! VM word I/O stays host-bound.

/// Shared solid kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharedSolid {
    None,
    Trigger,
    Brush,
    Box,
}

/// `collision`: solid-word mapping (with the rerelease corpse
/// flag). TS compares the word exactly (`solid === 0` etc.), so
/// fractional words fall through to `box` instead of truncating.
pub fn collision_solid(solid_word: f64, rerelease: bool) -> (SharedSolid, bool) {
    let corpse = solid_word == 5.0 && rerelease;
    let kind = if solid_word == 0.0 || (solid_word == 5.0 && !corpse) {
        SharedSolid::None
    } else if solid_word == 1.0 {
        SharedSolid::Trigger
    } else if solid_word == 4.0 {
        SharedSolid::Brush
    } else {
        SharedSolid::Box
    };
    (kind, corpse)
}

/// Brush model: `*<n>` parses to the model index (an unparseable
/// suffix reads as index 0, matching the sibling host projection);
/// otherwise slot 0 is the world and others carry no model.
pub fn brush_model(name: &str, slot: usize) -> Option<i32> {
    if let Some(rest) = name.strip_prefix('*') {
        Some(rest.parse::<i32>().unwrap_or(0))
    } else if slot == 0 {
        Some(0)
    } else {
        None
    }
}

/// `collision` owner word: a zero word carries no owner; the VM
/// reference lookup itself stays host-bound.
pub fn collision_owner(owner_word: i32) -> bool {
    owner_word != 0
}

/// Collision flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CollisionFlags {
    pub monster: bool,
    pub item: bool,
}

pub fn collision_flags(flags: i32) -> CollisionFlags {
    CollisionFlags {
        monster: (flags & 32) != 0,
        item: (flags & 256) != 0,
    }
}

/// Motion kind. Mirrors the `Q2Motion` kind strings in
/// `actor-state.ts` `motion`: `stationary`, `step`, `fly`,
/// `toss`, `push`, `fly-missile`, `bounce`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionKind {
    Stationary,
    Step,
    Fly,
    /// Legacy variant retained for API compatibility;
    /// `motion_kind` never returns it because TS maps
    /// movetype 6 to `toss`, not `walk`.
    Walk,
    Toss,
    Push,
    FlyMissile,
    Bounce,
    /// Movetype outside the id1 switch; TS throws
    /// `Unsupported id1 movetype <n>` for these.
    Unsupported,
}

/// `motion` movetype mapping. Movetype 11 (`gib`) maps to
/// `bounce` unconditionally here because this word-only
/// kernel carries no rerelease flag; the rerelease gate
/// itself lives in the host path
/// (`QcActorState::motion` in `qc_world_host`).
pub fn motion_kind(move_type: i32) -> MotionKind {
    match move_type {
        0 | 8 => MotionKind::Stationary,
        3 | 4 => MotionKind::Step,
        5 => MotionKind::Fly,
        6 => MotionKind::Toss,
        7 => MotionKind::Push,
        9 => MotionKind::FlyMissile,
        10 | 11 => MotionKind::Bounce,
        _ => MotionKind::Unsupported,
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC actor collision.
//! Port of `src/compat/qc/actor-state.ts`
//! (`QcActorState.collision`): solid/model projection kernels.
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
/// flag).
pub fn collision_solid(solid_word: f64, rerelease: bool) -> (SharedSolid, bool) {
    let solid = solid_word.trunc() as i32;
    let corpse = solid == 5 && rerelease;
    let kind = match solid {
        0 => SharedSolid::None,
        1 => SharedSolid::Trigger,
        4 => SharedSolid::Brush,
        5 if !corpse => SharedSolid::None,
        _ => SharedSolid::Box,
    };
    (kind, corpse)
}

/// Brush model: `*<n>` parses to the model index; otherwise
/// slot 0 is the world and others carry no model.
pub fn brush_model(name: &str, slot: usize) -> Option<i32> {
    if let Some(rest) = name.strip_prefix('*') {
        rest.parse::<i32>().ok()
    } else if slot == 0 {
        Some(0)
    } else {
        None
    }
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

/// Motion kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionKind {
    Stationary,
    Step,
    Fly,
    Walk,
}

pub fn motion_kind(move_type: i32) -> MotionKind {
    match move_type {
        0 | 8 => MotionKind::Stationary,
        3 | 4 => MotionKind::Step,
        5 => MotionKind::Fly,
        6 => MotionKind::Walk,
        _ => MotionKind::Stationary,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collision_kernels() {
        assert_eq!(collision_solid(1.0, false).0, SharedSolid::Trigger);
        assert_eq!(collision_solid(4.0, false).0, SharedSolid::Brush);
        assert_eq!(collision_solid(5.0, true).1, true);
        assert_eq!(collision_solid(5.0, false).0, SharedSolid::None);
        assert_eq!(collision_solid(0.0, false).0, SharedSolid::None);
        assert_eq!(brush_model("*3", 0), Some(3));
        assert_eq!(brush_model("foo", 0), Some(0));
        assert_eq!(brush_model("foo", 1), None);
        let flags = collision_flags(32 | 256);
        assert!(flags.monster);
        assert!(flags.item);
        assert_eq!(motion_kind(0), MotionKind::Stationary);
        assert_eq!(motion_kind(3), MotionKind::Step);
        assert_eq!(motion_kind(5), MotionKind::Fly);
    }
}

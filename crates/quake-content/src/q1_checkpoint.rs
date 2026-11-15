// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 foundation checkpoint kernels. Pure core of
//! `src/content/q1/foundation/checkpoint.ts`: the captured source-field
//! table and checkpoint format constants.

/// Checkpoint format tag.
pub const CHECKPOINT_FORMAT: &str = "q1-foundation";
/// Checkpoint versions.
pub const CHECKPOINT_VERSIONS: [i32; 2] = [5, 6];
/// Legacy animation modes.
pub const LEGACY_ANIMATION_MODES: [&str; 7] =
    ["stand", "walk", "run", "attack", "leap", "pain", "death"];

/// Captured source fields in capture order (scalar fields).
pub const CAPTURED_SCALARS: [&str; 28] = [
    "model",
    "frame",
    "skin",
    "effects",
    "solid",
    "movement",
    "target",
    "targetname",
    "killtarget",
    "message",
    "delay",
    "spawnflags",
    "sounds",
    "wait",
    "speed",
    "damage",
    "maxHealth",
    "aimedDamage",
    "nextThink",
    "originalModel",
    "state",
    "attackFinished",
    "count",
    "activated",
    "projectile",
    "projectileWeapon",
    "waterLevel",
    "waterType",
];

/// Captured vector fields in capture order.
pub const CAPTURED_VECTORS: [&str; 6] = ["pos1", "pos2", "dest1", "dest2", "movedir", "mangle"];

/// Captured misc fields: movementFlags, idealYaw, yawSpeed, attackState,
/// angularVelocity, triggerBounds.
pub const CAPTURED_MISC: [&str; 6] = [
    "movementFlags",
    "idealYaw",
    "yawSpeed",
    "attackState",
    "angularVelocity",
    "triggerBounds",
];

/// Total captured source fields (28 + 6 + 6 = 40).
pub fn captured_field_count() -> usize {
    CAPTURED_SCALARS.len() + CAPTURED_VECTORS.len() + CAPTURED_MISC.len()
}

/// Checkpoint version 6 saves the animation in the base controller.
pub fn foundation_version(legacy: bool) -> i32 {
    if legacy {
        5
    } else {
        6
    }
}

/// Legacy animation mode validity.
pub fn valid_legacy_mode(mode: &str) -> bool {
    LEGACY_ANIMATION_MODES.contains(&mode)
}

#[cfg(test)]
mod q1_checkpoint_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(CHECKPOINT_FORMAT, "q1-foundation");
        assert_eq!(CHECKPOINT_VERSIONS, [5, 6]);
        assert_eq!(LEGACY_ANIMATION_MODES.len(), 7);
        assert_eq!(CAPTURED_SCALARS.len(), 28);
        assert_eq!(CAPTURED_VECTORS.len(), 6);
        assert_eq!(CAPTURED_MISC.len(), 6);
        assert_eq!(captured_field_count(), 40);
        assert_eq!(CAPTURED_SCALARS[0], "model");
        assert_eq!(CAPTURED_VECTORS[0], "pos1");
        assert_eq!(CAPTURED_MISC[5], "triggerBounds");
        assert_eq!(foundation_version(true), 5);
        assert_eq!(foundation_version(false), 6);
        assert!(valid_legacy_mode("walk"));
        assert!(!valid_legacy_mode("jump"));
    }
}

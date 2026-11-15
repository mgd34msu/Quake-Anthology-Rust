// SPDX-License-Identifier: GPL-2.0-or-later
//! Legacy bot action flags.
//! Port of `src/compat/qvm/legacy-bot-syscalls.ts` (`legacyBotActionFlags`).

/// Legacy jump/up and crouch/down intentionally share source bits.
pub fn legacy_bot_action_flags(flags: i64) -> i64 {
    // Modern flag values.
    const RESPAWN: i64 = 0x08;
    const JUMP: i64 = 0x10;
    const MOVE_UP: i64 = 0x20;
    const CROUCH: i64 = 0x80;
    const MOVE_DOWN: i64 = 0x100;
    const MOVE_FORWARD: i64 = 0x200;
    const MOVE_BACK: i64 = 0x800;
    const MOVE_LEFT: i64 = 0x1000;
    const MOVE_RIGHT: i64 = 0x2000;
    const DELAYED_JUMP: i64 = 0x8000;
    const TALK: i64 = 0x10000;
    const GESTURE: i64 = 0x20000;
    const WALK: i64 = 0x80000;
    let fields: [(i64, i64); 11] = [
        (RESPAWN, 4),
        (JUMP | MOVE_UP, 8),
        (CROUCH | MOVE_DOWN, 16),
        (MOVE_FORWARD, 32),
        (MOVE_BACK, 64),
        (MOVE_LEFT, 128),
        (MOVE_RIGHT, 256),
        (DELAYED_JUMP, 512),
        (TALK, 1024),
        (GESTURE, 2048),
        (WALK, 4096),
    ];
    let mut result = flags & 3;
    for (modern, legacy) in fields {
        if flags & modern != 0 {
            result |= legacy;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_low_bits() {
        assert_eq!(legacy_bot_action_flags(0), 0);
        assert_eq!(legacy_bot_action_flags(3), 3);
        assert_eq!(legacy_bot_action_flags(0x100000), 0);
    }

    #[test]
    fn maps_modern_to_legacy() {
        // RESPAWN 0x08 -> 4
        assert_eq!(legacy_bot_action_flags(0x08), 4);
        // JUMP 0x10 -> 8; MOVE_UP 0x20 -> 8 (shared bit, idempotent)
        assert_eq!(legacy_bot_action_flags(0x10), 8);
        assert_eq!(legacy_bot_action_flags(0x20), 8);
        assert_eq!(legacy_bot_action_flags(0x30), 8);
        // CROUCH 0x80 / MOVE_DOWN 0x100 -> 16
        assert_eq!(legacy_bot_action_flags(0x80), 16);
        assert_eq!(legacy_bot_action_flags(0x100), 16);
        // MOVE_FORWARD 0x200 -> 32
        assert_eq!(legacy_bot_action_flags(0x200), 32);
        // Combined: low bits kept, fields ORed.
        assert_eq!(legacy_bot_action_flags(0x208 | 1), 4 | 32 | 1);
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 addon trigger kernels. Pure core of
//! `src/content/q1/addons/triggers.ts`.

/// MESSAGE_ALL flag.
pub const MESSAGE_ALL: i32 = 8388608;
/// Counter spawnflag.
pub const COUNTER_SPAWNFLAG: i32 = 1;
/// Counter sacrifice spawnflag.
pub const SACRIFICE_SPAWNFLAG: i32 = 2;
/// Counter default count.
pub const COUNTER_DEFAULT: i32 = 2;

/// Counter message key for a count.
pub fn counter_message(count: i32, sacrifice: bool) -> &'static str {
    match count {
        0 => {
            if sacrifice {
                "$mg3_qc_sacricie_count_complete"
            } else {
                "$qc_sequence_completed"
            }
        }
        1 => {
            if sacrifice {
                "$mg3_qc_sacricie_count_1_more"
            } else {
                "$qc_one_more"
            }
        }
        2 => {
            if sacrifice {
                "$mg3_qc_sacricie_count_2_more"
            } else {
                "$qc_two_more"
            }
        }
        3 => {
            if sacrifice {
                "$mg3_qc_sacricie_count_3_more"
            } else {
                "$qc_three_more"
            }
        }
        4..=8 if sacrifice => "$mg3_qc_sacricie_count_more",
        _ => {
            if sacrifice {
                "$mg3_qc_sacricie_count_more"
            } else {
                "$qc_more_go"
            }
        }
    }
}
/// Rune counter gate: rune count >= required.
pub fn rune_gate(rune_count: usize, required: usize) -> bool {
    rune_count >= required
}
/// bn_relay gate table: (yes, no, bit).
pub const BN_RELAY: [(i32, i32, i32); 3] = [(1, 8, 64), (2, 16, 256), (4, 32, 128)];
/// bn_relay passes when spawnflag/flag pairs agree.
pub fn bn_relay_ok(spawnflags: i32, flags: i32) -> bool {
    BN_RELAY.iter().all(|(yes, no, bit)| {
        !((spawnflags & yes) != 0 && (flags & bit) == 0)
            && !((spawnflags & no) != 0 && (flags & bit) != 0)
    })
}

#[cfg(test)]
mod q1_addon_triggers_tests {
    use super::*;

    #[test]
    fn messages() {
        assert_eq!(MESSAGE_ALL, 8388608);
        assert_eq!(COUNTER_SPAWNFLAG, 1);
        assert_eq!(SACRIFICE_SPAWNFLAG, 2);
        assert_eq!(COUNTER_DEFAULT, 2);
        assert_eq!(counter_message(0, false), "$qc_sequence_completed");
        assert_eq!(counter_message(0, true), "$mg3_qc_sacricie_count_complete");
        assert_eq!(counter_message(1, false), "$qc_one_more");
        assert_eq!(counter_message(2, false), "$qc_two_more");
        assert_eq!(counter_message(3, false), "$qc_three_more");
        assert_eq!(counter_message(9, false), "$qc_more_go");
        assert_eq!(counter_message(1, true), "$mg3_qc_sacricie_count_1_more");
        assert_eq!(counter_message(5, true), "$mg3_qc_sacricie_count_more");
        assert_eq!(counter_message(9, true), "$mg3_qc_sacricie_count_more");
    }

    #[test]
    fn gates() {
        assert!(rune_gate(4, 2));
        assert!(!rune_gate(1, 2));
        assert_eq!(BN_RELAY.len(), 3);
        assert!(bn_relay_ok(0, 0));
        assert!(bn_relay_ok(1, 64));
        assert!(!bn_relay_ok(1, 0));
        assert!(!bn_relay_ok(8, 64));
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 addon campaign + commands kernels. Pure core of
//! `src/content/q1/addons/campaign.ts`, `commands.ts`.

/// MG1 all-sigils mask.
pub const MG1_ALL_SIGILS: i32 = 31;
/// MG1 last-sigil shift.
pub const MG1_LAST_SIGIL_SHIFT: i32 = 6;
/// MG3 rune mask.
pub const MG3_RUNE_MASK: i32 = 15;
/// Bloody Nightmare flags.
pub const BLOODY_ACTIVE: i32 = 64;
pub const BLOODY_DISCOVERED: i32 = 128;
pub const BLOODY_NEWGAME: i32 = 256;
/// Last sigil.
pub fn mg1_last_sigil(flags: i32) -> i32 {
    (flags >> MG1_LAST_SIGIL_SHIFT) & MG1_ALL_SIGILS
}
/// Clear last sigil.
pub fn mg1_clear_last_sigil(flags: i32) -> i32 {
    flags & !(MG1_ALL_SIGILS << MG1_LAST_SIGIL_SHIFT)
}
/// MG3 rune count.
pub fn mg3_rune_count(flags: i32) -> usize {
    [1, 2, 4, 8]
        .iter()
        .filter(|bit| (flags & **bit) != 0)
        .count()
}
/// First missing rune bit.
pub fn first_missing_rune(flags: i32) -> Option<i32> {
    [1, 2, 4, 8].into_iter().find(|bit| (flags & bit) == 0)
}
/// Gib-monster damage.
pub const GIB_MONSTER_DAMAGE: usize = 4000;
/// Omnicide movement flags.
pub const OMNICIDE_MOVE_FLAGS: i32 = 32 | 16384;
/// Developer impulses.
pub fn is_developer_impulse(program: &str, impulse: i32) -> bool {
    if impulse == 219 {
        program == "mg1" || program == "mg3"
    } else {
        program == "mg3"
            && ((100..=105).contains(&impulse)
                || (111..=122).contains(&impulse)
                || impulse == 222
                || impulse == 223
                || impulse == 227
                || impulse == 228)
    }
}
/// noKeys ammo table: (item, count, capacity).
pub const NOKEYS_AMMO: [(&str, usize, usize); 4] = [
    ("q1:ammo/rockets", 100, 100),
    ("q1:ammo/nails", 200, 200),
    ("q1:ammo/shells", 100, 100),
    ("q1:ammo/cells", 200, 100),
];
/// Rune impulse 101-105 flag value.
pub fn rune_impulse_flag(impulse: i32) -> i32 {
    if impulse == 105 {
        15
    } else {
        2i32.pow((impulse - 101) as u32)
    }
}

#[cfg(test)]
mod q1_addon_commands_tests {
    use super::*;

    #[test]
    fn campaign_flags() {
        assert_eq!(MG1_ALL_SIGILS, 31);
        assert_eq!(MG1_LAST_SIGIL_SHIFT, 6);
        assert_eq!(MG3_RUNE_MASK, 15);
        assert_eq!(mgr_sigil(), 31);
        assert_eq!(mg1_clear_last_sigil(0x7FF), 0x3F);
        assert_eq!(mg3_rune_count(15), 4);
        assert_eq!(mg3_rune_count(0), 0);
        assert_eq!(mg3_rune_count(5), 2);
        assert_eq!(first_missing_rune(5), Some(2));
        assert_eq!(first_missing_rune(15), None);
        assert_eq!(GIB_MONSTER_DAMAGE, 4000);
        assert_eq!(OMNICIDE_MOVE_FLAGS, 16416);
        assert_eq!(rune_impulse_flag(101), 1);
        assert_eq!(rune_impulse_flag(104), 8);
        assert_eq!(rune_impulse_flag(105), 15);
    }

    fn mgr_sigil() -> i32 {
        mg1_last_sigil((31 << 6) | 0x1F)
    }

    #[test]
    fn impulses() {
        assert!(is_developer_impulse("mg1", 219));
        assert!(is_developer_impulse("mg3", 219));
        assert!(!is_developer_impulse("mg2", 219));
        assert!(is_developer_impulse("mg3", 100));
        assert!(is_developer_impulse("mg3", 105));
        assert!(is_developer_impulse("mg3", 111));
        assert!(is_developer_impulse("mg3", 122));
        assert!(is_developer_impulse("mg3", 222));
        assert!(is_developer_impulse("mg3", 228));
        assert!(!is_developer_impulse("mg3", 106));
        assert!(!is_developer_impulse("mg3", 230));
        assert!(!is_developer_impulse("mg1", 100));
        assert_eq!(NOKEYS_AMMO.len(), 4);
        assert_eq!(NOKEYS_AMMO[3], ("q1:ammo/cells", 200, 100));
        assert_eq!(BLOODY_ACTIVE, 64);
        assert_eq!(BLOODY_DISCOVERED, 128);
        assert_eq!(BLOODY_NEWGAME, 256);
    }
}

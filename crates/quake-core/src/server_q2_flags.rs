// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 source deathmatch flags.
//! Pure core of `src/settings/server/q2-owner.ts`:
//! `q2SourceDeathmatchFlags` and the random-items booleans.

/// One (cvar, mask, inverted) latch from
/// `q2SourceDeathmatchFlags`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceLatch {
    pub cvar: &'static str,
    pub mask: u32,
    pub inverted: bool,
}

pub const SOURCE_LATCHES: &[SourceLatch] = &[
    SourceLatch { cvar: "g_dm_weapons_stay", mask: 4, inverted: false },
    SourceLatch { cvar: "g_dm_instant_items", mask: 16, inverted: false },
    SourceLatch { cvar: "g_dm_same_level", mask: 32, inverted: false },
    SourceLatch { cvar: "g_dm_no_quad_drop", mask: 16384, inverted: true },
    SourceLatch { cvar: "g_infinite_ammo", mask: 8192, inverted: false },
    SourceLatch { cvar: "g_no_health", mask: 1, inverted: false },
    SourceLatch { cvar: "g_no_items", mask: 2, inverted: false },
    SourceLatch { cvar: "g_no_armor", mask: 2048, inverted: false },
];

/// Merge rerelease cvars into `dmflags` (truncated to i32 first).
pub fn source_deathmatch_flags(dmflags_trunc: i32, values: &[(u32, bool)]) -> i32 {
    let mut flags = dmflags_trunc;
    for (index, enabled) in values.iter().enumerate() {
        let latch = &SOURCE_LATCHES[index];
        let on = enabled.1 != latch.inverted;
        if on {
            flags |= latch.mask as i32;
        } else {
            flags &= !(latch.mask as i32);
        }
    }
    flags
}

/// Random-items booleans from cvars plus source flags.
pub fn random_items(
    random_items_cvar: bool,
    no_mines_cvar: bool,
    no_nukes_cvar: bool,
    no_spheres_cvar: bool,
    source_flags: i32,
) -> (bool, bool, bool, bool) {
    (
        random_items_cvar,
        no_mines_cvar || (source_flags & 0x20000) != 0,
        no_nukes_cvar || (source_flags & 0x80000) != 0,
        no_spheres_cvar || (source_flags & 0x40000) != 0,
    )
}

/// Player numeric defaults (cvar, rule, default).
pub const PLAYER_NUMBERS: &[(&str, &str, &str)] = &[
    ("maxspectators", "maxSpectators", "4"),
    ("flood_msgs", "floodMessages", "4"),
    ("flood_persecond", "floodSeconds", "4"),
    ("flood_waitdelay", "floodWaitSeconds", "10"),
    ("sv_rollspeed", "rollSpeed", "200"),
    ("sv_rollangle", "rollAngle", "2"),
    ("run_pitch", "runPitch", "0.002"),
    ("run_roll", "runRoll", "0.005"),
    ("bob_up", "bobUp", "0.005"),
    ("bob_pitch", "bobPitch", "0.002"),
    ("bob_roll", "bobRoll", "0.002"),
];

#[cfg(test)]
mod server_q2_flags_tests {
    use super::*;

    fn all_on() -> Vec<(u32, bool)> {
        SOURCE_LATCHES.iter().map(|l| (l.mask, true)).collect()
    }

    #[test]
    fn merge() {
        assert_eq!(SOURCE_LATCHES.len(), 8);
        let flags = source_deathmatch_flags(0, &all_on());
        // no_quad_drop is inverted: cvar on means quad DROP OFF (bit cleared).
        assert_eq!(flags & 16384, 0);
        assert_eq!(flags & 4, 4);
        assert_eq!(flags & 2048, 2048);
        let off = SOURCE_LATCHES.iter().map(|_| (0, false)).collect::<Vec<_>>();
        let flags = source_deathmatch_flags(0x1_0000, &off);
        assert_eq!(flags & 16384, 16384);
        assert_eq!(flags & 4, 0);
    }

    #[test]
    fn random_items_bits() {
        assert_eq!(random_items(true, false, false, false, 0), (true, false, false, false));
        assert_eq!(random_items(false, false, false, false, 0x20000), (false, true, false, false));
        assert_eq!(random_items(false, false, true, false, 0), (false, false, true, false));
        assert_eq!(PLAYER_NUMBERS.len(), 11);
        assert_eq!(PLAYER_NUMBERS[0].0, "maxspectators");
    }
}

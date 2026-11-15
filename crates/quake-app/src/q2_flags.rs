// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 source deathmatch flags.
//! Pure core of `q2SourceDeathmatchFlags` from `src/settings/server/q2-owner.ts`:
//! classic reads `dmflags` directly; rerelease derives the bits from
//! the `g_*` compatibility cvars.

/// `q2SourceDeathmatchFlags` for the classic dialect.
pub fn q2_source_deathmatch_flags_classic(dmflags: f64) -> i64 {
    dmflags.trunc() as i64
}

/// `q2SourceDeathmatchFlags` for the rerelease dialect.
pub fn q2_source_deathmatch_flags_rerelease(dmflags: f64, values: &[(String, f64)]) -> i64 {
    let lookup = |name: &str| values.iter().find(|(entry, _)| entry == name).map(|(_, value)| *value).unwrap_or(0.0);
    let mut flags = q2_source_deathmatch_flags_classic(dmflags);
    for (name, mask, inverted) in [
        ("g_dm_weapons_stay", 4i64, false),
        ("g_dm_instant_items", 16, false),
        ("g_dm_same_level", 32, false),
        ("g_dm_no_quad_drop", 16384, true),
        ("g_infinite_ammo", 8192, false),
        ("g_no_health", 1, false),
        ("g_no_items", 2, false),
        ("g_no_armor", 2048, false),
    ] {
        let enabled = (lookup(name) != 0.0) != inverted;
        flags = if enabled { flags | mask } else { flags & !mask };
    }
    flags
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(pairs: &[(&str, f64)]) -> Vec<(String, f64)> {
        pairs.iter().map(|(name, value)| (name.to_string(), *value)).collect()
    }

    #[test]
    fn classic_passes_dmflags_through() {
        assert_eq!(q2_source_deathmatch_flags_classic(37.9), 37);
        assert_eq!(q2_source_deathmatch_flags_classic(-1.5), -1);
    }

    #[test]
    fn rerelease_sets_and_clears_bits() {
        // dmflags starts empty; g_no_health + g_no_items set bits 1,2. The inverted
        // no-quad-drop rule reads enabled by default, so bit 16384 stays set.
        let result = q2_source_deathmatch_flags_rerelease(0.0, &values(&[("g_no_health", 1.0), ("g_no_items", 1.0)]));
        assert_eq!(result, 1 | 2 | 16384);
        // weapons stay sets bit 4; no-quad-drop at 0 enables its inverted bit.
        let result = q2_source_deathmatch_flags_rerelease(0.0, &values(&[("g_dm_weapons_stay", 1.0), ("g_dm_no_quad_drop", 0.0)]));
        assert_eq!(result, 4 | 16384);
        // an enabled quad-drop cvar clears its inverted bit
        let result = q2_source_deathmatch_flags_rerelease(16384.0, &values(&[("g_dm_no_quad_drop", 1.0)]));
        assert_eq!(result, 0);
    }

    #[test]
    fn rerelease_keeps_existing_bits() {
        // dmflags bits 4/16/32 clear (cvars read 0), armor adds 2048,
        // inverted quad-drop default adds 16384.
        let result = q2_source_deathmatch_flags_rerelease(100.0, &values(&[("g_no_armor", 1.0)]));
        assert_eq!(result, 64 | 2048 | 16384);
    }
}

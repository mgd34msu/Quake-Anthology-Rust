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
    let lookup = |name: &str| {
        values
            .iter()
            .find(|(entry, _)| entry == name)
            .map(|(_, value)| *value)
            .unwrap_or(0.0)
    };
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

// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 weapon pauses+fires. Pure core of
//! `src/content/q2/foundation/weapons/definitions.ts` (pauses/fires rows).

/// Pauses and fires: (name, pauses, fires).
pub const PAUSES_FIRES: [(&str, &[i32], &[i32]); 11] = [
    ("blaster", &[19, 32], &[5]),
    ("shotgun", &[22, 28, 34], &[8, 9]),
    ("supershotgun", &[29, 42, 57], &[7]),
    ("machinegun", &[23, 45], &[4, 5]),
    (
        "chaingun",
        &[38, 43, 51, 61],
        &[
            5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21,
        ],
    ),
    ("grenades", &[29, 34, 39, 48], &[12]),
    ("grenadelauncher", &[34, 51, 59], &[6]),
    ("rocketlauncher", &[25, 33, 42, 50], &[5]),
    ("hyperblaster", &[56], &[6, 7, 8, 9, 10, 11]),
    ("railgun", &[56], &[4]),
    ("bfg", &[39, 45, 50, 55], &[9, 17]),
];

/// Pause frames for a weapon.
pub fn pauses(name: &str) -> Option<&'static [i32]> {
    PAUSES_FIRES
        .iter()
        .find(|entry| entry.0 == name)
        .map(|entry| entry.1)
}
/// Fire frames for a weapon.
pub fn fires(name: &str) -> Option<&'static [i32]> {
    PAUSES_FIRES
        .iter()
        .find(|entry| entry.0 == name)
        .map(|entry| entry.2)
}
/// Total pause frames.
pub fn total_pauses() -> usize {
    PAUSES_FIRES.iter().map(|entry| entry.1.len()).sum()
}
/// Total fire frames.
pub fn total_fires() -> usize {
    PAUSES_FIRES.iter().map(|entry| entry.2.len()).sum()
}

#[cfg(test)]
mod q2_weapon_pauses_tests {
    use super::*;

    #[test]
    fn rows() {
        assert_eq!(PAUSES_FIRES.len(), 11);
        assert_eq!(pauses("chaingun"), Some(&[38, 43, 51, 61][..]));
        assert_eq!(fires("chaingun").map(|frames| frames.len()), Some(17));
        assert_eq!(pauses("hyperblaster"), Some(&[56][..]));
        assert_eq!(fires("bfg"), Some(&[9, 17][..]));
        assert_eq!(pauses("nope"), None);
        assert_eq!(fires("nope"), None);
    }

    #[test]
    fn totals() {
        assert_eq!(total_pauses(), 31);
        assert_eq!(total_fires(), 35);
    }
}

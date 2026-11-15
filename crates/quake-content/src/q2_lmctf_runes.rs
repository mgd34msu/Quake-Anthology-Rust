// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 LMCTF runes + CTF flag kernels. Pure core of
//! `src/content/q2/multiplayer/lmctf/runes.ts`, `types.ts`, and
//! `src/content/q2/multiplayer/ctf/flags.ts`. Runtime wiring stays host-bound.

/// One LMCTF rune definition.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RuneDef {
    pub kind: &'static str,
    pub bit: i32,
    pub classname: &'static str,
    pub item: &'static str,
    pub model: &'static str,
    pub icon: &'static str,
    pub name: &'static str,
}

/// The five LMCTF runes.
pub const LMCTF_RUNES: &[RuneDef] = &[
    RuneDef {
        kind: "damage",
        bit: 1,
        classname: "damage_rune",
        item: "q2:damage_rune",
        model: "models/ctf/damage/tris.md2",
        icon: "a_strength",
        name: "Damage Artifact",
    },
    RuneDef {
        kind: "haste",
        bit: 4,
        classname: "haste_rune",
        item: "q2:haste_rune",
        model: "models/ctf/haste/tris.md2",
        icon: "a_haste",
        name: "Haste Artifact",
    },
    RuneDef {
        kind: "resist",
        bit: 2,
        classname: "resist_rune",
        item: "q2:resist_rune",
        model: "models/ctf/resist/tris.md2",
        icon: "a_resist",
        name: "Resist Artifact",
    },
    RuneDef {
        kind: "regen",
        bit: 8,
        classname: "regen_rune",
        item: "q2:regen_rune",
        model: "models/ctf/regen/tris.md2",
        icon: "a_regen",
        name: "Regen Artifact",
    },
    RuneDef {
        kind: "vampire",
        bit: 16,
        classname: "vampire_rune",
        item: "q2:vampire_rune",
        model: "models/ctf/resist/tris.md2",
        icon: "k_redkey",
        name: "Vampire Artifact",
    },
];

/// Looks up a rune definition by classname.
pub fn rune_definition(classname: &str) -> Option<&'static RuneDef> {
    LMCTF_RUNES.iter().find(|r| r.classname == classname)
}

/// Rune bounds (min/max).
pub const RUNE_BOUNDS: ([f64; 3], [f64; 3]) = ([-15.0, -15.0, -15.0], [15.0, 15.0, 15.0]);
/// Rune spawn point pick: random index clamped to [0, 20] - 1.
pub fn rune_spot_index(random: f64, spots: usize) -> usize {
    let pick = (random * spots as f64).trunc().clamp(0.0, 20.0) as usize;
    pick.saturating_sub(1)
}
/// Rune animation frames: 0..=1 forward, 5..=15 backward.
pub fn rune_forward(frame: i32, forward: bool) -> Option<bool> {
    if forward && frame >= 5 {
        Some(false)
    } else if !forward && frame <= 0 {
        Some(true)
    } else {
        None
    }
}
/// CTF flag teams by classname: red/blue flags, else None.
pub fn ctf_flag_team(classname: &str) -> Option<&'static str> {
    match classname {
        "item_flag_team1" => Some("red"),
        "item_flag_team2" => Some("blue"),
        _ => None,
    }
}
/// CTF flag team color names.
pub fn ctf_team_name(team: &str) -> &'static str {
    match team {
        "red" => "Red",
        "blue" => "Blue",
        _ => "Unknown",
    }
}

#[cfg(test)]
mod lmctf_rune_tests {
    use super::*;

    #[test]
    fn runes() {
        assert_eq!(LMCTF_RUNES.len(), 5);
        assert_eq!(rune_definition("damage_rune").unwrap().bit, 1);
        assert_eq!(rune_definition("haste_rune").unwrap().bit, 4);
        assert_eq!(rune_definition("resist_rune").unwrap().bit, 2);
        assert_eq!(rune_definition("regen_rune").unwrap().bit, 8);
        assert_eq!(rune_definition("vampire_rune").unwrap().bit, 16);
        assert_eq!(
            rune_definition("vampire_rune").unwrap().model,
            "models/ctf/resist/tris.md2"
        );
        assert!(rune_definition("nope").is_none());
        assert_eq!(RUNE_BOUNDS, ([-15.0, -15.0, -15.0], [15.0, 15.0, 15.0]));
        assert_eq!(rune_spot_index(0.0, 10), 0);
        assert_eq!(rune_spot_index(0.99, 10), 8);
        assert_eq!(rune_forward(5, true), Some(false));
        assert_eq!(rune_forward(0, false), Some(true));
        assert_eq!(rune_forward(1, false), None);
    }

    #[test]
    fn flags() {
        assert_eq!(ctf_flag_team("item_flag_team1"), Some("red"));
        assert_eq!(ctf_flag_team("item_flag_team2"), Some("blue"));
        assert_eq!(ctf_flag_team("item_flag"), None);
        assert_eq!(ctf_team_name("red"), "Red");
        assert_eq!(ctf_team_name("blue"), "Blue");
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 soldier/infantry roster. Pure core of
//! `src/content/q2/foundation/monsters/index.ts` (the built-in soldier family).
//! The monsties runtime stays host-bound.

/// One soldier variant row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoldierVariant {
    pub classname: &'static str,
    pub health: f64,
    pub weapon: &'static str,
    pub skin: i32,
    pub count: i32,
    /// Edition expansion gate: None = both, Some("rerelease") = rerelease only.
    pub expansion: Option<&'static str>,
}

/// The six built-in soldier variants (classic three + rerelease Xatrix three).
pub const SOLDIER_VARIANTS: &[SoldierVariant] = &[
    SoldierVariant {
        classname: "monster_soldier_light",
        health: 20.0,
        weapon: "blaster",
        skin: 0,
        count: 0,
        expansion: None,
    },
    SoldierVariant {
        classname: "monster_soldier",
        health: 30.0,
        weapon: "shotgun",
        skin: 2,
        count: 2,
        expansion: None,
    },
    SoldierVariant {
        classname: "monster_soldier_ss",
        health: 40.0,
        weapon: "machinegun",
        skin: 4,
        count: 4,
        expansion: None,
    },
    SoldierVariant {
        classname: "monster_soldier_ripper",
        health: 50.0,
        weapon: "blaster",
        skin: 6,
        count: 0,
        expansion: Some("rerelease"),
    },
    SoldierVariant {
        classname: "monster_soldier_hypergun",
        health: 60.0,
        weapon: "shotgun",
        skin: 8,
        count: 2,
        expansion: Some("rerelease"),
    },
    SoldierVariant {
        classname: "monster_soldier_lasergun",
        health: 70.0,
        weapon: "machinegun",
        skin: 10,
        count: 4,
        expansion: Some("rerelease"),
    },
];

/// Looks up a soldier variant by classname.
pub fn soldier_variant(classname: &str) -> Option<&'static SoldierVariant> {
    SOLDIER_VARIANTS.iter().find(|v| v.classname == classname)
}

/// Variant availability: expansion null, or edition match.
pub fn variant_available(variant: &SoldierVariant, edition: &str) -> bool {
    match variant.expansion {
        None => true,
        Some(ex) => ex == edition,
    }
}

/// Infantry gib health by edition: classic -40, rerelease -65.
pub fn infantry_gib(rerelease: bool) -> f64 {
    if rerelease {
        -65.0
    } else {
        -40.0
    }
}
/// Infantry species stats (shared).
pub const INFANTRY_HEALTH: f64 = 100.0;
pub const INFANTRY_MASS: f64 = 200.0;
pub const INFANTRY_MODEL: &str = "models/monsters/infantry/tris.md2";
pub const INFANTRY_CLASSNAME: &str = "monster_infantry";
pub const INFANTRY_KIND: &str = "infantry";
pub const INFANTRY_INITIAL_MOVE: &str = "infantry_move_stand";
/// Soldier species stats (shared).
pub const SOLDIER_GIB: f64 = -30.0;
pub const SOLDIER_MASS: f64 = 100.0;
pub const SOLDIER_MODEL: &str = "models/monsters/soldier/tris.md2";
pub const SOLDIER_KIND: &str = "soldier";
pub const SOLDIER_INITIAL_MOVE: &str = "soldier_move_stand1";
/// Soldier blind fire enabled except machinegun variants.
pub fn soldier_blind_fire(weapon: &str) -> bool {
    weapon != "machinegun"
}

#[cfg(test)]
mod variant_tests {
    use super::*;

    #[test]
    fn roster() {
        assert_eq!(SOLDIER_VARIANTS.len(), 6);
        assert_eq!(soldier_variant("monster_soldier").unwrap().health, 30.0);
        assert_eq!(
            soldier_variant("monster_soldier").unwrap().weapon,
            "shotgun"
        );
        assert_eq!(
            soldier_variant("monster_soldier_lasergun").unwrap().skin,
            10
        );
        assert!(soldier_variant("monster_nope").is_none());
        let ripper = soldier_variant("monster_soldier_ripper").unwrap();
        assert!(!variant_available(ripper, "classic"));
        assert!(variant_available(ripper, "rerelease"));
        let classic = soldier_variant("monster_soldier_light").unwrap();
        assert!(variant_available(classic, "classic"));
        assert!(variant_available(classic, "rerelease"));
        assert_eq!(infantry_gib(false), -40.0);
        assert_eq!(infantry_gib(true), -65.0);
        assert_eq!(INFANTRY_HEALTH, 100.0);
        assert_eq!(INFANTRY_MASS, 200.0);
        assert_eq!(INFANTRY_MODEL, "models/monsters/infantry/tris.md2");
        assert_eq!(INFANTRY_CLASSNAME, "monster_infantry");
        assert_eq!(INFANTRY_INITIAL_MOVE, "infantry_move_stand");
        assert_eq!(SOLDIER_GIB, -30.0);
        assert_eq!(SOLDIER_MASS, 100.0);
        assert_eq!(SOLDIER_MODEL, "models/monsters/soldier/tris.md2");
        assert_eq!(SOLDIER_INITIAL_MOVE, "soldier_move_stand1");
        assert!(soldier_blind_fire("shotgun"));
        assert!(!soldier_blind_fire("machinegun"));
    }
}

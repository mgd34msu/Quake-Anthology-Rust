// SPDX-License-Identifier: GPL-2.0-or-later
//! MG3 infected variant decisions.
//! Port of `src/content/q1/addons/monsters/infected/species.ts`
//! (`infectedKind`, `infectedSpecies`) as entity-free decision cores.
//! Species records resolve through `q1_species`.

/// MG3 infected variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InfectedKind {
    Army,
    Knight,
    Enforcer,
    Hellknight,
}

impl InfectedKind {
    pub fn as_str(self) -> &'static str {
        match self {
            InfectedKind::Army => "army",
            InfectedKind::Knight => "knight",
            InfectedKind::Enforcer => "enforcer",
            InfectedKind::Hellknight => "hellknight",
        }
    }
}

/// Infected classnames to their variant.
pub const INFECTED_CLASSNAMES: [(&str, InfectedKind); 4] = [
    ("monster_army_infected", InfectedKind::Army),
    ("monster_knight_infected", InfectedKind::Knight),
    ("monster_enforcer_infected", InfectedKind::Enforcer),
    ("monster_hell_knight_infected", InfectedKind::Hellknight),
];

/// `infectedClassnames` lookup.
pub fn infected_classname_kind(classname: &str) -> Option<InfectedKind> {
    INFECTED_CLASSNAMES
        .iter()
        .find(|entry| entry.0 == classname)
        .map(|entry| entry.1)
}

/// `infectedKind` validation part (entity-free): the stored kind string
/// must name a variant, otherwise the source names the classname.
pub fn infected_kind_of(value: &str, classname: &str) -> Result<InfectedKind, String> {
    match value {
        "army" => Ok(InfectedKind::Army),
        "knight" => Ok(InfectedKind::Knight),
        "enforcer" => Ok(InfectedKind::Enforcer),
        "hellknight" => Ok(InfectedKind::Hellknight),
        _ => Err(format!("Missing MG3 infected variant on {classname}")),
    }
}

/// Target base species name before overrides (`transformed` maps army and
/// knight to zombie, the other variants to demon).
pub fn infected_species_name(kind: InfectedKind, transformed: bool) -> &'static str {
    if transformed {
        match kind {
            InfectedKind::Army | InfectedKind::Knight => "zombie",
            InfectedKind::Enforcer | InfectedKind::Hellknight => "demon",
        }
    } else {
        kind.as_str()
    }
}

/// Corpse variant bits for an unrisen hellknight (spawnflags selects which
/// corpse frames to use; none means the base frames).
pub fn infected_corpse_variant(spawnflags: i32) -> Option<u8> {
    if spawnflags & 65536 != 0 {
        Some(1)
    } else if spawnflags & 8388608 != 0 {
        Some(2)
    } else {
        None
    }
}

/// Corpse stand/run animation pair for a variant.
pub fn infected_corpse_animation(variant: u8) -> Option<(&'static str, &'static str)> {
    match variant {
        1 => Some(("hknight_corpse1", "hknight_corpse1_rise0")),
        2 => Some(("hknight_corpse2", "hknight_corpse2_rise0")),
        _ => None,
    }
}

/// Species-record override applied after the base lookup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InfectedOverride {
    Base,
    /// Zombie: melee-only, no missile.
    ZombieMelee,
    /// Enforcer: large hull bounds.
    EnforcerBounds,
    /// Unrisen hellknight corpse frames.
    HellknightCorpse(u8),
}

/// `infectedSpecies` override decision for the resolved species name.
pub fn infected_override(species: &str, kind: InfectedKind, risen: bool, spawnflags: i32) -> InfectedOverride {
    let _ = kind;
    if species == "zombie" {
        return InfectedOverride::ZombieMelee;
    }
    if species == "enforcer" {
        return InfectedOverride::EnforcerBounds;
    }
    if species != "hellknight" || risen {
        return InfectedOverride::Base;
    }
    match infected_corpse_variant(spawnflags) {
        Some(variant) => InfectedOverride::HellknightCorpse(variant),
        None => InfectedOverride::Base,
    }
}

#[cfg(test)]
mod q1_infected_tests {
    use super::*;

    #[test]
    fn classname_and_kind() {
        assert_eq!(infected_classname_kind("monster_army_infected"), Some(InfectedKind::Army));
        assert_eq!(
            infected_classname_kind("monster_hell_knight_infected"),
            Some(InfectedKind::Hellknight)
        );
        assert_eq!(infected_classname_kind("monster_army"), None);
        assert_eq!(infected_kind_of("knight", "c"), Ok(InfectedKind::Knight));
        assert_eq!(
            infected_kind_of("bad", "monster_x"),
            Err("Missing MG3 infected variant on monster_x".to_string())
        );
    }

    #[test]
    fn species_and_overrides() {
        assert_eq!(infected_species_name(InfectedKind::Army, true), "zombie");
        assert_eq!(infected_species_name(InfectedKind::Knight, true), "zombie");
        assert_eq!(infected_species_name(InfectedKind::Enforcer, true), "demon");
        assert_eq!(infected_species_name(InfectedKind::Hellknight, false), "hellknight");
        assert_eq!(infected_override("zombie", InfectedKind::Army, false, 0), InfectedOverride::ZombieMelee);
        assert_eq!(
            infected_override("enforcer", InfectedKind::Enforcer, false, 0),
            InfectedOverride::EnforcerBounds
        );
        assert_eq!(
            infected_override("hellknight", InfectedKind::Hellknight, false, 65536),
            InfectedOverride::HellknightCorpse(1)
        );
        assert_eq!(
            infected_override("hellknight", InfectedKind::Hellknight, false, 8388608),
            InfectedOverride::HellknightCorpse(2)
        );
        assert_eq!(infected_override("hellknight", InfectedKind::Hellknight, true, 65536), InfectedOverride::Base);
        assert_eq!(infected_override("hellknight", InfectedKind::Hellknight, false, 0), InfectedOverride::Base);
        assert_eq!(infected_corpse_animation(1), Some(("hknight_corpse1", "hknight_corpse1_rise0")));
        assert_eq!(infected_corpse_animation(2), Some(("hknight_corpse2", "hknight_corpse2_rise0")));
        assert_eq!(infected_corpse_animation(0), None);
    }
}

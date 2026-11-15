// SPDX-License-Identifier: GPL-2.0-or-later
//! Monster roster slots.
//! Port of `src/content/monsters/roster.ts`
//! (`campaignMonsterSlots`, `defaultMonsterRoster`): authored entry
//! points per family with replacement-preference roles, resolved
//! against a monster source registry (`monster_catalog`).

/// Game family selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameFamily {
    Q1,
    Q2,
    Q3,
}

/// Monster role (replacement preference, not behavioral equivalence).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MonsterRole {
    Trooper,
    Ranged,
    Melee,
    Leaper,
    Grenadier,
    Rocket,
    Artillery,
    Hybrid,
    Heavy,
    Flying,
    Aquatic,
    Boss,
    Special,
}

impl MonsterRole {
    /// Role name in source order.
    pub fn name(&self) -> &'static str {
        match self {
            MonsterRole::Trooper => "trooper",
            MonsterRole::Ranged => "ranged",
            MonsterRole::Melee => "melee",
            MonsterRole::Leaper => "leaper",
            MonsterRole::Grenadier => "grenadier",
            MonsterRole::Rocket => "rocket",
            MonsterRole::Artillery => "artillery",
            MonsterRole::Hybrid => "hybrid",
            MonsterRole::Heavy => "heavy",
            MonsterRole::Flying => "flying",
            MonsterRole::Aquatic => "aquatic",
            MonsterRole::Boss => "boss",
            MonsterRole::Special => "special",
        }
    }
}

/// One roster slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonsterRosterSlot {
    pub classname: &'static str,
    pub role: MonsterRole,
}

/// Q1 role tables.
pub const Q1_ROLES: [(MonsterRole, &[&str]); 13] = [
    (MonsterRole::Trooper, &["monster_army", "monster_army_infected"]),
    (MonsterRole::Ranged, &["monster_enforcer", "monster_enforcer_infected"]),
    (
        MonsterRole::Melee,
        &["monster_dog", "monster_knight", "monster_knight_infected"],
    ),
    (MonsterRole::Leaper, &["monster_demon1", "monster_demodog"]),
    (MonsterRole::Grenadier, &["monster_ogre", "monster_ogre_marksman"]),
    (MonsterRole::Rocket, &["monster_ogre_rocket"]),
    (MonsterRole::Artillery, &["monster_shalrath", "monster_scourge"]),
    (
        MonsterRole::Hybrid,
        &[
            "monster_hell_knight",
            "monster_hell_knight_infected",
            "monster_ranged_knight",
        ],
    ),
    (MonsterRole::Heavy, &["monster_shambler"]),
    (MonsterRole::Flying, &["monster_wizard", "monster_wrath"]),
    (MonsterRole::Aquatic, &["monster_fish", "monster_eel"]),
    (
        MonsterRole::Boss,
        &[
            "monster_boss",
            "monster_oldone",
            "monster_armagon",
            "monster_dragon",
            "monster_super_wrath",
            "monster_boss_final",
            "monster_oldone_new",
            "monster_super_shambler",
        ],
    ),
    (
        MonsterRole::Special,
        &[
            "monster_zombie",
            "monster_tarbaby",
            "monster_gremlin",
            "monster_decoy",
            "monster_spikemine",
            "monster_sword",
            "monster_lava_man",
            "monster_morph",
            "monster_mummy",
            "monster_vomit",
            "monster_dragon_dead",
            "monster_ghost",
            "monster_orb",
            "monster_szombie",
        ],
    ),
];

/// Q2 role tables.
pub const Q2_ROLES: [(MonsterRole, &[&str]); 13] = [
    (MonsterRole::Trooper, &["monster_soldier", "monster_soldier_light"]),
    (
        MonsterRole::Ranged,
        &[
            "monster_infantry",
            "monster_soldier_ss",
            "monster_soldier_hypergun",
            "monster_soldier_lasergun",
            "monster_soldier_ripper",
        ],
    ),
    (MonsterRole::Melee, &["monster_berserk"]),
    (MonsterRole::Leaper, &["monster_mutant"]),
    (MonsterRole::Grenadier, &["monster_gunner", "monster_guncmdr"]),
    (MonsterRole::Rocket, &["monster_chick", "monster_chick_heat"]),
    (
        MonsterRole::Artillery,
        &["monster_gladiator", "monster_gladb", "monster_arachnid"],
    ),
    (MonsterRole::Hybrid, &["monster_brain"]),
    (
        MonsterRole::Heavy,
        &["monster_tank", "monster_tank_commander", "monster_shambler"],
    ),
    (
        MonsterRole::Flying,
        &["monster_flyer", "monster_floater", "monster_hover", "monster_daedalus"],
    ),
    (MonsterRole::Aquatic, &["monster_flipper"]),
    (
        MonsterRole::Boss,
        &[
            "monster_supertank",
            "monster_boss2",
            "monster_boss3_stand",
            "monster_jorg",
            "monster_makron",
            "monster_guardian",
            "monster_boss5",
            "monster_carrier",
            "monster_widow",
            "monster_widow2",
        ],
    ),
    (
        MonsterRole::Special,
        &[
            "monster_parasite",
            "monster_medic",
            "monster_medic_commander",
            "monster_fixbot",
            "monster_gekk",
            "monster_stalker",
            "monster_turret",
            "monster_kamikaze",
            "monster_tank_stand",
            "monster_commander_body",
        ],
    ),
];

/// Preferred replacement per role per family (boss/special unmapped).
pub const PREFERRED: [(GameFamily, MonsterRole, Option<&str>); 26] = [
    (GameFamily::Q1, MonsterRole::Trooper, Some("monster_army")),
    (GameFamily::Q1, MonsterRole::Ranged, Some("monster_enforcer")),
    (GameFamily::Q1, MonsterRole::Melee, Some("monster_demon1")),
    (GameFamily::Q1, MonsterRole::Leaper, Some("monster_demon1")),
    (GameFamily::Q1, MonsterRole::Grenadier, Some("monster_ogre")),
    (GameFamily::Q1, MonsterRole::Rocket, Some("monster_shalrath")),
    (GameFamily::Q1, MonsterRole::Artillery, Some("monster_shalrath")),
    (GameFamily::Q1, MonsterRole::Hybrid, Some("monster_hell_knight")),
    (GameFamily::Q1, MonsterRole::Heavy, Some("monster_shambler")),
    (GameFamily::Q1, MonsterRole::Flying, Some("monster_wizard")),
    (GameFamily::Q1, MonsterRole::Aquatic, Some("monster_fish")),
    (GameFamily::Q1, MonsterRole::Boss, None),
    (GameFamily::Q1, MonsterRole::Special, None),
    (GameFamily::Q2, MonsterRole::Trooper, Some("monster_soldier")),
    (GameFamily::Q2, MonsterRole::Ranged, Some("monster_infantry")),
    (GameFamily::Q2, MonsterRole::Melee, Some("monster_berserk")),
    (GameFamily::Q2, MonsterRole::Leaper, Some("monster_mutant")),
    (GameFamily::Q2, MonsterRole::Grenadier, Some("monster_gunner")),
    (GameFamily::Q2, MonsterRole::Rocket, Some("monster_chick")),
    (GameFamily::Q2, MonsterRole::Artillery, Some("monster_gladiator")),
    (GameFamily::Q2, MonsterRole::Hybrid, Some("monster_brain")),
    (GameFamily::Q2, MonsterRole::Heavy, Some("monster_tank")),
    (GameFamily::Q2, MonsterRole::Flying, Some("monster_flyer")),
    (GameFamily::Q2, MonsterRole::Aquatic, Some("monster_flipper")),
    (GameFamily::Q2, MonsterRole::Boss, None),
    (GameFamily::Q2, MonsterRole::Special, None),
];

/// Preferred replacement classname for a family and role.
pub fn preferred_replacement(family: GameFamily, role: MonsterRole) -> Option<&'static str> {
    PREFERRED
        .iter()
        .find(|(entry_family, entry_role, _)| *entry_family == family && *entry_role == role)
        .and_then(|(_, _, replacement)| *replacement)
}

/// One monster selection target: a replacement reference or the
/// map-defined marker (`MonsterSelectionTarget`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MonsterSelectionTarget {
    Reference {
        content: String,
        provider: String,
        classname: String,
    },
    MapDefined,
}

/// Replace-mode enemy selection keyed by classname.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnemyReplacement {
    pub by_classname: Vec<(String, MonsterSelectionTarget)>,
}

fn catalog_family(family: &str) -> Option<GameFamily> {
    match family {
        "q1" => Some(GameFamily::Q1),
        "q2" => Some(GameFamily::Q2),
        _ => None,
    }
}

/// `defaultMonsterRoster`: resolve authored slots against the target
/// provider source, preferring own-family creatures and the role
/// tables, with explicit overrides applied last.
pub fn default_monster_roster(
    authored: GameFamily,
    sources: &[crate::monster_catalog::MonsterSourceDefinition],
    target_provider: &str,
    target_content: &str,
    overrides: &[(String, MonsterSelectionTarget)],
) -> Result<EnemyReplacement, String> {
    let selected = sources
        .iter()
        .find(|source| source.provider == target_provider)
        .ok_or_else(|| format!("Unknown monster source: {target_provider}"))?;
    let selected_family = catalog_family(&selected.family)
        .ok_or_else(|| format!("Unknown monster source family: {}", selected.family))?;
    let has_creature = |classname: &str| selected.creatures.iter().any(|(name, _)| name == classname);
    let mut by_classname: Vec<(String, MonsterSelectionTarget)> = Vec::new();
    for slot in campaign_monster_slots(authored) {
        let classname: Option<&str> = if authored == GameFamily::Q2
            && selected_family == GameFamily::Q1
            && slot.classname == "monster_parasite"
        {
            Some("monster_dog")
        } else if authored == GameFamily::Q1
            && selected_family == GameFamily::Q2
            && slot.classname == "monster_dog"
        {
            Some("monster_parasite")
        } else if slot.role == MonsterRole::Boss || slot.role == MonsterRole::Special {
            None
        } else if selected_family == authored && has_creature(slot.classname) {
            Some(slot.classname)
        } else {
            preferred_replacement(selected_family, slot.role)
        };
        let target = match classname {
            Some(classname) if has_creature(classname) => MonsterSelectionTarget::Reference {
                content: target_content.to_string(),
                provider: target_provider.to_string(),
                classname: classname.to_string(),
            },
            _ => MonsterSelectionTarget::MapDefined,
        };
        by_classname.push((slot.classname.to_string(), target));
    }
    for (key, target) in overrides {
        if let Some(existing) = by_classname.iter_mut().find(|(name, _)| name == key) {
            existing.1 = target.clone();
        } else {
            by_classname.push((key.clone(), target.clone()));
        }
    }
    Ok(EnemyReplacement { by_classname })
}

/// Campaign monster slots for a family, sorted by classname.
pub fn campaign_monster_slots(family: GameFamily) -> Vec<MonsterRosterSlot> {
    let roles = match family {
        GameFamily::Q1 => &Q1_ROLES,
        GameFamily::Q2 => &Q2_ROLES,
        GameFamily::Q3 => return Vec::new(),
    };
    let mut result = Vec::new();
    for (role, classnames) in roles {
        for classname in *classnames {
            result.push(MonsterRosterSlot {
                classname,
                role: *role,
            });
        }
    }
    result.sort_by(|first, second| first.classname.cmp(second.classname));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_cover_families() {
        let q1 = campaign_monster_slots(GameFamily::Q1);
        let q2 = campaign_monster_slots(GameFamily::Q2);
        assert_eq!(q1.len(), 44);
        assert_eq!(q2.len(), 45);
        assert!(campaign_monster_slots(GameFamily::Q3).is_empty());
        // Sorted by classname.
        let mut sorted = q1.clone();
        sorted.sort_by(|a, b| a.classname.cmp(b.classname));
        assert_eq!(q1, sorted);
        assert_eq!(q1[0].classname, "monster_armagon");
        assert_eq!(q1[0].role, MonsterRole::Boss);
    }

    #[test]
    fn preferred_replacements() {
        assert_eq!(
            preferred_replacement(GameFamily::Q1, MonsterRole::Trooper),
            Some("monster_army")
        );
        assert_eq!(
            preferred_replacement(GameFamily::Q2, MonsterRole::Flying),
            Some("monster_flyer")
        );
        assert_eq!(
            preferred_replacement(GameFamily::Q1, MonsterRole::Boss),
            None
        );
        assert_eq!(
            preferred_replacement(GameFamily::Q3, MonsterRole::Trooper),
            None
        );
    }
}

#[cfg(test)]
mod roster_tests {
    use super::*;
    use crate::monster_catalog::{MonsterCreature, MonsterSourceDefinition};

    fn source(provider: &str, family: &str, creatures: &[&str]) -> MonsterSourceDefinition {
        MonsterSourceDefinition {
            provider: provider.to_string(),
            family: family.to_string(),
            edition: "classic".to_string(),
            program: "id1".to_string(),
            creatures: creatures
                .iter()
                .map(|name| (name.to_string(), MonsterCreature { resources: Vec::new() }))
                .collect(),
        }
    }

    #[test]
    fn roster_resolves() {
        let sources = vec![source("providerA", "q1", &[
            "monster_army",
            "monster_dog",
            "monster_shambler",
            "monster_wizard",
        ])];
        let roster = default_monster_roster(GameFamily::Q1, &sources, "providerA", "contentA", &[]).unwrap();
        let find = |name: &str| roster.by_classname.iter().find(|(key, _)| key == name).unwrap().1.clone();
        // Own-family creature kept.
        assert!(matches!(find("monster_army"), MonsterSelectionTarget::Reference { classname: ref c, .. } if c == "monster_army"));
        // No own creature: preferred for role (Melee -> monster_demon1 not in source -> map-defined).
        assert!(matches!(find("monster_knight"), MonsterSelectionTarget::MapDefined));
        // Boss -> map-defined.
        assert!(matches!(find("monster_armagon"), MonsterSelectionTarget::MapDefined));
        let overrides = vec![("monster_knight".to_string(), MonsterSelectionTarget::MapDefined)];
        assert!(default_monster_roster(
            GameFamily::Q1,
            &sources,
            "missing",
            "contentA",
            &overrides,
        )
        .is_err());
    }
}

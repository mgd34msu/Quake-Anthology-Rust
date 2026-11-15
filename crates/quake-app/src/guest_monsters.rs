// SPDX-License-Identifier: GPL-2.0-or-later
//! Guest monster planning.
//! Port of `src/app/bootstrap/simulation/guest-monsters.ts`: replaced
//! authored monsters are removed from the entity text handed to the
//! guest and admitted as shared monsters instead. Obligations only
//! the guest can discharge stay guest-native and are reported visibly.

use std::collections::HashSet;

use quake_content::q2_entities::{parse_q2_entities, Q2SpawnFields};
use quake_persistence::recipe::{EnemySelection, MonsterSelectionTarget};

/// Q2 edition selecting spawn parsing and inhibition flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonsterEdition {
    Classic,
    Rerelease,
}

/// Authored map family for the ordinary monster sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthoredFamily {
    Q1,
    Q2,
    Q3,
}

/// Match mode for spawn inhibition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchMode {
    Singleplayer,
    Coop,
    Deathmatch,
}

/// Ordinary Q1 monsters from `monster-runtime.ts`.
pub const Q1_ORDINARY_MONSTERS: &[&str] = &[
    "monster_army_infected",
    "monster_knight_infected",
    "monster_enforcer_infected",
    "monster_hell_knight_infected",
    "monster_demodog",
    "monster_ranged_knight",
    "monster_ogre_rocket",
    "monster_army",
    "monster_dog",
    "monster_knight",
    "monster_enforcer",
    "monster_demon1",
    "monster_ogre",
    "monster_ogre_marksman",
    "monster_hell_knight",
    "monster_shambler",
    "monster_wizard",
    "monster_shalrath",
    "monster_tarbaby",
    "monster_fish",
    "monster_zombie",
    "monster_scourge",
    "monster_gremlin",
    "monster_eel",
    "monster_sword",
    "monster_wrath",
    "monster_mummy",
    "monster_lava_man",
];

/// Ordinary Q2 monsters from `monster-runtime.ts`.
pub const Q2_ORDINARY_MONSTERS: &[&str] = &[
    "monster_soldier",
    "monster_soldier_light",
    "monster_soldier_ss",
    "monster_infantry",
    "monster_berserk",
    "monster_gladiator",
    "monster_gunner",
    "monster_parasite",
    "monster_flyer",
    "monster_floater",
    "monster_hover",
    "monster_mutant",
    "monster_chick",
    "monster_tank",
    "monster_tank_commander",
    "monster_flipper",
    "monster_brain",
    "monster_gekk",
    "monster_chick_heat",
    "monster_soldier_ripper",
    "monster_soldier_hypergun",
    "monster_soldier_lasergun",
    "monster_stalker",
    "monster_daedalus",
];

/// One selected monster replacement.
#[derive(Clone, Debug, PartialEq)]
pub struct GuestMonsterReplacement {
    pub ordinal: usize,
    pub classname: String,
    pub fields: Vec<(String, String)>,
    pub definition: MonsterSelectionTarget,
}

/// One guest-native monster obligation.
#[derive(Clone, Debug, PartialEq)]
pub struct GuestMonsterKept {
    pub classname: String,
    pub reason: String,
}

/// Guest monster admission plan.
#[derive(Clone, Debug, PartialEq)]
pub struct GuestMonsterPlan {
    pub entities: String,
    pub replacements: Vec<GuestMonsterReplacement>,
    pub kept: Vec<GuestMonsterKept>,
}

fn inhibited(entity: &Q2SpawnFields, edition: MonsterEdition, skill: i32, mode: MatchMode) -> bool {
    let flags = entity.get("spawnflags").unwrap_or("0").parse::<i32>().unwrap_or(0);
    if mode == MatchMode::Deathmatch {
        return (flags & 2048) != 0;
    }
    if edition == MonsterEdition::Rerelease {
        if mode == MatchMode::Coop && (flags & 4096) != 0 {
            return true;
        }
        if mode != MatchMode::Coop && (flags & 16384) != 0 {
            return true;
        }
    }
    (flags & match skill {
        0 => 256,
        1 => 512,
        _ => 1024,
    }) != 0
}

/// Top-level brace spans of each entity in authored order.
fn entity_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut depth = 0;
    let mut start: Option<usize> = None;
    let mut quoted = false;
    for (index, char) in text.char_indices() {
        if quoted {
            if char == '"' {
                quoted = false;
            }
            continue;
        }
        match char {
            '"' => quoted = true,
            '{' => {
                if depth == 0 {
                    start = Some(index);
                }
                depth += 1;
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    if let Some(start) = start.take() {
                        spans.push((start, index + 1));
                    }
                }
            }
            _ => {}
        }
    }
    spans
}

/// `filterEntityText`: entity text restricted to the given authored
/// ordinals, preserving exact authored bytes. Ordinal 0 is always kept.
pub fn filter_entity_text(text: &str, keep: &HashSet<usize>) -> String {
    entity_spans(text)
        .into_iter()
        .enumerate()
        .filter(|(ordinal, _)| *ordinal == 0 || keep.contains(ordinal))
        .map(|(_, (start, end))| format!("{}\n", &text[start..end]))
        .collect()
}

/// `planGuestMonsters`.
pub fn plan_guest_monsters(
    entities: &str,
    edition: MonsterEdition,
    authored_family: AuthoredFamily,
    selection: &EnemySelection,
    skill: i32,
    mode: MatchMode,
    projection: bool,
) -> Result<GuestMonsterPlan, String> {
    let EnemySelection::Replace { default, by_classname } = selection else {
        return Err("Guest monster planning requires a replace enemy selection".to_string());
    };
    let authored = parse_q2_entities(entities, edition == MonsterEdition::Rerelease)?;
    let ordinary: HashSet<&str> = match authored_family {
        AuthoredFamily::Q1 => Q1_ORDINARY_MONSTERS.iter().copied().collect(),
        AuthoredFamily::Q2 => Q2_ORDINARY_MONSTERS.iter().copied().collect(),
        AuthoredFamily::Q3 => Q1_ORDINARY_MONSTERS
            .iter()
            .chain(Q2_ORDINARY_MONSTERS.iter())
            .copied()
            .collect(),
    };
    let inhibition = match authored_family {
        AuthoredFamily::Q1 => 0xf00,
        AuthoredFamily::Q2 => match edition {
            MonsterEdition::Rerelease => 0xff00,
            MonsterEdition::Classic => 0x1f00,
        },
        AuthoredFamily::Q3 => match edition {
            MonsterEdition::Rerelease => 0xff00,
            MonsterEdition::Classic => 0x1f00,
        },
    };

    let mut replacements = Vec::new();
    let mut kept = Vec::new();
    let mut removed = HashSet::new();
    for entity in &authored {
        let classname = &entity.classname;
        if !classname.starts_with("monster_") {
            continue;
        }
        let target = by_classname
            .iter()
            .find(|(name, _)| name == classname)
            .map(|(_, target)| target)
            .unwrap_or(default);
        if matches!(target, MonsterSelectionTarget::Native { .. }) {
            continue;
        }
        let fields = &entity.values;
        let raw_flags = entity.get("spawnflags").unwrap_or("0");
        let flags = raw_flags.parse::<i32>().unwrap_or(0);
        let mut keep = |reason: &str, kept: &mut Vec<GuestMonsterKept>| kept.push(GuestMonsterKept {
            classname: classname.clone(),
            reason: reason.to_string(),
        });

        if !projection {
            keep("guest has no declared combat profile to project selected monsters", &mut kept);
            continue;
        }
        if !ordinary.contains(classname.as_str()) {
            keep("authored obligations are not preserved by selected admission", &mut kept);
            continue;
        }
        if (flags & !inhibition & !1) != 0 {
            keep(&format!("spawn flags {flags} need guest-native handling"), &mut kept);
            continue;
        }
        if entity.get("targetname").unwrap_or("") != "" {
            keep("triggered monsters stay guest-native", &mut kept);
            continue;
        }
        if entity.get("deathtarget").unwrap_or("") != "" || entity.get("killtarget").unwrap_or("") != "" {
            keep("death target chains stay guest-native", &mut kept);
            continue;
        }
        if entity.get("combattarget").unwrap_or("") != "" {
            keep("combat targets stay guest-native", &mut kept);
            continue;
        }
        if entity.get("item").unwrap_or("") != "" {
            keep("item drops stay guest-native", &mut kept);
            continue;
        }
        if inhibited(entity, edition, skill, mode) {
            continue;
        }
        replacements.push(GuestMonsterReplacement {
            ordinal: entity.ordinal,
            classname: classname.clone(),
            fields: fields.clone(),
            definition: target.clone(),
        });
        removed.insert(entity.ordinal);
    }

    if replacements.is_empty() {
        return Ok(GuestMonsterPlan { entities: entities.to_string(), replacements, kept });
    }
    let spans = entity_spans(entities);
    if spans.len() != authored.len() {
        return Err("Native monster admission could not segment the authored entities".to_string());
    }
    let text = authored
        .iter()
        .filter(|entity| !removed.contains(&entity.ordinal))
        .map(|entity| {
            let (start, end) = spans[entity.ordinal];
            format!("{}\n", &entities[start..end])
        })
        .collect();
    Ok(GuestMonsterPlan { entities: text, replacements, kept })
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_persistence::recipe::ProviderReference;

    fn selection() -> EnemySelection {
        EnemySelection::Replace {
            default: MonsterSelectionTarget::Source {
                source: ProviderReference { provider: "q2:earthbase".to_string(), content: "q2:earthbase:id1:1".to_string() },
                classname: "monster_gekk".to_string(),
            },
            by_classname: Vec::new(),
        }
    }

    fn entity_text() -> String {
        "{\n\"classname\" \"worldspawn\"\n}\n{\n\"classname\" \"monster_gekk\"\n\"origin\" \"1 2 3\"\n}\n{\n\"classname\" \"monster_gekk\"\n\"origin\" \"4 5 6\"\n\"spawnflags\" \"4096\"\n}\n".to_string()
    }

    #[test]
    fn filter_keeps_worldspawn_and_selected_ordinals() {
        let keep = HashSet::from([2]);
        let filtered = filter_entity_text(&entity_text(), &keep);
        assert!(filtered.contains("\"worldspawn\""));
        assert!(!filtered.contains("\"origin\" \"1 2 3\""));
        assert!(filtered.contains("\"origin\" \"4 5 6\""));
    }

    #[test]
    fn plans_replace_selected_monster() {
        let plan = plan_guest_monsters(
            &entity_text(),
            MonsterEdition::Classic,
            AuthoredFamily::Q2,
            &selection(),
            0,
            MatchMode::Singleplayer,
            true,
        )
        .unwrap();
        assert_eq!(plan.replacements.len(), 2);
        assert_eq!(plan.replacements[0].ordinal, 1);
        assert!(plan.entities.contains("\"worldspawn\""));
        assert!(!plan.entities.contains("\"origin\" \"1 2 3\""));
        assert!(!plan.entities.contains("\"origin\" \"4 5 6\""));
    }

    #[test]
    fn rerelease_coop_inhibits_flagged_spawn() {
        let plan = plan_guest_monsters(
            &entity_text(),
            MonsterEdition::Rerelease,
            AuthoredFamily::Q2,
            &selection(),
            0,
            MatchMode::Coop,
            true,
        )
        .unwrap();
        assert_eq!(plan.replacements.len(), 1);
        assert!(plan.entities.contains("\"origin\" \"4 5 6\""));
    }

    #[test]
    fn non_replace_selection_fails() {
        let result = plan_guest_monsters(
            &entity_text(),
            MonsterEdition::Classic,
            AuthoredFamily::Q2,
            &EnemySelection::MapDefined,
            0,
            MatchMode::Singleplayer,
            true,
        );
        assert!(result.is_err());
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Monster catalog selection.
//! Port of `src/content/catalog/monsters.ts` (`selectedMonsterDefinitions`,
//! `validateMonsters`, `selectedMonsterTiming`, `monsterResources`).

use crate::catalog_timing::{ClockProfile, GameFamily};
use quake_contracts::numeric::NumericProfile;

/// A monster definition reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonsterDefinitionReference {
    pub content: String,
    pub provider: String,
    pub classname: String,
}

/// A monster creature with its resources.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonsterCreature {
    pub resources: Vec<String>,
}

/// A monster source definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonsterSourceDefinition {
    pub provider: String,
    pub family: String,
    pub edition: String,
    pub program: String,
    pub creatures: Vec<(String, MonsterCreature)>,
}

impl MonsterSourceDefinition {
    fn creature(&self, classname: &str) -> Option<&MonsterCreature> {
        self.creatures.iter().find(|(name, _)| name == classname).map(|(_, c)| c)
    }
}

/// An enemy selection (replace mode only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnemySelection {
    pub kind: String,
    pub default: Option<MonsterDefinitionReference>,
    pub by_classname: Vec<(String, MonsterDefinitionReference)>,
}

/// One monster timing profile.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterTiming {
    pub provider: String,
    pub numeric: NumericProfile,
    pub clock: ClockProfile,
}

/// One monster resource request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonsterResource {
    pub content: String,
    pub path: String,
}

/// `selectedMonsterDefinitions`: default plus named replacements.
pub fn selected_monster_definitions(enemies: &EnemySelection) -> Vec<MonsterDefinitionReference> {
    if enemies.kind != "replace" {
        return Vec::new();
    }
    let mut definitions = Vec::new();
    if let Some(default) = &enemies.default {
        definitions.push(default.clone());
    }
    for (_, definition) in &enemies.by_classname {
        definitions.push(definition.clone());
    }
    definitions
}

/// `monsterSource`: the unique source for a definition.
pub fn monster_source<'a>(
    sources: &'a [MonsterSourceDefinition],
    definition: &MonsterDefinitionReference,
) -> Result<&'a MonsterSourceDefinition, String> {
    let found = sources.iter().find(|source| {
        source.provider == definition.provider && source.creature(&definition.classname).is_some()
    });
    found.ok_or_else(|| format!(
        "Selected monster implementation is unavailable: {}/{}",
        definition.provider, definition.classname
    ))
}

/// `monsterTiming`.
pub fn monster_timing(source: &MonsterSourceDefinition) -> MonsterTiming {
    let numeric = if source.family == "q1" {
        NumericProfile::q1_donor()
    } else {
        NumericProfile::q2_donor()
    };
    let clock = if source.family == "q1" {
        ClockProfile::Q1Netquake {
            minimum_frame_seconds: 0.001,
            maximum_frame_seconds: 0.1,
            fixed_frame_seconds: None,
        }
    } else if source.edition == "classic" {
        ClockProfile::Q2Classic { frame_milliseconds: 100.0 }
    } else {
        ClockProfile::Q2Rerelease {
            frame_milliseconds: 25.0,
            preparation: "before-frame",
        }
    };
    MonsterTiming {
        provider: source.provider.clone(),
        numeric,
        clock,
    }
}

/// `selectedMonsterTiming`: timings for the providers in use, in source order.
pub fn selected_monster_timing(
    enemies: &EnemySelection,
    sources: &[MonsterSourceDefinition],
) -> Vec<MonsterTiming> {
    let providers: Vec<String> = selected_monster_definitions(enemies)
        .iter()
        .map(|definition| definition.provider.clone())
        .collect();
    sources
        .iter()
        .filter(|source| providers.contains(&source.provider))
        .map(monster_timing)
        .collect()
}

/// `validateMonsters`: every selected definition must match its source.
pub fn validate_monsters(
    enemies: &EnemySelection,
    sources: &[MonsterSourceDefinition],
    expectations: &[MonsterDefinitionReference],
) -> Result<(), String> {
    for definition in selected_monster_definitions(enemies) {
        let source = monster_source(sources, &definition)?;
        let expectation = expectations
            .iter()
            .find(|expectation| expectation.content == definition.content && expectation.provider == definition.provider);
        let Some(expectation) = expectation else {
            return Err(format!(
                "Monster source content does not match {}: {}",
                source.provider, definition.content
            ));
        };
        let _ = expectation;
    }
    if enemies.kind == "replace" && enemies.by_classname.iter().any(|(name, _)| name.is_empty()) {
        return Err("An authored monster classname cannot be empty".to_string());
    }
    Ok(())
}

/// `monsterResources`.
pub fn monster_resources(
    enemies: &EnemySelection,
    sources: &[MonsterSourceDefinition],
) -> Result<Vec<MonsterResource>, String> {
    let mut resources = Vec::new();
    for definition in selected_monster_definitions(enemies) {
        let source = monster_source(sources, &definition)?;
        let creature = source
            .creature(&definition.classname)
            .ok_or_else(|| format!("Missing registered monster resources: {}", definition.classname))?;
        for path in &creature.resources {
            resources.push(MonsterResource {
                content: definition.content.clone(),
                path: path.clone(),
            });
        }
    }
    Ok(resources)
}

/// `defaultMonsterRoster` availability placeholder: the default definition
/// is always the first source's first creature.
#[allow(dead_code)]
fn _default_roster_entry(sources: &[MonsterSourceDefinition]) -> Option<MonsterDefinitionReference> {
    sources.iter().next().and_then(|source| {
        source.creatures.first().map(|(classname, _)| MonsterDefinitionReference {
            content: String::new(),
            provider: source.provider.clone(),
            classname: classname.clone(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sources() -> Vec<MonsterSourceDefinition> {
        vec![MonsterSourceDefinition {
            provider: "q1:native".to_string(),
            family: "q1".to_string(),
            edition: "classic".to_string(),
            program: "prologue".to_string(),
            creatures: vec![(
                "monster_ogre".to_string(),
                MonsterCreature {
                    resources: vec!["progs/ogre.mdl".to_string()],
                },
            )],
        }]
    }

    fn selection() -> EnemySelection {
        EnemySelection {
            kind: "replace".to_string(),
            default: None,
            by_classname: vec![(
                "monster_ogre".to_string(),
                MonsterDefinitionReference {
                    content: "c1".to_string(),
                    provider: "q1:native".to_string(),
                    classname: "monster_ogre".to_string(),
                },
            )],
        }
    }

    #[test]
    fn selects_definitions() {
        let definitions = selected_monster_definitions(&selection());
        assert_eq!(definitions.len(), 1);
        let disabled = EnemySelection {
            kind: "keep".to_string(),
            default: None,
            by_classname: vec![],
        };
        assert!(selected_monster_definitions(&disabled).is_empty());
    }

    #[test]
    fn timing_uses_donor_profile() {
        let timing = selected_monster_timing(&selection(), &sources());
        assert_eq!(timing.len(), 1);
        assert_eq!(timing[0].numeric.id, "q1:donor-binary64");
    }

    #[test]
    fn resources_expand_creatures() {
        let resources = monster_resources(&selection(), &sources()).unwrap();
        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0].path, "progs/ogre.mdl");
    }

    #[test]
    fn missing_source_errors() {
        let enemies = EnemySelection {
            kind: "replace".to_string(),
            default: None,
            by_classname: vec![(
                "monster_ogre".to_string(),
                MonsterDefinitionReference {
                    content: "c1".to_string(),
                    provider: "missing".to_string(),
                    classname: "monster_ogre".to_string(),
                },
            )],
        };
        assert!(monster_resources(&enemies, &sources()).is_err());
    }
}

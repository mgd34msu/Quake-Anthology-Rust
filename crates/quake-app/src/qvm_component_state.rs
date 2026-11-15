// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM component source entity extraction.
//! Port of `qvmWeaponInitializationEntities` from
//! `src/app/bootstrap/simulation/qvm-component-state.ts`.

use quake_formats::{parse_q1_entities, q1_entity_value};

const INITIALIZATION_CLASSES: &[&str] = &[
    "worldspawn",
    "info_player_start",
    "info_player_deathmatch",
    "info_player_intermission",
    "team_CTF_redplayer",
    "team_CTF_blueplayer",
    "team_CTF_redspawn",
    "team_CTF_bluespawn",
];

fn quote(value: &str) -> Result<String, String> {
    if value.contains('"') || value.contains('\0') {
        return Err("Unquotable QVM spawn field".to_string());
    }
    Ok(format!("\"{value}\""))
}

/// `qvmWeaponInitializationEntities`: keep only source initialization
/// entities and require exactly one authored worldspawn.
pub fn qvm_weapon_initialization_entities(text: &str) -> Result<String, String> {
    let entities = parse_q1_entities(text)?;
    let selected: Vec<_> = entities
        .iter()
        .filter(|entity| {
            INITIALIZATION_CLASSES.contains(&q1_entity_value(entity, "classname").unwrap_or(""))
        })
        .collect();
    if selected
        .iter()
        .filter(|entity| q1_entity_value(entity, "classname") == Some("worldspawn"))
        .count()
        != 1
    {
        return Err("QVM component requires one authored worldspawn".to_string());
    }
    let mut out = String::new();
    for entity in selected {
        out.push_str("{\n");
        let mut fields = Vec::new();
        for property in &entity.properties {
            fields.push(format!("{} {}", quote(&property.key)?, quote(&property.value)?));
        }
        out.push_str(&fields.join("\n"));
        out.push('\n');
        out.push_str("}\n");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_classes_and_quotes_fields() {
        let entities = qvm_weapon_initialization_entities(
            "{\n\"classname\" \"worldspawn\"\n\"message\" \"hello\"\n}\n{\n\"classname\" \"info_player_start\"\n\"origin\" \"1 2 3\"\n}\n{\n\"classname\" \"trigger_once\"\n\"target\" \"skip\"\n}\n",
        )
        .unwrap();
        assert_eq!(
            entities,
            "{\n\"classname\" \"worldspawn\"\n\"message\" \"hello\"\n}\n{\n\"classname\" \"info_player_start\"\n\"origin\" \"1 2 3\"\n}\n"
        );
    }

    #[test]
    fn requires_one_worldspawn() {
        let error = qvm_weapon_initialization_entities(
            "{\n\"classname\" \"info_player_start\"\n}\n",
        )
        .unwrap_err();
        assert_eq!(error, "QVM component requires one authored worldspawn");
    }

    #[test]
    fn rejects_unquotable_fields() {
        let text = "{\n\"classname\" \"worldspawn\"\n\"message\" ba\"d\n}\n";
        let error = qvm_weapon_initialization_entities(text).unwrap_err();
        assert_eq!(error, "Unquotable QVM spawn field");
    }
}

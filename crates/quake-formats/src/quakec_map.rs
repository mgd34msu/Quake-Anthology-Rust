// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC map entity normalization.
//! Port of `src/app/bootstrap/simulation/quakec-map.ts`
//! (`quakeCMapEntities`).

use crate::entities::{parse_q1_entities, q1_entity_value, Q1Entity, Q1Property};

/// Game mode selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1MapMode {
    Singleplayer,
    Coop,
    Deathmatch,
}

/// Decoded-world kind (port of the `kind` discriminant on the TS
/// `DecodedWorld` union: `Q1WorldGeometry | Q2WorldGeometry | Q3WorldGeometry`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodedWorldKind {
    Q1Bsp,
    Q2Bsp,
    Q3Bsp,
}

/// World-aware entry point (port of `quakeCMapEntities(world, mode)`).
/// A decoded Q1 BSP world is returned unchanged; every other world kind
/// goes through the parse-and-synthesize path.
pub fn quakec_map_entities_for_world(
    kind: DecodedWorldKind,
    entity_text: &str,
    mode: Q1MapMode,
) -> Result<String, String> {
    if kind == DecodedWorldKind::Q1Bsp {
        return Ok(entity_text.to_string());
    }
    quakec_map_entities(entity_text, mode)
}

/// Keep authored module fields; only add an equivalent missing
/// player-start role.
pub fn quakec_map_entities(entity_text: &str, mode: Q1MapMode) -> Result<String, String> {
    let mut entities = parse_q1_entities(entity_text)?;
    let wanted = if mode == Q1MapMode::Deathmatch {
        "info_player_deathmatch"
    } else {
        "info_player_start"
    };
    if !entities
        .iter()
        .any(|entity| q1_entity_value(entity, "classname") == Some(wanted))
    {
        let candidates: &[&str] = if mode == Q1MapMode::Deathmatch {
            &[
                "info_player_start",
                "info_player_coop",
                "team_CTF_redplayer",
                "team_CTF_blueplayer",
                "team_CTF_redspawn",
                "team_CTF_bluespawn",
            ]
        } else {
            &[
                "info_player_deathmatch",
                "team_CTF_redplayer",
                "team_CTF_blueplayer",
            ]
        };
        // Snapshot the authored entities; replacements are appended after.
        let authored = entities.clone();
        for entity in &authored {
            if !candidates.contains(&q1_entity_value(entity, "classname").unwrap_or("")) {
                continue;
            }
            let properties = entity
                .properties
                .iter()
                .map(|property| Q1Property {
                    key: property.key.clone(),
                    value: if property.key == "classname" {
                        wanted.to_string()
                    } else {
                        property.value.clone()
                    },
                })
                .collect();
            entities.push(Q1Entity { properties });
        }
    }
    entities.iter().try_fold(String::new(), |mut text, entity| {
        let mut rendered = String::from("{\n");
        for property in &entity.properties {
            rendered.push_str(&quote(&property.key)?);
            rendered.push(' ');
            rendered.push_str(&quote(&property.value)?);
            rendered.push('\n');
        }
        rendered.push_str("}\n");
        text.push_str(&rendered);
        Ok(text)
    })
}

fn quote(value: &str) -> Result<String, String> {
    if value.contains('"') || value.contains('\0') {
        return Err("QuakeC entity field cannot be quoted".to_string());
    }
    Ok(format!("\"{value}\""))
}

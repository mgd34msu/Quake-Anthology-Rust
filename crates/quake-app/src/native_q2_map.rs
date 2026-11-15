// SPDX-License-Identifier: GPL-2.0-or-later
//! Native Q2 map entity preparation.
//! Port of `src/app/bootstrap/simulation/native-q2-map.ts`
//! (`prepareNativeQ2Map`).

use quake_formats::{parse_q1_entities, q1_entity_value, Q1Entity};

/// Native Q2 map geometry description.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeQ2MapKind {
    Q1Bsp,
    Q2Bsp,
    Q3Bsp,
}

impl NativeQ2MapKind {
    pub fn name(self) -> &'static str {
        match self {
            NativeQ2MapKind::Q1Bsp => "q1-bsp",
            NativeQ2MapKind::Q2Bsp => "q2-bsp",
            NativeQ2MapKind::Q3Bsp => "q3-bsp",
        }
    }
}

/// Native Q2 map geometry accepted by `prepareNativeQ2Map`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeQ2MapGeometry {
    pub kind: NativeQ2MapKind,
    pub entities: &'static str,
    pub model_count: usize,
}

fn quote(value: &str) -> Result<String, String> {
    if value.contains('"') || value.contains('\0') {
        return Err("Native Quake II entity field cannot be quoted".to_string());
    }
    Ok(format!("\"{value}\""))
}

/// `prepareNativeQ2Map`: rewrite equivalent authored source entity roles.
pub fn prepare_native_q2_map(
    world: &NativeQ2MapGeometry,
    edition: &str,
    mode: &str,
) -> Result<String, String> {
    let maximum = if edition == "classic" { 255 } else { 8190 };
    if world.model_count > maximum {
        return Err("Native Quake II map exceeds source inline-model capacity".to_string());
    }
    if world.kind == NativeQ2MapKind::Q2Bsp {
        return Ok(world.entities.to_string());
    }
    let mut entities = parse_q1_entities(world.entities)?;
    for entity in &mut entities {
        let classname = q1_entity_value(entity, "classname").unwrap_or("").to_string();
        let replacement = if world.kind == NativeQ2MapKind::Q3Bsp {
            match classname.as_str() {
                "team_CTF_redflag" => Some("item_flag_team1"),
                "team_CTF_blueflag" => Some("item_flag_team2"),
                "team_CTF_redplayer" | "team_CTF_redspawn" => Some("info_player_team1"),
                "team_CTF_blueplayer" | "team_CTF_bluespawn" => Some("info_player_team2"),
                _ => None,
            }
        } else {
            None
        };
        if let Some(replacement) = replacement {
            for property in &mut entity.properties {
                if property.key == "classname" {
                    property.value = replacement.to_string();
                }
            }
        }
    }
    let wanted = if mode == "deathmatch" {
        "info_player_deathmatch"
    } else {
        "info_player_start"
    };
    let wanted_exists = entities
        .iter()
        .any(|entity| q1_entity_value(entity, "classname") == Some(wanted));
    if !wanted_exists {
        let equivalents: &[&str] = if mode == "deathmatch" {
            &[
                "info_player_start",
                "info_player_coop",
                "info_player_team1",
                "info_player_team2",
            ]
        } else {
            &["info_player_deathmatch"]
        };
        let originals: Vec<Q1Entity> = entities.clone();
        let mut appended = Vec::new();
        for entity in originals {
            let classname = q1_entity_value(&entity, "classname").unwrap_or("").to_string();
            if equivalents.contains(&classname.as_str()) {
                let mut copy = entity.clone();
                for property in &mut copy.properties {
                    if property.key == "classname" {
                        property.value = wanted.to_string();
                    }
                }
                appended.push(copy);
            }
        }
        entities.extend(appended);
    }
    let mut out = String::new();
    for entity in entities {
        out.push_str("{\n");
        let mut properties = Vec::new();
        for property in &entity.properties {
            properties.push(format!("{} {}", quote(&property.key)?, quote(&property.value)?));
        }
        out.push_str(&properties.join("\n"));
        out.push('\n');
        out.push_str("}\n");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geometry(kind: NativeQ2MapKind, entities: &'static str, model_count: usize) -> NativeQ2MapGeometry {
        NativeQ2MapGeometry { kind, entities, model_count }
    }

    #[test]
    fn aliases_spawn_equivalents_capacity_and_q2_passthrough() {
        let world = geometry(NativeQ2MapKind::Q3Bsp, "{\n\"classname\" \"team_CTF_redplayer\"\n\"origin\" \"1 2 3\"\n}\n{\n\"classname\" \"trigger_once\"\n}\n", 255);
        let prepared = prepare_native_q2_map(&world, "classic", "singleplayer").unwrap();
        assert!(prepared.contains("\"classname\" \"info_player_team1\""));
        assert!(!prepared.contains("\"classname\" \"info_player_start\""));

        let world = geometry(NativeQ2MapKind::Q3Bsp, "{\n\"classname\" \"info_player_deathmatch\"\n}\n", 100);
        let prepared = prepare_native_q2_map(&world, "classic", "singleplayer").unwrap();
        assert!(prepared.contains("\"classname\" \"info_player_deathmatch\""));
        assert!(prepared.contains("\"classname\" \"info_player_start\""));

        let world = geometry(NativeQ2MapKind::Q1Bsp, "{}", 256);
        let error = prepare_native_q2_map(&world, "classic", "singleplayer").unwrap_err();
        assert_eq!(error, "Native Quake II map exceeds source inline-model capacity");
        let world = geometry(NativeQ2MapKind::Q2Bsp, "not parsed", 1);
        assert_eq!(prepare_native_q2_map(&world, "classic", "singleplayer").unwrap(), "not parsed");
    }
}

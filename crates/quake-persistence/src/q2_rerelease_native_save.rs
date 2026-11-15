// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease native save codec.
//! Port of `decodeQ2RereleaseNativeSave` / `encodeQ2RereleaseNativeSave`
//! from `src/app/bootstrap/simulation/native-q2-rerelease-save.ts`.

use std::collections::HashSet;

use serde_json::{json, Value};

use crate::execution::{read_module, ModuleIdentity};
use crate::q1_foundation::read_saved_actor;
use crate::q2_foundation::read_q2_attack_checkpoint;
use crate::save_image::{ProviderCheckpoint, SavedActorId};
use crate::save_value::{
    decode_checkpoint_value, encode_checkpoint_value, SaveFormatError, SaveReader,
};
use crate::source_bytes::NATIVE_Q2_ORIGINAL_VERSION;

/// `Q2RereleaseNativeIdentity`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseNativeIdentity {
    pub module: ModuleIdentity,
    pub map: String,
}

/// Level state (configstrings + portals).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseLevelState {
    pub configstrings: Vec<(i64, String)>,
    pub portals: Vec<(i64, bool)>,
}

/// Saved actor reference (`RereleaseSavedActor`).
#[derive(Clone, Debug, PartialEq)]
pub enum RereleaseSavedActor {
    Native { slot: i64, generation: i64 },
    Shared { actor: SavedActorId },
}

/// Deferred damage record.
#[derive(Clone, Debug, PartialEq)]
pub struct DeferredDamage {
    pub target: RereleaseSavedActor,
    pub attack: Value,
    pub references: Vec<(SavedActorId, RereleaseSavedActor)>,
    pub amount: f64,
    pub knockback: f64,
    pub direction: (f64, f64, f64),
    pub point: (f64, f64, f64),
    pub normal: (f64, f64, f64),
    pub delivery: String,
    pub blood: f64,
    pub knockback_amount: f64,
    pub damage_point: (f64, f64, f64),
    pub mod_: Vec<i64>,
    pub attacker_slot: i64,
    pub inflictor_slot: i64,
}

/// `RereleaseSourceSave`.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseSourceSave {
    pub native: Vec<u8>,
    pub deferred_damage: Vec<DeferredDamage>,
    pub projections: Vec<(i64, SavedActorId)>,
}

/// Visited level.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseVisitedLevel {
    pub version: i64,
    pub state: Q2RereleaseLevelState,
    pub map: String,
    pub level: RereleaseSourceSave,
}

/// `Q2RereleaseNativeSave`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseNativeSave {
    pub module: ModuleIdentity,
    pub map: String,
    pub autosave: bool,
    pub server_cvars: Vec<u8>,
    pub server: Q2RereleaseLevelState,
    pub game: RereleaseSourceSave,
    pub level: Option<RereleaseSourceSave>,
    pub visited_levels: Vec<Q2RereleaseVisitedLevel>,
}

/// `Q2RereleaseNativeImport`: the rerelease Pak files read back before
/// module binding.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseNativeImport {
    pub map: String,
    pub spawn_point: String,
    pub autosave: bool,
    pub latched_cvars: Vec<(String, String)>,
    pub server: Q2RereleaseLevelState,
    pub game: RereleaseSourceSave,
    pub level: Option<RereleaseSourceSave>,
    pub visited_levels: Vec<Q2RereleaseVisitedLevel>,
}

/// `rereleaseAutosaveName`.
pub fn rerelease_autosave_name(coop: bool) -> String {
    if coop {
        "coop_save0".to_string()
    } else {
        "save0".to_string()
    }
}

/// `rereleaseSlotName`.
pub fn rerelease_slot_name(name: &str) -> Result<String, String> {
    let stem = if name.to_lowercase().ends_with(".pak.gz") {
        &name[..name.len() - 7]
    } else {
        name
    };
    crate::q2_slot_name::q2_save_slot_name(stem)
}

fn bounded_integer(reader: &SaveReader<'_>, maximum: i64) -> Result<i64, SaveFormatError> {
    let value = reader.integer(0)?;
    if value > maximum {
        return Err(SaveFormatError {
            path: reader_path(reader),
            message: "Native API 2023 value exceeds its public range".to_string(),
        });
    }
    Ok(value)
}

fn reader_path(reader: &SaveReader<'_>) -> String {
    // SaveReader does not expose its path; errors carry paths at construction.
    String::new()
}

fn read_reference(reader: &SaveReader<'_>) -> Result<RereleaseSavedActor, SaveFormatError> {
    match reader.field("kind")?.choice(&["native", "shared"])?.as_str() {
        "shared" => Ok(RereleaseSavedActor::Shared { actor: read_saved_actor(&reader.field("actor")?)? }),
        _ => Ok(RereleaseSavedActor::Native {
            slot: reader.field("slot")?.integer(0)?,
            generation: reader.field("generation")?.integer(0)?,
        }),
    }
}

fn read_vector_field(reader: &SaveReader<'_>) -> Result<(f64, f64, f64), SaveFormatError> {
    crate::save_value::vector(reader)
}

fn read_damage(reader: &SaveReader<'_>) -> Result<DeferredDamage, SaveFormatError> {
    let request = reader.field("request")?;
    let attack_reader = reader.field("attack")?;
    let attack = attack_reader.raw().cloned().unwrap_or(Value::Null);
    read_q2_attack_checkpoint(&attack_reader)?;
    Ok(DeferredDamage {
        target: read_reference(&reader.field("target")?)?,
        attack,
        references: reader.field("references")?.list(|entry| {
            Ok((read_saved_actor(&entry.field("actor")?)?, read_reference(&entry.field("reference")?)?))
        })?,
        amount: request.field("amount")?.finite()?,
        knockback: request.field("knockback")?.finite()?,
        direction: read_vector_field(&request.field("direction")?)?,
        point: read_vector_field(&request.field("point")?)?,
        normal: read_vector_field(&request.field("normal")?)?,
        delivery: request.field("delivery")?.choice(&["direct", "radius"])?,
        blood: reader.field("blood")?.finite()?,
        knockback_amount: reader.field("knockback")?.finite()?,
        damage_point: read_vector_field(&reader.field("point")?)?,
        mod_: reader.field("mod")?.list(|entry| bounded_integer(&entry, 255))?,
        attacker_slot: reader.field("attackerSlot")?.integer(0)?,
        inflictor_slot: reader.field("inflictorSlot")?.integer(0)?,
    })
}

/// `readRereleaseSourceSave`.
pub fn read_rerelease_source_save(reader: &SaveReader<'_>) -> Result<RereleaseSourceSave, SaveFormatError> {
    let native = reader.field("native")?.bytes()?;
    let deferred_damage = reader.field("deferredDamage")?.list(|entry| read_damage(&entry))?;
    let projections = reader.field("projections")?.list(|entry| {
        Ok((entry.field("slot")?.integer(0)?, read_saved_actor(&entry.field("actor")?)?))
    })?;
    if native.is_empty() || native.contains(&0) {
        return Err(SaveFormatError {
            path: "native".to_string(),
            message: "Native API 2023 save requires unterminated JSON bytes".to_string(),
        });
    }
    let parsed: Value = serde_json::from_slice(&native).map_err(|_| SaveFormatError {
        path: "native".to_string(),
        message: "Native API 2023 save must contain a JSON object".to_string(),
    })?;
    if !parsed.is_object() {
        return Err(SaveFormatError {
            path: "native".to_string(),
            message: "Native API 2023 save must contain a JSON object".to_string(),
        });
    }
    let mut slots = HashSet::new();
    let mut actors = HashSet::new();
    for (slot, actor) in &projections {
        if !slots.insert(*slot) || !actors.insert((actor.slot, actor.generation)) {
            return Err(SaveFormatError {
                path: "projections".to_string(),
                message: "Duplicate native API 2023 projection".to_string(),
            });
        }
    }
    for damage in &deferred_damage {
        if damage.mod_.len() != 3 {
            return Err(SaveFormatError {
                path: "deferredDamage".to_string(),
                message: "Invalid native API 2023 deferred damage".to_string(),
            });
        }
    }
    Ok(RereleaseSourceSave { native, deferred_damage, projections })
}

fn read_level(reader: &SaveReader<'_>) -> Result<Q2RereleaseLevelState, SaveFormatError> {
    let configstrings = reader.field("configstrings")?.list(|entry| {
        Ok((bounded_integer(&entry.field("index")?, 12447)?, entry.field("value")?.string()?))
    })?;
    let portals = reader.field("portals")?.list(|entry| {
        Ok((entry.field("portal")?.integer(0)?, entry.field("open")?.boolean()?))
    })?;
    let mut seen = HashSet::new();
    for (index, _) in &configstrings {
        if !seen.insert(*index) {
            return Err(SaveFormatError {
                path: "configstrings".to_string(),
                message: "Duplicate native API 2023 level metadata".to_string(),
            });
        }
    }
    let mut seen = HashSet::new();
    for (portal, _) in &portals {
        if !seen.insert(*portal) {
            return Err(SaveFormatError {
                path: "portals".to_string(),
                message: "Duplicate native API 2023 level metadata".to_string(),
            });
        }
    }
    Ok(Q2RereleaseLevelState { configstrings, portals })
}

/// `mapPath` in `src/app/bootstrap/simulation/native-q2-rerelease-save.ts`.
pub fn validate_map_path(reader: &SaveReader<'_>) -> Result<String, SaveFormatError> {
    let path = reader.string()?;
    let invalid = !path.starts_with("maps/")
        || !path.ends_with(".bsp")
        || path.len() <= 9
        || path.chars().any(|c| (c as u32) < 0x20 || (c as u32) == 0x7f || c == '\\' || c == ':')
        || path.split('/').any(|part| part.is_empty() || part == "." || part == "..");
    if invalid {
        return Err(SaveFormatError {
            path: "map".to_string(),
            message: "Invalid native API 2023 map path".to_string(),
        });
    }
    Ok(path)
}

/// `decodeQ2RereleaseNativeSave`.
pub fn decode_q2_rerelease_native_save(
    record: &ProviderCheckpoint,
    expected: &Q2RereleaseNativeIdentity,
) -> Result<Q2RereleaseNativeSave, SaveFormatError> {
    if record.provider != expected.module.id
        || record.schema != "q2:rerelease-native-original"
        || (record.version != 1 && record.version != 2)
    {
        return Err(SaveFormatError {
            path: "provider".to_string(),
            message: "Unsupported rerelease native source save provider".to_string(),
        });
    }
    let value = decode_checkpoint_value(&record.bytes)?;
    let reader = SaveReader::with_path(&value, "q2.rerelease-native-original");
    let api = reader.field("api")?;
    api.field("kind")?.literal_string("q2-rerelease-game")?;
    api.field("version")?.literal_i64(2023)?;
    reader.field("abi")?.literal_string("windows-x86-64")?;
    let module = read_module(&reader.field("module")?)?;
    let map = validate_map_path(&reader.field("map")?)?;
    if module != expected.module || map != expected.map {
        return Err(SaveFormatError {
            path: "module".to_string(),
            message: "Rerelease native save differs from the selected module, ABI or map".to_string(),
        });
    }
    let state = reader.field("server")?;
    let server_cvars = state.field("cvars")?.bytes()?;
    decode_checkpoint_value(&server_cvars)?;
    let visited_levels = reader.field("visitedLevels")?.list(|entry| {
        entry.field("version")?.literal_i64(1)?;
        Ok(Q2RereleaseVisitedLevel {
            version: 1,
            state: read_level(&entry)?,
            map: validate_map_path(&entry.field("map")?)?,
            level: read_rerelease_source_save(&entry.field("level")?)?,
        })
    })?;
    let mut seen = HashSet::new();
    for visited in &visited_levels {
        if !seen.insert(visited.map.clone()) || visited.map == map {
            return Err(SaveFormatError {
                path: "visitedLevels".to_string(),
                message: "Duplicate native API 2023 visited map".to_string(),
            });
        }
    }
    let game = read_rerelease_source_save(&reader.field("game")?)?;
    if !game.deferred_damage.is_empty() || !game.projections.is_empty() {
        return Err(SaveFormatError {
            path: "game".to_string(),
            message: "Native game save cannot own level projections".to_string(),
        });
    }
    let level = if record.version == 1 {
        Some(read_rerelease_source_save(&reader.field("level")?)?)
    } else {
        reader.field("level")?.nullable(|entry| read_rerelease_source_save(&entry))?
    };
    Ok(Q2RereleaseNativeSave {
        module,
        map,
        autosave: reader.field("autosave")?.boolean()?,
        server_cvars,
        server: read_level(&state)?,
        game,
        level,
        visited_levels,
    })
}

fn actor_value(actor: &SavedActorId) -> Value {
    json!({"slot": actor.slot, "generation": actor.generation})
}

fn reference_value(reference: &RereleaseSavedActor) -> Value {
    match reference {
        RereleaseSavedActor::Native { slot, generation } => {
            json!({"kind": "native", "slot": slot, "generation": generation})
        }
        RereleaseSavedActor::Shared { actor } => json!({"kind": "shared", "actor": actor_value(actor)}),
    }
}

fn source_save_value(source: &RereleaseSourceSave) -> Value {
    json!({
        "native": crate::save_value::bytes_json(&source.native),
        "deferredDamage": source.deferred_damage.iter().map(|damage| json!({
            "target": reference_value(&damage.target),
            "attack": damage.attack.clone(),
            "references": damage.references.iter().map(|(actor, reference)| json!({
                "actor": actor_value(actor),
                "reference": reference_value(reference),
            })).collect::<Vec<_>>(),
            "request": {
                "amount": damage.amount,
                "knockback": damage.knockback,
                "direction": vector_value(damage.direction),
                "point": vector_value(damage.point),
                "normal": vector_value(damage.normal),
                "delivery": damage.delivery,
            },
            "blood": damage.blood,
            "knockback": damage.knockback_amount,
            "point": vector_value(damage.damage_point),
            "mod": damage.mod_,
            "attackerSlot": damage.attacker_slot,
            "inflictorSlot": damage.inflictor_slot,
        })).collect::<Vec<_>>(),
        "projections": source.projections.iter().map(|(slot, actor)| json!({
            "slot": slot,
            "actor": actor_value(actor),
        })).collect::<Vec<_>>(),
    })
}

fn vector_value(vector: (f64, f64, f64)) -> Value {
    json!({"x": vector.0, "y": vector.1, "z": vector.2})
}

fn base64_of(bytes: &[u8]) -> String {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    STANDARD.encode(bytes)
}

fn level_state_value(state: &Q2RereleaseLevelState) -> Value {
    json!({
        "configstrings": state.configstrings.iter().map(|(index, value)| json!({
            "index": index,
            "value": value,
        })).collect::<Vec<_>>(),
        "portals": state.portals.iter().map(|(portal, open)| json!({
            "portal": portal,
            "open": open,
        })).collect::<Vec<_>>(),
    })
}

fn save_value(save: &Q2RereleaseNativeSave) -> Value {
    json!({
        "api": {"kind": "q2-rerelease-game", "version": 2023},
        "abi": "windows-x86-64",
        "module": {
            "id": save.module.id,
            "artifactPath": save.module.artifact_path,
            "digest": save.module.digest,
            "revision": save.module.revision,
        },
        "map": save.map,
        "autosave": save.autosave,
        "server": {
            "configstrings": save.server.configstrings.iter().map(|(index, value)| json!({
                "index": index,
                "value": value,
            })).collect::<Vec<_>>(),
            "portals": save.server.portals.iter().map(|(portal, open)| json!({
                "portal": portal,
                "open": open,
            })).collect::<Vec<_>>(),
            "cvars": crate::save_value::bytes_json(&save.server_cvars)
        },
        "game": source_save_value(&save.game),
        "level": save.level.as_ref().map(source_save_value),
        "visitedLevels": save.visited_levels.iter().map(|visited| {
            let mut entry = level_state_value(&visited.state);
            entry["version"] = json!(1);
            entry["map"] = json!(visited.map);
            entry["level"] = source_save_value(&visited.level);
            entry
        }).collect::<Vec<_>>(),
    })
}

/// `encodeQ2RereleaseNativeSave`.
pub fn encode_q2_rerelease_native_save(save: &Q2RereleaseNativeSave) -> Result<ProviderCheckpoint, SaveFormatError> {
    let bytes = encode_checkpoint_value(&save_value(save))?;
    let record = ProviderCheckpoint {
        provider: save.module.id.clone(),
        schema: "q2:rerelease-native-original".to_string(),
        version: NATIVE_Q2_ORIGINAL_VERSION,
        bytes,
    };
    decode_q2_rerelease_native_save(&record, &Q2RereleaseNativeIdentity {
        module: save.module.clone(),
        map: save.map.clone(),
    })?;
    Ok(record)
}

#[cfg(test)]
mod q2_rerelease_native_save_tests {
    use super::*;

    fn native_bytes() -> Vec<u8> {
        br#"{"level":0}"#.to_vec()
    }

    fn save() -> Q2RereleaseNativeSave {
        Q2RereleaseNativeSave {
            module: ModuleIdentity {
                id: "q2:game".to_string(),
                artifact_path: "game.dll".to_string(),
                digest: format!("sha256:{}", "a".repeat(64)),
                revision: "1".to_string(),
            },
            map: "maps/base1.bsp".to_string(),
            autosave: false,
            server_cvars: encode_checkpoint_value(&json!({})).unwrap(),
            server: Q2RereleaseLevelState { configstrings: vec![], portals: vec![] },
            game: RereleaseSourceSave { native: native_bytes(), deferred_damage: vec![], projections: vec![] },
            level: None,
            visited_levels: vec![],
        }
    }

    #[test]
    fn roundtrip() {
        let save = save();
        let record = encode_q2_rerelease_native_save(&save).unwrap();
        let decoded = decode_q2_rerelease_native_save(
            &record,
            &Q2RereleaseNativeIdentity { module: save.module.clone(), map: save.map.clone() },
        )
        .unwrap();
        assert_eq!(decoded.map, "maps/base1.bsp");
        assert_eq!(decoded.game.native, native_bytes());
        assert_eq!(decoded.level, None);
    }

    #[test]
    fn rerelease_pak_names() {
        assert_eq!(rerelease_autosave_name(true), "coop_save0");
        assert_eq!(rerelease_autosave_name(false), "save0");
        assert_eq!(rerelease_slot_name("slot1.pak.gz"), Ok("slot1".to_string()));
        assert_eq!(rerelease_slot_name("slot1.PAK.GZ"), Ok("slot1".to_string()));
        assert!(rerelease_slot_name("bad/name.pak.gz").is_err());
        let import = Q2RereleaseNativeImport {
            map: "maps/base1.bsp".to_string(),
            spawn_point: String::new(),
            autosave: true,
            latched_cvars: Vec::new(),
            server: Q2RereleaseLevelState { configstrings: Vec::new(), portals: Vec::new() },
            game: RereleaseSourceSave { native: native_bytes(), deferred_damage: Vec::new(), projections: Vec::new() },
            level: None,
            visited_levels: Vec::new(),
        };
        assert_eq!(import.map, "maps/base1.bsp");
    }

    #[test]
    fn rejects_module_mismatch() {
        let record = encode_q2_rerelease_native_save(&save()).unwrap();
        let mut expected = Q2RereleaseNativeIdentity {
            module: save().module,
            map: save().map,
        };
        expected.map = "maps/base2.bsp".to_string();
        assert!(decode_q2_rerelease_native_save(&record, &expected).is_err());
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Weapon stage declaration decode.
//! Port of `src/content/q1/quakec/weapon-stage-declaration.ts`
//! (`readQcWeaponStageDeclaration`). The primary/client half needs the
//! ModSourceCall reader and is deferred with its callers.

use serde_json::Value;

use crate::save_value::{SaveFormatError, SaveReader};

/// Statement with a QC opcode and three operands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepeatStatement {
    pub opcode: i64,
    pub a: i64,
    pub b: i64,
    pub c: i64,
}

/// Repeat result word and expected 0/1 value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepeatResult {
    pub word: i64,
    pub value: i64,
}

/// One repeat entry of a weapon stage declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repeat {
    pub function: String,
    pub entry: i64,
    pub exit: i64,
    pub result: RepeatResult,
    pub statements: Vec<RepeatStatement>,
}

/// Weapon stage declaration: dispatcher, continuations, repeats.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeaponStageDeclaration {
    pub dispatcher: String,
    pub continuations: Vec<String>,
    pub repeats: Vec<Repeat>,
}

/// Client objectives: none, a named function, or a source call.
#[derive(Debug, Clone, PartialEq)]
pub enum QcClientObjectives {
    None,
    Function { function: String },
    Call { call: crate::mod_source::ModSourceCall },
}

/// Primary weapon stage declaration with client spawn/objectives.
#[derive(Debug, Clone, PartialEq)]
pub struct QcPrimaryWeaponStage {
    pub stage: WeaponStageDeclaration,
    pub spawn: QcClientCall,
    pub select_spawn: QcClientCall,
    pub objectives: QcClientObjectives,
}

/// One client call: a named function or a source call.
#[derive(Debug, Clone, PartialEq)]
pub enum QcClientCall {
    Name { function: String },
    SourceCall { call: crate::mod_source::ModSourceCall },
}

fn read_client_call(reader: &SaveReader<'_>) -> Result<QcClientCall, SaveFormatError> {
    match reader.raw() {
        Some(Value::String(_)) => Ok(QcClientCall::Name {
            function: reader.string()?,
        }),
        _ => Ok(QcClientCall::SourceCall {
            call: crate::mod_source::read_mod_source_call(reader)?,
        }),
    }
}

/// Port of `readQcPrimaryWeaponStage`.
pub fn read_primary_weapon_stage(
    reader: SaveReader<'_>,
) -> Result<QcPrimaryWeaponStage, SaveFormatError> {
    let client = reader.field("client")?;
    let objectives = client.field("objectives")?;
    let kind = objectives.field("kind")?.choice(&["none", "call"])?;
    let call = |value: &SaveReader<'_>| read_client_call(value);
    if kind == "call"
        && objectives.field("call")?.raw().is_some()
        && objectives.field("function")?.raw().is_some()
    {
        return objectives.fail("client objectives must declare one original call");
    }
    let objectives = if kind == "none" {
        QcClientObjectives::None
    } else if objectives.field("call")?.raw().is_none() {
        QcClientObjectives::Function {
            function: objectives.field("function")?.string()?,
        }
    } else {
        QcClientObjectives::Call {
            call: crate::mod_source::read_mod_source_call(&objectives.field("call")?)?,
        }
    };
    Ok(QcPrimaryWeaponStage {
        stage: read_weapon_stage_declaration(reader)?,
        spawn: call(&client.field("spawn")?)?,
        select_spawn: call(&client.field("selectSpawn")?)?,
        objectives,
    })
}

/// Port of `readQcWeaponStageDeclaration`.
pub fn read_weapon_stage_declaration(
    reader: SaveReader<'_>,
) -> Result<WeaponStageDeclaration, SaveFormatError> {
    let dispatcher = reader.field("dispatcher")?.string()?;
    let continuations = reader
        .field("continuations")?
        .list(|item| item.string())?;
    let repeats = reader.field("repeats")?.list(|item| {
        let entry = item.field("entry")?.integer(0)?;
        let exit = item.field("exit")?.integer(0)?;
        let result_reader = item.field("result")?;
        let word = result_reader.field("word")?.integer(28)?;
        let value = result_reader.field("value")?.choice_i64(&[0, 1])?;
        let statements = item.field("statements")?.list(|statement| {
            Ok(RepeatStatement {
                opcode: statement.field("opcode")?.integer(0)?,
                a: statement.field("a")?.integer(i64::MIN)?,
                b: statement.field("b")?.integer(i64::MIN)?,
                c: statement.field("c")?.integer(i64::MIN)?,
            })
        })?;
        Ok(Repeat {
            function: item.field("function")?.string()?,
            entry,
            exit,
            result: RepeatResult { word, value },
            statements,
        })
    })?;
    Ok(WeaponStageDeclaration { dispatcher, continuations, repeats })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reader(value: &Value) -> SaveReader<'_> {
        SaveReader::with_path(value, "save")
    }

    fn declaration() -> Value {
        serde_json::json!({
            "dispatcher": "weapon_dispatch",
            "continuations": ["next_stage"],
            "repeats": [{
                "function": "w_fire",
                "entry": 3,
                "exit": 9,
                "result": {"word": 28, "value": 1},
                "statements": [{"opcode": 5, "a": -1, "b": 2, "c": 0}]
            }]
        })
    }

    #[test]
    fn decodes_valid_declaration() {
        let value = declaration();
        let decoded = read_weapon_stage_declaration(reader(&value)).unwrap();
        assert_eq!(decoded.dispatcher, "weapon_dispatch");
        assert_eq!(decoded.continuations, vec!["next_stage".to_string()]);
        assert_eq!(decoded.repeats.len(), 1);
        assert_eq!(decoded.repeats[0].entry, 3);
        assert_eq!(decoded.repeats[0].result.word, 28);
        assert_eq!(decoded.repeats[0].result.value, 1);
        assert_eq!(decoded.repeats[0].statements[0].a, -1);
    }

    #[test]
    fn rejects_out_of_range() {
        let mut low_entry = declaration();
        low_entry["repeats"][0]["entry"] = serde_json::json!(-1);
        assert!(read_weapon_stage_declaration(reader(&low_entry)).is_err());
        let mut low_word = declaration();
        low_word["repeats"][0]["result"]["word"] = serde_json::json!(27);
        assert!(read_weapon_stage_declaration(reader(&low_word)).is_err());
        let mut bad_value = declaration();
        bad_value["repeats"][0]["result"]["value"] = serde_json::json!(2);
        assert!(read_weapon_stage_declaration(reader(&bad_value)).is_err());
        let mut no_dispatcher = declaration();
        no_dispatcher.as_object_mut().unwrap().remove("dispatcher");
        assert!(read_weapon_stage_declaration(reader(&no_dispatcher)).is_err());
    }
}

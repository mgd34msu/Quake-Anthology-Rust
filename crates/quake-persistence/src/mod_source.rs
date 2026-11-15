// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod source call values and calls.
//! Port of `src/content/mods/source-call.ts` (`readModSourceValue`,
//! `readModSourceCall`).

use crate::save_profiles::read_vector;
use crate::save_value::{SaveFormatError, SaveReader};

/// One mod callback value.
#[derive(Clone, Debug, PartialEq)]
pub enum ModCallbackValue {
    Input { name: String },
    Float { value: f64 },
    Text { value: String },
    Vector { value: (f64, f64, f64) },
}

/// One mod source call: function, arguments, globals.
#[derive(Clone, Debug, PartialEq)]
pub struct ModSourceCall {
    pub function: String,
    pub arguments: Vec<ModCallbackValue>,
    pub globals: Vec<(String, ModCallbackValue)>,
}

/// Read a mod source value.
pub fn read_mod_source_value(reader: &SaveReader<'_>) -> Result<ModCallbackValue, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["input", "float", "string", "vector"])?;
    match kind.as_str() {
        "input" => Ok(ModCallbackValue::Input {
            name: reader.field("name")?.choice(&[
                "self",
                "other",
                "activator",
                "attacker",
                "inflictor",
                "amount",
                "damage-flags",
                "regular-protection-scale",
                "knockback",
                "point",
                "direction",
                "normal",
                "item",
                "time",
                "elapsed",
                "result",
                "view-angles",
                "attack",
                "jump",
                "impulse",
                "forward-move",
                "side-move",
                "up-move",
                "pickup-count",
                "pickup-has-count",
                "pickup-dropped",
            ])?,
        }),
        "float" => Ok(ModCallbackValue::Float {
            value: reader.field("value")?.number()?,
        }),
        "string" => Ok(ModCallbackValue::Text {
            value: reader.field("value")?.string()?,
        }),
        _ => Ok(ModCallbackValue::Vector {
            value: read_vector(&reader.field("value")?)?,
        }),
    }
}

/// Read a mod source call.
pub fn read_mod_source_call(reader: &SaveReader<'_>) -> Result<ModSourceCall, SaveFormatError> {
    Ok(ModSourceCall {
        function: reader.field("function")?.string()?,
        arguments: reader
            .field("arguments")?
            .list(|value| read_mod_source_value(&value))?,
        globals: reader.field("globals")?.list(|entry| {
            Ok((
                entry.field("name")?.string()?,
                read_mod_source_value(&entry.field("value")?)?,
            ))
        })?,
    })
}

/// Console command projection.
/// Port of `src/compat/qc/mod-commands.ts` (`qcConsoleCall`).
pub struct ModConsoleCommandParts {
    pub function: String,
    pub arguments: Vec<crate::mod_callbacks::ModConsoleValue>,
    pub globals: Vec<(String, crate::mod_callbacks::ModConsoleValue)>,
}

fn resolve_console_value(
    value: &crate::mod_callbacks::ModConsoleValue,
    argv: &[String],
    args_text: &str,
) -> Result<ModCallbackValue, String> {
    match value {
        crate::mod_callbacks::ModConsoleValue::Float { value } => {
            Ok(ModCallbackValue::Float { value: *value })
        }
        crate::mod_callbacks::ModConsoleValue::Text { value } => {
            Ok(ModCallbackValue::Text { value: value.clone() })
        }
        crate::mod_callbacks::ModConsoleValue::Vector { value } => {
            Ok(ModCallbackValue::Vector { value: *value })
        }
        crate::mod_callbacks::ModConsoleValue::Argument { index, kind } => {
            if *index < 0 {
                return Err("Mod console argument index must be nonnegative".to_string());
            }
            let text = argv.get(*index as usize).cloned().unwrap_or_default();
            if kind == "string" {
                Ok(ModCallbackValue::Text { value: text })
            } else {
                Ok(ModCallbackValue::Float {
                    value: quake_core::numeric::native_atof(&text),
                })
            }
        }
        crate::mod_callbacks::ModConsoleValue::ArgumentsText => {
            Ok(ModCallbackValue::Text {
                value: args_text.to_string(),
            })
        }
        crate::mod_callbacks::ModConsoleValue::ArgumentCount => Ok(ModCallbackValue::Float {
            value: argv.len() as f64,
        }),
    }
}

/// Resolve one console command into a source call.
pub fn qc_console_call(
    command: &ModConsoleCommandParts,
    argv: &[String],
    args_text: &str,
) -> Result<ModSourceCall, String> {
    Ok(ModSourceCall {
        function: command.function.clone(),
        arguments: command
            .arguments
            .iter()
            .map(|value| resolve_console_value(value, argv, args_text))
            .collect::<Result<Vec<_>, _>>()?,
        globals: command
            .globals
            .iter()
            .map(|(name, value)| {
                resolve_console_value(value, argv, args_text)
                    .map(|resolved| (name.clone(), resolved))
            })
            .collect::<Result<Vec<_>, _>>()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn values_and_calls() {
        let input = json!({"kind": "input", "name": "amount"});
        assert_eq!(
            read_mod_source_value(&SaveReader::with_path(&input, "v")).unwrap(),
            ModCallbackValue::Input {
                name: "amount".to_string()
            }
        );
        let float = json!({"kind": "float", "value": 2.5});
        assert_eq!(
            read_mod_source_value(&SaveReader::with_path(&float, "v")).unwrap(),
            ModCallbackValue::Float { value: 2.5 }
        );
        let call = json!({
            "function": "GiveItem",
            "arguments": [{"kind": "string", "value": "shells"}],
            "globals": [],
        });
        let parsed = read_mod_source_call(&SaveReader::with_path(&call, "c")).unwrap();
        assert_eq!(parsed.function, "GiveItem");
        assert_eq!(parsed.arguments.len(), 1);
        let bad = json!({"kind": "input", "name": "nonsense"});
        assert!(read_mod_source_value(&SaveReader::with_path(&bad, "v")).is_err());
    }

    #[test]
    fn console_calls_resolve() {
        let command = ModConsoleCommandParts {
            function: "GiveItem".to_string(),
            arguments: vec![
                crate::mod_callbacks::ModConsoleValue::Argument {
                    index: 1,
                    kind: "string".to_string(),
                },
                crate::mod_callbacks::ModConsoleValue::Argument {
                    index: 2,
                    kind: "float".to_string(),
                },
                crate::mod_callbacks::ModConsoleValue::ArgumentsText,
                crate::mod_callbacks::ModConsoleValue::ArgumentCount,
                crate::mod_callbacks::ModConsoleValue::Float { value: 1.5 },
            ],
            globals: vec![(
                "g".to_string(),
                crate::mod_callbacks::ModConsoleValue::Argument {
                    index: 0,
                    kind: "string".to_string(),
                },
            )],
        };
        let argv: Vec<String> = ["cmd", "shells", "3"]
            .iter()
            .map(|part| part.to_string())
            .collect();
        let call = qc_console_call(&command, &argv, "shells 3").unwrap();
        assert_eq!(call.function, "GiveItem");
        assert_eq!(
            call.arguments[0],
            ModCallbackValue::Text {
                value: "shells".to_string()
            }
        );
        assert_eq!(call.arguments[1], ModCallbackValue::Float { value: 3.0 });
        assert_eq!(
            call.arguments[2],
            ModCallbackValue::Text {
                value: "shells 3".to_string()
            }
        );
        assert_eq!(call.arguments[3], ModCallbackValue::Float { value: 3.0 });
        assert_eq!(call.arguments[4], ModCallbackValue::Float { value: 1.5 });
        assert_eq!(
            call.globals[0].1,
            ModCallbackValue::Text {
                value: "cmd".to_string()
            }
        );
    }

    #[test]
    fn console_call_rejects_bad_index() {
        let command = ModConsoleCommandParts {
            function: "f".to_string(),
            arguments: vec![crate::mod_callbacks::ModConsoleValue::Argument {
                index: -1,
                kind: "string".to_string(),
            }],
            globals: vec![],
        };
        assert!(qc_console_call(&command, &[], "").is_err());
    }
}

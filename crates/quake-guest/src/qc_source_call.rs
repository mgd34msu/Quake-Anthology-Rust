// SPDX-License-Identifier: GPL-2.0-or-later
//! QC source call validation.
//! Pure core of `src/compat/qc/source-call.ts`: callback value type
//! mapping and source-call signature/input admission.

use std::collections::{HashMap, HashSet};

/// Callback value.
#[derive(Clone, Debug, PartialEq)]
pub enum CallbackValue {
    Input(&'static str),
    Type(&'static str),
}

/// Source call.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceCall {
    pub function: String,
    pub arguments: Vec<CallbackValue>,
    pub globals: Vec<(String, CallbackValue)>,
}

/// QC function signature.
#[derive(Clone, Debug, PartialEq)]
pub struct QcFunction {
    pub index: i64,
    pub first_statement: i64,
    pub parameter_sizes: Vec<i64>,
}

/// `qcSourceValueType`.
pub fn qc_source_value_type(value: &CallbackValue) -> &'static str {
    match value {
        CallbackValue::Type(kind) => kind,
        CallbackValue::Input(name) => match *name {
            "self" | "other" | "activator" | "attacker" | "inflictor" => "entity",
            "point" | "direction" | "normal" | "view-angles" => "vector",
            "item" => "string",
            _ => "float",
        },
    }
}

/// `validateQcSourceCall`.
pub fn validate_qc_source_call(
    functions: &HashMap<String, QcFunction>,
    globals: &HashMap<String, &'static str>,
    call: &SourceCall,
    available: &HashSet<&str>,
    label: &str,
) -> Result<(), String> {
    for value in call
        .arguments
        .iter()
        .chain(call.globals.iter().map(|(_, value)| value))
    {
        if let CallbackValue::Input(name) = value {
            if !available.contains(name) {
                return Err(format!("Mod {label} cannot read {name}"));
            }
        }
    }
    let Some(fn_) = functions.get(&call.function) else {
        return Err(format!(
            "Mod callback {} has an incompatible source signature",
            call.function
        ));
    };
    if fn_.index == 0
        || fn_.first_statement <= 0
        || fn_.parameter_sizes.len() != call.arguments.len()
        || fn_.parameter_sizes.iter().enumerate().any(|(index, size)| {
            *size
                != if qc_source_value_type(&call.arguments[index]) == "vector" {
                    3
                } else {
                    1
                }
        })
    {
        return Err(format!(
            "Mod callback {} has an incompatible source signature",
            call.function
        ));
    }
    let mut seen: HashSet<&str> = HashSet::new();
    for (name, value) in &call.globals {
        if seen.contains(name.as_str())
            || globals.get(name.as_str()) != Some(&qc_source_value_type(value))
        {
            return Err(format!(
                "Mod callback global {name} is duplicated or has an incompatible type"
            ));
        }
        seen.insert(name.as_str());
    }
    Ok(())
}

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
    for value in call.arguments.iter().chain(call.globals.iter().map(|(_, value)| value)) {
        if let CallbackValue::Input(name) = value {
            if !available.contains(name) {
                return Err(format!("Mod {label} cannot read {name}"));
            }
        }
    }
    let Some(fn_) = functions.get(&call.function) else {
        return Err(format!("Mod callback {} has an incompatible source signature", call.function));
    };
    if fn_.index == 0
        || fn_.first_statement <= 0
        || fn_.parameter_sizes.len() != call.arguments.len()
        || fn_.parameter_sizes.iter().enumerate().any(|(index, size)| *size != if qc_source_value_type(&call.arguments[index]) == "vector" { 3 } else { 1 })
    {
        return Err(format!("Mod callback {} has an incompatible source signature", call.function));
    }
    let mut seen: HashSet<&str> = HashSet::new();
    for (name, value) in &call.globals {
        if seen.contains(name.as_str()) || globals.get(name.as_str()) != Some(&qc_source_value_type(value)) {
            return Err(format!("Mod callback global {name} is duplicated or has an incompatible type"));
        }
        seen.insert(name.as_str());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn functions() -> HashMap<String, QcFunction> {
        HashMap::from([("f".to_string(), QcFunction { index: 1, first_statement: 10, parameter_sizes: vec![1, 3] })])
    }

    fn globals() -> HashMap<String, &'static str> {
        HashMap::from([("g".to_string(), "entity")])
    }

    #[test]
    fn value_type_mapping() {
        assert_eq!(qc_source_value_type(&CallbackValue::Input("self")), "entity");
        assert_eq!(qc_source_value_type(&CallbackValue::Input("attacker")), "entity");
        assert_eq!(qc_source_value_type(&CallbackValue::Input("point")), "vector");
        assert_eq!(qc_source_value_type(&CallbackValue::Input("item")), "string");
        assert_eq!(qc_source_value_type(&CallbackValue::Input("time")), "float");
        assert_eq!(qc_source_value_type(&CallbackValue::Type("string")), "string");
    }

    #[test]
    fn valid_call_passes() {
        let call = SourceCall {
            function: "f".to_string(),
            arguments: vec![CallbackValue::Input("self"), CallbackValue::Input("point")],
            globals: vec![("g".to_string(), CallbackValue::Input("other"))],
        };
        let available: HashSet<&str> = HashSet::from(["self", "time", "other", "point"]);
        assert!(validate_qc_source_call(&functions(), &globals(), &call, &available, "test").is_ok());
    }

    #[test]
    fn unavailable_inputs_rejected() {
        let call = SourceCall {
            function: "f".to_string(),
            arguments: vec![CallbackValue::Input("self"), CallbackValue::Input("point")],
            globals: vec![],
        };
        let available: HashSet<&str> = HashSet::from(["self"]);
        assert_eq!(validate_qc_source_call(&functions(), &globals(), &call, &available, "weapon").unwrap_err(), "Mod weapon cannot read point");
    }

    #[test]
    fn signature_and_global_guards() {
        // wrong arity
        let call = SourceCall { function: "f".to_string(), arguments: vec![CallbackValue::Type("entity")], globals: vec![] };
        let available: HashSet<&str> = HashSet::from(["self"]);
        assert!(validate_qc_source_call(&functions(), &globals(), &call, &available, "t").is_err());
        // vector in a scalar slot
        let call = SourceCall {
            function: "f".to_string(),
            arguments: vec![CallbackValue::Input("point"), CallbackValue::Type("entity")],
            globals: vec![],
        };
        let available: HashSet<&str> = HashSet::from(["self", "point"]);
        assert!(validate_qc_source_call(&functions(), &globals(), &call, &available, "t").is_err());
        // duplicated global
        let call = SourceCall {
            function: "f".to_string(),
            arguments: vec![CallbackValue::Type("entity"), CallbackValue::Type("vector")],
            globals: vec![("g".to_string(), CallbackValue::Type("entity")), ("g".to_string(), CallbackValue::Type("entity"))],
        };
        assert!(validate_qc_source_call(&functions(), &globals(), &call, &available, "t").is_err());
    }
}

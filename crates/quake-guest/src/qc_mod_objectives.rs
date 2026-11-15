// SPDX-License-Identifier: GPL-2.0-or-later
//! QC objective storage validation.
//! Pure core of `validateQcObjectiveStorage` from
//! `src/compat/qc/mod-objectives.ts`: global storage type checks and
//! entity-indirection field chains.

/// Objective storage declaration.
#[derive(Clone, Debug, PartialEq)]
pub enum Storage {
    Global(String),
    Field { global: String, indirections: Vec<String>, field: String },
}

/// `validateQcObjectiveStorage`.
pub fn validate_qc_objective_storage(
    globals: &[(String, String)],
    fields: &[(String, String)],
    storage: &Storage,
    field_type: &str,
) -> Result<(), String> {
    let global_type = |name: &str, expected: &str| -> Result<(), String> {
        globals
            .iter()
            .find(|(entry, _)| entry == name)
            .filter(|(_, entry_type)| entry_type == expected)
            .map(|_| ())
            .ok_or_else(|| format!("Objective global {name} requires original {expected} storage"))
    };
    let field_has_type = |name: &str, expected: &str| -> bool {
        fields.iter().any(|(entry, entry_type)| entry == name && entry_type == expected)
    };
    match storage {
        Storage::Global(name) => global_type(name, field_type),
        Storage::Field { global, indirections, field } => {
            global_type(global, "entity")?;
            for name in indirections {
                if !field_has_type(name, "entity") {
                    return Err(format!("Objective selector {name} requires an original entity field"));
                }
            }
            if !field_has_type(field, field_type) {
                return Err(format!("Objective field {field} requires original {field_type} storage"));
            }
            Ok(())
        }
    }
}

/// Resolved objective storage address: globals word or entity field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolvedObjective {
    Global { offset: usize },
    Entity { reference: i64, offset: usize },
}

/// `resolveQcObjectiveStorage`: follows the entity-indirection chain of a
/// field storage, invoking `current` at each reference before reading the
/// next field (and once up front with no reference).
pub fn resolve_qc_objective_storage(
    storage: &Storage,
    global_offset: impl Fn(&str) -> Result<usize, String>,
    field_offset: impl Fn(&str) -> Result<usize, String>,
    entity_int: impl Fn(i64, usize) -> Result<i32, String>,
    globals_int: impl Fn(usize) -> Result<i32, String>,
    mut current: impl FnMut(Option<i64>),
) -> Result<ResolvedObjective, String> {
    current(None);
    match storage {
        Storage::Global(name) => Ok(ResolvedObjective::Global { offset: global_offset(name)? }),
        Storage::Field { global, indirections, field } => {
            let mut reference = globals_int(global_offset(global)?)? as i64;
            for name in indirections {
                current(Some(reference));
                reference = entity_int(reference, field_offset(name)?)? as i64;
            }
            current(Some(reference));
            Ok(ResolvedObjective::Entity { reference, offset: field_offset(field)? })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tables() -> (Vec<(String, String)>, Vec<(String, String)>) {
        let globals = vec![
            ("score".to_string(), "float".to_string()),
            ("carrier".to_string(), "entity".to_string()),
        ];
        let fields = vec![
            ("chain".to_string(), "entity".to_string()),
            ("value".to_string(), "float".to_string()),
            ("goal".to_string(), "entity".to_string()),
        ];
        (globals, fields)
    }

    #[test]
    fn global_storage_type_check() {
        let (globals, fields) = tables();
        assert!(validate_qc_objective_storage(&globals, &fields, &Storage::Global("score".to_string()), "float").is_ok());
        assert!(validate_qc_objective_storage(&globals, &fields, &Storage::Global("score".to_string()), "entity").is_err());
        assert!(validate_qc_objective_storage(&globals, &fields, &Storage::Global("missing".to_string()), "float").is_err());
    }

    #[test]
    fn field_chain_resolution() {
        let (globals, fields) = tables();
        let storage = Storage::Field {
            global: "carrier".to_string(),
            indirections: vec!["chain".to_string()],
            field: "value".to_string(),
        };
        assert!(validate_qc_objective_storage(&globals, &fields, &storage, "float").is_ok());
        // global must be an entity
        let storage = Storage::Field {
            global: "score".to_string(),
            indirections: vec![],
            field: "value".to_string(),
        };
        assert_eq!(
            validate_qc_objective_storage(&globals, &fields, &storage, "float").unwrap_err(),
            "Objective global score requires original entity storage"
        );
        // indirection selectors must be entity fields
        let storage = Storage::Field {
            global: "carrier".to_string(),
            indirections: vec!["value".to_string()],
            field: "value".to_string(),
        };
        assert_eq!(
            validate_qc_objective_storage(&globals, &fields, &storage, "float").unwrap_err(),
            "Objective selector value requires an original entity field"
        );
        // terminal field must match the requested type
        let storage = Storage::Field {
            global: "carrier".to_string(),
            indirections: vec![],
            field: "goal".to_string(),
        };
        assert!(validate_qc_objective_storage(&globals, &fields, &storage, "float").is_err());
        assert!(validate_qc_objective_storage(&globals, &fields, &storage, "entity").is_ok());
    }

    #[test]
    fn resolves_global_storage() {
        let storage = Storage::Global("score".to_string());
        let mut calls = 0;
        let resolved = resolve_qc_objective_storage(
            &storage,
            |name| Ok(if name == "score" { 3 } else { unreachable!() }),
            |_| Err("unused".to_string()),
            |_, _| Err("unused".to_string()),
            |_| Err("unused".to_string()),
            |_| calls += 1,
        )
        .unwrap();
        assert_eq!(resolved, ResolvedObjective::Global { offset: 3 });
        assert_eq!(calls, 1);
    }

    #[test]
    fn follows_entity_chain() {
        let storage = Storage::Field {
            global: "carrier".to_string(),
            indirections: vec!["chain".to_string()],
            field: "value".to_string(),
        };
        let mut checkpoints = Vec::new();
        let resolved = resolve_qc_objective_storage(
            &storage,
            |name| Ok(if name == "carrier" { 1 } else { unreachable!() }),
            |name| {
                Ok(match name {
                    "chain" => 10,
                    "value" => 20,
                    _ => unreachable!(),
                })
            },
            |reference, field| {
                assert_eq!(reference, 7);
                assert_eq!(field, 10);
                Ok(42)
            },
            |offset| {
                assert_eq!(offset, 1);
                Ok(7)
            },
            |reference| checkpoints.push(reference),
        )
        .unwrap();
        assert_eq!(resolved, ResolvedObjective::Entity { reference: 42, offset: 20 });
        assert_eq!(checkpoints, vec![None, Some(7), Some(42)]);
    }

    #[test]
    fn empty_indirection_chain_passes() {
        let (globals, fields) = tables();
        let storage = Storage::Field {
            global: "carrier".to_string(),
            indirections: vec![],
            field: "goal".to_string(),
        };
        assert!(validate_qc_objective_storage(&globals, &fields, &storage, "entity").is_ok());
    }
}

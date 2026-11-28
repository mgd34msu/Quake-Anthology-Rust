// SPDX-License-Identifier: GPL-2.0-or-later
//! QC objective storage validation.
//! Pure core of `validateQcObjectiveStorage` from
//! `src/compat/qc/mod-objectives.ts`: global storage type checks and
//! entity-indirection field chains.

/// Objective storage declaration.
#[derive(Clone, Debug, PartialEq)]
pub enum Storage {
    Global(String),
    Field {
        global: String,
        indirections: Vec<String>,
        field: String,
    },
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
        fields
            .iter()
            .any(|(entry, entry_type)| entry == name && entry_type == expected)
    };
    match storage {
        Storage::Global(name) => global_type(name, field_type),
        Storage::Field {
            global,
            indirections,
            field,
        } => {
            global_type(global, "entity")?;
            for name in indirections {
                if !field_has_type(name, "entity") {
                    return Err(format!(
                        "Objective selector {name} requires an original entity field"
                    ));
                }
            }
            if !field_has_type(field, field_type) {
                return Err(format!(
                    "Objective field {field} requires original {field_type} storage"
                ));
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
        Storage::Global(name) => Ok(ResolvedObjective::Global {
            offset: global_offset(name)?,
        }),
        Storage::Field {
            global,
            indirections,
            field,
        } => {
            let mut reference = globals_int(global_offset(global)?)? as i64;
            for name in indirections {
                current(Some(reference));
                reference = entity_int(reference, field_offset(name)?)? as i64;
            }
            current(Some(reference));
            Ok(ResolvedObjective::Entity {
                reference,
                offset: field_offset(field)?,
            })
        }
    }
}

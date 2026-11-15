// SPDX-License-Identifier: GPL-2.0-or-later
//! QC weapon behavior profile.
//! Port of `src/compat/qc/weapon-behavior-profile.ts`
//! (`qcWeaponBehaviorFields`, `qcWeaponBehaviorGlobals`,
//! `qcWeaponBehaviorCapabilityError`).

/// A named program field/global with its QC value type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QcNamedType {
    pub name: String,
    pub kind: String,
}

/// A QC program's named fields and globals.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QcProgramTypes {
    pub fields: Vec<QcNamedType>,
    pub globals: Vec<QcNamedType>,
}

impl QcProgramTypes {
    fn find<'a>(&'a self, entries: &'a [QcNamedType], name: &str) -> Option<&'a QcNamedType> {
        entries.iter().find(|entry| entry.name == name)
    }
}

/// Required entity fields: name -> QC type.
pub const QC_WEAPON_FIELDS: [(&str, &str); 12] = [
    ("origin", "vector"),
    ("velocity", "vector"),
    ("angles", "vector"),
    ("mins", "vector"),
    ("maxs", "vector"),
    ("v_angle", "vector"),
    ("health", "float"),
    ("solid", "float"),
    ("nextthink", "float"),
    ("classname", "string"),
    ("netname", "string"),
    ("think", "function"),
];

/// Required globals.
pub const QC_WEAPON_GLOBALS: [(&str, &str); 2] = [("self", "entity"), ("other", "entity")];

/// Optional fields: checked when declared.
pub const QC_WEAPON_OPTIONAL_FIELDS: [(&str, &str); 3] = [
    ("model", "string"),
    ("modelindex", "float"),
    ("chain", "entity"),
];

/// Optional globals.
pub const QC_WEAPON_OPTIONAL_GLOBALS: [(&str, &str); 12] = [
    ("time", "float"),
    ("trace_endpos", "vector"),
    ("trace_plane_normal", "vector"),
    ("trace_ent", "entity"),
    ("deathmatch", "float"),
    ("coop", "float"),
    ("trace_fraction", "float"),
    ("trace_allsolid", "float"),
    ("trace_startsolid", "float"),
    ("trace_inwater", "float"),
    ("trace_inopen", "float"),
    ("trace_plane_dist", "float"),
];

/// `qcWeaponBehaviorCapabilityError`: null when the program has the
/// required declarations; otherwise the first violation.
pub fn qc_weapon_behavior_capability_error(program: &QcProgramTypes) -> Option<String> {
    for (name, kind) in QC_WEAPON_FIELDS {
        match program.find(&program.fields, name) {
            Some(entry) if entry.kind == kind => {}
            _ => return Some(format!(
                "QuakeC trajectory adapter requires entity field {name} of type {kind}"
            )),
        }
    }
    for (name, kind) in QC_WEAPON_GLOBALS {
        match program.find(&program.globals, name) {
            Some(entry) if entry.kind == kind => {}
            _ => return Some(format!(
                "QuakeC trajectory adapter requires global {name} of type {kind}"
            )),
        }
    }
    for (name, kind) in QC_WEAPON_OPTIONAL_FIELDS {
        if let Some(entry) = program.find(&program.fields, name) {
            if entry.kind != kind {
                return Some(format!(
                    "QuakeC trajectory adapter requires declared entity field {name} to have type {kind}"
                ));
            }
        }
    }
    for (name, kind) in QC_WEAPON_OPTIONAL_GLOBALS {
        if let Some(entry) = program.find(&program.globals, name) {
            if entry.kind != kind {
                return Some(format!(
                    "QuakeC trajectory adapter requires declared global {name} to have type {kind}"
                ));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_program() -> QcProgramTypes {
        QcProgramTypes {
            fields: QC_WEAPON_FIELDS
                .iter()
                .map(|(name, kind)| QcNamedType {
                    name: name.to_string(),
                    kind: kind.to_string(),
                })
                .collect(),
            globals: QC_WEAPON_GLOBALS
                .iter()
                .map(|(name, kind)| QcNamedType {
                    name: name.to_string(),
                    kind: kind.to_string(),
                })
                .collect(),
        }
    }

    #[test]
    fn valid_program_has_no_error() {
        assert_eq!(qc_weapon_behavior_capability_error(&valid_program()), None);
    }

    #[test]
    fn missing_required_field_errors() {
        let mut program = valid_program();
        program.fields.retain(|entry| entry.name != "health");
        let error = qc_weapon_behavior_capability_error(&program).unwrap();
        assert!(error.contains("health") && error.contains("float"));
    }

    #[test]
    fn wrong_required_type_errors() {
        let mut program = valid_program();
        for entry in program.fields.iter_mut() {
            if entry.name == "origin" {
                entry.kind = "float".to_string();
            }
        }
        let error = qc_weapon_behavior_capability_error(&program).unwrap();
        assert!(error.contains("origin") && error.contains("vector"));
    }

    #[test]
    fn optional_checked_only_when_declared() {
        let mut program = valid_program();
        assert_eq!(qc_weapon_behavior_capability_error(&program), None);
        program.fields.push(QcNamedType {
            name: "model".to_string(),
            kind: "float".to_string(),
        });
        let error = qc_weapon_behavior_capability_error(&program).unwrap();
        assert!(error.contains("declared entity field model") && error.contains("string"));
    }
}

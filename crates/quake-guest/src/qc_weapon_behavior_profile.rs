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
            _ => {
                return Some(format!(
                    "QuakeC trajectory adapter requires entity field {name} of type {kind}"
                ))
            }
        }
    }
    for (name, kind) in QC_WEAPON_GLOBALS {
        match program.find(&program.globals, name) {
            Some(entry) if entry.kind == kind => {}
            _ => {
                return Some(format!(
                    "QuakeC trajectory adapter requires global {name} of type {kind}"
                ))
            }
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

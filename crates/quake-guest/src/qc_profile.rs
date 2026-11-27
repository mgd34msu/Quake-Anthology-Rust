// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC program profile.
//! Port of the pure legs in `src/compat/qc/profile.ts`:
//! program search order, API identity, entity layout, and host
//! kind agreement.

/// QuakeC host kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QcHostKind {
    Netquake,
    Quakeworld,
}

/// `qcProgramSearchOrder` in `src/compat/qc/profile.ts`.
pub fn qc_program_search_order(kind: QcHostKind) -> Vec<&'static str> {
    match kind {
        QcHostKind::Quakeworld => vec!["qwprogs.dat", "progs.dat"],
        QcHostKind::Netquake => vec!["progs.dat"],
    }
}

/// QuakeC API identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuakeCApiIdentity {
    pub kind: &'static str,
    pub program_version: i32,
    pub system_crc: i32,
}

/// `loadMountedQcProgram` API selection.
pub fn quake_c_api(kind: QcHostKind) -> QuakeCApiIdentity {
    match kind {
        QcHostKind::Quakeworld => QuakeCApiIdentity {
            kind: "q1-quakeworld",
            program_version: 6,
            system_crc: 54730,
        },
        QcHostKind::Netquake => QuakeCApiIdentity {
            kind: "q1-netquake",
            program_version: 6,
            system_crc: 5927,
        },
    }
}

/// `QcEntityLayout` in `src/compat/qc/memory.ts`
/// (WinQuake/QW i386 `edict_t`: prefix includes free, links,
/// leaves, baseline and freetime).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QcEntityLayout {
    pub stride_bytes: usize,
    pub variables_offset_bytes: usize,
    pub field_words: usize,
}

/// `classicQcEntityLayout` in `src/compat/qc/profile.ts`.
pub fn classic_qc_entity_layout(api_kind: &str, entity_field_words: usize) -> QcEntityLayout {
    let variables_offset_bytes = if api_kind == "q1-quakeworld" { 104 } else { 96 };
    QcEntityLayout {
        stride_bytes: variables_offset_bytes + entity_field_words * 4,
        variables_offset_bytes,
        field_words: entity_field_words,
    }
}

/// `describeQcHost` kind agreement.
pub fn check_host_kind(kind: QcHostKind, api_kind: &str) -> Result<(), String> {
    if (kind == QcHostKind::Quakeworld) != (api_kind == "q1-quakeworld") {
        return Err("host kind disagrees with program API".to_string());
    }
    Ok(())
}

/// Missing-program error text.
pub fn missing_program_error(kind: QcHostKind) -> String {
    format!("missing {}", qc_program_search_order(kind).join(" or "))
}

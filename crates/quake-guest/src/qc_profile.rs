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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_legs() {
        assert_eq!(qc_program_search_order(QcHostKind::Quakeworld), ["qwprogs.dat", "progs.dat"]);
        assert_eq!(qc_program_search_order(QcHostKind::Netquake), ["progs.dat"]);
        assert_eq!(quake_c_api(QcHostKind::Quakeworld).system_crc, 54730);
        assert_eq!(quake_c_api(QcHostKind::Netquake).system_crc, 5927);
        let layout = classic_qc_entity_layout("q1-quakeworld", 10);
        assert_eq!(layout.variables_offset_bytes, 104);
        assert_eq!(layout.stride_bytes, 144);
        let layout = classic_qc_entity_layout("q1-netquake", 10);
        assert_eq!(layout.variables_offset_bytes, 96);
        assert_eq!(layout.stride_bytes, 136);
        assert!(check_host_kind(QcHostKind::Quakeworld, "q1-quakeworld").is_ok());
        assert!(check_host_kind(QcHostKind::Quakeworld, "q1-netquake").is_err());
        assert_eq!(missing_program_error(QcHostKind::Quakeworld), "missing qwprogs.dat or progs.dat");
    }
}

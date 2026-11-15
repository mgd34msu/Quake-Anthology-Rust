// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC profile live legs.
//! Port of `describeQcHost` and `loadMountedQcProgram` from
//! `src/compat/qc/profile.ts` (the IO + layout legs over the
//! pure kernels in `qc_profile.rs`).
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod qc_profile_live;` to `lib.rs`.

use quake_contracts::execution::{
    GuestFieldLayout, GuestLayout, GuestStorage, QuakeCApiIdentity as ContractApi,
    QuakeCBindingKind, QuakeCBuiltinBinding, QuakeCHostProfile,
};
use crate::qc_builtins::QcBuiltinRegistry;
use crate::qc_profile::{
    classic_qc_entity_layout, check_host_kind, qc_program_search_order, quake_c_api,
    QcEntityLayout, QcHostKind,
};
use crate::qc_program::{load_qc_program, QcProgram, QcValueType};

fn field_layout(definition: &crate::qc_program::QcDefinition) -> GuestFieldLayout {
    let storage = match definition.value_type {
        QcValueType::Vector | QcValueType::Float => GuestStorage::Float32,
        _ => GuestStorage::Int32,
    };
    GuestFieldLayout {
        name: definition.name.clone(),
        byte_offset: definition.offset * 4,
        storage,
        count: if definition.value_type == QcValueType::Vector {
            3
        } else {
            1
        },
    }
}

fn contract_api(kind: QcHostKind) -> ContractApi {
    match kind {
        QcHostKind::Quakeworld => ContractApi::Q1Quakeworld {
            program_version: 6,
            system_crc: 54730,
        },
        QcHostKind::Netquake => ContractApi::Q1Netquake {
            program_version: 6,
            system_crc: 5927,
        },
    }
}

/// `describeQcHost` in `profile.ts`: globals/entity layouts plus
/// the numbered/named builtin bindings for one program.
pub fn describe_qc_host(
    program: &QcProgram,
    kind: QcHostKind,
    entities: &QcEntityLayout,
    registry: &QcBuiltinRegistry,
    extensions: &[String],
) -> Result<QuakeCHostProfile, String> {
    check_host_kind(kind, &program.api.kind)?;
    let globals_layout = GuestLayout {
        id: format!("quakec:{}-globals", program.api.system_crc),
        byte_length: program.initial_globals.len(),
        alignment: 4,
        pointer_bytes: 4,
        fields: program.globals.iter().map(field_layout).collect(),
    };
    let entity_variables_layout = GuestLayout {
        id: format!("quakec:{}-entity-variables", program.api.system_crc),
        byte_length: entities.field_words * 4,
        alignment: 4,
        pointer_bytes: 4,
        fields: program.fields.iter().map(field_layout).collect(),
    };
    let mut builtins = Vec::new();
    let mut numbered = registry.numbered.iter().collect::<Vec<_>>();
    numbered.sort();
    for number in numbered {
        let name = program
            .functions
            .iter()
            .find(|function| function.first_statement == -*number)
            .map(|function| function.name.clone())
            .unwrap_or_else(|| format!("builtin_{number}"));
        builtins.push(QuakeCBuiltinBinding {
            kind: QuakeCBindingKind::Numbered,
            number: *number,
            name,
            callback: format!("quakec:numbered-{number}"),
        });
    }
    let mut named = registry.named.iter().collect::<Vec<_>>();
    named.sort();
    for name in named {
        builtins.push(QuakeCBuiltinBinding {
            kind: QuakeCBindingKind::Named,
            number: 0,
            name: (*name).clone(),
            callback: format!("quakec:named-{name}"),
        });
    }
    Ok(QuakeCHostProfile {
        api: contract_api(kind),
        program_search_order: qc_program_search_order(kind)
            .iter()
            .map(|path| path.to_string())
            .collect(),
        globals_layout,
        entity_variables_layout,
        builtins,
        extensions: extensions.to_vec(),
    })
}

/// `loadMountedQcProgram` in `profile.ts` over a mounted
/// content source (`MountedContent.open` in TS): try the
/// search order, load the first hit, and report its path.
pub fn load_mounted_qc_program(
    kind: QcHostKind,
    open: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<(QcProgram, String), String> {
    let api = quake_c_api(kind);
    for path in qc_program_search_order(kind) {
        if let Some(bytes) = open(path) {
            let program = load_qc_program(&bytes, Some(&api), path)
                .map_err(|error| error.to_string())?;
            return Ok((program, path.to_string()));
        }
    }
    Err(format!(
        "missing {}",
        qc_program_search_order(kind).join(" or ")
    ))
}

/// File-system variant: read `progs.dat`/`qwprogs.dat` from a
/// content directory (real IO, not a canned stub).
pub fn load_quake_c_program_from_dir(
    kind: QcHostKind,
    dir: &std::path::Path,
) -> Result<(QcProgram, String), String> {
    load_mounted_qc_program(kind, &|path| {
        std::fs::read(dir.join(path)).ok()
    })
}

/// `classicQcEntityLayout` over a loaded program
/// (`profile.ts`).
pub fn classic_layout_for_program(program: &QcProgram) -> QcEntityLayout {
    classic_qc_entity_layout(&program.api.kind, program.entity_field_words)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qc_program::load_qc_program;

    fn test_program_bytes() -> Vec<u8> {
        // Minimal valid progs.dat: version 6, netquake CRC, one
        // global, one field, no functions beyond the placeholder.
        let mut strings = vec![0u8];
        let mut offsets = std::collections::HashMap::new();
        for name in ["g", "health", "fn0", "test.qc"] {
            offsets.insert(name.to_string(), strings.len() as i32);
            strings.extend_from_slice(name.as_bytes());
            strings.push(0);
        }
        let mut statements_bytes = Vec::new();
        for word in [0u16, 0, 0, 0] {
            statements_bytes.extend_from_slice(&word.to_le_bytes());
        }
        let mut globals_bytes = Vec::new();
        globals_bytes.extend_from_slice(&2u16.to_le_bytes());
        globals_bytes.extend_from_slice(&0u16.to_le_bytes());
        globals_bytes.extend_from_slice(&offsets["g"].to_le_bytes());
        let mut fields_bytes = Vec::new();
        fields_bytes.extend_from_slice(&2u16.to_le_bytes());
        fields_bytes.extend_from_slice(&0u16.to_le_bytes());
        fields_bytes.extend_from_slice(&offsets["health"].to_le_bytes());
        let mut functions_bytes = Vec::new();
        for value in [
            -1i32, 0, 0, 0, offsets["fn0"], offsets["test.qc"], 0,
        ] {
            functions_bytes.extend_from_slice(&value.to_le_bytes());
        }
        functions_bytes.extend_from_slice(&[0u8; 8]);
        let values = vec![0u8; 64 * 4];
        let mut out = Vec::new();
        out.extend_from_slice(&6i32.to_le_bytes());
        out.extend_from_slice(&5927i32.to_le_bytes());
        let mut offset = 60i32;
        for count in [
            (statements_bytes.len() / 8) as i32,
            1,
            1,
            1,
            strings.len() as i32,
            (values.len() / 4) as i32,
        ] {
            out.extend_from_slice(&offset.to_le_bytes());
            out.extend_from_slice(&count.to_le_bytes());
            offset += match count {
                1 if out.len() < 60 + 24 => 8,
                _ => 0,
            };
            // Sections are contiguous after the 60-byte header;
            // recompute precisely below.
            let _ = count;
        }
        // Rebuild header with exact offsets.
        let stmts_len = statements_bytes.len() as i32;
        let globals_len = 8i32;
        let fields_len = 8i32;
        let funcs_len = functions_bytes.len() as i32;
        let strs_len = strings.len() as i32;
        let secs: [(i32, i32); 6] = [
            (60, stmts_len / 8),
            (60 + stmts_len, 1),
            (60 + stmts_len + globals_len, 1),
            (60 + stmts_len + globals_len + fields_len, 1),
            (
                60 + stmts_len + globals_len + fields_len + funcs_len,
                strs_len,
            ),
            (
                60 + stmts_len + globals_len + fields_len + funcs_len + strs_len,
                64,
            ),
        ];
        let mut image = Vec::new();
        image.extend_from_slice(&6i32.to_le_bytes());
        image.extend_from_slice(&5927i32.to_le_bytes());
        for (sec_offset, count) in secs {
            image.extend_from_slice(&sec_offset.to_le_bytes());
            image.extend_from_slice(&count.to_le_bytes());
        }
        image.extend_from_slice(&16i32.to_le_bytes());
        image.extend_from_slice(&statements_bytes);
        image.extend_from_slice(&globals_bytes);
        image.extend_from_slice(&fields_bytes);
        image.extend_from_slice(&functions_bytes);
        image.extend_from_slice(&strings);
        image.extend_from_slice(&values);
        image
    }

    #[test]
    fn describe_and_load_round_trip() {
        let bytes = test_program_bytes();
        let api = quake_c_api(QcHostKind::Netquake);
        let program = load_qc_program(&bytes, Some(&api), "progs.dat").expect("load");
        let layout = classic_layout_for_program(&program);
        let registry = QcBuiltinRegistry::default();
        let profile = describe_qc_host(&program, QcHostKind::Netquake, &layout, &registry, &[])
            .expect("describe");
        assert_eq!(profile.globals_layout.fields.len(), program.globals.len());
        assert_eq!(
            profile.entity_variables_layout.fields.len(),
            program.fields.len()
        );
        assert_eq!(profile.program_search_order, ["progs.dat"]);
        // Host-kind mismatch faults like TS.
        assert!(describe_qc_host(
            &program,
            QcHostKind::Quakeworld,
            &layout,
            &registry,
            &[]
        )
        .is_err());
        // Mounted load finds the first search-order hit.
        let (loaded, path) = load_mounted_qc_program(
            QcHostKind::Netquake,
            &|candidate| {
                if candidate == "progs.dat" {
                    Some(bytes.clone())
                } else {
                    None
                }
            },
        )
        .expect("mounted load");
        assert_eq!(path, "progs.dat");
        assert_eq!(loaded.api.kind, "q1-netquake");
        assert!(load_mounted_qc_program(QcHostKind::Netquake, &|_| None).is_err());
    }
}

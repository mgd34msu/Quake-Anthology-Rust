// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC profile live legs.
//! Port of `describeQcHost` and `loadMountedQcProgram` from
//! `src/compat/qc/profile.ts` (the IO + layout legs over the
//! pure kernels in `qc_profile.rs`).
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod qc_profile_live;` to `lib.rs`.

use crate::qc_builtins::QcBuiltinRegistry;
use crate::qc_profile::{
    check_host_kind, classic_qc_entity_layout, qc_program_search_order, quake_c_api,
    QcEntityLayout, QcHostKind,
};
use crate::qc_program::{load_qc_program, QcProgram, QcValueType};
use quake_contracts::execution::{
    GuestFieldLayout, GuestLayout, GuestStorage, QuakeCApiIdentity as ContractApi,
    QuakeCBindingKind, QuakeCBuiltinBinding, QuakeCHostProfile,
};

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
    check_host_kind(kind, program.api.kind)?;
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
            let program =
                load_qc_program(&bytes, Some(&api), path).map_err(|error| error.to_string())?;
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
    load_mounted_qc_program(kind, &|path| std::fs::read(dir.join(path)).ok())
}

/// `classicQcEntityLayout` over a loaded program
/// (`profile.ts`).
pub fn classic_layout_for_program(program: &QcProgram) -> QcEntityLayout {
    classic_qc_entity_layout(program.api.kind, program.entity_field_words)
}

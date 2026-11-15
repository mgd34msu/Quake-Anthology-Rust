// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod declaration validation (head).
//! Port of the actor-record, client-reservation, and value/call
//! checks in `validateQvmMod`
//! (`src/compat/qvm/mod-validation.ts`); the sub-validators for
//! actors/protection/items/pickups stay composed by the caller.

use crate::qvm_image::{QvmImage, QvmOpcode, QVM_MAX_PRIVATE_ARGUMENT_WORDS};
use crate::qvm_mod_fields::{field_size, shared, scalar, ModActorField, ModScalar};

/// Artifact view used in `validateQvmMod`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmModArtifact {
    pub digest: String,
    pub path: String,
    pub role: String,
    pub abi_profile: String,
    pub data_length: usize,
    pub literal_length: usize,
    pub bss_length: usize,
}

impl QvmModArtifact {
    pub fn source_end(&self) -> usize {
        self.data_length + self.literal_length + self.bss_length
    }
}

/// `validateQvmMod` head: artifact match, actor records, entity
/// record, client reservation, linked records, and callback/value
/// checks (without sub-validators).
pub fn validate_qvm_mod_header(
    artifact: &QvmModArtifact,
    program_digest: &str,
    program_path: &str,
    entity_record: Option<&str>,
    actor_records: &[QvmRecord],
    clients: Option<&QvmClients>,
    initialize: &[QvmCall],
    pickups: &[QvmPickupRule],
    callbacks: &[QvmCallback],
) -> Result<(), String> {
    if artifact.digest != program_digest
        || artifact.path != program_path
        || artifact.role != "qagame"
        || artifact.abi_profile != "q3-modern"
    {
        return Err("Gameplay mod differs from its declared QVM artifact or ABI".to_string());
    }
    let source_end = artifact.source_end();
    let range = |address: u64, size: u64| -> Result<(), String> {
        if address == 0 || size == 0 || address + size > source_end as u64 {
            return Err("QVM mod declaration exceeds source data".to_string());
        }
        Ok(())
    };
    let mut records: Vec<&QvmRecord> = Vec::new();
    let mut canonical: Vec<String> = Vec::new();
    for record in actor_records {
        if records.iter().any(|previous| previous.id == record.id)
            || record.id.is_empty()
            || record.address == 0
            || record.address % 4 != 0
            || record.stride < 4
            || record.stride % 4 != 0
            || record.capacity < 1
            || record.capacity > 1024
        {
            return Err("Invalid QVM mod actor array".to_string());
        }
        range(record.address, (record.stride * record.capacity) as u64)?;
        for previous in &records {
            if record.address < previous.address + previous.stride * previous.capacity as u64
                && previous.address < record.address + record.stride * record.capacity as u64
            {
                return Err("Overlapping QVM mod actor arrays".to_string());
            }
        }
        records.push(record);
        let mut occupied: Vec<u64> = Vec::new();
        for field in &record.fields {
            let size = field_size(&ModActorField {
                binding: field.binding.clone(),
                byte_length: field.byte_length,
            }) as u64;
            if field.offset % 4 != 0 || size == 0 || field.offset + size > record.stride as u64 {
                return Err("QVM mod actor field exceeds its source record".to_string());
            }
            for byte in field.offset..field.offset + size {
                if occupied.contains(&byte) {
                    return Err("Overlapping QVM mod actor fields".to_string());
                }
                occupied.push(byte);
            }
            if field.access.is_some()
                && !shared(&ModActorField {
                    binding: field.binding.clone(),
                    byte_length: field.byte_length,
                })
            {
                return Err("QVM projection direction requires a canonical field".to_string());
            }
            if shared(&ModActorField {
                binding: field.binding.clone(),
                byte_length: field.byte_length,
            }) && field.access.as_deref() != Some("read-only")
            {
                let key = if field.binding == "inventory" {
                    format!("inventory:{}", field.item.as_deref().unwrap_or(""))
                } else {
                    field.binding.clone()
                };
                if canonical.contains(&key) {
                    return Err(format!("Multiple authoritative QVM mod stores for {key}"));
                }
                canonical.push(key);
            }
            if field.binding == "constant" {
                scalar(field.value.unwrap_or(0.0), ModScalar::Float32)?;
            }
            if field.binding == "constant-vector" {
                for component in [field.value, field.value2, field.value3] {
                    scalar(component.unwrap_or(0.0), ModScalar::Float32)?;
                }
            }
        }
    }
    if let Some(entity) = entity_record {
        if !records.iter().any(|record| record.id == entity) {
            return Err("Unknown QVM engine entity record".to_string());
        }
    }
    if let Some(clients) = clients {
        let state = records.iter().find(|record| record.id == clients.player_state_record);
        let entity = entity_record.and_then(|id| records.iter().find(|record| record.id == id));
        let invalid = clients.maximum < 1
            || clients.maximum > 64
            || entity.is_none()
            || entity.map_or(false, |record| (record.capacity as usize) < clients.maximum)
            || entity.map_or(false, |record| clients.records.contains(&record.id))
            || clients.records.iter().collect::<std::collections::HashSet<_>>().len()
                != clients.records.len()
            || clients.records.iter().any(|id| !records.iter().any(|record| record.id == *id))
            || state.is_none()
            || state.map_or(false, |record| !clients.records.contains(&record.id))
            || records.iter().any(|record| (record.capacity as usize) < clients.maximum);
        if invalid {
            return Err("Invalid QVM source client record reservation".to_string());
        }
    }
    for record in &records {
        for field in &record.fields {
            if field.binding == "record" {
                let linked = field.record.as_deref().unwrap_or("");
                if !records.iter().any(|entry| entry.id == linked) {
                    return Err("Unknown linked QVM actor record".to_string());
                }
            }
        }
    }
    let range_ref = &range;
    for call in initialize {
        check_call(call, &["time"], &records, range_ref)?;
    }
    for rule in pickups {
        let available = [
            "self",
            "other",
            "item",
            "time",
            "pickup-count",
            "pickup-has-count",
            "pickup-dropped",
        ];
        for field in &rule.context {
            check_value(field, &available, &records, range_ref)?;
        }
        if let Some(gate) = &rule.gate {
            check_call(gate, &available, &records, range_ref)?;
        }
        check_call(&rule.grant, &available, &records, range_ref)?;
    }
    let mut ids: Vec<String> = Vec::new();
    for callback in callbacks {
        if ids.contains(&callback.id) || (callback.stage != "observe" && callback.returns_void) {
            return Err("Duplicate QVM callback or missing source return value".to_string());
        }
        ids.push(callback.id.clone());
        let available: Vec<&str> =
            callback.available.iter().map(String::as_str).collect();
        check_call(&callback.call, &available, &records, range_ref)?;
    }
    Ok(())
}

fn check_value(
    value: &QvmValue,
    available: &[&str],
    records: &[&QvmRecord],
    range: &impl Fn(u64, u64) -> Result<(), String>,
) -> Result<(), String> {
    match value.kind.as_str() {
        "address" => {
            if value.address != 0 {
                range(value.address, 1)?;
            }
            return Ok(());
        }
        "actor" => {
            let record = value.record.as_deref().unwrap_or("");
            if !records.iter().any(|entry| entry.id == record)
                || !available.contains(&value.input.as_deref().unwrap_or(""))
            {
                return Err("Invalid QVM actor argument".to_string());
            }
            return Ok(());
        }
        "client" => {
            if !available.contains(&value.input.as_deref().unwrap_or("")) {
                return Err("Invalid QVM client argument".to_string());
            }
            return Ok(());
        }
        "time" => {
            if !available.contains(&value.input.as_deref().unwrap_or("")) {
                return Err("Unavailable QVM time input".to_string());
            }
            return Ok(());
        }
        _ => {
            let input = value.input.as_deref().unwrap_or("");
            if !available.contains(&input) {
                return Err(format!("Unavailable QVM callback input {input}"));
            }
            if value.kind == "int32" || value.kind == "float32" {
                scalar(value.number, if value.kind == "int32" {
                    ModScalar::Int32
                } else {
                    ModScalar::Float32
                })?;
            }
            Ok(())
        }
    }
}

fn check_call(
    call: &QvmCall,
    available: &[&str],
    records: &[&QvmRecord],
    range: &impl Fn(u64, u64) -> Result<(), String>,
) -> Result<(), String> {
    if call.arguments.len() > QVM_MAX_PRIVATE_ARGUMENT_WORDS {
        return Err(
            "QVM mod callback requires a source function entry and bounded OP_ARG arguments"
                .to_string(),
        );
    }
    for value in &call.arguments {
        check_value(value, available, records, range)?;
    }
    let mut globals: Vec<u64> = Vec::new();
    for global in &call.globals {
        let size = if global.value.kind == "vector" { 12 } else { 4 };
        range(global.address, size)?;
        if global.address % 4 != 0 {
            return Err("Unaligned QVM callback global".to_string());
        }
        for byte in global.address..global.address + size {
            if globals.contains(&byte) {
                return Err("Overlapping QVM callback globals".to_string());
            }
            globals.push(byte);
        }
        check_value(&global.value, available, records, range)?;
    }
    Ok(())
}

/// Is the instruction at `index` an `OP_ENTER`?
pub fn is_enter(image: &QvmImage, index: usize) -> bool {
    image
        .instructions
        .get(index)
        .map_or(false, |instruction| instruction.opcode == QvmOpcode::Enter as u8)
}

/// Pickup rule view.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmPickupRule {
    pub context: Vec<QvmValue>,
    pub gate: Option<QvmCall>,
    pub grant: QvmCall,
}

/// Callback view.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmCallback {
    pub id: String,
    pub stage: String,
    pub returns_void: bool,
    pub available: Vec<String>,
    pub call: QvmCall,
}
/// Actor field view.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmField {
    pub binding: String,
    pub offset: u64,
    pub byte_length: usize,
    pub access: Option<String>,
    pub item: Option<String>,
    pub value: Option<f64>,
    pub value2: Option<f64>,
    pub value3: Option<f64>,
    pub record: Option<String>,
}

/// Actor record view.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmRecord {
    pub id: String,
    pub address: u64,
    pub stride: u64,
    pub capacity: u64,
    pub fields: Vec<QvmField>,
}

/// Call value view.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmValue {
    pub kind: String,
    pub address: u64,
    pub record: Option<String>,
    pub input: Option<String>,
    pub number: f64,
}

/// Global word view.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmGlobal {
    pub address: u64,
    pub value: QvmValue,
}

/// Source-call view.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmCall {
    pub entry: usize,
    pub arguments: Vec<QvmValue>,
    pub globals: Vec<QvmGlobal>,
}

/// Client reservation view.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmClients {
    pub maximum: usize,
    pub records: Vec<String>,
    pub player_state_record: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn artifact() -> QvmModArtifact {
        QvmModArtifact {
            digest: "sha256:".to_string() + &"d".repeat(64),
            path: "qagame.qvm".to_string(),
            role: "qagame".to_string(),
            abi_profile: "q3-modern".to_string(),
            data_length: 4096,
            literal_length: 0,
            bss_length: 0,
        }
    }

    fn record(id: &str, address: u64) -> QvmRecord {
        QvmRecord {
            id: id.to_string(),
            address,
            stride: 64,
            capacity: 4,
            fields: vec![QvmField {
                binding: if id == "ents" { "health" } else { "private" }.to_string(),
                offset: 0,
                byte_length: 4,
                access: None,
                item: None,
                value: None,
                value2: None,
                value3: None,
                record: None,
            }],
        }
    }

    #[test]
    fn validates_records_and_callbacks() {
        let artifact = artifact();
        let digest = artifact.digest.clone();
        let records = vec![record("ents", 1024), record("clients", 2048)];
        let clients = QvmClients {
            maximum: 2,
            records: vec!["clients".to_string()],
            player_state_record: "clients".to_string(),
        };
        let entity = "ents";
        let result = validate_qvm_mod_header(
            &artifact,
            &digest,
            "qagame.qvm",
            Some(entity),
            &records,
            Some(&clients),
            &[],
            &[],
            &[],
        );
        assert!(result.is_ok(), "{}", result.unwrap_err());
        // Overlapping arrays.
        let bad = vec![record("a", 1024), record("b", 1024)];
        assert!(validate_qvm_mod_header(
            &artifact,
            &digest,
            "qagame.qvm",
            Some("a"),
            &bad,
            None,
            &[],
            &[],
            &[],
        )
        .is_err());
        // Wrong artifact identity.
        assert!(validate_qvm_mod_header(
            &artifact,
            "sha256:other",
            "qagame.qvm",
            Some(entity),
            &records,
            None,
            &[],
            &[],
            &[],
        )
        .is_err());
        // Unknown entity record.
        assert!(validate_qvm_mod_header(
            &artifact,
            &digest,
            "qagame.qvm",
            Some("ghost"),
            &records,
            None,
            &[],
            &[],
            &[],
        )
        .is_err());
    }
}

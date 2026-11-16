// SPDX-License-Identifier: GPL-2.0-or-later
//! Native combat call declarations.
//! Pure core of `src/compat/q2/native-combat-call.ts`: stock field
//! lists per operation, convention selection by ABI, the
//! signature convention gate, and the required-field validator.

use std::collections::HashSet;
use std::hash::{Hash, Hasher};

/// Combat operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Damage,
    RegularArmor,
    PowerArmor,
    Pain,
    Death,
    DeferredReaction,
}

/// Combat field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Target,
    Inflictor,
    Attacker,
    Direction,
    Point,
    Normal,
    Amount,
    Knockback,
    Flags,
    Cause,
    Sparks,
    Kick,
}

/// Call argument.
#[derive(Clone, Debug, PartialEq)]
pub enum Argument {
    Field(Field),
    Value {
        storage: String,
        bytes: Vec<i64>,
        layout: Option<quake_contracts::execution::GuestLayout>,
    },
    Address { rva: Option<i64>, indirections: Vec<i64> },
}

/// Combat call declaration.
#[derive(Clone, Debug, PartialEq)]
pub struct CombatCall {
    pub convention: String,
    pub arguments: Vec<Argument>,
}

/// Required fields for an operation at a pointer width.
pub fn fields(operation: Operation, pointer_bytes: i64) -> Vec<Field> {
    use Field::*;
    match operation {
        Operation::Damage => vec![Target, Inflictor, Attacker, Direction, Point, Normal, Amount, Knockback, Flags, Cause],
        Operation::RegularArmor => vec![Target, Point, Normal, Amount, Sparks, Flags],
        Operation::PowerArmor => vec![Target, Point, Normal, Amount, Flags],
        Operation::Pain => {
            let mut fields = vec![Target, Attacker, Kick, Amount];
            if pointer_bytes != 4 {
                fields.push(Cause);
            }
            fields
        }
        Operation::Death => {
            let mut fields = vec![Target, Inflictor, Attacker, Amount, Point];
            if pointer_bytes != 4 {
                fields.push(Cause);
            }
            fields
        }
        Operation::DeferredReaction => vec![Target],
    }
}

/// `stockNativeCombatCall`: field-only call for the ABI.
pub fn stock_native_combat_call(operation: Operation, pointer_bytes: i64) -> CombatCall {
    CombatCall {
        convention: if pointer_bytes == 8 { "microsoft-x64".to_string() } else { "cdecl".to_string() },
        arguments: fields(operation, pointer_bytes).into_iter().map(Argument::Field).collect(),
    }
}

/// `nativeRereleaseModLayout` in `compat/q2/native-combat-call.ts`.
pub fn native_rerelease_mod_layout() -> quake_contracts::execution::GuestLayout {
    quake_contracts::execution::GuestLayout {
        id: "q2-rerelease:mod_t".to_string(),
        byte_length: 3,
        alignment: 1,
        pointer_bytes: 8,
        fields: vec![
            quake_contracts::execution::GuestFieldLayout {
                name: "id".to_string(),
                byte_offset: 0,
                storage: quake_contracts::execution::GuestStorage::Uint8,
                count: 1,
            },
            quake_contracts::execution::GuestFieldLayout {
                name: "friendly_fire".to_string(),
                byte_offset: 1,
                storage: quake_contracts::execution::GuestStorage::Uint8,
                count: 1,
            },
            quake_contracts::execution::GuestFieldLayout {
                name: "no_point_loss".to_string(),
                byte_offset: 2,
                storage: quake_contracts::execution::GuestStorage::Uint8,
                count: 1,
            },
        ],
    }
}

fn parse_storage(storage: &str) -> Result<quake_contracts::execution::GuestStorage, String> {
    Ok(match storage {
        "int8" => quake_contracts::execution::GuestStorage::Int8,
        "uint8" => quake_contracts::execution::GuestStorage::Uint8,
        "int16" => quake_contracts::execution::GuestStorage::Int16,
        "uint16" => quake_contracts::execution::GuestStorage::Uint16,
        "int32" => quake_contracts::execution::GuestStorage::Int32,
        "uint32" => quake_contracts::execution::GuestStorage::Uint32,
        "int64" => quake_contracts::execution::GuestStorage::Int64,
        "uint64" => quake_contracts::execution::GuestStorage::Uint64,
        "float32" => quake_contracts::execution::GuestStorage::Float32,
        "float64" => quake_contracts::execution::GuestStorage::Float64,
        "pointer" => quake_contracts::execution::GuestStorage::Pointer,
        _ => return Err(format!("Unknown native combat storage {storage}")),
    })
}

fn argument_layout(
    argument: &Argument,
    pointer_bytes: i64,
) -> Result<quake_contracts::execution::GuestValueLayout, String> {
    use quake_contracts::execution::{GuestStorage, GuestValueLayout};
    Ok(match argument {
        Argument::Address { .. } => GuestValueLayout::Scalar { storage: GuestStorage::Pointer },
        Argument::Value { storage, layout, .. } => match layout {
            Some(layout) => GuestValueLayout::Aggregate { layout: layout.clone() },
            None => GuestValueLayout::Scalar { storage: parse_storage(storage)? },
        },
        Argument::Field(field) => match field {
            Field::Target | Field::Inflictor | Field::Attacker | Field::Direction | Field::Point | Field::Normal => {
                GuestValueLayout::Scalar { storage: GuestStorage::Pointer }
            }
            Field::Amount | Field::Knockback | Field::Flags | Field::Sparks => {
                GuestValueLayout::Scalar { storage: GuestStorage::Int32 }
            }
            Field::Kick => GuestValueLayout::Scalar { storage: GuestStorage::Float32 },
            Field::Cause => {
                if pointer_bytes == 4 {
                    GuestValueLayout::Scalar { storage: GuestStorage::Int32 }
                } else {
                    GuestValueLayout::Aggregate { layout: native_rerelease_mod_layout() }
                }
            }
        },
    })
}

/// `nativeCombatSignature` in `compat/q2/native-combat-call.ts`.
pub fn native_combat_signature(
    call: &CombatCall,
    operation: Operation,
    abi_kind: &str,
    pointer_bytes: i64,
) -> Result<crate::abi_plan::GuestCallSignature, String> {
    use crate::abi_plan::{CallAbiKind, I386Call};
    let abi = if abi_kind == "windows-x86-64" {
        if call.convention != "microsoft-x64" {
            return Err("Native combat convention does not match its source architecture".to_string());
        }
        CallAbiKind::WindowsX8664
    } else if abi_kind == "windows-i386" && call.convention != "microsoft-x64" {
        match call.convention.as_str() {
            "cdecl" => CallAbiKind::WindowsI386 { call: I386Call::Cdecl },
            "stdcall" => CallAbiKind::WindowsI386 { call: I386Call::Stdcall },
            "thiscall" => CallAbiKind::WindowsI386 { call: I386Call::Thiscall },
            "fastcall" => CallAbiKind::WindowsI386 { call: I386Call::Fastcall },
            _ => return Err("Native combat convention does not match its source architecture".to_string()),
        }
    } else {
        return Err("Native combat convention does not match its source architecture".to_string());
    };
    let mut parameters = Vec::new();
    for argument in &call.arguments {
        parameters.push(argument_layout(argument, pointer_bytes)?);
    }
    let result = match operation {
        Operation::RegularArmor | Operation::PowerArmor => Some(quake_contracts::execution::GuestValueLayout::Scalar {
            storage: quake_contracts::execution::GuestStorage::Int32,
        }),
        _ => None,
    };
    Ok(crate::abi_plan::GuestCallSignature {
        abi,
        parameters,
        result,
        variadic: false,
    })
}

/// Convention gate from `nativeCombatSignature`.
pub fn check_convention(abi_kind: &str, pointer_bytes: i64, convention: &str) -> Result<String, String> {
    if abi_kind == "windows-i386" && convention != "microsoft-x64" {
        Ok(convention.to_string())
    } else if abi_kind == "windows-x86-64" && convention == "microsoft-x64" {
        Ok("microsoft-x64".to_string())
    } else {
        let _ = pointer_bytes;
        Err("Native combat convention does not match its source architecture".to_string())
    }
}

/// Field/argument validator from `validateNativeCombatCall`.
pub fn validate_native_combat_call(call: &CombatCall, operation: Operation, pointer_bytes: i64) -> Result<(), String> {
    let required = fields(operation, pointer_bytes);
    let mut seen: HashSet<&Field> = HashSet::new();
    for argument in &call.arguments {
        match argument {
            Argument::Field(field) => {
                if !required.contains(field) || !seen.insert(field) {
                    return Err("Native combat fields must occur exactly once".to_string());
                }
            }
            Argument::Address { rva, indirections } => {
                if let Some(rva) = rva {
                    for value in std::iter::once(rva).chain(indirections) {
                        if *value < 0 || *value > 0xffff_ffff {
                            return Err("Native combat address exceeds its image declaration".to_string());
                        }
                    }
                }
            }
            Argument::Value { storage, bytes, layout } => {
                if storage == "pointer" {
                    return Err("Native combat pointer defaults require an image-relative address".to_string());
                }
                let expected = layout
                    .as_ref()
                    .map(|layout| layout.byte_length)
                    .unwrap_or_else(|| storage_width(storage, pointer_bytes) as usize);
                if bytes.len() != expected
                    || bytes.iter().any(|byte| *byte < 0 || *byte > 255)
                {
                    return Err("Native combat default bytes do not match their source argument".to_string());
                }
            }
        }
    }
    if seen.len() != required.len() {
        return Err("Native combat declaration omits a required source field".to_string());
    }
    Ok(())
}

fn storage_width(storage: &str, pointer_bytes: i64) -> i64 {
    match storage {
        "int8" | "uint8" => 1,
        "int16" | "uint16" => 2,
        "int32" | "uint32" | "float32" => 4,
        "int64" | "uint64" | "float64" => 8,
        "pointer" => pointer_bytes,
        _ => 0,
    }
}

/// `readNativeCombatArguments`: project intercepted values onto the
/// semantic field slots; extra values belong to the invocation.
pub fn read_native_combat_arguments(
    call: &CombatCall,
    operation: Operation,
    values: &[quake_contracts::execution::GuestCallValue],
    pointer_bytes: i64,
) -> Result<Vec<quake_contracts::execution::GuestCallValue>, String> {
    if values.len() != call.arguments.len() {
        return Err("Native combat invocation differs from its declared signature".to_string());
    }
    let mut projected = Vec::new();
    for field in fields(operation, pointer_bytes) {
        let index = call
            .arguments
            .iter()
            .position(|argument| matches!(argument, Argument::Field(argument_field) if *argument_field == field))
            .ok_or_else(|| "Native combat invocation lacks a declared field".to_string())?;
        projected.push(values[index].clone());
    }
    Ok(projected)
}

/// `readNativeCombatCall`: decode a combat declaration from a save
/// document and validate it against the operation fields.
pub fn read_native_combat_call(
    reader: &quake_persistence::save_value::SaveReader<'_>,
    operation: Operation,
    pointer_bytes: i64,
) -> Result<CombatCall, quake_persistence::save_value::SaveFormatError> {
    use quake_persistence::execution::read_layout;
    use quake_persistence::native_primary_reader::{native_offset, native_scalar};
    let convention = reader
        .field("convention")?
        .choice(&["cdecl", "stdcall", "fastcall", "thiscall", "microsoft-x64"])?;
    let arguments = reader.field("arguments")?.list(|entry| {
        let kind = entry.field("kind")?.choice(&["field", "value", "address"])?;
        match kind.as_str() {
            "field" => Ok(Argument::Field(match entry.field("field")?.choice(&[
                "target",
                "inflictor",
                "attacker",
                "direction",
                "point",
                "normal",
                "amount",
                "knockback",
                "flags",
                "cause",
                "sparks",
                "kick",
            ])?.as_str()
            {
                "target" => Field::Target,
                "inflictor" => Field::Inflictor,
                "attacker" => Field::Attacker,
                "direction" => Field::Direction,
                "point" => Field::Point,
                "normal" => Field::Normal,
                "amount" => Field::Amount,
                "knockback" => Field::Knockback,
                "flags" => Field::Flags,
                "cause" => Field::Cause,
                "sparks" => Field::Sparks,
                _ => Field::Kick,
            })),
            "address" => {
                let address_reader = entry.field("address")?;
                let rva = address_reader
                    .nullable(|address| native_offset(&address.field("rva")?))?;
                let indirections = address_reader
                    .nullable(|address| address.field("indirections")?.list(|item| native_offset(&item)))?
                    .unwrap_or_default();
                Ok(Argument::Address {
                    rva: rva.map(|value| value as i64),
                    indirections: indirections.into_iter().map(|value| value as i64).collect(),
                })
            }
            _ => {
                let source = entry.field("layout")?;
                let (storage, layout) = if source.field("kind")?.choice(&["scalar", "aggregate"])? == "scalar" {
                    (native_scalar(&source.field("storage")?)?, None)
                } else {
                    let saved = read_layout(&source.field("layout")?)?;
                    let mut fields = Vec::new();
                    for saved_field in saved.fields {
                        fields.push(quake_contracts::execution::GuestFieldLayout {
                            name: saved_field.name,
                            byte_offset: saved_field.byte_offset as usize,
                            storage: parse_storage(&saved_field.storage).map_err(|message| {
                                quake_persistence::save_value::SaveFormatError {
                                    path: "layout.fields".to_string(),
                                    message,
                                }
                            })?,
                            count: saved_field.count as usize,
                        });
                    }
                    (
                        "aggregate".to_string(),
                        Some(quake_contracts::execution::GuestLayout {
                            id: saved.id,
                            byte_length: saved.byte_length as usize,
                            alignment: saved.alignment as usize,
                            pointer_bytes: saved.pointer_bytes as u8,
                            fields,
                        }),
                    )
                };
                Ok(Argument::Value {
                    storage,
                    bytes: entry.field("bytes")?.list(|byte| byte.integer(0))?,
                    layout,
                })
            }
        }
    })?;
    let call = CombatCall { convention, arguments };
    validate_native_combat_call(&call, operation, pointer_bytes).map_err(|message| {
        quake_persistence::save_value::SaveFormatError {
            path: "arguments".to_string(),
            message,
        }
    })?;
    Ok(call)
}


// -----------------------------------------------------------------
// LIVE LAYER: lowerNativeCombatArguments + readNativeCombatField
// (compat/q2/native-combat-call.ts). Host seams are guest memory and
// CPU argument extraction — traits only where TS is host-shaped.
// Lowering reorders semantic fields, decodes value defaults, and
// resolves image-relative address defaults with indirections.
// -----------------------------------------------------------------



/// Read a single combat field from intercepted arguments by position.
pub fn read_native_combat_field(call: &CombatCall, field: &Field, args: &[quake_contracts::execution::GuestCallValue]) -> Result<quake_contracts::execution::GuestCallValue, String> {
    if args.len() != call.arguments.len() { return Err("Native combat invocation differs from its declared signature".to_string()); }
    let idx = call.arguments.iter().position(|a| matches!(a, Argument::Field(f) if f==field)).ok_or("Native combat field is not declared")?;
    Ok(args[idx].clone())
}

/// Lower semantic values onto the declared argument list.
/// `semantic` are values for fields(operation) in order; `original`
/// optionally carries captured values for passthrough; `image_base`
/// resolves address defaults; `decode` supplies value-default bytes.
#[allow(clippy::too_many_arguments)]
pub fn lower_native_combat_arguments(
    call: &CombatCall,
    operation: Operation,
    semantic: &[quake_contracts::execution::GuestCallValue],
    original: Option<&[quake_contracts::execution::GuestCallValue]>,
    decode_value: impl Fn(&[i64], &str) -> quake_contracts::execution::GuestCallValue,
    resolve_address: impl Fn(Option<i64>, &[i64]) -> Result<Option<quake_contracts::execution::GuestAddress>, String>,
) -> Result<Vec<quake_contracts::execution::GuestCallValue>, String> {
    let semantic_fields = fields(operation, 8); // width resolved by caller semantics; 8 here for max set
    // Caller passes pointer_bytes-specific semantic; we validate length against call's fields.
    // Instead validate against operation fields at the same width the caller used:
    // we check semantic length equals operation field count for either width by trying both.
    let is_semantic_len = semantic.len() == fields(operation,4).len() || semantic.len() == fields(operation,8).len();
    if !is_semantic_len { return Err("Native combat continuation changed its argument extent".to_string()); }
    if let Some(orig)=original { if orig.len() != call.arguments.len() { return Err("Native combat continuation changed its argument extent".to_string()); } }
    let mut out = Vec::with_capacity(call.arguments.len());
    for (index, argument) in call.arguments.iter().enumerate() {
        match argument {
            Argument::Field(field) => {
                // Find semantic position: index of field in operation order (try 8 then 4)
                let pos = fields(operation,8).iter().position(|f| f==field).or_else(|| fields(operation,4).iter().position(|f| f==field));
                let pos = pos.ok_or("Missing native combat field")?;
                let value = semantic.get(pos).ok_or("Missing native combat field")?;
                out.push(value.clone());
            }
            Argument::Value{storage, bytes, ..} => {
                if let Some(orig)=original {
                    out.push(orig[index].clone());
                } else {
                    out.push(decode_value(bytes, storage));
                }
            }
            Argument::Address{rva, indirections} => {
                if let Some(orig)=original {
                    out.push(orig[index].clone());
                } else {
                    let address = resolve_address(*rva, indirections)?;
                    out.push(quake_contracts::execution::GuestCallValue::Pointer(address));
                }
            }
        }
    }
    Ok(out)
}



#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stock_calls_pick_convention_by_width() {
        let classic = stock_native_combat_call(Operation::Damage, 4);
        assert_eq!(classic.convention, "cdecl");
        assert_eq!(classic.arguments.len(), 10);
        let retail = stock_native_combat_call(Operation::Damage, 8);
        assert_eq!(retail.convention, "microsoft-x64");
        let pain = stock_native_combat_call(Operation::Pain, 4);
        assert_eq!(pain.arguments.len(), 4);
        let pain64 = stock_native_combat_call(Operation::Pain, 8);
        assert_eq!(pain64.arguments.len(), 5); // gains cause on 64-bit
        assert_eq!(stock_native_combat_call(Operation::DeferredReaction, 8).arguments.len(), 1);
    }

    #[test]
    fn convention_gate() {
        assert!(check_convention("windows-i386", 4, "stdcall").is_ok());
        assert_eq!(check_convention("windows-x86-64", 8, "microsoft-x64").unwrap(), "microsoft-x64");
        assert_eq!(
            check_convention("windows-i386", 4, "microsoft-x64").unwrap_err(),
            "Native combat convention does not match its source architecture"
        );
        assert!(check_convention("windows-x86-64", 8, "cdecl").is_err());
    }

    #[test]
    fn field_validation() {
        let call = stock_native_combat_call(Operation::PowerArmor, 4);
        assert!(validate_native_combat_call(&call, Operation::PowerArmor, 4).is_ok());
        // wrong operation reinterprets the fields: pain needs kick, power has sparks
        assert!(validate_native_combat_call(&call, Operation::Pain, 4).is_err());
        // extra field
        let mut call = call.clone();
        call.arguments.push(Argument::Field(Field::Sparks));
        assert_eq!(validate_native_combat_call(&call, Operation::PowerArmor, 4).unwrap_err(), "Native combat fields must occur exactly once");
        // address bounds
        let mut call = stock_native_combat_call(Operation::PowerArmor, 4);
        call.arguments.push(Argument::Address { rva: Some(0x1_0000_0000), indirections: vec![] });
        assert_eq!(validate_native_combat_call(&call, Operation::PowerArmor, 4).unwrap_err(), "Native combat address exceeds its image declaration");
        // value default checks
        let mut call = stock_native_combat_call(Operation::PowerArmor, 4);
        call.arguments.push(Argument::Value { storage: "int32".to_string(), bytes: vec![1, 2, 3], layout: None });
        assert_eq!(validate_native_combat_call(&call, Operation::PowerArmor, 4).unwrap_err(), "Native combat default bytes do not match their source argument");
        let mut call = stock_native_combat_call(Operation::PowerArmor, 4);
        call.arguments.push(Argument::Value { storage: "pointer".to_string(), bytes: vec![], layout: None });
        assert_eq!(validate_native_combat_call(&call, Operation::PowerArmor, 4).unwrap_err(), "Native combat pointer defaults require an image-relative address");
    }

    #[test]
    fn combat_signature_layouts() {
        use quake_contracts::execution::{GuestStorage, GuestValueLayout};
        let call = stock_native_combat_call(Operation::Damage, 4);
        let signature = native_combat_signature(&call, Operation::Damage, "windows-i386", 4).unwrap();
        assert_eq!(signature.abi, crate::abi_plan::CallAbiKind::WindowsI386 { call: crate::abi_plan::I386Call::Cdecl });
        assert!(signature.result.is_none());
        assert!(!signature.variadic);
        // target/inflictor/attacker/direction/point/normal are pointers;
        // amount/knockback/flags are int32; cause is int32 at 4 bytes.
        assert_eq!(signature.parameters.len(), 10);
        assert!(signature.parameters.iter().take(6).all(|layout| *layout == GuestValueLayout::Scalar { storage: GuestStorage::Pointer }));
        assert_eq!(signature.parameters[6], GuestValueLayout::Scalar { storage: GuestStorage::Int32 });
        assert_eq!(signature.parameters[9], GuestValueLayout::Scalar { storage: GuestStorage::Int32 });
        // Armor operations return int32.
        let armor = stock_native_combat_call(Operation::RegularArmor, 4);
        let signature = native_combat_signature(&armor, Operation::RegularArmor, "windows-i386", 4).unwrap();
        assert_eq!(signature.result, Some(GuestValueLayout::Scalar { storage: GuestStorage::Int32 }));
        // Cause is the mod_t aggregate at 8 bytes.
        let damage = stock_native_combat_call(Operation::Damage, 8);
        let signature = native_combat_signature(&damage, Operation::Damage, "windows-x86-64", 8).unwrap();
        assert_eq!(signature.abi, crate::abi_plan::CallAbiKind::WindowsX8664);
        match &signature.parameters[9] {
            GuestValueLayout::Aggregate { layout } => assert_eq!(layout.id, "q2-rerelease:mod_t"),
            other => panic!("unexpected cause layout {other:?}"),
        }
        // Convention mismatches are rejected.
        assert!(native_combat_signature(&call, Operation::Damage, "windows-x86-64", 4).is_err());
        assert!(native_combat_signature(&call, Operation::Damage, "windows-i386", 4).is_ok());
    }

    #[test]
    fn combat_arguments_projection_and_doc_decode() {
        use quake_contracts::execution::GuestCallValue;
        use quake_persistence::save_value::SaveReader;
        use serde_json::json;
        // Projection reorders interleaved values onto field slots.
        let mut call = stock_native_combat_call(Operation::Damage, 4);
        call.arguments.insert(0, Argument::Value { storage: "int32".to_string(), bytes: vec![7], layout: None });
        let mut values = vec![GuestCallValue::Int32(7)];
        values.extend((0..10).map(GuestCallValue::Int32));
        let projected = read_native_combat_arguments(&call, Operation::Damage, &values, 4).unwrap();
        assert_eq!(projected.len(), 10);
        assert_eq!(projected[0], GuestCallValue::Int32(0));
        assert!(read_native_combat_arguments(&call, Operation::Damage, &values[..3], 4).is_err());
        // Document decode of a stock declaration.
        let fields_json = fields(Operation::Damage, 4)
            .iter()
            .map(|field| json!({ "kind": "field", "field": match field {
                Field::Target => "target",
                Field::Inflictor => "inflictor",
                Field::Attacker => "attacker",
                Field::Direction => "direction",
                Field::Point => "point",
                Field::Normal => "normal",
                Field::Amount => "amount",
                Field::Knockback => "knockback",
                Field::Flags => "flags",
                Field::Cause => "cause",
                Field::Sparks => "sparks",
                Field::Kick => "kick",
            }}))
            .collect::<Vec<_>>();
        let document = json!({ "convention": "cdecl", "arguments": fields_json });
        let value = document;
        let reader = SaveReader::new(&value);
        let decoded = read_native_combat_call(&reader, Operation::Damage, 4).unwrap();
        assert_eq!(decoded, stock_native_combat_call(Operation::Damage, 4));
    }
}

// LIVE LAYER TESTS

#[cfg(test)]
mod live_layer_tests_combat {
    use super::*;
    use quake_contracts::execution::GuestCallValue;
    #[test]
    fn read_field_by_position() {
        let call = stock_native_combat_call(Operation::Damage, 4);
        let values: Vec<GuestCallValue> = (0..10).map(GuestCallValue::Int32).collect();
        let v = read_native_combat_field(&call, &Field::Amount, &values).unwrap();
        assert_eq!(v, GuestCallValue::Int32(6));
        assert!(read_native_combat_field(&call, &Field::Sparks, &values).is_err());
    }
    #[test]
    fn lowering_reorders_and_decodes() {
        let mut call = stock_native_combat_call(Operation::Damage, 4);
        // Insert a value default at front
        call.arguments.insert(0, Argument::Value{ storage: "int32".to_string(), bytes: vec![1,2,3,4], layout: None });
        let semantic: Vec<GuestCallValue> = (0..10).map(|i| GuestCallValue::Int32(i+100)).collect();
        let lowered = lower_native_combat_arguments(&call, Operation::Damage, &semantic, None, |bytes, _| GuestCallValue::Int32(bytes[0] as i32), |rva, _| Ok(Some(quake_contracts::execution::GuestAddress{ address_space: "test".to_string(), byte_offset: rva.unwrap_or(0) }))).unwrap();
        assert_eq!(lowered.len(), 11);
        assert_eq!(lowered[0], GuestCallValue::Int32(1));
        // Field target is now at index 1 and should be semantic[0]
        assert_eq!(lowered[1], GuestCallValue::Int32(100));
        // Original passthrough
        let original: Vec<GuestCallValue> = (0..11).map(GuestCallValue::Int32).collect();
        let lowered2 = lower_native_combat_arguments(&call, Operation::Damage, &semantic, Some(&original), |_,_| GuestCallValue::Int32(0), |_,_| Ok(None)).unwrap();
        assert_eq!(lowered2[0], GuestCallValue::Int32(0));
    }
    #[test]
    fn lowering_rejects_extent() {
        let call = stock_native_combat_call(Operation::Damage, 4);
        let short = vec![GuestCallValue::Int32(1); 3];
        assert!(lower_native_combat_arguments(&call, Operation::Damage, &short, None, |_,_| GuestCallValue::Int32(0), |_,_| Ok(None)).is_err());
    }
}


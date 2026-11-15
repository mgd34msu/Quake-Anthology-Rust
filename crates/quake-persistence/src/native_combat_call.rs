// SPDX-License-Identifier: GPL-2.0-or-later
//! Native combat call declaration reader.
//! Port of `src/compat/q2/native-combat-call.ts` (reader +
//! field/argument table; the X86AbiAdapter/CPU lowering path and
//! `planGuestCall` validation stay host-bound with `quake-guest`).

use crate::execution::{read_layout, GuestLayout, GuestValueLayout};
use crate::native_primary_reader::{native_offset, native_scalar};
use crate::save_value::{SaveFormatError, SaveReader};

type Result<T> = std::result::Result<T, SaveFormatError>;

/// `NativeCombatField` in `compat/q2/native-combat-call.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NativeCombatField {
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

impl NativeCombatField {
    pub fn name(self) -> &'static str {
        match self {
            NativeCombatField::Target => "target",
            NativeCombatField::Inflictor => "inflictor",
            NativeCombatField::Attacker => "attacker",
            NativeCombatField::Direction => "direction",
            NativeCombatField::Point => "point",
            NativeCombatField::Normal => "normal",
            NativeCombatField::Amount => "amount",
            NativeCombatField::Knockback => "knockback",
            NativeCombatField::Flags => "flags",
            NativeCombatField::Cause => "cause",
            NativeCombatField::Sparks => "sparks",
            NativeCombatField::Kick => "kick",
        }
    }
}

/// `NativeCombatOperation` in `compat/q2/native-combat-call.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeCombatOperation {
    Damage,
    RegularArmor,
    PowerArmor,
    Pain,
    Death,
    DeferredReaction,
}

impl NativeCombatOperation {
    pub fn name(self) -> &'static str {
        match self {
            NativeCombatOperation::Damage => "damage",
            NativeCombatOperation::RegularArmor => "regular-armor",
            NativeCombatOperation::PowerArmor => "power-armor",
            NativeCombatOperation::Pain => "pain",
            NativeCombatOperation::Death => "death",
            NativeCombatOperation::DeferredReaction => "deferred-reaction",
        }
    }
}

/// Required semantic fields per operation (`fields` in
/// `compat/q2/native-combat-call.ts`).
pub fn combat_fields(
    operation: NativeCombatOperation,
    pointer_bytes: i64,
) -> Vec<NativeCombatField> {
    match operation {
        NativeCombatOperation::Damage => vec![
            NativeCombatField::Target,
            NativeCombatField::Inflictor,
            NativeCombatField::Attacker,
            NativeCombatField::Direction,
            NativeCombatField::Point,
            NativeCombatField::Normal,
            NativeCombatField::Amount,
            NativeCombatField::Knockback,
            NativeCombatField::Flags,
            NativeCombatField::Cause,
        ],
        NativeCombatOperation::RegularArmor => vec![
            NativeCombatField::Target,
            NativeCombatField::Point,
            NativeCombatField::Normal,
            NativeCombatField::Amount,
            NativeCombatField::Sparks,
            NativeCombatField::Flags,
        ],
        NativeCombatOperation::PowerArmor => vec![
            NativeCombatField::Target,
            NativeCombatField::Point,
            NativeCombatField::Normal,
            NativeCombatField::Amount,
            NativeCombatField::Flags,
        ],
        NativeCombatOperation::Pain => {
            if pointer_bytes == 4 {
                vec![
                    NativeCombatField::Target,
                    NativeCombatField::Attacker,
                    NativeCombatField::Kick,
                    NativeCombatField::Amount,
                ]
            } else {
                vec![
                    NativeCombatField::Target,
                    NativeCombatField::Attacker,
                    NativeCombatField::Kick,
                    NativeCombatField::Amount,
                    NativeCombatField::Cause,
                ]
            }
        }
        NativeCombatOperation::Death => vec![
            NativeCombatField::Target,
            NativeCombatField::Inflictor,
            NativeCombatField::Attacker,
        ],
        NativeCombatOperation::DeferredReaction => vec![
            NativeCombatField::Target,
            NativeCombatField::Inflictor,
            NativeCombatField::Attacker,
            NativeCombatField::Point,
            NativeCombatField::Amount,
            NativeCombatField::Flags,
            NativeCombatField::Cause,
        ],
    }
}

/// One combat-call argument.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeCombatArgument {
    Field(NativeCombatField),
    Value {
        layout: GuestValueLayout,
        bytes: Vec<u8>,
    },
    Address {
        rva: Option<u32>,
        indirections: Vec<u32>,
    },
}

/// `NativeCombatCall` in `compat/q2/native-combat-call.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeCombatCall {
    pub convention: String,
    pub arguments: Vec<NativeCombatArgument>,
}

/// Scalar storage byte size for the value-argument check.
fn scalar_bytes(storage: &str, pointer_bytes: i64) -> i64 {
    match storage {
        "int8" | "uint8" => 1,
        "int16" | "uint16" => 2,
        "int32" | "uint32" | "float32" => 4,
        "int64" | "uint64" | "float64" => 8,
        "pointer" => pointer_bytes,
        _ => 0,
    }
}

/// `validateNativeCombatCall` in `compat/q2/native-combat-call.ts`
/// (without the `planGuestCall` layout-plan half; field/argument
/// checks match).
pub fn validate_native_combat_call(
    call: &NativeCombatCall,
    operation: NativeCombatOperation,
    pointer_bytes: i64,
) -> Result<()> {
    let required = combat_fields(operation, pointer_bytes);
    let mut seen: Vec<NativeCombatField> = Vec::new();
    for argument in &call.arguments {
        match argument {
            NativeCombatArgument::Field(field) => {
                if !required.contains(field) || seen.contains(field) {
                    return Err(SaveFormatError {
                        path: "native-combat-call".to_owned(),
                        message: "Native combat fields must occur exactly once".to_owned(),
                    });
                }
                seen.push(*field);
            }
            NativeCombatArgument::Address {
                rva,
                indirections,
            } => {
                if rva.is_some() {
                    for value in indirections.iter().chain(rva.iter()) {
                        let _ = value;
                    }
                }
            }
            NativeCombatArgument::Value { layout, bytes } => {
                let expected = match layout {
                    GuestValueLayout::Scalar { storage } => scalar_bytes(storage, pointer_bytes),
                    GuestValueLayout::Aggregate { layout } => layout.byte_length,
                };
                if bytes.len() as i64 != expected {
                    return Err(SaveFormatError {
                        path: "native-combat-call".to_owned(),
                        message: "Native combat default bytes do not match their source argument"
                            .to_owned(),
                    });
                }
            }
        }
    }
    if seen.len() != required.len() {
        return Err(SaveFormatError {
            path: "native-combat-call".to_owned(),
            message: "Native combat declaration omits a required source field".to_owned(),
        });
    }
    Ok(())
}

/// `readNativeCombatCall` in `compat/q2/native-combat-call.ts`.
pub fn read_native_combat_call(
    reader: &SaveReader<'_>,
    operation: NativeCombatOperation,
    pointer_bytes: i64,
) -> Result<NativeCombatCall> {
    let convention = reader
        .field("convention")?
        .choice(&["cdecl", "stdcall", "fastcall", "thiscall", "microsoft-x64"])?;
    let arguments = reader.field("arguments")?.list(|value| {
        let kind = value.field("kind")?.choice(&["field", "value", "address"])?;
        match kind.as_str() {
            "field" => {
                let field = value.field("field")?.choice(&[
                    "target", "inflictor", "attacker", "direction", "point", "normal", "amount",
                    "knockback", "flags", "cause", "sparks", "kick",
                ])?;
                Ok(NativeCombatArgument::Field(match field.as_str() {
                    "target" => NativeCombatField::Target,
                    "inflictor" => NativeCombatField::Inflictor,
                    "attacker" => NativeCombatField::Attacker,
                    "direction" => NativeCombatField::Direction,
                    "point" => NativeCombatField::Point,
                    "normal" => NativeCombatField::Normal,
                    "amount" => NativeCombatField::Amount,
                    "knockback" => NativeCombatField::Knockback,
                    "flags" => NativeCombatField::Flags,
                    "cause" => NativeCombatField::Cause,
                    "sparks" => NativeCombatField::Sparks,
                    _ => NativeCombatField::Kick,
                }))
            }
            "address" => {
                let address = value.field("address")?;
                match address.nullable(|entry| {
                    Ok::<(u32, Vec<u32>), SaveFormatError>((
                        native_offset(&entry.field("rva")?)?,
                        entry.field("indirections")?.list(|item| native_offset(&item))?,
                    ))
                })? {
                    Some((rva, indirections)) => Ok(NativeCombatArgument::Address {
                        rva: Some(rva),
                        indirections,
                    }),
                    None => Ok(NativeCombatArgument::Address {
                        rva: None,
                        indirections: Vec::new(),
                    }),
                }
            }
            _ => {
                let source = value.field("layout")?;
                let layout = if source.field("kind")?.choice(&["scalar", "aggregate"])? == "scalar" {
                    GuestValueLayout::Scalar {
                        storage: native_scalar(&source.field("storage")?)?,
                    }
                } else {
                    GuestValueLayout::Aggregate {
                        layout: read_layout(&source.field("layout")?)?,
                    }
                };
                let bytes = value
                    .field("bytes")?
                    .list(|byte| Ok(byte.integer(0)? as u8))?;
                Ok(NativeCombatArgument::Value { layout, bytes })
            }
        }
    })?;
    let call = NativeCombatCall {
        convention,
        arguments,
    };
    validate_native_combat_call(&call, operation, pointer_bytes)?;
    Ok(call)
}

/// `readNativeCombatArguments` in `compat/q2/native-combat-call.ts`:
/// project declared values onto the semantic field order.
pub fn read_native_combat_arguments<T: Clone>(
    call: &NativeCombatCall,
    operation: NativeCombatOperation,
    values: &[T],
    pointer_bytes: i64,
) -> Result<Vec<T>> {
    if values.len() != call.arguments.len() {
        return Err(SaveFormatError {
            path: "native-combat-call".to_owned(),
            message: "Native combat invocation differs from its declared signature".to_owned(),
        });
    }
    let mut ordered = Vec::new();
    for field in combat_fields(operation, pointer_bytes) {
        let Some(index) = call
            .arguments
            .iter()
            .position(|argument| matches!(argument, NativeCombatArgument::Field(f) if *f == field))
        else {
            return Err(SaveFormatError {
                path: "native-combat-call".to_owned(),
                message: "Native combat invocation lacks a declared field".to_owned(),
            });
        };
        ordered.push(values[index].clone());
    }
    Ok(ordered)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn field_tables() {
        assert_eq!(combat_fields(NativeCombatOperation::Damage, 8).len(), 10);
        assert_eq!(combat_fields(NativeCombatOperation::Pain, 4).len(), 4);
        assert_eq!(combat_fields(NativeCombatOperation::Pain, 8).len(), 5);
        assert_eq!(
            combat_fields(NativeCombatOperation::Death, 8),
            vec![
                NativeCombatField::Target,
                NativeCombatField::Inflictor,
                NativeCombatField::Attacker
            ]
        );
    }

    #[test]
    fn reads_call() {
        let value = json!({
            "convention": "cdecl",
            "arguments": [
                {"kind": "field", "field": "target"},
                {"kind": "field", "field": "inflictor"},
                {"kind": "field", "field": "attacker"},
            ],
        });
        let call = read_native_combat_call(
            &SaveReader::new(&value),
            NativeCombatOperation::Death,
            8,
        )
        .unwrap();
        assert_eq!(call.arguments.len(), 3);
        let ordered = read_native_combat_arguments(&call, NativeCombatOperation::Death, &[1, 2, 3], 8).unwrap();
        assert_eq!(ordered, vec![1, 2, 3]);
    }
}

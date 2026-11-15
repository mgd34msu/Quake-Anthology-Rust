// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod callback declarations.
//! Port of `src/content/mods/native-callbacks.ts`
//! (`readNativeModDeclaration`) and the `NativeMod*` shapes in
//! `src/contracts/native-mod-callbacks.ts`.

use crate::item_icon::{read_item_icon_declaration, SourceItemIcon};
use crate::mod_aux::{read_item_actions, SourceItemActionCalls};
use crate::mod_source::ModCallbackValue;
use crate::save_profiles::{read_digest, read_vector};
use crate::save_value::{namespaced, SaveFormatError, SaveReader};

pub const NATIVE_SCALARS: &[&str] = &[
    "int8", "uint8", "int16", "uint16", "int32", "uint32", "int64", "uint64", "float32", "float64",
];

/// `NativeModScalar`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeScalar {
    Int8,
    Uint8,
    Int16,
    Uint16,
    Int32,
    Uint32,
    Int64,
    Uint64,
    Float32,
    Float64,
}

impl NativeScalar {
    pub fn as_str(self) -> &'static str {
        [
            "int8", "uint8", "int16", "uint16", "int32", "uint32", "int64", "uint64", "float32", "float64",
        ][self as usize]
    }
}

pub fn native_scalar(reader: &SaveReader<'_>) -> Result<NativeScalar, SaveFormatError> {
    let kind = reader.choice(NATIVE_SCALARS)?;
    Ok(match kind.as_str() {
        "int8" => NativeScalar::Int8,
        "uint8" => NativeScalar::Uint8,
        "int16" => NativeScalar::Int16,
        "uint16" => NativeScalar::Uint16,
        "int32" => NativeScalar::Int32,
        "uint32" => NativeScalar::Uint32,
        "int64" => NativeScalar::Int64,
        "uint64" => NativeScalar::Uint64,
        "float32" => NativeScalar::Float32,
        _ => NativeScalar::Float64,
    })
}

pub fn native_scalar_or_void(reader: &SaveReader<'_>) -> Result<String, SaveFormatError> {
    let mut choices = NATIVE_SCALARS.to_vec();
    choices.push("void");
    reader.choice(&choices)
}

/// `NativeModAddress`
#[derive(Clone, Debug, PartialEq)]
pub struct NativeAddress {
    pub rva: i64,
    pub indirections: Vec<i64>,
}

fn native_address(reader: &SaveReader<'_>) -> Result<NativeAddress, SaveFormatError> {
    Ok(NativeAddress {
        rva: reader.field("rva")?.integer(0)?,
        indirections: reader.field("indirections")?.list(|value| value.integer(0))?,
    })
}

/// `NativeModEntry`
#[derive(Clone, Debug, PartialEq)]
pub enum NativeEntry {
    Export { name: String },
    Rva { rva: i64 },
}

fn native_entry(reader: &SaveReader<'_>) -> Result<NativeEntry, SaveFormatError> {
    if reader.field("kind")?.choice(&["export", "rva"])? == "export" {
        Ok(NativeEntry::Export { name: reader.field("name")?.string()? })
    } else {
        Ok(NativeEntry::Rva { rva: reader.field("rva")?.integer(0)? })
    }
}

fn native_value(reader: &SaveReader<'_>) -> Result<ModCallbackValue, SaveFormatError> {
    match reader.field("kind")?.choice(&["input", "float", "vector", "string"])?.as_str() {
        "input" => Ok(ModCallbackValue::Input {
            name: reader
                .field("name")?
                .choice(&[
                    "self",
                    "other",
                    "activator",
                    "attacker",
                    "inflictor",
                    "amount",
                    "damage-flags",
                    "regular-protection-scale",
                    "knockback",
                    "point",
                    "direction",
                    "normal",
                    "item",
                    "time",
                    "elapsed",
                    "result",
                    "view-angles",
                    "attack",
                    "jump",
                    "impulse",
                    "forward-move",
                    "side-move",
                    "up-move",
                    "pickup-count",
                    "pickup-has-count",
                    "pickup-dropped",
                ])?,
        }),
        "float" => Ok(ModCallbackValue::Float { value: reader.field("value")?.number()? }),
        "vector" => Ok(ModCallbackValue::Vector { value: read_vector(&reader.field("value")?)? }),
        _ => Ok(ModCallbackValue::Text { value: reader.field("value")?.string()? }),
    }
}

/// `NativeModValue`
#[derive(Clone, Debug, PartialEq)]
pub enum NativeValue {
    Scalar { kind: NativeScalar, value: ModCallbackValue },
    Vector { value: ModCallbackValue },
    Text { value: ModCallbackValue },
    Actor { record: String, input: String },
    Client { input: String },
    Userinfo { input: String },
    UserCommand,
    Time { input: String, units: String, encoding: NativeScalar },
    Address { value: Option<NativeAddress> },
}

fn native_argument(reader: &SaveReader<'_>) -> Result<NativeValue, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&[
        "int8",
        "uint8",
        "int16",
        "uint16",
        "int32",
        "uint32",
        "int64",
        "uint64",
        "float32",
        "float64",
        "vector",
        "string",
        "actor",
        "client",
        "userinfo",
        "time",
        "address",
        "user-command",
    ])?;
    match kind.as_str() {
        "user-command" => Ok(NativeValue::UserCommand),
        "client" | "userinfo" => {
            let input = reader.field("input")?.choice(&["self", "other", "activator", "attacker", "inflictor"])?;
            if kind == "client" {
                Ok(NativeValue::Client { input })
            } else {
                Ok(NativeValue::Userinfo { input })
            }
        }
        "actor" => Ok(NativeValue::Actor {
            record: reader.field("record")?.string()?,
            input: reader.field("input")?.choice(&["self", "other", "activator", "attacker", "inflictor"])?,
        }),
        "time" => Ok(NativeValue::Time {
            input: reader.field("input")?.choice(&["time", "elapsed"])?,
            units: reader.field("units")?.choice(&["seconds", "milliseconds"])?,
            encoding: native_scalar(&reader.field("encoding")?)?,
        }),
        "address" => Ok(NativeValue::Address {
            value: reader.field("value")?.nullable(|inner| native_address(&inner))?,
        }),
        "vector" => Ok(NativeValue::Vector { value: native_value(&reader.field("value")?)? }),
        "string" => Ok(NativeValue::Text { value: native_value(&reader.field("value")?)? }),
        other => Ok(NativeValue::Scalar {
            kind: match other {
                "int8" => NativeScalar::Int8,
                "uint8" => NativeScalar::Uint8,
                "int16" => NativeScalar::Int16,
                "uint16" => NativeScalar::Uint16,
                "int32" => NativeScalar::Int32,
                "uint32" => NativeScalar::Uint32,
                "int64" => NativeScalar::Int64,
                "uint64" => NativeScalar::Uint64,
                "float32" => NativeScalar::Float32,
                _ => NativeScalar::Float64,
            },
            value: native_value(&reader.field("value")?)?,
        }),
    }
}

/// Call entry (export/rva or game-export).
#[derive(Clone, Debug, PartialEq)]
pub enum NativeCallEntry {
    Entry(NativeEntry),
    GameExport { name: String },
}

/// `NativeModSourceCall`
#[derive(Clone, Debug, PartialEq)]
pub struct NativeSourceCall {
    pub entry: NativeCallEntry,
    pub arguments: Vec<NativeValue>,
    pub globals: Vec<(NativeAddress, NativeValue)>,
    pub returns: String,
    pub skips: Option<Vec<(i64, i64)>>,
}

pub fn read_native_source_call(reader: &SaveReader<'_>) -> Result<NativeSourceCall, SaveFormatError> {
    let entry_field = reader.field("entry")?;
    let entry = if entry_field.field("kind")?.string()? == "game-export" {
        NativeCallEntry::GameExport { name: entry_field.field("name")?.string()? }
    } else {
        NativeCallEntry::Entry(native_entry(&entry_field)?)
    };
    let skips_field = reader.field("skips")?;
    let skips = if skips_field.raw().is_none() {
        None
    } else {
        Some(skips_field.list(|region| {
            Ok((region.field("entry")?.integer(0)?, region.field("join")?.integer(0)?))
        })?)
    };
    Ok(NativeSourceCall {
        entry,
        arguments: reader.field("arguments")?.list(|entry| native_argument(&entry))?,
        globals: reader.field("globals")?.list(|global| {
            Ok((native_address(&global.field("address")?)?, native_argument(&global.field("value")?)?))
        })?,
        returns: native_scalar_or_void(&reader.field("returns")?)?,
        skips,
    })
}

/// `NativeModInputOutput`
#[derive(Clone, Debug, PartialEq)]
pub enum NativeInputOutput {
    Field { record: String, offset: i64 },
    Handler { entry: NativeEntry, arguments: Vec<NativeValue>, inputs: Vec<String> },
}

fn native_input_output(reader: &SaveReader<'_>) -> Result<NativeInputOutput, SaveFormatError> {
    if reader.field("kind")?.choice(&["field", "handler"])? == "field" {
        Ok(NativeInputOutput::Field { record: reader.field("record")?.string()?, offset: reader.field("offset")?.integer(0)? })
    } else {
        Ok(NativeInputOutput::Handler {
            entry: native_entry(&reader.field("entry")?)?,
            arguments: reader.field("arguments")?.list(|entry| native_argument(&entry))?,
            inputs: reader.field("inputs")?.list(|value| {
                value.choice(&["attack", "jump", "impulse", "forward-move", "side-move", "up-move"])
            })?,
        })
    }
}

/// `ModCallbackBinding` (shared with the QVM reader's stage rules).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeBinding {
    pub id: String,
    pub operation: String,
    pub stage: String,
    pub result: Option<String>,
}

fn native_binding(reader: &SaveReader<'_>) -> Result<NativeBinding, SaveFormatError> {
    let id = namespaced(&reader.field("id")?)?;
    let operation = reader.field("operation")?.choice(&[
        "damage",
        "inventory.give",
        "inventory.consume",
        "actor.think",
        "actor.touch",
        "actor.use",
        "actor.pain",
        "actor.die",
    ])?;
    match reader.field("stage")?.choice(&["observe", "transform", "replace"])?.as_str() {
        "observe" => Ok(NativeBinding { id, operation, stage: "observe".to_string(), result: None }),
        "transform" => {
            if operation == "damage" {
                Ok(NativeBinding {
                    id,
                    operation,
                    stage: "transform".to_string(),
                    result: Some(reader.field("result")?.choice(&["amount", "knockback"])?),
                })
            } else if operation == "inventory.give" || operation == "inventory.consume" {
                Ok(NativeBinding {
                    id,
                    operation,
                    stage: "transform".to_string(),
                    result: Some(reader.field("result")?.literal_string("amount")?),
                })
            } else {
                reader.fail("actor callbacks support observation or replacement")
            }
        }
        _ => {
            if operation == "damage" || operation == "inventory.give" || operation == "inventory.consume" {
                reader.fail("only actor callbacks support replacement")
            } else {
                Ok(NativeBinding {
                    id,
                    operation,
                    stage: "replace".to_string(),
                    result: Some(reader.field("result")?.literal_string("boolean")?),
                })
            }
        }
    }
}

/// `NativeModCallback`
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModCallback {
    pub binding: NativeBinding,
    pub call: NativeSourceCall,
}

/// `NativeModActorField`
#[derive(Clone, Debug, PartialEq)]
pub enum NativeActorField {
    Address { offset: i64, value: Option<NativeAddress> },
    Team { offset: i64, encoding: NativeScalar, values: Vec<quake_contracts::source_match::SourceTeamValue> },
    Score { offset: i64, encoding: NativeScalar },
    Health { offset: i64, encoding: NativeScalar },
    Inventory { offset: i64, encoding: NativeScalar, item: String },
    InventoryCapacity { offset: i64, encoding: NativeScalar, item: String },
    Record { offset: i64, record: String },
    Constant { offset: i64, encoding: NativeScalar, value: f64 },
    ConstantVector { offset: i64, value: (f64, f64, f64) },
    Private { offset: i64, byte_length: i64 },
    Plain { offset: i64, binding: String },
}

fn native_field(reader: &SaveReader<'_>) -> Result<NativeActorField, SaveFormatError> {
    let offset = reader.field("offset")?.integer(0)?;
    let binding = reader.field("binding")?.choice(&[
        "health",
        "inventory",
        "inventory-capacity",
        "origin",
        "velocity",
        "angles",
        "bounds-min",
        "bounds-max",
        "record",
        "constant",
        "constant-vector",
        "private",
        "address",
        "team",
        "score",
    ])?;
    match binding.as_str() {
        "address" => Ok(NativeActorField::Address {
            offset,
            value: reader.field("value")?.nullable(|inner| native_address(&inner))?,
        }),
        "team" => Ok(NativeActorField::Team {
            offset,
            encoding: native_scalar(&reader.field("encoding")?)?,
            values: crate::mod_match::read_source_team_values(&reader.field("values")?)?,
        }),
        "score" => Ok(NativeActorField::Score { offset, encoding: native_scalar(&reader.field("encoding")?)? }),
        "health" => Ok(NativeActorField::Health { offset, encoding: native_scalar(&reader.field("encoding")?)? }),
        "inventory" => Ok(NativeActorField::Inventory {
            offset,
            encoding: native_scalar(&reader.field("encoding")?)?,
            item: namespaced(&reader.field("item")?)?,
        }),
        "inventory-capacity" => Ok(NativeActorField::InventoryCapacity {
            offset,
            encoding: native_scalar(&reader.field("encoding")?)?,
            item: namespaced(&reader.field("item")?)?,
        }),
        "record" => Ok(NativeActorField::Record { offset, record: reader.field("record")?.string()? }),
        "constant" => Ok(NativeActorField::Constant {
            offset,
            encoding: native_scalar(&reader.field("encoding")?)?,
            value: reader.field("value")?.number()?,
        }),
        "constant-vector" => Ok(NativeActorField::ConstantVector { offset, value: read_vector(&reader.field("value")?)? }),
        "private" => Ok(NativeActorField::Private { offset, byte_length: reader.field("byteLength")?.integer(1)? }),
        other => Ok(NativeActorField::Plain { offset, binding: other.to_string() }),
    }
}

/// `NativeModArmorField`
#[derive(Clone, Debug, PartialEq)]
pub struct NativeArmorField {
    pub record: String,
    pub offset: i64,
    pub encoding: NativeScalar,
}

fn native_armor_field(reader: &SaveReader<'_>) -> Result<NativeArmorField, SaveFormatError> {
    Ok(NativeArmorField {
        record: reader.field("record")?.string()?,
        offset: reader.field("offset")?.integer(0)?,
        encoding: native_scalar(&reader.field("encoding")?)?,
    })
}

/// `NativeModArmorSelection`
#[derive(Clone, Debug, PartialEq)]
pub enum NativeArmorSelection {
    Positive { field: NativeArmorField },
    Enum { field: NativeArmorField, value: f64, none: f64 },
}

fn native_armor_selection(reader: &SaveReader<'_>) -> Result<NativeArmorSelection, SaveFormatError> {
    let field = native_armor_field(&reader.field("field")?)?;
    if reader.field("kind")?.choice(&["positive", "enum"])? == "positive" {
        Ok(NativeArmorSelection::Positive { field })
    } else {
        Ok(NativeArmorSelection::Enum { field, value: reader.field("value")?.number()?, none: reader.field("none")?.number()? })
    }
}

/// `NativeModPowerArmorItem`
#[derive(Clone, Debug, PartialEq)]
pub struct NativePowerArmorItem {
    pub item: String,
    pub kind: String,
    pub selection: NativeArmorSelection,
    pub cells: NativeArmorField,
    pub enabled: Option<(NativeArmorField, i64)>,
}

fn native_power_armor_item(reader: &SaveReader<'_>) -> Result<NativePowerArmorItem, SaveFormatError> {
    Ok(NativePowerArmorItem {
        item: namespaced(&reader.field("item")?)?,
        kind: reader.field("kind")?.choice(&["screen", "shield"])?,
        selection: native_armor_selection(&reader.field("selection")?)?,
        cells: native_armor_field(&reader.field("cells")?)?,
        enabled: reader.field("enabled")?.nullable(|value| {
            Ok((native_armor_field(&value.field("field")?)?, value.field("mask")?.integer(1)?))
        })?,
    })
}

/// `NativeModRegularArmorItem`
#[derive(Clone, Debug, PartialEq)]
pub struct NativeRegularArmorItem {
    pub item: Option<String>,
    pub selection: NativeArmorSelection,
    pub points: NativeArmorField,
}

fn native_regular_armor_item(reader: &SaveReader<'_>) -> Result<NativeRegularArmorItem, SaveFormatError> {
    Ok(NativeRegularArmorItem {
        item: reader.field("item")?.nullable(|field| namespaced(&field))?,
        selection: native_armor_selection(&reader.field("selection")?)?,
        points: native_armor_field(&reader.field("points")?)?,
    })
}

/// `NativeModArmor`
#[derive(Clone, Debug, PartialEq)]
pub enum NativeArmor {
    None,
    Q2 {
        regular: Vec<(String, NativeArmorSelection, NativeArmorField, f64, f64)>,
        power: Vec<NativePowerArmorItem>,
    },
    Source {
        regular: Vec<NativeRegularArmorItem>,
        power: Vec<NativePowerArmorItem>,
    },
}

fn native_armor(reader: &SaveReader<'_>) -> Result<NativeArmor, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["none", "q2", "source"])?;
    match kind.as_str() {
        "none" => Ok(NativeArmor::None),
        "source" => Ok(NativeArmor::Source {
            regular: reader.field("regular")?.list(|entry| native_regular_armor_item(&entry))?,
            power: reader.field("power")?.list(|entry| native_power_armor_item(&entry))?,
        }),
        _ => Ok(NativeArmor::Q2 {
            regular: reader.field("regular")?.list(|value| {
                Ok((
                    namespaced(&value.field("item")?)?,
                    native_armor_selection(&value.field("selection")?)?,
                    native_armor_field(&value.field("points")?)?,
                    value.field("normalProtection")?.number()?,
                    value.field("energyProtection")?.number()?,
                ))
            })?,
            power: reader.field("power")?.list(|entry| native_power_armor_item(&entry))?,
        }),
    }
}

/// `NativeModRegionLocation`
#[derive(Clone, Debug, PartialEq)]
pub enum NativeRegionLocation {
    Register { register: String, storage: String },
    Simd { index: i64, offset: i64, storage: NativeScalar },
    Stack { offset: i64, storage: String },
}

fn native_region_location(reader: &SaveReader<'_>) -> Result<NativeRegionLocation, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["register", "stack", "simd"])?;
    if kind == "simd" {
        return Ok(NativeRegionLocation::Simd {
            index: reader.field("index")?.integer(0)?,
            offset: reader.field("offset")?.integer(0)?,
            storage: native_scalar(&reader.field("storage")?)?,
        });
    }
    let storage_field = reader.field("storage")?;
    let storage = if matches!(storage_field.raw(), Some(serde_json::Value::String(text)) if text == "pointer") {
        "pointer".to_string()
    } else {
        native_scalar(&storage_field)?.as_str().to_string()
    };
    if kind == "stack" {
        Ok(NativeRegionLocation::Stack { offset: reader.field("offset")?.integer(0)?, storage })
    } else {
        Ok(NativeRegionLocation::Register {
            register: reader.field("register")?.choice(&[
                "rax", "rcx", "rdx", "rbx", "rbp", "rsi", "rdi", "r8", "r9", "r10", "r11", "r12", "r13", "r14", "r15",
            ])?,
            storage,
        })
    }
}

/// Protection absorb call.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeProtectionAbsorb {
    SourceCall { call: NativeSourceCall },
    SourceRegion {
        call: NativeSourceCall,
        frame: (i64, i64, i64, i64),
        entry: i64,
        join: i64,
        result: NativeRegionLocation,
        inputs: Vec<(NativeRegionLocation, NativeValue)>,
    },
    Q2 { entry: NativeEntry, flags: String, globals: Option<Vec<(NativeAddress, NativeValue)>>, sparks: Option<i64> },
}

fn native_protection_absorb(
    absorb: &SaveReader<'_>,
    channel: &str,
    legacy: bool,
) -> Result<NativeProtectionAbsorb, SaveFormatError> {
    let abi = absorb.field("abi")?.choice(&["q2-check-power-armor", "q2-check-armor", "source-call", "source-region"])?;
    if abi == "source-call" || abi == "source-region" {
        if legacy {
            return absorb.fail("Legacy powered protection requires its original Q2 ABI");
        }
        let call = read_native_source_call(&absorb.field("call")?)?;
        if abi == "source-call" {
            return Ok(NativeProtectionAbsorb::SourceCall { call });
        }
        let frame = absorb.field("frame")?;
        return Ok(NativeProtectionAbsorb::SourceRegion {
            call,
            frame: (
                frame.field("entry")?.integer(0)?,
                frame.field("exit")?.integer(0)?,
                frame.field("stackBytes")?.integer(0)?,
                frame.field("argumentBytes")?.integer(0)?,
            ),
            entry: absorb.field("entry")?.integer(0)?,
            join: absorb.field("join")?.integer(0)?,
            result: native_region_location(&absorb.field("result")?)?,
            inputs: absorb.field("inputs")?.list(|value| {
                Ok((
                    native_region_location(&value.field("target")?)?,
                    native_argument(&value.field("value")?)?,
                ))
            })?,
        });
    }
    let globals_field = absorb.field("globals")?;
    let globals = if globals_field.raw().is_none() {
        None
    } else {
        Some(globals_field.list(|global| {
            Ok((native_address(&global.field("address")?)?, native_argument(&global.field("value")?)?))
        })?)
    };
    if channel == "regular" {
        if abi != "q2-check-armor" {
            return absorb.fail("Regular protection requires its original regular armor ABI");
        }
        return Ok(NativeProtectionAbsorb::Q2 {
            entry: native_entry(&absorb.field("entry")?)?,
            flags: absorb.field("flags")?.choice(&["q2-classic", "q2-rerelease"])?,
            globals,
            sparks: Some(absorb.field("sparks")?.integer(0)?),
        });
    }
    if abi != "q2-check-power-armor" {
        return absorb.fail("Powered protection requires its original power armor ABI");
    }
    Ok(NativeProtectionAbsorb::Q2 {
        entry: native_entry(&absorb.field("entry")?)?,
        flags: absorb.field("flags")?.choice(&["q2-classic", "q2-rerelease"])?,
        globals,
        sparks: None,
    })
}

/// `NativeModProtectionDefinition`
#[derive(Clone, Debug, PartialEq)]
pub enum NativeProtection {
    Regular {
        id: String,
        admission: Option<(String, Option<String>)>,
        storage: Vec<NativeRegularArmorItem>,
        absorb: NativeProtectionAbsorb,
    },
    Powered {
        id: String,
        admission: Option<(String, Option<String>)>,
        storage: Vec<NativePowerArmorItem>,
        absorb: NativeProtectionAbsorb,
    },
}

fn native_protection(reader: &SaveReader<'_>, legacy: bool) -> Result<NativeProtection, SaveFormatError> {
    let channel = if legacy {
        "powered".to_string()
    } else {
        reader.field("channel")?.choice(&["regular", "powered"])?
    };
    let absorb = reader.field("absorb")?;
    let admission_field = reader.field("admission")?;
    let admission = if admission_field.raw().is_none() {
        None
    } else {
        let kind = admission_field.field("kind")?.choice(&["claim", "replace-current-primary", "replace-primary"])?;
        let owner = if kind == "replace-primary" {
            Some(namespaced(&admission_field.field("owner")?)?)
        } else {
            None
        };
        Some((kind, owner))
    };
    let id = reader.field("id")?.string()?;
    let parsed_absorb = native_protection_absorb(&absorb, &channel, legacy)?;
    if channel == "regular" {
        Ok(NativeProtection::Regular {
            id,
            admission,
            storage: reader.field("storage")?.list(|entry| native_regular_armor_item(&entry))?,
            absorb: parsed_absorb,
        })
    } else {
        Ok(NativeProtection::Powered {
            id,
            admission,
            storage: reader.field("storage")?.list(|entry| native_power_armor_item(&entry))?,
            absorb: parsed_absorb,
        })
    }
}

fn native_protections(reader: &SaveReader<'_>) -> Result<Vec<NativeProtection>, SaveFormatError> {
    let current = reader.field("protection")?;
    let legacy = reader.field("poweredProtection")?;
    if current.raw().is_some() && legacy.raw().is_some() {
        return current.fail("Protection declarations cannot mix legacy and current layouts");
    }
    if current.raw().is_some() {
        current.list(|entry| native_protection(&entry, false))
    } else if legacy.raw().is_some() {
        Ok(vec![native_protection(&legacy, true)?])
    } else {
        Ok(vec![])
    }
}

// ---------------------------------------------------------------------------
// Source actors
// ---------------------------------------------------------------------------

/// `NativeModCombat`
#[derive(Clone, Debug, PartialEq)]
pub struct NativeCombat {
    pub damage_entry: NativeEntry,
    pub damage_abi: String,
    pub causes_game: Option<String>,
    pub health: (i64, NativeScalar),
    pub mass: (i64, NativeScalar),
    pub takedamage: (i64, NativeScalar),
    pub flags: (i64, NativeScalar, i64, i64),
    pub armor: NativeArmor,
    pub deferred: Option<NativeDeferred>,
}

/// `NativeModDeferredDamage`
#[derive(Clone, Debug, PartialEq)]
pub struct NativeDeferred {
    pub process: NativeEntry,
    pub attacker: i64,
    pub inflictor: i64,
    pub blood: (i64, NativeScalar),
    pub knockback: (i64, NativeScalar),
    pub point: i64,
    pub mod_: i64,
    pub receipt: i64,
}

/// `NativeModSourceActors`
#[derive(Clone, Debug, PartialEq)]
pub struct NativeSourceActors {
    pub allocate: NativeEntry,
    pub release: NativeEntry,
    pub update_entry: NativeEntry,
    pub update_returns: String,
    pub frame_seconds: f64,
    pub clock: Vec<(NativeAddress, String, NativeScalar, String)>,
    pub callbacks: Option<(String, Option<i64>, Option<i64>, Option<i64>)>,
    pub combat: Option<NativeCombat>,
    pub field_velocity: i64,
    pub field_ground: i64,
    pub field_use: Option<i64>,
    pub field_think: i64,
    pub nextthink: (i64, NativeScalar, String),
}

fn native_scalar_field(reader: &SaveReader<'_>) -> Result<(i64, NativeScalar), SaveFormatError> {
    Ok((reader.field("offset")?.integer(0)?, native_scalar(&reader.field("encoding")?)?))
}

fn native_source_actors(reader: &SaveReader<'_>) -> Result<NativeSourceActors, SaveFormatError> {
    let fields = reader.field("fields")?;
    let nextthink = fields.field("nextthink")?;
    let update = reader.field("update")?;
    let callbacks_field = reader.field("callbacks")?;
    let callbacks = if callbacks_field.raw().is_none() {
        None
    } else {
        Some((
            callbacks_field.field("abi")?.choice(&["q2-classic", "q2-rerelease"])?,
            callbacks_field.field("touch")?.nullable(|value| value.integer(0))?,
            callbacks_field.field("pain")?.nullable(|value| value.integer(0))?,
            callbacks_field.field("die")?.nullable(|value| value.integer(0))?,
        ))
    };
    let combat_field = reader.field("combat")?;
    let combat = if combat_field.raw().is_none() {
        None
    } else {
        let causes = combat_field.field("causes")?;
        let causes_game = if causes.field("edition")?.choice(&["classic", "rerelease"])? == "classic" {
            Some(causes.field("game")?.choice(&["base", "xatrix", "rogue", "ctf"])?)
        } else {
            None
        };
        let damage = combat_field.field("damage")?;
        let flags = combat_field.field("flags")?;
        let deferred_field = combat_field.field("deferred")?;
        let deferred = if deferred_field.raw().is_none() {
            None
        } else {
            Some(NativeDeferred {
                process: native_entry(&deferred_field.field("process")?)?,
                attacker: deferred_field.field("attacker")?.integer(0)?,
                inflictor: deferred_field.field("inflictor")?.integer(0)?,
                blood: native_scalar_field(&deferred_field.field("blood")?)?,
                knockback: native_scalar_field(&deferred_field.field("knockback")?)?,
                point: deferred_field.field("point")?.integer(0)?,
                mod_: deferred_field.field("mod")?.integer(0)?,
                receipt: deferred_field.field("receipt")?.integer(0)?,
            })
        };
        Some(NativeCombat {
            damage_entry: native_entry(&damage.field("entry")?)?,
            damage_abi: damage.field("abi")?.choice(&["q2-classic", "q2-rerelease"])?,
            causes_game,
            health: native_scalar_field(&combat_field.field("health")?)?,
            mass: native_scalar_field(&combat_field.field("mass")?)?,
            takedamage: native_scalar_field(&combat_field.field("takedamage")?)?,
            flags: (
                flags.field("offset")?.integer(0)?,
                native_scalar(&flags.field("encoding")?)?,
                flags.field("invulnerable")?.integer(0)?,
                flags.field("noKnockback")?.integer(0)?,
            ),
            armor: native_armor(&combat_field.field("armor")?)?,
            deferred,
        })
    };
    Ok(NativeSourceActors {
        allocate: native_entry(&reader.field("allocate")?)?,
        release: native_entry(&reader.field("release")?)?,
        update_entry: native_entry(&update.field("entry")?)?,
        update_returns: native_scalar_or_void(&update.field("returns")?)?,
        frame_seconds: reader.field("frameSeconds")?.number()?,
        clock: reader.field("clock")?.list(|value| {
            Ok((
                native_address(&value.field("address")?)?,
                value.field("input")?.choice(&["time", "frame"])?,
                native_scalar(&value.field("encoding")?)?,
                value.field("units")?.choice(&["seconds", "milliseconds"])?,
            ))
        })?,
        callbacks,
        combat,
        field_velocity: fields.field("velocity")?.integer(0)?,
        field_ground: fields.field("ground")?.integer(0)?,
        field_use: fields.field("use")?.nullable(|value| value.integer(0))?,
        field_think: fields.field("think")?.integer(0)?,
        nextthink: (
            nextthink.field("offset")?.integer(0)?,
            native_scalar(&nextthink.field("encoding")?)?,
            nextthink.field("units")?.choice(&["seconds", "milliseconds"])?,
        ),
    })
}

// ---------------------------------------------------------------------------
// Items
// ---------------------------------------------------------------------------

/// `NativeItemTest`
#[derive(Clone, Debug, PartialEq)]
pub enum NativeItemTest {
    Scalar { field: NativeArmorField, mask: Option<i64>, comparison: String, value: f64 },
    Pointer { field: (String, i64), value: Option<NativeAddress> },
}

fn native_item_pointer(reader: &SaveReader<'_>) -> Result<(String, i64), SaveFormatError> {
    Ok((reader.field("record")?.string()?, reader.field("offset")?.integer(0)?))
}

fn native_item_test(reader: &SaveReader<'_>) -> Result<NativeItemTest, SaveFormatError> {
    if reader.field("kind")?.choice(&["scalar", "pointer"])? == "pointer" {
        Ok(NativeItemTest::Pointer {
            field: native_item_pointer(&reader.field("field")?)?,
            value: reader.field("value")?.nullable(|inner| native_address(&inner))?,
        })
    } else {
        Ok(NativeItemTest::Scalar {
            field: native_armor_field(&reader.field("field")?)?,
            mask: reader.field("mask")?.nullable(|value| value.integer(0))?,
            comparison: reader.field("comparison")?.choice(&["equals", "at-most"])?,
            value: reader.field("value")?.number()?,
        })
    }
}

/// `NativeItemStorage`
#[derive(Clone, Debug, PartialEq)]
pub enum NativeItemStorage {
    Counter { field: NativeArmorField, item: String, capacity: NativeCapacityKind },
    Bits { field: NativeArmorField, private_mask: i64, items: Vec<(String, i64)> },
}

/// `NativeItemCapacity`
#[derive(Clone, Debug, PartialEq)]
pub enum NativeCapacityKind {
    Constant { value: f64 },
    Field { field: NativeArmorField },
    Source { address: NativeAddress, encoding: NativeScalar },
}

/// `NativeWeaponStage`
#[derive(Clone, Debug, PartialEq)]
pub struct NativeWeaponStage {
    pub dispatcher_entry: NativeEntry,
    pub dispatcher_record: String,
    pub dispatcher_argument: i64,
    pub dispatcher_arguments: i64,
    pub decisions: Vec<(i64, i64, Vec<(NativeArmorField, i64)>)>,
    pub committed_input: Option<Vec<Vec<NativeItemTest>>>,
    pub continuations: Vec<Vec<NativeItemTest>>,
    pub settled: Vec<Vec<NativeItemTest>>,
    pub selection_active: (String, i64),
    pub selection_pending: Option<(String, i64)>,
    pub selection_values: Vec<(String, NativeAddress, NativeSourceCall)>,
}

/// `NativeModItems`
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModItems {
    pub definitions: Vec<NativeItemDefinition>,
    pub storage: Vec<NativeItemStorage>,
    pub weapons: Option<NativeWeaponStage>,
}

/// One item definition.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeItemDefinition {
    Counter { item: String, label: String, icon: Option<SourceItemIcon>, admission: String, actions: Option<SourceItemActionCalls<NativeSourceCall>> },
    Weapon { item: String, label: String, icon: Option<SourceItemIcon>, admission: String, actions: Option<SourceItemActionCalls<NativeSourceCall>>, held: Option<crate::held_weapon_decl::HeldWeapon>, ammo: Option<String> },
}

fn native_items(reader: &SaveReader<'_>) -> Result<NativeModItems, SaveFormatError> {
    let tests = |reader: &SaveReader<'_>| -> Result<Vec<NativeItemTest>, SaveFormatError> {
        reader.list(|value| native_item_test(&value))
    };
    let weapons_field = reader.field("weapons")?;
    let weapons = if weapons_field.raw().is_none() {
        None
    } else {
        let dispatcher = weapons_field.field("dispatcher")?;
        let selection = weapons_field.field("selection")?;
        let committed_field = weapons_field.field("committedInput")?;
        Some(NativeWeaponStage {
            dispatcher_entry: native_entry(&dispatcher.field("entry")?)?,
            dispatcher_record: dispatcher.field("record")?.string()?,
            dispatcher_argument: dispatcher.field("argument")?.integer(0)?,
            dispatcher_arguments: dispatcher.field("arguments")?.integer(1)?,
            decisions: weapons_field.field("decisions")?.list(|value| {
                Ok((
                    value.field("entry")?.integer(0)?,
                    value.field("join")?.integer(0)?,
                    value.field("fields")?.list(|entry| {
                        Ok((native_armor_field(&entry.field("field")?)?, entry.field("clearMask")?.integer(1)?))
                    })?,
                ))
            })?,
            committed_input: if committed_field.raw().is_none() {
                None
            } else {
                Some(committed_field.list(|value| tests(&value))?)
            },
            continuations: weapons_field.field("continuations")?.list(|value| tests(&value))?,
            settled: weapons_field.field("settled")?.list(|value| tests(&value))?,
            selection_active: native_item_pointer(&selection.field("active")?)?,
            selection_pending: selection.field("pending")?.nullable(|inner| native_item_pointer(&inner))?,
            selection_values: selection.field("values")?.list(|value| {
                Ok((
                    namespaced(&value.field("item")?)?,
                    native_address(&value.field("address")?)?,
                    read_native_source_call(&value.field("request")?)?,
                ))
            })?,
        })
    };
    Ok(NativeModItems {
        definitions: reader.field("definitions")?.list(|value| {
            let item = namespaced(&value.field("item")?)?;
            let label = value.field("label")?.string()?;
            let icon_field = value.field("icon")?;
            let icon = icon_field.nullable(|inner| read_item_icon_declaration(&inner))?;
            let admission = value.field("admission")?.choice(&["add", "replace-primary"])?;
            let actions_field = value.field("actions")?;
            let actions = if actions_field.raw().is_none() {
                None
            } else {
                Some(read_item_actions(&actions_field, read_native_source_call)?)
            };
            if value.field("kind")?.choice(&["counter", "weapon"])? == "counter" {
                Ok(NativeItemDefinition::Counter { item, label, icon, admission, actions })
            } else {
                let held_field = value.field("held")?;
                let held = if held_field.raw().is_none() {
                    None
                } else {
                    let raw = held_field.raw().ok_or(SaveFormatError {
                        path: "held".to_string(),
                        message: "expected a held weapon declaration".to_string(),
                    })?;
                    Some(crate::held_weapon_decl::read_held_weapon_declaration(raw)?)
                };
                Ok(NativeItemDefinition::Weapon {
                    item,
                    label,
                    icon,
                    admission,
                    actions,
                    held,
                    ammo: value.field("ammo")?.nullable(|field| namespaced(&field))?,
                })
            }
        })?,
        storage: reader.field("storage")?.list(|value: SaveReader<'_>| {
            let field = native_armor_field(&value.field("field")?)?;
            if value.field("kind")?.choice(&["counter", "bits"])? == "bits" {
                return Ok(NativeItemStorage::Bits {
                    field,
                    private_mask: value.field("privateMask")?.integer(0)?,
                    items: value.field("items")?.list(|entry| {
                        Ok((namespaced(&entry.field("item")?)?, entry.field("mask")?.integer(1)?))
                    })?,
                });
            }
            let capacity = value.field("capacity")?;
            let capacity = match capacity.field("kind")?.choice(&["constant", "field", "source"])?.as_str() {
                "constant" => NativeCapacityKind::Constant { value: capacity.field("value")?.number()? },
                "field" => NativeCapacityKind::Field { field: native_armor_field(&capacity.field("field")?)? },
                _ => NativeCapacityKind::Source {
                    address: native_address(&capacity.field("address")?)?,
                    encoding: native_scalar(&capacity.field("encoding")?)?,
                },
            };
            Ok(NativeItemStorage::Counter { field, item: namespaced(&value.field("item")?)?, capacity })
        })?,
        weapons,
    })
}


// ---------------------------------------------------------------------------
// Top-level declaration
// ---------------------------------------------------------------------------

/// Client output declaration (native armor-field form).
pub type NativeClientOutput = crate::mod_aux::ModClientOutput<NativeArmorField, (String, i64)>;

/// `NativeModClients`
#[derive(Clone, Debug, PartialEq)]
pub struct NativeClients {
    pub outputs: Option<Vec<NativeClientOutput>>,
    pub maximum: i64,
    pub records: Vec<String>,
    pub admit: Vec<NativeAdmissionCall>,
    pub userinfo: Vec<NativeSourceCall>,
    pub disconnect: Vec<NativeSourceCall>,
    pub command: Vec<NativeSourceCall>,
    pub input: Option<Vec<crate::mod_aux::ModClientInput<NativeSourceCall, NativeInputOutput>>>,
    pub frame: Option<Vec<NativeSourceCall>>,
    pub end_frame: Option<Vec<NativeSourceCall>>,
    pub input_fields: Option<Vec<NativeInputField>>,
    pub pose: Option<(NativeArmorField, NativeArmorField, i64)>,
}

/// Admission call.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeAdmissionCall {
    pub call: NativeSourceCall,
    pub accepts: String,
}

/// `NativeModClientInputField`
#[derive(Clone, Debug, PartialEq)]
pub struct NativeInputField {
    pub record: String,
    pub offset: i64,
    pub value: NativeInputFieldValue,
}

/// Input field value (no address/string/user-command).
#[derive(Clone, Debug, PartialEq)]
pub enum NativeInputFieldValue {
    Scalar { kind: NativeScalar, value: ModCallbackValue },
    Vector { value: ModCallbackValue },
    Time { input: String, units: String, encoding: NativeScalar },
}

fn native_input_field(reader: &SaveReader<'_>) -> Result<NativeInputField, SaveFormatError> {
    let argument = native_argument(&reader.field("value")?)?;
    let value = match argument {
        NativeValue::Scalar { kind, value } => NativeInputFieldValue::Scalar { kind, value },
        NativeValue::Vector { value } => NativeInputFieldValue::Vector { value },
        NativeValue::Time { input, units, encoding } => NativeInputFieldValue::Time { input, units, encoding },
        _ => return reader.fail("Native input fields require scalar, vector or time values"),
    };
    Ok(NativeInputField {
        record: reader.field("record")?.string()?,
        offset: reader.field("offset")?.integer(0)?,
        value,
    })
}

fn native_clients(reader: &SaveReader<'_>) -> Result<NativeClients, SaveFormatError> {
    let outputs_field = reader.field("outputs")?;
    let outputs = if outputs_field.raw().is_none() {
        None
    } else {
        Some(crate::mod_aux::read_client_output_declarations(
            &outputs_field,
            native_armor_field,
            |value| Ok((value.field("record")?.string()?, value.field("offset")?.integer(0)?)),
        )?)
    };
    let input_field = reader.field("input")?;
    let input = if input_field.raw().is_none() {
        None
    } else {
        Some(crate::mod_aux::read_mod_client_input(
            &input_field,
            read_native_source_call,
            Some(native_input_output),
        )?)
    };
    let pose_field = reader.field("pose")?;
    let pose = if pose_field.raw().is_none() {
        None
    } else {
        Some((
            native_armor_field(&pose_field.field("viewHeight")?)?,
            native_armor_field(&pose_field.field("crouched")?.field("field")?)?,
            pose_field.field("crouched")?.field("mask")?.integer(1)?,
        ))
    };
    let input_fields_field = reader.field("inputFields")?;
    let input_fields = if input_fields_field.raw().is_none() {
        None
    } else {
        Some(input_fields_field.list(|entry| native_input_field(&entry))?)
    };
    let frame_field = reader.field("frame")?;
    let end_frame_field = reader.field("endFrame")?;
    Ok(NativeClients {
        outputs,
        maximum: reader.field("maximum")?.integer(1)?,
        records: reader.field("records")?.list(|value| value.string())?,
        admit: reader.field("admit")?.list(|entry| {
            Ok(NativeAdmissionCall {
                call: read_native_source_call(&entry)?,
                accepts: entry.field("accepts")?.choice(&["always", "nonzero"])?,
            })
        })?,
        userinfo: reader.field("userinfo")?.list(|entry| read_native_source_call(&entry))?,
        disconnect: reader.field("disconnect")?.list(|entry| read_native_source_call(&entry))?,
        command: reader.field("command")?.list(|entry| read_native_source_call(&entry))?,
        input,
        frame: if frame_field.raw().is_none() {
            None
        } else {
            Some(frame_field.list(|entry| read_native_source_call(&entry))?)
        },
        end_frame: if end_frame_field.raw().is_none() {
            None
        } else {
            Some(end_frame_field.list(|entry| read_native_source_call(&entry))?)
        },
        input_fields,
        pose,
    })
}

/// `NativeModPickup` (rule + context)
#[derive(Clone, Debug, PartialEq)]
pub struct NativePickup {
    pub rule: crate::mod_aux::ModPickupRule<NativeSourceCall>,
    pub context: Vec<(String, i64, NativePickupValue)>,
}

/// Pickup context value.
#[derive(Clone, Debug, PartialEq)]
pub enum NativePickupValue {
    Scalar { kind: NativeScalar, value: ModCallbackValue },
    Vector { value: ModCallbackValue },
    Time { input: String, units: String, encoding: NativeScalar },
    Address { value: Option<NativeAddress> },
}

/// `NativeModDeclaration`
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModDeclaration {
    pub version: i64,
    pub program_path: String,
    pub program_digest: String,
    pub target_api: String,
    pub target_api_version: i64,
    pub client_presentation: Option<(String, String)>,
    pub source_actors: Option<NativeSourceActors>,
    pub protection: Option<Vec<NativeProtection>>,
    pub pickups: Option<Vec<NativePickup>>,
    pub items: Option<NativeModItems>,
    pub clients: Option<NativeClients>,
    pub cvars: Vec<(String, String)>,
    pub spawn_entities: Option<String>,
    pub actor_records: Vec<NativeActorRecord>,
    pub entity_record: Option<String>,
    pub objectives: Option<Vec<quake_contracts::source_match::SourceObjectiveDeclaration<NativeObjectiveStorage, NativeAddress, NativeSourceCall>>>,
    pub initialize: Vec<NativeSourceCall>,
    pub project: Vec<NativeSourceCall>,
    pub release_calls: Vec<NativeSourceCall>,
    pub callbacks: Vec<NativeModCallback>,
}

/// `NativeModActorRecord`
#[derive(Clone, Debug, PartialEq)]
pub struct NativeActorRecord {
    pub id: String,
    pub base: NativeActorBase,
    pub stride: i64,
    pub first_slot: i64,
    pub capacity: i64,
    pub fields: Vec<NativeActorField>,
}

/// Record base.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeActorBase {
    Entities,
    Clients,
    Address(NativeAddress),
}

/// Objective storage.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeObjectiveStorage {
    pub address: NativeAddress,
    pub encoding: NativeScalar,
}

fn native_objective_storage(reader: &SaveReader<'_>) -> Result<NativeObjectiveStorage, SaveFormatError> {
    Ok(NativeObjectiveStorage {
        address: native_address(&reader.field("address")?)?,
        encoding: native_scalar(&reader.field("encoding")?)?,
    })
}

/// `readNativeModDeclaration`
/// `readNativeModCallbacks`: UTF-8 JSON bytes through the declaration reader.
pub fn read_native_mod_callbacks(bytes: &[u8]) -> Result<NativeModDeclaration, SaveFormatError> {
    let text = std::str::from_utf8(bytes).map_err(|_| SaveFormatError {
        path: String::new(),
        message: "expected UTF-8 JSON".to_string(),
    })?;
    let value: serde_json::Value = serde_json::from_str(text).map_err(|_| SaveFormatError {
        path: String::new(),
        message: "expected JSON".to_string(),
    })?;
    let reader = SaveReader::with_path(&value, "");
    read_native_mod_declaration(&reader)
}

pub fn read_native_mod_declaration(reader: &SaveReader<'_>) -> Result<NativeModDeclaration, SaveFormatError> {
    let program = reader.field("program")?;
    let target = reader.field("target")?;
    let api = target.field("api")?;
    let abi = target.field("abi")?;
    let target_api = api.field("kind")?.choice(&["q2-classic-game", "q2-rerelease-game"])?;
    let target_api_version = if target_api == "q2-classic-game" {
        api.field("version")?.literal_i64(3)?;
        abi.field("kind")?.literal_string("windows-i386")?;
        abi.field("image")?.literal_string("pe32")?;
        abi.field("pointerBytes")?.literal_i64(4)?;
        abi.field("call")?.literal_string("cdecl")?;
        3
    } else {
        api.field("version")?.literal_i64(2023)?;
        abi.field("kind")?.literal_string("windows-x86-64")?;
        abi.field("image")?.literal_string("pe32+")?;
        abi.field("pointerBytes")?.literal_i64(8)?;
        abi.field("call")?.literal_string("microsoft-x64")?;
        2023
    };
    let program_path = {
        let raw = program.field("path")?.string()?;
        quake_content::paths::normalize_resource_path(&raw).map_err(|message| SaveFormatError {
            path: "mod.program.path".to_string(),
            message,
        })?
    };
    let client_presentation_field = reader.field("clientPresentation")?;
    let client_presentation = if client_presentation_field.raw().is_none() {
        None
    } else {
        Some((
            client_presentation_field.field("hud")?.choice(&["none", "layout-overlay", "replace-status"])?,
            client_presentation_field.field("view")?.choice(&["none", "playerstate"])?,
        ))
    };
    let protection_field = reader.field("protection")?;
    let powered_field = reader.field("poweredProtection")?;
    let protection = if protection_field.raw().is_none() && powered_field.raw().is_none() {
        None
    } else {
        Some(native_protections(reader)?)
    };
    let pickups_field = reader.field("pickups")?;
    let pickups = if pickups_field.raw().is_none() {
        None
    } else {
        Some(pickups_field.list(|pickup| {
            let base = crate::mod_aux::read_mod_pickup_rule(&pickup, read_native_source_call)?;
            let context_field = pickup.field("context")?;
            let context = if context_field.raw().is_none() {
                vec![]
            } else {
                context_field.list(|entry| {
                    let argument = native_argument(&entry.field("value")?)?;
                    let value = match argument {
                        NativeValue::Scalar { kind, value } => NativePickupValue::Scalar { kind, value },
                        NativeValue::Vector { value } => NativePickupValue::Vector { value },
                        NativeValue::Time { input, units, encoding } => NativePickupValue::Time { input, units, encoding },
                        NativeValue::Address { value } => NativePickupValue::Address { value },
                        _ => return entry.fail("Native pickup context requires scalar, vector, time or image address values"),
                    };
                    Ok((entry.field("record")?.string()?, entry.field("offset")?.integer(0)?, value))
                })?
            };
            Ok(NativePickup { rule: base, context })
        })?)
    };
    let clients_field = reader.field("clients")?;
    let objectives_field = reader.field("objectives")?;
    let source_actors_field = reader.field("sourceActors")?;
    let items_field = reader.field("items")?;
    Ok(NativeModDeclaration {
        version: reader.field("version")?.literal_i64(1)?,
        program_path,
        program_digest: {
            let digest = program.field("digest")?;
            read_digest(digest.raw().ok_or(SaveFormatError {
                path: "digest".to_string(),
                message: "expected a SHA-256 content digest".to_string(),
            })?)?
        },
        target_api,
        target_api_version,
        client_presentation,
        source_actors: if source_actors_field.raw().is_none() {
            None
        } else {
            Some(native_source_actors(&source_actors_field)?)
        },
        protection,
        pickups,
        items: if items_field.raw().is_none() { None } else { Some(native_items(&items_field)?) },
        clients: if clients_field.raw().is_none() { None } else { Some(native_clients(&clients_field)?) },
        cvars: reader.field("cvars")?.list(|value| {
            Ok((value.field("name")?.string()?, value.field("value")?.string()?))
        })?,
        spawn_entities: reader.field("spawnEntities")?.nullable(|value| value.string())?,
        actor_records: reader.field("actorRecords")?.list(|record| {
            let base = record.field("base")?;
            let base_kind = base.field("kind")?.choice(&["entities", "clients", "address"])?;
            Ok(NativeActorRecord {
                id: record.field("id")?.string()?,
                base: if base_kind == "address" {
                    NativeActorBase::Address(native_address(&base)?)
                } else if base_kind == "clients" {
                    NativeActorBase::Clients
                } else {
                    NativeActorBase::Entities
                },
                stride: record.field("stride")?.integer(4)?,
                first_slot: record.field("firstSlot")?.integer(0)?,
                capacity: record.field("capacity")?.integer(1)?,
                fields: record.field("fields")?.list(|entry| native_field(&entry))?,
            })
        })?,
        entity_record: reader.field("entityRecord")?.nullable(|value| value.string())?,
        objectives: if objectives_field.raw().is_none() {
            None
        } else {
            Some(crate::mod_match::read_source_objectives(
                &objectives_field,
                native_objective_storage,
                native_address,
                read_native_source_call,
            )?)
        },
        initialize: reader.field("initialize")?.list(|entry| read_native_source_call(&entry))?,
        project: reader.field("project")?.list(|entry| read_native_source_call(&entry))?,
        release_calls: reader.field("release")?.list(|entry| read_native_source_call(&entry))?,
        callbacks: reader.field("callbacks")?.list(|entry| {
            Ok(NativeModCallback { binding: native_binding(&entry)?, call: read_native_source_call(&entry)? })
        })?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn digest() -> String {
        format!("sha256:{}", "0123456789abcdef".repeat(4))
    }

    fn empty_declaration() -> Value {
        json!({
            "version": 1,
            "runtime": "native",
            "program": {"path": "game.dll", "digest": digest()},
            "target": {
                "api": {"kind": "q2-classic-game", "version": 3},
                "abi": {"kind": "windows-i386", "image": "pe32", "pointerBytes": 4, "call": "cdecl"}
            },
            "cvars": [],
            "actorRecords": [],
            "initialize": [],
            "project": [],
            "release": [],
            "callbacks": []
        })
    }

    fn read(value: &Value) -> Result<NativeModDeclaration, SaveFormatError> {
        read_native_mod_declaration(&SaveReader::with_path(value, "mod"))
    }

    fn call() -> Value {
        json!({"entry": {"kind": "rva", "rva": 7}, "arguments": [], "globals": [], "returns": "void"})
    }

    #[test]
    fn reads_empty_declaration() {
        let decoded = read(&empty_declaration()).unwrap();
        assert_eq!(decoded.version, 1);
        assert_eq!(decoded.program_path, "game.dll");
        assert_eq!(decoded.target_api, "q2-classic-game");
        assert_eq!(decoded.target_api_version, 3);
        assert!(decoded.clients.is_none());
        assert!(decoded.source_actors.is_none());
        assert!(decoded.protection.is_none());
        assert!(decoded.initialize.is_empty());
    }

    #[test]
    fn reads_rerelease_target() {
        let mut value = empty_declaration();
        value["target"] = json!({
            "api": {"kind": "q2-rerelease-game", "version": 2023},
            "abi": {"kind": "windows-x86-64", "image": "pe32+", "pointerBytes": 8, "call": "microsoft-x64"}
        });
        let decoded = read(&value).unwrap();
        assert_eq!(decoded.target_api, "q2-rerelease-game");
        assert_eq!(decoded.target_api_version, 2023);
    }

    #[test]
    fn reads_callbacks_and_records() {
        let mut value = empty_declaration();
        value["actorRecords"] = json!([{
            "id": "entity", "base": {"kind": "entities"}, "stride": 4, "firstSlot": 0, "capacity": 2,
            "fields": [
                {"offset": 0, "binding": "origin"},
                {"offset": 8, "binding": "constant", "encoding": "int32", "value": 3}
            ]
        }]);
        value["initialize"] = json!([call()]);
        value["callbacks"] = json!([{
            "id": "mod:hit", "operation": "damage", "stage": "observe",
            "entry": {"kind": "export", "name": "OnDamage"},
            "arguments": [
                {"kind": "int32", "value": {"kind": "input", "name": "amount"}},
                {"kind": "actor", "record": "entity", "input": "self"}
            ],
            "globals": [],
            "returns": "int32"
        }]);
        let decoded = read(&value).unwrap();
        assert_eq!(decoded.actor_records.len(), 1);
        assert_eq!(decoded.actor_records[0].fields.len(), 2);
        assert!(matches!(decoded.actor_records[0].base, NativeActorBase::Entities));
        let callback = &decoded.callbacks[0];
        assert_eq!(callback.binding.id, "mod:hit");
        assert!(matches!(callback.call.entry, NativeCallEntry::Entry(NativeEntry::Export { .. })));
        assert!(matches!(callback.call.arguments[1], NativeValue::Actor { .. }));
    }

    #[test]
    fn rejects_bad_target_literals() {
        let mut value = empty_declaration();
        value["target"]["abi"]["image"] = json!("pe32+");
        assert!(read(&value).is_err());
        let mut value = empty_declaration();
        value["target"]["api"]["version"] = json!(2023);
        assert!(read(&value).is_err());
    }

    #[test]
    fn reads_game_export_and_skips() {
        let mut value = empty_declaration();
        value["initialize"] = json!([{
            "entry": {"kind": "game-export", "name": "Game_Init"},
            "arguments": [{"kind": "user-command"}],
            "globals": [],
            "returns": "void",
            "skips": [{"entry": 1, "join": 2}]
        }]);
        let decoded = read(&value).unwrap();
        assert!(matches!(decoded.initialize[0].entry, NativeCallEntry::GameExport { .. }));
        assert_eq!(decoded.initialize[0].skips, Some(vec![(1, 2)]));
        assert!(matches!(decoded.initialize[0].arguments[0], NativeValue::UserCommand));
    }
}

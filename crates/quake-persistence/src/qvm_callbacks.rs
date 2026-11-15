// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod callback declarations.
//! Port of `src/content/mods/qvm-callbacks.ts` (`readQvmModDeclaration`)
//! and the `QvmMod*` contract shapes in
//! `src/contracts/qvm-mod-callbacks.ts`.

use crate::mod_source::ModCallbackValue;
use crate::save_profiles::read_digest;
use crate::save_profiles::read_vector;
use crate::save_value::{namespaced, SaveFormatError, SaveReader};
use serde_json::Value;

// ---------------------------------------------------------------------------
// Values and source calls
// ---------------------------------------------------------------------------

/// `QvmModScalar`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmScalar {
    Int32,
    Float32,
}

impl QvmScalar {
    fn as_str(self) -> &'static str {
        match self {
            QvmScalar::Int32 => "int32",
            QvmScalar::Float32 => "float32",
        }
    }
}

/// `QvmModValue`
#[derive(Clone, Debug, PartialEq)]
pub enum QvmModValue {
    Scalar { kind: QvmScalar, value: ModCallbackValue },
    Vector { value: ModCallbackValue },
    Text { value: ModCallbackValue },
    Actor { record: String, input: String },
    Client { input: String },
    Time { input: String, units: String, encoding: QvmScalar },
    Address { value: i64 },
}

/// `QvmModSourceCall`
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModSourceCall {
    pub entry: i64,
    pub arguments: Vec<QvmModValue>,
    pub globals: Vec<(i64, QvmModValue)>,
    pub returns: String,
}

fn qvm_value(reader: &SaveReader<'_>) -> Result<ModCallbackValue, SaveFormatError> {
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
                    "damage-flags",
                    "regular-protection-scale",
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

fn qvm_argument(reader: &SaveReader<'_>) -> Result<QvmModValue, SaveFormatError> {
    let kind = reader
        .field("kind")?
        .choice(&["int32", "float32", "vector", "string", "actor", "client", "time", "address"])?;
    match kind.as_str() {
        "actor" => Ok(QvmModValue::Actor {
            record: reader.field("record")?.string()?,
            input: reader
                .field("input")?
                .choice(&["self", "other", "activator", "attacker", "inflictor"])?,
        }),
        "client" => Ok(QvmModValue::Client {
            input: reader
                .field("input")?
                .choice(&["self", "other", "activator", "attacker", "inflictor"])?,
        }),
        "time" => Ok(QvmModValue::Time {
            input: reader.field("input")?.choice(&["time", "elapsed"])?,
            units: reader.field("units")?.choice(&["seconds", "milliseconds"])?,
            encoding: if reader.field("encoding")?.choice(&["int32", "float32"])? == "int32" {
                QvmScalar::Int32
            } else {
                QvmScalar::Float32
            },
        }),
        "address" => Ok(QvmModValue::Address { value: reader.field("value")?.integer(0)? }),
        "int32" | "float32" => Ok(QvmModValue::Scalar {
            kind: if kind == "int32" { QvmScalar::Int32 } else { QvmScalar::Float32 },
            value: qvm_value(&reader.field("value")?)?,
        }),
        "vector" => Ok(QvmModValue::Vector { value: qvm_value(&reader.field("value")?)? }),
        _ => Ok(QvmModValue::Text { value: qvm_value(&reader.field("value")?)? }),
    }
}

pub fn read_qvm_source_call(reader: &SaveReader<'_>) -> Result<QvmModSourceCall, SaveFormatError> {
    Ok(QvmModSourceCall {
        entry: reader.field("entry")?.integer(0)?,
        arguments: reader.field("arguments")?.list(|entry| qvm_argument(&entry))?,
        globals: reader
            .field("globals")?
            .list(|global| Ok((global.field("address")?.integer(0)?, qvm_argument(&global.field("value")?)?)))?,
        returns: reader.field("returns")?.choice(&["int32", "float32", "void"])?,
    })
}

// ---------------------------------------------------------------------------
// Bindings
// ---------------------------------------------------------------------------

/// `ModCallbackBinding` as read by `binding()`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmBinding {
    pub id: String,
    pub operation: String,
    pub stage: String,
    pub result: Option<String>,
}

fn qvm_binding(reader: &SaveReader<'_>) -> Result<QvmBinding, SaveFormatError> {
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
        "observe" => Ok(QvmBinding { id, operation, stage: "observe".to_string(), result: None }),
        "transform" => {
            if operation == "damage" {
                Ok(QvmBinding {
                    id,
                    operation,
                    stage: "transform".to_string(),
                    result: Some(reader.field("result")?.choice(&["amount", "knockback"])?),
                })
            } else if operation == "inventory.give" || operation == "inventory.consume" {
                Ok(QvmBinding {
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
                Ok(QvmBinding {
                    id,
                    operation,
                    stage: "replace".to_string(),
                    result: Some(reader.field("result")?.literal_string("boolean")?),
                })
            }
        }
    }
}

/// `QvmModCallback` (binding + source call).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModCallback {
    pub binding: QvmBinding,
    pub call: QvmModSourceCall,
}

// ---------------------------------------------------------------------------
// Actor fields
// ---------------------------------------------------------------------------

/// `QvmModActorField`
#[derive(Clone, Debug, PartialEq)]
pub enum QvmActorField {
    Team { offset: i64, access: Option<String>, encoding: QvmScalar, values: Vec<quake_contracts::source_match::SourceTeamValue> },
    Score { offset: i64, access: Option<String>, encoding: QvmScalar },
    Health { offset: i64, access: Option<String>, encoding: QvmScalar },
    Inventory { offset: i64, access: Option<String>, encoding: QvmScalar, item: String },
    Record { offset: i64, record: String },
    Constant { offset: i64, access: Option<String>, encoding: QvmScalar, value: f64 },
    ConstantVector { offset: i64, value: (f64, f64, f64) },
    Private { offset: i64, byte_length: i64 },
    Plain { offset: i64, access: Option<String>, binding: String },
}

fn qvm_encoding(reader: &SaveReader<'_>, name: &str) -> Result<QvmScalar, SaveFormatError> {
    if reader.field(name)?.choice(&["int32", "float32"])? == "int32" {
        Ok(QvmScalar::Int32)
    } else {
        Ok(QvmScalar::Float32)
    }
}

fn qvm_field(reader: &SaveReader<'_>) -> Result<QvmActorField, SaveFormatError> {
    let offset = reader.field("offset")?.integer(0)?;
    let binding = reader.field("binding")?.choice(&[
        "health",
        "inventory",
        "origin",
        "velocity",
        "angles",
        "bounds-min",
        "bounds-max",
        "record",
        "constant",
        "constant-vector",
        "private",
        "team",
        "score",
    ])?;
    let access_field = reader.field("access")?;
    let access = if access_field.raw().is_none() {
        None
    } else {
        Some(access_field.choice(&["read-only", "read-write"])?)
    };
    if access.is_some()
        && !matches!(binding.as_str(), "health" | "inventory" | "origin" | "velocity" | "angles" | "bounds-min" | "bounds-max")
    {
        return reader.fail("Projection access applies only to canonical actor fields");
    }
    match binding.as_str() {
        "team" => Ok(QvmActorField::Team {
            offset,
            access,
            encoding: qvm_encoding(reader, "encoding")?,
            values: crate::mod_match::read_source_team_values(&reader.field("values")?)?,
        }),
        "score" => Ok(QvmActorField::Score { offset, access, encoding: qvm_encoding(reader, "encoding")? }),
        "health" => Ok(QvmActorField::Health { offset, access, encoding: qvm_encoding(reader, "encoding")? }),
        "inventory" => Ok(QvmActorField::Inventory {
            offset,
            access,
            encoding: qvm_encoding(reader, "encoding")?,
            item: namespaced(&reader.field("item")?)?,
        }),
        "record" => Ok(QvmActorField::Record { offset, record: reader.field("record")?.string()? }),
        "constant" => Ok(QvmActorField::Constant {
            offset,
            access,
            encoding: qvm_encoding(reader, "encoding")?,
            value: reader.field("value")?.number()?,
        }),
        "constant-vector" => Ok(QvmActorField::ConstantVector {
            offset,
            value: read_vector(&reader.field("value")?)?,
        }),
        "private" => Ok(QvmActorField::Private { offset, byte_length: reader.field("byteLength")?.integer(1)? }),
        other => Ok(QvmActorField::Plain { offset, access, binding: other.to_string() }),
    }
}

// ---------------------------------------------------------------------------
// Protection
// ---------------------------------------------------------------------------

/// `QvmModProtectionScalar`
#[derive(Clone, Debug, PartialEq)]
pub struct QvmProtectionScalar {
    pub record: String,
    pub offset: i64,
    pub encoding: QvmScalar,
}

fn qvm_protection_scalar(reader: &SaveReader<'_>) -> Result<QvmProtectionScalar, SaveFormatError> {
    Ok(QvmProtectionScalar {
        record: reader.field("record")?.string()?,
        offset: reader.field("offset")?.integer(0)?,
        encoding: qvm_encoding(reader, "encoding")?,
    })
}

/// `QvmModProtectionSelection<Value>`
#[derive(Clone, Debug, PartialEq)]
pub struct QvmProtectionSelection<Value> {
    pub field: QvmProtectionScalar,
    pub mask: Option<i64>,
    pub values: Vec<(f64, Value)>,
}

fn qvm_protection_selection<Value>(
    reader: &SaveReader<'_>,
    selected: impl Fn(&SaveReader<'_>) -> Result<Value, SaveFormatError>,
) -> Result<QvmProtectionSelection<Value>, SaveFormatError> {
    let mask_field = reader.field("mask")?;
    let mask = mask_field.nullable(|value| value.integer(0))?;
    Ok(QvmProtectionSelection {
        field: qvm_protection_scalar(&reader.field("field")?)?,
        mask,
        values: reader.field("values")?.list(|value| {
            Ok((value.field("value")?.number()?, selected(&value.field("selected")?)?))
        })?,
    })
}

/// `QvmModProtection`
#[derive(Clone, Debug, PartialEq)]
pub enum QvmProtection {
    Regular {
        id: String,
        admission: String,
        owner: Option<String>,
        absorb: QvmModSourceCall,
        flags: (i64, i64, i64, i64, i64),
        points: QvmProtectionScalar,
        item: Option<String>,
        selection: Option<QvmProtectionSelection<Option<String>>>,
    },
    Powered {
        id: String,
        admission: String,
        owner: Option<String>,
        absorb: QvmModSourceCall,
        flags: (i64, i64, i64, i64, i64),
        cells: QvmProtectionScalar,
        selection: QvmProtectionSelection<String>,
    },
}

fn qvm_protection(reader: &SaveReader<'_>) -> Result<QvmProtection, SaveFormatError> {
    let admission = reader.field("admission")?;
    let flags = reader.field("flags")?;
    let storage = reader.field("storage")?;
    let kind = admission.field("kind")?.choice(&["claim", "replace-primary", "replace-current-primary"])?;
    let owner = if kind == "replace-primary" {
        Some(namespaced(&admission.field("owner")?)?)
    } else {
        None
    };
    let radius_field = flags.field("radius")?;
    let radius = if radius_field.raw().is_none() { 0 } else { radius_field.integer(0)? };
    let flags = (
        flags.field("noArmor")?.integer(0)?,
        flags.field("noPowerArmor")?.integer(0)?,
        flags.field("noRegularArmor")?.integer(0)?,
        flags.field("energy")?.integer(0)?,
        radius,
    );
    let common_id = namespaced(&reader.field("id")?)?;
    let absorb = read_qvm_source_call(&reader.field("absorb")?)?;
    if reader.field("channel")?.choice(&["regular", "powered"])? == "regular" {
        let item_field = storage.field("item")?;
        let item = if item_field.raw().is_none() {
            None
        } else {
            Some(namespaced(&item_field)?)
        };
        let selection_field = storage.field("selection")?;
        let selection = if selection_field.raw().is_none() {
            None
        } else {
            Some(qvm_protection_selection(&selection_field, |value| value.nullable(|inner| inner.string()))?)
        };
        Ok(QvmProtection::Regular {
            id: common_id,
            admission: kind,
            owner,
            absorb,
            flags,
            points: qvm_protection_scalar(&storage.field("points")?)?,
            item,
            selection,
        })
    } else {
        Ok(QvmProtection::Powered {
            id: common_id,
            admission: kind,
            owner,
            absorb,
            flags,
            cells: qvm_protection_scalar(&storage.field("cells")?)?,
            selection: qvm_protection_selection(&storage.field("selection")?, |value| {
                value.choice(&["none", "screen", "shield"])
            })?,
        })
    }
}

// ---------------------------------------------------------------------------
// Input pointers and outputs
// ---------------------------------------------------------------------------

pub const QVM_MAX_PRIVATE_ARGUMENT_WORDS: i64 = 62;

/// `QvmModInputPointer`
#[derive(Clone, Debug, PartialEq)]
pub enum QvmInputPointer {
    Argument { index: i64, indirections: Vec<i64>, offset: i64 },
    Global { address: i64, indirections: Vec<i64>, offset: i64 },
}

fn qvm_input_pointer(reader: &SaveReader<'_>) -> Result<QvmInputPointer, SaveFormatError> {
    let indirections = reader.field("indirections")?.list(|value| value.integer(0))?;
    let offset = reader.field("offset")?.integer(0)?;
    if reader.field("kind")?.choice(&["argument", "global"])? == "global" {
        Ok(QvmInputPointer::Global { address: reader.field("address")?.integer(0)?, indirections, offset })
    } else {
        let index = reader.field("index")?.integer(0)?;
        if index >= QVM_MAX_PRIVATE_ARGUMENT_WORDS {
            return reader.fail("Input pointer argument exceeds source call ABI");
        }
        Ok(QvmInputPointer::Argument { index, indirections, offset })
    }
}

/// `QvmModObjectiveAddress`
#[derive(Clone, Debug, PartialEq)]
pub enum QvmObjectiveAddress {
    Immediate { value: i64 },
    Global { pointer: QvmInputPointer },
}

fn qvm_objective_address(reader: &SaveReader<'_>) -> Result<QvmObjectiveAddress, SaveFormatError> {
    if let Some(Value::Number(_)) = reader.raw() {
        return Ok(QvmObjectiveAddress::Immediate { value: reader.integer(0)? });
    }
    let pointer = qvm_input_pointer(reader)?;
    match pointer {
        QvmInputPointer::Global { .. } => Ok(QvmObjectiveAddress::Global { pointer }),
        QvmInputPointer::Argument { .. } => reader.fail("Persistent objective storage requires a source global pointer"),
    }
}

/// `QvmModInputOutput`
#[derive(Clone, Debug, PartialEq)]
pub enum QvmInputOutput {
    Field { record: String, offset: i64, value: QvmFieldValue },
    Handler { entry: i64, actor_record: String, actor_pointer: QvmInputPointer, inputs: Vec<String>, returns: Option<(QvmScalar, f64)> },
    Command { entry: i64, actor_record: String, actor_pointer: QvmInputPointer, command: QvmInputPointer, inputs: Vec<String> },
}

/// Field input value shape.
#[derive(Clone, Debug, PartialEq)]
pub enum QvmFieldValue {
    ViewAngles,
    Scaled { input: String, encoding: QvmScalar, scale: f64 },
}

fn qvm_input_output(reader: &SaveReader<'_>) -> Result<QvmInputOutput, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["field", "handler", "command"])?;
    if kind == "field" {
        let value = reader.field("value")?;
        let input = value.field("input")?.choice(&[
            "view-angles",
            "attack",
            "jump",
            "impulse",
            "forward-move",
            "side-move",
            "up-move",
        ])?;
        let record = reader.field("record")?.string()?;
        let offset = reader.field("offset")?.integer(0)?;
        if input == "view-angles" {
            return Ok(QvmInputOutput::Field { record, offset, value: QvmFieldValue::ViewAngles });
        }
        let scale = value.field("scale")?.number()?;
        if scale <= 0.0 {
            return value.fail("Input field scale must be positive");
        }
        return Ok(QvmInputOutput::Field {
            record,
            offset,
            value: QvmFieldValue::Scaled { input, encoding: qvm_encoding(&value, "encoding")?, scale },
        });
    }
    let actor = reader.field("actor")?;
    let entry = reader.field("entry")?.integer(0)?;
    let actor_record = actor.field("record")?.string()?;
    let actor_pointer = qvm_input_pointer(&actor.field("pointer")?)?;
    if kind == "command" {
        return Ok(QvmInputOutput::Command {
            entry,
            actor_record,
            actor_pointer,
            command: qvm_input_pointer(&reader.field("command")?)?,
            inputs: reader.field("inputs")?.list(|value| {
                value.choice(&["view-angles", "attack", "jump", "forward-move", "side-move", "up-move"])
            })?,
        });
    }
    let returns_field = reader.field("returns")?;
    let returns = if returns_field.raw().is_none() {
        None
    } else {
        Some((qvm_encoding(&returns_field, "encoding")?, returns_field.field("value")?.number()?))
    };
    Ok(QvmInputOutput::Handler {
        entry,
        actor_record,
        actor_pointer,
        inputs: reader.field("inputs")?.list(|value| {
            value.choice(&["attack", "jump", "impulse", "forward-move", "side-move", "up-move"])
        })?,
        returns,
    })
}

// ---------------------------------------------------------------------------
// Combat
// ---------------------------------------------------------------------------

/// `QvmCombatCall<Role>`: declared roles plus extras.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmCombatCall {
    pub roles: Vec<(String, i64)>,
    pub extras: Vec<(i64, String, f64)>,
}

fn qvm_combat_call(
    reader: &SaveReader<'_>,
    roles: &[(&str, &str)],
) -> Result<QvmCombatCall, SaveFormatError> {
    let mut out = Vec::new();
    for (_, name) in roles {
        out.push((name.to_string(), reader.field("roles")?.field(name)?.integer(0)?));
    }
    Ok(QvmCombatCall {
        roles: out,
        extras: reader.field("extras")?.list(|extra| {
            Ok((
                extra.field("index")?.integer(0)?,
                extra.field("kind")?.choice(&["int32", "float32", "address"])?,
                extra.field("value")?.number()?,
            ))
        })?,
    })
}

/// `QvmModCombat`
#[derive(Clone, Debug, PartialEq)]
pub enum QvmCombat {
    Shared { entry: i64, health: i64, takedamage: i64, flags: i64, godmode: i64, noknockback: i64, globals: Vec<(i64, QvmModValue)>, client: Option<(i64, String, i64, i64, f64, i64)> },
    Declared {
        entry: i64,
        health: i64,
        takedamage: i64,
        flags: i64,
        godmode: i64,
        noknockback: i64,
        globals: Vec<(i64, QvmModValue)>,
        client: Option<(i64, String, i64, i64, f64, i64)>,
        calls: (QvmCombatCall, QvmCombatCall, QvmCombatCall, QvmCombatCall, QvmCombatCall),
        damage_flags: (i64, i64, i64, i64, i64),
        mass: QvmMass,
        teams: Vec<(i64, String)>,
    },
}

/// `QvmCombatMass`
#[derive(Clone, Debug, PartialEq)]
pub enum QvmMass {
    Constant { value: f64 },
    Entity { offset: i64, storage: String },
}

fn qvm_combat(reader: &SaveReader<'_>) -> Result<QvmCombat, SaveFormatError> {
    let entry = reader.field("entry")?.integer(0)?;
    let health = reader.field("health")?.integer(0)?;
    let takedamage = reader.field("takedamage")?.integer(0)?;
    let flags = reader.field("flags")?.integer(0)?;
    let godmode = reader.field("godmode")?.integer(1)?;
    let noknockback = reader.field("noKnockback")?.integer(1)?;
    let globals = reader
        .field("globals")?
        .list(|global| Ok((global.field("address")?.integer(0)?, qvm_argument(&global.field("value")?)?)))?;
    let client_field = reader.field("client")?;
    let client = client_field.nullable(|client| {
        Ok((
            client.field("pointer")?.integer(0)?,
            client.field("record")?.string()?,
            client.field("health")?.integer(0)?,
            client.field("armor")?.integer(0)?,
            client.field("protection")?.number()?,
            client.field("team")?.integer(0)?,
        ))
    })?;
    if reader.field("abi")?.choice(&["q3-g-damage", "declared"])? == "q3-g-damage" {
        return Ok(QvmCombat::Shared { entry, health, takedamage, flags, godmode, noknockback, globals, client });
    }
    let calls = reader.field("calls")?;
    let damage = qvm_combat_call(
        &calls.field("damage")?,
        &[
            ("target", "target"),
            ("inflictor", "inflictor"),
            ("attacker", "attacker"),
            ("direction", "direction"),
            ("point", "point"),
            ("amount", "amount"),
            ("flags", "flags"),
            ("method", "method"),
        ],
    )?;
    let touch = qvm_combat_call(&calls.field("touch")?, &[("target", "target"), ("other", "other"), ("trace", "trace")])?;
    let use_ = qvm_combat_call(&calls.field("use")?, &[("target", "target"), ("other", "other"), ("activator", "activator")])?;
    let pain = qvm_combat_call(&calls.field("pain")?, &[("target", "target"), ("attacker", "attacker"), ("amount", "amount")])?;
    let die = qvm_combat_call(
        &calls.field("die")?,
        &[("target", "target"), ("inflictor", "inflictor"), ("attacker", "attacker"), ("amount", "amount"), ("method", "method")],
    )?;
    let df = reader.field("damageFlags")?;
    let damage_flags = (
        df.field("radius")?.integer(1)?,
        df.field("noArmor")?.integer(1)?,
        df.field("noKnockback")?.integer(1)?,
        df.field("noProtection")?.integer(1)?,
        df.field("noTeamProtection")?.integer(1)?,
    );
    let mass_field = reader.field("mass")?;
    let mass = if mass_field.field("kind")?.choice(&["constant", "entity"])? == "constant" {
        QvmMass::Constant { value: mass_field.field("value")?.number()? }
    } else {
        QvmMass::Entity {
            offset: mass_field.field("offset")?.integer(0)?,
            storage: mass_field.field("storage")?.choice(&["int32", "float32"])?,
        }
    };
    let teams = reader
        .field("teams")?
        .list(|team| Ok((team.field("value")?.integer(i64::MIN)?, namespaced(&team.field("team")?)?)))?;
    Ok(QvmCombat::Declared {
        entry,
        health,
        takedamage,
        flags,
        godmode,
        noknockback,
        globals,
        client,
        calls: (damage, touch, use_, pain, die),
        damage_flags,
        mass,
        teams,
    })
}

// ---------------------------------------------------------------------------
// Top-level declaration
// ---------------------------------------------------------------------------

/// One client output declaration (protection-scalar form).
pub type QvmClientOutput = crate::mod_aux::ModClientOutput<QvmProtectionScalar, (String, i64)>;

/// `QvmModClients`
#[derive(Clone, Debug, PartialEq)]
pub struct QvmClients {
    pub outputs: Option<Vec<QvmClientOutput>>,
    pub maximum: i64,
    pub records: Vec<String>,
    pub player_state_record: String,
    pub admit: Vec<QvmModSourceCall>,
    pub userinfo: Vec<QvmModSourceCall>,
    pub disconnect: Vec<QvmModSourceCall>,
    pub frame: Option<Vec<QvmModSourceCall>>,
    pub input: Option<Vec<crate::mod_aux::ModClientInput<QvmModSourceCall, QvmInputOutput>>>,
}

/// `QvmModSourceActors`
#[derive(Clone, Debug, PartialEq)]
pub struct QvmSourceActors {
    pub allocate: i64,
    pub release_entry: i64,
    pub release_argument: i64,
    pub initial_stores: Option<Vec<i64>>,
    pub inuse: i64,
    pub event_entity_type: i64,
    pub update: Option<QvmModSourceCall>,
    pub frame: Option<QvmActorFrame>,
    pub callbacks: Option<(Option<i64>, Option<i64>, Option<i64>, Option<i64>)>,
}

/// `QvmModActorFrame`
#[derive(Clone, Debug, PartialEq)]
pub struct QvmActorFrame {
    pub call: QvmModSourceCall,
    pub clock_address: i64,
    pub clock_store: i64,
    pub clock_argument: i64,
    pub owned: Vec<(i64, i64)>,
    pub end_instruction: i64,
    pub end_completed_taken: bool,
}

/// `QvmModActorRecord`
#[derive(Clone, Debug, PartialEq)]
pub struct QvmActorRecord {
    pub id: String,
    pub address: i64,
    pub stride: i64,
    pub capacity: i64,
    pub fields: Vec<QvmActorField>,
}

/// `QvmModPickup` (rule + context)
#[derive(Clone, Debug, PartialEq)]
pub struct QvmPickup {
    pub rule: crate::mod_aux::ModPickupRule<QvmModSourceCall>,
    pub context: Vec<(String, i64, QvmModValue)>,
}

/// `QvmModCallbackDeclaration`
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModDeclaration {
    pub version: i64,
    pub program_path: String,
    pub program_digest: String,
    pub abi_profile: String,
    pub presentation: Option<crate::qvm_presentation::QvmModPresentation>,
    pub spawn_entities: Option<String>,
    pub clients: Option<QvmClients>,
    pub actor_records: Vec<QvmActorRecord>,
    pub entity_record: Option<String>,
    pub source_actors: Option<QvmSourceActors>,
    pub combat: Option<QvmCombat>,
    pub protection: Option<Vec<QvmProtection>>,
    pub pickups: Option<Vec<QvmPickup>>,
    pub items: Option<crate::qvm_items::QvmModItems>,
    pub objectives: Option<Vec<quake_contracts::source_match::SourceObjectiveDeclaration<QvmObjectiveStorage, QvmObjectiveAddress, QvmModSourceCall>>>,
    pub initialize: Vec<QvmModSourceCall>,
    pub callbacks: Vec<QvmModCallback>,
}

/// Objective state storage.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmObjectiveStorage {
    pub address: QvmObjectiveAddress,
    pub encoding: QvmScalar,
}

fn qvm_objective_storage(reader: &SaveReader<'_>) -> Result<QvmObjectiveStorage, SaveFormatError> {
    Ok(QvmObjectiveStorage {
        address: qvm_objective_address(&reader.field("address")?)?,
        encoding: qvm_encoding(reader, "encoding")?,
    })
}

fn qvm_clients(reader: &SaveReader<'_>) -> Result<QvmClients, SaveFormatError> {
    let outputs_field = reader.field("outputs")?;
    let outputs = if outputs_field.raw().is_none() {
        None
    } else {
        Some(crate::mod_aux::read_client_output_declarations(
            &outputs_field,
            qvm_protection_scalar,
            |value| Ok((value.field("record")?.string()?, value.field("offset")?.integer(0)?)),
        )?)
    };
    let frame_field = reader.field("frame")?;
    let frame = if frame_field.raw().is_none() {
        None
    } else {
        Some(frame_field.list(|entry| read_qvm_source_call(&entry))?)
    };
    let input_field = reader.field("input")?;
    let input = if input_field.raw().is_none() {
        None
    } else {
        Some(crate::mod_aux::read_mod_client_input(
            &input_field,
            read_qvm_source_call,
            Some(qvm_input_output),
        )?)
    };
    Ok(QvmClients {
        outputs,
        maximum: reader.field("maximum")?.integer(1)?,
        records: reader.field("records")?.list(|value| value.string())?,
        player_state_record: reader.field("playerStateRecord")?.string()?,
        admit: reader.field("admit")?.list(|entry| read_qvm_source_call(&entry))?,
        userinfo: reader.field("userinfo")?.list(|entry| read_qvm_source_call(&entry))?,
        disconnect: reader.field("disconnect")?.list(|entry| read_qvm_source_call(&entry))?,
        frame,
        input,
    })
}

fn qvm_source_actors(reader: &SaveReader<'_>) -> Result<QvmSourceActors, SaveFormatError> {
    let initial_field = reader.field("initialStores")?;
    let initial_stores = if initial_field.raw().is_none() {
        None
    } else {
        Some(initial_field.list(|value| value.integer(0))?)
    };
    let frame_field = reader.field("frame")?;
    let frame = if frame_field.raw().is_none() {
        None
    } else {
        let clock = frame_field.field("clock")?;
        let end = frame_field.field("end")?;
        Some(QvmActorFrame {
            call: read_qvm_source_call(&frame_field.field("call")?)?,
            clock_address: clock.field("address")?.integer(0)?,
            clock_store: clock.field("store")?.integer(0)?,
            clock_argument: clock.field("argument")?.integer(0)?,
            owned: frame_field.field("owned")?.list(|value| {
                Ok((value.field("instruction")?.integer(0)?, value.field("localInstruction")?.integer(0)?))
            })?,
            end_instruction: end.field("instruction")?.integer(0)?,
            end_completed_taken: end.field("completedTaken")?.boolean()?,
        })
    };
    let callbacks_field = reader.field("callbacks")?;
    let callbacks = if callbacks_field.raw().is_none() {
        None
    } else {
        Some((
            callbacks_field.field("touch")?.nullable(|value| value.integer(0))?,
            callbacks_field.field("use")?.nullable(|value| value.integer(0))?,
            callbacks_field.field("pain")?.nullable(|value| value.integer(0))?,
            callbacks_field.field("die")?.nullable(|value| value.integer(0))?,
        ))
    };
    let update_field = reader.field("update")?;
    let update = if update_field.raw().is_none() {
        None
    } else {
        Some(read_qvm_source_call(&update_field)?)
    };
    Ok(QvmSourceActors {
        allocate: reader.field("allocate")?.integer(0)?,
        release_entry: reader.field("release")?.field("entry")?.integer(0)?,
        release_argument: reader.field("release")?.field("argument")?.integer(0)?,
        initial_stores,
        inuse: reader.field("inuse")?.integer(0)?,
        event_entity_type: reader.field("eventEntityType")?.integer(0)?,
        update,
        frame,
        callbacks,
    })
}

/// `readQvmModDeclaration`
/// `readQvmModCallbacks`: UTF-8 JSON bytes through the declaration reader.
pub fn read_qvm_mod_callbacks(bytes: &[u8]) -> Result<QvmModDeclaration, SaveFormatError> {
    let text = std::str::from_utf8(bytes).map_err(|_| SaveFormatError {
        path: String::new(),
        message: "expected UTF-8 JSON".to_string(),
    })?;
    let value: serde_json::Value = serde_json::from_str(text).map_err(|_| SaveFormatError {
        path: String::new(),
        message: "expected JSON".to_string(),
    })?;
    let reader = SaveReader::with_path(&value, "");
    read_qvm_mod_declaration(&reader)
}

pub fn read_qvm_mod_declaration(reader: &SaveReader<'_>) -> Result<QvmModDeclaration, SaveFormatError> {
    let program = reader.field("program")?;
    let actors_field = reader.field("sourceActors")?;
    let combat_field = reader.field("combat")?;
    let clients_field = reader.field("clients")?;
    let program_path = {
        let raw = program.field("path")?.string()?;
        quake_content::paths::normalize_resource_path(&raw).map_err(|message| SaveFormatError {
            path: "mod.program.path".to_string(),
            message,
        })?
    };
    Ok(QvmModDeclaration {
        version: reader.field("version")?.literal_i64(1)?,
        program_path,
        program_digest: {
            let digest = program.field("digest")?;
            let raw = digest.raw().ok_or(SaveFormatError {
                path: "digest".to_string(),
                message: "expected a SHA-256 content digest".to_string(),
            })?;
            read_digest(raw)?
        },
        abi_profile: reader.field("abiProfile")?.choice(&["q3-modern", "q3-1.16n-base"])?,
        presentation: {
            let field = reader.field("presentation")?;
            if field.raw().is_none() {
                None
            } else {
                Some(crate::qvm_presentation::read_qvm_mod_presentation(&field)?)
            }
        },
        spawn_entities: reader.field("spawnEntities")?.nullable(|value| value.string())?,
        clients: if clients_field.raw().is_none() { None } else { Some(qvm_clients(&clients_field)?) },
        actor_records: reader.field("actorRecords")?.list(|record| {
            Ok(QvmActorRecord {
                id: record.field("id")?.string()?,
                address: record.field("address")?.integer(1)?,
                stride: record.field("stride")?.integer(4)?,
                capacity: record.field("capacity")?.integer(1)?,
                fields: record.field("fields")?.list(|entry| qvm_field(&entry))?,
            })
        })?,
        entity_record: reader.field("entityRecord")?.nullable(|value| value.string())?,
        source_actors: if actors_field.raw().is_none() { None } else { Some(qvm_source_actors(&actors_field)?) },
        combat: if combat_field.raw().is_none() { None } else { Some(qvm_combat(&combat_field)?) },
        protection: {
            let field = reader.field("protection")?;
            if field.raw().is_none() { None } else { Some(field.list(|entry| qvm_protection(&entry))?) }
        },
        pickups: {
            let field = reader.field("pickups")?;
            if field.raw().is_none() {
                None
            } else {
                Some(field.list(|rule| {
                    let base = crate::mod_aux::read_mod_pickup_rule(&rule, read_qvm_source_call)?;
                    let context = rule.field("context")?.list(|entry| {
                        Ok((
                            entry.field("record")?.string()?,
                            entry.field("offset")?.integer(0)?,
                            qvm_argument(&entry.field("value")?)?,
                        ))
                    })?;
                    Ok(QvmPickup { rule: base, context })
                })?)
            }
        },
        items: {
            let field = reader.field("items")?;
            if field.raw().is_none() {
                None
            } else {
                Some(crate::qvm_items::read_qvm_mod_items(&field, read_qvm_source_call)?)
            }
        },
        objectives: {
            let field = reader.field("objectives")?;
            if field.raw().is_none() {
                None
            } else {
                Some(crate::mod_match::read_source_objectives(&field, qvm_objective_storage, qvm_objective_address, read_qvm_source_call)?)
            }
        },
        initialize: reader.field("initialize")?.list(|entry| read_qvm_source_call(&entry))?,
        callbacks: reader.field("callbacks")?.list(|entry| {
            Ok(QvmModCallback { binding: qvm_binding(&entry)?, call: read_qvm_source_call(&entry)? })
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
            "runtime": "qvm",
            "program": {"path": "vm/game.qvm", "digest": digest()},
            "abiProfile": "q3-modern",
            "actorRecords": [],
            "initialize": [],
            "callbacks": []
        })
    }

    fn read(value: &Value) -> Result<QvmModDeclaration, SaveFormatError> {
        read_qvm_mod_declaration(&SaveReader::with_path(value, "mod"))
    }

    fn call(entry: i64) -> Value {
        json!({"entry": entry, "arguments": [], "globals": [], "returns": "void"})
    }

    #[test]
    fn reads_empty_declaration() {
        let decoded = read(&empty_declaration()).unwrap();
        assert_eq!(decoded.version, 1);
        assert_eq!(decoded.program_path, "vm/game.qvm");
        assert_eq!(decoded.program_digest, digest());
        assert_eq!(decoded.abi_profile, "q3-modern");
        assert!(decoded.clients.is_none());
        assert!(decoded.source_actors.is_none());
        assert!(decoded.combat.is_none());
        assert!(decoded.initialize.is_empty());
        assert!(decoded.callbacks.is_empty());
    }

    #[test]
    fn reads_callbacks_and_records() {
        let mut value = empty_declaration();
        value["actorRecords"] = json!([{
            "id": "entity", "address": 1, "stride": 4, "capacity": 2,
            "fields": [
                {"offset": 0, "binding": "origin"},
                {"offset": 8, "binding": "constant", "encoding": "int32", "value": 3},
                {"offset": 12, "binding": "private", "byteLength": 16},
                {"offset": 4, "binding": "constant-vector", "value": {"x": 1, "y": 2, "z": 3}}
            ]
        }]);
        value["initialize"] = json!([call(7)]);
        value["callbacks"] = json!([{
            "id": "mod:hit", "operation": "damage", "stage": "observe",
            "entry": 9,
            "arguments": [
                {"kind": "int32", "value": {"kind": "input", "name": "amount"}},
                {"kind": "actor", "record": "entity", "input": "self"}
            ],
            "globals": [{"address": 5, "value": {"kind": "address", "value": 12}}],
            "returns": "int32"
        }]);
        let decoded = read(&value).unwrap();
        assert_eq!(decoded.actor_records.len(), 1);
        assert_eq!(decoded.actor_records[0].fields.len(), 4);
        assert!(matches!(decoded.actor_records[0].fields[0], QvmActorField::Plain { .. }));
        assert!(matches!(decoded.actor_records[0].fields[2], QvmActorField::Private { byte_length: 16, .. }));
        assert_eq!(decoded.initialize[0].entry, 7);
        let callback = &decoded.callbacks[0];
        assert_eq!(callback.binding.id, "mod:hit");
        assert_eq!(callback.binding.stage, "observe");
        assert_eq!(callback.call.entry, 9);
        assert_eq!(callback.call.returns, "int32");
        assert!(matches!(callback.call.arguments[0], QvmModValue::Scalar { .. }));
        assert!(matches!(callback.call.arguments[1], QvmModValue::Actor { .. }));
        assert!(matches!(callback.call.globals[0].1, QvmModValue::Address { value: 12 }));
    }

    #[test]
    fn binding_stage_rules_match_ts() {
        let mut value = empty_declaration();
        value["callbacks"] = json!([{
            "id": "mod:hit", "operation": "damage", "stage": "replace",
            "entry": 1, "arguments": [], "globals": [], "returns": "void"
        }]);
        assert!(read(&value).is_err());
        value["callbacks"] = json!([{
            "id": "mod:hit", "operation": "actor.think", "stage": "transform",
            "entry": 1, "arguments": [], "globals": [], "returns": "void"
        }]);
        assert!(read(&value).is_err());
        value["callbacks"] = json!([{
            "id": "mod:hit", "operation": "actor.think", "stage": "replace", "result": "boolean",
            "entry": 1, "arguments": [], "globals": [], "returns": "void"
        }]);
        let decoded = read(&value).unwrap();
        assert_eq!(decoded.callbacks[0].binding.result.as_deref(), Some("boolean"));
    }

    #[test]
    fn reads_shared_combat() {
        let mut value = empty_declaration();
        value["combat"] = json!({
            "abi": "q3-g-damage", "entry": 1, "health": 2, "takedamage": 3,
            "flags": 4, "godmode": 1, "noKnockback": 1,
            "globals": [], "client": null
        });
        let decoded = read(&value).unwrap();
        assert!(matches!(decoded.combat, Some(QvmCombat::Shared { entry: 1, .. })));
    }

    #[test]
    fn reads_protection_channels() {
        let mut value = empty_declaration();
        let absorb = call(11);
        value["protection"] = json!([
            {
                "id": "mod:armor", "admission": {"kind": "claim"}, "absorb": absorb,
                "flags": {"noArmor": 1, "noPowerArmor": 2, "noRegularArmor": 3, "energy": 4},
                "channel": "regular",
                "storage": {
                    "points": {"record": "entity", "offset": 0, "encoding": "int32"},
                    "item": "mod:armor",
                    "selection": {
                        "field": {"record": "entity", "offset": 4, "encoding": "float32"},
                        "mask": null,
                        "values": [{"value": 1, "selected": "mod:vest"}]
                    }
                }
            },
            {
                "id": "mod:power", "admission": {"kind": "replace-primary", "owner": "mod:power"},
                "absorb": absorb,
                "flags": {"noArmor": 0, "noPowerArmor": 0, "noRegularArmor": 0, "energy": 0, "radius": 5},
                "channel": "powered",
                "storage": {
                    "cells": {"record": "entity", "offset": 8, "encoding": "int32"},
                    "selection": {
                        "field": {"record": "entity", "offset": 12, "encoding": "int32"},
                        "mask": 3,
                        "values": [{"value": 0, "selected": "none"}]
                    }
                }
            }
        ]);
        let decoded = read(&value).unwrap();
        let protection = decoded.protection.unwrap();
        assert_eq!(protection.len(), 2);
        assert!(matches!(protection[0], QvmProtection::Regular { .. }));
        assert!(matches!(protection[1], QvmProtection::Powered { .. }));
    }

    #[test]
    fn input_pointer_abi_limit_matches_ts() {
        let mut value = empty_declaration();
        value["actorRecords"] = json!([{
            "id": "entity", "address": 1, "stride": 4, "capacity": 1, "fields": []
        }]);
        value["clients"] = json!({
            "maximum": 4, "records": ["entity"], "playerStateRecord": "entity",
            "admit": [], "userinfo": [], "disconnect": [],
            "input": [{
                "scope": "client-command", "phase": "before", "calls": [call(1)],
                "outputs": [{
                    "kind": "handler", "entry": 2,
                    "actor": {"record": "entity", "pointer": {"kind": "argument", "index": 62, "indirections": [], "offset": 0}},
                    "inputs": ["attack"]
                }]
            }]
        });
        assert!(read(&value).is_err());
    }

    #[test]
    fn rejects_bad_version() {
        let mut value = empty_declaration();
        value["version"] = json!(2);
        assert!(read(&value).is_err());
    }
}


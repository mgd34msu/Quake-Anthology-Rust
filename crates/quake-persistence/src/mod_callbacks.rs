// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC gameplay mod declarations.
//! Port of `src/content/mods/callbacks.ts` (`readModCallbacks`,
//! `readQuakeCModDeclaration`, `readQcCombat`).

use serde_json::Value;

use quake_content::paths::normalize_resource_path;
use crate::item_icon::read_item_icon_declaration;
use crate::mod_aux::{read_client_output_declarations, read_item_actions, read_mod_client_input, read_mod_pickup_rule};
use crate::mod_match::{read_source_objectives, read_source_team_values};
use crate::mod_source::{read_mod_source_call, read_mod_source_value, ModSourceCall, ModCallbackValue};
use crate::save_profiles::{read_digest, read_vector};
use crate::save_value::{namespaced, SaveFormatError, SaveReader};
use crate::weapon_stage::read_weapon_stage_declaration;

/// Objective storage: a plain string or an entity-field reference.
#[derive(Clone, Debug, PartialEq)]
pub enum QcObjectiveStorage {
    Plain(String),
    EntityField { global: String, indirections: Vec<String>, field: String },
}

/// Actor field binding.
#[derive(Clone, Debug, PartialEq)]
pub enum ModActorField {
    Team { field: String, values: Vec<quake_contracts::source_match::SourceTeamValue> },
    Score { field: String },
    ClientInput { field: String, input: String, update: String, scale: Option<f64> },
    ClientFlags { field: String, grounded: bool, private_mask: Option<i64> },
    Userinfo { field: String, key: String },
    Inventory { field: String, item: String },
    Constant { field: String, value: ModCallbackValue },
    Plain { field: String, binding: String },
}

/// One source callback.
#[derive(Clone, Debug, PartialEq)]
pub struct ModCallback {
    pub id: String,
    pub function: String,
    pub arguments: Vec<ModCallbackValue>,
    pub globals: Vec<(String, ModCallbackValue)>,
    pub operation: String,
    pub stage: String,
    pub result: Option<String>,
}

/// Console value.
#[derive(Clone, Debug, PartialEq)]
pub enum ModConsoleValue {
    Float { value: f64 },
    Text { value: String },
    Vector { value: (f64, f64, f64) },
    Argument { index: i64, kind: String },
    ArgumentsText,
    ArgumentCount,
}

/// Input output.
#[derive(Clone, Debug, PartialEq)]
pub enum ModQcInputOutput {
    Field { field: String },
    Handler { function: String, inputs: Vec<String> },
}

fn objective_storage(reader: &SaveReader<'_>) -> Result<QcObjectiveStorage, SaveFormatError> {
    if let Some(Value::String(_)) = reader.raw() {
        return Ok(QcObjectiveStorage::Plain(reader.string()?));
    }
    Ok(QcObjectiveStorage::EntityField {
        global: reader.field("global")?.string()?,
        indirections: reader.field("indirections")?.list(|value| value.string())?,
        field: reader.field("field")?.string()?,
    })
}

fn field(reader: &SaveReader<'_>) -> Result<ModActorField, SaveFormatError> {
    let name = reader.field("field")?.string()?;
    let binding = reader
        .field("binding")?
        .choice(&[
            "health", "origin", "velocity", "angles", "bounds-min", "bounds-max", "think",
            "nextthink", "inventory", "constant", "private", "classname", "client-flags",
            "view-offset", "userinfo", "client-input", "team", "score",
        ])?;
    if binding == "team" {
        return Ok(ModActorField::Team {
            field: name,
            values: read_source_team_values(&reader.field("values")?)?,
        });
    }
    if binding == "score" {
        return Ok(ModActorField::Score { field: name });
    }
    if binding == "client-input" {
        let scale_field = reader.field("scale")?;
        let scale = if scale_field.raw().is_none() {
            None
        } else {
            Some(scale_field.number()?)
        };
        return Ok(ModActorField::ClientInput {
            field: name,
            input: reader
                .field("input")?
                .choice(&[
                    "view-angles", "attack", "jump", "impulse", "forward-move", "side-move",
                    "up-move",
                ])?,
            update: reader.field("update")?.choice(&["always", "nonzero"])?,
            scale,
        });
    }
    if binding == "client-flags" {
        let grounded_field = reader.field("grounded")?;
        let grounded = if grounded_field.raw().is_none() {
            false
        } else {
            grounded_field.literal_string("true")?;
            true
        };
        let private_field = reader.field("privateMask")?;
        let private_mask = if private_field.raw().is_none() {
            None
        } else {
            Some(private_field.integer(0)?)
        };
        return Ok(ModActorField::ClientFlags {
            field: name,
            grounded,
            private_mask,
        });
    }
    if binding == "userinfo" {
        return Ok(ModActorField::Userinfo {
            field: name,
            key: reader.field("key")?.string()?,
        });
    }
    if binding == "inventory" {
        return Ok(ModActorField::Inventory {
            field: name,
            item: namespaced(&reader.field("item")?)?,
        });
    }
    if binding == "constant" {
        let constant = read_mod_source_value(&reader.field("value")?)?;
        if matches!(constant, ModCallbackValue::Input { .. }) {
            return reader.fail("actor field constants cannot reference callback inputs");
        }
        return Ok(ModActorField::Constant {
            field: name,
            value: constant,
        });
    }
    Ok(ModActorField::Plain { field: name, binding })
}

fn callback(reader: &SaveReader<'_>) -> Result<ModCallback, SaveFormatError> {
    let id = namespaced(&reader.field("id")?)?;
    let function = reader.field("function")?.string()?;
    let arguments = reader
        .field("arguments")?
        .list(|value| read_mod_source_value(&value))?;
    let globals = reader.field("globals")?.list(|entry| {
        Ok((
            entry.field("name")?.string()?,
            read_mod_source_value(&entry.field("value")?)?,
        ))
    })?;
    if arguments.len() > 8 {
        return reader.fail("source callbacks accept at most eight arguments");
    }
    let operation = reader
        .field("operation")?
        .choice(&[
            "damage", "inventory.give", "inventory.consume", "actor.think", "actor.touch",
            "actor.use", "actor.pain", "actor.die",
        ])?;
    let stage = reader.field("stage")?.choice(&["observe", "transform", "replace"])?;
    let result = if stage == "observe" {
        None
    } else if stage == "transform" {
        if operation == "damage" {
            Some(reader.field("result")?.choice(&["amount", "knockback"])?)
        } else if operation == "inventory.give" || operation == "inventory.consume" {
            Some(reader.field("result")?.literal_string("amount")?)
        } else {
            return reader.fail("actor callbacks support observation or replacement");
        }
    } else {
        if operation == "damage" || operation == "inventory.give" || operation == "inventory.consume" {
            return reader.fail("this source contract replaces actor callbacks only");
        }
        Some(reader.field("result")?.literal_string("boolean")?)
    };
    Ok(ModCallback {
        id,
        function,
        arguments,
        globals,
        operation,
        stage,
        result,
    })
}

fn console_value(reader: &SaveReader<'_>) -> Result<ModConsoleValue, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&[
        "float", "string", "vector", "argument", "arguments-text", "argument-count",
    ])?;
    match kind.as_str() {
        "float" => Ok(ModConsoleValue::Float {
            value: reader.field("value")?.number()?,
        }),
        "string" => Ok(ModConsoleValue::Text {
            value: reader.field("value")?.string()?,
        }),
        "vector" => Ok(ModConsoleValue::Vector {
            value: read_vector(&reader.field("value")?)?,
        }),
        "argument" => Ok(ModConsoleValue::Argument {
            index: reader.field("index")?.integer(0)?,
            kind: reader.field("type")?.choice(&["string", "float"])?,
        }),
        "arguments-text" => Ok(ModConsoleValue::ArgumentsText),
        _ => Ok(ModConsoleValue::ArgumentCount),
    }
}

fn input_output(reader: &SaveReader<'_>) -> Result<ModQcInputOutput, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&["field", "handler"])?;
    if kind == "field" {
        Ok(ModQcInputOutput::Field {
            field: reader.field("field")?.string()?,
        })
    } else {
        Ok(ModQcInputOutput::Handler {
            function: reader.field("function")?.string()?,
            inputs: reader
                .field("inputs")?
                .list(|value| value.choice(&["attack", "jump", "impulse", "forward-move", "side-move", "up-move"]))?,
        })
    }
}

/// One repeat statement.
#[derive(Clone, Debug, PartialEq)]
pub struct Statement {
    pub opcode: i64,
    pub a: i64,
    pub b: i64,
    pub c: i64,
}

/// Combat damage-scale documentation (the verified loop is not a value).
#[derive(Clone, Debug, PartialEq)]
pub struct QcDamageScale {
    pub kind: String,
    pub function: String,
    pub entry: i64,
    pub exit: i64,
    pub damage: i64,
    pub statements: Vec<Statement>,
}

/// One regular-scale site.
#[derive(Clone, Debug, PartialEq)]
pub struct RegularScaleSite {
    pub caller: String,
    pub statement: i64,
    pub scale: f64,
}

/// Armor flags.
#[derive(Clone, Debug, PartialEq)]
pub enum ArmorFlags {
    None,
    Bits { word: i64, no_armor: i64, no_power_armor: i64, no_regular_armor: i64, energy: i64 },
}

/// Armor stage.
#[derive(Clone, Debug, PartialEq)]
pub struct QcArmorStage {
    pub function: String,
    pub entry: i64,
    pub exit: i64,
    pub target: i64,
    pub damage: i64,
    pub saved: i64,
    pub regular_scale: Vec<RegularScaleSite>,
    pub flags: ArmorFlags,
    pub statements: Vec<Statement>,
}

/// Combat state.
#[derive(Clone, Debug, PartialEq)]
pub struct QcCombat {
    pub damage: ModSourceCall,
    pub damage_scale: Option<QcDamageScale>,
    pub armor_stage: Option<QcArmorStage>,
    pub empty_armor: Option<(String, f64)>,
}

fn statements(reader: &SaveReader<'_>) -> Result<Vec<Statement>, SaveFormatError> {
    reader.field("statements")?.list(|value| {
        Ok(Statement {
            opcode: value.field("opcode")?.integer(0)?,
            a: value.field("a")?.integer(i64::MIN)?,
            b: value.field("b")?.integer(i64::MIN)?,
            c: value.field("c")?.integer(i64::MIN)?,
        })
    })
}

fn armor_stage(reader: &SaveReader<'_>) -> Result<QcArmorStage, SaveFormatError> {
    let flags = reader.field("flags")?;
    let regular_field = reader.field("regularScale")?;
    Ok(QcArmorStage {
        function: reader.field("function")?.string()?,
        entry: reader.field("entry")?.integer(0)?,
        exit: reader.field("exit")?.integer(0)?,
        target: reader.field("target")?.integer(0)?,
        damage: reader.field("damage")?.integer(0)?,
        saved: reader.field("saved")?.integer(0)?,
        regular_scale: if regular_field.raw().is_none() {
            Vec::new()
        } else {
            regular_field.list(|site| {
                Ok(RegularScaleSite {
                    caller: site.field("caller")?.string()?,
                    statement: site.field("statement")?.integer(0)?,
                    scale: site.field("scale")?.number()?,
                })
            })?
        },
        flags: if flags.field("kind")?.choice(&["none", "bits"])? == "none" {
            ArmorFlags::None
        } else {
            ArmorFlags::Bits {
                word: flags.field("word")?.integer(0)?,
                no_armor: flags.field("noArmor")?.integer(0)?,
                no_power_armor: flags.field("noPowerArmor")?.integer(0)?,
                no_regular_armor: flags.field("noRegularArmor")?.integer(0)?,
                energy: flags.field("energy")?.integer(0)?,
            }
        },
        statements: statements(&reader.field("statements")?)?,
    })
}

/// Read combat state.
pub fn read_qc_combat(reader: &SaveReader<'_>) -> Result<QcCombat, SaveFormatError> {
    let scale = reader.field("damageScale")?;
    let damage_scale = if scale.raw().is_none() {
        None
    } else {
        let kind_field = scale.field("kind")?;
        let kind = if kind_field.raw().is_none() {
            "multiplier".to_string()
        } else {
            kind_field.choice(&["multiplier", "identity", "transform"])?
        };
        Some(QcDamageScale {
            kind,
            function: scale.field("function")?.string()?,
            entry: scale.field("entry")?.integer(0)?,
            exit: scale.field("exit")?.integer(0)?,
            damage: scale.field("damage")?.integer(28)?,
            statements: statements(&scale.field("statements")?)?,
        })
    };
    let empty_field = reader.field("emptyArmor")?;
    let empty_armor = if empty_field.raw().is_none() {
        None
    } else {
        Some((
            empty_field
                .field("item")?
                .choice(&["q1:item_armor1", "q1:item_armor2", "q1:item_armorInv"])?,
            empty_field.field("absorption")?.finite()?,
        ))
    };
    Ok(QcCombat {
        damage: read_mod_source_call(&reader.field("damage")?)?,
        damage_scale,
        armor_stage: reader
            .field("armorStage")?
            .nullable(|v| armor_stage(&v))?,
        empty_armor,
    })
}

/// Protection admission.
#[derive(Clone, Debug, PartialEq)]
pub struct ProtectionAdmission {
    pub kind: String,
    pub owner: Option<String>,
}

/// Protection flags.
#[derive(Clone, Debug, PartialEq)]
pub struct ProtectionFlags {
    pub no_armor: i64,
    pub no_power_armor: i64,
    pub no_regular_armor: i64,
    pub energy: i64,
    pub radius: i64,
}

/// Protection absorb.
#[derive(Clone, Debug, PartialEq)]
pub enum ProtectionAbsorb {
    Function { call: ModSourceCall },
    Region { call: ModSourceCall, stage: QcArmorStage },
}

/// Regular protection storage.
#[derive(Clone, Debug, PartialEq)]
pub struct RegularProtectionStorage {
    pub points: String,
    pub item: Option<String>,
    pub selection: Option<(String, Option<i64>, Vec<(f64, Option<String>)>)>,
}

/// Powered protection storage.
#[derive(Clone, Debug, PartialEq)]
pub struct PoweredProtectionStorage {
    pub cells: String,
    pub kind: String,
    pub selection: Option<(String, Option<i64>, Vec<(f64, String)>)>,
}

/// One protection declaration.
#[derive(Clone, Debug, PartialEq)]
pub enum QcProtection {
    Regular {
        id: String,
        admission: Option<ProtectionAdmission>,
        absorb: ProtectionAbsorb,
        flags: ProtectionFlags,
        storage: RegularProtectionStorage,
    },
    Powered {
        id: String,
        absorb: ProtectionAbsorb,
        admission: Option<ProtectionAdmission>,
        flags: ProtectionFlags,
        storage: PoweredProtectionStorage,
    },
}

fn protection_admission(reader: &SaveReader<'_>) -> Result<ProtectionAdmission, SaveFormatError> {
    let kind = reader
        .field("kind")?
        .choice(&["claim", "replace-primary", "replace-current-primary"])?;
    let owner = if kind == "replace-primary" {
        Some(namespaced(&reader.field("owner")?)?)
    } else {
        None
    };
    Ok(ProtectionAdmission { kind, owner })
}

fn protection(reader: &SaveReader<'_>) -> Result<QcProtection, SaveFormatError> {
    let admission = reader.field("admission")?;
    let source = reader.field("absorb")?;
    let absorb = if source.field("kind")?.choice(&["function", "region"])? == "function" {
        ProtectionAbsorb::Function {
            call: read_mod_source_call(&source.field("call")?)?,
        }
    } else {
        ProtectionAbsorb::Region {
            call: read_mod_source_call(&source.field("call")?)?,
            stage: armor_stage(&source.field("stage")?)?,
        }
    };
    let flags = reader.field("flags")?;
    let flags = ProtectionFlags {
        no_armor: flags.field("noArmor")?.integer(0)?,
        no_power_armor: flags.field("noPowerArmor")?.integer(0)?,
        no_regular_armor: flags.field("noRegularArmor")?.integer(0)?,
        energy: flags.field("energy")?.integer(0)?,
        radius: flags.field("radius")?.integer(0)?,
    };
    let id = namespaced(&reader.field("id")?)?;
    let admission = admission
        .nullable(|v| protection_admission(&v))?;
    let storage = reader.field("storage")?;
    let selection = storage.field("selection")?;
    if reader.field("channel")?.choice(&["regular", "powered"])? == "regular" {
        let selection = if selection.raw().is_none() {
            None
        } else {
            let mask_field = selection.field("mask")?;
            let mask = if mask_field.raw().is_none() {
                None
            } else {
                Some(mask_field.integer(0)?)
            };
            Some((
                selection.field("field")?.string()?,
                mask,
                selection
                    .field("values")?
                    .list(|entry| {
                        Ok((
                            entry.field("value")?.number()?,
                            entry
                                .field("item")?
                                .nullable(|item| namespaced(&item))?,
                        ))
                    })?,
            ))
        };
        Ok(QcProtection::Regular {
            id,
            admission,
            absorb,
            flags,
            storage: RegularProtectionStorage {
                points: storage.field("points")?.string()?,
                item: storage.field("item")?.nullable(|v| namespaced(&v))?,
                selection,
            },
        })
    } else {
        let selection = if selection.raw().is_none() {
            None
        } else {
            let mask_field = selection.field("mask")?;
            let mask = if mask_field.raw().is_none() {
                None
            } else {
                Some(mask_field.integer(0)?)
            };
            Some((
                selection.field("field")?.string()?,
                mask,
                selection.field("values")?.list(|entry| {
                    Ok((
                        entry.field("value")?.number()?,
                        entry.field("kind")?.choice(&["none", "screen", "shield"])?,
                    ))
                })?,
            ))
        };
        Ok(QcProtection::Powered {
            id,
            absorb,
            admission,
            flags,
            storage: PoweredProtectionStorage {
                cells: storage.field("cells")?.string()?,
                kind: storage.field("kind")?.choice(&["screen", "shield"])?,
                selection,
            },
        })
    }
}

/// One item definition.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemDefinition {
    pub item: String,
    pub label: String,
    pub icon: Option<crate::item_icon::SourceItemIcon>,
    pub admission: String,
    pub actions: Option<crate::mod_aux::SourceItemActionCalls<ModSourceCall>>,
    pub kind: String,
    pub held: Option<crate::held_weapon_decl::HeldWeapon>,
    pub ammo: Option<String>,
}

/// One item storage entry.
#[derive(Clone, Debug, PartialEq)]
pub enum ItemStorage {
    Bits { field: String, private_mask: i64, items: Vec<(String, i64)> },
    Counter { field: String, item: String, capacity_kind: String, capacity: f64, capacity_field: String },
}

/// One weapons stage selection.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponSelection {
    pub field: String,
    pub values: Vec<(f64, String)>,
}

/// Items state.
#[derive(Clone, Debug, PartialEq)]
pub struct QcItems {
    pub definitions: Vec<ItemDefinition>,
    pub storage: Vec<ItemStorage>,
    pub weapons: Option<QcWeapons>,
}

/// Weapons stage.
#[derive(Clone, Debug, PartialEq)]
pub struct QcWeapons {
    pub stage: crate::weapon_stage::WeaponStageDeclaration,
    pub selected: WeaponSelection,
    pub select: WeaponSelection,
    pub select_call: ModSourceCall,
    pub resume: Vec<ModSourceCall>,
    pub model_field: String,
    pub model_frame: String,
}

fn items(reader: &SaveReader<'_>) -> Result<QcItems, SaveFormatError> {
    let selection = |value: &SaveReader<'_>| -> Result<WeaponSelection, SaveFormatError> {
        Ok(WeaponSelection {
            field: value.field("field")?.string()?,
            values: value
                .field("values")?
                .list(|entry| {
                    Ok((
                        entry.field("value")?.finite()?,
                        namespaced(&entry.field("item")?)?,
                    ))
                })?,
        })
    };
    let weapons_field = reader.field("weapons")?;
    let weapons = if weapons_field.raw().is_none() {
        None
    } else {
        let model_reader = weapons_field.field("model")?;
        let select = selection(&weapons_field.field("select")?)?;
        let select_reader = weapons_field.field("select")?;
        let select_call = read_mod_source_call(&select_reader.field("call")?)?;
        Some(QcWeapons {
            stage: read_weapon_stage_declaration(weapons_field.field("stage")?)?,
            selected: selection(&weapons_field.field("selected")?)?,
            select: select.clone(),
            select_call,
            resume: weapons_field
                .field("resume")?
                .list(|value| read_mod_source_call(&value))?,
            model_field: model_reader.field("field")?.string()?,
            model_frame: model_reader.field("frame")?.string()?,
        })
    };
    Ok(QcItems {
        definitions: reader.field("definitions")?.list(|entry| {
            let actions_field = entry.field("actions")?;
            let actions = if actions_field.raw().is_none() {
                None
            } else {
                Some(read_item_actions(&actions_field, |value| read_mod_source_call(&value))?)
            };
            let icon_field = entry.field("icon")?;
            let icon = icon_field.nullable(|v| read_item_icon_declaration(&v))?;
            let base = ItemDefinition {
                item: namespaced(&entry.field("item")?)?,
                label: entry.field("label")?.string()?,
                icon,
                admission: entry.field("admission")?.choice(&["add", "replace-primary"])?,
                actions,
                kind: String::new(),
                held: None,
                ammo: None,
            };
            if entry.field("kind")?.choice(&["counter", "weapon"])? == "counter" {
                Ok(ItemDefinition {
                    kind: "counter".to_string(),
                    ..base
                })
            } else {
                let held_field = entry.field("held")?;
                let held = if held_field.raw().is_none() {
                    None
                } else {
                    Some(crate::held_weapon_decl::read_held_weapon_declaration(
                        held_field.raw().expect("held present"),
                    )?)
                };
                let ammo_field = entry.field("ammo")?;
                let ammo = entry.field("ammo")?.nullable(|v| namespaced(&v))?; let _ = ammo_field;
                Ok(ItemDefinition {
                    kind: "weapon".to_string(),
                    held,
                    ammo,
                    ..base
                })
            }
        })?,
        storage: reader.field("storage")?.list(|entry| {
            let field = entry.field("field")?.string()?;
            if entry.field("kind")?.choice(&["counter", "bits"])? == "bits" {
                Ok(ItemStorage::Bits {
                    field,
                    private_mask: entry.field("privateMask")?.integer(0)?,
                    items: entry.field("items")?.list(|value| {
                        Ok((
                            namespaced(&value.field("item")?)?,
                            value.field("mask")?.integer(1)?,
                        ))
                    })?,
                })
            } else {
                let capacity = entry.field("capacity")?;
                let capacity_kind = capacity.field("kind")?.choice(&["constant", "field"])?;
                Ok(ItemStorage::Counter {
                    field,
                    item: namespaced(&entry.field("item")?)?,
                    capacity_kind: capacity_kind.clone(),
                    capacity: if capacity_kind == "constant" {
                        capacity.field("value")?.finite()?
                    } else {
                        0.0
                    },
                    capacity_field: if capacity_kind == "field" {
                        capacity.field("field")?.string()?
                    } else {
                        String::new()
                    },
                })
            }
        })?,
        weapons,
    })
}

fn commands(reader: &SaveReader<'_>) -> Result<Vec<(String, String, Vec<ModConsoleValue>, Vec<(String, ModConsoleValue)>)>, SaveFormatError> {
    reader.list(|entry| {
        Ok((
            entry.field("name")?.string()?,
            entry.field("function")?.string()?,
            entry
                .field("arguments")?
                .list(|value| console_value(&value))?,
            entry.field("globals")?.list(|global| {
                Ok((
                    global.field("name")?.string()?,
                    console_value(&global.field("value")?)?,
                ))
            })?,
        ))
    })
}

/// Read a QuakeC mod declaration.
pub fn read_quakec_mod_declaration(
    reader: &SaveReader<'_>,
) -> Result<ModCallbackDeclaration, SaveFormatError> {
    let program = reader.field("program")?;
    let clients = reader.field("clients")?;
    let combat = reader.field("combat")?;
    let initialize = reader.field("initialize")?;
    let frame = reader.field("frame")?;
    let cvars = reader.field("cvars")?;
    let commands_field = reader.field("commands")?;
    let objectives = read_source_objectives(
        &reader.field("objectives")?,
        |value| objective_storage(&value),
        |value| objective_storage(&value),
        |value| read_mod_source_call(&value),
    )?;
    let actor_fields = reader
        .field("actorFields")?
        .list(|value| field(&value))?;
    let callbacks = reader.field("callbacks")?.list(|value| callback(&value))?;
    let presentation = reader.field("clientPresentation")?.nullable(|value| {
        Ok((
            value.field("hud")?.choice(&["none", "replace-vitals"])?,
            value.field("view")?.choice(&["none", "set-view"])?,
        ))
    })?;
    let clients = if clients.raw().is_none() || matches!(clients.raw(), Some(Value::Null)) {
        None
    } else {
        let outputs = clients.field("outputs")?.nullable(|value| {
            read_client_output_declarations(&value, |entry| read_mod_source_value(&entry), |entry| read_mod_source_value(&entry))
        })?;
        let admit = clients.field("admit")?.list(|value| read_mod_source_call(&value))?;
        let userinfo = clients.field("userinfo")?.list(|value| read_mod_source_call(&value))?;
        let disconnect = clients.field("disconnect")?.list(|value| read_mod_source_call(&value))?;
        let frame = clients.field("frame")?.nullable(|value| value.list(|entry| read_mod_source_call(&entry)))?;
        let input = clients.field("input")?.nullable(|value| read_mod_client_input(&value, |entry| read_mod_source_call(&entry), Some(input_output)))?;
        Some(ModClients {
            maximum: clients.field("maximum")?.integer(1)?,
            outputs,
            admit,
            userinfo,
            disconnect,
            frame,
            input,
        })
    };
    let initialize = initialize
        .nullable(|value| value.list(|entry| read_mod_source_call(&entry)))?
        .unwrap_or_default();
    let frame = frame
        .nullable(|value| read_mod_source_call(&value))?;
    let cvars = cvars
        .nullable(|value| {
            value.list(|entry| {
                Ok((
                    entry.field("name")?.string()?,
                    entry.field("value")?.string()?,
                ))
            })
        })?
        .unwrap_or_default();
    let commands = commands_field
        .nullable(|value| commands(&value))?
        .unwrap_or_default();
    let protection = reader.field("protection")?.nullable(|value| value.list(|entry| protection(&entry)))?.unwrap_or_default();
    let pickups = reader.field("pickups")?.nullable(|value| value.list(|entry| read_mod_pickup_rule(&entry, |entry| read_mod_source_call(&entry))))?.unwrap_or_default();
    let items = reader.field("items")?.nullable(|value| items(&value))?;
    let combat = combat.nullable(|value| read_qc_combat(&value))?;
    Ok(ModCallbackDeclaration {
        version: reader.field("version")?.literal_i64(1)?,
        runtime: reader.field("runtime")?.literal_string("quakec")?,
        program_path: normalize_resource_path(&program.field("path")?.string()?).map_err(|message| SaveFormatError {
            path: "program.path".to_string(),
            message,
        })?,
        program_digest: read_digest(program.field("digest")?.raw().ok_or_else(|| SaveFormatError { path: "program.digest".to_string(), message: "expected a SHA-256 content digest".to_string() })?)?,
        objectives,
        actor_fields,
        callbacks,
        presentation,
        clients,
        initialize,
        frame,
        cvars,
        commands,
        protection,
        pickups,
        items,
        combat,
    })
}

/// Clients section of a mod declaration.
#[derive(Clone, Debug, PartialEq)]
pub struct ModClients {
    pub maximum: i64,
    pub outputs: Option<Vec<crate::mod_aux::ModClientOutput<ModCallbackValue, ModCallbackValue>>>,
    pub admit: Vec<ModSourceCall>,
    pub userinfo: Vec<ModSourceCall>,
    pub disconnect: Vec<ModSourceCall>,
    pub frame: Option<Vec<ModSourceCall>>,
    pub input: Option<Vec<crate::mod_aux::ModClientInput<ModSourceCall, ModQcInputOutput>>>,
}

/// A mod callback declaration.
#[derive(Clone, Debug, PartialEq)]
pub struct ModCallbackDeclaration {
    pub version: i64,
    pub runtime: String,
    pub program_path: String,
    pub program_digest: String,
    pub objectives: Vec<quake_contracts::source_match::SourceObjectiveDeclaration<QcObjectiveStorage, QcObjectiveStorage, ModSourceCall>>,
    pub actor_fields: Vec<ModActorField>,
    pub callbacks: Vec<ModCallback>,
    pub presentation: Option<(String, String)>,
    pub clients: Option<ModClients>,
    pub initialize: Vec<ModSourceCall>,
    pub frame: Option<ModSourceCall>,
    pub cvars: Vec<(String, String)>,
    pub commands: Vec<(String, String, Vec<ModConsoleValue>, Vec<(String, ModConsoleValue)>)>,
    pub protection: Vec<QcProtection>,
    pub pickups: Vec<crate::mod_aux::ModPickupRule<ModSourceCall>>,
    pub items: Option<QcItems>,
    pub combat: Option<QcCombat>,
}

/// `readGameplayModDeclaration`: dispatch on the declared runtime.
pub fn read_gameplay_mod_declaration(
    reader: &SaveReader<'_>,
) -> Result<GameplayModDeclaration, SaveFormatError> {
    match reader.field("runtime")?.choice(&["quakec", "qvm", "native"])?.as_str() {
        "quakec" => Ok(GameplayModDeclaration::Quakec(read_quakec_mod_declaration(reader)?)),
        "qvm" => Ok(GameplayModDeclaration::Qvm(crate::qvm_callbacks::read_qvm_mod_declaration(reader)?)),
        "native" => Ok(GameplayModDeclaration::Native(crate::native_callbacks::read_native_mod_declaration(reader)?)),
        other => Err(SaveFormatError {
            path: "mod.runtime".to_string(),
            message: format!("{other} mod declarations are not yet ported"),
        }),
    }
}

/// Runtime-dispatched gameplay declaration.
#[derive(Clone, Debug, PartialEq)]
pub enum GameplayModDeclaration {
    Quakec(ModCallbackDeclaration),
    Qvm(crate::qvm_callbacks::QvmModDeclaration),
    Native(crate::native_callbacks::NativeModDeclaration),
}

/// `parseGameplayModDeclaration`: parse bytes as a gameplay declaration.
pub fn parse_gameplay_mod_declaration(
    bytes: &[u8],
) -> Result<GameplayModDeclaration, SaveFormatError> {
    let text = String::from_utf8(bytes.to_vec()).map_err(|_| SaveFormatError {
        path: "json".to_string(),
        message: "declaration is not valid UTF-8".to_string(),
    })?;
    let value: Value = serde_json::from_str(&text).map_err(|_| SaveFormatError {
        path: "json".to_string(),
        message: "declaration is not valid JSON".to_string(),
    })?;
    read_gameplay_mod_declaration(&SaveReader::with_path(&value, "mod"))
}

/// Read mod callbacks from a JSON document.
pub fn read_mod_callbacks(bytes: &[u8]) -> Result<GameplayModDeclaration, SaveFormatError> {
    parse_gameplay_mod_declaration(bytes)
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
            "runtime": "quakec",
            "program": {"path": "progs.dat", "digest": digest()},
            "objectives": [],
            "actorFields": [],
            "callbacks": [],
            "clientPresentation": null,
            "clients": null,
            "initialize": [],
            "frame": null,
            "cvars": [],
            "commands": [],
            "protection": [],
            "pickups": [],
            "items": null,
            "combat": null
        })
    }

    #[test]
    fn decodes_empty_declaration() {
        let value = empty_declaration();
        let decoded = read_quakec_mod_declaration(&SaveReader::with_path(&value, "mod")).unwrap();
        assert_eq!(decoded.version, 1);
        assert_eq!(decoded.runtime, "quakec");
        assert_eq!(decoded.program_path, "progs.dat");
        assert_eq!(decoded.program_digest, digest());
        assert!(decoded.objectives.is_empty());
        assert!(decoded.actor_fields.is_empty());
        assert!(decoded.callbacks.is_empty());
        assert_eq!(decoded.clients, None);
        assert!(decoded.protection.is_empty());
        assert!(decoded.pickups.is_empty());
        assert_eq!(decoded.items, None);
        assert_eq!(decoded.combat, None);
    }

    #[test]
    fn decodes_observe_callback() {
        let mut value = empty_declaration();
        value["callbacks"] = json!([{
            "id": "mod:hit",
            "function": "on_hit",
            "arguments": [],
            "globals": [],
            "operation": "damage",
            "stage": "observe"
        }]);
        let decoded = read_quakec_mod_declaration(&SaveReader::with_path(&value, "mod")).unwrap();
        assert_eq!(decoded.callbacks.len(), 1);
        assert_eq!(decoded.callbacks[0].id, "mod:hit");
        assert_eq!(decoded.callbacks[0].function, "on_hit");
        assert_eq!(decoded.callbacks[0].operation, "damage");
        assert_eq!(decoded.callbacks[0].stage, "observe");
        assert_eq!(decoded.callbacks[0].result, None);
    }

    #[test]
    fn rejects_bad_version_and_digest() {
        let mut bad_version = empty_declaration();
        bad_version["version"] = json!(2);
        assert!(read_quakec_mod_declaration(&SaveReader::with_path(&bad_version, "mod")).is_err());
        let mut bad_digest = empty_declaration();
        bad_digest["program"]["digest"] = json!("not-a-digest");
        assert!(read_quakec_mod_declaration(&SaveReader::with_path(&bad_digest, "mod")).is_err());
        let mut unnamespaced = empty_declaration();
        unnamespaced["callbacks"] = json!([{
            "id": "hit",
            "function": "on_hit",
            "arguments": [],
            "globals": [],
            "operation": "damage",
            "stage": "observe"
        }]);
        assert!(read_quakec_mod_declaration(&SaveReader::with_path(&unnamespaced, "mod")).is_err());
    }

    #[test]
    fn rejects_over_eight_arguments() {
        let mut value = empty_declaration();
        value["callbacks"] = json!([{
            "id": "mod:hit",
            "function": "on_hit",
            "arguments": [{"kind": "float", "value": 1.0}, {"kind": "float", "value": 2.0}, {"kind": "float", "value": 3.0}, {"kind": "float", "value": 4.0}, {"kind": "float", "value": 5.0}, {"kind": "float", "value": 6.0}, {"kind": "float", "value": 7.0}, {"kind": "float", "value": 8.0}, {"kind": "float", "value": 9.0}],
            "globals": [],
            "operation": "damage",
            "stage": "observe"
        }]);
        assert!(read_quakec_mod_declaration(&SaveReader::with_path(&value, "mod")).is_err());
    }

    #[test]
    fn dispatcher_routes_by_runtime() {
        let value = empty_declaration();
        let decoded = read_gameplay_mod_declaration(&SaveReader::with_path(&value, "mod")).unwrap();
        assert!(matches!(decoded, GameplayModDeclaration::Quakec(ref inner) if inner.runtime == "quakec"));
        let mut other = value.clone();
        other["runtime"] = json!("qvm");
        assert!(read_gameplay_mod_declaration(&SaveReader::with_path(&other, "mod")).is_err());
        let mut bogus = value.clone();
        bogus["runtime"] = json!("bogus");
        assert!(read_gameplay_mod_declaration(&SaveReader::with_path(&bogus, "mod")).is_err());
        let bytes = serde_json::to_vec(&value).unwrap();
        assert!(matches!(
            parse_gameplay_mod_declaration(&bytes).unwrap(),
            GameplayModDeclaration::Quakec(ref inner) if inner.runtime == "quakec"
        ));
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC mod declaration validation.
//! Port of `src/compat/qc/mod-validation.ts` (`validateQcMod`):
//! digest, client outputs, actor-field types/overlap, client
//! presentation, clients, objectives, commands, cvars, callbacks,
//! and combat legs, with pickups/protection/items/objectives
//! composed from their module kernels.
//!
//! The crate contract's `ModActorField` rows carry no field name
//! (the TS row is `{ field, binding, ... }`), so field-name
//! validation takes named bindings alongside the declaration:
//! the app supplies `named_fields` from the source declaration.

use std::collections::{HashMap, HashSet};

use quake_contracts::mod_callbacks::{
    ModActorField, ModCallbackDeclaration, ModCallbackValue, ModClientInput, ModSourceCall,
};
use quake_contracts::mod_client_outputs::ModClientOutputDeclaration;
use quake_contracts::source_match::SourceMatchField;

use crate::qc_mod_combat::validate_qc_mod_combat;
use crate::qc_mod_protection::validate_protection_flags;
use crate::qc_source_call::{validate_qc_source_call, CallbackValue, QcFunction, SourceCall};

/// Program field: (name, type, offset in words).
pub type ProgramFields = Vec<(String, String, usize)>;

/// Program global: (name, type).
pub type ProgramGlobals = Vec<(String, String)>;

/// Program function table (name -> function).
pub type ProgramFunctions = HashMap<String, FunctionShape>;

/// Program function shape.
#[derive(Clone, Debug, PartialEq)]
pub struct FunctionShape {
    pub index: usize,
    pub first_statement: usize,
    pub named_builtin: bool,
    pub parameter_sizes: Vec<usize>,
}

/// One named actor-field binding (field name + contract row).
#[derive(Clone, Debug, PartialEq)]
pub struct NamedBinding {
    pub field: String,
    pub entry: ModActorField,
}

/// Binding name for a contract row.
pub fn binding_name(entry: &ModActorField) -> String {
    match entry {
        ModActorField::Match(SourceMatchField::Score) => "score".to_string(),
        ModActorField::Match(SourceMatchField::Team { .. }) => "team".to_string(),
        ModActorField::Binding { binding } => binding.clone(),
        ModActorField::ClientFlags { .. } => "client-flags".to_string(),
        ModActorField::ClientInput { .. } => "client-input".to_string(),
        ModActorField::Userinfo { .. } => "userinfo".to_string(),
        ModActorField::Inventory { .. } => "inventory".to_string(),
        ModActorField::Constant { .. } => "constant".to_string(),
    }
}

/// Expected QC field type for a binding (`validateQcMod` type leg).
pub fn expected_field_type(entry: &ModActorField) -> &'static str {
    match entry {
        ModActorField::Match(SourceMatchField::Score)
        | ModActorField::Match(SourceMatchField::Team { .. }) => "float",
        ModActorField::Binding { binding } => match binding.as_str() {
            "private" | "constant" | "client-input" => "any",
            "classname" | "userinfo" => "string",
            "think" => "function",
            "team" | "score" | "health" | "inventory" | "nextthink" | "client-flags" => "float",
            _ => "vector",
        },
        ModActorField::ClientFlags { .. } => "float",
        ModActorField::ClientInput { input, .. } => {
            if *input == ModClientInput::ViewAngles { "vector" } else { "float" }
        }
        ModActorField::Userinfo { .. } => "string",
        ModActorField::Inventory { .. } => "float",
        ModActorField::Constant { .. } => "any",
    }
}

/// Private flag mask rule: within the source 24-bit word and clear
/// of canonical bits 8/128.
pub fn flag_mask_ok(mask: f64) -> bool {
    mask.trunc() == mask && mask >= 0.0 && mask <= 0x7f_ffff as f64 && (mask as i64 & (8 | 128)) == 0
}

fn field_type(fields: &ProgramFields, name: &str) -> Option<String> {
    fields.iter().find(|(entry, _, _)| entry == name).map(|(_, kind, _)| kind.clone())
}

fn binding_is(named: &[NamedBinding], field: &str, binding: &str) -> bool {
    named.iter().any(|entry| entry.field == field && binding_name(&entry.entry) == binding)
}

/// `validateQcMod`: full declaration validation. Sections mirror
/// the TS order; `program_digest` is the loaded program digest.
/// `named` supplies field names for the actor-field rows.
pub fn validate_qc_mod(
    fields: &ProgramFields,
    globals: &ProgramGlobals,
    functions: &ProgramFunctions,
    declaration: &ModCallbackDeclaration,
    named: &[NamedBinding],
    program_digest: &str,
) -> Result<(), String> {
    if declaration.program_digest != program_digest {
        return Err("Gameplay mod program differs from its declared artifact digest".to_string());
    }
    validate_client_outputs(fields, named, declaration)?;
    validate_pickups(globals, functions, declaration)?;
    validate_protection(globals, functions, declaration)?;
    validate_items(globals, functions, declaration)?;
    validate_actor_fields(fields, named)?;
    validate_clients(globals, functions, declaration)?;
    validate_commands(declaration)?;
    validate_initialize_frame(globals, functions, declaration)?;
    validate_cvars(declaration)?;
    validate_callbacks(globals, functions, declaration)?;
    if let Some(combat) = &declaration.combat {
        let combat_fields: Vec<(String, String)> = fields.iter().map(|(name, kind, _)| (name.clone(), kind.clone())).collect();
        validate_qc_mod_combat(&combat_fields, combat, &HashSet::new())?;
    }
    Ok(())
}

/// Client-output leg: scalar/vector field bindings, body shape,
/// and flag-mask outputs.
pub fn validate_client_outputs(
    fields: &ProgramFields,
    named: &[NamedBinding],
    declaration: &ModCallbackDeclaration,
) -> Result<(), String> {
    if let Some(clients) = &declaration.clients {
        let output_field = |name: &str, vector: bool| -> Result<(), String> {
            let expected = if vector { "vector" } else { "float" };
            let valid = field_type(fields, name).as_deref() == Some(expected)
                && named.iter().any(|entry| {
                    entry.field == name
                        && (binding_name(&entry.entry) == "private"
                            || (vector && ["view-offset", "bounds-min", "bounds-max"].contains(&binding_name(&entry.entry).as_str()))
                            || (!vector && binding_name(&entry.entry) == "client-flags"))
                });
            if !valid {
                return Err("QC client outputs require declared private fields or the explicit view-offset field".to_string());
            }
            Ok(())
        };
        for output in &clients.outputs {
            match output {
                ModClientOutputDeclaration::BodyShape { min, max } => {
                    if !binding_is(named, min, "bounds-min") || !binding_is(named, max, "bounds-max") {
                        return Err("Client body shape must name its declared source mins/maxs".to_string());
                    }
                }
                ModClientOutputDeclaration::ViewOffset { field } => output_field(field, true)?,
                ModClientOutputDeclaration::ViewOffsetHeight { .. } => {}
                ModClientOutputDeclaration::MovementMode { field, mask, .. } => {
                    if !binding_is(named, field, "client-flags") {
                        return Err("QC client outputs require declared private fields or the explicit view-offset field".to_string());
                    }
                    match mask {
                        Some(mask) if flag_mask_ok(*mask) => {}
                        _ => return Err("QC client flag outputs must name an explicit mask of source-private bits".to_string()),
                    }
                }
                ModClientOutputDeclaration::Stance { field, mask, .. } => {
                    if !binding_is(named, field, "client-flags") {
                        return Err("QC client outputs require declared private fields or the explicit view-offset field".to_string());
                    }
                    match mask {
                        Some(mask) if flag_mask_ok(*mask) => {}
                        _ => return Err("QC client flag outputs must name an explicit mask of source-private bits".to_string()),
                    }
                }
            }
        }
    }
    Ok(())
}

/// Actor-field leg: duplicate authorities, think/nextthink
/// pairing, per-binding rules, type checks, and word overlap.
pub fn validate_actor_fields(fields: &ProgramFields, named: &[NamedBinding]) -> Result<(), String> {
    for binding in ["team", "score"] {
        if named.iter().filter(|entry| binding_name(&entry.entry) == binding).count() > 1 {
            return Err(format!("Duplicate original {binding} authority field"));
        }
    }
    let think = named.iter().filter(|entry| binding_name(&entry.entry) == "think").count();
    let nextthink = named.iter().filter(|entry| binding_name(&entry.entry) == "nextthink").count();
    if think != nextthink || think > 1 {
        return Err("Mod source scheduling requires one think and one nextthink binding together".to_string());
    }
    let mut words: HashSet<usize> = HashSet::new();
    for entry in named {
        match &entry.entry {
            ModActorField::Match(field) => quake_contracts::source_match::validate_source_match_field(field)?,
            ModActorField::ClientFlags { grounded, private_mask } => {
                if let Some(mask) = private_mask {
                    if !(mask.trunc() == *mask) || *mask < 0.0 || *mask > 0x7f_ffff as f64 || ((*mask as i64) & (8 | 128 | if *grounded { 512 } else { 0 })) != 0 {
                        return Err("Mod private client flags overlap canonical flags or exceed the source flag word".to_string());
                    }
                }
            }
            ModActorField::ClientInput { input, update, scale } => {
                if update == "nonzero" && *input == ModClientInput::ViewAngles {
                    return Err("Mod client input fields require declared applications and scalar nonzero updates".to_string());
                }
                if let Some(scale) = scale {
                    if !scale.is_finite() || *scale == 0.0 || *input == ModClientInput::ViewAngles {
                        return Err("QC input scale requires a finite nonzero scalar encoding".to_string());
                    }
                }
            }
            ModActorField::Userinfo { key } => {
                if key.is_empty() || key.contains('\\') || key.contains('\0') {
                    return Err("Mod userinfo field requires a declared client and valid info key".to_string());
                }
            }
            _ => {}
        }
        let expected = expected_field_type(&entry.entry);
        let actual = field_type(fields, &entry.field)
            .ok_or_else(|| format!("Missing mod actor field {}", entry.field))?;
        if expected != "any" && actual != expected {
            return Err(format!("Mod actor field {} requires {expected}, found {actual}", entry.field));
        }
        let offset = fields
            .iter()
            .find(|(name, _, _)| name == &entry.field)
            .map(|(_, _, offset)| *offset)
            .ok_or_else(|| format!("Missing mod actor field {}", entry.field))?;
        let width = if expected == "vector" { 3 } else { 1 };
        for word in offset..offset + width {
            if !words.insert(word) {
                return Err(format!("Overlapping mod actor field {}", entry.field));
            }
        }
    }
    Ok(())
}

fn validate_pickups(
    globals: &ProgramGlobals,
    functions: &ProgramFunctions,
    declaration: &ModCallbackDeclaration,
) -> Result<(), String> {
    // The clients requirement lives inside the per-pickup loop in TS
    // (`mod-validation.ts`); with no pickups it never fires.
    if !declaration.pickups.is_empty() {
        let ids: Vec<String> = declaration.pickups.iter().map(|rule| rule.id.clone()).collect();
        let offered: Vec<Vec<String>> = declaration.pickups.iter().map(|rule| rule.offered.clone()).collect();
        validate_pickup_declarations(declaration.clients.is_some(), &ids, &offered)?;
    }
    let (global_map, function_map) = source_maps(globals, functions);
    let pickup_inputs: HashSet<&str> = HashSet::from([
        "self", "other", "item", "time", "pickup-count", "pickup-has-count", "pickup-dropped",
    ]);
    for rule in &declaration.pickups {
        match &rule.operation {
            quake_contracts::original_pickups::OriginalPickupOperation::BooleanGrant { grant } => {
                validate_qc_source_call(&function_map, &global_map, &source_call(grant), &pickup_inputs, "pickup")?;
            }
            quake_contracts::original_pickups::OriginalPickupOperation::GateThenGrant { gate, grant, .. } => {
                validate_qc_source_call(&function_map, &global_map, &source_call(gate), &pickup_inputs, "pickup")?;
                validate_qc_source_call(&function_map, &global_map, &source_call(grant), &pickup_inputs, "pickup")?;
            }
        }
    }
    Ok(())
}

fn validate_protection(
    globals: &ProgramGlobals,
    functions: &ProgramFunctions,
    declaration: &ModCallbackDeclaration,
) -> Result<(), String> {
    let mut channels: HashSet<&'static str> = HashSet::new();
    for definition in &declaration.protection {
        if declaration.clients.is_none() || !channels.insert(crate::qc_mod_protection::protection_channel_name(definition)) {
            return Err("QC protection requires clients and one declaration per channel".to_string());
        }
        validate_protection_flags(&definition.flags)?;
    }
    let (global_map, function_map) = source_maps(globals, functions);
    let absorb_inputs: HashSet<&str> = HashSet::from([
        "self",
        "attacker",
        "inflictor",
        "amount",
        "knockback",
        "damage-flags",
        "regular-protection-scale",
        "direction",
        "point",
        "normal",
        "time",
    ]);
    for definition in &declaration.protection {
        let call = match &definition.absorb {
            quake_contracts::mod_callbacks::ModQcAbsorb::Function { call } => call,
            quake_contracts::mod_callbacks::ModQcAbsorb::Region { call, .. } => call,
        };
        validate_qc_source_call(&function_map, &global_map, &source_call(call), &absorb_inputs, "protection")?;
    }
    Ok(())
}

fn validate_items(
    globals: &ProgramGlobals,
    functions: &ProgramFunctions,
    declaration: &ModCallbackDeclaration,
) -> Result<(), String> {
    let Some(items) = &declaration.items else {
        return Ok(());
    };
    let (global_map, function_map) = source_maps(globals, functions);
    let actor_time: HashSet<&str> = HashSet::from(["self", "time"]);
    if let Some(weapons) = &items.weapons {
        validate_qc_source_call(&function_map, &global_map, &source_call(&weapons.select.call), &actor_time, "source weapon")?;
        for call in &weapons.resume {
            validate_qc_source_call(&function_map, &global_map, &source_call(call), &actor_time, "source weapon")?;
        }
    }
    for definition in &items.definitions {
        if let Some(actions) = &definition.actions {
            if let Some(call) = &actions.use_ {
                validate_qc_source_call(&function_map, &global_map, &source_call(call), &actor_time, "source item action")?;
            }
            if let Some(call) = &actions.drop {
                validate_qc_source_call(&function_map, &global_map, &source_call(call), &actor_time, "source item action")?;
            }
        }
    }
    Ok(())
}

fn validate_initialize_frame(
    globals: &ProgramGlobals,
    functions: &ProgramFunctions,
    declaration: &ModCallbackDeclaration,
) -> Result<(), String> {
    let (global_map, function_map) = source_maps(globals, functions);
    let actor_time: HashSet<&str> = HashSet::from(["self", "time"]);
    for call in &declaration.initialize {
        validate_qc_source_call(&function_map, &global_map, &source_call(call), &actor_time, "initialization")?;
    }
    if let Some(frame) = &declaration.frame {
        let frame_inputs: HashSet<&str> = HashSet::from(["self", "time", "elapsed"]);
        validate_qc_source_call(&function_map, &global_map, &source_call(frame), &frame_inputs, "source frame")?;
    }
    Ok(())
}

/// Client-presentation field leg (`validateQcMod` clientPresentation).
pub fn validate_client_presentation_fields(fields: &ProgramFields, hud: bool, view: bool) -> Result<(), String> {
    if hud {
        for name in ["health", "armorvalue"] {
            if field_type(fields, name).as_deref() != Some("float") {
                return Err(format!("QC status requires original {name}"));
            }
        }
    }
    if view {
        for name in ["origin", "angles", "view_ofs"] {
            if field_type(fields, name).as_deref() != Some("vector") {
                return Err(format!("QC view requires original {name}"));
            }
        }
    }
    Ok(())
}

fn validate_clients(
    globals: &ProgramGlobals,
    functions: &ProgramFunctions,
    declaration: &ModCallbackDeclaration,
) -> Result<(), String> {
    if let Some(clients) = &declaration.clients {
        if clients.maximum < 1 || clients.maximum >= 8191 {
            return Err("Mod client capacity must fit reserved QuakeC edicts".to_string());
        }
        let (global_map, function_map) = source_maps(globals, functions);
        let lifecycle: HashSet<&str> = HashSet::from(["self", "time"]);
        for call in clients.admit.iter().chain(&clients.userinfo).chain(&clients.disconnect) {
            validate_qc_source_call(&function_map, &global_map, &source_call(call), &lifecycle, "client lifecycle")?;
        }
        let frame_inputs: HashSet<&str> = HashSet::from(["self", "time", "elapsed"]);
        for call in &clients.frame {
            validate_qc_source_call(&function_map, &global_map, &source_call(call), &frame_inputs, "client frame")?;
        }
        for binding in &clients.input {
            for call in &binding.calls {
                let input_inputs: HashSet<&str> = HashSet::from([
                    "self", "time", "elapsed", "view-angles", "attack", "jump", "impulse",
                    "forward-move", "side-move", "up-move",
                ]);
                validate_qc_source_call(&function_map, &global_map, &source_call(call), &input_inputs, "client input")?;
            }
        }
    }
    Ok(())
}

/// Command leg: single token, no semicolon, case-fold duplicates.
pub fn validate_commands(declaration: &ModCallbackDeclaration) -> Result<(), String> {
    let mut seen: HashSet<String> = HashSet::new();
    for command in &declaration.commands {
        let folded = ascii_fold(&command.name);
        // `tokenizeCommand` argv must be exactly the command name.
        if command.name.split_whitespace().count() != 1 || command.name.contains(';') || !seen.insert(folded) {
            return Err(format!("Invalid or duplicate mod command {}", command.name));
        }
    }
    Ok(())
}

fn validate_cvars(declaration: &ModCallbackDeclaration) -> Result<(), String> {
    let mut seen: HashSet<&str> = HashSet::new();
    for variable in &declaration.cvars {
        if !seen.insert(variable.name.as_str()) {
            return Err(format!("Duplicate mod cvar {}", variable.name));
        }
    }
    Ok(())
}

fn validate_callbacks(
    globals: &ProgramGlobals,
    functions: &ProgramFunctions,
    declaration: &ModCallbackDeclaration,
) -> Result<(), String> {
    let (global_map, function_map) = source_maps(globals, functions);
    let mut seen: HashSet<&str> = HashSet::new();
    for callback in &declaration.callbacks {
        if !seen.insert(callback.binding.id.as_str()) {
            return Err(format!("Duplicate mod callback {}", callback.binding.id));
        }
        let available: HashSet<&str> = MOD_CALLBACK_INPUTS.iter().copied().collect();
        validate_qc_source_call(&function_map, &global_map, &source_call(&callback.call), &available, &callback.binding.id)?;
    }
    Ok(())
}

/// `modCallbackInputs`: every callback input is available.
pub const MOD_CALLBACK_INPUTS: &[&str] = &[
    "self", "other", "activator", "attacker", "inflictor", "amount", "damage-flags",
    "regular-protection-scale", "knockback", "point", "direction", "normal", "item", "time",
    "elapsed", "result", "pickup-count", "pickup-has-count", "pickup-dropped", "view-angles",
    "attack", "jump", "impulse", "forward-move", "side-move", "up-move",
];

fn source_maps<'a>(
    globals: &'a ProgramGlobals,
    functions: &'a ProgramFunctions,
) -> (HashMap<String, &'static str>, HashMap<String, QcFunction>) {
    let global_map: HashMap<String, &'static str> = globals
        .iter()
        .map(|(name, kind)| (name.clone(), match kind.as_str() {
            "float" => "float",
            "vector" => "vector",
            "entity" => "entity",
            "string" => "string",
            _ => "float",
        }))
        .collect();
    let function_map: HashMap<String, QcFunction> = functions
        .iter()
        .map(|(name, function)| {
            (
                name.clone(),
                QcFunction {
                    index: function.index as i64,
                    first_statement: function.first_statement as i64,
                    parameter_sizes: function.parameter_sizes.iter().map(|size| *size as i64).collect(),
                },
            )
        })
        .collect();
    (global_map, function_map)
}

fn source_call(call: &ModSourceCall) -> SourceCall {
    let value = |value: &ModCallbackValue| match value {
        ModCallbackValue::Input { name } => CallbackValue::Input(name.name()),
        ModCallbackValue::Float { .. } => CallbackValue::Type("float"),
        ModCallbackValue::String { .. } => CallbackValue::Type("string"),
        ModCallbackValue::Vector { .. } => CallbackValue::Type("vector"),
    };
    SourceCall {
        function: call.function.clone(),
        arguments: call.arguments.iter().map(value).collect(),
        globals: call.globals.iter().map(|item| (item.name.clone(), value(&item.value))).collect(),
    }
}

/// `asciiFold` (`core/commands`): lowercase fold for command names.
pub fn ascii_fold(name: &str) -> String {
    name.chars().map(|ch| ch.to_ascii_lowercase()).collect()
}

/// Pickup-declaration leg (`validateQcMod` pickups): requires
/// clients, unique rule ids, and distinct offered items. Storage
/// write checks live in the pickup module (`validate_pickup_ids`
/// + write-window checks against item storage).
pub fn validate_pickup_declarations(clients_present: bool, ids: &[String], offered: &[Vec<String>]) -> Result<(), String> {
    if !clients_present {
        return Err("QC pickups require clients, unique rule ids and distinct offered items".to_string());
    }
    let mut seen_ids: HashSet<&str> = HashSet::new();
    let mut seen_items: HashSet<&str> = HashSet::new();
    for (id, items) in ids.iter().zip(offered.iter()) {
        if id.is_empty() || !seen_ids.insert(id.as_str()) || items.is_empty() {
            return Err("QC pickups require clients, unique rule ids and distinct offered items".to_string());
        }
        if items.iter().collect::<HashSet<_>>().len() != items.len() {
            return Err("QC pickups require clients, unique rule ids and distinct offered items".to_string());
        }
        for item in items {
            if !seen_items.insert(item.as_str()) {
                return Err("QC pickups require clients, unique rule ids and distinct offered items".to_string());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields() -> ProgramFields {
        vec![
            ("health".to_string(), "float".to_string(), 0),
            ("origin".to_string(), "vector".to_string(), 1),
            ("view_ofs".to_string(), "vector".to_string(), 4),
        ]
    }

    fn declaration() -> ModCallbackDeclaration {
        ModCallbackDeclaration {
            version: 1,
            runtime: "quakec".to_string(),
            program_path: "progs.dat".to_string(),
            program_digest: "digest-1".to_string(),
            actor_fields: vec![],
            callbacks: vec![],
            clients: None,
            cvars: vec![],
            initialize: vec![],
            frame: None,
            commands: vec![],
            combat: None,
            protection: vec![],
            pickups: vec![],
            items: None,
        }
    }

    fn named(field: &str, entry: ModActorField) -> NamedBinding {
        NamedBinding { field: field.to_string(), entry }
    }

    #[test]
    fn digest_gate() {
        assert!(validate_qc_mod(&fields(), &vec![], &HashMap::new(), &declaration(), &[], "digest-1").is_ok());
        assert!(validate_qc_mod(&fields(), &vec![], &HashMap::new(), &declaration(), &[], "other").is_err());
    }

    #[test]
    fn flag_mask_rule() {
        assert!(flag_mask_ok(1.0));
        assert!(flag_mask_ok(4.0));
        assert!(!flag_mask_ok(8.0));
        assert!(!flag_mask_ok(128.0));
        assert!(!flag_mask_ok(1.5));
        assert!(!flag_mask_ok(0x800000 as f64));
    }

    #[test]
    fn field_type_mapping() {
        assert_eq!(expected_field_type(&ModActorField::ClientFlags { grounded: false, private_mask: None }), "float");
        assert_eq!(expected_field_type(&ModActorField::Userinfo { key: "name".to_string() }), "string");
        assert_eq!(
            expected_field_type(&ModActorField::ClientInput {
                input: ModClientInput::ViewAngles,
                update: "always".to_string(),
                scale: None
            }),
            "vector"
        );
        assert_eq!(
            expected_field_type(&ModActorField::ClientInput {
                input: ModClientInput::Attack,
                update: "always".to_string(),
                scale: None
            }),
            "float"
        );
    }

    #[test]
    fn actor_field_rules() {
        // duplicate team
        let rows = vec![
            named("a", ModActorField::Match(SourceMatchField::Team { values: vec![] })),
            named("b", ModActorField::Match(SourceMatchField::Team { values: vec![] })),
        ];
        assert!(validate_actor_fields(&fields(), &rows).is_err());
        // think without nextthink
        let rows = vec![named("health", ModActorField::Binding { binding: "think".to_string() })];
        assert!(validate_actor_fields(&fields(), &rows).is_err());
        // valid single float
        let rows = vec![named("health", ModActorField::Binding { binding: "health".to_string() })];
        assert!(validate_actor_fields(&fields(), &rows).is_ok());
        // type mismatch
        let rows = vec![named("origin", ModActorField::Binding { binding: "health".to_string() })];
        assert!(validate_actor_fields(&fields(), &rows).is_err());
        // missing field
        let rows = vec![named("nope", ModActorField::Binding { binding: "health".to_string() })];
        assert!(validate_actor_fields(&fields(), &rows).is_err());
    }

    #[test]
    fn command_and_cvar_rules() {
        assert_eq!(ascii_fold("MixCase"), "mixcase");
        let mut decl = declaration();
        decl.commands = vec![
            quake_contracts::mod_callbacks::ModConsoleCommand {
                name: "Give".to_string(),
                function: "give".to_string(),
                arguments: vec![],
                globals: vec![],
            },
            quake_contracts::mod_callbacks::ModConsoleCommand {
                name: "give".to_string(),
                function: "give".to_string(),
                arguments: vec![],
                globals: vec![],
            },
        ];
        assert!(validate_commands(&decl).is_err());
        decl.commands.clear();
        decl.cvars = vec![
            quake_contracts::mod_callbacks::ModCvar { name: "x".to_string(), value: "1".to_string() },
            quake_contracts::mod_callbacks::ModCvar { name: "x".to_string(), value: "2".to_string() },
        ];
        assert!(validate_cvars(&decl).is_err());
    }

    #[test]
    fn pickup_rules() {
        assert!(validate_pickup_declarations(true, &["a".to_string()], &[vec!["x".to_string()]]).is_ok());
        assert!(validate_pickup_declarations(false, &["a".to_string()], &[vec!["x".to_string()]]).is_err());
        assert!(validate_pickup_declarations(true, &["a".to_string(), "a".to_string()], &[vec!["x".to_string()], vec!["y".to_string()]]).is_err());
    }

    #[test]
    fn presentation_fields() {
        assert!(validate_client_presentation_fields(&fields(), true, false).is_err());
        let full = vec![
            ("health".to_string(), "float".to_string(), 0),
            ("armorvalue".to_string(), "float".to_string(), 1),
            ("origin".to_string(), "vector".to_string(), 2),
            ("angles".to_string(), "vector".to_string(), 5),
            ("view_ofs".to_string(), "vector".to_string(), 8),
        ];
        assert!(validate_client_presentation_fields(&full, true, true).is_ok());
    }
}

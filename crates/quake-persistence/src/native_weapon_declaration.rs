// SPDX-License-Identifier: GPL-2.0-or-later
//! Native weapon declaration reader.
//! Port of `readNativeWeaponDeclaration` (+ capture/serialize/same)
//! from `src/compat/q2/rerelease/native-weapon-declaration.ts`.
//! Parses explicit evidence-backed capabilities; never discovers
//! private layouts or executable offsets.
//!
//! The final edict-prefix check compares against the public API2023
//! `edict_shared_t` layout (`layouts.ts`): `byteLength` 1472 with
//! `s.origin` at 4, `s.angles` at 16, `client` at 120, and `owner`
//! at 1464 (derived by laying out `entity_state_t` + `sv_entity_t`
//! with the TS alignment rules).

use serde_json::{json, Value};

use quake_content::paths::normalize_resource_path;
use quake_contracts::content::create_content_digest;
use quake_contracts::mods::ModuleIdentity;
use quake_contracts::native_weapon::{
    NativeWeaponAllocate, NativeWeaponBehaviorDeclaration, NativeWeaponCallGroup,
    NativeWeaponClientFields, NativeWeaponCommand, NativeWeaponCvar, NativeWeaponEntityFields,
    NativeWeaponEntry, NativeWeaponEquippedWeapon, NativeWeaponFree, NativeWeaponRegistration,
    NativeWeaponRegistrationLayout, NativeWeaponThink, NativeWeaponTime,
};

use crate::save_value::{namespaced, SaveFormatError, SaveReader};

/// `edict_shared_t` byte length (x64).
const EDICT_BYTE_LENGTH: i64 = 1472;
/// `s.origin` offset.
const EDICT_S_ORIGIN: i64 = 4;
/// `s.angles` offset.
const EDICT_S_ANGLES: i64 = 16;
/// `client` offset.
const EDICT_CLIENT: i64 = 120;
/// `owner` offset.
const EDICT_OWNER: i64 = 1464;

fn keys(reader: &SaveReader<'_>, allowed: &[&str]) -> Result<(), SaveFormatError> {
    let Some(Value::Object(map)) = reader.raw() else {
        return reader.fail("expected a declaration record");
    };
    for name in map.keys() {
        if !allowed.contains(&name.as_str()) {
            return reader.field(name)?.fail("unsupported declaration field");
        }
    }
    Ok(())
}

fn uint(reader: &SaveReader<'_>, minimum: i64) -> Result<i64, SaveFormatError> {
    let value = reader.integer(minimum)?;
    if value > 0xffff_ffff {
        return reader.fail("expected a uint32 byte offset or value");
    }
    Ok(value)
}

fn text(reader: &SaveReader<'_>, allow_empty: bool) -> Result<String, SaveFormatError> {
    let value = reader.string()?;
    if (!allow_empty && value.is_empty()) || value.contains('\0') {
        return reader.fail("expected non-NUL text");
    }
    Ok(value)
}

/// Field offset allocator with bounds/alignment/overlap checks.
struct Fields {
    byte_length: i64,
    used: Vec<(i64, i64)>,
}

impl Fields {
    fn new(reader: &SaveReader<'_>) -> Result<Self, SaveFormatError> {
        Ok(Self {
            byte_length: uint(&reader.field("byteLength")?, 1)?,
            used: Vec::new(),
        })
    }

    fn field(
        &mut self,
        reader: &SaveReader<'_>,
        name: &str,
        width: i64,
    ) -> Result<i64, SaveFormatError> {
        let field = reader.field(name)?;
        let start = uint(&field, 0)?;
        let end = start + width;
        let alignment = if width == 12 { 4 } else { width.min(8) };
        if end > self.byte_length || start % alignment != 0 {
            return field.fail("field exceeds record or violates its storage alignment");
        }
        if self
            .used
            .iter()
            .any(|(other_start, other_end)| start < *other_end && *other_start < end)
        {
            return field.fail("overlapping declared fields");
        }
        self.used.push((start, end));
        Ok(start)
    }
}

fn registration(
    reader: &SaveReader<'_>,
) -> Result<NativeWeaponRegistrationLayout, SaveFormatError> {
    keys(reader, &["byteLength", "name", "tag", "callback"])?;
    let mut record = Fields::new(reader)?;
    Ok(NativeWeaponRegistrationLayout {
        byte_length: record.byte_length,
        name: record.field(reader, "name", 8)?,
        tag: record.field(reader, "tag", 4)?,
        callback: record.field(reader, "callback", 8)?,
    })
}

fn entry(reader: &SaveReader<'_>) -> Result<NativeWeaponEntry, SaveFormatError> {
    keys(reader, &["rva", "registration"])?;
    let registered = reader.field("registration")?;
    let registration = registered.nullable(|value| {
        keys(&value, &["rva", "name", "tag", "layout"])?;
        Ok(NativeWeaponRegistration {
            rva: uint(&value.field("rva")?, 1)?,
            name: text(&value.field("name")?, false)?,
            tag: uint(&value.field("tag")?, 0)?,
            layout: registration(&value.field("layout")?)?,
        })
    })?;
    Ok(NativeWeaponEntry {
        rva: uint(&reader.field("rva")?, 1)?,
        registration,
    })
}

fn command(reader: &SaveReader<'_>) -> Result<NativeWeaponCommand, SaveFormatError> {
    keys(reader, &["arguments", "tail"])?;
    let arguments = reader
        .field("arguments")?
        .list(|value| text(&value, true))?;
    if arguments.is_empty() || arguments[0].is_empty() {
        return reader.fail("command requires a name");
    }
    Ok(NativeWeaponCommand {
        arguments,
        tail: text(&reader.field("tail")?, true)?,
    })
}

fn cvars(reader: &SaveReader<'_>) -> Result<Vec<NativeWeaponCvar>, SaveFormatError> {
    let mut seen: Vec<String> = Vec::new();
    // `list` takes an `Fn`, so validate duplicates in a second pass.
    let values = reader.list(|value| {
        keys(&value, &["name", "value"])?;
        let name = text(&value.field("name")?, false)?;
        let valid = name
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !valid {
            return value.fail("invalid cvar name");
        }
        Ok(NativeWeaponCvar {
            name,
            value: text(&value.field("value")?, true)?,
        })
    })?;
    for cvar in &values {
        if seen
            .iter()
            .any(|prior| prior.to_lowercase() == cvar.name.to_lowercase())
        {
            return reader.fail("duplicate cvar name");
        }
        seen.push(cvar.name.clone());
    }
    Ok(values)
}

fn calls(reader: &SaveReader<'_>) -> Result<NativeWeaponCallGroup, SaveFormatError> {
    keys(reader, &["signature", "calls"])?;
    let signature = reader.field("signature")?.literal_string("entity-void")?;
    let values = reader.field("calls")?.list(|item| entry(&item))?;
    if values.is_empty() || values.len() > 64 {
        return reader.fail("expected 1–64 source calls");
    }
    Ok(NativeWeaponCallGroup {
        signature,
        calls: values,
    })
}

/// `readNativeWeaponDeclaration`.
pub fn read_native_weapon_declaration(
    value: &Value,
    module: Option<&ModuleIdentity>,
) -> Result<NativeWeaponBehaviorDeclaration, SaveFormatError> {
    let reader = SaveReader::with_path(value, "native-weapon-profile");
    keys(
        &reader,
        &[
            "version",
            "kind",
            "abi",
            "artifactPath",
            "artifactDigest",
            "id",
            "title",
            "role",
            "aspect",
            "entity",
            "client",
            "equippedWeapon",
            "time",
            "think",
            "allocate",
            "free",
            "projectileTouch",
            "equip",
            "launch",
            "activateRva",
            "fireRva",
            "initializationClasses",
            "equipment",
            "ammunition",
            "initialCvars",
            "provisioningCvars",
        ],
    )?;
    keys(
        &reader.field("entity")?,
        &[
            "byteLength",
            "origin",
            "angles",
            "velocity",
            "client",
            "owner",
            "viewHeight",
            "generation",
            "nextThink",
            "thinkCallback",
            "thinkRegistration",
            "touchCallback",
        ],
    )?;
    keys(
        &reader.field("client")?,
        &["byteLength", "weapon", "viewAngles", "forward"],
    )?;
    keys(
        &reader.field("equippedWeapon")?,
        &["byteLength", "callback", "expected"],
    )?;
    keys(&reader.field("time")?, &["storage", "rva"])?;
    keys(
        &reader.field("think")?,
        &["signature", "tag", "registration"],
    )?;
    keys(&reader.field("allocate")?, &["signature", "entry"])?;
    keys(&reader.field("free")?, &["signature", "entry"])?;
    let artifact_raw = text(&reader.field("artifactPath")?, false)?;
    let artifact_path =
        normalize_resource_path(&artifact_raw).map_err(|error| SaveFormatError {
            path: "native-weapon-profile.artifactPath".to_string(),
            message: error,
        })?;
    let digest = reader.field("artifactDigest")?.string()?;
    if !is_canonical_sha256(&digest) {
        return reader
            .field("artifactDigest")?
            .fail("expected canonical SHA256 identity");
    }
    let artifact_digest = create_content_digest(&digest[7..]);
    if let Some(module) = module {
        if module.digest != artifact_digest || module.artifact_path != artifact_path {
            return reader.fail("native profile artifact identity differs");
        }
    }
    let mut entity = Fields::new(&reader.field("entity")?)?;
    let entity_fields = NativeWeaponEntityFields {
        byte_length: entity.byte_length,
        origin: entity.field(&reader.field("entity")?, "origin", 12)?,
        angles: entity.field(&reader.field("entity")?, "angles", 12)?,
        velocity: entity.field(&reader.field("entity")?, "velocity", 12)?,
        client: entity.field(&reader.field("entity")?, "client", 8)?,
        owner: entity.field(&reader.field("entity")?, "owner", 8)?,
        view_height: entity.field(&reader.field("entity")?, "viewHeight", 4)?,
        generation: entity.field(&reader.field("entity")?, "generation", 4)?,
        next_think: entity.field(&reader.field("entity")?, "nextThink", 8)?,
        think_callback: entity.field(&reader.field("entity")?, "thinkCallback", 8)?,
        think_registration: entity.field(&reader.field("entity")?, "thinkRegistration", 8)?,
        touch_callback: entity.field(&reader.field("entity")?, "touchCallback", 8)?,
    };
    let mut client = Fields::new(&reader.field("client")?)?;
    let client_fields = NativeWeaponClientFields {
        byte_length: client.byte_length,
        weapon: client.field(&reader.field("client")?, "weapon", 8)?,
        view_angles: client.field(&reader.field("client")?, "viewAngles", 12)?,
        forward: client.field(&reader.field("client")?, "forward", 12)?,
    };
    let mut weapon = Fields::new(&reader.field("equippedWeapon")?)?;
    let equipped_weapon = NativeWeaponEquippedWeapon {
        byte_length: weapon.byte_length,
        callback: weapon.field(&reader.field("equippedWeapon")?, "callback", 8)?,
        expected: entry(&reader.field("equippedWeapon")?.field("expected")?)?,
    };
    let equip = calls(&reader.field("equip")?)?;
    let launch = calls(&reader.field("launch")?)?;
    let activate_rva = reader
        .field("activateRva")?
        .nullable(|value| uint(&value, 1))?;
    let fire_rva = uint(&reader.field("fireRva")?, 1)?;
    if let Some(rva) = activate_rva {
        if !equip.calls.iter().any(|call| call.rva == rva) {
            return reader.fail("activation must identify a declared equip call");
        }
    }
    if !launch.calls.iter().any(|call| call.rva == fire_rva) {
        return reader.fail("fire must identify a declared launch call");
    }
    let initialization_classes = reader
        .field("initializationClasses")?
        .list(|value| text(&value, false))?;
    let worldspawn = initialization_classes
        .iter()
        .filter(|name| *name == "worldspawn")
        .count();
    let mut unique = initialization_classes.clone();
    unique.sort();
    unique.dedup();
    if worldspawn != 1 || unique.len() != initialization_classes.len() {
        return reader.fail("initialization classes require one worldspawn and unique classes");
    }
    let profile = NativeWeaponBehaviorDeclaration {
        version: reader.field("version")?.literal_i64(1)?,
        kind: reader
            .field("kind")?
            .literal_string("q2-api2023-trajectory")?,
        abi: reader.field("abi")?.literal_string("windows-x86-64")?,
        artifact_path,
        artifact_digest,
        id: namespaced(&reader.field("id")?)?,
        title: text(&reader.field("title")?, false)?,
        role: reader.field("role")?.choice(&[
            "rocket", "grenade", "nail", "bolt", "plasma", "energy", "grapple",
        ])?,
        aspect: reader.field("aspect")?.literal_string("trajectory")?,
        entity: entity_fields,
        client: client_fields,
        equipped_weapon,
        time: NativeWeaponTime {
            storage: reader
                .field("time")?
                .field("storage")?
                .literal_string("int64-milliseconds")?,
            rva: uint(&reader.field("time")?.field("rva")?, 1)?,
        },
        think: NativeWeaponThink {
            signature: reader
                .field("think")?
                .field("signature")?
                .literal_string("entity-void")?,
            tag: uint(&reader.field("think")?.field("tag")?, 0)?,
            registration: registration(&reader.field("think")?.field("registration")?)?,
        },
        allocate: NativeWeaponAllocate {
            signature: reader
                .field("allocate")?
                .field("signature")?
                .literal_string("void-pointer")?,
            entry: entry(&reader.field("allocate")?.field("entry")?)?,
        },
        free: NativeWeaponFree {
            signature: reader
                .field("free")?
                .field("signature")?
                .literal_string("entity-void")?,
            entry: entry(&reader.field("free")?.field("entry")?)?,
        },
        projectile_touch: entry(&reader.field("projectileTouch")?)?,
        equip,
        launch,
        activate_rva,
        fire_rva,
        initialization_classes,
        equipment: reader.field("equipment")?.list(|item| command(&item))?,
        ammunition: command(&reader.field("ammunition")?)?,
        initial_cvars: cvars(&reader.field("initialCvars")?)?,
        provisioning_cvars: cvars(&reader.field("provisioningCvars")?)?,
    };
    if profile.entity.byte_length < EDICT_BYTE_LENGTH
        || profile.entity.origin != EDICT_S_ORIGIN
        || profile.entity.angles != EDICT_S_ANGLES
        || profile.entity.client != EDICT_CLIENT
        || profile.entity.owner != EDICT_OWNER
    {
        return reader
            .field("entity")?
            .fail("declared fields differ from the public API2023 edict prefix");
    }
    Ok(profile)
}

fn is_canonical_sha256(value: &str) -> bool {
    value.len() == 7 + 64
        && value.starts_with("sha256:")
        && value[7..]
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

/// `captureNativeWeaponDeclaration`: declaration back to the save JSON shape.
pub fn capture_native_weapon_declaration(value: &NativeWeaponBehaviorDeclaration) -> Value {
    let layout = |layout: &NativeWeaponRegistrationLayout| {
        json!({
            "byteLength": layout.byte_length,
            "name": layout.name,
            "tag": layout.tag,
            "callback": layout.callback,
        })
    };
    let entry_json = |entry: &NativeWeaponEntry| {
        let registration = match &entry.registration {
            None => Value::Null,
            Some(registration) => json!({
                "rva": registration.rva,
                "name": registration.name,
                "tag": registration.tag,
                "layout": layout(&registration.layout),
            }),
        };
        json!({ "rva": entry.rva, "registration": registration })
    };
    let command_json = |command: &NativeWeaponCommand| json!({ "arguments": command.arguments, "tail": command.tail });
    let cvars_json = |cvars: &[NativeWeaponCvar]| {
        cvars
            .iter()
            .map(|cvar| json!({ "name": cvar.name, "value": cvar.value }))
            .collect::<Vec<_>>()
    };
    let calls_json = |calls: &NativeWeaponCallGroup| json!({ "signature": calls.signature, "calls": calls.calls.iter().map(&entry_json).collect::<Vec<_>>() });
    json!({
        "version": value.version,
        "kind": value.kind,
        "abi": value.abi,
        "artifactPath": value.artifact_path,
        "artifactDigest": value.artifact_digest,
        "id": value.id,
        "title": value.title,
        "role": value.role,
        "aspect": value.aspect,
        "entity": {
            "byteLength": value.entity.byte_length,
            "origin": value.entity.origin,
            "angles": value.entity.angles,
            "velocity": value.entity.velocity,
            "client": value.entity.client,
            "owner": value.entity.owner,
            "viewHeight": value.entity.view_height,
            "generation": value.entity.generation,
            "nextThink": value.entity.next_think,
            "thinkCallback": value.entity.think_callback,
            "thinkRegistration": value.entity.think_registration,
            "touchCallback": value.entity.touch_callback,
        },
        "client": {
            "byteLength": value.client.byte_length,
            "weapon": value.client.weapon,
            "viewAngles": value.client.view_angles,
            "forward": value.client.forward,
        },
        "equippedWeapon": {
            "byteLength": value.equipped_weapon.byte_length,
            "callback": value.equipped_weapon.callback,
            "expected": entry_json(&value.equipped_weapon.expected),
        },
        "time": { "storage": value.time.storage, "rva": value.time.rva },
        "think": {
            "signature": value.think.signature,
            "tag": value.think.tag,
            "registration": layout(&value.think.registration),
        },
        "allocate": { "signature": value.allocate.signature, "entry": entry_json(&value.allocate.entry) },
        "free": { "signature": value.free.signature, "entry": entry_json(&value.free.entry) },
        "projectileTouch": entry_json(&value.projectile_touch),
        "equip": calls_json(&value.equip),
        "launch": calls_json(&value.launch),
        "activateRva": value.activate_rva,
        "fireRva": value.fire_rva,
        "initializationClasses": value.initialization_classes,
        "equipment": value.equipment.iter().map(&command_json).collect::<Vec<_>>(),
        "ammunition": command_json(&value.ammunition),
        "initialCvars": cvars_json(&value.initial_cvars),
        "provisioningCvars": cvars_json(&value.provisioning_cvars),
    })
}

/// `serializeNativeWeaponDeclaration`: canonical JSON via a validating re-read.
pub fn serialize_native_weapon_declaration(value: &NativeWeaponBehaviorDeclaration) -> String {
    let captured = capture_native_weapon_declaration(value);
    let normalized = read_native_weapon_declaration(&captured, None)
        .map(|profile| capture_native_weapon_declaration(&profile))
        .unwrap_or(captured);
    normalized.to_string()
}

/// `sameNativeWeaponDeclaration`.
pub fn same_native_weapon_declaration(
    left: &NativeWeaponBehaviorDeclaration,
    right: &NativeWeaponBehaviorDeclaration,
) -> bool {
    serialize_native_weapon_declaration(left) == serialize_native_weapon_declaration(right)
}

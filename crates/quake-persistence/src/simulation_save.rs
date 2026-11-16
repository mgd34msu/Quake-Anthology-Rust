// SPDX-License-Identifier: GPL-2.0-or-later
//! Simulation save validation and restore selection.
//! Port of `src/app/bootstrap/simulation/save.ts`: provider checkpoints,
//! guest/native execution selection (`simulationGuestCheckpoint`,
//! `simulationQuakeCCheckpoint`, `simulationQ3GuestCheckpoint`,
//! `nativeQ2OriginalSave`, `nativeQ2RereleaseSave`, `savedNativeModule`),
//! `validateSimulationSave`, `savedSourceCvars`, `nativeQ2SavedClients`,
//! `nativeQ3RuntimeReader`, `simulationSaveReader` and
//! `savedSimulationSettings`. The subset `SaveImage` keeps recipe, frame,
//! clocks, random streams, configurations and guests in `raw`; the recipe
//! slice is decoded here and the remaining legs come from
//! `crate::save_image_schema::parse_remaining_tables`. The `read_*`
//! readers run over already-decoded checkpoint values; the image-level
//! functions mirror the source's `SaveImage` entry points and report the
//! source's plain `Error` messages as `String`.

use std::collections::HashSet;

use crate::save_image::{ProviderCheckpoint, SavedActorId, SaveImage};
use crate::source_bytes::{
    save_provider_contract, save_provider_version_supported, validate_save_provider_owner,
    ProviderError,
};

fn provider_error_text(schema: &str, error: ProviderError) -> String {
    match error {
        ProviderError::UnsupportedSession => {
            format!("Unsupported session checkpoint {schema}")
        }
        ProviderError::DifferentOwner => {
            format!("Saved provider {schema} has a different owner")
        }
        ProviderError::UnsupportedVersion => {
            format!("Unsupported saved provider version {schema}")
        }
    }
}

/// Find the single provider row for `schema`, checking its owner and
/// version against the provider contract.
pub fn simulation_provider_checkpoint<'a>(
    image: &'a SaveImage,
    schema: &str,
    source: &str,
) -> Result<&'a ProviderCheckpoint, String> {
    let matches: Vec<&ProviderCheckpoint> = image
        .providers
        .iter()
        .filter(|value| value.schema == schema)
        .collect();
    let expected = save_provider_contract(schema, source)
        .map_err(|error| provider_error_text(schema, error))?;
    let missing = format!("Missing or unsupported saved provider {schema}");
    match matches.first() {
        Some(value) => {
            if matches.len() != 1
                || value.provider != expected.provider
                || !save_provider_version_supported(schema, value.version, expected.version)
            {
                Err(missing)
            } else {
                Ok(value)
            }
        }
        None => Err(missing),
    }
}

/// Provider uniqueness and owner validation plus the required
/// `world:simulation` / `world:source-slots` checkpoints.
pub fn validate_save_providers(image: &SaveImage, source: &str) -> Result<(), String> {
    let mut records = HashSet::new();
    for record in &image.providers {
        let key = format!("{}/{}", record.provider, record.schema);
        if !records.insert(key) {
            return Err(format!("Duplicate saved provider {}", record.schema));
        }
        validate_save_provider_owner(record, source)
            .map_err(|error| provider_error_text(&record.schema, error))?;
    }
    simulation_provider_checkpoint(image, "world:simulation", source)?;
    simulation_provider_checkpoint(image, "world:source-slots", source)?;
    Ok(())
}

/// The native server-game execution descriptor the gate needs
/// (`image.recipe.execution` is not carried by the `SaveImage` subset).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeSaveExecution {
    pub native: bool,
    pub api_kind: String,
    pub version: i64,
    pub profile_kind: String,
}

/// Which native Q2 save the execution selects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeQ2SaveKind {
    None,
    Classic,
    Rerelease,
}

/// `nativeQ2OriginalSave` / `nativeQ2RereleaseSave` dispatch: the
/// saved-schema/execution mismatches the source throws, with the
/// decode step left to the caller.
pub fn native_q2_save_kind(
    execution: &NativeSaveExecution,
    has_classic_schema: bool,
    has_rerelease_schema: bool,
) -> Result<NativeQ2SaveKind, String> {
    if !execution.native || execution.api_kind == "q3-qagame" {
        if has_classic_schema {
            return Err("Original API 3 save has no matching native execution".to_string());
        }
        if has_rerelease_schema {
            return Err("Rerelease native save has no matching execution".to_string());
        }
        return Ok(NativeQ2SaveKind::None);
    }
    if execution.api_kind == "q2-rerelease-game" {
        if has_classic_schema {
            return Err("Classic native save has a rerelease execution".to_string());
        }
        if execution.version != 2023 || execution.profile_kind != "windows-x86-64" {
            return Err("Unsupported rerelease native save execution".to_string());
        }
        return Ok(NativeQ2SaveKind::Rerelease);
    }
    if execution.api_kind != "q2-classic-game"
        || execution.version != 3
        || execution.profile_kind != "windows-i386"
    {
        return Err("Unsupported native original-save execution".to_string());
    }
    if has_rerelease_schema {
        return Err("Rerelease native save has a classic execution".to_string());
    }
    Ok(NativeQ2SaveKind::Classic)
}

/// `Q3ArsenalRuntimeState` in `src/app/bootstrap/simulation/save.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ArsenalRuntimeState {
    pub product: String,
    pub max_health: f64,
    pub spectator: bool,
    pub persistent_powerup_tag: i64,
    pub holdable_item: i64,
    pub holdable_tag: i64,
    pub respawned: bool,
    pub use_item_held: bool,
    pub event_sequence: i64,
    pub fractional_milliseconds: f64,
    pub external_slot: String,
    pub requested_weapon: Option<i64>,
}

/// `ClientMovementOptions` in `src/app/bootstrap/simulation/save.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientMovementOptions {
    pub trace_mask: i64,
    pub fixed_msec: Option<i64>,
    pub no_footsteps: bool,
    pub gauntlet_hit: bool,
    pub debug_level: i64,
}

/// The `world:q3-runtime` checkpoint (`nativeQ3RuntimeReader`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3RuntimeCheckpoint {
    pub arsenals: Vec<(SavedActorId, Q3ArsenalRuntimeState)>,
    pub movement: Vec<(SavedActorId, Option<ClientMovementOptions>)>,
    pub last_attacks: Vec<(SavedActorId, crate::q2_foundation::Q2AttackCheckpoint)>,
}

/// `nativeQ3RuntimeReader` in `src/app/bootstrap/simulation/save.ts`.
pub fn read_q3_runtime_checkpoint(
    value: &serde_json::Value,
) -> Result<Q3RuntimeCheckpoint, crate::save_value::SaveFormatError> {
    let reader = crate::save_value::SaveReader::with_path(value, "world:q3-runtime");
    let arsenals = reader.field("arsenals")?.list(|entry| {
        let state = entry.field("state")?;
        Ok((
            crate::q1_foundation::read_saved_actor(&entry.field("actor")?)?,
            Q3ArsenalRuntimeState {
                product: state.field("product")?.choice(&["baseq3", "missionpack"])?,
                max_health: state.field("maxHealth")?.number()?,
                spectator: state.field("spectator")?.boolean()?,
                persistent_powerup_tag: state.field("persistentPowerupTag")?.integer(i64::MIN)?,
                holdable_item: state.field("holdableItem")?.integer(i64::MIN)?,
                holdable_tag: state.field("holdableTag")?.integer(i64::MIN)?,
                respawned: state.field("respawned")?.boolean()?,
                use_item_held: state.field("useItemHeld")?.boolean()?,
                event_sequence: state.field("eventSequence")?.integer(i64::MIN)?,
                fractional_milliseconds: state.field("fractionalMilliseconds")?.finite()?,
                external_slot: state
                    .field("externalSlot")?
                    .choice(&["active", "holster-requested", "dropping", "holstered", "resume-requested"])?,
                requested_weapon: state
                    .field("requestedWeapon")?
                    .nullable(|item| item.integer(i64::MIN))?,
            },
        ))
    })?;
    let movement = reader.field("movement")?.list(|entry| {
        Ok((
            crate::q1_foundation::read_saved_actor(&entry.field("actor")?)?,
            entry.field("state")?.nullable(|state| {
                Ok(ClientMovementOptions {
                    trace_mask: state.field("traceMask")?.integer(i64::MIN)?,
                    fixed_msec: state.field("fixedMsec")?.nullable(|item| item.integer(i64::MIN))?,
                    no_footsteps: state.field("noFootsteps")?.boolean()?,
                    gauntlet_hit: state.field("gauntletHit")?.boolean()?,
                    debug_level: state.field("debugLevel")?.integer(i64::MIN)?,
                })
            })?,
        ))
    } )?;
    let last_attacks = reader.field("lastAttacks")?.list(|entry| {
        Ok((
            crate::q1_foundation::read_saved_actor(&entry.field("actor")?)?,
            crate::q2_foundation::read_q2_attack_checkpoint(&entry.field("attack")?)?,
        ))
    })?;
    Ok(Q3RuntimeCheckpoint {
        arsenals,
        movement,
        last_attacks,
    })
}

/// `SavedSimulationSettings` in `src/app/bootstrap/simulation/save.ts`
/// (the world:simulation settings core; client slots come from the
/// player rows or the guest/native readers owned elsewhere).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedSimulationSettings {
    pub skill: i64,
    pub mode: String,
    pub max_clients: i64,
    pub seed: i64,
    pub initial_spawn_point: String,
    pub start_items: String,
    pub host_milliseconds: f64,
    pub client_slots: Vec<i64>,
}

/// `savedSimulationSettings` over the decoded `world:simulation` value.
pub fn read_saved_simulation_settings(
    value: &serde_json::Value,
) -> Result<SavedSimulationSettings, crate::save_value::SaveFormatError> {
    let reader = crate::save_value::SaveReader::with_path(value, "world:simulation");
    let settings = reader.field("settings")?;
    let initial_spawn_point = settings
        .field("initialSpawnPoint")?
        .nullable(|item| item.string())?
        .unwrap_or_default();
    let start_items = settings
        .field("startItems")?
        .nullable(|item| item.string())?
        .unwrap_or_default();
    let client_slots = reader
        .field("players")?
        .list(|player| player.field("clientSlot")?.integer(0))?;
    let skill = settings.field("skill")?.integer(0)?;
    if skill > 3 {
        return settings.fail("expected skill 0, 1, 2, or 3");
    }
    Ok(SavedSimulationSettings {
        skill,
        mode: settings
            .field("mode")?
            .choice(&["singleplayer", "coop", "deathmatch"])?,
        max_clients: settings.field("maxClients")?.integer(1)?,
        seed: settings.field("seed")?.integer(0)?,
        initial_spawn_point,
        start_items,
        host_milliseconds: reader.field("hostMilliseconds")?.finite()?,
        client_slots,
    })
}

/// Player/guest ownership validation from `validateSimulationSave`
/// in `src/app/bootstrap/simulation/save.ts`: every player row is a
/// directly-controlled session whose client names it, and the guest
/// player (when present) is a connected guest. Runs over the decoded
/// `world:simulation` value.
pub fn validate_player_ownership(value: &serde_json::Value) -> Result<(), crate::save_value::SaveFormatError> {
    let reader = crate::save_value::SaveReader::with_path(value, "world:simulation");
    let clients = reader.field("clients")?.list(|client| {
        Ok((
            client.field("slot")?.integer(0)?,
            client.field("state")?.string()?,
            client.field("clientState")?.string()?,
            client
                .field("actor")?
                .nullable(|item| crate::q1_foundation::read_saved_actor(&item))?,
        ))
    })?;
    for player in reader.field("players")?.list(|item| Ok(item))?.iter() {
        let state = player.field("state")?.choice(&["playerDirect", "guest"])?;
        let control = player.field("control")?.integer(0)?;
        if state != "playerDirect" {
            return player.fail("saved player is not directly controlled");
        }
        let client = clients
            .iter()
            .find(|(slot, _, _, _)| *slot == control)
            .ok_or_else(|| "saved player has no control client".to_string());
        if client.is_err() {
            return player.fail("saved player has no control client");
        }
        let (_, client_state, client_state_value, actor) = client.unwrap();
        if client_state != "admitted" || client_state_value != "connected" {
            return player.fail("saved control client is not admitted guest");
        }
        let Some(actor) = actor else {
            return player.fail("saved guest has no actor");
        };
        let guest = player
            .field("guest")?
            .nullable(|item| {
                Ok((
                    item.field("slot")?.integer(0)?,
                    item.field("generation")?.integer(0)?,
                ))
            })?;
        match guest {
            Some((slot, generation)) if slot == actor.slot && generation == actor.generation => {}
            _ => return player.fail("saved control client does not name this guest"),
        }
    }
    Ok(())
}

/// `nativeQ2SavedClients` in `src/app/bootstrap/simulation/save.ts`:
/// the native client rows of `world:simulation`, slot-deduped.
pub fn read_native_q2_saved_clients(
    value: &serde_json::Value,
) -> Result<Vec<(i64, String, String)>, crate::save_value::SaveFormatError> {
    let reader = crate::save_value::SaveReader::with_path(value, "world:simulation");
    let clients = reader.field("nativeClients")?.list(|client| {
        Ok((
            client.field("clientSlot")?.integer(0)?,
            client.field("phase")?.choice(&["connected", "active"])?,
            client.field("userinfo")?.string()?,
        ))
    })?;
    let mut seen = std::collections::HashSet::new();
    for (slot, _, _) in &clients {
        if !seen.insert(*slot) {
            return Err(crate::save_value::SaveFormatError {
                path: "world:simulation.nativeClients".to_string(),
                message: "Duplicate native saved client slot".to_string(),
            });
        }
    }
    Ok(clients)
}

/// No collection (bodies, combat, inventories, thinks) may carry the
/// same actor identity twice.
pub fn validate_actor_state_uniqueness(image: &SaveImage) -> Result<(), String> {
    fn check(actors: &[&SavedActorId]) -> Result<(), String> {
        let mut seen = HashSet::new();
        for actor in actors {
            let key = format!("{}/{}", actor.slot, actor.generation);
            if !seen.insert(key) {
                return Err("Duplicate saved actor state".to_string());
            }
        }
        Ok(())
    }
    check(
        &image
            .bodies
            .iter()
            .map(|entry| &entry.actor)
            .collect::<Vec<_>>(),
    )?;
    check(
        &image
            .combat
            .iter()
            .map(|entry| &entry.actor)
            .collect::<Vec<_>>(),
    )?;
    check(
        &image
            .inventories
            .iter()
            .map(|entry| &entry.actor)
            .collect::<Vec<_>>(),
    )?;
    check(
        &image
            .thinks
            .iter()
            .map(|entry| &entry.actor)
            .collect::<Vec<_>>(),
    )?;
    Ok(())
}

// Execution completion: the recipe, clock, random and guest halves of
// `save.ts`, decoded from the full envelope in `SaveImage.raw`.

use crate::execution::{GameApiIdentity, GuestCheckpoint, ModuleIdentity, NativeCallAbi};
use crate::save_value::{SaveFormatError, SaveReader};

fn format_error(error: SaveFormatError) -> String {
    error.to_string()
}

fn api_kind(api: &GameApiIdentity) -> &'static str {
    match api {
        GameApiIdentity::Q1Netquake { .. } => "q1-netquake",
        GameApiIdentity::Q1Quakeworld { .. } => "q1-quakeworld",
        GameApiIdentity::Q2ClassicGame { .. } => "q2-classic-game",
        GameApiIdentity::Q2RereleaseGame { .. } => "q2-rerelease-game",
        GameApiIdentity::Q2RereleaseCgame { .. } => "q2-rerelease-cgame",
        GameApiIdentity::Q3Qagame { .. } => "q3-qagame",
        GameApiIdentity::Q3Cgame { .. } => "q3-cgame",
        GameApiIdentity::Q3Ui { .. } => "q3-ui",
    }
}

fn guest_kind(checkpoint: &GuestCheckpoint) -> &'static str {
    match checkpoint {
        GuestCheckpoint::TypeScript { .. } => "typescript",
        GuestCheckpoint::Quakec { .. } => "quakec",
        GuestCheckpoint::Qvm { .. } => "qvm",
        GuestCheckpoint::NativeGuest { .. } => "native-guest",
    }
}

fn guest_module(checkpoint: &GuestCheckpoint) -> &ModuleIdentity {
    match checkpoint {
        GuestCheckpoint::TypeScript { module, .. }
        | GuestCheckpoint::Quakec { module, .. }
        | GuestCheckpoint::Qvm { module, .. }
        | GuestCheckpoint::NativeGuest { module, .. } => module,
    }
}

fn guest_host_module(checkpoint: &GuestCheckpoint) -> Option<&ModuleIdentity> {
    match checkpoint {
        GuestCheckpoint::Quakec { host_state, .. } | GuestCheckpoint::Qvm { host_state, .. } => {
            Some(&host_state.module)
        }
        GuestCheckpoint::NativeGuest { runtime_state, .. } => Some(&runtime_state.module),
        GuestCheckpoint::TypeScript { .. } => None,
    }
}

fn guest_api(checkpoint: &GuestCheckpoint) -> Option<&GameApiIdentity> {
    match checkpoint {
        GuestCheckpoint::TypeScript { api, .. }
        | GuestCheckpoint::Quakec { api, .. }
        | GuestCheckpoint::Qvm { api, .. } => Some(api),
        GuestCheckpoint::NativeGuest { .. } => None,
    }
}

/// One `recipe.execution` entry, keeping the kind, API identity, artifact
/// provenance and native profile `save.ts` branches on (the
/// `crate::recipe::ResolvedExecutionModule` summary drops them).
/// Kind/API/role combination validation itself stays in
/// `crate::recipe::read_execution`.
#[derive(Clone, Debug, PartialEq)]
struct SaveExecutionModule {
    kind: String,
    role: String,
    owner_provider: String,
    api: GameApiIdentity,
    artifact_requested_path: Option<String>,
    artifact_digest: Option<String>,
    mount_id: Option<String>,
    mount_generation: Option<i64>,
    profile: Option<NativeCallAbi>,
}

/// The recipe slice `save.ts` reads: `map.entities.provider`,
/// `map.geometry.requestedPath` and the execution modules.
struct SaveRecipeContext {
    source_provider: String,
    map_requested_path: String,
    executions: Vec<SaveExecutionModule>,
}

impl SaveRecipeContext {
    /// `recipe.execution.find(module => module.role === "server-game")`.
    fn server_game(&self) -> Option<&SaveExecutionModule> {
        self.executions.iter().find(|module| module.role == "server-game")
    }
}

fn read_save_execution(reader: &SaveReader<'_>) -> Result<SaveExecutionModule, SaveFormatError> {
    let owner = crate::recipe::read_provider(&reader.field("owner")?)?;
    let api = crate::execution::read_api(&reader.field("api")?)?;
    let role = reader
        .field("role")?
        .choice(&["server-game", "client-game", "ui"])?;
    let kind = reader
        .field("kind")?
        .choice(&["typescript", "quakec", "qvm", "native"])?;
    let mut module = SaveExecutionModule {
        kind: kind.clone(),
        role,
        owner_provider: owner.provider,
        api,
        artifact_requested_path: None,
        artifact_digest: None,
        mount_id: None,
        mount_generation: None,
        profile: None,
    };
    if kind != "typescript" {
        let artifact = reader.field("artifact")?;
        module.artifact_requested_path = Some(artifact.field("requestedPath")?.string()?);
        module.artifact_digest = Some(artifact.field("digest")?.string()?);
        let identity = artifact
            .field("provenance")?
            .field("mount")?
            .field("identity")?;
        module.mount_id = Some(identity.field("id")?.string()?);
        module.mount_generation = Some(identity.field("generation")?.integer(0)?);
    }
    if kind == "native" {
        module.profile = Some(crate::execution::read_native_abi(&reader.field("profile")?)?);
    }
    Ok(module)
}

fn read_save_recipe_context(image: &SaveImage) -> Result<SaveRecipeContext, String> {
    fn inner(image: &SaveImage) -> Result<SaveRecipeContext, SaveFormatError> {
        let root = SaveReader::with_path(&image.raw, "save");
        let recipe = root.field("recipe")?;
        let map = recipe.field("map")?;
        let entities = crate::recipe::read_provider(&map.field("entities")?)?;
        let geometry = map.field("geometry")?;
        Ok(SaveRecipeContext {
            source_provider: entities.provider,
            map_requested_path: geometry.field("requestedPath")?.string()?,
            executions: recipe
                .field("execution")?
                .list(|entry| read_save_execution(&entry))?,
        })
    }
    inner(image).map_err(format_error)
}

fn read_remaining_tables(
    image: &SaveImage,
) -> Result<crate::save_image_schema::RemainingSchemaTables, String> {
    crate::save_image_schema::parse_remaining_tables(&image.raw).map_err(format_error)
}

fn has_schema(image: &SaveImage, schema: &str) -> bool {
    image.providers.iter().any(|record| record.schema == schema)
}

/// The guest restorable kinds (`QuakeCCheckpoint` / `Q3GuestCheckpoint`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SimulationGuestKind {
    Quakec,
    Qvm,
    NativeGuest,
}

/// The validated guest `simulationGuestCheckpoint` selects: its index in
/// the `crate::save_image_schema::RemainingSchemaTables::guests` list and
/// its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SimulationGuestSelection {
    pub index: usize,
    pub kind: SimulationGuestKind,
}

fn selection_kind(checkpoint: &GuestCheckpoint) -> Option<SimulationGuestKind> {
    match checkpoint {
        GuestCheckpoint::Quakec { .. } => Some(SimulationGuestKind::Quakec),
        GuestCheckpoint::Qvm { .. } => Some(SimulationGuestKind::Qvm),
        GuestCheckpoint::NativeGuest { .. } => Some(SimulationGuestKind::NativeGuest),
        GuestCheckpoint::TypeScript { .. } => None,
    }
}

/// `simulationGuestCheckpoint`: exactly one server-game execution must own
/// at most one complete guest checkpoint matching its artifact and API.
fn simulation_guest_checkpoint_in(
    context: &SaveRecipeContext,
    guests: &[GuestCheckpoint],
) -> Result<Option<SimulationGuestSelection>, String> {
    let executions: Vec<&SaveExecutionModule> = context
        .executions
        .iter()
        .filter(|module| module.role == "server-game")
        .collect();
    if executions.len() != 1 {
        return Err("Save requires exactly one selected server execution".to_string());
    }
    let execution = executions[0];
    let q3_native = execution.kind == "native" && api_kind(&execution.api) == "q3-qagame";
    if execution.kind != "quakec" && execution.kind != "qvm" && !q3_native {
        if !guests.is_empty() {
            return Err("Selected source cannot restore guest memory providers".to_string());
        }
        return Ok(None);
    }
    let name = if execution.kind == "quakec" {
        "QuakeC"
    } else if q3_native {
        "Native Q3"
    } else {
        "QVM"
    };
    let expected_kind = if q3_native {
        "native-guest"
    } else {
        execution.kind.as_str()
    };
    let checkpoint = guests.first();
    let complete = guests.len() == 1
        && checkpoint.is_some_and(|value| {
            guest_kind(value) == expected_kind
                && matches!(guest_kind(value), "quakec" | "qvm" | "native-guest")
        });
    if !complete {
        return Err(format!(
            "{name} save requires exactly one complete guest checkpoint"
        ));
    }
    let checkpoint = checkpoint.expect("one guest checkpoint");
    if execution.kind == "qvm" {
        let matching = match (&execution.api, checkpoint) {
            (
                GameApiIdentity::Q3Qagame { version },
                GuestCheckpoint::Qvm { abi_profile, .. },
            ) => *version == if abi_profile == "q3-modern" { 8 } else { 7 },
            _ => false,
        };
        if !matching {
            return Err("QVM save requires matching selected qagame API and ABI profile".to_string());
        }
    }
    let digest = execution.artifact_digest.clone().unwrap_or_default();
    let expected = ModuleIdentity {
        id: execution.owner_provider.clone(),
        artifact_path: execution
            .artifact_requested_path
            .clone()
            .unwrap_or_default(),
        revision: if execution.kind == "quakec" {
            digest.clone()
        } else {
            format!(
                "{}:{}",
                execution.mount_id.as_deref().unwrap_or(""),
                execution.mount_generation.unwrap_or(0)
            )
        },
        digest,
    };
    let kind = selection_kind(checkpoint).expect("restorable guest kind");
    if let GuestCheckpoint::NativeGuest {
        module,
        runtime_state,
        abi,
        ..
    } = checkpoint
    {
        if execution.kind != "native"
            || execution.owner_provider != context.source_provider
            || *module != expected
            || runtime_state.module != expected
            || execution.profile.as_ref() != Some(abi)
        {
            return Err(
                "Native Q3 checkpoint differs from the selected artifact and profile".to_string(),
            );
        }
        return Ok(Some(SimulationGuestSelection { index: 0, kind }));
    }
    if execution.owner_provider != context.source_provider
        || *guest_module(checkpoint) != expected
        || guest_host_module(checkpoint) != Some(&expected)
        || guest_api(checkpoint) != Some(&execution.api)
    {
        return Err(format!(
            "{name} checkpoint differs from the selected artifact and API"
        ));
    }
    Ok(Some(SimulationGuestSelection { index: 0, kind }))
}

/// `simulationGuestCheckpoint` over a full envelope image.
pub fn simulation_guest_checkpoint(
    image: &SaveImage,
) -> Result<Option<SimulationGuestSelection>, String> {
    let context = read_save_recipe_context(image)?;
    let tables = read_remaining_tables(image)?;
    simulation_guest_checkpoint_in(&context, &tables.guests)
}

/// `simulationQuakeCCheckpoint`.
pub fn simulation_quakec_checkpoint(
    image: &SaveImage,
) -> Result<Option<SimulationGuestSelection>, String> {
    Ok(simulation_guest_checkpoint(image)?
        .filter(|selection| selection.kind == SimulationGuestKind::Quakec))
}

/// `simulationQ3GuestCheckpoint`.
pub fn simulation_q3_guest_checkpoint(
    image: &SaveImage,
) -> Result<Option<SimulationGuestSelection>, String> {
    Ok(simulation_guest_checkpoint(image)?.filter(|selection| {
        matches!(
            selection.kind,
            SimulationGuestKind::Qvm | SimulationGuestKind::NativeGuest
        )
    }))
}

/// The `/^sha256:[0-9a-f]{64}$/` digest spelling `savedNativeModule`
/// accepts after the compatibility-manifest revision prefix.
fn is_sha256_digest(text: &str) -> bool {
    text.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

/// `savedNativeModule`: the native save's recorded module must be the
/// selected artifact (or its declared compatibility-manifest revision).
fn saved_native_module(
    image: &SaveImage,
    context: &SaveRecipeContext,
    schema: &str,
) -> Result<ModuleIdentity, String> {
    let Some(execution) = context
        .server_game()
        .filter(|module| module.kind == "native")
    else {
        return Err("Native saved identity has no source execution".to_string());
    };
    let record = simulation_provider_checkpoint(image, schema, &context.source_provider)?;
    let value = crate::save_value::decode_checkpoint_value(&record.bytes).map_err(format_error)?;
    let reader = SaveReader::with_path(&value, schema);
    let module = crate::execution::read_module(
        &reader.field("module").map_err(format_error)?,
    )
    .map_err(format_error)?;
    let digest = execution.artifact_digest.as_deref().unwrap_or("");
    let prefix = format!("{digest}/native-compatibility.json/");
    let declared = module
        .revision
        .strip_prefix(&prefix)
        .is_some_and(is_sha256_digest);
    if module.id != execution.owner_provider
        || module.artifact_path != execution.artifact_requested_path.as_deref().unwrap_or("")
        || module.digest != digest
        || (module.revision != digest && !declared)
    {
        return Err("Native saved identity differs from the selected artifact".to_string());
    }
    Ok(module)
}

/// `nativeQ2OriginalSave`: decode the API 3 files when the selected
/// execution is the classic native game; schema/execution mismatches
/// throw exactly as the source does.
fn native_q2_original_save_in(
    image: &SaveImage,
    context: &SaveRecipeContext,
    expected: Option<&ModuleIdentity>,
) -> Result<Option<crate::q2_classic_guest::Q2ClassicOriginalSave>, String> {
    let execution = context
        .server_game()
        .filter(|module| module.kind == "native" && api_kind(&module.api) != "q3-qagame");
    let Some(execution) = execution else {
        if has_schema(image, "q2:classic-native-original") {
            return Err("Original API 3 save has no matching native execution".to_string());
        }
        return Ok(None);
    };
    if api_kind(&execution.api) == "q2-rerelease-game" {
        if has_schema(image, "q2:classic-native-original") {
            return Err("Classic native save has a rerelease execution".to_string());
        }
        return Ok(None);
    }
    let classic = matches!(&execution.api, GameApiIdentity::Q2ClassicGame { version: 3 })
        && execution
            .profile
            .as_ref()
            .is_some_and(|profile| profile.kind == "windows-i386");
    if !classic {
        return Err("Unsupported native original-save execution".to_string());
    }
    if has_schema(image, "q2:rerelease-native-original") {
        return Err("Rerelease native save has a classic execution".to_string());
    }
    let module = match expected {
        Some(module) => module.clone(),
        None => saved_native_module(image, context, "q2:classic-native-original")?,
    };
    let record =
        simulation_provider_checkpoint(image, "q2:classic-native-original", &context.source_provider)?;
    let record = crate::q2_classic_guest::Q2ClassicOriginalRecord {
        provider: record.provider.clone(),
        schema: record.schema.clone(),
        version: record.version,
        bytes: record.bytes.clone(),
    };
    let identity = crate::q2_classic_guest::Q2ClassicOriginalIdentity {
        module,
        map: context.map_requested_path.clone(),
    };
    crate::q2_classic_guest::decode_q2_classic_original_save(&record, &identity)
        .map(Some)
        .map_err(format_error)
}

/// `nativeQ2OriginalSave` over a full envelope image.
pub fn native_q2_original_save(
    image: &SaveImage,
    expected: Option<&ModuleIdentity>,
) -> Result<Option<crate::q2_classic_guest::Q2ClassicOriginalSave>, String> {
    let context = read_save_recipe_context(image)?;
    native_q2_original_save_in(image, &context, expected)
}

/// `nativeQ2RereleaseSave`: decode the API 2023 files when the selected
/// execution is the rerelease native game.
fn native_q2_rerelease_save_in(
    image: &SaveImage,
    context: &SaveRecipeContext,
    expected: Option<&ModuleIdentity>,
) -> Result<Option<crate::q2_rerelease_native_save::Q2RereleaseNativeSave>, String> {
    let execution = context.server_game().filter(|module| {
        module.kind == "native" && api_kind(&module.api) == "q2-rerelease-game"
    });
    let Some(execution) = execution else {
        if has_schema(image, "q2:rerelease-native-original") {
            return Err("Rerelease native save has no matching execution".to_string());
        }
        return Ok(None);
    };
    let rerelease = matches!(
        &execution.api,
        GameApiIdentity::Q2RereleaseGame { version: 2023 }
    ) && execution
        .profile
        .as_ref()
        .is_some_and(|profile| profile.kind == "windows-x86-64");
    if !rerelease {
        return Err("Unsupported rerelease native save execution".to_string());
    }
    if has_schema(image, "q2:classic-native-original") {
        return Err("Classic native save has a rerelease execution".to_string());
    }
    let module = match expected {
        Some(module) => module.clone(),
        None => saved_native_module(image, context, "q2:rerelease-native-original")?,
    };
    let record = simulation_provider_checkpoint(
        image,
        "q2:rerelease-native-original",
        &context.source_provider,
    )?;
    let identity = crate::q2_rerelease_native_save::Q2RereleaseNativeIdentity {
        module,
        map: context.map_requested_path.clone(),
    };
    crate::q2_rerelease_native_save::decode_q2_rerelease_native_save(record, &identity)
        .map(Some)
        .map_err(format_error)
}

/// `nativeQ2RereleaseSave` over a full envelope image.
pub fn native_q2_rerelease_save(
    image: &SaveImage,
    expected: Option<&ModuleIdentity>,
) -> Result<Option<crate::q2_rerelease_native_save::Q2RereleaseNativeSave>, String> {
    let context = read_save_recipe_context(image)?;
    native_q2_rerelease_save_in(image, &context, expected)
}

/// `nativeQ2OriginalSave(image) ?? nativeQ2RereleaseSave(image)`.
enum NativeQ2Save {
    Classic(crate::q2_classic_guest::Q2ClassicOriginalSave),
    Rerelease(crate::q2_rerelease_native_save::Q2RereleaseNativeSave),
}

impl NativeQ2Save {
    /// `native.server.cvars` in `savedSourceCvars`.
    fn server_cvars(&self) -> &[u8] {
        match self {
            NativeQ2Save::Classic(save) => &save.server.cvars,
            NativeQ2Save::Rerelease(save) => &save.server_cvars,
        }
    }
}

fn native_q2_save_in(
    image: &SaveImage,
    context: &SaveRecipeContext,
) -> Result<Option<NativeQ2Save>, String> {
    if let Some(save) = native_q2_original_save_in(image, context, None)? {
        return Ok(Some(NativeQ2Save::Classic(save)));
    }
    Ok(native_q2_rerelease_save_in(image, context, None)?.map(NativeQ2Save::Rerelease))
}

/// `simulationSaveReader`: the decoded `world:simulation` checkpoint
/// value (the source's `SaveReader` cannot outlive its decoded value).
fn simulation_save_value_in(
    image: &SaveImage,
    context: &SaveRecipeContext,
) -> Result<serde_json::Value, String> {
    let record =
        simulation_provider_checkpoint(image, "world:simulation", &context.source_provider)?;
    crate::save_value::decode_checkpoint_value(&record.bytes).map_err(format_error)
}

/// `simulationSaveReader` over a full envelope image.
pub fn simulation_save_value(image: &SaveImage) -> Result<serde_json::Value, String> {
    let context = read_save_recipe_context(image)?;
    simulation_save_value_in(image, &context)
}

/// `simulationSaveReader(image).field("players").list(value => value.value).length`.
fn saved_player_count(value: &serde_json::Value) -> Result<usize, String> {
    let reader = SaveReader::with_path(value, "world:simulation");
    Ok(reader
        .field("players")
        .map_err(format_error)?
        .list(|_| Ok(()))
        .map_err(format_error)?
        .len())
}

/// `nativeQ2SavedClients`: empty unless a native Q2 save is selected.
pub fn native_q2_saved_clients(
    image: &SaveImage,
) -> Result<Vec<(i64, String, String)>, String> {
    let context = read_save_recipe_context(image)?;
    if native_q2_save_in(image, &context)?.is_none() {
        return Ok(Vec::new());
    }
    let value = simulation_save_value_in(image, &context)?;
    read_native_q2_saved_clients(&value).map_err(format_error)
}

/// `savedSourceCvars`: native server cvars directly, else the
/// `world:source-cvars` checkpoint when one was saved.
pub fn saved_source_cvars(image: &SaveImage) -> Result<Option<serde_json::Value>, String> {
    let context = read_save_recipe_context(image)?;
    if let Some(native) = native_q2_save_in(image, &context)? {
        return Ok(Some(
            crate::save_value::decode_checkpoint_value(native.server_cvars())
                .map_err(format_error)?,
        ));
    }
    if !has_schema(image, "world:source-cvars") {
        return Ok(None);
    }
    let record =
        simulation_provider_checkpoint(image, "world:source-cvars", &context.source_provider)?;
    Ok(Some(
        crate::save_value::decode_checkpoint_value(&record.bytes).map_err(format_error)?,
    ))
}

/// `nativeQ3RuntimeReader` over a full envelope image.
pub fn native_q3_runtime_reader(image: &SaveImage) -> Result<Q3RuntimeCheckpoint, String> {
    let context = read_save_recipe_context(image)?;
    let record =
        simulation_provider_checkpoint(image, "world:q3-runtime", &context.source_provider)?;
    let value = crate::save_value::decode_checkpoint_value(&record.bytes).map_err(format_error)?;
    read_q3_runtime_checkpoint(&value).map_err(format_error)
}

/// `savedSimulationSettings`: the settings core plus client slots from the
/// native rows, the player rows, or the saved Q3 guest client records,
/// matching which execution owns the players.
pub fn saved_simulation_settings(image: &SaveImage) -> Result<SavedSimulationSettings, String> {
    let context = read_save_recipe_context(image)?;
    let value = simulation_save_value_in(image, &context)?;
    let tables = read_remaining_tables(image)?;
    let guest = simulation_guest_checkpoint_in(&context, &tables.guests)?.filter(|selection| {
        matches!(
            selection.kind,
            SimulationGuestKind::Qvm | SimulationGuestKind::NativeGuest
        )
    });
    let reader = SaveReader::with_path(&value, "world:simulation");
    let settings = reader.field("settings").map_err(format_error)?;
    let initial_field = settings.field("initialSpawnPoint").map_err(format_error)?;
    let initial_spawn_point = if initial_field.raw().is_none() {
        String::new()
    } else {
        initial_field.string().map_err(format_error)?
    };
    let items_field = settings.field("startItems").map_err(format_error)?;
    let start_items = if items_field.raw().is_none() {
        String::new()
    } else {
        items_field.string().map_err(format_error)?
    };
    let skill = settings
        .field("skill")
        .map_err(format_error)?
        .choice_i64(&[0, 1, 2, 3])
        .map_err(format_error)?;
    let mode = settings
        .field("mode")
        .map_err(format_error)?
        .choice(&["singleplayer", "coop", "deathmatch"])
        .map_err(format_error)?;
    let max_clients = settings
        .field("maxClients")
        .map_err(format_error)?
        .integer(1)
        .map_err(format_error)?;
    let seed = settings
        .field("seed")
        .map_err(format_error)?
        .integer(0)
        .map_err(format_error)?;
    let host_milliseconds = reader
        .field("hostMilliseconds")
        .map_err(format_error)?
        .finite()
        .map_err(format_error)?;
    let client_slots = if native_q2_save_in(image, &context)?.is_some() {
        read_native_q2_saved_clients(&value)
            .map_err(format_error)?
            .into_iter()
            .map(|(slot, _, _)| slot)
            .collect()
    } else if guest.is_none() {
        reader
            .field("players")
            .map_err(format_error)?
            .list(|player| player.field("clientSlot")?.integer(0))
            .map_err(format_error)?
    } else {
        let selection = guest.expect("Q3 guest selection");
        crate::q3_guest_runtime::saved_q3_guest_clients(&tables.guests[selection.index])
            .map_err(format_error)?
            .into_iter()
            .map(|client| client.slot)
            .collect()
    };
    Ok(SavedSimulationSettings {
        skill,
        mode,
        max_clients,
        seed,
        initial_spawn_point,
        start_items,
        host_milliseconds,
        client_slots,
    })
}

/// `validateSimulationSave`: the full provider, guest, native, bot, cvar,
/// typescript-checkpoint, clock, random and actor gates, in source order.
pub fn validate_simulation_save(image: &SaveImage) -> Result<(), String> {
    let context = read_save_recipe_context(image)?;
    validate_save_providers(image, &context.source_provider)?;
    let tables = read_remaining_tables(image)?;
    let guest = simulation_guest_checkpoint_in(&context, &tables.guests)?;
    let native = native_q2_save_in(image, &context)?;
    let guest_owns_players = guest.is_some_and(|selection| {
        matches!(
            selection.kind,
            SimulationGuestKind::Qvm | SimulationGuestKind::NativeGuest
        )
    });
    if native.is_some() || guest_owns_players {
        let value = simulation_save_value_in(image, &context)?;
        let players = saved_player_count(&value)?;
        if native.is_some() && players != 0 {
            return Err("Native Q2 players must remain source-owned".to_string());
        }
        if guest_owns_players && players != 0 {
            return Err(
                "Q3 guest players must remain owned by the saved guest client records".to_string(),
            );
        }
    }
    let execution = context.server_game();
    let typescript = execution.is_some_and(|module| module.kind == "typescript");
    let bots = crate::bots_checkpoint::saved_bot_checkpoint(image).map_err(format_error)?;
    if bots.is_some() && !typescript {
        return Err("Saved bot services have no supported source owner".to_string());
    }
    if bots.is_some()
        && typescript
        && execution.is_some_and(|module| api_kind(&module.api) != "q3-qagame")
    {
        simulation_provider_checkpoint(image, "world:source-cvars", &context.source_provider)?;
    }
    if has_schema(image, "world:source-cvars") {
        let cvar_api = execution.is_some_and(|module| {
            matches!(
                api_kind(&module.api),
                "q1-netquake" | "q1-quakeworld" | "q2-classic-game" | "q2-rerelease-game"
            )
        });
        if !typescript || !cvar_api {
            return Err("Saved common cvars have no matching source owner".to_string());
        }
        simulation_provider_checkpoint(image, "world:source-cvars", &context.source_provider)?;
    }
    if guest.is_none() && typescript {
        let api = api_kind(&execution.expect("typescript execution").api);
        if api == "q1-netquake" || api == "q1-quakeworld" {
            simulation_provider_checkpoint(image, "q1:foundation", &context.source_provider)?;
        } else if api == "q2-classic-game" || api == "q2-rerelease-game" {
            for schema in [
                "q2:composition",
                "q2:foundation",
                "q2:items",
                "q2:movers",
                "q2:monsters",
                "q2:weapons",
                "q2:players",
                "q2:base-entities",
            ] {
                simulation_provider_checkpoint(image, schema, &context.source_provider)?;
            }
        } else if api == "q3-qagame" {
            simulation_provider_checkpoint(image, "q3:native", &context.source_provider)?;
            simulation_provider_checkpoint(image, "world:q3-runtime", &context.source_provider)?;
        }
    }
    let root = SaveReader::with_path(&image.raw, "save");
    let frame = crate::save_profiles::read_frame(&root.field("frame").map_err(format_error)?)
        .map_err(format_error)?;
    let clocks: Vec<&crate::save_image_schema::ClockEntry> = tables
        .clocks
        .iter()
        .filter(|clock| clock.provider == context.source_provider)
        .collect();
    if clocks.len() != 1 || clocks[0].time != frame.time {
        return Err("Saved source clock disagrees with its frame".to_string());
    }
    if tables
        .random
        .iter()
        .filter(|random| random.provider == context.source_provider)
        .count()
        != 1
    {
        return Err("Save requires one matching source random stream".to_string());
    }
    validate_actor_state_uniqueness(image)?;
    let mut configured = HashSet::new();
    for entry in &tables.configurations {
        let key = format!("{}/{}", entry.actor.slot, entry.actor.generation);
        if !configured.insert(key) {
            return Err("Duplicate saved actor state".to_string());
        }
    }
    Ok(())
}

#[cfg(test)]
mod simulation_save_tests {
    use super::*;

    fn image_with(providers: Vec<ProviderCheckpoint>) -> SaveImage {
        SaveImage {
            schema_version: 4,
            legacy_armor_layout: false,
            next_event_sequence: 0,
            actors: Vec::new(),
            providers,
            bodies: Vec::new(),
            combat: Vec::new(),
            inventories: Vec::new(),
            thinks: Vec::new(),
            raw: serde_json::Value::Null,
        }
    }

    fn row(provider: &str, schema: &str, version: i64) -> ProviderCheckpoint {
        ProviderCheckpoint {
            provider: provider.to_string(),
            schema: schema.to_string(),
            version,
            bytes: Vec::new(),
        }
    }

    #[test]
    fn checkpoint_lookup() {
        let image = image_with(vec![
            row("world:actors", "world:source-slots", 1),
            row("source:host", "world:simulation", 11),
        ]);
        assert_eq!(
            simulation_provider_checkpoint(&image, "world:simulation", "source:host")
                .unwrap()
                .version,
            11
        );
        assert_eq!(
            simulation_provider_checkpoint(&image, "world:source-slots", "source:host")
                .unwrap()
                .provider,
            "world:actors"
        );
        assert_eq!(
            simulation_provider_checkpoint(&image, "world:q3-runtime", "source:host").unwrap_err(),
            "Missing or unsupported saved provider world:q3-runtime"
        );
    }

    #[test]
    fn checkpoint_duplicates_and_wrong_owner() {
        let image = image_with(vec![
            row("source:host", "world:simulation", 11),
            row("source:host", "world:simulation", 11),
        ]);
        assert_eq!(
            simulation_provider_checkpoint(&image, "world:simulation", "source:host").unwrap_err(),
            "Missing or unsupported saved provider world:simulation"
        );
        assert_eq!(
            validate_save_providers(&image, "source:host").unwrap_err(),
            "Duplicate saved provider world:simulation"
        );
        let foreign = image_with(vec![row("other", "world:simulation", 11)]);
        assert_eq!(
            simulation_provider_checkpoint(&foreign, "world:simulation", "source:host").unwrap_err(),
            "Missing or unsupported saved provider world:simulation"
        );
    }

    #[test]
    fn required_checkpoints() {
        let image = image_with(vec![
            row("world:actors", "world:source-slots", 1),
            row("source:host", "world:simulation", 11),
        ]);
        assert!(validate_save_providers(&image, "source:host").is_ok());
        let incomplete = image_with(vec![row("source:host", "world:simulation", 11)]);
        assert_eq!(
            validate_save_providers(&incomplete, "source:host").unwrap_err(),
            "Missing or unsupported saved provider world:source-slots"
        );
    }

    #[test]
    fn player_ownership_validation() {
        let value = serde_json::json!({
            "clients": [{"slot": 2, "state": "admitted", "clientState": "connected", "actor": {"slot": 5, "generation": 1}}],
            "players": [{"state": "playerDirect", "control": 2, "guest": {"slot": 5, "generation": 1}}],
        });
        assert!(validate_player_ownership(&value).is_ok());
        let foreign = serde_json::json!({
            "clients": [{"slot": 2, "state": "admitted", "clientState": "connected", "actor": {"slot": 5, "generation": 1}}],
            "players": [{"state": "playerDirect", "control": 2, "guest": {"slot": 9, "generation": 1}}],
        });
        assert!(validate_player_ownership(&foreign).is_err());
        let indirect = serde_json::json!({
            "clients": [],
            "players": [{"state": "guest", "control": 2, "guest": null}],
        });
        assert!(validate_player_ownership(&indirect).is_err());
    }

    #[test]
    fn native_clients_read() {
        let value = serde_json::json!({
            "nativeClients": [{"clientSlot": 1, "phase": "active", "userinfo": "\\name\\Bot"}],
        });
        let clients = read_native_q2_saved_clients(&value).unwrap();
        assert_eq!(clients.len(), 1);
        let duplicate = serde_json::json!({
            "nativeClients": [
                {"clientSlot": 1, "phase": "active", "userinfo": "a"},
                {"clientSlot": 1, "phase": "connected", "userinfo": "b"},
            ],
        });
        let error = read_native_q2_saved_clients(&duplicate).unwrap_err();
        assert_eq!(error.message, "Duplicate native saved client slot");
    }

    #[test]
    fn saved_settings_read() {
        let value = serde_json::json!({
            "settings": {"skill": 2, "mode": "coop", "maxClients": 8, "seed": 42, "initialSpawnPoint": "start", "startItems": "shells"},
            "hostMilliseconds": 1000.5,
            "players": [{"clientSlot": 0}, {"clientSlot": 3}],
        });
        let settings = read_saved_simulation_settings(&value).unwrap();
        assert_eq!(settings.skill, 2);
        assert_eq!(settings.mode, "coop");
        assert_eq!(settings.client_slots, vec![0, 3]);
        assert_eq!(settings.initial_spawn_point, "start");
        let missing_optional = serde_json::json!({
            "settings": {"skill": 0, "mode": "singleplayer", "maxClients": 1, "seed": 0},
            "hostMilliseconds": 0.0,
            "players": [],
        });
        let settings = read_saved_simulation_settings(&missing_optional).unwrap();
        assert_eq!(settings.initial_spawn_point, "");
        assert_eq!(settings.start_items, "");
        let bad_skill = serde_json::json!({
            "settings": {"skill": 9, "mode": "coop", "maxClients": 8, "seed": 0},
            "hostMilliseconds": 0.0,
            "players": [],
        });
        assert!(read_saved_simulation_settings(&bad_skill).is_err());
    }

    #[test]
    fn q3_runtime_read() {
        let value = serde_json::json!({
            "arsenals": [{
                "actor": {"slot": 2, "generation": 1},
                "state": {
                    "product": "baseq3", "maxHealth": 100, "spectator": false,
                    "persistentPowerupTag": 0, "holdableItem": 0, "holdableTag": 0,
                    "respawned": false, "useItemHeld": true, "eventSequence": 5,
                    "fractionalMilliseconds": 0.25, "externalSlot": "active",
                    "requestedWeapon": null,
                },
            }],
            "movement": [{
                "actor": {"slot": 2, "generation": 1},
                "state": {"traceMask": 1, "fixedMsec": null, "noFootsteps": true, "gauntletHit": false, "debugLevel": 0},
            }],
            "lastAttacks": [],
        });
        let runtime = read_q3_runtime_checkpoint(&value).unwrap();
        assert_eq!(runtime.arsenals.len(), 1);
        let arsenal = &runtime.arsenals[0].1;
        assert_eq!(arsenal.product, "baseq3");
        assert_eq!(arsenal.event_sequence, 5);
        assert_eq!(arsenal.requested_weapon, None);
    }

    #[test]
    fn native_save_dispatch() {
        let classic = NativeSaveExecution {
            native: true,
            api_kind: "q2-classic-game".to_string(),
            version: 3,
            profile_kind: "windows-i386".to_string(),
        };
        assert_eq!(
            native_q2_save_kind(&classic, true, false).unwrap(),
            NativeQ2SaveKind::Classic
        );
        assert_eq!(
            native_q2_save_kind(&classic, false, false).unwrap(),
            NativeQ2SaveKind::Classic
        );
        assert_eq!(
            native_q2_save_kind(&classic, false, true).unwrap_err(),
            "Rerelease native save has a classic execution"
        );
        let rerelease = NativeSaveExecution {
            native: true,
            api_kind: "q2-rerelease-game".to_string(),
            version: 2023,
            profile_kind: "windows-x86-64".to_string(),
        };
        assert_eq!(
            native_q2_save_kind(&rerelease, false, true).unwrap(),
            NativeQ2SaveKind::Rerelease
        );
        assert_eq!(
            native_q2_save_kind(&rerelease, true, false).unwrap_err(),
            "Classic native save has a rerelease execution"
        );
        let bad_version = NativeSaveExecution {
            api_kind: "q2-rerelease-game".to_string(),
            version: 2022,
            ..rerelease.clone()
        };
        assert_eq!(
            native_q2_save_kind(&bad_version, false, true).unwrap_err(),
            "Unsupported rerelease native save execution"
        );
        let missing = NativeSaveExecution {
            native: false,
            api_kind: String::new(),
            version: 0,
            profile_kind: String::new(),
        };
        assert_eq!(
            native_q2_save_kind(&missing, false, false).unwrap(),
            NativeQ2SaveKind::None
        );
        assert_eq!(
            native_q2_save_kind(&missing, true, false).unwrap_err(),
            "Original API 3 save has no matching native execution"
        );
        assert_eq!(
            native_q2_save_kind(&missing, false, true).unwrap_err(),
            "Rerelease native save has no matching execution"
        );
        let qagame = NativeSaveExecution {
            native: true,
            api_kind: "q3-qagame".to_string(),
            version: 1,
            profile_kind: String::new(),
        };
        assert_eq!(
            native_q2_save_kind(&qagame, false, false).unwrap(),
            NativeQ2SaveKind::None
        );
    }

    #[test]
    fn actor_state_uniqueness() {
        let mut image = image_with(vec![
            row("world:actors", "world:source-slots", 1),
            row("source:host", "world:simulation", 11),
        ]);
        image.bodies.push(crate::save_image::BodyCheckpoint {
            actor: SavedActorId {
                slot: 3,
                generation: 1,
            },
            link_count: 0,
        });
        assert!(validate_actor_state_uniqueness(&image).is_ok());
        image.bodies.push(crate::save_image::BodyCheckpoint {
            actor: SavedActorId {
                slot: 3,
                generation: 1,
            },
            link_count: 0,
        });
        assert_eq!(
            validate_actor_state_uniqueness(&image).unwrap_err(),
            "Duplicate saved actor state"
        );
    }
}

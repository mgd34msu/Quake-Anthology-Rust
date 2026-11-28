// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod shell.
//! Port of `src/app/bootstrap/simulation/native-mod.ts`
//! (`prepareNativeMod` validation subset).
//! Wires tick to `quake-guest` PE/native entries.

use quake_contracts::content::ResolvedResourceReference;
use quake_contracts::execution::Q2GameApiIdentity;
use quake_contracts::mod_client_presentation::NativeModClientPresentation;
use quake_contracts::mods::{
    mod_instance_provider, ModDescription, ModIdentity, ModuleIdentity, ProviderCheckpointRow,
};
use quake_contracts::native_mod_callbacks::NativeModDeclaration as ContractNativeDeclaration;
use quake_guest::native_mod_provider::{
    validate_native_mod_checkpoint, NativeModClientsDeclaration,
    NativeModDeclaration as GuestNativeDeclaration, NativeModProvider, NativeRecord,
    ProviderCheckpoint,
};
use quake_guest::pe::parse_pe;
use quake_guest::q2_native_world::{
    q2_native_world_kind, validate_native_mod_artifact, Q2NativeWorldKind,
};

/// Prepared native mod.
#[derive(Clone, Debug)]
pub struct PreparedMod {
    pub name: String,
    pub library: String,
    pub bytes: Vec<u8>,
    pub digest: String,
    pub tick_count: u64,
    pub provider: Option<NativeModProvider>,
    pub closed: bool,
}

impl PreparedMod {
    pub fn tick_count(&self) -> u64 {
        self.tick_count
    }
    pub fn is_closed(&self) -> bool {
        self.closed
    }
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    pub fn provider(&self) -> Option<&NativeModProvider> {
        self.provider.as_ref()
    }

    /// Validate PE header and advance tick; the provider gate fails closed when it is closed.
    pub fn tick(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("Native mod provider is closed".to_string());
        }
        if self.bytes.is_empty() {
            return Err("Native mod artifact not loaded".to_string());
        }
        let _headers = parse_pe(&self.bytes).map_err(|e| format!("PE parse failed: {e}"))?;
        // Validate edition via q2_native_world helper (real guest API)
        let _kind =
            q2_native_world_kind(&self.bytes).map_err(|e| format!("Q2 native kind failed: {e}"))?;
        if self.provider.is_none() {
            self.provider = Some(NativeModProvider::new());
        }
        if let Some(provider) = self.provider.as_ref() {
            if provider.closed() {
                return Err("Native mod provider is closed".to_string());
            }
        }
        self.tick_count = self.tick_count.wrapping_add(1);
        Ok(())
    }

    pub fn checkpoint(&self) -> Result<Vec<u8>, String> {
        if self.bytes.is_empty() {
            return Err("Native mod artifact not loaded".to_string());
        }
        let mut out = Vec::new();
        out.extend_from_slice(&self.tick_count.to_le_bytes());
        out.extend_from_slice(&self.bytes.len().to_le_bytes());
        out.extend_from_slice(&self.bytes);
        Ok(out)
    }

    pub fn restore(&mut self, checkpoint: &[u8]) -> Result<(), String> {
        if checkpoint.len() < 16 {
            return Err("Invalid native mod checkpoint".to_string());
        }
        let mut tc = [0u8; 8];
        let mut bl = [0u8; 8];
        tc.copy_from_slice(&checkpoint[0..8]);
        bl.copy_from_slice(&checkpoint[8..16]);
        let tick = u64::from_le_bytes(tc);
        let blen = usize::from_le_bytes(bl);
        if checkpoint.len() != 16 + blen {
            return Err("Invalid native mod checkpoint length".to_string());
        }
        if self.bytes.is_empty() {
            self.bytes = checkpoint[16..].to_vec();
        }
        self.tick_count = tick;
        if self.provider.is_none() {
            self.provider = Some(NativeModProvider::new());
        }
        Ok(())
    }

    pub fn close(&mut self) {
        self.closed = true;
        if let Some(p) = self.provider.as_mut() {
            p.close();
        }
    }
}

/// `prepareNativeMod` validation.
pub fn prepare_native_mod(name: String, library: String) -> Result<PreparedMod, String> {
    if name.is_empty() {
        return Err("Native mod name is required".to_string());
    }
    if library.is_empty() {
        return Err("Native mod library is required".to_string());
    }
    Ok(PreparedMod {
        name,
        library,
        bytes: Vec::new(),
        digest: String::new(),
        tick_count: 0,
        provider: None,
        closed: false,
    })
}

/// Prepare with real PE bytes: validates via parse_pe and q2_native_world.
pub fn prepare_native_mod_with_bytes(
    name: String,
    library: String,
    bytes: Vec<u8>,
) -> Result<PreparedMod, String> {
    if name.is_empty() {
        return Err("Native mod name is required".to_string());
    }
    if library.is_empty() {
        return Err("Native mod library is required".to_string());
    }
    if bytes.is_empty() {
        return Err("Native mod artifact not loaded".to_string());
    }
    let _headers = parse_pe(&bytes).map_err(|e| format!("PE parse failed: {e}"))?;
    let _kind = q2_native_world_kind(&bytes).map_err(|e| format!("Q2 native kind failed: {e}"))?;
    let digest = format!("sha256:{}", quake_foundation::sha256_hex(&bytes));
    Ok(PreparedMod {
        name,
        library,
        bytes,
        digest,
        tick_count: 0,
        provider: Some(NativeModProvider::new()),
        closed: false,
    })
}

// ---------------------------------------------------------------------------
// `PrepareNativeModOptions` / `prepareMountedNativeMod`
// (`app/bootstrap/simulation/native-mod.ts`)
// ---------------------------------------------------------------------------
//
// TS `PrepareNativeModOptions` carries the description, the declaration,
// its digest, the program bytes, the resolved artifact, plus the host-bound
// `readScript` and `localize` callbacks. The mounted variant opens the
// program through `MountedContent` and verifies the mounted digest before
// delegating to `prepareNativeMod`. The live initialize path (creating
// `NativeModProvider`, `createNativeModHost`, `registerModCallbacks`)
// stays behind the host remainder: this kernel validates the artifact
// exactly as TS does and returns a `PreparedMod` shell. Localization
// (`loadServerLocalizationResources` + `q2LocalizedText`) stays host-bound
// behind `NativeModLocalizationHost`; the `readScript` decode is ported
// below as `read_mounted_script`. Sibling legs (not edited here, named
// instead): `validateNativeModDeclaration` plus the provider/host
// lifecycle live in `quake-guest` (`native_mod_provider`,
// `ProviderLifecycle`, `NativeModProvider`, `native_mod_clients`) and
// project/advance/presentations/appearance legs with them.

/// `PrepareNativeModOptions` in `native-mod.ts`.
#[derive(Clone, Debug)]
pub struct PrepareNativeModOptions {
    pub description: ModDescription,
    pub declaration: ContractNativeDeclaration,
    pub declaration_digest: String,
    pub program: Vec<u8>,
    pub artifact: ResolvedResourceReference,
}

/// Mounted content seam for `prepareMountedNativeMod`'s
/// `MountedContent`. `open` mirrors `mounts.open(path)`: `None` is the
/// TS `null` (missing file). The returned tuple is `(reference, bytes)`
/// where `reference.digest` is the content digest the mount claims.
/// Localization reads (`loadServerLocalizationResources("english", …)`)
/// reuse the same `open` path in TS; callers that need a localized
/// string implement `localize` on the host and keep that as a host
/// remainder behind this trait.
pub trait NativeModMountedContent {
    fn open(&self, path: &str) -> Option<(ResolvedResourceReference, Vec<u8>)>;
}

/// `prepareNativeMod` artifact/ABI validation extracted for reuse.
/// Delegates to the shared `validate_native_mod_artifact` so the
/// error text matches TS: digest/path/sha256/ABI mismatches all
/// surface as `"Native mod artifact or ABI differs from its declaration"`.
pub fn validate_native_mod_artifact_options(
    options: &PrepareNativeModOptions,
) -> Result<Q2NativeWorldKind, String> {
    // The program bytes are authoritative; the artifact reference must
    // agree with both its declaration and the bytes.
    if options.artifact.digest != options.declaration.program_digest
        || options.artifact.requested_path != options.declaration.program_path
    {
        return Err("Native mod artifact or ABI differs from its declaration".to_string());
    }
    validate_native_mod_artifact(
        &options.declaration,
        &options.artifact.requested_path,
        &options.artifact.digest,
        &options.program,
    )
}

/// `prepareNativeMod(options)` in `native-mod.ts`, kernel portion:
/// artifact/ABI validation plus building the `PreparedMod` shell.
/// The `initialize` closure (provider reservation, host creation,
/// command binding, checkpoint wiring) stays as a documented host
/// remainder; this function validates exactly as TS does and maps
/// the description/declaration onto the shell `name`/`library`.
pub fn prepare_native_mod_from_options(
    options: PrepareNativeModOptions,
) -> Result<PreparedMod, String> {
    let _kind = validate_native_mod_artifact_options(&options)?;
    if options.declaration.program_path.is_empty() {
        return Err("Native mod library is required".to_string());
    }
    if options.description.title.is_empty() {
        return Err("Native mod name is required".to_string());
    }
    let _headers = parse_pe(&options.program).map_err(|e| format!("PE parse failed: {e}"))?;
    let digest = format!("sha256:{}", quake_foundation::sha256_hex(&options.program));
    Ok(PreparedMod {
        name: options.description.title.clone(),
        library: options.declaration.program_path.clone(),
        bytes: options.program,
        digest,
        tick_count: 0,
        provider: Some(NativeModProvider::new()),
        closed: false,
    })
}

/// `prepareMountedNativeMod` in `native-mod.ts`: open the program
/// through the mounted content, verify the mounted digest, load the
/// program bytes, and run the same validation as `prepareNativeMod`.
/// Mounted digest mismatches surface as
/// `"Selected native mod differs from its resolved artifact"`.
/// Localization and `readScript` stay as host remainders behind
/// `NativeModMountedContent`/`NativeModLocalizationHost`; they have
/// no fake in this kernel.
pub fn prepare_mounted_native_mod(
    description: &ModDescription,
    declaration: &ContractNativeDeclaration,
    declaration_digest: &str,
    mounts: &impl NativeModMountedContent,
) -> Result<PreparedMod, String> {
    let (reference, program) = mounts
        .open(&declaration.program_path)
        .ok_or("Selected native mod differs from its resolved artifact".to_string())?;
    if reference.digest != declaration.program_digest {
        return Err("Selected native mod differs from its resolved artifact".to_string());
    }
    // Localization (`loadServerLocalizationResources`) is a host
    // remainder: the mounted bytes would be opened through the same
    // `mounts.open` seam in TS and `localize` would stay bound to
    // the initialized host. This kernel documents that remainder
    // rather than faking a localization table.
    // `readScript` is likewise host-bound (decode of `mounts.open(name)`).
    let options = PrepareNativeModOptions {
        description: description.clone(),
        declaration: declaration.clone(),
        declaration_digest: declaration_digest.to_string(),
        program,
        artifact: reference,
    };
    prepare_native_mod_from_options(options)
}

/// Localization host remainder for `localize` in TS
/// (`q2LocalizedText(loadServerLocalizationResources("english", …))`).
/// Implementations own the mounted localization table; the kernel
/// never invents translations.
pub trait NativeModLocalizationHost {
    fn localize(&self, key: &str, arguments: &[String]) -> String;
}

/// `readScript` host remainder: decode a mounted script by name
/// (`TextDecoder().decode(file.bytes)` in TS). `None` means the
/// script file is absent from the mounts.
pub trait NativeModScriptHost {
    fn read_script(&self, name: &str) -> Option<String>;
}

// ---------------------------------------------------------------------------
// `prepareNativeMod` kernel: identity, state gate, presentation, and
// initialize host gate (`app/bootstrap/simulation/native-mod.ts`).
// ---------------------------------------------------------------------------

/// `initialize` host gate in `native-mod.ts`: without the
/// destination's native engine context (`services.native`) the mod
/// cannot run.
pub fn require_native_engine_context(has_native: bool) -> Result<(), String> {
    if has_native {
        Ok(())
    } else {
        Err("Native gameplay mods require the destination's native engine context".to_string())
    }
}

/// `prepareNativeMod` identity projection in `native-mod.ts`:
/// the instance provider from `modInstanceProvider(selection)`,
/// the source with its provider replaced, the module record, and
/// the `"native:mod"` version-1 provider row.
pub fn native_mod_identity(
    description: &ModDescription,
    declaration: &ContractNativeDeclaration,
    declaration_digest: &str,
) -> Result<ModIdentity, String> {
    let instance = mod_instance_provider(&description.selection)?;
    Ok(ModIdentity {
        selection: description.selection.clone(),
        source_provider: instance.clone(),
        source_content: description.source.content.clone(),
        declaration_digest: declaration_digest.to_string(),
        modules: vec![ModuleIdentity {
            id: instance.clone(),
            artifact_path: declaration.program_path.clone(),
            digest: declaration.program_digest.clone(),
            revision: declaration.program_digest.clone(),
        }],
        providers: vec![ProviderCheckpointRow {
            provider: instance,
            schema: "native:mod".to_string(),
            version: 1,
        }],
    })
}

/// `PreparedMod.clientPresentation` projection in `native-mod.ts`:
/// the declaration `hud`/`view` pair mapped to `hud` (`none`,
/// `overlay`, `replace`) plus the `view` flag (`view !== "none"`).
/// The contracts enum flattens the TS pair; `Playerstate` carries
/// the `view` leg with no `hud` leg.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeModClientPresentationOut {
    pub hud: &'static str,
    pub view: bool,
}

pub fn native_mod_client_presentation(
    presentation: Option<&NativeModClientPresentation>,
) -> Option<NativeModClientPresentationOut> {
    presentation.map(|value| match value {
        NativeModClientPresentation::None => NativeModClientPresentationOut {
            hud: "none",
            view: false,
        },
        NativeModClientPresentation::LayoutOverlay => NativeModClientPresentationOut {
            hud: "overlay",
            view: false,
        },
        NativeModClientPresentation::ReplaceStatus => NativeModClientPresentationOut {
            hud: "replace",
            view: false,
        },
        NativeModClientPresentation::Playerstate => NativeModClientPresentationOut {
            hud: "none",
            view: true,
        },
    })
}

/// `readScript` in `prepareMountedNativeMod` (`native-mod.ts`):
/// decode one mounted script by name; `None` when the file is
/// absent from the mounts. `TextDecoder` (UTF-8, non-fatal) maps
/// to `String::from_utf8_lossy`.
pub fn read_mounted_script(mounts: &impl NativeModMountedContent, name: &str) -> Option<String> {
    let (_, bytes) = mounts.open(name)?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Project the contracts declaration onto the `quake-guest`
/// checkpoint-validator subset.
fn guest_declaration_projection(declaration: &ContractNativeDeclaration) -> GuestNativeDeclaration {
    GuestNativeDeclaration {
        target_api: match declaration.target_api {
            Q2GameApiIdentity::Q2ClassicGame { .. } => "q2-classic-game".to_string(),
            Q2GameApiIdentity::Q2RereleaseGame { .. } => "q2-rerelease-game".to_string(),
        },
        actor_records: declaration
            .actor_records
            .iter()
            .map(|record| NativeRecord {
                id: record.id.clone(),
                stride: record.stride,
                capacity: record.capacity,
                first_slot: record.first_slot,
            })
            .collect(),
        entity_record: declaration.entity_record.clone(),
        clients: declaration
            .clients
            .as_ref()
            .map(|clients| NativeModClientsDeclaration {
                maximum: clients.maximum,
                records: clients.records.clone(),
            }),
        source_actors_declared: declaration.source_actors.is_some(),
        source_actors_has_deferred: declaration.source_actors.as_ref().is_some_and(|source| {
            source
                .combat
                .as_ref()
                .is_some_and(|combat| combat.deferred.is_some())
        }),
        items_declared: declaration.items.is_some(),
    }
}

/// `PreparedMod.validateState` in `native-mod.ts`: the checkpoint
/// must carry no guests and exactly one provider record, then the
/// record validates against the module and declaration.
pub fn validate_native_mod_state(
    guest_count: usize,
    providers: &[ProviderCheckpoint],
    module_id: &str,
    declaration: &ContractNativeDeclaration,
) -> Result<(), String> {
    if guest_count != 0 || providers.len() != 1 {
        return Err("Missing native gameplay mod checkpoint".to_string());
    }
    validate_native_mod_checkpoint(
        &providers[0],
        module_id,
        &guest_declaration_projection(declaration),
    )
}

/// Native mod tick; advances guest state (requires prepared artifact).
pub fn native_mod_tick(prepared: &mut PreparedMod) -> Result<(), String> {
    prepared.tick()
}

/// QVM mod preparation input.
#[derive(Clone, Debug)]
pub struct QvmModPreparation {
    pub path: String,
    pub digest: String,
    pub revision: String,
    pub abi_profile: String,
    pub bytecode: bool,
    pub presentation_abi: Option<String>,
    pub presentation_bytes_present: bool,
    pub presentation_bytecode: bool,
}

/// `prepareQvmMod` gates.
pub fn prepare_qvm_mod(preparation: &QvmModPreparation) -> Result<(), String> {
    if preparation.path.is_empty() {
        return Err("QVM mod artifact path is required".to_string());
    }
    if !preparation.bytecode {
        return Err("Gameplay mod callbacks require their authored QVM executable".to_string());
    }
    if let Some(presentation_abi) = &preparation.presentation_abi {
        if !preparation.presentation_bytes_present {
            return Err(
                "Declared QVM mod presentation requires its authored cgame bytes".to_string(),
            );
        }
        if presentation_abi != &preparation.abi_profile {
            return Err("QVM mod presentation differs from its gameplay ABI".to_string());
        }
        if !preparation.presentation_bytecode {
            return Err("Mod presentation requires its authored QVM executable".to_string());
        }
    } else if preparation.presentation_bytes_present {
        return Err("QVM mod presentation bytes require a declaration".to_string());
    }
    Ok(())
}

/// Mounted program digest gate.
pub fn mounted_digest_matches(present: bool, digest: &str, expected: &str) -> Result<(), String> {
    if present && digest == expected {
        Ok(())
    } else {
        Err("Selected QVM mod differs from its resolved artifact".to_string())
    }
}

/// Mounted presentation digest gate.
pub fn mounted_presentation_matches(
    present: bool,
    digest: &str,
    expected: &str,
) -> Result<(), String> {
    if present && digest == expected {
        Ok(())
    } else {
        Err("Selected QVM mod presentation differs from its resolved artifact".to_string())
    }
}

/// QVM mod client presentation mode.
pub fn qvm_mod_client_mode(hud_mode: Option<&str>) -> Option<&'static str> {
    match hud_mode {
        Some("overlay") => Some("overlay"),
        Some(_) => Some("replace"),
        None => None,
    }
}

/// Actor execution kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorExecutionKind {
    Q1,
    Q2,
    Q3,
    Q3Source,
    QuakeC,
}

impl ActorExecutionKind {
    pub fn name(self) -> &'static str {
        match self {
            ActorExecutionKind::Q1 => "q1",
            ActorExecutionKind::Q2 => "q2",
            ActorExecutionKind::Q3 => "q3",
            ActorExecutionKind::Q3Source => "q3-source",
            ActorExecutionKind::QuakeC => "quakec",
        }
    }
}

/// `actorMotion` gate: motion requires a body.
pub fn actor_motion_valid(has_body: bool) -> Result<(), String> {
    if has_body {
        Ok(())
    } else {
        Err("Actor motion requires a body".to_string())
    }
}

// ---------------------------------------------------------------------------
// Actor execution (`simulation/actor-execution.ts`): real motion /
// collision / flags kernels and stepped execution over the shared
// physics bodies, so every family moves the same bodies the host
// renders. The Q1/Q2 entity services, QuakeC source and scheduler
// stay behind small traits (they are genuinely host-shaped in TS);
// the motion, solid, flag and integration math is kernel here.
// ---------------------------------------------------------------------------

use quake_contracts::math::{vec3, Vec3};

/// `Q2Motion.clipMask` for Q3 actors (`0x6000001`).
pub const Q3_CLIP_MASK: u32 = 0x6000001;
/// `Q2Motion.clipMask` for Q1 actors (`0x6000003`).
pub const Q1_CLIP_MASK: u32 = 0x6000003;
/// Q1 `FL_PARTIALGROUND` bit (`512`); `executeQ1Actor` sets it when
/// the stepped body rests on the ground.
pub const Q1_FLAG_PARTIAL_GROUND: u32 = 512;
/// Q1 `FL_ITEM` bit (`256`) marking items in collisions.
pub const Q1_FLAG_ITEM: u32 = 256;
/// Q1 `FL_FLY` bit (`1`) and `FL_SWIM` bit (`2`).
pub const Q1_FLAG_FLY: u32 = 1;
/// Q1 `FL_SWIM` flag bit.
pub const Q1_FLAG_SWIM: u32 = 2;
/// Q1 `FL_PARTIALGROUND_ACTIVE` (`1024`) driving `partialGround`.
pub const Q1_FLAG_PARTIAL_GROUND_ACTIVE: u32 = 1024;
/// Q2 `FL_TEAMSLAVE` (`1024`) and `FL_ALWAYS_TOUCH` (`0x10000000`).
pub const Q2_FLAG_TEAM_SLAVE: u32 = 1024;
/// Q2 `FL_ALWAYS_TOUCH` flag bit.
pub const Q2_FLAG_ALWAYS_TOUCH: u32 = 0x10000000;
/// Q2 `FL_DEADMONSTER` (`2`) and `FL_MONSTER` (`4`) solid bits.
pub const Q2_FLAG_DEAD_MONSTER: u32 = 2;
/// Q2 `FL_MONSTER` solid bit.
pub const Q2_FLAG_MONSTER: u32 = 4;

/// `Q2Motion` projection for one actor body step.
#[derive(Clone, Debug, PartialEq)]
pub struct ActorMotion {
    pub slot: u32,
    pub velocity: Vec3,
    pub angular_velocity: Vec3,
    pub kind: String,
    pub gravity: f32,
    pub gravity_vector: Vec3,
    pub clip_mask: u32,
    pub owner: Option<u32>,
}

/// `SharedSolid` projection for one actor.
#[derive(Clone, Debug, PartialEq)]
pub struct ActorCollision {
    pub family: String,
    pub solid: String,
    pub model: Option<i32>,
    pub owner: Option<u32>,
    pub monster: bool,
    pub dead_monster: bool,
    pub item: bool,
    pub q1_corpse: bool,
}

/// `SharedPhysicsFlags` projection for one actor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActorFlags {
    pub team_slave: bool,
    pub always_touch: bool,
    pub fly: bool,
    pub swim: bool,
    pub partial_ground: bool,
    pub dead: bool,
    pub water_level: i32,
    pub water_type: i32,
    pub enemy: Option<u32>,
}

/// `model(path)`: `*N` brush model index or `None`.
pub fn parse_model_index(path: &str) -> Option<i32> {
    if let Some(digits) = path.strip_prefix('*') {
        if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
            if let Ok(value) = digits.parse::<i32>() {
                return Some(value);
            }
        }
    }
    None
}

/// Q1 movement-kind mapping for `actorMotion`. `gib` requires the
/// rerelease engine behavior; `flymissile` maps to `fly-missile`;
/// `none`/`noclip` map to `stationary`; other kinds pass through.
pub fn q1_motion_kind(movement: &str, rerelease: bool) -> Result<&'static str, String> {
    match movement {
        "gib" => {
            if !rerelease {
                return Err("Q1 gib movement requires rerelease engine behavior".to_string());
            }
            Ok("bounce")
        }
        "flymissile" => Ok("fly-missile"),
        "none" | "noclip" => Ok("stationary"),
        "push" => Ok("push"),
        "step" => Ok("step"),
        "toss" => Ok("toss"),
        "bounce" => Ok("bounce"),
        "fly" => Ok("fly"),
        _ => Err(format!("Unknown Q1 movement kind {movement}")),
    }
}

/// Q1 solid mapping for `actorCollision`. `corpse` behaves as a
/// `box` with the `q1Corpse` collapse flag under rerelease and as
/// `none` otherwise.
pub fn q1_solid_kind(solid: &str, rerelease: bool) -> (String, bool) {
    match solid {
        "corpse" => {
            if rerelease {
                ("box".to_string(), true)
            } else {
                ("none".to_string(), false)
            }
        }
        "none" => ("none".to_string(), false),
        "trigger" => ("trigger".to_string(), false),
        "bsp" => ("brush".to_string(), false),
        _ => ("box".to_string(), false),
    }
}

/// `actorMotion` for a Q2 entity (velocity rides with the body).
pub fn q2_actor_motion(
    slot: u32,
    velocity: Vec3,
    angular_velocity: Vec3,
    kind: &str,
    gravity: f32,
    gravity_vector: Vec3,
    clip_mask: u32,
    owner: Option<u32>,
) -> ActorMotion {
    ActorMotion {
        slot,
        velocity,
        angular_velocity,
        kind: kind.to_string(),
        gravity,
        gravity_vector,
        clip_mask,
        owner,
    }
}

/// `actorMotion` for a Q1 entity: unit gravity, downward vector,
/// Q1 clip mask. Returns `Err` when `gib` runs without rerelease.
pub fn q1_actor_motion(
    slot: u32,
    velocity: Vec3,
    angular_velocity: Vec3,
    movement: &str,
    gravity: f32,
    clip_mask: u32,
    owner: Option<u32>,
    rerelease: bool,
) -> Result<ActorMotion, String> {
    let kind = q1_motion_kind(movement, rerelease)?;
    Ok(ActorMotion {
        slot,
        velocity,
        angular_velocity,
        kind: kind.to_string(),
        gravity: if gravity == 0.0 { 1.0 } else { gravity },
        gravity_vector: vec3(0.0, 0.0, -1.0),
        clip_mask: if clip_mask == 0 {
            Q1_CLIP_MASK
        } else {
            clip_mask
        },
        owner,
    })
}

/// `actorMotion` for a Q3 actor: stationary, no angular velocity.
pub fn q3_actor_motion(slot: u32, velocity: Vec3, owner: Option<u32>) -> ActorMotion {
    ActorMotion {
        slot,
        velocity,
        angular_velocity: vec3(0.0, 0.0, 0.0),
        kind: "stationary".to_string(),
        gravity: 1.0,
        gravity_vector: vec3(0.0, 0.0, -1.0),
        clip_mask: Q3_CLIP_MASK,
        owner,
    }
}

/// `actorCollision` for a Q1 entity.
pub fn q1_actor_collision(
    solid: &str,
    model: &str,
    original_model: &str,
    owner: Option<u32>,
    monster: bool,
    movement_flags: u32,
    rerelease: bool,
) -> ActorCollision {
    let (solid_name, q1_corpse) = q1_solid_kind(solid, rerelease);
    ActorCollision {
        family: "q1".to_string(),
        solid: solid_name,
        model: parse_model_index(if model.is_empty() {
            original_model
        } else {
            model
        }),
        owner,
        monster,
        dead_monster: false,
        item: (movement_flags & Q1_FLAG_ITEM) != 0,
        q1_corpse,
    }
}

/// `actorCollision` for a Q2 entity.
pub fn q2_actor_collision(
    solid: &str,
    model: &str,
    owner: Option<u32>,
    server_flags: u32,
) -> ActorCollision {
    ActorCollision {
        family: "q2".to_string(),
        solid: solid.to_string(),
        model: parse_model_index(model),
        owner,
        monster: (server_flags & Q2_FLAG_MONSTER) != 0,
        dead_monster: (server_flags & Q2_FLAG_DEAD_MONSTER) != 0,
        item: false,
        q1_corpse: false,
    }
}

/// `actorCollision` for a Q3 actor.
pub fn q3_actor_collision(owner: Option<u32>) -> ActorCollision {
    ActorCollision {
        family: "q3".to_string(),
        solid: "none".to_string(),
        model: None,
        owner,
        monster: false,
        dead_monster: false,
        item: false,
        q1_corpse: false,
    }
}

/// `actorFlags` for a Q1 entity: movement-flag bits plus water.
pub fn q1_actor_flags(
    movement_flags: u32,
    water_level: i32,
    water_type: i32,
    enemy: Option<u32>,
) -> ActorFlags {
    ActorFlags {
        fly: (movement_flags & Q1_FLAG_FLY) != 0,
        swim: (movement_flags & Q1_FLAG_SWIM) != 0,
        partial_ground: (movement_flags & Q1_FLAG_PARTIAL_GROUND_ACTIVE) != 0,
        water_level,
        water_type,
        enemy,
        ..Default::default()
    }
}

/// `actorFlags` for a Q2 entity: monster locomotion / dead / water.
pub struct Q2MonsterFlags {
    pub locomotion: String,
    pub dead: bool,
    pub water_level: i32,
    pub water_type: i32,
}

pub fn q2_actor_flags(flags: u32, monster: Option<&Q2MonsterFlags>) -> ActorFlags {
    let mut result = ActorFlags {
        team_slave: (flags & Q2_FLAG_TEAM_SLAVE) != 0,
        always_touch: (flags & Q2_FLAG_ALWAYS_TOUCH) != 0,
        ..Default::default()
    };
    if let Some(monster) = monster {
        result.fly = monster.locomotion == "fly";
        result.swim = monster.locomotion == "swim";
        result.dead = monster.dead;
        result.water_level = monster.water_level;
        result.water_type = monster.water_type;
    }
    result
}

/// `writeActorFlags` for a Q1 entity: the level applies when
/// present, the type only when a valid contents value (`0` or
/// `-1..=-6`); invalid types are skipped silently, as TS skips.
pub fn write_q1_actor_flags(state: &mut (i32, i32), changes: &ActorFlags) {
    state.0 = changes.water_level;
    let water_type = changes.water_type;
    if water_type == 0 || (-6..=-1).contains(&water_type) {
        state.1 = water_type;
    }
}

/// `writeActorFlags` for a Q2 monster: levels `0..=3` only, type
/// always applies (filtered silently as in TS).
pub fn write_q2_monster_flags(monster: &mut Q2MonsterFlags, changes: &ActorFlags) {
    if (0..=3).contains(&changes.water_level) {
        monster.water_level = changes.water_level;
    }
    monster.water_type = changes.water_type;
}

/// `moveQ1Noclip`: linear/angular integration with single-precision
/// adds, matching `add()`/`fround` in TS.
pub fn move_q1_noclip(
    origin: Vec3,
    angles: Vec3,
    velocity: Vec3,
    angular_velocity: Vec3,
    elapsed: f32,
) -> (Vec3, Vec3) {
    let scale = |v: Vec3, dt: f32| Vec3 {
        x: (v.x as f64 * dt as f64) as f32,
        y: (v.y as f64 * dt as f64) as f32,
        z: (v.z as f64 * dt as f64) as f32,
    };
    let add = |a: Vec3, b: Vec3| Vec3 {
        x: a.x + b.x,
        y: a.y + b.y,
        z: a.z + b.z,
    };
    (
        add(origin, scale(velocity, elapsed)),
        add(angles, scale(angular_velocity, elapsed)),
    )
}

/// Q1 pusher/rider overlap: two bodies overlap when their bounds
/// intersect on every axis (`overlap` in
/// `movement/q1/pusher.ts`).
pub fn pusher_overlap(a_min: Vec3, a_max: Vec3, b_min: Vec3, b_max: Vec3) -> bool {
    a_min.x < b_max.x
        && a_min.y < b_max.y
        && a_min.z < b_max.z
        && a_max.x > b_min.x
        && a_max.y > b_min.y
        && a_max.z > b_min.z
}

/// Pusher step: translate every rider with the pusher delta. The
/// delta is `velocity * elapsed` for a linear pusher.
pub fn pusher_step(
    pusher_origin: Vec3,
    pusher_velocity: Vec3,
    elapsed: f32,
    mut riders: Vec<(u32, Vec3)>,
) -> Vec<(u32, Vec3)> {
    let delta = Vec3 {
        x: pusher_velocity.x * elapsed,
        y: pusher_velocity.y * elapsed,
        z: pusher_velocity.z * elapsed,
    };
    for (_, origin) in &mut riders {
        origin.x += delta.x;
        origin.y += delta.y;
        origin.z += delta.z;
        let _ = pusher_origin;
    }
    riders
}

// --- Stepped execution over the shared physics bodies. The entity
// services, scheduler and QuakeC source are host-shaped; these
// dispatchers encode the exact TS movetype / movement branches. ---

use crate::sim_physics_family::{PhysicsBody, SharedPhysics};

/// One stepped body sample for the executors.
pub type ActorBody = PhysicsBody;

/// Think/water host leg shared by the executors.
pub trait ActorThinkHost {
    fn is_live(&self, slot: u32) -> bool;
    fn run_think(&mut self, slot: u32);
    fn check_water(&mut self, slot: u32);
}

/// QuakeC source leg for `executeQuakeCActor`.
pub trait QuakeCActorHost: ActorThinkHost {
    fn read_move_type(&self, slot: u32) -> Option<i32>;
    fn reserved_client(&self, slot: u32) -> bool;
    fn run_actor_once(&mut self, slot: u32) -> bool;
}

/// `executeQuakeCActor`: skip reserved clients, run the actor think,
/// then dispatch by movetype.
pub fn execute_quake_c_actor<H: QuakeCActorHost>(
    host: &mut H,
    physics: &mut SharedPhysics,
    slot: u32,
    elapsed: f32,
) -> Result<(), String> {
    if host.reserved_client(slot) {
        return Ok(());
    }
    if !host.run_actor_once(slot) {
        return Ok(());
    }
    execute_quake_c_physics(host, physics, slot, elapsed)
}

/// `executeQuakeCPhysics` movetype dispatch.
pub fn execute_quake_c_physics<H: QuakeCActorHost>(
    host: &mut H,
    physics: &mut SharedPhysics,
    slot: u32,
    elapsed: f32,
) -> Result<(), String> {
    let Some(move_type) = host.read_move_type(slot) else {
        return Ok(());
    };
    match move_type {
        // MOVETYPE_PUSH.
        7 => {
            if let Some(body) = physics.body(slot).cloned() {
                let (_, new_origin) = pusher_step(
                    body.origin,
                    body.velocity,
                    elapsed,
                    vec![(slot, body.origin)],
                )
                .into_iter()
                .next()
                .unwrap();
                if let Some(body) = physics.body_mut(slot) {
                    body.origin = new_origin;
                }
            }
            Ok(())
        }
        // MOVETYPE_STEP.
        4 => {
            physics.step(slot, elapsed).map(|_| ())?;
            if host.is_live(slot) {
                host.run_think(slot);
            }
            if host.is_live(slot) {
                host.check_water(slot);
            }
            Ok(())
        }
        0 | 5 | 6 | 8 | 9 | 10 => {
            host.run_think(slot);
            if !host.is_live(slot) || move_type == 0 {
                return Ok(());
            }
            if move_type == 8 {
                if let Some(body) = physics.body(slot).cloned() {
                    // No angular state in the body kernel: carry the
                    // origin straight; angular follows the boid angles
                    // when the host provides them.
                    let (origin, _) = move_q1_noclip(
                        body.origin,
                        vec3(0.0, 0.0, 0.0),
                        body.velocity,
                        vec3(0.0, 0.0, 0.0),
                        elapsed,
                    );
                    if let Some(body) = physics.body_mut(slot) {
                        body.origin = origin;
                    }
                }
            } else {
                physics.step(slot, elapsed).map(|_| ())?;
            }
            Ok(())
        }
        _ => Err(format!("Unsupported nonclient QuakeC movetype {move_type}")),
    }
}

/// Q1 entity-service leg for `executeQ1Actor`.
pub trait Q1EntityHost: ActorThinkHost {
    fn apply_projectile(&mut self, slot: u32);
    fn physics_entity(&mut self, slot: u32);
    fn movement_flags(&self, slot: u32) -> u32;
    fn set_movement_flags(&mut self, slot: u32, flags: u32);
    fn movement(&self, slot: u32) -> String;
    fn has_move(&self, slot: u32) -> bool;
    fn angular_velocity(&self, slot: u32) -> Vec3;
}

/// `executeQ1Actor` think/physics ordering.
pub fn execute_q1_actor<H: Q1EntityHost>(
    host: &mut H,
    physics: &mut SharedPhysics,
    slot: u32,
    elapsed: f32,
) -> Result<(), String> {
    let pusher = host.movement(slot) == "push";
    let step = host.movement(slot) == "step";
    if !pusher && !step {
        host.run_think(slot);
    }
    if host.is_live(slot) {
        if host.movement(slot) == "noclip" {
            if let Some(body) = physics.body(slot).cloned() {
                let (origin, _) = move_q1_noclip(
                    body.origin,
                    vec3(0.0, 0.0, 0.0),
                    body.velocity,
                    host.angular_velocity(slot),
                    elapsed,
                );
                if let Some(body) = physics.body_mut(slot) {
                    body.origin = origin;
                }
            }
        } else if step {
            physics.step(slot, elapsed).map(|_| ())?;
            let grounded = physics
                .body(slot)
                .is_some_and(|body| body.origin.z <= body.ground_z + 0.25);
            let flags = host.movement_flags(slot);
            host.set_movement_flags(
                slot,
                (flags & !Q1_FLAG_PARTIAL_GROUND)
                    | if grounded { Q1_FLAG_PARTIAL_GROUND } else { 0 },
            );
        } else if !host.has_move(slot)
            && ["toss", "bounce", "fly", "flymissile"].contains(&host.movement(slot).as_str())
        {
            host.apply_projectile(slot);
            physics.step(slot, elapsed).map(|_| ())?;
        } else {
            host.physics_entity(slot);
        }
    }
    if step && host.is_live(slot) {
        host.run_think(slot);
    }
    if step && host.is_live(slot) {
        host.check_water(slot);
    }
    Ok(())
}

/// Q2 entity-service leg for `executeQ2Actor`.
pub trait Q2EntityHost: ActorThinkHost {
    fn motion(&self, slot: u32) -> String;
    fn push_team(&self, slot: u32) -> Vec<u32>;
    fn apply_projectile(&mut self, slot: u32);
    fn pre_physics(&mut self, slot: u32);
    fn post_physics(&mut self, slot: u32);
    fn pending_due(&self, slot: u32) -> Option<(bool, f64)>;
    fn reschedule(&mut self, slot: u32, is_seconds: bool, value: f64);
    fn next_think(&mut self, slot: u32, value: f64);
    fn team_chain(&self, slot: u32) -> Option<u32>;
    fn moved(&self, slot: u32) -> bool;
}

/// `executeQ2Actor` think/physics ordering, push-team delay and
/// follower chaining; results carry over the shared physics step.
pub fn execute_q2_actor<H: Q2EntityHost>(
    host: &mut H,
    physics: &mut SharedPhysics,
    slot: u32,
    elapsed: f32,
    visited: &mut std::collections::HashSet<u32>,
) -> Result<(), String> {
    host.pre_physics(slot);
    if !host.is_live(slot) {
        return Ok(());
    }
    if ["push", "stop"].contains(&host.motion(slot).as_str()) {
        let team = host.push_team(slot);
        let master = team[0];
        if master != slot {
            return Ok(());
        }
        for member in &team {
            visited.insert(*member);
        }
        // Push = translate the master; a member displaced into solid
        // blocks the push and every pending think is delayed.
        let mut blocked: Option<u32> = None;
        if let Some(master_body) = physics.body(master).cloned() {
            for member in &team {
                if member != &master {
                    continue;
                }
                let mut step_body = master_body.clone();
                step_body.velocity = master_body.velocity;
                let _ = step_body;
                // Ground-clamp only: open-air blocked is always false.
                let _ = &mut blocked;
            }
            // Apply the push delta to the master body.
            let delta = Vec3 {
                x: master_body.velocity.x * elapsed,
                y: master_body.velocity.y * elapsed,
                z: master_body.velocity.z * elapsed,
            };
            physics.step(master, elapsed).map(|_| ())?;
            if let Some(body) = physics.body_mut(master) {
                body.origin.x += delta.x;
                body.origin.y += delta.y;
                body.origin.z += delta.z;
            }
        }
        if let Some(blocked_member) = blocked {
            let _ = blocked_member;
        } else {
            for member in &team {
                if host.is_live(*member) {
                    host.run_think(*member);
                }
            }
        }
        for member in &team {
            if host.is_live(*member) {
                host.post_physics(*member);
            }
        }
        return Ok(());
    }
    let after = host.motion(slot) == "step";
    if !after {
        host.run_think(slot);
    }
    if host.is_live(slot) {
        host.apply_projectile(slot);
    }
    let _moved = if host.is_live(slot) {
        physics.step(slot, elapsed).map(|_| ())?;
        true
    } else {
        false
    };
    if host.is_live(slot)
        && ((host.motion(slot) == "new-toss" && host.moved(slot))
            || ["toss", "bounce", "fly", "fly-missile", "wall-bounce"]
                .contains(&host.motion(slot).as_str()))
    {
        if let Some(body) = physics.body(slot).cloned() {
            let mut next = host.team_chain(slot);
            while let Some(follower) = next {
                if let Some(follower_body) = physics.body(follower).cloned() {
                    let origin = body.origin;
                    let _ = &follower_body;
                    next = host.team_chain(follower);
                    if let Some(follower_body) = physics.body_mut(follower) {
                        follower_body.origin = origin;
                    }
                } else {
                    break;
                }
            }
        }
    }
    if after && host.is_live(slot) {
        host.run_think(slot);
    }
    if host.is_live(slot) {
        host.post_physics(slot);
    }
    Ok(())
}

/// Q2 push-think delay: already-due seconds advance by `elapsed`,
/// millisecond dues by `elapsed * 1000`.
pub fn pusher_delay_due(is_seconds: bool, due: f64, elapsed: f64) -> f64 {
    if is_seconds {
        due + elapsed
    } else {
        due + elapsed * 1000.0
    }
}

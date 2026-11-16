// SPDX-License-Identifier: GPL-2.0-or-later
//! Session mod ownership (`world/session/mods.ts`,
//! `mod-client-presentation.ts`, `mod-files.ts`).
//!
//! Source adapters own execution; the session owner orders and
//! releases their shared registrations. This file ports the
//! separable ownership kernel: prepared/active bookkeeping,
//! duplicate and identity checks, HUD/camera claim conflicts,
//! checkpoint ownership validation, selection ordering through
//! the `ModSelectionSet` kernel, and the busy/close guards.
//!
//! Host-shaped seams (the TS `ModHostServices` engine/combat/
//! physics surface, QVM guest contexts, and the QVM scene
//! publication) have no Rust counterparts yet and stay behind
//! [`ModRuntime`] / [`PreparedMod`] / [`PresentationBinder`]
//! traits. Presentation frames carry detached source values;
//! module storage remains authoritative.

use crate::resources::{CloseError, ResourceScope, SessionResource};
use quake_contracts::content::{
    create_mount_id, create_mount_identity, create_mount_plan_id, ContentMount, LooseMount,
    MountIdentity, PrefixMountOrder, ResolvedMountPlan,
};
use quake_contracts::execution::{GuestCheckpoint, QvmAbiProfile};
use quake_contracts::identity::{ActorId, ProviderId};
use quake_contracts::math::Vec3;
use quake_contracts::mods::{
    mod_instance_provider, mod_selection_key, same_mod_identity, ModDescription, ModIdentity,
    ModPrivateCheckpoint, ModSelection, ModSessionCheckpoint, ModTravelCheckpoint,
};
use quake_contracts::presentation::PresentationOwner;
use quake_contracts::protocol::Q2ProtocolIdentity;
use quake_contracts::qvm_mod_callbacks::QvmModPresentationDeclaration;
use quake_contracts::session::SimulationPresentation;
use quake_contracts::time::FrameContext;
use quake_foundation::sha256_hex;
use std::collections::HashMap;
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// Client presentation (`mod-client-presentation.ts`)
// ---------------------------------------------------------------------------

/// `hud: "none" | "overlay" | "replace"` in
/// `ModClientPresentationAdmission`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HudClaim {
    None,
    Overlay,
    Replace,
}

/// `ModClientPresentationAdmission` in `mod-client-presentation.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModClientPresentationAdmission {
    pub hud: HudClaim,
    pub view: bool,
}

/// Native mod edition (`"classic" | "rerelease"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeEdition {
    Classic,
    Rerelease,
}

impl NativeEdition {
    pub fn as_str(&self) -> &'static str {
        match self {
            NativeEdition::Classic => "classic",
            NativeEdition::Rerelease => "rerelease",
        }
    }
}

/// `PlayerView` in `app/bootstrap/simulation/types.ts` (staged
/// value subset; optional fields mirror the TS optionals).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerViewValue {
    pub origin: Vec3,
    pub angles: Vec3,
    pub view_height: f32,
    pub kick_angles: Option<Vec3>,
    pub field_of_view: Option<f64>,
    pub client_view_offset_delta: Option<Vec3>,
    pub blend: Option<quake_contracts::math::Vec4>,
    pub damage_blend: Option<quake_contracts::math::Vec4>,
    pub foreign_character_death: bool,
}

/// `NativeModCameraView` in `mod-client-presentation.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModCameraViewValue {
    pub view: PlayerViewValue,
    pub edition: NativeEdition,
    pub movement_origin: Vec3,
    pub render_flags: u32,
    pub position_prediction: bool,
    pub angular_prediction: bool,
    pub weapon_visible: bool,
}

/// `NativeQ2HudFrame` in `ui/hud/q2-native.ts` (value subset).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeQ2HudFrameValue {
    pub protocol: Q2ProtocolIdentity,
    pub stats: Vec<f64>,
    pub configstrings: Vec<(u32, String)>,
    pub layout: String,
    pub inventory: Vec<f64>,
    pub player_number: i32,
    pub server_frame: i64,
    pub time_milliseconds: f64,
    pub frame_time_milliseconds: Option<f64>,
}

/// `mode: "overlay" | "replace-status"` for QVM HUD.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmHudMode {
    Overlay,
    ReplaceStatus,
}

/// `mode: "layout-overlay" | "replace-status"` for native HUD.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeHudMode {
    LayoutOverlay,
    ReplaceStatus,
}

/// `ModClientPresentationFrame` in `mod-client-presentation.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ModClientPresentationFrame {
    Qvm {
        mode: QvmHudMode,
        view: (),
    },
    QuakeC {
        hud: Option<(f64, f64)>,
        view: Option<PlayerViewValue>,
    },
    Native {
        hud: Option<(NativeHudMode, NativeQ2HudFrameValue)>,
        view: Option<NativeModCameraViewValue>,
    },
}

/// `ModClientPresentationSource` in `mod-client-presentation.ts`:
/// the detached frame source owned by one mod's storage.
pub trait ModClientPresentationSource {
    fn generation(&self) -> u64;
    fn frame(&self, actor: &ActorId) -> Option<ModClientPresentationFrame>;
    fn assert_current(&self) -> Result<(), String>;
}

/// `ActiveModClientPresentation` in `mod-client-presentation.ts`.
pub struct ActiveModClientPresentation {
    pub owner: PresentationOwner,
    pub identity: ModIdentity,
    pub source: Box<dyn ModClientPresentationSource>,
}

// ---------------------------------------------------------------------------
// User files (`mod-files.ts`)
// ---------------------------------------------------------------------------

fn selection_key(selection: &ModSelection) -> Result<String, String> {
    mod_selection_key(selection)
}

fn join_encoded(root: &PathBuf, selection: &ModSelection) -> PathBuf {
    let mut path = root.clone();
    path.push(".mods");
    path.push(quake_contracts::mods::encode_uri_component(
        &selection.product,
    ));
    path.push(quake_contracts::mods::encode_uri_component(&selection.id));
    path
}

/// `UserFileStore` root: one explicitly scoped user-data
/// directory, no package or installed-content root inferred.
/// `core/files/writable.ts` carries the file-descriptor state;
/// this port carries the root and the per-selection table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserFileStore {
    pub root: PathBuf,
}

/// `ModUserFiles` in `mod-files.ts`: component storage follows
/// its selection across destination worlds and executable updates.
#[derive(Clone, Debug)]
pub struct ModUserFiles {
    root: PathBuf,
    stores: HashMap<String, PathBuf>,
}

impl ModUserFiles {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            stores: HashMap::new(),
        }
    }

    /// `for(selection)`: stable per-selection store root.
    pub fn for_selection(&mut self, selection: &ModSelection) -> Result<UserFileStore, String> {
        let key = selection_key(selection)?;
        if let Some(root) = self.stores.get(&key) {
            return Ok(UserFileStore { root: root.clone() });
        }
        let root = join_encoded(&self.root, selection);
        self.stores.insert(key, root.clone());
        Ok(UserFileStore { root })
    }

    pub fn root(&self) -> &PathBuf {
        &self.root
    }

    pub fn store_count(&self) -> usize {
        self.stores.len()
    }
}

/// Loose-mount plan for one mod's user store (`borrowModFileMounts`
/// plan half, without `MountedContent` ownership).
#[derive(Clone, Debug, PartialEq)]
pub struct ModFileMountPlan {
    pub mount: LooseMount,
    pub plan_id: String,
    pub mounts: Vec<ContentMount>,
    pub default_order: Vec<String>,
    pub prefix_orders: Vec<PrefixMountOrder>,
}

/// `borrowModFileMounts` in `mod-files.ts`: the user store
/// becomes a second loose mount whose identity and plan are
/// sha256-derived from the selection key (and the installed
/// plan, when borrowing is over installed content). With
/// `installed == None` the plan is exactly the loose mount; with
/// `installed == Some` the mount fronts the installed mounts and
/// orders, matching `MountedContent::borrowWithLooseMount`.
pub fn borrow_mod_file_mounts(
    selection: &ModSelection,
    content: &str,
    installed: Option<&ResolvedMountPlan>,
    store: &UserFileStore,
) -> ModFileMountPlan {
    let key = mod_selection_key(selection).unwrap_or_else(|_| "invalid".to_string());
    let identity_hex = sha256_hex(key.as_bytes());
    let mount = LooseMount {
        identity: create_mount_identity(&create_mount_id("mod-user", &identity_hex), content, 0),
        root_path: store.root.to_string_lossy().into_owned(),
    };
    let plan_material = format!(
        "{key}\0{}",
        installed.map(|plan| plan.id.as_str()).unwrap_or("")
    );
    let plan_id = create_mount_plan_id("mod-files", &sha256_hex(plan_material.as_bytes()));
    let mount_id = mount.identity.id.clone();
    match installed {
        None => ModFileMountPlan {
            mounts: vec![ContentMount::Loose(mount.clone())],
            default_order: vec![mount_id],
            prefix_orders: Vec::new(),
            mount,
            plan_id,
        },
        Some(plan) => ModFileMountPlan {
            mounts: {
                let mut mounts = vec![ContentMount::Loose(mount.clone())];
                mounts.extend(plan.mounts.clone());
                mounts
            },
            default_order: {
                let mut order = vec![mount_id.clone()];
                order.extend(plan.default_order.clone());
                order
            },
            prefix_orders: plan
                .prefix_orders
                .clone()
                .into_iter()
                .map(|mut order| {
                    order.mounts.insert(0, mount_id.clone());
                    order
                })
                .collect(),
            mount,
            plan_id,
        },
    }
}

// ---------------------------------------------------------------------------
// QVM presentation source (host seam, `mod-presentations.ts`)
// ---------------------------------------------------------------------------

/// `ModQvmPresentationSource` in `mod-presentations.ts`: the
/// ownership-relevant surface. Guest context/scene publication
/// (`context`/`scene`/`files`/`clientCommand`) is host-shaped
/// guest execution and stays with the QVM layer.
pub trait QvmPresentationSource {
    fn module(&self) -> &str;
    fn abi_profile(&self) -> QvmAbiProfile;
    fn generation(&self) -> u64;
    fn bindings(&self) -> Vec<(ActorId, i32, bool)>;
    fn actor(&self, slot: i32) -> Option<ActorId>;
    fn live(&self, actor: &ActorId) -> bool;
    fn assert_current(&self) -> Result<(), String>;
}

/// `ActiveModPresentation` in `mod-presentations.ts`.
pub struct ActiveModPresentation {
    pub owner: PresentationOwner,
    pub identity: ModIdentity,
    pub artifact: String,
    pub source_module: String,
    pub declaration: QvmModPresentationDeclaration,
    pub source: Box<dyn QvmPresentationSource>,
}

/// `PreparedMod.presentation` in `mods.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedQvmPresentation {
    pub artifact: String,
    pub source: String,
    pub declaration: QvmModPresentationDeclaration,
}

// ---------------------------------------------------------------------------
// Mod runtime / prepared traits + registration ordering (`mods.ts`)
// ---------------------------------------------------------------------------

/// Which checkpoint family retains executable state through
/// provider records (`"guest" | "provider"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleCheckpointKind {
    Guest,
    Provider,
}

/// Travel retention (`"restart" | "retain"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TravelKind {
    Restart,
    Retain,
}

/// Registration ordering token (`ModRegistrations` in `mods.ts`):
/// the owning instance provider and its session-order index.
/// Operation dispatch itself runs through the operation tables
/// the runtime registers into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModRegistrations {
    pub instance: ProviderId,
    pub order: i64,
}

/// One mod's live runtime (`ModRuntime` in `mods.ts`, sync port).
/// The TS `ModRuntime` promise surface collapses to synchronous
/// calls; the host owns the adapter threads.
pub trait ModRuntime: SessionResource {
    fn client_presentation(&self) -> Option<&dyn ModClientPresentationSource>;
    fn qvm_presentation(&self) -> Option<&dyn QvmPresentationSource>;
    fn activate(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn register(&mut self, _registrations: &ModRegistrations) -> Result<(), String> {
        Ok(())
    }
    fn advance(&mut self, _frame: &FrameContext) -> Result<(), String> {
        Ok(())
    }
    fn presentations(&self) -> Vec<SimulationPresentation> {
        Vec::new()
    }
    fn appearance_overrides(&self) -> Vec<(ActorId, Vec<SimulationPresentation>)> {
        Vec::new()
    }
    fn checkpoint(&mut self) -> Result<ModPrivateCheckpoint, String>;
    fn restore(&mut self, state: ModPrivateCheckpoint) -> Result<(), String>;
}

/// `ModInitialization` in `mods.ts` (sync subset): the instance
/// provider, the restoring flag, the per-mod resource scope, and the
/// concrete in-crate host services (`ModHostServices` in `mods.ts`,
/// exposed by [`crate::mods_host`]). `nextFrame` host wiring lives
/// with the adapter.
pub struct ModInitialization<'a> {
    pub restoring: bool,
    pub instance: ProviderId,
    pub scope: &'a mut ResourceScope,
    pub services: Option<crate::mods_host::ModHostServices<'a>>,
}

/// One prepared component (`PreparedMod` in `mods.ts`).
pub trait PreparedMod {
    fn client_presentation(&self) -> Option<ModClientPresentationAdmission>;
    fn description(&self) -> &ModDescription;
    fn identity(&self) -> &ModIdentity;
    fn presentation(&self) -> Option<PreparedQvmPresentation>;
    fn module_checkpoint(&self) -> Option<ModuleCheckpointKind>;
    fn travel(&self) -> Option<TravelKind>;
    fn validate_state(&self, state: &ModPrivateCheckpoint) -> Result<(), String>;
    fn initialize(
        &mut self,
        context: &mut ModInitialization,
    ) -> Result<Box<dyn ModRuntime>, String>;
}

/// Presentation ownership binder (`SessionModsOptions.presentation` in
/// `mods.ts`: `bindOwner`/`finishOwnerRestore`/`refreshOwner`).
pub trait PresentationBinder {
    fn bind_owner(
        &mut self,
        provider: &ProviderId,
        content: &str,
        restoring: bool,
    ) -> Result<PresentationOwner, String>;
    fn finish_owner_restore(&mut self) {}
    fn refresh_owner(&mut self, _owner: &PresentationOwner, _content: &str) {}
}

/// Owned handle for one active client-presentation source
/// (`ActiveModClientPresentation` session half): the owner,
/// identity, and detached generation. Live frame reads go
/// through the runtime's source while the mod is active.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientPresentationHandle {
    pub owner: PresentationOwner,
    pub identity: ModIdentity,
    pub generation: u64,
}

/// Owned handle for one active QVM presentation
/// (`ActiveModPresentation` session half).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmPresentationHandle {
    pub owner: PresentationOwner,
    pub identity: ModIdentity,
    pub artifact: String,
    pub source_module: String,
    pub declaration: QvmModPresentationDeclaration,
    pub generation: u64,
}

/// `SessionModsOptions` in `mods.ts` (sync port): `require_owner`
/// marks the `services.engine` requirement (presentation
/// ownership), `binder` is the `SessionModsOptions.presentation`
/// seam, and `services` carries the concrete in-crate host
/// (`ModHostServices`) that prepared mods initialize against.
pub struct SessionModsOptions<'a> {
    pub prepared: Vec<Box<dyn PreparedMod>>,
    pub enabled: Vec<ModSelection>,
    pub require_owner: bool,
    pub binder: Option<Box<dyn PresentationBinder>>,
    pub services: Option<crate::mods_host::ModHostServices<'a>>,
}

fn same_module(
    left: &quake_contracts::mods::ModuleIdentity,
    right: &quake_contracts::mods::ModuleIdentity,
) -> bool {
    left.id == right.id
        && left.artifact_path == right.artifact_path
        && left.digest == right.digest
        && left.revision == right.revision
}

fn guest_module(guest: &GuestCheckpoint) -> &str {
    match guest {
        GuestCheckpoint::QuakeC(checkpoint) => &checkpoint.base.module,
        GuestCheckpoint::Qvm(checkpoint) => &checkpoint.base.module,
        GuestCheckpoint::NativeGuest(checkpoint) => &checkpoint.base.module,
        GuestCheckpoint::TypeScript(checkpoint) => &checkpoint.base.module,
    }
}

fn close_scopes(scopes: &mut Vec<ResourceScope>) -> Result<(), String> {
    let mut errors: Vec<String> = Vec::new();
    while let Some(mut scope) = scopes.pop() {
        if let Err(error) = scope.close() {
            match error {
                CloseError { errors: inner, .. } => errors.extend(inner),
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!("Mod cleanup failed: {}", errors.join("; ")))
    }
}

struct PreparedEntry {
    prepared: Box<dyn PreparedMod>,
    identity: ModIdentity,
}

impl PreparedEntry {
    fn description_key(&self) -> Result<String, String> {
        mod_selection_key(&self.prepared.description().selection)
    }
}

struct ActiveMod {
    identity: ModIdentity,
    client_claim: Option<ModClientPresentationAdmission>,
    qvm: Option<PreparedQvmPresentation>,
    presentation_owner: Option<PresentationOwner>,
    resources: ResourceScope,
    runtime: Box<dyn ModRuntime>,
}

/// `SessionMods` in `mods.ts`: source adapters own execution;
/// this owner orders and releases their shared registrations.
/// Synchronous port: TS promise/exclusive surfaces collapse to
/// direct calls behind the `busy` guard. The concrete in-crate host
/// (`ModHostServices`) is retained and handed to each prepared mod
/// through [`ModInitialization::services`] during `apply`.
pub struct SessionMods<'a> {
    prepared: HashMap<String, PreparedEntry>,
    active: Vec<ActiveMod>,
    closed: bool,
    busy: bool,
    next_order: i64,
    require_owner: bool,
    binder: Option<Box<dyn PresentationBinder>>,
    services: Option<crate::mods_host::ModHostServices<'a>>,
}

impl<'a> SessionMods<'a> {
    /// `new SessionMods(options)`: prepared table construction.
    pub fn new(options: SessionModsOptions<'a>) -> Result<Self, String> {
        let mut prepared: HashMap<String, PreparedEntry> = HashMap::new();
        for entry in options.prepared {
            let key = mod_selection_key(&entry.description().selection)?;
            let identity = entry.identity().clone();
            if prepared.contains_key(&key) {
                return Err(format!("Duplicate prepared mod: {key}"));
            }
            if key != mod_selection_key(&identity.selection)?
                || identity.source_provider != entry.description().source.provider
                || identity.source_content != entry.description().source.content
            {
                return Err(format!(
                    "Prepared mod identity differs from its declaration: {key}"
                ));
            }
            prepared.insert(
                key,
                PreparedEntry {
                    prepared: entry,
                    identity,
                },
            );
        }
        if let Some(services) = &options.services {
            services.validate()?;
        }
        Ok(Self {
            prepared,
            active: Vec::new(),
            closed: false,
            busy: false,
            next_order: 0,
            require_owner: options.require_owner,
            binder: options.binder,
            services: options.services,
        })
    }

    /// The retained concrete host services (`SessionModsOptions.services`).
    pub fn services(&self) -> Option<crate::mods_host::ModHostServices<'a>> {
        self.services
    }

    /// `SessionMods.open(options, saved?, travel?)`.
    pub fn open(
        mut options: SessionModsOptions<'a>,
        saved: Option<ModSessionCheckpoint>,
        travel: Option<ModTravelCheckpoint>,
    ) -> Result<Self, String> {
        if saved.is_some() && travel.is_some() {
            return Err(
                "Mod save restoration and world travel are distinct lifecycle operations"
                    .to_string(),
            );
        }
        let enabled = options.enabled.clone();
        let mut owner = Self::new(options)?;
        match owner.exclusive(|this| this.apply(&enabled, saved, travel)) {
            Ok(()) => {
                if let Some(binder) = owner.binder.as_mut() {
                    binder.finish_owner_restore();
                }
                Ok(owner)
            }
            Err(error) => {
                let cleanup = owner.close();
                match cleanup {
                    Ok(()) => Err(error),
                    Err(cleanup) => Err(format!(
                        "Mod initialization and cleanup failed: {error}; {cleanup}"
                    )),
                }
            }
        }
    }

    /// `enabled()`.
    pub fn enabled(&self) -> Vec<ModSelection> {
        self.active
            .iter()
            .map(|entry| entry.identity.selection.clone())
            .collect()
    }

    /// `owns(provider)`.
    pub fn owns(&self, provider: &ProviderId) -> bool {
        self.active.iter().any(|entry| {
            mod_instance_provider(&entry.identity.selection)
                .map(|instance| &instance == provider)
                .unwrap_or(false)
        })
    }

    /// `presentations()`.
    pub fn presentations(&self) -> Result<Vec<SimulationPresentation>, String> {
        self.assert_open()?;
        let mut out = Vec::new();
        for entry in &self.active {
            out.extend(entry.runtime.presentations());
        }
        Ok(out)
    }

    /// `appearanceOverrides()`: later enabled mods take
    /// precedence per actor; view weapons cannot be replaced.
    pub fn appearance_overrides(
        &self,
    ) -> Result<HashMap<ActorId, Vec<SimulationPresentation>>, String> {
        self.assert_open()?;
        let mut appearances: HashMap<ActorId, Vec<SimulationPresentation>> = HashMap::new();
        for entry in &self.active {
            for (actor, group) in entry.runtime.appearance_overrides() {
                appearances.insert(actor, group);
            }
        }
        Ok(appearances)
    }

    /// `advance(frame)`: the per-frame execution loop over the
    /// active runtimes in selection order. The session driver
    /// (`EngineSession::step_with_mods` in `crate::session`) calls
    /// this at frame-exit over the completed snapshot frame,
    /// mirroring `runtime.ts` `modOwner?.advance(sourceFrame)`.
    pub fn advance(&mut self, frame: &FrameContext) -> Result<(), String> {
        self.assert_open()?;
        if self.busy {
            return Err("Cannot advance mods during a lifecycle operation".to_string());
        }
        self.busy = true;
        let result = (|| {
            for index in 0..self.active.len() {
                self.active[index].runtime.advance(frame)?;
                self.assert_open()?;
            }
            Ok(())
        })();
        self.busy = false;
        result
    }

    /// `checkpoint()`.
    pub fn checkpoint(&mut self) -> Result<ModSessionCheckpoint, String> {
        self.exclusive(|this| this.capture())
    }

    /// `clientPresentationSources()`.
    pub fn client_presentation_sources(&self) -> Result<Vec<ClientPresentationHandle>, String> {
        self.assert_open()?;
        if self.busy {
            return Err(
                "Cannot read component client output during a lifecycle operation".to_string(),
            );
        }
        let mut out = Vec::new();
        for entry in &self.active {
            if entry.client_claim.is_none() {
                continue;
            }
            let Some(source) = entry.runtime.client_presentation() else {
                return Err("Declared client presentation has no source owner".to_string());
            };
            let Some(owner) = entry.presentation_owner.clone() else {
                return Err("Declared client presentation has no source owner".to_string());
            };
            out.push(ClientPresentationHandle {
                owner,
                identity: entry.identity.clone(),
                generation: source.generation(),
            });
        }
        Ok(out)
    }

    /// `presentationSources()`.
    pub fn presentation_sources(&self) -> Result<Vec<QvmPresentationHandle>, String> {
        self.assert_open()?;
        if self.busy {
            return Err("Cannot read mod presentation during a lifecycle operation".to_string());
        }
        let mut out = Vec::new();
        for entry in &self.active {
            let Some(prepared) = entry.qvm.clone() else {
                continue;
            };
            let Some(source) = entry.runtime.qvm_presentation() else {
                return Err("Declared QVM presentation has no live source context".to_string());
            };
            let Some(owner) = entry.presentation_owner.clone() else {
                return Err("Component presentation has no active presentation owner".to_string());
            };
            out.push(QvmPresentationHandle {
                owner,
                identity: entry.identity.clone(),
                artifact: prepared.artifact.clone(),
                source_module: prepared.source.clone(),
                declaration: prepared.declaration.clone(),
                generation: source.generation(),
            });
        }
        Ok(out)
    }

    /// `checkpointForTravel()`.
    pub fn checkpoint_for_travel(&mut self) -> Result<ModTravelCheckpoint, String> {
        self.exclusive(|this| {
            let mut mods = Vec::new();
            for entry_index in 0..this.active.len() {
                let index = this.prepared_index(&this.active[entry_index].identity.selection)?;
                let state = if this.prepared[&index].prepared.travel() == Some(TravelKind::Retain) {
                    Some(this.active[entry_index].runtime.checkpoint()?)
                } else {
                    None
                };
                this.assert_open()?;
                if let Some(state) = &state {
                    this.validate_state(&index, state)?;
                }
                mods.push(quake_contracts::mods::ModTravelEntry {
                    identity: this.active[entry_index].identity.clone(),
                    state,
                });
            }
            Ok(ModTravelCheckpoint { version: 1, mods })
        })
    }

    /// `close()`.
    pub fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        let mut active = std::mem::take(&mut self.active);
        let mut errors: Vec<String> = Vec::new();
        for entry in active.iter_mut().rev() {
            if let Err(error) = entry.runtime.close() {
                errors.push(error);
            }
        }
        let mut scopes: Vec<ResourceScope> =
            active.into_iter().map(|entry| entry.resources).collect();
        match close_scopes(&mut scopes) {
            Ok(()) => {}
            Err(error) => errors.push(error),
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!("Mod cleanup failed: {}", errors.join("; ")))
        }
    }

    fn prepared_index(&self, selection: &ModSelection) -> Result<String, String> {
        let key = mod_selection_key(selection)?;
        if self.prepared.contains_key(&key) {
            Ok(key)
        } else {
            Err(format!("Selected mod is not prepared: {key}"))
        }
    }

    fn assert_open(&self) -> Result<(), String> {
        if self.closed {
            Err("Mod session is closed".to_string())
        } else {
            Ok(())
        }
    }

    fn exclusive<T>(
        &mut self,
        operation: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        self.assert_open()?;
        if self.busy {
            return Err("Mod session lifecycle operation is already active".to_string());
        }
        self.busy = true;
        let result = operation(self);
        self.busy = false;
        result
    }

    fn selection_order(&self, enabled: &[ModSelection]) -> Result<Vec<String>, String> {
        let mut descriptions = Vec::new();
        let mut by_key: HashMap<String, ModDescription> = HashMap::new();
        for entry in self.prepared.values() {
            by_key.insert(
                entry.description_key()?,
                entry.prepared.description().clone(),
            );
        }
        let mut all: Vec<&ModDescription> = self
            .prepared
            .values()
            .map(|entry| entry.prepared.description())
            .collect::<Vec<_>>();
        all.sort_by(|a, b| {
            mod_selection_key(&a.selection)
                .unwrap_or_default()
                .cmp(&mod_selection_key(&b.selection).unwrap_or_default())
        });
        for description in all {
            let key = mod_selection_key(&description.selection)?;
            descriptions.push(quake_persistence::mod_selection::ModDescription {
                key: key.clone(),
                selection: key,
                title: description.title.clone(),
                purpose: description.purpose.name().to_string(),
                requires: description
                    .requires
                    .iter()
                    .map(mod_selection_key)
                    .collect::<Result<Vec<_>, _>>()?,
                conflicts: description
                    .conflicts
                    .iter()
                    .map(mod_selection_key)
                    .collect::<Result<Vec<_>, _>>()?,
                availability: match &description.availability {
                    quake_contracts::mods::ModAvailability::Available => {
                        quake_persistence::mod_selection::ModAvailability::Available
                    }
                    quake_contracts::mods::ModAvailability::Unavailable { reason } => {
                        quake_persistence::mod_selection::ModAvailability::Unavailable(
                            reason.clone(),
                        )
                    }
                },
            });
        }
        let initial: Vec<String> = enabled
            .iter()
            .map(mod_selection_key)
            .collect::<Result<Vec<_>, _>>()?;
        let set = quake_persistence::mod_selection::ModSelectionSet::new(descriptions, initial)?;
        Ok(set.enabled())
    }

    fn entries(&self, keys: &[String]) -> Result<Vec<String>, String> {
        keys.iter()
            .map(|key| {
                if self.prepared.contains_key(key) {
                    Ok(key.clone())
                } else {
                    Err(format!("Selected mod is not prepared: {key}"))
                }
            })
            .collect()
    }

    fn validate_state(&self, key: &str, state: &ModPrivateCheckpoint) -> Result<(), String> {
        let entry = self
            .prepared
            .get(key)
            .ok_or_else(|| format!("Selected mod is not prepared: {key}"))?;
        let identity = &entry.identity;
        let expected = if entry.prepared.module_checkpoint() == Some(ModuleCheckpointKind::Provider)
        {
            0
        } else {
            identity.modules.len()
        };
        if state.guests.len() != expected
            || !state
                .guests
                .iter()
                .zip(identity.modules.iter())
                .all(|(guest, module)| {
                    guest_module(guest) == module.id
                        && same_module_for_id(guest_module(guest), module)
                })
        {
            return Err(format!("Mod guest state ownership differs: {key}"));
        }
        if state.providers.len() != identity.providers.len()
            || !state
                .providers
                .iter()
                .zip(identity.providers.iter())
                .all(|(provider, expected)| {
                    provider.provider == expected.provider
                        && provider.schema == expected.schema
                        && provider.version == expected.version
                })
        {
            return Err(format!("Mod provider state ownership differs: {key}"));
        }
        entry.prepared.validate_state(state)
    }

    fn validate_saved(&self, keys: &[String], saved: &ModSessionCheckpoint) -> Result<(), String> {
        if saved.version != 1 || saved.mods.len() != keys.len() {
            return Err("Saved mod selection differs from the enabled mods".to_string());
        }
        for (index, key) in keys.iter().enumerate() {
            let checkpoint = saved
                .mods
                .get(index)
                .ok_or_else(|| "Saved mod selection differs from the enabled mods".to_string())?;
            let entry = self.prepared.get(key).expect("entries validated");
            if !same_mod_identity(&entry.identity, &checkpoint.identity) {
                return Err(format!(
                    "Saved mod order or identity differs: {}",
                    mod_selection_key(&entry.identity.selection).unwrap_or_default()
                ));
            }
            self.validate_state(key, &checkpoint.state)?;
        }
        Ok(())
    }

    fn validate_travel(&self, keys: &[String], travel: &ModTravelCheckpoint) -> Result<(), String> {
        if travel.version != 1 || travel.mods.len() != keys.len() {
            return Err("Travel mod selection differs from the enabled mods".to_string());
        }
        for (index, key) in keys.iter().enumerate() {
            let checkpoint = travel
                .mods
                .get(index)
                .ok_or_else(|| "Travel mod selection differs from the enabled mods".to_string())?;
            let entry = self.prepared.get(key).expect("entries validated");
            if !same_mod_identity(&entry.identity, &checkpoint.identity) {
                return Err(format!(
                    "Travel mod order or identity differs: {}",
                    mod_selection_key(&entry.identity.selection).unwrap_or_default()
                ));
            }
            if (checkpoint.state.is_some()) != (entry.prepared.travel() == Some(TravelKind::Retain))
            {
                return Err("Mod travel state differs from its source lifecycle".to_string());
            }
            if let Some(state) = &checkpoint.state {
                self.validate_state(key, state)?;
            }
        }
        Ok(())
    }

    fn capture(&mut self) -> Result<ModSessionCheckpoint, String> {
        let mut mods = Vec::new();
        for index in 0..self.active.len() {
            let state = self.active[index].runtime.checkpoint()?;
            self.assert_open()?;
            let key = mod_selection_key(&self.active[index].identity.selection)?;
            self.validate_state(&key, &state)?;
            mods.push(quake_contracts::mods::ModCheckpoint {
                identity: self.active[index].identity.clone(),
                state,
            });
        }
        Ok(ModSessionCheckpoint { version: 1, mods })
    }

    fn apply(
        &mut self,
        enabled: &[ModSelection],
        saved: Option<ModSessionCheckpoint>,
        travel: Option<ModTravelCheckpoint>,
    ) -> Result<(), String> {
        let keys = self.selection_order(enabled)?;
        let keys = self.entries(&keys)?;
        let mut hud: Option<String> = None;
        let mut view: Option<String> = None;
        for key in &keys {
            let entry = self.prepared.get(key).expect("entries validated");
            if let Some(claim) = entry.prepared.client_presentation() {
                if claim.hud == HudClaim::Replace {
                    if let Some(previous) = &hud {
                        return Err(format!(
                            "Component HUD replacement conflict: {previous} and {key}"
                        ));
                    }
                    hud = Some(key.clone());
                }
                if claim.view {
                    if let Some(previous) = &view {
                        return Err(format!(
                            "Component camera control conflict: {previous} and {key}"
                        ));
                    }
                    view = Some(key.clone());
                }
            }
        }
        if let Some(saved) = &saved {
            self.validate_saved(&keys, saved)?;
        }
        if let Some(travel) = &travel {
            self.validate_travel(&keys, travel)?;
        }
        let mut opened: Vec<ActiveMod> = Vec::new();
        let mut scopes: Vec<ResourceScope> = Vec::new();
        let outcome: Result<(), String> = (|| {
            for (index, key) in keys.iter().enumerate() {
                let scope_name = format!("mod {key}");
                let mut scope = ResourceScope::new(&scope_name);
                scopes.push(scope);
                let saved_state = saved
                    .as_ref()
                    .and_then(|saved| saved.mods.get(index))
                    .map(|entry| entry.state.clone());
                let travel_state = travel
                    .as_ref()
                    .and_then(|travel| travel.mods.get(index))
                    .and_then(|entry| entry.state.clone());
                let state = saved_state.or(travel_state);
                let instance = mod_instance_provider(&self.prepared[key].identity.selection)?;
                let restoring = state.is_some();
                let mut owner: Option<PresentationOwner> = None;
                if self.require_owner {
                    let Some(binder) = self.binder.as_mut() else {
                        return Err(
                            "Component engine output requires presentation ownership".to_string()
                        );
                    };
                    let content = self.prepared[key].identity.source_content.clone();
                    owner = Some(binder.bind_owner(&instance, &content, restoring)?);
                }
                let client_claim = self.prepared[key].prepared.client_presentation();
                let qvm = self.prepared[key].prepared.presentation();
                let identity = self.prepared[key].identity.clone();
                let mut runtime = {
                    let scope = scopes.last_mut().expect("scope opened");
                    let mut context = ModInitialization {
                        restoring,
                        instance: instance.clone(),
                        scope,
                        services: self.services,
                    };
                    self.assert_open()?;
                    context.scope.assert_open()?;
                    self.prepared
                        .get_mut(key)
                        .expect("entries validated")
                        .prepared
                        .initialize(&mut context)?
                };
                if scopes.last().expect("scope opened").is_closed() {
                    runtime.close()?;
                    return Err("Mod session closed during initialization".to_string());
                }
                if let Some(state) = state {
                    runtime.restore(state)?;
                    self.assert_open()?;
                }
                runtime.activate()?;
                self.assert_open()?;
                let resources = scopes.pop().expect("scope moved into active mod");
                let active = ActiveMod {
                    identity,
                    client_claim,
                    qvm,
                    presentation_owner: owner,
                    resources,
                    runtime,
                };
                opened.push(active);
            }
            for entry in &mut opened {
                let registrations = ModRegistrations {
                    instance: mod_instance_provider(&entry.identity.selection)?,
                    order: self.next_order,
                };
                self.next_order += 1;
                entry.runtime.register(&registrations)?;
                self.assert_open()?;
            }
            Ok(())
        })();
        match outcome {
            Ok(()) => {
                self.active = opened;
                Ok(())
            }
            Err(error) => {
                // `closeScopes(scopes)` in `mods.ts`: every scope the
                // attempt opened — the in-flight one plus the scopes
                // of mods already initialized and restored — closes,
                // with their runtimes, so a failed open/restore
                // attempt leaks nothing.
                let mut cleanup_errors: Vec<String> = Vec::new();
                for entry in opened.iter_mut().rev() {
                    if let Err(runtime_error) = entry.runtime.close() {
                        cleanup_errors.push(runtime_error);
                    }
                }
                let mut cleanup_scopes: Vec<ResourceScope> =
                    opened.into_iter().map(|entry| entry.resources).collect();
                cleanup_scopes.extend(scopes.into_iter());
                if let Err(scope_error) = close_scopes(&mut cleanup_scopes) {
                    cleanup_errors.push(scope_error);
                }
                if cleanup_errors.is_empty() {
                    Err(error)
                } else {
                    Err(format!(
                        "Mod preparation and cleanup failed: {error}; {}",
                        cleanup_errors.join("; ")
                    ))
                }
            }
        }
    }
}

fn same_module_for_id(guest_id: &str, expected: &quake_contracts::mods::ModuleIdentity) -> bool {
    guest_id == expected.id
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::content::ProviderReference;
    use quake_contracts::mods::{ModAvailability, ModPurpose, ProviderCheckpointRow};

    fn description(product: &str, id: &str) -> ModDescription {
        ModDescription {
            selection: ModSelection {
                product: product.to_string(),
                id: id.to_string(),
            },
            source: ProviderReference {
                provider: "provider-a".to_string(),
                content: "content-a".to_string(),
            },
            title: "Title".to_string(),
            source_title: "Title".to_string(),
            purpose: ModPurpose::Addition,
            requires: Vec::new(),
            conflicts: Vec::new(),
            availability: ModAvailability::Available,
        }
    }

    fn identity(product: &str, id: &str) -> ModIdentity {
        ModIdentity {
            selection: ModSelection {
                product: product.to_string(),
                id: id.to_string(),
            },
            source_provider: "provider-a".to_string(),
            source_content: "content-a".to_string(),
            declaration_digest: "sha256:abc".to_string(),
            modules: Vec::new(),
            providers: vec![ProviderCheckpointRow {
                provider: "provider-a".to_string(),
                schema: "world:state".to_string(),
                version: 1,
            }],
        }
    }

    struct FakeRuntime;

    impl SessionResource for FakeRuntime {
        fn close(&mut self) -> Result<(), String> {
            Ok(())
        }
    }

    impl ModRuntime for FakeRuntime {
        fn client_presentation(&self) -> Option<&dyn ModClientPresentationSource> {
            None
        }
        fn qvm_presentation(&self) -> Option<&dyn QvmPresentationSource> {
            None
        }
        fn checkpoint(&mut self) -> Result<ModPrivateCheckpoint, String> {
            Ok(ModPrivateCheckpoint {
                guests: Vec::new(),
                providers: vec![quake_contracts::session::ProviderCheckpoint {
                    provider: "provider-a".to_string(),
                    schema: "world:state".to_string(),
                    version: 1,
                    bytes: Vec::new(),
                }],
            })
        }
        fn restore(&mut self, _state: ModPrivateCheckpoint) -> Result<(), String> {
            Ok(())
        }
    }

    struct FakePrepared {
        description: ModDescription,
        identity: ModIdentity,
        claim: Option<ModClientPresentationAdmission>,
    }

    impl PreparedMod for FakePrepared {
        fn client_presentation(&self) -> Option<ModClientPresentationAdmission> {
            self.claim
        }
        fn description(&self) -> &ModDescription {
            &self.description
        }
        fn identity(&self) -> &ModIdentity {
            &self.identity
        }
        fn presentation(&self) -> Option<PreparedQvmPresentation> {
            None
        }
        fn module_checkpoint(&self) -> Option<ModuleCheckpointKind> {
            Some(ModuleCheckpointKind::Provider)
        }
        fn travel(&self) -> Option<TravelKind> {
            Some(TravelKind::Restart)
        }
        fn validate_state(&self, _state: &ModPrivateCheckpoint) -> Result<(), String> {
            Ok(())
        }
        fn initialize(
            &mut self,
            _context: &mut ModInitialization,
        ) -> Result<Box<dyn ModRuntime>, String> {
            Ok(Box::new(FakeRuntime))
        }
    }

    fn options(items: Vec<FakePrepared>, enabled: Vec<ModSelection>) -> SessionModsOptions<'static> {
        SessionModsOptions {
            prepared: items
                .into_iter()
                .map(|item| Box::new(item) as Box<dyn PreparedMod>)
                .collect(),
            enabled,
            require_owner: false,
            binder: None,
            services: None,
        }
    }

    #[test]
    fn user_files_are_stable_per_selection() {
        let mut files = ModUserFiles::new("/tmp/root");
        let selection = ModSelection {
            product: "id1".to_string(),
            id: "ctf".to_string(),
        };
        let first = files.for_selection(&selection).unwrap();
        let second = files.for_selection(&selection).unwrap();
        assert_eq!(first, second);
        assert_eq!(files.store_count(), 1);
        let other = files
            .for_selection(&ModSelection {
                product: "id1".to_string(),
                id: "tdm".to_string(),
            })
            .unwrap();
        assert_ne!(first, other);
        assert_eq!(files.store_count(), 2);
    }

    #[test]
    fn borrowed_mounts_are_deterministic() {
        let selection = ModSelection {
            product: "id1".to_string(),
            id: "ctf".to_string(),
        };
        let store = UserFileStore {
            root: PathBuf::from("/tmp/root/.mods/id1/ctf"),
        };
        let first = borrow_mod_file_mounts(&selection, "q1:class:id1:r1", None, &store);
        let second = borrow_mod_file_mounts(&selection, "q1:class:id1:r1", None, &store);
        assert_eq!(first, second);
        assert_eq!(first.mounts.len(), 1);
        assert_eq!(first.default_order.len(), 1);
    }

    #[test]
    fn duplicate_prepared_mod_faults() {
        let options = options(
            vec![
                FakePrepared {
                    description: description("id1", "ctf"),
                    identity: identity("id1", "ctf"),
                    claim: None,
                },
                FakePrepared {
                    description: description("id1", "ctf"),
                    identity: identity("id1", "ctf"),
                    claim: None,
                },
            ],
            vec![ModSelection {
                product: "id1".to_string(),
                id: "ctf".to_string(),
            }],
        );
        assert!(SessionMods::new(options).is_err());
    }

    #[test]
    fn hud_replacement_conflict_faults() {
        let claim = Some(ModClientPresentationAdmission {
            hud: HudClaim::Replace,
            view: false,
        });
        let options = options(
            vec![
                FakePrepared {
                    description: description("id1", "a"),
                    identity: identity("id1", "a"),
                    claim,
                },
                FakePrepared {
                    description: description("id1", "b"),
                    identity: identity("id1", "b"),
                    claim,
                },
            ],
            vec![
                ModSelection {
                    product: "id1".to_string(),
                    id: "a".to_string(),
                },
                ModSelection {
                    product: "id1".to_string(),
                    id: "b".to_string(),
                },
            ],
        );
        let error = SessionMods::open(options, None, None).err().unwrap();
        assert!(error.contains("HUD replacement conflict"), "{error}");
    }

    #[test]
    fn open_checkpoint_close_roundtrip() {
        let enabled = vec![ModSelection {
            product: "id1".to_string(),
            id: "solo".to_string(),
        }];
        let options = options(
            vec![FakePrepared {
                description: description("id1", "solo"),
                identity: identity("id1", "solo"),
                claim: None,
            }],
            enabled,
        );
        let mut owner = SessionMods::open(options, None, None).unwrap();
        assert_eq!(owner.enabled().len(), 1);
        let checkpoint = owner.checkpoint().unwrap();
        assert_eq!(checkpoint.version, 1);
        assert_eq!(checkpoint.mods.len(), 1);
        owner.close().unwrap();
        assert!(owner.checkpoint().is_err());
    }
}

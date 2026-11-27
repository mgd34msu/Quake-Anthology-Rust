// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM gameplay mods and the selected Q3 arsenal source.
//!
//! Ports `src/app/bootstrap/simulation/qvm-mod.ts` (mod preparation,
//! artifact validation, checkpoint shape checks) and
//! `src/app/bootstrap/simulation/arsenal/q3-source.ts` (selected
//! equipment state, client effects diffing, presented-client gating).
//! The Q3 world adapter, entity pool, and combat bridge stay behind
//! the host seam trait.

use std::collections::HashMap;

use quake_content::game_state::{client_speed_multiplier, q3_invulnerability_blocks};
use quake_contracts::content::ResolvedResourceReference;
use quake_contracts::identity::{ActorId, OwnedActor, ProviderId};
use quake_contracts::math::Vec3;
use quake_contracts::mods::{
    mod_instance_provider, same_mod_identity, ModDescription, ModIdentity, ModSelection,
    ModuleIdentity,
};
use quake_contracts::qvm_mod_callbacks::QvmModCallbackDeclaration;
use quake_movement::q3_grapple::q3_grapple_velocity;
use quake_movement::q3_timers::drop_q3_movement_timers;
use quake_movement::q3_weapon::weapon_delay;

/// `modInstanceProvider` re-export: the gameplay module id for a
/// selected mod (`mod:{SELECTION}`).
pub fn qvm_mod_module_id(selection: &ModSelection) -> Result<ProviderId, String> {
    mod_instance_provider(selection)
}

/// Gameplay module row prepared by `prepareQvmMod`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModModule {
    pub id: ProviderId,
    pub artifact_path: String,
    pub digest: String,
    pub revision: String,
}

/// Client presentation mapping for a prepared QVM mod.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModClientPresentation {
    pub hud_mode: String,
    pub view: bool,
}

/// `prepareQvmMod` result.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedQvmMod {
    pub identity: ModIdentity,
    pub module: QvmModModule,
    pub abi_profile: String,
    pub client_presentation: Option<QvmModClientPresentation>,
}

/// Artifact role resolved by `prepareQvmMod` (`resolveQvmArtifact`).
/// Only authored bytecode executes callbacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmArtifactKind {
    Bytecode,
}

/// `prepareQvmMod` validation gate: module identity, authored
/// executable kind, and presentation declaration consistency.
pub fn prepare_qvm_mod(
    selection: &ModSelection,
    declaration: &ModIdentity,
    declaration_digest: &str,
    artifact_path: &str,
    artifact_digest: &str,
    artifact_kind: QvmArtifactKind,
    abi_profile: &str,
    has_presentation: bool,
    presentation_program_present: bool,
    presentation_abi_profile: Option<&str>,
) -> Result<PreparedQvmMod, String> {
    let module = QvmModModule {
        id: qvm_mod_module_id(selection)?,
        artifact_path: artifact_path.to_string(),
        digest: artifact_digest.to_string(),
        revision: declaration_digest.to_string(),
    };
    if artifact_kind != QvmArtifactKind::Bytecode {
        return Err("Gameplay mod callbacks require their authored QVM executable".to_string());
    }
    if has_presentation && !presentation_program_present {
        return Err("Declared QVM mod presentation requires its authored cgame bytes".to_string());
    }
    if let Some(profile) = presentation_abi_profile {
        if profile != abi_profile {
            return Err("QVM mod presentation differs from its gameplay ABI".to_string());
        }
    }
    if !has_presentation && presentation_program_present {
        return Err("QVM mod presentation bytes require a declaration".to_string());
    }
    Ok(PreparedQvmMod {
        identity: declaration.clone(),
        module,
        abi_profile: abi_profile.to_string(),
        client_presentation: None,
    })
}

/// `prepareMountedQvmMod` mounted artifact digest check.
pub fn qvm_mod_mounted_artifact_ok(
    mounted_digest: Option<&str>,
    expected_digest: &str,
) -> Result<(), String> {
    match mounted_digest {
        Some(digest) if digest == expected_digest => Ok(()),
        _ => Err("Selected QVM mod differs from its resolved artifact".to_string()),
    }
}

/// `prepareMountedQvmMod` presentation digest check.
pub fn qvm_mod_mounted_presentation_ok(
    mounted_digest: Option<&str>,
    expected_digest: &str,
) -> Result<(), String> {
    match mounted_digest {
        Some(digest) if digest == expected_digest => Ok(()),
        _ => Err("Selected QVM mod presentation differs from its resolved artifact".to_string()),
    }
}

// ---------------------------------------------------------------------------
// `PrepareQvmModOptions` / `prepareMountedQvmMod` (qvm-mod.ts)
// ---------------------------------------------------------------------------

/// `PrepareQvmModOptions` in `qvm-mod.ts`: the description, the authored
/// QVM callback declaration, its digest, the gameplay program bytes and the
/// optional cgame presentation bytes. `mounts` stays a host seam
/// (see [`QvmModMountedContent`]); the live `initialize` closure (provider,
/// command binding, checkpoint wiring) stays behind
/// [`QvmModProviderBackend`].
#[derive(Clone, Debug)]
pub struct PrepareQvmModOptions {
    pub description: ModDescription,
    pub declaration: QvmModCallbackDeclaration,
    pub declaration_digest: String,
    pub program: Vec<u8>,
    pub presentation_program: Option<Vec<u8>>,
}

/// Mounted content seam for `prepareMountedQvmMod`'s
/// `MountedContent`. `open` mirrors `mounts.open(path)`: `None` is the
/// TS `null` (missing file). The tuple is `(reference, bytes)` where
/// `reference.digest` is the content digest the mount claims.
pub trait QvmModMountedContent {
    fn open(&self, path: &str) -> Option<(ResolvedResourceReference, Vec<u8>)>;
}

/// `prepareQvmMod` client-presentation mapping
/// (`qvm-mod.ts`): `hud.mode === "overlay"` keeps `"overlay"`, any other
/// declared mode becomes `"replace"`, and no hud means no client
/// presentation. `view` is always `false` in TS.
pub fn qvm_mod_client_presentation(hud_mode: Option<&str>) -> Option<QvmModClientPresentation> {
    match hud_mode {
        None => None,
        Some("overlay") => Some(QvmModClientPresentation {
            hud_mode: "overlay".to_string(),
            view: false,
        }),
        Some(_) => Some(QvmModClientPresentation {
            hud_mode: "replace".to_string(),
            view: false,
        }),
    }
}

/// `prepareQvmMod(options)` in `qvm-mod.ts`, kernel portion: module
/// identity, authored-executable kind, presentation declaration/ABI
/// consistency, and the `identity`/`modules`/`clientPresentation`
/// shape. The QVM byte inspection (`resolveQvmArtifact`,
/// `validateQvmMod`, `validateQvmModPresentation`) stays behind the
/// `artifact_kind`/`presentation_artifact_kind` inputs: the kernel
/// requires bytecode and fails closed otherwise. `client_hud` is the
/// declared `presentation.hud.mode` (`"overlay"`/`"replace-status"`);
/// `None` means no hud declaration.
pub fn prepare_qvm_mod_from_options(
    options: &PrepareQvmModOptions,
    artifact_kind: QvmArtifactKind,
    presentation_artifact_kind: Option<QvmArtifactKind>,
    client_hud: Option<&str>,
) -> Result<PreparedQvmMod, String> {
    let description = &options.description;
    let declaration = &options.declaration;
    let module = QvmModModule {
        id: qvm_mod_module_id(&description.selection)?,
        artifact_path: declaration.program_path.clone(),
        digest: declaration.program_digest.clone(),
        revision: options.declaration_digest.clone(),
    };
    if artifact_kind != QvmArtifactKind::Bytecode {
        return Err("Gameplay mod callbacks require their authored QVM executable".to_string());
    }
    let has_presentation = declaration.presentation.is_some();
    let presentation_present = options.presentation_program.is_some();
    if has_presentation && !presentation_present {
        return Err("Declared QVM mod presentation requires its authored cgame bytes".to_string());
    }
    if let Some(presentation) = &declaration.presentation {
        if presentation.gameplay.abi_profile != declaration.abi_profile {
            return Err("QVM mod presentation differs from its gameplay ABI".to_string());
        }
        match presentation_artifact_kind {
            Some(QvmArtifactKind::Bytecode) => {}
            _ => return Err("Mod presentation requires its authored QVM executable".to_string()),
        }
    }
    if !has_presentation && presentation_present {
        return Err("QVM mod presentation bytes require a declaration".to_string());
    }
    let identity = ModIdentity {
        selection: description.selection.clone(),
        source_provider: description.source.provider.clone(),
        source_content: description.source.content.clone(),
        declaration_digest: options.declaration_digest.clone(),
        modules: vec![ModuleIdentity {
            id: module.id.clone(),
            artifact_path: module.artifact_path.clone(),
            digest: module.digest.clone(),
            revision: module.revision.clone(),
        }],
        providers: Vec::new(),
    };
    Ok(PreparedQvmMod {
        identity,
        module,
        abi_profile: declaration.abi_profile.name().to_string(),
        client_presentation: qvm_mod_client_presentation(client_hud),
    })
}

/// `prepareMountedQvmMod` in `qvm-mod.ts`: open the program through the
/// mounted content, verify the mounted digest, open the declared cgame
/// (if any) and verify its digest, then run the same validation as
/// `prepareQvmMod`. Digest mismatches surface as
/// `"Selected QVM mod differs from its resolved artifact"` or
/// `"Selected QVM mod presentation differs from its resolved artifact"`.
pub fn prepare_mounted_qvm_mod(
    description: &ModDescription,
    declaration: &QvmModCallbackDeclaration,
    declaration_digest: &str,
    mounts: &impl QvmModMountedContent,
    artifact_kind: QvmArtifactKind,
    presentation_artifact_kind: Option<QvmArtifactKind>,
    client_hud: Option<&str>,
) -> Result<PreparedQvmMod, String> {
    let (reference, program) = mounts
        .open(&declaration.program_path)
        .ok_or("Selected QVM mod differs from its resolved artifact".to_string())?;
    if reference.digest != declaration.program_digest {
        return Err("Selected QVM mod differs from its resolved artifact".to_string());
    }
    let presentation_program = match &declaration.presentation {
        None => None,
        Some(presentation) => {
            let (cgame_reference, cgame_bytes) = mounts.open(&presentation.cgame.path).ok_or(
                "Selected QVM mod presentation differs from its resolved artifact".to_string(),
            )?;
            if cgame_reference.digest != presentation.cgame.digest {
                return Err(
                    "Selected QVM mod presentation differs from its resolved artifact".to_string(),
                );
            }
            Some(cgame_bytes)
        }
    };
    let options = PrepareQvmModOptions {
        description: description.clone(),
        declaration: declaration.clone(),
        declaration_digest: declaration_digest.to_string(),
        program,
        presentation_program,
    };
    prepare_qvm_mod_from_options(
        &options,
        artifact_kind,
        presentation_artifact_kind,
        client_hud,
    )
}

/// QVM guest checkpoint row (`validateQvmModCheckpoint` shape gate).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModCheckpointGuest {
    pub kind: String,
}

/// `validateState` for a prepared QVM mod guest.
pub fn validate_qvm_mod_state(
    guest: Option<&QvmModCheckpointGuest>,
    providers_empty: bool,
) -> Result<(), String> {
    match (guest, providers_empty) {
        (Some(guest), true) if guest.kind == "qvm" => Ok(()),
        _ => Err("Missing QVM gameplay mod checkpoint".to_string()),
    }
}

/// Guest kind expected for a QVM mod checkpoint.
pub fn qvm_mod_checkpoint_kind() -> &'static str {
    "qvm"
}

/// Host seam for the QVM mod provider (`QvmModProvider`).
pub trait QvmModProviderBackend {
    /// Initialize the guest program (skipped while restoring; TS
    /// `if (context.restoring !== true) await source.initialize()`).
    fn initialize(&mut self) {}
    /// Advance the mod by one frame (TS `advance(frame)`).
    fn advance(&mut self, _frame_ms: i64) {}
    /// Number of presentations bound by the provider (TS
    /// `presentations()`).
    fn presentations(&self) -> usize {
        0
    }
    /// Reserve protection before commands bind.
    fn reserve_protection(&mut self);
    /// Activate protection on context activation.
    fn activate_protection(&mut self);
    /// Client presentation generation.
    fn presentation_generation(&self) -> i64;
    /// Whether the presentation source is current.
    fn presentation_is_current(&self) -> bool;
    /// Checkpoint the guest program.
    fn checkpoint(&mut self) -> String;
    /// Restore a guest checkpoint token.
    fn restore(&mut self, token: &str) -> Result<(), String>;
    /// Close the provider.
    fn close(&mut self);
}

// ---------------------------------------------------------------------------
// arsenal/q3-source.ts
// ---------------------------------------------------------------------------

/// Current destination pose only; source equipment and timers remain
/// in their original private records (`Q3SelectedClientPose`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SelectedClientPose {
    pub angles: Vec3,
    pub view_height: f64,
    pub max_health: i64,
    pub team: i64,
    pub quad_until: i64,
    pub haste_until: i64,
}

/// Client effects diffed for presentation publication
/// (`Q3SelectedClientEffects`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SelectedClientEffects {
    pub teleport_bit: i64,
    pub view_angles: Vec3,
    pub delta_angles: Vec3,
    pub pm_flags: i64,
    pub pm_time: i64,
    pub invulnerability_time: i64,
    pub max_health: i64,
}

/// Equipment state read from the selected source
/// (`Q3SelectedEquipmentState`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SelectedEquipmentState {
    pub max_health: i64,
    pub persistent_powerup_tag: i64,
    pub holdable_item: i64,
    pub holdable_tag: i64,
}

/// Inputs of the last client presentation configstring written for a
/// slot; the string is rebuilt only when one changes
/// (`PresentedClient`).
#[derive(Clone, Debug, PartialEq)]
pub struct PresentedClient {
    pub userinfo: String,
    pub team: i64,
    pub max_health: i64,
    pub wins: i64,
    pub losses: i64,
    pub team_leader: i64,
    pub game_type: i64,
}

/// `sameVector`.
pub fn same_vector(a: &Vec3, b: &Vec3) -> bool {
    a.x == b.x && a.y == b.y && a.z == b.z
}

/// `sameEffects`.
pub fn same_effects(a: &Q3SelectedClientEffects, b: &Q3SelectedClientEffects) -> bool {
    a.teleport_bit == b.teleport_bit
        && a.pm_flags == b.pm_flags
        && a.pm_time == b.pm_time
        && a.invulnerability_time == b.invulnerability_time
        && a.max_health == b.max_health
        && same_vector(&a.view_angles, &b.view_angles)
        && same_vector(&a.delta_angles, &b.delta_angles)
}

/// `PresentedClient` staleness gate: rebuild only when an input changed.
pub fn presented_client_stale(shown: Option<&PresentedClient>, next: &PresentedClient) -> bool {
    match shown {
        None => true,
        Some(shown) => {
            shown.userinfo != next.userinfo
                || shown.team != next.team
                || shown.max_health != next.max_health
                || shown.wins != next.wins
                || shown.losses != next.losses
                || shown.team_leader != next.team_leader
                || shown.game_type != next.game_type
        }
    }
}

/// Source equipment kind (`Q3SelectedSourceHost.equipment`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3EquipmentKind {
    Source,
    Primary,
}

/// `Q3SelectedSourceHost` seam.
pub trait Q3SelectedSourceHost {
    /// Owning provider.
    fn provider(&self) -> &str;
    /// Product (`baseq3` or `missionpack`).
    fn product(&self) -> &str;
    /// Equipment owner kind.
    fn equipment(&self) -> Q3EquipmentKind;
    /// Maximum admitted clients.
    fn max_clients(&self) -> usize;
    /// Source seed.
    fn seed(&self) -> i64;
    /// Current source time.
    fn now(&self) -> f64;
    /// Destination player pose, if this actor projects a player.
    fn player_pose(&self, actor: &ActorId) -> Option<Q3SelectedClientPose>;
    /// Quad damage factor for an actor.
    fn quad_factor(&self, actor: Option<&ActorId>) -> f64;
    /// Missionpack proximity mine timeout.
    fn proximity_timeout(&self) -> f64;
    /// Configstring index for a resource path.
    fn model_index(&self, path: &str) -> i64;
    /// Sound index for a resource path.
    fn sound_index(&self, path: &str) -> i64;
    /// Print text to the source console.
    fn print(&mut self, text: &str);
    /// Userinfo string for an actor.
    fn userinfo(&self, actor: &ActorId) -> String;
    /// Drop carried objectives on teleport.
    fn drop_objectives(&mut self, actor: &ActorId);
    /// Return a pickup at the host level.
    fn return_pickup(&mut self, actor: &ActorId);
    /// Spawn point for an actor.
    fn spawn_point(&self, actor: &ActorId) -> (Vec3, Vec3);
    /// World actor (`worldActor()`): bound to slot 1022 by `bindWorld`.
    fn world_actor(&self) -> OwnedActor;
    /// Component-owned execution (`execute(actor, step)`): the host runs
    /// the source think step with the selected source's frame cadence.
    fn execute(&mut self, actor: &OwnedActor, previous: i64, time: i64);
    /// Source event publication (`event(actor, state, time)`): original
    /// source events retain identity for the shared presentation path.
    fn event(&mut self, actor: &OwnedActor, event: i32, time: i64);
    /// Copied source-field change (`clientChanged(actor, before, after)`):
    /// body, health and ammunition already write their current owners.
    fn client_changed(
        &mut self,
        actor: &OwnedActor,
        before: &Q3SelectedClientEffects,
        after: &Q3SelectedClientEffects,
    );
    /// Obelisk attack check (`checkObeliskAttack`).
    fn check_obelisk_attack(&self, _target: &OwnedActor, _attacker: &OwnedActor) -> bool {
        false
    }
    /// Game type read (`gameType()`).
    fn game_type(&self) -> i32 {
        0
    }
    /// Friendly-fire gate (`friendlyFire()`).
    fn friendly_fire(&self) -> bool {
        false
    }
    /// Knockback scale (`knockback()`).
    fn knockback(&self) -> f64 {
        1.0
    }
    /// Content reference (`content`).
    fn content_reference(&self) -> String {
        String::new()
    }
    /// Configstring write (`configstrings.set(index, value)`): client
    /// presentation uses `544 + slot`.
    fn set_configstring(&mut self, _index: usize, _value: &str) {}
    /// Weapon-effects damage factor (`weaponEffects.damageFactor`);
    /// `None` means the Q3 kernel factor.
    fn weapon_damage_factor(&self, _actor: &ActorId) -> Option<f64> {
        None
    }
    /// Weapon-effects firing delay (`weaponEffects.firingDelay`);
    /// `None` means the Q3 kernel delay.
    fn weapon_firing_delay(
        &self,
        _actor: &ActorId,
        _milliseconds: i64,
        _persistent_powerup: i64,
    ) -> Option<i64> {
        None
    }
    /// Intermission queue probe (`intermissionQueued()`): any
    /// nonzero value queues the intermission.
    fn intermission_queued(&self) -> i32 {
        0
    }
    /// Hurt-carrier check (`checkHurtCarrier(target, attacker)`):
    /// the shared touch/reaction leg the source event
    /// publication reaches before the next destination client
    /// command (`synchronize`).
    fn check_hurt_carrier(&mut self, _target: &OwnedActor, _attacker: &OwnedActor) {}
}

/// Per-actor effects cache (`Q3SelectedSource.clientEffects`).
pub struct Q3SelectedClientCache {
    effects: HashMap<OwnedActor, Q3SelectedClientEffects>,
    presented: Vec<Option<PresentedClient>>,
    closed: bool,
    revision: u64,
    restored: bool,
}

impl Q3SelectedClientCache {
    /// Empty cache for a source with `max_clients` presented slots.
    pub fn new(max_clients: usize) -> Self {
        Q3SelectedClientCache {
            effects: HashMap::new(),
            presented: vec![None; max_clients],
            closed: false,
            revision: 0,
            restored: false,
        }
    }

    /// Publish one client's effects; returns the change pair when the
    /// effects moved (`publishClient`).
    pub fn publish_client(
        &mut self,
        actor: &OwnedActor,
        after: &Q3SelectedClientEffects,
    ) -> Option<(Q3SelectedClientEffects, Q3SelectedClientEffects)> {
        let before = self.effects.insert(actor.clone(), after.clone());
        match before {
            Some(before) if !same_effects(&before, after) => Some((before, after.clone())),
            _ => None,
        }
    }

    /// Staleness check for the presented configstring slot.
    pub fn presented_stale(&self, slot: usize, next: &PresentedClient) -> bool {
        if slot >= self.presented.len() {
            return true;
        }
        presented_client_stale(self.presented[slot].as_ref(), next)
    }

    /// Record the presented inputs for a slot.
    pub fn record_presented(&mut self, slot: usize, next: PresentedClient) {
        if slot < self.presented.len() {
            self.presented[slot] = Some(next);
        }
    }

    /// Clear one slot on actor release.
    pub fn clear_slot(&mut self, slot: usize) {
        if slot < self.presented.len() {
            self.presented[slot] = None;
        }
    }

    /// Drop cached effects for a released actor.
    pub fn retire(&mut self, actor: &OwnedActor) {
        self.effects.remove(actor);
    }

    /// Source close gate (`assertOpen`).
    pub fn assert_open(&self) -> Result<(), String> {
        if self.closed {
            Err("Selected Q3 source is closed".to_string())
        } else {
            Ok(())
        }
    }

    /// Close the source (`close` tail): drops cached effects and
    /// presented slots. The core `Q3SelectedSourceCore::close`
    /// clears the projection/executing/published legs; together
    /// both halves leave no source state behind.
    pub fn close(&mut self) {
        self.closed = true;
        self.effects.clear();
        for slot in self.presented.iter_mut() {
            *slot = None;
        }
    }

    /// Whether the source is active.
    pub fn active(&self) -> bool {
        !self.closed
    }

    /// `generation`: restore revision bumped by `restore` /
    /// `restoreLegacy`.
    pub fn generation(&self) -> u64 {
        self.revision
    }

    /// Restore completion (`restoredPresentation`): marks the
    /// baseline and bumps the revision. The baseline content
    /// (`q3PoolPresentationState`) stays in the presentation
    /// kernel; this flag is the host-facing `presentationBaseline`
    /// presence.
    pub fn note_restored(&mut self) {
        self.restored = true;
        self.revision = self.revision.wrapping_add(1);
    }

    /// `presentationBaseline`: whether a restore published its
    /// baseline.
    pub fn presentation_baseline(&self) -> bool {
        self.restored
    }
}

/// `equipment()`: holdable/persistent tag resolution for a client.
/// `holdable_tag_of`/`persistent_tag_of` carry the source item tables.
pub fn q3_selected_equipment(
    max_health: i64,
    persistent_powerup_tag: i64,
    holdable_item: i64,
    holdable_tag: i64,
) -> Q3SelectedEquipmentState {
    Q3SelectedEquipmentState {
        max_health,
        persistent_powerup_tag,
        holdable_item,
        holdable_tag,
    }
}

/// `restoreEquipment` validation: a nonzero holdable must be a
/// holdable whose tag matches the saved tag.
pub fn q3_validate_restored_equipment(
    saved: &Q3SelectedEquipmentState,
    holdable_is_holdable: bool,
    holdable_tag: i64,
) -> Result<(), String> {
    if saved.holdable_item != 0 && (!holdable_is_holdable || holdable_tag != saved.holdable_tag) {
        return Err("Restored selected holdable differs from its source item".to_string());
    }
    Ok(())
}

/// `consume` validation: the held item must equal the consumed item
/// and must be a holdable.
pub fn q3_validate_consume(held_item: i64, item: i64, is_holdable: bool) -> Result<(), String> {
    if held_item != item || !is_holdable {
        return Err(
            "Selected Q3 holdable consumption differs from its current source item".to_string(),
        );
    }
    Ok(())
}

/// World actor slot (`bindWorld`): the world actor owns slot 1022.
pub const Q3_WORLD_SLOT: usize = 1022;

/// `bindWorld` gate: the bound slot must be the world slot.
pub fn q3_bind_world_ok(current_slot: Option<usize>) -> Result<(), String> {
    match current_slot {
        None => Ok(()),
        Some(Q3_WORLD_SLOT) => Ok(()),
        _ => Err("Selected Q3 world actor changed its source slot".to_string()),
    }
}

/// Identity comparison for mod declarations (`sameModIdentity`
/// re-export for the mod host layer).
pub fn same_declaration_identity(left: &ModIdentity, right: &ModIdentity) -> bool {
    same_mod_identity(left, right)
}

// ---------------------------------------------------------------------------
// Selected Q3 source creation (`runtime.ts` `createSelectedQ3Arsenal`
// source leg): product validation over the cache kernel.
// ---------------------------------------------------------------------------

/// `createSelectedQ3Arsenal` source-leg product gate: only
/// baseq3/missionpack build a Q3 source. Returns the missionpack flag.
pub fn create_selected_q3_product(product: &str) -> Result<bool, String> {
    match product {
        "baseq3" => Ok(false),
        "missionpack" => Ok(true),
        _ => Err(format!(
            "Selected Q3 arsenal has an unsupported product: {product}"
        )),
    }
}

/// `createSelectedQ3Arsenal` source cache: the presented-client cache
/// with `max_clients` slots. Product validates first so an unsupported
/// source program fails closed before any state is allocated.
pub fn create_selected_q3_source(
    product: &str,
    max_clients: usize,
) -> Result<Q3SelectedClientCache, String> {
    create_selected_q3_product(product)?;
    Ok(Q3SelectedClientCache::new(max_clients))
}

/// `ownsEquipment`: the source owns equipment iff its kind is "source"
/// (primary equipment keeps its own).
pub fn q3_source_owns_equipment(kind: &str) -> bool {
    kind == "source"
}

/// `Q3SelectedSourceHost.equipment` kind resolution.
pub fn q3_source_equipment_kind(primary_equipment: bool) -> &'static str {
    if primary_equipment {
        "primary"
    } else {
        "source"
    }
}

/// `equipment()` read for restore validation: the saved holdable must
/// be a holdable whose tag matches (mirrors `restoreEquipment`).
pub fn q3_source_restored_equipment_ok(
    saved: &Q3SelectedEquipmentState,
    holdable_is_holdable: bool,
    holdable_tag: i64,
) -> Result<(), String> {
    q3_validate_restored_equipment(saved, holdable_is_holdable, holdable_tag)
}

/// `consume` gate: the held item must equal the consumed item.
pub fn q3_source_consume_ok(held_item: i64, item: i64, is_holdable: bool) -> Result<(), String> {
    q3_validate_consume(held_item, item, is_holdable)
}

// ---------------------------------------------------------------------------
// qvmQ2WeaponInput / qvmWeaponStep / qvmClientSpawned (runtime.ts)
// ---------------------------------------------------------------------------

/// `qvmQ2WeaponInput` attack gate (runtime.ts): `available(actor, true)`
/// and (`application is null` or the last decision `reached`) and
/// `buttons & 1` and `primarySelected()`.
pub fn qvm_q2_attack_gate(
    available: bool,
    application_present: bool,
    decision_reached: bool,
    buttons: i64,
    primary_selected: bool,
) -> bool {
    available && (!application_present || decision_reached) && buttons & 1 != 0 && primary_selected
}

/// `qvmQ2WeaponInput` output (runtime.ts): `quadUntil: 0` and `haste: false`
/// always; only `attack` varies by the gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QvmQ2WeaponInput {
    pub attack: bool,
    pub quad_until: i64,
    pub haste: bool,
}

/// `qvmQ2WeaponInput` (runtime.ts): the Q2-weapon input for a QVM-selected
/// actor. `application_present` is `currentQvmArsenalApplication !== null`
/// and `decision_reached` is `qvmWeaponDecisions.at(-1)?.reached === true`.
pub fn qvm_q2_weapon_input(
    available: bool,
    application_present: bool,
    decision_reached: bool,
    buttons: i64,
    primary_selected: bool,
) -> QvmQ2WeaponInput {
    QvmQ2WeaponInput {
        attack: qvm_q2_attack_gate(
            available,
            application_present,
            decision_reached,
            buttons,
            primary_selected,
        ),
        quad_until: 0,
        haste: false,
    }
}

/// `qvmQ2WeaponInput` button source (runtime.ts): the live application
/// wins when it targets this actor, else the captured Q2 turn, else 0.
/// Returns `(buttons, application_present)` for [`qvm_q2_weapon_input`].
pub fn qvm_q2_weapon_buttons(
    application_targets_actor: bool,
    application_buttons: i64,
    family_is_q2: bool,
    has_arsenal_entry: bool,
    captured_buttons: i64,
) -> (i64, bool) {
    if application_targets_actor {
        (application_buttons, true)
    } else if family_is_q2 && has_arsenal_entry {
        (captured_buttons, false)
    } else {
        (0, false)
    }
}

/// `qvmClientSpawned` admission gate (runtime.ts): needs the Q3-QVM
/// strategy and a selected arsenal, and the actor must resolve to an owner.
pub fn qvm_client_spawned_needed(
    has_strategy: bool,
    has_selected_arsenal: bool,
    has_owner: bool,
) -> bool {
    has_strategy && has_selected_arsenal && has_owner
}

/// One `qvmClientSpawned` step (runtime.ts) in its original order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmClientSpawnedStep {
    RemoveExisting,
    Admit,
    RespawnSource,
    AdmitSource,
    BindPickups,
    BindWeaponSlot,
    HandGrenadeRespawn,
    GrappleRelease,
}

/// `qvmClientSpawned` step list (runtime.ts): `remove` runs only when the
/// actor already has an arsenal entry. Returned in execution order.
/// `qvmClientSpawned` (runtime.ts): when the Q3-QVM strategy and the
/// selected arsenal are present and the owner resolves, admits the actor
/// and re-admits the selected Q3 source. Returns the ordered steps taken;
/// `has_existing` appends the `remove` leg (TS `if (has) remove`).
pub fn qvm_client_spawned(
    has_strategy: bool,
    has_selected_arsenal: bool,
    has_owner: bool,
    has_existing: bool,
) -> Vec<QvmClientSpawnedStep> {
    if !qvm_client_spawned_needed(has_strategy, has_selected_arsenal, has_owner) {
        return Vec::new();
    }
    qvm_client_spawned_steps(has_existing)
}

pub fn qvm_client_spawned_steps(has_existing: bool) -> Vec<QvmClientSpawnedStep> {
    let mut steps = Vec::new();
    if has_existing {
        steps.push(QvmClientSpawnedStep::RemoveExisting);
    }
    steps.extend([
        QvmClientSpawnedStep::Admit,
        QvmClientSpawnedStep::RespawnSource,
        QvmClientSpawnedStep::AdmitSource,
        QvmClientSpawnedStep::BindPickups,
        QvmClientSpawnedStep::BindWeaponSlot,
        QvmClientSpawnedStep::HandGrenadeRespawn,
        QvmClientSpawnedStep::GrappleRelease,
    ]);
    steps
}

/// `qvmWeaponStep` admission gate (runtime.ts): the strategy and the
/// selected arsenal must both be present, the actor must resolve, and the
/// actor must be `available(actor, true)`.
pub fn qvm_weapon_step_should_run(
    has_strategy: bool,
    has_selected_arsenal: bool,
    has_owner: bool,
    available: bool,
) -> bool {
    has_strategy && has_selected_arsenal && has_owner && available
}

/// `qvmWeaponStep` active gate (runtime.ts): `primarySelected()` and
/// `reachedAttackDecision`.
pub fn qvm_weapon_active(primary_selected: bool, reached_attack_decision: bool) -> bool {
    primary_selected && reached_attack_decision
}

/// `qvmWeaponStep` command rewrite (runtime.ts): when inactive, bit 0
/// clears; otherwise the application buttons pass through untouched.
pub fn qvm_weapon_buttons(active: bool, application_buttons: i64) -> i64 {
    if active {
        application_buttons
    } else {
        application_buttons & !1
    }
}

/// `qvmWeaponStep` gauntlet gate (runtime.ts): active Q3 source weapon 1
/// with the attack bit and positive health.
pub fn qvm_weapon_gauntlet_hit(
    active: bool,
    is_q3_arsenal: bool,
    source_weapon: i64,
    buttons: i64,
    health: f64,
) -> bool {
    active && is_q3_arsenal && source_weapon == 1 && buttons & 1 != 0 && health > 0.0
}

/// `qvmWeaponStep` frame pick (runtime.ts): Q1 selected frame, else the Q2
/// source frame, else the application frame retimed to `selected_ms`.
/// Returns which frame the step runs with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmWeaponFrameKind {
    Q1Selected,
    Q2Source,
    Application,
}

/// `qvmWeaponStep` frame pick helper (runtime.ts).
pub fn qvm_weapon_frame_kind(family_is_q1: bool, has_q2_source: bool) -> QvmWeaponFrameKind {
    if family_is_q1 {
        QvmWeaponFrameKind::Q1Selected
    } else if has_q2_source {
        QvmWeaponFrameKind::Q2Source
    } else {
        QvmWeaponFrameKind::Application
    }
}

/// `qvmWeaponStep` environment (runtime.ts): QVM steps never fly, haste or
/// invulnerable; health comes from the QVM player `stats[0]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QvmWeaponEnvironment {
    pub health: f64,
    pub flight: bool,
    pub haste: bool,
    pub invulnerable: bool,
    pub gravity_multiplier: f64,
}

/// `qvmWeaponStep` output (runtime.ts): the gated command plus the decision
/// to run the selected-arsenal step and reconcile the weapon slot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QvmWeaponStep {
    pub active: bool,
    pub buttons: i64,
    pub gauntlet_hit: bool,
    pub environment: QvmWeaponEnvironment,
}

/// `qvmWeaponStep` (runtime.ts): builds the step the selected arsenal runs
/// with. `reached` is the attack-decision reach, `primary_selected` is the
/// weapon-slot gate, `available` is the QVM weapons availability.
pub fn qvm_weapon_step(
    available: bool,
    reached: bool,
    primary_selected: bool,
    application_buttons: i64,
    health: f64,
    is_q3_arsenal: bool,
    source_weapon: i64,
) -> Option<QvmWeaponStep> {
    if !available {
        return None;
    }
    let active = qvm_weapon_active(primary_selected, reached);
    let buttons = qvm_weapon_buttons(active, application_buttons);
    Some(QvmWeaponStep {
        active,
        buttons,
        gauntlet_hit: qvm_weapon_gauntlet_hit(
            active,
            is_q3_arsenal,
            source_weapon,
            buttons,
            health,
        ),
        environment: QvmWeaponEnvironment {
            health,
            flight: false,
            haste: false,
            invulnerable: false,
            gravity_multiplier: 1.0,
        },
    })
}

/// `ownership` return from `Q3SelectedSource.owns` (q3-source.ts): the actor
/// belongs to this provider and has a native record.
pub fn q3_selected_owns(provider_matches: bool, has_record: bool) -> bool {
    provider_matches && has_record
}

/// `Q3SelectedSource.step` gate (q3-source.ts): closed, dead or unowned
/// actors skip the step body.
pub fn q3_selected_step_gate(closed: bool, is_live: bool, owns: bool) -> bool {
    !closed && is_live && owns
}

/// `Q3SelectedSource` publish dedup (q3-source.ts `publish`): event 0 or an
/// unchanged `(event, time)` pair publishes nothing.
pub fn q3_selected_publish_new(previous: Option<(i64, i64)>, event: i64, time: i64) -> bool {
    if event == 0 {
        return false;
    }
    previous.is_none_or(|(prev_event, prev_time)| prev_event != event || prev_time != time)
}

// ---------------------------------------------------------------------------
// Selected Q3 source dispatch (q3-source.ts `Q3SelectedSource` legs)
// ---------------------------------------------------------------------------
//
// The content systems of q3-source.ts (entity pool, combat bridge,
// missiles, weapons, personal portal, records) live in `quake-content`
// kernels; the projection/publication/scheduling/capture legs live in
// `q3_source_runtime::Q3SelectedSourceCore` (provider, slot binding,
// client-effects diff, presented gating, `run`/`step`/`synchronize`).
// The kernels below are the remaining host-facing dispatch predicates
// and pure projections `Q3SelectedSource` performs over those seams.
// Each cites its TS method; content mutation stays behind the
// [`Q3SelectedSourceHost`] seam or the sibling kernel it delegates to.

/// `clientEffects` (q3-source.ts): the client-effects snapshot read
/// from the source `ps` fields. `teleport_bit` is `eFlags & 4`.
pub fn q3_selected_client_effects(
    e_flags: i64,
    view_angles: Vec3,
    delta_angles: Vec3,
    pm_flags: i64,
    pm_time: i64,
    invulnerability_time: i64,
    max_health: i64,
) -> Q3SelectedClientEffects {
    Q3SelectedClientEffects {
        teleport_bit: e_flags & 4,
        view_angles,
        delta_angles,
        pm_flags,
        pm_time,
        invulnerability_time,
        max_health,
    }
}

/// `now` (q3-source.ts): the think clock while a source call runs,
/// the host clock otherwise.
pub fn q3_selected_now(clock: Option<f64>, host_now: f64) -> f64 {
    clock.unwrap_or(host_now)
}

/// `motion` record (q3-source.ts `motion`): the stationary Q2Motion
/// projection of the Q3 entity. Gravity is `1` with vector
/// `(0, 0, -1)` and zero angular velocity; `clipmask`/`owner` come
/// from the native record.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SelectedMotion {
    pub kind: String,
    pub velocity: Vec3,
    pub angular_velocity: Vec3,
    pub gravity: f64,
    pub gravity_vector: Vec3,
    pub clipmask: i64,
    pub owner: Option<ActorId>,
}

/// `motion` (q3-source.ts): build the stationary Q2Motion projection.
pub fn q3_selected_motion(
    velocity: Vec3,
    clipmask: i64,
    owner: Option<ActorId>,
) -> Q3SelectedMotion {
    Q3SelectedMotion {
        kind: "stationary".to_string(),
        velocity,
        angular_velocity: Vec3::default(),
        gravity: 1.0,
        gravity_vector: Vec3 {
            x: 0.0,
            y: 0.0,
            z: -1.0,
        },
        clipmask,
        owner,
    }
}

/// `collision` record (q3-source.ts `collision`): the SharedSolid
/// projection of the Q3 entity. `solid` is one of
/// `"none"`/`"trigger"`/`"brush"`/`"box"`; `model` is the inline
/// model index when present.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SelectedCollision {
    pub family: String,
    pub solid: String,
    pub model: Option<i64>,
    pub owner: Option<ActorId>,
}

/// `collision` (q3-source.ts): map contents/model onto the
/// SharedSolid family.
pub fn q3_selected_collision(
    contents: i64,
    is_inline: bool,
    model_index: i64,
    owner: Option<ActorId>,
) -> Q3SelectedCollision {
    let solid = if contents == 0 {
        "none"
    } else if contents == 0x4000_0000 {
        "trigger"
    } else if is_inline {
        "brush"
    } else {
        "box"
    }
    .to_string();
    Q3SelectedCollision {
        family: "q3".to_string(),
        solid,
        model: if is_inline { Some(model_index) } else { None },
        owner,
    }
}

/// `MoveFlags.INVULEXPAND` (`movement/q3/constants.ts`): set while
/// the invulnerability sphere is expanded.
pub const MOVE_FLAG_INVULEXPAND: i64 = 16384;

/// `MoveFlags.GRAPPLE_PULL` (`movement/q3/constants.ts`): set while
/// the grapple pulls.
pub const MOVE_FLAG_GRAPPLE_PULL: i64 = 2048;

/// `fixedPose` gate (q3-source.ts): an expired invulnerability
/// clears `INVULEXPAND` and publishes no pose; a live one expands
/// and publishes the invulnerability pose. The caller clears the
/// flag bit when this returns `false`.
pub fn q3_selected_fixed_pose_gate(invulnerability_time: i64, now: i64) -> bool {
    invulnerability_time > now
}

/// `fixedPose` expanded test (q3-source.ts): whether the expanded
/// flag is set when choosing the pose bounds.
pub fn q3_selected_invuln_expanded(pm_flags: i64) -> bool {
    pm_flags & MOVE_FLAG_INVULEXPAND != 0
}

/// `advanceMovement` (q3-source.ts): drops the movement timers by
/// `milliseconds` (delegating to `dropQ3MovementTimers` in
/// `quake-movement`) and republishes the client effects. Returns
/// `(pm_time, pm_flags)` after the drop.
pub fn q3_selected_advance_timers(pm_time: i32, pm_flags: i32, milliseconds: i32) -> (i32, i32) {
    drop_q3_movement_timers(pm_time, pm_flags, milliseconds)
}

/// `endCommand` gate (q3-source.ts): only source-owned equipment
/// folds the per-second timer actions, and only while alive.
pub fn q3_selected_end_command_active(owns_equipment: bool, health: i64) -> bool {
    owns_equipment && health > 0
}

/// `blocksDamage` (q3-source.ts): no native record short-circuits
/// to `false`; otherwise the `q3InvulnerabilityBlocks` gate in
/// `quake-content` decides. `means_of_death` is `-1` for non-Q3
/// causes, as in TS.
pub fn q3_selected_blocks_damage(
    has_target: bool,
    missionpack: bool,
    has_client: bool,
    invulnerability_time: i32,
    now: i32,
    means_of_death: i32,
) -> bool {
    if !has_target {
        return false;
    }
    q3_invulnerability_blocks(
        missionpack,
        has_client,
        invulnerability_time,
        now,
        means_of_death,
    )
}

/// `command` fire-held leg (q3-source.ts): `fireHeld` clears when
/// not attacking or not alive. The hook leg (`!attack ||
/// !selected || !alive`) is `Q3SelectedSourceCore::command_hook_freed`.
pub fn q3_selected_command_fire_held_cleared(attack: bool, alive: bool) -> bool {
    !attack || !alive
}

/// `releaseHook` gate (q3-source.ts: `hookFree` only runs with a
/// live hook).
pub fn q3_selected_release_hook_needed(has_hook: bool) -> bool {
    has_hook
}

/// `grapplePoint` (q3-source.ts): the grapple point is exposed
/// while `GRAPPLE_PULL` is set, else `None`.
pub fn q3_selected_grapple_point(pm_flags: i64, point: Vec3) -> Option<Vec3> {
    if pm_flags & MOVE_FLAG_GRAPPLE_PULL != 0 {
        Some(point)
    } else {
        None
    }
}

/// `pull` gate (q3-source.ts): needs the grapple point, the body
/// and the pose; any missing leg yields `None`.
pub fn q3_selected_pull_needed(has_point: bool, has_body: bool, has_pose: bool) -> bool {
    has_point && has_body && has_pose
}

/// `pull` velocity (q3-source.ts): the `q3GrappleVelocity` kernel
/// over the body origin, grapple point and pose forward vector.
pub fn q3_selected_pull_velocity(origin: Vec3, point: Vec3, forward: Vec3) -> Vec3 {
    q3_grapple_velocity(origin, point, forward)
}

/// `inventory` item row (q3-source.ts `inventory`): one held or
/// persistent item with its UI fields.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SelectedInventoryEntry {
    pub item: String,
    pub label: String,
    pub count: i64,
    pub usable: bool,
    pub icon: Option<String>,
}

/// `inventory` item definition subset (q3-source.ts `itemList`):
/// type/tag/class/pickup/icon as the filter and projection read it.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SelectedItemDef {
    pub item_type: i64,
    pub tag: i64,
    pub class_name: Option<String>,
    pub pickup_name: Option<String>,
    pub icon: Option<String>,
}

/// `inventory` held test (q3-source.ts): a holdable at the held
/// index.
pub fn q3_selected_inventory_held(
    item: &Q3SelectedItemDef,
    index: usize,
    holdable_item: usize,
) -> bool {
    item.item_type == 6 && index == holdable_item
}

/// `inventory` persistent test (q3-source.ts): a persistent
/// powerup whose tag matches the held tag.
pub fn q3_selected_inventory_persistent(item: &Q3SelectedItemDef, tag: i64) -> bool {
    item.item_type == 7 && item.tag == tag
}

/// `inventory` projection (q3-source.ts): held (usable) and
/// persistent rows with class/pickup names become `q3:<class>`
/// entries; rows without names drop out.
pub fn q3_selected_inventory(
    items: &[Q3SelectedItemDef],
    holdable_item: usize,
    persistent_tag: i64,
) -> Vec<Q3SelectedInventoryEntry> {
    let mut out = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let held = q3_selected_inventory_held(item, index, holdable_item);
        let persistent = q3_selected_inventory_persistent(item, persistent_tag);
        if !held && !persistent {
            continue;
        }
        let (Some(class_name), Some(pickup_name)) = (&item.class_name, &item.pickup_name) else {
            continue;
        };
        out.push(Q3SelectedInventoryEntry {
            item: format!("q3:{class_name}"),
            label: pickup_name.clone(),
            count: 1,
            usable: held,
            icon: item.icon.clone(),
        });
    }
    out
}

/// `firingDelay` (q3-source.ts): the weapon-effects override wins;
/// otherwise the `q3WeaponDelay` kernel in `quake-movement`
/// scales by persistent/haste.
pub fn q3_selected_firing_delay(
    override_delay: Option<i64>,
    milliseconds: i32,
    persistent: i32,
    haste_active: bool,
) -> i64 {
    match override_delay {
        Some(delay) => delay,
        None => weapon_delay(milliseconds, persistent, haste_active) as i64,
    }
}

/// `speedMultiplier` (q3-source.ts): no client reads `1`; otherwise
/// the `clientSpeedMultiplier` kernel (scout/haste) in
/// `quake-content` decides.
pub fn q3_selected_speed_multiplier(has_client: bool, scout: bool, haste_active: bool) -> f64 {
    if !has_client {
        return 1.0;
    }
    client_speed_multiplier(scout, haste_active)
}

/// `Powerup.PW_SCOUT` (`supply_q2q3_pickup`): persistent tag
/// that permits armor grabs.
pub const PW_SCOUT_TAG: i64 = 10;

/// `Powerup.PW_GUARD` (`supply_q2q3_pickup`): persistent tag that
/// permits armor grabs.
pub const PW_GUARD_TAG: i64 = 11;

/// `pickupAllowed` (q3-source.ts): owns-equipment source; a
/// protection/regular offer on a missionpack client with a
/// scout/guard persistent requires the armor grab gate, any other
/// shape is allowed.
pub fn q3_selected_pickup_allowed(
    owns_equipment: bool,
    is_protection_regular: bool,
    has_client: bool,
    is_missionpack_product: bool,
    is_missionpack_inventory: bool,
    persistent_tag: i64,
    armor_grabbable: bool,
) -> bool {
    if !owns_equipment {
        return true;
    }
    if !is_protection_regular {
        return true;
    }
    if !has_client || !is_missionpack_product {
        return true;
    }
    if !is_missionpack_inventory {
        return true;
    }
    if persistent_tag != PW_SCOUT_TAG && persistent_tag != PW_GUARD_TAG {
        return true;
    }
    armor_grabbable
}

/// `takePickup` admission (q3-source.ts
/// `SourcePickupAdmission`): `native` keeps the host path,
/// `rejected` drops the offer, `picked` needs the host pickup legs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3SelectedPickupAdmission {
    Native,
    Rejected,
}

/// `takePickup` first-leg gate (q3-source.ts): outside source-owned
/// equipment or outside holdable/persistent types the offer stays
/// native.
pub fn q3_selected_take_pickup_native(owns_equipment: bool, item_type: i64) -> bool {
    !owns_equipment || (item_type != 6 && item_type != 7)
}

/// `takePickup` rejection gate (q3-source.ts): a found item with a
/// live actor, a live item actor, a grabbable state and a projected
/// pickup passes; any missing leg rejects. The host then runs
/// `pickupHoldable`/`pickupPersistentPowerup` for `picked`.
pub fn q3_selected_take_pickup_rejected(
    item_found: bool,
    actor_resolves: bool,
    item_live: bool,
    grabbable: bool,
    projected: bool,
) -> bool {
    !item_found || !actor_resolves || !item_live || !grabbable || !projected
}

/// `returnPersistent` target (q3-source.ts `returnPersistent` and
/// the release/`died`/`close` legs): in-use pickups owned by the
/// source return natively; foreign ones go through the host. Not
/// in use, the leg is skipped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3SelectedReturnTarget {
    Skip,
    ReturnNative,
    HostReturn,
}

/// `returnPersistent` dispatch (q3-source.ts): pick the return
/// channel for one tossed pickup.
pub fn q3_selected_return_target(in_use: bool, owns: bool) -> Q3SelectedReturnTarget {
    if !in_use {
        Q3SelectedReturnTarget::Skip
    } else if owns {
        Q3SelectedReturnTarget::ReturnNative
    } else {
        Q3SelectedReturnTarget::HostReturn
    }
}

/// `giveHoldable` name gate (q3-source.ts): case-insensitive
/// class/pickup-name match over holdable definitions. Returns the
/// matching index, if any.
pub fn q3_selected_give_holdable_lookup(name: &str, items: &[Q3SelectedItemDef]) -> Option<usize> {
    if !name.is_empty() {
        for (index, item) in items.iter().enumerate() {
            if item.item_type != 6 {
                continue;
            }
            let by_class = item
                .class_name
                .as_deref()
                .is_some_and(|class| class.eq_ignore_ascii_case(name));
            let by_pickup = item
                .pickup_name
                .as_deref()
                .is_some_and(|pickup| pickup.eq_ignore_ascii_case(name));
            if by_class || by_pickup {
                return Some(index);
            }
        }
    }
    None
}

/// `fire` event id (q3-source.ts `fire`): the source weapon
/// event `EV_FIRE_WEAPON` published before `weapons.fire` runs.
pub const Q3_SELECTED_EV_FIRE_WEAPON: i64 = 23;

/// `useHoldable` product gate (q3-source.ts): baseq3 runs
/// without the portal service; missionpack requires it.
pub fn q3_selected_use_holdable_needs_portal(product: &str) -> bool {
    product == "missionpack"
}

/// `useHoldable` portal gate (q3-source.ts): a missionpack call
/// without the portal service fails closed.
pub fn q3_selected_use_holdable_portal_ok(product: &str, has_portal: bool) -> Result<(), String> {
    if q3_selected_use_holdable_needs_portal(product) && !has_portal {
        return Err("Missionpack holdable has no portal service".to_string());
    }
    Ok(())
}

/// Presented configstring slot (q3-source.ts `refresh`,
/// release and `close` legs): client presentation lives at
/// `544 + slot`.
pub fn q3_selected_configstring_index(slot: usize) -> usize {
    544 + slot
}

/// `refresh` pose projection (q3-source.ts `refresh`): the
/// destination pose written into the source client. The
/// presented-configstring rebuild and effects publish legs are
/// `presented_client_stale` and `Q3SelectedClientCache::publish_client`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SelectedPoseWrite {
    pub view_angles: Vec3,
    pub view_height: f64,
    pub session_team: i64,
    pub max_health: i64,
    pub pers_team: i64,
    pub max_health_stat: i64,
    pub quad_until: i64,
    pub haste_until: i64,
}

/// `refresh` pose projection (q3-source.ts): apply the pose to the
/// client fields.
pub fn q3_selected_pose_write(pose: &Q3SelectedClientPose) -> Q3SelectedPoseWrite {
    Q3SelectedPoseWrite {
        view_angles: pose.angles,
        view_height: pose.view_height,
        session_team: pose.team,
        max_health: pose.max_health,
        pers_team: pose.team,
        max_health_stat: pose.max_health,
        quad_until: pose.quad_until,
        haste_until: pose.haste_until,
    }
}

/// `capture` version (q3-source.ts `capture`): the checkpoint
/// version written with the save.
pub fn q3_selected_capture_version() -> i64 {
    1
}

/// `restore` provider verbatim check (q3-source.ts `restore`):
/// the saved provider must equal the host provider.
pub fn q3_selected_restore_provider_ok(saved: &str, current: &str) -> Result<(), String> {
    if saved == current {
        Ok(())
    } else {
        Err(format!("Saved Q3 equipment provider changed: {saved}"))
    }
}

/// `restore` product verbatim check (q3-source.ts `restore`): the
/// saved product (missing reads as missionpack) must equal the
/// host product.
pub fn q3_selected_restore_product_ok(saved: Option<&str>, current: &str) -> Result<(), String> {
    let saved = saved.unwrap_or("missionpack");
    if saved == current {
        Ok(())
    } else {
        Err("Saved Q3 equipment product changed".to_string())
    }
}

/// `restoreLegacy` gate (q3-source.ts `restoreLegacy`): baseq3
/// product with an unused source owner (depth zero, no
/// projections, none executing). The per-client
/// product/provider/kind checks and the `restoreLegacyQ3Source`
/// graph transfer stay host-side over the
/// `quake-content` save kernels.
pub fn q3_selected_restore_legacy_gate(
    product: &str,
    depth_zero: bool,
    projected_empty: bool,
    executing_empty: bool,
) -> Result<(), String> {
    if product != "baseq3" || !depth_zero || !projected_empty || !executing_empty {
        return Err("Legacy Q3 restore requires an unused base source owner".to_string());
    }
    Ok(())
}

/// `Powerup.PW_NONE`: the empty persistent tag baseq3 reads back.
pub const PW_NONE_TAG: i64 = 0;

/// `equipment` persistent tag (q3-source.ts `equipment`): baseq3
/// always reads `PW_NONE`; missionpack reads the held item tag.
/// `item_tag` is the `itemAt(product, persistentPowerup).tag` read.
pub fn q3_selected_persistent_tag(product: &str, item_tag: i64) -> i64 {
    if product == "baseq3" {
        PW_NONE_TAG
    } else {
        item_tag
    }
}

/// `motion` retired gate (q3-source.ts `motion`): no native record
/// or a foreign owner fails with the motion error.
pub fn q3_selected_motion_gate(has_record: bool, owns: bool) -> Result<(), String> {
    if !has_record || !owns {
        return Err("Selected Q3 motion actor is retired".to_string());
    }
    Ok(())
}

/// `collision` retired gate (q3-source.ts `collision`): no native
/// record or a foreign owner fails with the collision error.
pub fn q3_selected_collision_gate(has_record: bool, owns: bool) -> Result<(), String> {
    if !has_record || !owns {
        return Err("Selected Q3 collision actor is retired".to_string());
    }
    Ok(())
}

/// `refresh` trajectory write (q3-source.ts `refresh`): the
/// stationary projection written over a moved pos/apos. `base` is
/// the body origin/angles just read.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SelectedTrajectoryWrite {
    pub kind: String,
    pub time: i64,
    pub duration: i64,
    pub base: Vec3,
    pub delta: Vec3,
}

/// `refresh` trajectory leg (q3-source.ts `refresh`): a
/// non-stationary trajectory, or one whose base moved away from
/// the live body vector, is replaced with a stationary one at the
/// body vector. Returns the replacement when a rewrite is needed.
pub fn q3_selected_refresh_trajectory(
    is_stationary: bool,
    base: &Vec3,
    live: Vec3,
) -> Option<Q3SelectedTrajectoryWrite> {
    if is_stationary && same_vector(base, &live) {
        None
    } else {
        Some(Q3SelectedTrajectoryWrite {
            kind: "stationary".to_string(),
            time: 0,
            duration: 0,
            base: live,
            delta: Vec3::default(),
        })
    }
}

/// `died` gate (q3-source.ts `died`): the persistent return runs
/// only when the dead actor still has a source client.
pub fn q3_selected_died_needed(has_client: bool) -> bool {
    has_client
}

/// `respawn` carry-over (q3-source.ts `respawn`): the `persistant`
/// entries, `eventSequence` and `ping` that survive the fresh
/// `GameClient` merge, plus the slot written into `ps.clientNum`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SelectedRespawnCarry {
    pub persistant: Vec<(usize, i64)>,
    pub event_sequence: i64,
    pub ping: i64,
    pub client_num: i64,
}

/// `respawn` gate (q3-source.ts `respawn`): a missing entity or
/// client skips the whole leg (no hook release, no return, no
/// merge) and returns `undefined`.
pub fn q3_selected_respawn_needed(has_entity: bool, has_client: bool) -> bool {
    has_entity && has_client
}

/// `respawn` carry-over build (q3-source.ts `respawn`): the
/// preserved `persistant` entries and ping fields with the slot
/// assigned to `ps.clientNum`.
pub fn q3_selected_respawn_carry(
    persistant: Vec<(usize, i64)>,
    event_sequence: i64,
    ping: i64,
    client_num: i64,
) -> Q3SelectedRespawnCarry {
    Q3SelectedRespawnCarry {
        persistant,
        event_sequence,
        ping,
        client_num,
    }
}

/// `fire` state write (q3-source.ts `fire`): the entity weapon, the
/// `ps` weapon, the predictable `EV_FIRE_WEAPON` event and the
/// event time stamped before `weapons.fire` runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SelectedFireWrite {
    pub entity_weapon: i64,
    pub ps_weapon: i64,
    pub event: i64,
    pub event_time: i64,
}

/// `fire` state write (q3-source.ts `fire`): build the weapon and
/// event stamps the host applies before the weapon runtime fires.
pub fn q3_selected_fire_write(weapon: i64, now: i64) -> Q3SelectedFireWrite {
    Q3SelectedFireWrite {
        entity_weapon: weapon,
        ps_weapon: weapon,
        event: Q3_SELECTED_EV_FIRE_WEAPON,
        event_time: now,
    }
}

/// `useHoldable` event stamp (q3-source.ts `useHoldable`): the
/// predictable holdable event and the event time stamped before
/// `useQ3Holdable` runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SelectedEventWrite {
    pub event: i64,
    pub event_time: i64,
}

/// `useHoldable` event stamp (q3-source.ts `useHoldable`): build
/// the event id and time the host publishes before dispatch.
pub fn q3_selected_event_write(event: i64, now: i64) -> Q3SelectedEventWrite {
    Q3SelectedEventWrite {
        event,
        event_time: now,
    }
}

/// One `useHoldable` teleport step (q3-source.ts `teleport`
/// closure): drop carried objectives, read the spawn point,
/// teleport the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3SelectedHoldableTeleportStep {
    DropObjectives,
    SpawnPoint,
    Teleport,
}

/// `useHoldable` teleport step list (q3-source.ts `teleport`
/// closure): objectives drop before the spawn point is read, and
/// the teleport is last.
pub fn q3_selected_holdable_teleport_steps() -> [Q3SelectedHoldableTeleportStep; 3] {
    [
        Q3SelectedHoldableTeleportStep::DropObjectives,
        Q3SelectedHoldableTeleportStep::SpawnPoint,
        Q3SelectedHoldableTeleportStep::Teleport,
    ]
}

/// `step` think leg (q3-source.ts `step`): the think runs only
/// for a present entity whose events are active and whose missile
/// leg did not run.
pub fn q3_selected_step_think_needed(
    entity_present: bool,
    expire_active: bool,
    missiles_ran: bool,
) -> bool {
    entity_present && expire_active && !missiles_ran
}

/// One `capture` published entry (q3-source.ts `capture`):
/// `actor` is the saved actor id, `event`/`time` the last
/// published pair.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SelectedCaptureEntry {
    pub actor: ActorId,
    pub event: i64,
    pub time: i64,
}

/// `capture` envelope (q3-source.ts `capture`): the save header
/// around the `captureQ3Graph`/bridge/missile/portal kernels and
/// the `random.seed` snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SelectedCaptureEnvelope {
    pub version: i64,
    pub provider: String,
    pub product: String,
    pub random_seed: i64,
    pub published: Vec<Q3SelectedCaptureEntry>,
}

/// `capture` envelope build (q3-source.ts `capture`): version 1
/// with the host provider/product and the published snapshot in
/// iteration order.
pub fn q3_selected_capture_envelope(
    provider: &str,
    product: &str,
    random_seed: i64,
    published: Vec<Q3SelectedCaptureEntry>,
) -> Q3SelectedCaptureEnvelope {
    Q3SelectedCaptureEnvelope {
        version: q3_selected_capture_version(),
        provider: provider.to_string(),
        product: product.to_string(),
        random_seed,
        published,
    }
}

/// `restore` published dedup (q3-source.ts `restore`): a second
/// saved event for one actor fails closed.
pub fn q3_selected_restore_published_ok(seen: bool) -> Result<(), String> {
    if seen {
        Err("Duplicate published source event".to_string())
    } else {
        Ok(())
    }
}

/// `restore` ownership rebuild action (q3-source.ts `restore`):
/// a borrowed player binds its projection again, an owned one
/// re-tracks for execution, the world actor on slot 1022 and
/// actor-less records skip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3SelectedRebuildAction {
    Skip,
    BindProjection,
    Track,
}

/// `restore` ownership rebuild dispatch (q3-source.ts `restore`):
/// pick the rebuild action for one captured ownership record.
pub fn q3_selected_rebuild_action(
    has_actor: bool,
    borrowed: bool,
    slot: usize,
) -> Q3SelectedRebuildAction {
    if !has_actor {
        return Q3SelectedRebuildAction::Skip;
    }
    if borrowed {
        if slot == Q3_WORLD_SLOT {
            Q3SelectedRebuildAction::Skip
        } else {
            Q3SelectedRebuildAction::BindProjection
        }
    } else {
        Q3SelectedRebuildAction::Track
    }
}

/// `restoreLegacy` per-client arsenal check (q3-source.ts
/// `restoreLegacy`): baseq3 runtime product, this provider, and a
/// Q3 arsenal state.
pub fn q3_selected_restore_legacy_client_ok(
    runtime_product: &str,
    arsenal_provider: &str,
    arsenal_kind: &str,
    current_provider: &str,
) -> Result<(), String> {
    if runtime_product != "baseq3" || arsenal_provider != current_provider || arsenal_kind != "q3" {
        return Err("Legacy Q3 player arsenal differs from its source".to_string());
    }
    Ok(())
}

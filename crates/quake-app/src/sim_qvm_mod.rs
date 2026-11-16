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

use quake_contracts::identity::{ActorId, OwnedActor, ProviderId};
use quake_contracts::math::Vec3;
use quake_contracts::mods::{mod_instance_provider, same_mod_identity, ModIdentity, ModSelection};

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
}

/// Per-actor effects cache (`Q3SelectedSource.clientEffects`).
pub struct Q3SelectedClientCache {
    effects: HashMap<OwnedActor, Q3SelectedClientEffects>,
    presented: Vec<Option<PresentedClient>>,
    closed: bool,
}

impl Q3SelectedClientCache {
    /// Empty cache for a source with `max_clients` presented slots.
    pub fn new(max_clients: usize) -> Self {
        Q3SelectedClientCache {
            effects: HashMap::new(),
            presented: vec![None; max_clients],
            closed: false,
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

    /// Close the source.
    pub fn close(&mut self) {
        self.closed = true;
    }

    /// Whether the source is active.
    pub fn active(&self) -> bool {
        !self.closed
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
        _ => Err(format!("Selected Q3 arsenal has an unsupported product: {product}")),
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
    if primary_equipment { "primary" } else { "source" }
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
        attack: qvm_q2_attack_gate(available, application_present, decision_reached, buttons, primary_selected),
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
    if active { application_buttons } else { application_buttons & !1 }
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
pub fn qvm_weapon_frame_kind(
    family_is_q1: bool,
    has_q2_source: bool,
) -> QvmWeaponFrameKind {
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
        gauntlet_hit: qvm_weapon_gauntlet_hit(active, is_q3_arsenal, source_weapon, buttons, health),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn selection() -> ModSelection {
        ModSelection {
            product: "baseq3".to_string(),
            id: "mod-a".to_string(),
        }
    }

    fn identity() -> ModIdentity {
        ModIdentity {
            selection: selection(),
            source_provider: "p".to_string(),
            source_content: "c".to_string(),
            declaration_digest: "d".to_string(),
            modules: Vec::new(),
            providers: Vec::new(),
        }
    }

    #[test]
    fn prepares_bytecode_mod() {
        let prepared = prepare_qvm_mod(
            &selection(),
            &identity(),
            "d",
            "qagame.qvm",
            "digest",
            QvmArtifactKind::Bytecode,
            "qvm-1",
            false,
            false,
            None,
        )
        .expect("prepares");
        assert_eq!(prepared.module.artifact_path, "qagame.qvm");
    }

    #[test]
    fn rejects_missing_presentation_bytes() {
        let err = prepare_qvm_mod(
            &selection(),
            &identity(),
            "d",
            "qagame.qvm",
            "digest",
            QvmArtifactKind::Bytecode,
            "qvm-1",
            true,
            false,
            None,
        )
        .expect_err("fails");
        assert_eq!(
            err,
            "Declared QVM mod presentation requires its authored cgame bytes"
        );
    }

    #[test]
    fn effects_diffing_detects_change() {
        let before = Q3SelectedClientEffects {
            teleport_bit: 0,
            view_angles: Vec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
            delta_angles: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            pm_flags: 0,
            pm_time: 0,
            invulnerability_time: 0,
            max_health: 100,
        };
        let mut after = before.clone();
        assert!(same_effects(&before, &after));
        after.max_health = 90;
        assert!(!same_effects(&before, &after));
    }

    #[test]
    fn restored_equipment_validates_holdable_tag() {
        let saved = q3_selected_equipment(100, 0, 5, 9);
        assert!(q3_validate_restored_equipment(&saved, true, 9).is_ok());
        assert!(q3_validate_restored_equipment(&saved, true, 8).is_err());
    }

    #[test]
    fn presented_client_rebuilds_on_change() {
        let shown = PresentedClient {
            userinfo: "a".to_string(),
            team: 1,
            max_health: 100,
            wins: 0,
            losses: 0,
            team_leader: 0,
            game_type: 0,
        };
        assert!(!presented_client_stale(Some(&shown), &shown));
        let mut changed = shown.clone();
        changed.team = 2;
        assert!(presented_client_stale(Some(&shown), &changed));
    }
}

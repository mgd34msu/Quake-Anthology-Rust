// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM weapon behavior checkpoints.
//! Port of `readQvmWeaponBehaviorCheckpoint` from
//! `src/app/bootstrap/simulation/qvm-weapon-behavior.ts`, plus the
//! `QvmWeaponTarget` / `QvmWeaponBehaviorOptions` data shapes and the
//! pure `QvmWeaponBehaviorSource` host kernels from the same file.
//! The live QVM host itself (guest module execution, cvars, commands,
//! file syscalls, the actor/body/scene registries and the
//! bindings/instances maps) stays host-bound with `quake-guest`, which
//! this crate does not depend on.

use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3;
use quake_contracts::weapon_behaviors::{
    same_weapon_behavior, WeaponBehaviorCallback, WeaponBehaviorDefinition, WeaponBehaviorLaunch,
};
use quake_contracts::world::BodyState;

use crate::execution::{read_guest, GuestCheckpoint};
use crate::save_image::SavedActorId;
use crate::save_value::{SaveFormatError, SaveReader};
use crate::weapon_behavior_definition::read_weapon_behavior_definition;

/// QVM weapon behavior binding.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmWeaponBinding {
    pub actor: SavedActorId,
    pub pointer: i64,
    pub kind: String,
}

/// Retired QVM weapon trajectory.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmRetiredTrajectory {
    pub actor: SavedActorId,
    pub origin: (f64, f64, f64),
    pub velocity: (f64, f64, f64),
    pub angles: (f64, f64, f64),
}

/// QVM weapon behavior checkpoint.
#[derive(Clone, Debug)]
pub struct QvmWeaponBehaviorCheckpoint {
    pub version: i64,
    pub definition: WeaponBehaviorDefinition,
    pub module: GuestCheckpoint,
    pub profile_digest: String,
    pub activated: Vec<SavedActorId>,
    pub bindings: Vec<QvmWeaponBinding>,
    pub retired: Vec<QvmRetiredTrajectory>,
}

// ---------------------------------------------------------------------------
// `QvmWeaponTarget` / `QvmWeaponBehaviorOptions` data shapes and pure
// `QvmWeaponBehaviorSource` host kernels from
// `src/app/bootstrap/simulation/qvm-weapon-behavior.ts`
// ---------------------------------------------------------------------------

/// QVM weapon target team (`"free" | "red" | "blue" | "spectator"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmWeaponTeam {
    Free,
    Red,
    Blue,
    Spectator,
}

impl QvmWeaponTeam {
    pub fn as_str(self) -> &'static str {
        match self {
            QvmWeaponTeam::Free => "free",
            QvmWeaponTeam::Red => "red",
            QvmWeaponTeam::Blue => "blue",
            QvmWeaponTeam::Spectator => "spectator",
        }
    }
}

/// `mirror` team word (`ps` offset 260): free 0, red 1, blue 2,
/// spectator 3.
pub fn qvm_weapon_team_index(team: QvmWeaponTeam) -> i32 {
    match team {
        QvmWeaponTeam::Free => 0,
        QvmWeaponTeam::Red => 1,
        QvmWeaponTeam::Blue => 2,
        QvmWeaponTeam::Spectator => 3,
    }
}

/// QVM weapon target kind (`{ kind: "actor" }` / `{ kind: "player" }`).
#[derive(Clone, Debug, PartialEq)]
pub enum QvmWeaponTargetKind {
    Actor,
    Player {
        userinfo: String,
        team: QvmWeaponTeam,
    },
}

/// `QvmWeaponTarget`: one session actor mirrored into the source VM.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmWeaponTarget {
    pub actor: ActorId,
    pub body: BodyState,
    pub health: f64,
    pub kind: QvmWeaponTargetKind,
}

/// Validate the target field combination the TS union enforces.
pub fn validate_qvm_weapon_target(target: &QvmWeaponTarget) -> Result<(), String> {
    if let QvmWeaponTargetKind::Player { userinfo, .. } = &target.kind {
        if userinfo.is_empty() {
            return Err("QVM weapon player target requires userinfo".to_string());
        }
    }
    if !target.health.is_finite() {
        return Err("QVM weapon target health must be finite".to_string());
    }
    Ok(())
}

/// `QvmWeaponBehaviorOptions`: the host-supplied configuration of the
/// QVM weapon behavior source. The remaining `QvmWeaponBehaviorOptions`
/// fields (`artifact` module bytes, `mounts`, `scene`, `context`,
/// `realTime`) and the `targets` / `print` / `assertCurrent` callbacks
/// are live host objects that only exist with the QVM runtime; they
/// stay host-bound with `quake-guest`. The constructor host cvars
/// (`g_log` etc.) are already ported in `quake-app`
/// (`qvm_weapon_host_cvars`); the calendar requirement and the
/// `targets()` team shaping stay in the app host.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmWeaponBehaviorOptions {
    pub definition: WeaponBehaviorDefinition,
    pub seed: i64,
    pub entity_text: String,
    pub mode: String,
    pub team_mode: bool,
    pub abi_profile: String,
}

/// `attach` fire-start offset (`shooter + startOffset` argument):
/// `q3-modern` uses 488, any other profile uses 476. A missing
/// `abiProfile` defaults to `q3-modern` in TS, so callers pass
/// `"q3-modern"` explicitly.
pub fn qvm_weapon_start_offset(abi_profile: &str) -> i64 {
    if abi_profile == "q3-modern" {
        488
    } else {
        476
    }
}

/// `mirror` client allocation kernel: the first unoccupied client slot
/// in `0..64`; `None` when the source is at capacity.
pub fn qvm_weapon_free_client_slot(used: &[i64]) -> Option<i64> {
    (0..64).find(|slot| !used.contains(slot))
}

/// `attach` firing-direction kernel: the normalized launch velocity,
/// or `None` when the launch carries no usable projectile direction.
/// Mirrors the `!(length > 0)` throw in TS.
pub fn qvm_weapon_direction(velocity: Vec3) -> Option<Vec3> {
    let x = f64::from(velocity.x);
    let y = f64::from(velocity.y);
    let z = f64::from(velocity.z);
    let length = (x * x + y * y + z * z).sqrt();
    if length <= 0.0 || length.is_nan() {
        return None;
    }
    Some(Vec3 {
        x: (x / length) as f32,
        y: (y / length) as f32,
        z: (z / length) as f32,
    })
}

/// `setTime` validation kernel: returns the guest milliseconds for a
/// monotonic source time. Rejects non-finite times, times earlier
/// than the current source time, and times whose milliseconds exceed
/// `0x7fffffff`.
pub fn qvm_weapon_source_milliseconds(current: f64, next: f64) -> Result<i64, String> {
    if !next.is_finite() || next < current {
        return Err("Invalid QVM weapon source time".to_string());
    }
    let milliseconds = (next * 1000.0).round() as i64;
    if milliseconds > 0x7fff_ffff {
        return Err("Invalid QVM weapon source time".to_string());
    }
    Ok(milliseconds)
}

/// `QvmWeaponBehaviorSource.restore` validation kernel: the checkpoint
/// version, definition identity and profile-digest rules. `resolve`
/// maps a saved actor to its live identity. Guest-live pointer and
/// client-ownership checks (`slot` / `live` / `userinfo`) stay
/// host-bound with the QVM runtime; this covers the save-verifiable
/// remainder the TS static restore enforces before touching the
/// guest module.
pub fn validate_qvm_weapon_restore(
    checkpoint: &QvmWeaponBehaviorCheckpoint,
    expected: &WeaponBehaviorDefinition,
    profile_digest: &str,
    resolve: &dyn Fn(&SavedActorId) -> Option<ActorId>,
) -> Result<(), String> {
    if checkpoint.version != 1
        || !same_weapon_behavior(&checkpoint.definition, expected)
        || checkpoint.profile_digest != profile_digest
    {
        return Err(
            "Saved QVM weapon profile differs from the selected artifact declaration".to_string(),
        );
    }
    let mut bound_actors: Vec<ActorId> = Vec::new();
    let mut bound_pointers: Vec<i64> = Vec::new();
    for binding in &checkpoint.bindings {
        let actor = resolve(&binding.actor)
            .ok_or_else(|| "Saved QVM weapon refers to a missing shared actor".to_string())?;
        if bound_actors.contains(&actor) || bound_pointers.contains(&binding.pointer) {
            return Err("Invalid saved QVM weapon actor binding".to_string());
        }
        bound_actors.push(actor);
        bound_pointers.push(binding.pointer);
    }
    let mut seen_actors: Vec<ActorId> = bound_actors.clone();
    for row in &checkpoint.retired {
        let actor = resolve(&row.actor)
            .ok_or_else(|| "Saved QVM weapon refers to a missing shared actor".to_string())?;
        if seen_actors.contains(&actor) {
            return Err("Duplicate saved QVM weapon actor".to_string());
        }
        seen_actors.push(actor);
    }
    let mut activated_actors: Vec<ActorId> = Vec::new();
    for saved in &checkpoint.activated {
        let actor = resolve(saved)
            .ok_or_else(|| "Saved QVM weapon refers to a missing shared actor".to_string())?;
        if !bound_actors.contains(&actor) || activated_actors.contains(&actor) {
            return Err("Invalid saved weapon activation".to_string());
        }
        activated_actors.push(actor);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Remaining `QvmWeaponBehaviorSource` portable kernels from
// `src/app/bootstrap/simulation/qvm-weapon-behavior.ts`: source
// guards, `mirror` gates, `attach` gates, `instance` gates, the
// `refreshTargets` staleness rule and the guest-host checkpoint
// identity. Guest-memory legs (slots, pointers, entity fields,
// module calls, userinfo) stay host-bound with `quake-guest`.
// ---------------------------------------------------------------------------

/// `hostState.checkpoint` format tag (`"q3:weapon-host"`).
pub const QVM_WEAPON_HOST_CHECKPOINT_FORMAT: &str = "q3:weapon-host";

/// Guest entity `eType` of a missile (`ET_MISSILE`); `attach` and
/// `instance.step` treat any other type as no longer a projectile.
pub const QVM_WEAPON_MISSILE_ETYPE: i64 = 3;

/// `hostState.restore` identity check: the format tag must match
/// and the checkpoint must carry no random/callback state. The
/// `version`/`mode`/`teamMode` literal checks are `SaveReader`
/// literals on the host-owned checkpoint bytes.
pub fn validate_qvm_weapon_host_checkpoint(
    format: &str,
    random_count: usize,
    callback_count: usize,
) -> Result<(), String> {
    if format != QVM_WEAPON_HOST_CHECKPOINT_FORMAT || random_count != 0 || callback_count != 0 {
        return Err("Invalid QVM weapon host checkpoint".to_string());
    }
    Ok(())
}

/// `hostState.restore` source-time check: finite and non-negative.
pub fn qvm_weapon_host_restore_time(time: f64) -> Result<f64, String> {
    if !time.is_finite() || time < 0.0 {
        return Err("invalid source time".to_string());
    }
    Ok(time)
}

/// `host` `milliseconds()` and the `getUserCommand` `serverTime`:
/// `Math.round(time * 1000)`. Identical to Rust rounding for the
/// non-negative times the source guarantees.
pub fn qvm_weapon_server_time_milliseconds(time: f64) -> i64 {
    (time * 1000.0).round() as i64
}

/// `QvmWeaponBehaviorSource.current` closed leg.
pub fn validate_qvm_weapon_source_open(closed: bool) -> Result<(), String> {
    if closed {
        return Err("QVM weapon source is closed".to_string());
    }
    Ok(())
}

/// `operation` idle guard.
pub fn validate_qvm_weapon_operation_idle(ready: bool, busy: bool) -> Result<(), String> {
    if !ready || busy {
        return Err("QVM weapon source is unready or already executing".to_string());
    }
    Ok(())
}

/// `checkpoint` idle guard.
pub fn validate_qvm_weapon_checkpoint_idle(ready: bool, busy: bool) -> Result<(), String> {
    if busy || !ready {
        return Err("QVM weapon checkpoint requires an idle initialized source".to_string());
    }
    Ok(())
}

/// `mirror` team gate: spectators always mirror; in team mode any
/// non-free team mirrors, otherwise only `free` mirrors.
pub fn qvm_weapon_team_mode_allows(team: QvmWeaponTeam, team_mode: bool) -> bool {
    team == QvmWeaponTeam::Spectator || ((team == QvmWeaponTeam::Free) != team_mode)
}

/// `mirror` target lookup: the shared actor must be among the
/// live targets.
pub fn qvm_weapon_mirror_target<'a>(
    targets: &'a [QvmWeaponTarget],
    actor: &ActorId,
) -> Result<&'a QvmWeaponTarget, String> {
    targets
        .iter()
        .find(|target| &target.actor == actor)
        .ok_or_else(|| "QVM weapon query refers to an unavailable shared actor".to_string())
}

/// `mirror` player re-mirror: the binding must stay a client.
pub fn validate_qvm_weapon_client_binding(is_client: bool) -> Result<(), String> {
    if !is_client {
        return Err("QVM mirrored actor changed client ownership".to_string());
    }
    Ok(())
}

/// `mirror` client-capacity error (the `None` leg of
/// [`qvm_weapon_free_client_slot`]).
pub fn qvm_weapon_client_capacity_error() -> &'static str {
    "QVM weapon source exhausted its admitted client capacity"
}

/// `attach` firing-direction error (the `None` leg of
/// [`qvm_weapon_direction`]).
pub fn qvm_weapon_direction_error() -> &'static str {
    "QVM source firing requires a projectile direction"
}

/// One live `Binding` row of the QVM weapon behavior source;
/// only the projectile marker is needed for the portable
/// `refreshTargets` staleness rule.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmWeaponLiveBinding {
    pub actor: ActorId,
    pub is_projectile: bool,
}

/// `refreshTargets` release leg: every non-projectile binding
/// whose actor left the live target set is released; projectile
/// bindings are never released by refresh.
pub fn qvm_weapon_refresh_releases(
    bound: &[QvmWeaponLiveBinding],
    target_actors: &[ActorId],
) -> Vec<ActorId> {
    bound
        .iter()
        .filter(|binding| !binding.is_projectile && !target_actors.contains(&binding.actor))
        .map(|binding| binding.actor.clone())
        .collect()
}

/// `attach` role/ownership gate.
pub fn validate_qvm_weapon_launch(
    launch: &WeaponBehaviorLaunch,
    definition: &WeaponBehaviorDefinition,
    projectile_bound: bool,
) -> Result<(), String> {
    if launch.role.name() != definition.role || projectile_bound {
        return Err("QVM weapon launch role or ownership differs".to_string());
    }
    Ok(())
}

/// `attach` activation gate: a declared `activate` callback must
/// be a QVM callback; returns its instruction index.
pub fn qvm_weapon_activate_instruction(
    definition: &WeaponBehaviorDefinition,
) -> Result<Option<i64>, String> {
    match &definition.activate {
        None => Ok(None),
        Some(WeaponBehaviorCallback::Qvm {
            instruction_index, ..
        }) => Ok(Some(*instruction_index)),
        Some(_) => Err("Invalid QVM activation identity".to_string()),
    }
}

/// `attach` fire gate: the `fire` callback must be a QVM
/// callback; returns its instruction index.
pub fn qvm_weapon_fire_instruction(definition: &WeaponBehaviorDefinition) -> Result<i64, String> {
    match &definition.fire {
        WeaponBehaviorCallback::Qvm {
            instruction_index, ..
        } => Ok(*instruction_index),
        _ => Err("Invalid QVM fire identity".to_string()),
    }
}

/// `attach` fire-result gate: the returned entity must be live,
/// missile-typed and not already bound.
pub fn validate_qvm_weapon_fire_result(
    live: bool,
    entity_type: i64,
    already_bound: bool,
) -> Result<(), String> {
    if !live || entity_type != QVM_WEAPON_MISSILE_ETYPE || already_bound {
        return Err("QVM fire did not return a new owned missile".to_string());
    }
    Ok(())
}

/// `instance` creation gates: one live instance per projectile,
/// and an initial trajectory exists (a retired row, or a live
/// projectile binding) without a non-projectile binding
/// shadowing it.
pub fn validate_qvm_weapon_instance_binding(
    already_live: bool,
    has_retired: bool,
    binding_is_projectile: Option<bool>,
) -> Result<(), String> {
    if already_live {
        return Err("QVM projectile already has an instance".to_string());
    }
    let has_initial = has_retired || binding_is_projectile.is_some();
    if !has_initial || binding_is_projectile == Some(false) {
        return Err("No retained QVM trajectory projectile".to_string());
    }
    Ok(())
}

/// `instance.step` closed/generation guard.
pub fn validate_qvm_weapon_instance_step(
    closed: bool,
    generation_matches: bool,
) -> Result<(), String> {
    if closed || !generation_matches {
        return Err("QVM trajectory instance is closed".to_string());
    }
    Ok(())
}

/// `instance.step` think-due kernel: the guest `nextthink`
/// (milliseconds) must be positive and have landed by the step
/// time; otherwise the step returns no update.
pub fn qvm_weapon_think_due(nextthink_milliseconds: i64, time_seconds: f64) -> bool {
    nextthink_milliseconds > 0 && nextthink_milliseconds <= (time_seconds * 1000.0).round() as i64
}

/// `readQvmWeaponBehaviorCheckpoint`.
pub fn read_qvm_weapon_behavior_checkpoint(
    reader: &SaveReader<'_>,
    expected: &WeaponBehaviorDefinition,
) -> Result<QvmWeaponBehaviorCheckpoint, SaveFormatError> {
    let module_reader = reader.field("module")?;
    let module = read_guest(&module_reader)?;
    if !matches!(module, GuestCheckpoint::Qvm { .. }) {
        return module_reader.fail("expected QVM checkpoint");
    }
    let profile = reader.field("profileDigest")?;
    let profile_digest = profile.string()?;
    let valid = profile_digest.len() == 64
        && profile_digest
            .chars()
            .all(|digit| digit.is_ascii_digit() || ('a'..='f').contains(&digit));
    if !valid {
        return profile.fail("invalid profile digest");
    }
    Ok(QvmWeaponBehaviorCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        definition: read_weapon_behavior_definition(&reader.field("definition")?, expected)?,
        module,
        profile_digest,
        activated: reader
            .field("activated")?
            .list(|actor| crate::q1_foundation::read_saved_actor(&actor))?,
        bindings: reader.field("bindings")?.list(|row| {
            Ok(QvmWeaponBinding {
                actor: crate::q1_foundation::read_saved_actor(&row.field("actor")?)?,
                pointer: row.field("pointer")?.integer(1)?,
                kind: row
                    .field("kind")?
                    .choice(&["target", "client", "projectile"])?,
            })
        })?,
        retired: reader.field("retired")?.list(|row| {
            let trajectory = row.field("trajectory")?;
            Ok(QvmRetiredTrajectory {
                actor: crate::q1_foundation::read_saved_actor(&row.field("actor")?)?,
                origin: crate::save_profiles::read_vector(&trajectory.field("origin")?)?,
                velocity: crate::save_profiles::read_vector(&trajectory.field("velocity")?)?,
                angles: crate::save_profiles::read_vector(&trajectory.field("angles")?)?,
            })
        })?,
    })
}

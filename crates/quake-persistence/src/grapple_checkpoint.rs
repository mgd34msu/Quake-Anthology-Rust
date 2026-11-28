// SPDX-License-Identifier: GPL-2.0-or-later
//! Grapple runtime checkpoint.
//! Port of `readGrappleRuntimeCheckpoint` from
//! `src/app/bootstrap/simulation/grapple-checkpoint.ts`, plus the
//! `QvmGrappleTarget` / `QvmGrappleDamage` / `QvmGrappleSourceOptions`
//! data shapes and the pure `QvmGrappleSource` host kernels from
//! `src/app/bootstrap/simulation/qvm-grapple-source.ts`. The live QVM
//! host itself (guest module execution, cvars, commands, file
//! syscalls, the actor/body/scene registries and the
//! bindings/tethers maps) stays host-bound with `quake-guest`, which
//! this crate does not depend on.

use quake_contracts::identity::{ActorId, ProviderId};
use quake_contracts::math::Vec3;
use quake_contracts::world::BodyState;

use crate::execution::{read_guest, GuestCheckpoint};
use crate::q1_foundation::{read_q1_foundation_checkpoint, read_saved_actor};
use crate::q2_foundation::read_q2_foundation_checkpoint;
use crate::qvm_grapple::QvmGrappleDefinition;
use crate::save_image::SavedActorId;
use crate::save_profiles::read_random;
use crate::save_value::{vector, SaveFormatError, SaveReader};
use crate::weapon_slot_checkpoints::{read_grapple_weapon_state, GrappleWeaponState};

/// Grapple control entry.
#[derive(Clone, Debug, PartialEq)]
pub struct GrappleControl {
    pub actor: SavedActorId,
    pub held: bool,
    pub jump: bool,
    pub teleport_bit: Option<i64>,
    pub pressed: bool,
    pub released: bool,
    pub previous_velocity: (f64, f64, f64),
    pub prediction_suppressed: bool,
}

/// Weapon animation entry.
#[derive(Clone, Debug, PartialEq)]
pub struct GrappleWeaponAnimation {
    pub actor: SavedActorId,
    pub state: GrappleWeaponState,
    pub next_frame_at: f64,
    pub kick_origin: (f64, f64, f64),
    pub kick_pitch: f64,
}

/// Q2 grapple state (CTF).
#[derive(Clone, Debug, PartialEq)]
pub struct CtfGrappleState {
    pub grapple: Option<SavedActorId>,
    pub grapple_state: String,
    pub grapple_release_time: f64,
    pub grapple_no_knockback: Option<bool>,
}

/// Q2 LMCTF hook state.
#[derive(Clone, Debug, PartialEq)]
pub struct LmctfHookState {
    pub hook: Option<SavedActorId>,
    pub hook_state: i64,
    pub hook_length: f64,
    pub hook_held: bool,
}

/// Grapple source.
#[derive(Clone, Debug)]
pub enum GrappleSource {
    Q1Threewave {
        entities: crate::q1_foundation::Q1FoundationCheckpoint,
    },
    Q2Ctf {
        entities: crate::q2_foundation::Q2FoundationCheckpoint,
        states: Vec<(SavedActorId, CtfGrappleState)>,
    },
    Q2Lmctf {
        entities: crate::q2_foundation::Q2FoundationCheckpoint,
        states: Vec<(SavedActorId, LmctfHookState)>,
    },
    Q3Qvm {
        component: QvmGrappleSourceCheckpoint,
        holstered: Vec<SavedActorId>,
    },
}

/// QVM grapple source continuation.
#[derive(Clone, Debug)]
pub struct QvmGrappleSourceCheckpoint {
    pub version: i64,
    pub module: Option<GuestCheckpoint>,
    pub profile: String,
    pub owners: Vec<SavedActorId>,
    pub bindings: Vec<(SavedActorId, i64, bool, (f64, f64, f64))>,
    pub tethers: Vec<(SavedActorId, SavedActorId)>,
}

/// `GrappleRuntimeCheckpoint`.
#[derive(Clone, Debug)]
pub struct GrappleRuntimeCheckpoint {
    pub version: i64,
    pub random: String,
    pub weapon_animations: Vec<GrappleWeaponAnimation>,
    pub controls: Vec<GrappleControl>,
    pub source: GrappleSource,
}

/// `readQvmGrappleSourceCheckpoint` in `src/app/bootstrap/simulation/qvm-grapple-source.ts`.
pub fn read_qvm_grapple_source_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<QvmGrappleSourceCheckpoint, SaveFormatError> {
    let grapple = reader.field("grapple")?;
    let module_reader = grapple.field("module")?;
    let module = read_guest(&module_reader)?;
    let (module, profile) = match module {
        GuestCheckpoint::Qvm { .. } => {
            let profile = grapple.field("profile")?.string()?;
            (Some(module), profile)
        }
        _ => {
            return SaveReader::with_path(&serde_json::Value::Null, "module")
                .fail("Expected QVM grapple continuation");
        }
    };
    let _ = grapple.field("version")?.literal_i64(1)?;
    Ok(QvmGrappleSourceCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        module,
        profile,
        owners: grapple
            .field("owners")?
            .list(|entry| read_saved_actor(&entry))?,
        bindings: reader.field("bindings")?.list(|entry| {
            Ok((
                read_saved_actor(&entry.field("actor")?)?,
                entry.field("pointer")?.integer(1)?,
                entry.field("client")?.boolean()?,
                vector(&entry.field("origin")?)?,
            ))
        })?,
        tethers: reader.field("tethers")?.list(|entry| {
            Ok((
                read_saved_actor(&entry.field("owner")?)?,
                read_saved_actor(&entry.field("actor")?)?,
            ))
        })?,
    })
}

// ---------------------------------------------------------------------------
// QVM grapple source data and host kernels
// (`QvmGrappleTarget` / `QvmGrappleDamage` / `QvmGrappleSourceOptions`
// and the pure parts of `QvmGrappleSource` in
// `src/app/bootstrap/simulation/qvm-grapple-source.ts`)
// ---------------------------------------------------------------------------

/// Grapple target team (`"free" | "red" | "blue" | "spectator"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmGrappleTeam {
    Free,
    Red,
    Blue,
    Spectator,
}

impl QvmGrappleTeam {
    pub fn as_str(self) -> &'static str {
        match self {
            QvmGrappleTeam::Free => "free",
            QvmGrappleTeam::Red => "red",
            QvmGrappleTeam::Blue => "blue",
            QvmGrappleTeam::Spectator => "spectator",
        }
    }
}

/// `mirror` team word (`ps` offset 260).
pub fn qvm_grapple_team_index(team: QvmGrappleTeam) -> i32 {
    match team {
        QvmGrappleTeam::Free => 0,
        QvmGrappleTeam::Red => 1,
        QvmGrappleTeam::Blue => 2,
        QvmGrappleTeam::Spectator => 3,
    }
}

/// Grapple target kind (`{ kind: "actor" }` / `{ kind: "player" }`).
#[derive(Clone, Debug, PartialEq)]
pub enum QvmGrappleTargetKind {
    Actor {
        mover: bool,
    },
    Player {
        userinfo: String,
        team: QvmGrappleTeam,
        view_height: f64,
    },
}

/// `QvmGrappleTarget`: one session actor mirrored into the source VM.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmGrappleTarget {
    pub actor: ActorId,
    pub body: BodyState,
    pub health: f64,
    pub kind: QvmGrappleTargetKind,
}

/// `QvmGrappleDamage`: the damage callback's event payload.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmGrappleDamage {
    pub target: ActorId,
    pub inflictor: Option<ActorId>,
    pub attacker: Option<ActorId>,
    pub direction: Vec3,
    pub point: Vec3,
    pub amount: i32,
    pub flags: i32,
    pub method: i32,
}

/// Grapple equipment binding (`"offhand" | "slot"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmGrappleBindingKind {
    Offhand,
    Slot,
}

impl QvmGrappleBindingKind {
    pub fn as_str(self) -> &'static str {
        match self {
            QvmGrappleBindingKind::Offhand => "offhand",
            QvmGrappleBindingKind::Slot => "slot",
        }
    }
}

/// `QvmGrappleSourceOptions`: the host-supplied configuration of the
/// QVM grapple source. The remaining `QvmGrappleSourceOptions` fields
/// (`artifact` module bytes, `mounts`, `actors`, `bodies`, `scene`,
/// `context`, `realTime`) and the `targets` / `event` / `velocity` /
/// `damage` / `assertCurrent` callbacks are live host objects that only
/// exist with the QVM runtime; they stay host-bound with `quake-guest`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmGrappleSourceOptions {
    pub profile: QvmGrappleDefinition,
    pub provider: ProviderId,
    pub seed: i64,
    pub entity_text: String,
    pub binding: Option<QvmGrappleBindingKind>,
}

/// `sameTeam` callback kernel: both targets are players on the same
/// red/blue team.
pub fn qvm_grapple_same_team(first: &QvmGrappleTarget, second: &QvmGrappleTarget) -> bool {
    match (&first.kind, &second.kind) {
        (
            QvmGrappleTargetKind::Player { team: a, .. },
            QvmGrappleTargetKind::Player { team: b, .. },
        ) => {
            matches!(
                (*a, *b),
                (QvmGrappleTeam::Red, QvmGrappleTeam::Red)
                    | (QvmGrappleTeam::Blue, QvmGrappleTeam::Blue)
            )
        }
        _ => false,
    }
}

/// `mirror` player-state word (`ps` offset 4): spectators are 2, the
/// dead are 3, the living are 0.
pub fn qvm_grapple_player_state(team: QvmGrappleTeam, health: f64) -> i32 {
    if team == QvmGrappleTeam::Spectator {
        2
    } else if health <= 0.0 {
        3
    } else {
        0
    }
}

/// `mirror` contents word (`entity.r.contents`): spectators carry none,
/// the living carry `0x2000000`, the dead `0x4000000`.
pub fn qvm_grapple_contents(team: QvmGrappleTeam, health: f64) -> i32 {
    if team == QvmGrappleTeam::Spectator {
        0
    } else if health > 0.0 {
        0x2000000
    } else {
        0x4000000
    }
}

/// `mirror` entity type (`entity.s.eType`): players are 1 and movers
/// are 4; other actors are 0.
pub fn qvm_grapple_entity_type(target: &QvmGrappleTarget) -> i32 {
    match &target.kind {
        QvmGrappleTargetKind::Player { .. } => 1,
        QvmGrappleTargetKind::Actor { mover } => {
            if *mover {
                4
            } else {
                0
            }
        }
    }
}

/// `mirror` takedamage word: actors with health left take damage.
pub fn qvm_grapple_can_take_damage(health: f64) -> bool {
    health > 0.0
}

/// `QvmGrappleTarget` view height: players carry one, other actors use 0.
pub fn qvm_grapple_view_height(target: &QvmGrappleTarget) -> f64 {
    match &target.kind {
        QvmGrappleTargetKind::Player { view_height, .. } => *view_height,
        QvmGrappleTargetKind::Actor { .. } => 0.0,
    }
}

/// `actorForPointer` layout kernel: the entity slot of a guest
/// pointer. A null pointer names no slot, and slots 1022/1023 are the
/// unbound pair.
pub fn qvm_grapple_slot_for_pointer(
    pointer: i64,
    entities_word: i64,
    entity_stride: i64,
) -> Option<i64> {
    if pointer == 0 {
        return None;
    }
    let slot = (pointer - entities_word) / entity_stride;
    if slot == 1022 || slot == 1023 {
        return None;
    }
    Some(slot)
}

/// `mirror` client allocation kernel: the first unoccupied client slot
/// in `0..64`; `None` when the source is at capacity.
pub fn qvm_grapple_free_client_slot(used: &[i64]) -> Option<i64> {
    (0..64).find(|slot| !used.contains(slot))
}

/// `mirror` mover tracking kernel: the origin delta since the binding
/// was last mirrored, or `None` when the mover did not move.
pub fn qvm_grapple_mover_delta(previous_origin: Vec3, origin: Vec3) -> Option<Vec3> {
    let delta = Vec3 {
        x: origin.x - previous_origin.x,
        y: origin.y - previous_origin.y,
        z: origin.z - previous_origin.z,
    };
    if delta.x != 0.0 || delta.y != 0.0 || delta.z != 0.0 {
        Some(delta)
    } else {
        None
    }
}

/// `publish` tether body origin: the pull point while the tether
/// pulls, the hook origin otherwise.
pub fn qvm_grapple_tether_origin(pulling: bool, point: Vec3, origin: Vec3) -> Vec3 {
    if pulling {
        point
    } else {
        origin
    }
}

/// `beginFrame` hang detection: the tether point hangs within 64
/// units of the owner body (26 units below the pull point).
pub fn qvm_grapple_hanging(point: Vec3, body_origin: Vec3) -> bool {
    let dx = (point.x - body_origin.x) as f64;
    let dy = (point.y - body_origin.y) as f64;
    let dz = (point.z - body_origin.z - 26.0) as f64;
    (dx * dx + dy * dy + dz * dz).sqrt() <= 64.0
}

/// `presentations` cable start: the owner body origin raised by the
/// player view height (non-players use 0).
pub fn qvm_grapple_cable_start(origin: Vec3, view_height: f64) -> Vec3 {
    Vec3 {
        x: origin.x,
        y: origin.y,
        z: origin.z + view_height as f32,
    }
}

/// `beginFrame` event sweep kernel: an in-use entity whose free-after
/// event marker has outlived the profile lifetime is freed.
pub fn qvm_grapple_event_expired(
    inuse: i32,
    free_after_event: i32,
    milliseconds: i64,
    event_time: i64,
    lifetime_milliseconds: i64,
) -> bool {
    inuse != 0 && free_after_event != 0 && milliseconds - event_time > lifetime_milliseconds
}

/// `QvmGrappleSource` constructor default cvars (registered before the
/// profile's `initialCvars`).
pub fn qvm_grapple_default_cvars() -> &'static [(&'static str, &'static str)] {
    &[
        ("g_log", ""),
        ("cm_noCurves", "0"),
        ("cm_playerCurveClip", "1"),
        ("bot_enable", "0"),
        ("sv_maxclients", "64"),
        ("dedicated", "1"),
        ("g_gametype", "0"),
    ]
}

/// `create` scratch word: the image size rounded up to a 16-word boundary.
pub fn qvm_grapple_scratch_word(data_length: i64, literal_length: i64, bss_length: i64) -> i64 {
    ((data_length + literal_length + bss_length + 15) / 16) * 16
}

/// `create` scratch byte length: at least 64, or the profile movement size.
pub fn qvm_grapple_scratch_byte_length(movement_byte_length: i64) -> i64 {
    movement_byte_length.max(64)
}

/// `create` scratch guard: the scratch must fit below the 64 KiB VM stack
/// reserve.
pub fn qvm_grapple_scratch_fits(word: i64, byte_length: i64, allocated_data_length: i64) -> bool {
    word + byte_length <= allocated_data_length - 65536
}

/// `damage` callback health writeback: the mirrored target health truncated
/// toward zero, or 0 for a dropped target.
pub fn qvm_grapple_damage_health(target_health: Option<f64>) -> i32 {
    match target_health {
        Some(health) => health.trunc() as i32,
        None => 0,
    }
}

/// `fire` sound transition: the hook was released before and is held now.
pub fn qvm_grapple_fire_sound(previous_hook: bool, hook: bool) -> bool {
    !previous_hook && hook
}

/// `release` sound transition: the hook was held before and is released now.
pub fn qvm_grapple_release_sound(previous_hook: bool, hook: bool) -> bool {
    previous_hook && !hook
}

/// `publish` attach sound transition: a fresh pull engages (a previously
/// tethered, non-pulling hook starts pulling) while not restoring.
pub fn qvm_grapple_attach_sound(
    previous_pulling: Option<bool>,
    pulling: bool,
    restoring: bool,
) -> bool {
    pulling && previous_pulling == Some(false) && !restoring
}

/// `admit` kernel: equipment requires a mirrored source client.
pub fn qvm_grapple_admitted(is_client: bool) -> Result<(), String> {
    if is_client {
        Ok(())
    } else {
        Err("Grapple equipment requires an admitted source client".to_string())
    }
}

/// `weaponView` horizontal speed of the mirrored player state.
pub fn qvm_grapple_view_horizontal_speed(velocity_x: f64, velocity_y: f64) -> f64 {
    (velocity_x * velocity_x + velocity_y * velocity_y).sqrt()
}

/// `presentations` cable offhand flag: anything but the slot binding is
/// offhand.
pub fn qvm_grapple_offhand(binding: Option<QvmGrappleBindingKind>) -> bool {
    binding != Some(QvmGrappleBindingKind::Slot)
}

/// `QvmGrappleSource.restore` validation kernel: the checkpoint
/// version, duplicate binding (actor or pointer) and saved tether
/// rules. `resolve` maps a saved actor to its live identity and
/// owning provider; `provider` is the source's own provider id.
pub fn validate_qvm_grapple_restore(
    checkpoint: &QvmGrappleSourceCheckpoint,
    provider: &ProviderId,
    resolve: &dyn Fn(&SavedActorId) -> Option<(ActorId, String)>,
) -> Result<(), String> {
    if checkpoint.version != 1 {
        return Err("Invalid grapple source checkpoint".to_string());
    }
    let mut bound_actors: Vec<ActorId> = Vec::new();
    let mut bound_pointers: Vec<i64> = Vec::new();
    for (saved, pointer, _client, _origin) in &checkpoint.bindings {
        let (actor, _owner) = resolve(saved)
            .ok_or_else(|| "Saved grapple refers to a missing shared actor".to_string())?;
        if bound_actors.contains(&actor) || bound_pointers.contains(pointer) {
            return Err("Duplicate saved grapple binding".to_string());
        }
        bound_actors.push(actor);
        bound_pointers.push(*pointer);
    }
    let mut tether_owners: Vec<ActorId> = Vec::new();
    for (owner_saved, actor_saved) in &checkpoint.tethers {
        let (owner, _owner_provider) = resolve(owner_saved)
            .ok_or_else(|| "Saved grapple refers to a missing shared actor".to_string())?;
        let (_actor, actor_provider) =
            resolve(actor_saved).ok_or_else(|| "Invalid saved shared tether".to_string())?;
        if actor_provider != *provider || tether_owners.contains(&owner) {
            return Err("Invalid saved shared tether".to_string());
        }
        tether_owners.push(owner);
    }
    Ok(())
}

/// `readGrappleRuntimeCheckpoint`.
pub fn read_grapple_runtime_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<GrappleRuntimeCheckpoint, SaveFormatError> {
    let random_reader = reader.field("random")?;
    let random = read_random(&random_reader)?;
    let random_kind = random_reader.field("kind")?.string()?;
    let _ = random;
    if random_kind != "glibc-random" && random_kind != "q2-rerelease-mt19937" {
        return random_reader.fail("Unsupported grapple random stream");
    }
    let weapon_animations = reader.field("weaponAnimations")?.list(|entry| {
        Ok(GrappleWeaponAnimation {
            actor: read_saved_actor(&entry.field("actor")?)?,
            state: read_grapple_weapon_state(&entry.field("state")?)?,
            next_frame_at: entry.field("nextFrameAt")?.finite()?,
            kick_origin: vector(&entry.field("kickOrigin")?)?,
            kick_pitch: entry.field("kickPitch")?.finite()?,
        })
    })?;
    let controls = reader.field("controls")?.list(|entry| {
        Ok(GrappleControl {
            actor: read_saved_actor(&entry.field("actor")?)?,
            held: entry.field("held")?.boolean()?,
            jump: entry.field("jump")?.boolean()?,
            teleport_bit: entry
                .field("teleportBit")?
                .nullable(|value| value.choice_i64(&[0, 4]))?,
            pressed: entry.field("pressed")?.boolean()?,
            released: entry.field("released")?.boolean()?,
            previous_velocity: vector(&entry.field("previousVelocity")?)?,
            prediction_suppressed: entry.field("predictionSuppressed")?.boolean()?,
        })
    })?;
    let source = reader.field("source")?;
    let kind = source
        .field("kind")?
        .choice(&["q1-threewave", "q2-ctf", "q2-lmctf", "q3-qvm"])?;
    let source = match kind.as_str() {
        "q3-qvm" => GrappleSource::Q3Qvm {
            component: read_qvm_grapple_source_checkpoint(&source.field("component")?)?,
            holstered: source
                .field("holstered")?
                .list(|entry| read_saved_actor(&entry))?,
        },
        "q1-threewave" => GrappleSource::Q1Threewave {
            entities: read_q1_foundation_checkpoint(&source.field("entities")?)?,
        },
        "q2-ctf" => GrappleSource::Q2Ctf {
            entities: read_q2_foundation_checkpoint(&source.field("entities")?)?,
            states: source.field("states")?.list(|entry| {
                let state = entry.field("state")?;
                Ok((
                    read_saved_actor(&entry.field("actor")?)?,
                    CtfGrappleState {
                        grapple: state
                            .field("grapple")?
                            .nullable(|value| read_saved_actor(&value))?,
                        grapple_state: state
                            .field("grappleState")?
                            .choice(&["fly", "pull", "hang"])?,
                        grapple_release_time: state.field("grappleReleaseTime")?.finite()?,
                        grapple_no_knockback: match state.field("grappleNoKnockback")?.raw() {
                            None => None,
                            Some(_) => state
                                .field("grappleNoKnockback")?
                                .nullable(|value| value.boolean())?,
                        },
                    },
                ))
            })?,
        },
        _ => GrappleSource::Q2Lmctf {
            entities: read_q2_foundation_checkpoint(&source.field("entities")?)?,
            states: source.field("states")?.list(|entry| {
                let state = entry.field("state")?;
                Ok((
                    read_saved_actor(&entry.field("actor")?)?,
                    LmctfHookState {
                        hook: state
                            .field("hook")?
                            .nullable(|value| read_saved_actor(&value))?,
                        hook_state: state.field("hookState")?.choice_i64(&[0, 1, 2])?,
                        hook_length: state.field("hookLength")?.finite()?,
                        hook_held: state.field("hookHeld")?.boolean()?,
                    },
                ))
            })?,
        },
    };
    Ok(GrappleRuntimeCheckpoint {
        version: reader.field("version")?.literal_i64(2)?,
        random: random_kind,
        weapon_animations,
        controls,
        source,
    })
}

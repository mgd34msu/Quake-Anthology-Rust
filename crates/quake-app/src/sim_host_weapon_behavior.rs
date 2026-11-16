// SPDX-License-Identifier: GPL-2.0-or-later
//! Weapon behavior and guest source hosts.
//! NEEDS-LIB-REGISTRATION: pub mod sim_host_weapon_behavior; in crates/quake-app/src/lib.rs
//!
//! Ports the live registration/host/dispatch layer for the guest
//! weapon sources that had no Rust counterpart under
//! `src/app/bootstrap/simulation/`:
//! - `quakec-weapon-behavior.ts` (`QuakeCWeaponBehaviorSource`)
//! - `qvm-weapon-behavior.ts` (`QvmWeaponBehaviorSource`)
//! - `qvm-grapple-source.ts` (`QvmGrappleSource`)
//! - `q3/native-guest-source.ts` (`Q3NativeGuestSource`)
//!
//! The guest execution engines (`QcMachine`, `QvmGame`,
//! `GuestCallRunner`) stay behind the host remainder: this module
//! owns the definition identity gates, source-kind dispatch,
//! checkpoint binding (whose readers `quake-persistence`
//! already owns), QVM target shaping, and Q3 native admission —
//! `SimulationRuntime` adopts them through the seam traits.

use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3;
use quake_contracts::mods::ModuleIdentity;
use quake_contracts::weapon_behaviors::{
    same_weapon_behavior, WeaponBehaviorCallback, WeaponBehaviorDefinition,
};
use quake_guest::q3_native_profile::{prepare_q3_native_valid, q3_native_profile, Q3NativeProfile};
use quake_persistence::save_value::{SaveFormatError, SaveReader};

// ---------------------------------------------------------------------------
// quakec-weapon-behavior.ts + qvm-weapon-behavior.ts
// ---------------------------------------------------------------------------

/// Source kind driving the weapon behavior (`definition.fire`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponBehaviorSourceKind {
    QuakeC,
    Qvm,
}

/// Select the source kind from the definition fire callback.
/// `NativeArtifact` definitions are guest-native launches, not
/// behavior sources: the TS sources cover QuakeC and QVM only.
pub fn weapon_behavior_source_kind(
    definition: &WeaponBehaviorDefinition,
) -> Result<WeaponBehaviorSourceKind, String> {
    match &definition.fire {
        WeaponBehaviorCallback::Quakec { .. } => Ok(WeaponBehaviorSourceKind::QuakeC),
        WeaponBehaviorCallback::Qvm { .. } => Ok(WeaponBehaviorSourceKind::Qvm),
        WeaponBehaviorCallback::NativeArtifact { .. } => Err(
            "NativeArtifact behavior is a guest host remainder, not a QuakeC/QVM source"
                .to_string(),
        ),
    }
}

/// QuakeC program stub for the definition gates
/// (`QcProgram` subset): artifact digest plus per-function first
/// statements and parameter sizes.
#[derive(Clone, Debug, PartialEq)]
pub struct QcFunctionIndex {
    pub first_statement: Option<i64>,
    pub parameter_sizes: Vec<usize>,
}

/// QuakeC function table for a program artifact digest.
#[derive(Clone, Debug, PartialEq)]
pub struct QcProgramIndex {
    pub digest: String,
    pub functions: Vec<QcFunctionIndex>,
}

fn same_module_identity(left: &ModuleIdentity, right: &ModuleIdentity) -> bool {
    left.id == right.id
        && left.digest == right.digest
        && left.revision == right.revision
        && left.artifact_path == right.artifact_path
}

fn check_callback_identity(
    callback: &WeaponBehaviorCallback,
    expected: &ModuleIdentity,
    kind: &str,
) -> Result<i64, String> {
    match callback {
        WeaponBehaviorCallback::Quakec {
            module,
            function_index,
        } => {
            if kind != "quakec" {
                return Err("Behavior callback is not QuakeC".to_string());
            }
            if !same_module_identity(module, expected) {
                return Err("Behavior callback identity differs from its source module".to_string());
            }
            Ok(*function_index)
        }
        _ => Err("Behavior callback is not QuakeC".to_string()),
    }
}

/// QuakeC definition identity gates from the
/// `QuakeCWeaponBehaviorSource` constructor: the declared module
/// digest must match the program, the fire (and optional activate)
/// callbacks must be QuakeC callbacks for that exact module, and
/// each function index must name a zero-parameter function with a
/// first statement.
pub fn validate_quake_c_definition(
    definition: &WeaponBehaviorDefinition,
    program: &QcProgramIndex,
) -> Result<(), String> {
    if definition.module.digest != program.digest {
        return Err("Weapon behavior requires its exact declared QuakeC artifact".to_string());
    }
    if !matches!(definition.fire, WeaponBehaviorCallback::Quakec { .. }) {
        return Err("Behavior callback is not QuakeC".to_string());
    }
    if let Some(activate) = &definition.activate {
        check_callback_identity(activate, &definition.module, "quakec")?;
    }
    for callback in [Some(&definition.fire), definition.activate.as_ref()] {
        let Some(callback) = callback else {
            continue;
        };
        let index = check_callback_identity(callback, &definition.module, "quakec")?;
        if index <= 0 {
            return Err("Behavior callback identity differs from its source module".to_string());
        }
        let Some(function) = program.functions.get(index as usize) else {
            return Err("Behavior callback identity differs from its source module".to_string());
        };
        match function.first_statement {
            Some(first) if first >= 0 => {}
            _ => {
                return Err("Behavior callback identity differs from its source module".to_string())
            }
        }
        if !function.parameter_sizes.is_empty() {
            return Err("Behavior callback identity differs from its source module".to_string());
        }
    }
    Ok(())
}

/// `readQuakeCWeaponBehaviorCheckpoint` binding plus the
/// definition-equality verification the TS source performs on
/// restore. Fails closed when the checkpoint's definition differs
/// from the expected live definition.
pub fn bind_quake_c_checkpoint(
    reader: &SaveReader<'_>,
    expected: &WeaponBehaviorDefinition,
) -> Result<
    quake_persistence::quakec_weapon_behavior_checkpoint::QuakeCWeaponBehaviorCheckpoint,
    SaveFormatError,
> {
    let checkpoint = quake_persistence::quakec_weapon_behavior_checkpoint::read_quake_c_weapon_behavior_checkpoint(
        reader, expected,
    )?;
    if !same_weapon_behavior(&checkpoint.definition, expected) {
        return Err(SaveFormatError {
            path: "weapon-behavior".to_string(),
            message: "QuakeC weapon checkpoint definition differs from the live definition"
                .to_string(),
        });
    }
    Ok(checkpoint)
}

/// `readQvmWeaponBehaviorCheckpoint` binding plus definition
/// verification (QVM twin of [`bind_quake_c_checkpoint`]).
pub fn bind_qvm_checkpoint(
    reader: &SaveReader<'_>,
    expected: &WeaponBehaviorDefinition,
) -> Result<
    quake_persistence::qvm_weapon_behavior_checkpoint::QvmWeaponBehaviorCheckpoint,
    SaveFormatError,
> {
    let checkpoint =
        quake_persistence::qvm_weapon_behavior_checkpoint::read_qvm_weapon_behavior_checkpoint(
            reader, expected,
        )?;
    if !same_weapon_behavior(&checkpoint.definition, expected) {
        return Err(SaveFormatError {
            path: "weapon-behavior".to_string(),
            message: "QVM weapon checkpoint definition differs from the live definition"
                .to_string(),
        });
    }
    Ok(checkpoint)
}

/// QVM profile admission from the `QvmWeaponBehaviorSource`
/// constructor: the profile definition must be the QVM twin of
/// the selected definition. Profile/artifact validation itself
/// lives in `quake-guest` (`validate_qvm_weapon_profile`).
pub fn validate_qvm_definition(
    definition: &WeaponBehaviorDefinition,
    profile_definition: &WeaponBehaviorDefinition,
) -> Result<(), String> {
    if !matches!(definition.fire, WeaponBehaviorCallback::Qvm { .. }) {
        return Err("QVM weapon behavior requires a QVM fire callback".to_string());
    }
    if !same_weapon_behavior(definition, profile_definition) {
        return Err(
            "QVM weapon profile definition differs from the selected definition".to_string(),
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// qvm-grapple-source.ts: target shaping
// ---------------------------------------------------------------------------

/// QVM grapple target team (`QvmGrappleTarget` player team).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrappleTargetTeam {
    Free,
    Red,
    Blue,
    Spectator,
}

/// Parse the player team field; anything else fails closed.
pub fn parse_grapple_target_team(raw: &str) -> Result<GrappleTargetTeam, String> {
    match raw {
        "free" => Ok(GrappleTargetTeam::Free),
        "red" => Ok(GrappleTargetTeam::Red),
        "blue" => Ok(GrappleTargetTeam::Blue),
        "spectator" => Ok(GrappleTargetTeam::Spectator),
        _ => Err(format!("unknown grapple target team {raw}")),
    }
}

/// QVM grapple binding target shape
/// (`QvmGrappleTarget` host half): actor targets carry the mover
/// flag, player targets carry userinfo/team/view height.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmGrappleTargetHead {
    pub actor: ActorId,
    pub origin: Vec3,
    pub health: f64,
    pub is_player: bool,
    pub mover: Option<bool>,
    pub userinfo: Option<String>,
    pub team: Option<GrappleTargetTeam>,
    pub view_height: Option<f64>,
}

/// Validate the target field combination the TS union enforces.
pub fn validate_qvm_grapple_target(target: &QvmGrappleTargetHead) -> Result<(), String> {
    if target.is_player {
        let Some(userinfo) = &target.userinfo else {
            return Err("QVM grapple player target requires userinfo".to_string());
        };
        if userinfo.is_empty() {
            return Err("QVM grapple player target requires userinfo".to_string());
        }
        if target.team.is_none() {
            return Err("QVM grapple player target requires a team".to_string());
        }
        if target.view_height.is_none() {
            return Err("QVM grapple player target requires a view height".to_string());
        }
    } else {
        if target.mover.is_none() {
            return Err("QVM grapple actor target requires a mover flag".to_string());
        }
        if target.userinfo.is_some() || target.team.is_some() || target.view_height.is_some() {
            return Err("QVM grapple actor target must not carry player fields".to_string());
        }
    }
    if !target.health.is_finite() {
        return Err("QVM grapple target health must be finite".to_string());
    }
    Ok(())
}

/// `readQvmGrappleSourceCheckpoint` binding: delegates to the
/// persistence reader (version-1 literal, binding and tether
/// tables) so the app host routes the restore.
pub fn bind_qvm_grapple_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<quake_persistence::grapple_checkpoint::QvmGrappleSourceCheckpoint, SaveFormatError> {
    quake_persistence::grapple_checkpoint::read_qvm_grapple_source_checkpoint(reader)
}

// ---------------------------------------------------------------------------
// q3/native-guest-source.ts: native admission
// ---------------------------------------------------------------------------

/// Q3 native image profile re-export for the app host registry.
pub use quake_guest::q3_native_profile::Q3NativeProfile as Q3NativeGuestProfile;

/// `q3NativeProfile` registration: Windows PE → `q3-pe`; ELF with
/// a defined `vmMain` → `q3-elf`; other ELF → `quake-live-elf`.
/// Anything else fails closed.
pub fn q3_native_profile_host(bytes: &[u8]) -> Result<Q3NativeProfile, String> {
    q3_native_profile(bytes)
}

/// Native execution descriptor for `prepareQ3Native` admission.
/// The TS `ResolvedExecutionModule` admits only a native
/// `server-game` artifact for the `q3-qagame` API.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3NativeExecution {
    pub role: String,
    pub api_kind: String,
    pub execution_profile: String,
    pub api_version: i64,
}

/// `prepareQ3Native` admission gates: role/api-shape checks plus
/// the image/profile binding (`prepare_q3_native_valid`).
pub fn validate_q3_native_preparation(
    execution: &Q3NativeExecution,
    profile: Q3NativeProfile,
) -> Result<(), String> {
    if execution.role != "server-game" || execution.api_kind != "q3-qagame" {
        return Err(
            "Native Q3 guest preparation requires a q3-qagame server-game artifact".to_string(),
        );
    }
    prepare_q3_native_valid(profile, &execution.execution_profile, execution.api_version)
}

/// Seam over the live native guest execution
/// (`Q3NativeGuestSource`). `SimulationRuntime` adopts this for
/// the real guest process; the QVM/native syscall pumping
/// remainder is documented here, not faked.
pub trait Q3NativeGuestHost {
    /// Host one native server-game frame for `profile`.
    fn native_frame_host(&mut self, profile: Q3NativeProfile) -> Result<(), String>;
}

// ---------------------------------------------------------------------------
// createQvmWeaponBehavior / createNativeWeaponBehavior (runtime.ts)
// ---------------------------------------------------------------------------

/// Host cvars the QVM weapon source always registers (qvm-weapon-behavior.ts
/// constructor): six entries before the artifact profile validates.
pub fn qvm_weapon_host_cvars(team_mode: bool) -> Vec<(&'static str, &'static str)> {
    vec![
        ("g_log", ""),
        ("cm_noCurves", "0"),
        ("cm_playerCurveClip", "1"),
        ("bot_enable", "0"),
        ("sv_maxclients", "64"),
        ("dedicated", "1"),
        ("g_gametype", if team_mode { "3" } else { "0" }),
    ]
}

/// Host cvars the native weapon source always registers (rerelease-weapon-
/// behavior.ts via runtime.ts): capacity, skill, deathmatch/coop and gravity.
pub fn native_weapon_cvars_for(
    max_clients: i64,
    skill: i64,
    mode: &str,
    gravity: i64,
) -> Vec<(String, String)> {
    vec![
        ("maxclients".to_string(), max_clients.to_string()),
        ("skill".to_string(), skill.to_string()),
        ("deathmatch".to_string(), if mode == "deathmatch" { "1".to_string() } else { "0".to_string() }),
        ("coop".to_string(), if mode == "coop" { "1".to_string() } else { "0".to_string() }),
        ("sv_gravity".to_string(), gravity.to_string()),
    ]
}

/// QVM weapon target team (`QvmWeaponTarget` player team).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmWeaponTeam {
    Free,
    Red,
    Blue,
    Spectator,
}

impl QvmWeaponTeam {
    pub fn as_str(&self) -> &'static str {
        match self {
            QvmWeaponTeam::Free => "free",
            QvmWeaponTeam::Red => "red",
            QvmWeaponTeam::Blue => "blue",
            QvmWeaponTeam::Spectator => "spectator",
        }
    }
}

/// `createQvmWeaponBehavior` team resolution (runtime.ts `targets()`):
/// spectator wins when the userinfo says so, else `free` without a team
/// game, else red/blue from `combat.team`. Anything else fails closed.
pub fn qvm_weapon_team_for(
    spectator: bool,
    combat_team: Option<&str>,
    team_mode: bool,
) -> Result<QvmWeaponTeam, String> {
    if spectator {
        return Ok(QvmWeaponTeam::Spectator);
    }
    if !team_mode {
        return Ok(QvmWeaponTeam::Free);
    }
    match combat_team {
        Some(team) if team == "red" || team == "team:red" => Ok(QvmWeaponTeam::Red),
        Some(team) if team == "blue" || team == "team:blue" => Ok(QvmWeaponTeam::Blue),
        _ => Err(format!(
            "QVM weapon component cannot represent source team {}",
            combat_team.unwrap_or("unassigned")
        )),
    }
}

/// Spectator flag from the Q2 userinfo (`q2Userinfo(userinfo)` read of
/// `spectator` / `team`): `spectator == 1` or `team == spectator|s`.
pub fn qvm_weapon_is_spectator(spectator_field: Option<&str>, team_field: Option<&str>) -> bool {
    spectator_field == Some("1")
        || matches!(team_field, Some("spectator") | Some("s"))
}

/// QVM weapon target kind (`QvmWeaponTarget` discriminated union).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmWeaponTargetKind {
    Actor,
    Player,
}

/// QVM weapon target head (`QvmWeaponTarget` host half).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmWeaponTargetHead {
    pub actor: ActorId,
    pub health: f64,
    pub kind: QvmWeaponTargetKind,
    pub userinfo: Option<String>,
    pub team: Option<QvmWeaponTeam>,
}

/// Validate the target field combination the TS union enforces.
pub fn validate_qvm_weapon_target(target: &QvmWeaponTargetHead) -> Result<(), String> {
    match target.kind {
        QvmWeaponTargetKind::Player => {
            let Some(userinfo) = &target.userinfo else {
                return Err("QVM weapon player target requires userinfo".to_string());
            };
            if userinfo.is_empty() {
                return Err("QVM weapon player target requires userinfo".to_string());
            }
            if target.team.is_none() {
                return Err("QVM weapon player target requires a team".to_string());
            }
        }
        QvmWeaponTargetKind::Actor => {
            if target.userinfo.is_some() || target.team.is_some() {
                return Err("QVM weapon actor target must not carry player fields".to_string());
            }
        }
    }
    if !target.health.is_finite() {
        return Err("QVM weapon target health must be finite".to_string());
    }
    Ok(())
}

/// `createQvmWeaponBehavior` host options (runtime.ts): the calendar
/// services (`weaponBehaviorRealTime`) are required before a QVM trajectory
/// source can be constructed. `team_mode` is `teamGame()`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmWeaponBehaviorHostOptions {
    pub seed: i64,
    pub mode: String,
    pub team_mode: bool,
    pub max_clients: i64,
    pub host_cvars: Vec<(String, String)>,
}

/// `createQvmWeaponBehavior` option builder (runtime.ts): validates the
/// QVM fire identity and the calendar requirement, then seeds the six
/// host cvars plus the team game type.
pub fn create_qvm_weapon_behavior_options(
    definition: &WeaponBehaviorDefinition,
    profile_definition: &WeaponBehaviorDefinition,
    real_time_present: bool,
    seed: i64,
    mode: &str,
    team_mode: bool,
) -> Result<QvmWeaponBehaviorHostOptions, String> {
    if !real_time_present {
        return Err("QVM weapon components require host calendar services".to_string());
    }
    validate_qvm_definition(definition, profile_definition)?;
    let max_clients = 64;
    let host_cvars: Vec<(String, String)> = qvm_weapon_host_cvars(team_mode)
        .into_iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
    Ok(QvmWeaponBehaviorHostOptions {
        seed,
        mode: mode.to_string(),
        team_mode,
        max_clients,
        host_cvars,
    })
}

/// `createNativeWeaponBehavior` host options (runtime.ts): the host clock
/// (`weaponBehaviorClock`) is required before a native trajectory source
/// can be constructed. Ownership stays `source-private` / `selected-weapon`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeWeaponBehaviorHostOptions {
    pub max_clients: i64,
    pub skill: i64,
    pub mode: String,
    pub gravity: i64,
    pub frame_milliseconds: i64,
    pub host_cvars: Vec<(String, String)>,
}

/// `createNativeWeaponBehavior` option builder (runtime.ts): validates the
/// clock, then seeds the five host cvars. `mode` is `deathmatch`/`coop`/
/// `singleplayer`.
/// `createQvmWeaponBehavior` (runtime.ts): the exact snake-case entry point.
/// Validates the QVM fire identity and the calendar requirement, then
/// seeds the six host cvars plus the team game type.
pub fn create_qvm_weapon_behavior(
    definition: &WeaponBehaviorDefinition,
    profile_definition: &WeaponBehaviorDefinition,
    real_time_present: bool,
    seed: i64,
    mode: &str,
    team_mode: bool,
) -> Result<QvmWeaponBehaviorHostOptions, String> {
    create_qvm_weapon_behavior_options(definition, profile_definition, real_time_present, seed, mode, team_mode)
}

/// `createNativeWeaponBehavior` (runtime.ts): the exact snake-case entry
/// point. Validates the clock, then seeds the five host cvars.
pub fn create_native_weapon_behavior(
    clock_present: bool,
    max_clients: i64,
    skill: i64,
    mode: &str,
    gravity: i64,
) -> Result<NativeWeaponBehaviorHostOptions, String> {
    create_native_weapon_behavior_options(clock_present, max_clients, skill, mode, gravity)
}

pub fn create_native_weapon_behavior_options(
    clock_present: bool,
    max_clients: i64,
    skill: i64,
    mode: &str,
    gravity: i64,
) -> Result<NativeWeaponBehaviorHostOptions, String> {
    if !clock_present {
        return Err("Native weapon components require host clock capabilities".to_string());
    }
    let host_cvars = native_weapon_cvars_for(max_clients, skill, mode, gravity);
    Ok(NativeWeaponBehaviorHostOptions {
        max_clients,
        skill,
        mode: mode.to_string(),
        gravity,
        frame_milliseconds: 25,
        host_cvars,
    })
}

/// `createNativeWeaponBehavior` runtime gate (runtime.ts): native weapon
/// callbacks must use their component's source scheduler; the host
/// `schedule` always throws. Returns the factory error string.
pub fn native_weapon_schedule_error() -> &'static str {
    "Native weapon callbacks must use their component's source scheduler"
}

/// `createNativeWeaponBehavior` mutation gate (runtime.ts): the component
/// cannot mutate primary world ownership (`admit`/`collision`/etc.).
pub fn native_weapon_mutation_error() -> &'static str {
    "Native weapon component cannot mutate primary world ownership"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_module(id: &str, digest: &str) -> ModuleIdentity {
        ModuleIdentity {
            id: id.to_string(),
            digest: digest.to_string(),
            revision: "1".to_string(),
            artifact_path: "artifact.qvm".to_string(),
        }
    }

    fn quake_c_definition() -> WeaponBehaviorDefinition {
        let module = make_module("q1:custom", "digest-a");
        WeaponBehaviorDefinition {
            id: "behavior-a".to_string(),
            role: "projectile".to_string(),
            aspect: "fire".to_string(),
            module: module.clone(),
            activate: Some(WeaponBehaviorCallback::Quakec {
                module,
                function_index: 2,
            }),
            fire: WeaponBehaviorCallback::Quakec {
                module: make_module("q1:custom", "digest-a"),
                function_index: 1,
            },
        }
    }

    #[test]
    fn source_kind_dispatch() {
        assert_eq!(
            weapon_behavior_source_kind(&quake_c_definition()).unwrap(),
            WeaponBehaviorSourceKind::QuakeC
        );
        let mut qvm = quake_c_definition();
        let module = make_module("q3:custom", "digest-b");
        qvm.fire = WeaponBehaviorCallback::Qvm {
            module: module.clone(),
            instruction_index: 3,
        };
        qvm.module = module;
        assert_eq!(
            weapon_behavior_source_kind(&qvm).unwrap(),
            WeaponBehaviorSourceKind::Qvm
        );
        let mut native = qvm.clone();
        native.fire = WeaponBehaviorCallback::NativeArtifact {
            module: make_module("q3:custom", "digest-b"),
            image_offset: 0,
            abi_kind: String::new(),
            abi_call: String::new(),
            abi_image: String::new(),
            abi_pointer_bytes: 4,
        };
        assert!(weapon_behavior_source_kind(&native).is_err());
    }

    #[test]
    fn quake_c_definition_gates() {
        let definition = quake_c_definition();
        let program = QcProgramIndex {
            digest: "digest-a".to_string(),
            functions: vec![
                QcFunctionIndex {
                    first_statement: Some(0),
                    parameter_sizes: Vec::new(),
                },
                QcFunctionIndex {
                    first_statement: Some(0),
                    parameter_sizes: Vec::new(),
                },
                QcFunctionIndex {
                    first_statement: Some(1),
                    parameter_sizes: Vec::new(),
                },
            ],
        };
        assert!(validate_quake_c_definition(&definition, &program).is_ok());
        let mut wrong_digest = program.clone();
        wrong_digest.digest = "digest-b".to_string();
        assert!(validate_quake_c_definition(&definition, &wrong_digest).is_err());
        let mut parameterized = program.clone();
        parameterized.functions[1].parameter_sizes = vec![4];
        assert!(validate_quake_c_definition(&definition, &parameterized).is_err());
    }

    #[test]
    fn qvm_definition_gate() {
        let module = make_module("q3:custom", "digest-b");
        let definition = WeaponBehaviorDefinition {
            id: "behavior-b".to_string(),
            role: "projectile".to_string(),
            aspect: "fire".to_string(),
            module: module.clone(),
            activate: None,
            fire: WeaponBehaviorCallback::Qvm {
                module,
                instruction_index: 1,
            },
        };
        assert!(validate_qvm_definition(&definition, &definition).is_ok());
        let other = WeaponBehaviorDefinition {
            id: "behavior-c".to_string(),
            ..definition.clone()
        };
        assert!(validate_qvm_definition(&definition, &other).is_err());
    }

    #[test]
    fn grapple_target_validation() {
        let owner = quake_contracts::identity::create_identity_owner("grapple-test");
        let base = QvmGrappleTargetHead {
            actor: owner.actor(1, 1),
            origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            health: 100.0,
            is_player: true,
            mover: None,
            userinfo: Some("bot".to_string()),
            team: Some(GrappleTargetTeam::Red),
            view_height: Some(26.0),
        };
        assert!(validate_qvm_grapple_target(&base).is_ok());
        let mut actor_target = base.clone();
        actor_target.is_player = false;
        actor_target.mover = Some(true);
        actor_target.userinfo = None;
        actor_target.team = None;
        actor_target.view_height = None;
        assert!(validate_qvm_grapple_target(&actor_target).is_ok());
        let mut missing = base.clone();
        missing.userinfo = None;
        assert!(validate_qvm_grapple_target(&missing).is_err());
        let mut nan_health = base.clone();
        nan_health.health = f64::NAN;
        assert!(validate_qvm_grapple_target(&nan_health).is_err());
    }

    #[test]
    fn native_profile_and_admission() {
        // PE magic is sniffed without a full image parse.
        let mut pe = vec![0u8; 64];
        pe[0] = 0x4d;
        pe[1] = 0x5a;
        assert_eq!(q3_native_profile_host(&pe).unwrap(), Q3NativeProfile::Q3Pe);
        assert!(q3_native_profile_host(&[0u8; 8]).is_err());
        let execution = Q3NativeExecution {
            role: "server-game".to_string(),
            api_kind: "q3-qagame".to_string(),
            execution_profile: "windows-i386".to_string(),
            api_version: 8,
        };
        assert!(validate_q3_native_preparation(&execution, Q3NativeProfile::Q3Pe).is_ok());
        assert!(validate_q3_native_preparation(&execution, Q3NativeProfile::Q3Elf).is_err());
        let mut wrong_role = execution.clone();
        wrong_role.role = "client-game".to_string();
        assert!(validate_q3_native_preparation(&wrong_role, Q3NativeProfile::Q3Pe).is_err());
    }
}

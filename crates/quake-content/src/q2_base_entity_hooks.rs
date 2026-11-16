// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 base entity hook seam. Port of
//! `src/content/q2/base/entities/types.ts` (`Q2BaseEntityHooks`):
//! integrations owned by the existing movement, player, monster and
//! presentation providers. The trait is kept host-shaped exactly as
//! in TS; the shared body / monster-runner authorities stay
//! host-owned behind these seams (no stubs).
//!
//! Related pure kernels live in `q2_movers` (plat/door),
//! `q2_motion_kernels` (linear/angular motion),
//! `q2_base_scenery` (clock text), `q2_ballistics` (fire kernels)
//! and `q2_runtime` (foundation entity table). The live hook call
//! sites from `base/entities/*.ts` are ported at the end of this
//! file (`hooks_*` steps plus their gate decisions).

/// Live actor id: `(slot, generation)` (`ActorId`).
pub type ActorId = (i32, i32);
/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];

/// Q2 edition (`Q2GameOptions["edition"]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edition {
    Classic,
    Rerelease,
}

impl Edition {
    /// Source string form.
    pub fn as_str(&self) -> &'static str {
        match self {
            Edition::Classic => "classic",
            Edition::Rerelease => "rerelease",
        }
    }
}

/// Minimal `Q2Entity` view used by the base-entity hooks
/// (`Q2Entity` fields read by the hooks: actor + classname).
/// The full entity (spawn values, callbacks, body link) stays
/// host-owned (`q2_runtime::Q2Entity` is the in-crate core).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Entity {
    pub actor: ActorId,
    pub classname: String,
}

/// Minimal `Q2GameServices` view used by the base-entity hooks.
/// Full game services (entities, bodies, combat, options) stay
/// host-owned; this is only the edition tag the hooks branch on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q2GameServices {
    pub edition: Edition,
}

/// Game mode (`Q2GameOptions["mode"]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameMode {
    Singleplayer,
    Coop,
    Deathmatch,
}

/// Clock time (`localTime()` return).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub hour: i32,
    pub minute: i32,
    pub second: i32,
}

/// Opaque handle to a monster-runner context (`MonsterContext`).
/// `turretDriver` admits the driver's infantry state to the
/// permanent monster runner; `monsterContext` looks up an already
/// restored monster without admitting one. The full monster state
/// stays host-owned.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterContext {
    pub actor: ActorId,
}

/// Mover seam (`Q2MoverModule` subset used by base entities:
/// `resumeTrainAt`, `getTrainDirection`).
pub trait MoverModule {
    fn resume_train_at(&self, train: &Q2Entity, game: &Q2GameServices, corner: &Q2Entity) -> bool;
    fn get_train_direction(&self, entity: &Q2Entity, game: &Q2GameServices) -> Vec3;
}

/// Weapon seam (`Pick<Q2Ballistics, "fireBlaster" | "fireRocket">`).
pub trait BaseEntityWeapons {
    fn fire_blaster(
        &self,
        self_actor: ActorId,
        game: &Q2GameServices,
        start: Vec3,
        direction: Vec3,
        damage: f64,
        speed: f64,
        effects: i32,
        hyper: bool,
        means_of_death: i32,
    ) -> Q2Entity;
    fn fire_rocket(
        &self,
        self_actor: ActorId,
        game: &Q2GameServices,
        start: Vec3,
        direction: Vec3,
        damage: f64,
        speed: f64,
        radius: f64,
        radius_damage: f64,
    ) -> Q2Entity;
}

/// Base-entity hook seam (`Q2BaseEntityHooks`).
pub trait BaseEntityHooks {
    type Movers: MoverModule;
    type Weapons: BaseEntityWeapons;

    fn movers(&self) -> &Self::Movers;
    fn weapons(&self) -> &Self::Weapons;
    fn teleport_player(&mut self, player: ActorId, origin: Vec3, angles: Vec3);
    fn player_push(&mut self, player: ActorId, velocity: Vec3);
    fn set_actor_gravity(&mut self, actor: ActorId, gravity: f64);
    fn local_time(&self) -> LocalTime;
    /// Admits the turret driver's infantry state to the permanent
    /// monster runner.
    fn turret_driver(&self, entity: &Q2Entity, game: &Q2GameServices) -> MonsterContext;
    /// Looks up an already restored monster; must not admit or
    /// spawn one.
    fn monster_context(&self, actor: ActorId) -> Option<MonsterContext>;
    fn resume_monster(&mut self, entity: &Q2Entity, game: &Q2GameServices);
}

/// Base-entity classnames supplied by `Q2BaseEntityModule`
/// (`q2BaseEntityClassnames` in `base/entities/index.ts`).
pub const BASE_ENTITY_CLASSNAMES: &[&str] = &[
    "func_plat",
    "func_door_secret",
    "trigger_elevator",
    "func_conveyor",
    "func_killbox",
    "func_object",
    "trigger_push",
    "trigger_hurt",
    "trigger_gravity",
    "trigger_monsterjump",
    "target_temp_entity",
    "target_spawner",
    "target_blaster",
    "target_crosslevel_trigger",
    "target_crosslevel_target",
    "target_laser",
    "target_lightramp",
    "target_earthquake",
    "target_character",
    "target_string",
    "func_clock",
    "viewthing",
    "misc_blackhole",
    "misc_eastertank",
    "misc_easterchick",
    "misc_easterchick2",
    "monster_commander_body",
    "misc_bigviper",
    "misc_viper_bomb",
    "light_mine1",
    "light_mine2",
    "misc_gib_arm",
    "misc_gib_leg",
    "misc_teleporter",
    "misc_teleporter_dest",
    "turret_base",
    "turret_breach",
    "turret_driver",
];

/// Whether a classname is claimed by the base-entity module
/// (spawn dispatch in `Q2BaseEntityModule::spawn`).
pub fn base_entity_claims(classname: &str) -> bool {
    BASE_ENTITY_CLASSNAMES.contains(&classname)
}

// ---------------------------------------------------------------------------
// Live base-entity spawn dispatch (`Q2BaseEntityModule::spawn` in
// `src/content/q2/base/entities/index.ts`): route each claimed classname
// to its owning base module (movers/triggers/targets/scenery/turrets in
// `src/content/q2/base/entities/*.ts`). Entity bodies and think wiring
// stay host-owned; routing and registration here are pure and fail-closed.

// ---------------------------------------------------------------------------

/// Base-entity spawn group (owning base module file).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BaseEntityGroup {
    Movers,
    Triggers,
    Targets,
    Scenery,
    Turrets,
    Misc,
}

/// Route a claimed classname to its base module, None when the base
/// module does not own it (`base_entity_claims` must hold first).
pub fn base_entity_group(classname: &str) -> Option<BaseEntityGroup> {
    Some(match classname {
        "func_plat" | "func_door_secret" | "trigger_elevator" | "func_conveyor" | "func_killbox"
        | "func_object" => BaseEntityGroup::Movers,
        "trigger_push" | "trigger_hurt" | "trigger_gravity" | "trigger_monsterjump" => {
            BaseEntityGroup::Triggers
        }
        "target_temp_entity" | "target_spawner" | "target_blaster" | "target_crosslevel_trigger"
        | "target_crosslevel_target" | "target_laser" | "target_lightramp" | "target_earthquake"
        | "target_character" | "target_string" => BaseEntityGroup::Targets,
        "turret_base" | "turret_breach" | "turret_driver" => BaseEntityGroup::Turrets,
        "func_clock" | "viewthing" | "misc_blackhole" | "misc_eastertank" | "misc_easterchick"
        | "misc_easterchick2" | "misc_bigviper" | "misc_viper_bomb" | "light_mine1" | "light_mine2"
        | "misc_gib_arm" | "misc_gib_leg" | "misc_teleporter" | "misc_teleporter_dest" => {
            BaseEntityGroup::Scenery
        }
        "monster_commander_body" => BaseEntityGroup::Misc,
        _ => return None,
    })
}

/// `Q2BaseEntityModule::spawn` routing decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BaseEntityRoute {
    Movers,
    Triggers,
    Targets,
    Scenery,
    Turrets,
    Misc,
    Unsupported,
}

/// Spawn routing for a classname.
pub fn base_entity_route(classname: &str) -> BaseEntityRoute {
    match base_entity_group(classname) {
        Some(BaseEntityGroup::Movers) => BaseEntityRoute::Movers,
        Some(BaseEntityGroup::Triggers) => BaseEntityRoute::Triggers,
        Some(BaseEntityGroup::Targets) => BaseEntityRoute::Targets,
        Some(BaseEntityGroup::Scenery) => BaseEntityRoute::Scenery,
        Some(BaseEntityGroup::Turrets) => BaseEntityRoute::Turrets,
        Some(BaseEntityGroup::Misc) => BaseEntityRoute::Misc,
        None => BaseEntityRoute::Unsupported,
    }
}

/// `Q2BaseEntityModule` registration guard: duplicates and classnames
/// the base module does not claim fail closed.
pub fn register_base_entity(existing: &[&str], classname: &str) -> Result<BaseEntityGroup, String> {
    if existing.contains(&classname) {
        return Err(format!("Q2 base entity already registered: {}", classname));
    }
    base_entity_group(classname)
        .ok_or_else(|| format!("Q2 base entity is not registered: {}", classname))
}

// ---------------------------------------------------------------------------
// Live hook call sites (`Q2BaseEntityHooks` consumers in
// `src/content/q2/base/entities/{movers,scenery,targets,triggers,turrets}.ts`).
// Gates, argument assembly, diagnostics and hook ordering are exact; body,
// combat and emit writes stay host-owned. Pure math is reused from
// `q2_triggers` / `q2_targets_live` / `q2_turrets` / `q2_base_scenery`.

use crate::q2_base_scenery::{clock_display, q2_clock_text};
use crate::q2_targets_live::{blaster_effects, BLASTER_MEANS};
use crate::q2_triggers::{push_velocity, wind_cooldown};
use crate::q2_turrets::fire_params;

/// Wind sound path (`pushTouch` emit in `triggers.ts`).
pub const WIND_FLY_SOUND: &str = "misc/windfly.wav";
/// Turret rocket launch sound path (`fire` emit in `turrets.ts`).
pub const ROCKET_LAUNCH_SOUND: &str = "weapons/rocklf1a.wav";
/// Player teleport effect name (`teleporterTouch` emits in `scenery.ts`).
pub const TELEPORT_EFFECT: &str = "q2:player-teleport";
/// Teleporter body lift above the destination origin.
pub const TELEPORT_LIFT: f64 = 10.0;
/// Telefrag damage and means (`teleporterTouch` fallback kill loop).
pub const TELEFRAG_DAMAGE: f64 = 100000.0;
pub const TELEFRAG_MEANS: i32 = 21;
/// Viper-bomb effects flag set on use (`bombUse`: `effects |= 16`).
pub const BOMB_EFFECTS_FLAG: i32 = 16;
/// Turret rocket splash radius (`fireRocket` radius argument).
pub const TURRET_ROCKET_RADIUS: f64 = 150.0;

/// `trigger_push` touch gate (`pushTouch`): grenades always push,
/// anything else needs positive health (missing combat reads as 0).
pub fn push_touch_applies(classname: Option<&str>, health: Option<f64>) -> bool {
    classname == Some("grenade") || health.unwrap_or(0.0) > 0.0
}

/// `trigger_push` removes itself after touch under spawnflag 1.
pub fn push_remove_self(spawnflags: i32) -> bool {
    (spawnflags & 1) != 0
}

/// Outcome of one `pushTouch` beyond the host velocity write.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PushTouchOutcome {
    pub push: Vec3,
    /// Rearmed wind-sound deadline (`windTimes`), None when throttled.
    pub wind_rearm: Option<f64>,
    /// Wind sound emits only when rearmed and the body exists.
    pub wind_sound: bool,
}

/// Live `pushTouch` hook step: players also go through `playerPush`
/// and the 1.5s wind-sound throttle; the deadline rearms even when
/// the body read fails, only the emit is body-gated.
pub fn hooks_push_touch<H: BaseEntityHooks>(
    hooks: &mut H,
    other: ActorId,
    movedir: Vec3,
    speed: f64,
    is_player: bool,
    has_body: bool,
    wind_until: Option<f64>,
    now: f64,
) -> PushTouchOutcome {
    let push = push_velocity(movedir, speed);
    let mut outcome = PushTouchOutcome {
        push,
        wind_rearm: None,
        wind_sound: false,
    };
    if is_player {
        hooks.player_push(other, push);
        if wind_until.unwrap_or(0.0) < now {
            outcome.wind_rearm = Some(wind_cooldown(now));
            outcome.wind_sound = has_body;
        }
    }
    outcome
}

/// Live `gravityTouch` hook step: unconditional gravity hand-off
/// (the entity gravity mirror stays host-owned).
pub fn hooks_gravity_touch<H: BaseEntityHooks>(hooks: &mut H, other: ActorId, gravity: f64) {
    hooks.set_actor_gravity(other, gravity);
}

/// `trigger_elevator` use decision (`elevatorUse` in `movers.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum ElevatorUse {
    /// Train missing or already thinking: silent no-op.
    Idle,
    /// No corner for the pathtarget: host diagnostic, exact text.
    InvalidCorner(String),
    /// Hand off to `movers.resumeTrainAt`.
    Resume,
}

/// Elevator-use gate chain: thinking trains stay idle before the
/// pathtarget corner is even consulted.
pub fn elevator_use_decision(
    train_present: bool,
    train_thinking: bool,
    pathtarget: &str,
    corner_present: bool,
) -> ElevatorUse {
    if !train_present || train_thinking {
        return ElevatorUse::Idle;
    }
    if !corner_present {
        return ElevatorUse::InvalidCorner(format!(
            "trigger_elevator used with invalid pathtarget {}",
            pathtarget
        ));
    }
    ElevatorUse::Resume
}

/// Live `elevatorUse` hook step (`movers.resumeTrainAt` passthrough).
pub fn hooks_elevator_use<H: BaseEntityHooks>(
    hooks: &H,
    train: &Q2Entity,
    game: &Q2GameServices,
    corner: &Q2Entity,
) -> bool {
    hooks.movers().resume_train_at(train, game, corner)
}

/// `func_clock` display mode (`clockTick` in `scenery.ts`): spawnflag 1
/// counts up, 2 counts down, otherwise the local wall clock shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockMode {
    CountUp,
    CountDown,
    LocalTime,
}

/// Clock mode from spawnflags (count-up wins over count-down).
pub fn clock_mode(spawnflags: i32) -> ClockMode {
    if (spawnflags & 1) != 0 {
        ClockMode::CountUp
    } else if (spawnflags & 2) != 0 {
        ClockMode::CountDown
    } else {
        ClockMode::LocalTime
    }
}

/// Wall-clock clock text: hour space-padded to 2, minute/second
/// zero-padded (`padStart(2, " ")` / `padStart(2, "0")`).
pub fn local_time_text(time: LocalTime) -> String {
    format!("{:>2}:{:02}:{:02}", time.hour, time.minute, time.second)
}

/// One `clockTick` message: counters format then step, wall clock
/// reads `localTime()`; every message is capped at 15 chars.
pub fn hooks_clock_message<H: BaseEntityHooks>(
    hooks: &H,
    spawnflags: i32,
    counter_value: i64,
    style: i32,
) -> (String, i64) {
    let (text, next) = match clock_mode(spawnflags) {
        ClockMode::CountUp => (q2_clock_text(counter_value, style), counter_value + 1),
        ClockMode::CountDown => (q2_clock_text(counter_value, style), counter_value - 1),
        ClockMode::LocalTime => (local_time_text(hooks.local_time()), counter_value),
    };
    (clock_display(text), next)
}

/// `misc_teleporter` touch decision (`teleporterTouch` in
/// `scenery.ts`); gate order matches TS: player, destination, body.
#[derive(Clone, Debug, PartialEq)]
pub enum TeleporterTouch {
    NotPlayer,
    /// Host diagnostic, exact text.
    MissingDestination(String),
    NoBody,
    Teleport,
}

/// Teleporter gate chain: a missing destination reports before the
/// owned/body null bail, exactly as in TS.
pub fn teleporter_touch_decision(
    is_player: bool,
    destination_present: bool,
    target: &str,
    owned_present: bool,
    body_present: bool,
) -> TeleporterTouch {
    if !is_player {
        return TeleporterTouch::NotPlayer;
    }
    if !destination_present {
        return TeleporterTouch::MissingDestination(format!(
            "Teleporter destination missing: {}",
            target
        ));
    }
    if !owned_present || !body_present {
        return TeleporterTouch::NoBody;
    }
    TeleporterTouch::Teleport
}

/// Live `teleporterTouch` hook step: the hook receives the raw
/// destination origin/angles; the returned body origin is lifted
/// by [`TELEPORT_LIFT`] for the host body write.
pub fn hooks_teleporter_touch<H: BaseEntityHooks>(
    hooks: &mut H,
    player: ActorId,
    destination_origin: Vec3,
    destination_angles: Vec3,
) -> Vec3 {
    hooks.teleport_player(player, destination_origin, destination_angles);
    [
        destination_origin[0],
        destination_origin[1],
        destination_origin[2] + TELEPORT_LIFT,
    ]
}

/// Live `bombUse` hook step (`scenery.ts`): without a `misc_viper`
/// the exact diagnostic is returned; otherwise the train direction
/// becomes both movedir and the speed-scaled toss velocity.
pub fn hooks_bomb_use<H: BaseEntityHooks>(
    hooks: &H,
    viper: Option<&Q2Entity>,
    game: &Q2GameServices,
    viper_speed: f64,
) -> Result<(Vec3, Vec3), String> {
    let viper = viper.ok_or_else(|| "misc_viper_bomb has no misc_viper".to_string())?;
    let direction = hooks.movers().get_train_direction(viper, game);
    Ok((
        direction,
        [
            direction[0] * viper_speed,
            direction[1] * viper_speed,
            direction[2] * viper_speed,
        ],
    ))
}

/// Live `blasterUse` hook step (`targets.ts`): edition/flag effects,
/// never hyper, means 33; the `weapons/laser2.wav` sound stays host.
#[allow(clippy::too_many_arguments)]
pub fn hooks_blaster_use<H: BaseEntityHooks>(
    hooks: &H,
    self_actor: ActorId,
    game: &Q2GameServices,
    origin: Vec3,
    movedir: Vec3,
    damage: f64,
    speed: f64,
    spawnflags: i32,
) -> Q2Entity {
    let effects = blaster_effects(game.edition == Edition::Classic, spawnflags);
    hooks.weapons().fire_blaster(
        self_actor,
        game,
        origin,
        movedir,
        damage,
        speed,
        effects,
        false,
        BLASTER_MEANS,
    )
}

/// Turret muzzle start: origin offset along each axis by the
/// matching muzzle component (`fire` in `turrets.ts`).
pub fn turret_muzzle_start(
    origin: Vec3,
    forward: Vec3,
    right: Vec3,
    up: Vec3,
    muzzle: Vec3,
) -> Vec3 {
    [
        origin[0] + forward[0] * muzzle[0] + right[0] * muzzle[1] + up[0] * muzzle[2],
        origin[1] + forward[1] * muzzle[0] + right[1] * muzzle[1] + up[1] * muzzle[2],
        origin[2] + forward[2] * muzzle[0] + right[2] * muzzle[1] + up[2] * muzzle[2],
    ]
}

/// Live turret `fire` hook step: rocket from the driver with
/// radius damage equal to direct damage; launch sound stays host.
#[allow(clippy::too_many_arguments)]
pub fn hooks_turret_fire<H: BaseEntityHooks>(
    hooks: &H,
    driver: ActorId,
    game: &Q2GameServices,
    origin: Vec3,
    forward: Vec3,
    right: Vec3,
    up: Vec3,
    muzzle: Vec3,
    random: f64,
    skill: i32,
) -> Q2Entity {
    let start = turret_muzzle_start(origin, forward, right, up, muzzle);
    let (damage, speed) = fire_params(random, skill);
    hooks.weapons().fire_rocket(
        driver,
        game,
        start,
        forward,
        damage as f64,
        speed,
        TURRET_ROCKET_RADIUS,
        damage as f64,
    )
}

/// Post-admission driver state (`turret_driver` spawn in
/// `turrets.ts`): monster flags plus entity flag/view setup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TurretDriverAdmission {
    pub gib_health: i32,
    pub stand_ground: bool,
    pub ducked: bool,
    pub flags_or: i32,
    pub server_flags_or: i32,
    pub render_flags_or: i32,
    pub view_height: i32,
    pub frame: i32,
}

/// The exact admission values applied after `turretDriver`.
pub const TURRET_DRIVER_ADMISSION: TurretDriverAdmission = TurretDriverAdmission {
    gib_health: 0,
    stand_ground: true,
    ducked: true,
    flags_or: 2048,
    server_flags_or: 4,
    render_flags_or: 64,
    view_height: 24,
    frame: 0,
};

/// Admission failure texts (`turrets.ts` throw sites).
pub const DRIVER_DIE_UNBOUND: &str = "Turret driver admission did not bind infantry death";
pub const DRIVER_RESTORE_ORDER: &str = "Restore Q2 turret drivers after their monster state";
pub const MISSING_TURRET_ENTITY: &str = "Missing saved Q2 turret entity";

/// Live `turret_driver` spawn hook step: deathmatch removes the
/// entity without admission (`Ok(None)`); otherwise the driver is
/// admitted and a missing infantry die binding fails closed.
/// `die_bound` is the post-admission `entity.die !== null` read.
pub fn hooks_turret_driver_spawn<H: BaseEntityHooks>(
    hooks: &H,
    entity: &Q2Entity,
    game: &Q2GameServices,
    mode: GameMode,
    die_bound: bool,
) -> Result<Option<MonsterContext>, String> {
    if mode == GameMode::Deathmatch {
        return Ok(None);
    }
    let context = hooks.turret_driver(entity, game);
    if !die_bound {
        return Err(DRIVER_DIE_UNBOUND.to_string());
    }
    Ok(Some(context))
}

/// Live turret-driver restore gate (`restore` in `turrets.ts`):
/// the monster must already be restored and the saved die must
/// resolve; `monsterContext` must not admit or spawn.
pub fn hooks_turret_driver_restore<H: BaseEntityHooks>(
    hooks: &H,
    actor: ActorId,
    die_resolved: bool,
) -> Result<MonsterContext, String> {
    match hooks.monster_context(actor) {
        Some(context) if die_resolved => Ok(context),
        _ => Err(DRIVER_RESTORE_ORDER.to_string()),
    }
}

/// `driverDie` resume gate: only ungibbed, still-live drivers
/// return to the monster runner.
pub fn driver_die_resumes(gibbed: bool, is_live: bool) -> bool {
    !gibbed && is_live
}

/// Live `driverDie` tail hook step (`resumeMonster` when gated in).
pub fn hooks_driver_die<H: BaseEntityHooks>(
    hooks: &mut H,
    entity: &Q2Entity,
    game: &Q2GameServices,
    gibbed: bool,
    is_live: bool,
) {
    if driver_die_resumes(gibbed, is_live) {
        hooks.resume_monster(entity, game);
    }
}

#[cfg(test)]
mod base_entity_live_tests {
    use super::*;

    #[test]
    fn group_routing() {
        assert_eq!(base_entity_group("func_plat"), Some(BaseEntityGroup::Movers));
        assert_eq!(base_entity_group("trigger_elevator"), Some(BaseEntityGroup::Movers));
        assert_eq!(base_entity_group("trigger_hurt"), Some(BaseEntityGroup::Triggers));
        assert_eq!(base_entity_group("target_spawner"), Some(BaseEntityGroup::Targets));
        assert_eq!(base_entity_group("func_clock"), Some(BaseEntityGroup::Scenery));
        assert_eq!(base_entity_group("misc_teleporter"), Some(BaseEntityGroup::Scenery));
        assert_eq!(base_entity_group("turret_breach"), Some(BaseEntityGroup::Turrets));
        assert_eq!(base_entity_group("monster_commander_body"), Some(BaseEntityGroup::Misc));
        assert_eq!(base_entity_group("monster_soldier"), None);
        // The 38 claimed classnames all route.
        for name in BASE_ENTITY_CLASSNAMES {
            assert!(base_entity_group(name).is_some(), "{}", name);
        }
        assert_eq!(base_entity_route("func_plat"), BaseEntityRoute::Movers);
        assert_eq!(base_entity_route("nope"), BaseEntityRoute::Unsupported);
    }

    #[test]
    fn registration() {
        assert_eq!(
            register_base_entity(&["func_plat"], "func_plat"),
            Err("Q2 base entity already registered: func_plat".to_string())
        );
        assert_eq!(
            register_base_entity(&[], "monster_soldier"),
            Err("Q2 base entity is not registered: monster_soldier".to_string())
        );
        assert_eq!(
            register_base_entity(&[], "turret_driver"),
            Ok(BaseEntityGroup::Turrets)
        );
    }
}

#[cfg(test)]
mod base_entity_hooks_tests {
    use super::*;

    struct MockMovers;
    impl MoverModule for MockMovers {
        fn resume_train_at(
            &self,
            _train: &Q2Entity,
            _game: &Q2GameServices,
            _corner: &Q2Entity,
        ) -> bool {
            true
        }
        fn get_train_direction(&self, _entity: &Q2Entity, _game: &Q2GameServices) -> Vec3 {
            [0.0, 0.0, 0.0]
        }
    }

    struct MockWeapons;
    impl BaseEntityWeapons for MockWeapons {
        #[allow(clippy::too_many_arguments)]
        fn fire_blaster(
            &self,
            actor: ActorId,
            _game: &Q2GameServices,
            _start: Vec3,
            _dir: Vec3,
            _dmg: f64,
            _spd: f64,
            _fx: i32,
            _hyper: bool,
            _means: i32,
        ) -> Q2Entity {
            Q2Entity {
                actor,
                classname: "bolt".to_string(),
            }
        }
        #[allow(clippy::too_many_arguments)]
        fn fire_rocket(
            &self,
            actor: ActorId,
            _game: &Q2GameServices,
            _start: Vec3,
            _dir: Vec3,
            _dmg: f64,
            _spd: f64,
            _rad: f64,
            _rad_dmg: f64,
        ) -> Q2Entity {
            Q2Entity {
                actor,
                classname: "rocket".to_string(),
            }
        }
    }

    struct MockHooks {
        movers: MockMovers,
        weapons: MockWeapons,
        teleports: Vec<ActorId>,
    }
    impl BaseEntityHooks for MockHooks {
        type Movers = MockMovers;
        type Weapons = MockWeapons;
        fn movers(&self) -> &Self::Movers {
            &self.movers
        }
        fn weapons(&self) -> &Self::Weapons {
            &self.weapons
        }
        fn teleport_player(&mut self, player: ActorId, _origin: Vec3, _angles: Vec3) {
            self.teleports.push(player);
        }
        fn player_push(&mut self, _player: ActorId, _velocity: Vec3) {}
        fn set_actor_gravity(&mut self, _actor: ActorId, _gravity: f64) {}
        fn local_time(&self) -> LocalTime {
            LocalTime {
                hour: 12,
                minute: 34,
                second: 56,
            }
        }
        fn turret_driver(&self, entity: &Q2Entity, _game: &Q2GameServices) -> MonsterContext {
            MonsterContext {
                actor: entity.actor,
            }
        }
        fn monster_context(&self, actor: ActorId) -> Option<MonsterContext> {
            Some(MonsterContext { actor })
        }
        fn resume_monster(&mut self, _entity: &Q2Entity, _game: &Q2GameServices) {}
    }

    #[test]
    fn hooks_surface() {
        let mut hooks = MockHooks {
            movers: MockMovers,
            weapons: MockWeapons,
            teleports: Vec::new(),
        };
        hooks.teleport_player((1, 0), [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
        assert_eq!(hooks.teleports, vec![(1, 0)]);
        assert_eq!(
            hooks.local_time(),
            LocalTime {
                hour: 12,
                minute: 34,
                second: 56
            }
        );
        let game = Q2GameServices {
            edition: Edition::Classic,
        };
        let ent = Q2Entity {
            actor: (2, 0),
            classname: "turret_driver".to_string(),
        };
        assert_eq!(hooks.turret_driver(&ent, &game).actor, (2, 0));
        assert!(hooks.movers().resume_train_at(&ent, &game, &ent));
        assert_eq!(
            hooks.movers().get_train_direction(&ent, &game),
            [0.0, 0.0, 0.0]
        );
        assert_eq!(
            hooks
                .weapons()
                .fire_blaster(
                    (2, 0),
                    &game,
                    [0.0, 0.0, 0.0],
                    [1.0, 0.0, 0.0],
                    10.0,
                    100.0,
                    0,
                    false,
                    33
                )
                .classname,
            "bolt"
        );
        assert_eq!(
            hooks
                .weapons()
                .fire_rocket(
                    (2, 0),
                    &game,
                    [0.0, 0.0, 0.0],
                    [1.0, 0.0, 0.0],
                    10.0,
                    100.0,
                    150.0,
                    10.0
                )
                .classname,
            "rocket"
        );
    }

    #[test]
    fn classnames() {
        assert_eq!(BASE_ENTITY_CLASSNAMES.len(), 38);
        assert!(base_entity_claims("func_plat"));
        assert!(base_entity_claims("turret_driver"));
        assert!(!base_entity_claims("monster_soldier"));
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 turrets. Port of the pure core of `src/content/q2/base/entities/turrets.ts`
//! (g_turret.c). Think/die callback dispatch stays host wiring
//! (`q2_base_entities_live::TurretsLive`); spawn defaults and the
//! think/fire decision steps below compose the aiming kernels.

/// Default turret_breach speed and damage.
pub const BREACH_DEFAULT_SPEED: f64 = 50.0;
pub const BREACH_DEFAULT_DAMAGE: i32 = 10;
/// Fire spawnflag bit: set by the driver think, cleared by the breach think.
pub const FIRE_FLAG: i32 = 65536;
/// Rocket damage 100..149, speed 550 + 50*skill.
pub const FIRE_BASE_DAMAGE: f64 = 100.0;
pub const FIRE_DAMAGE_SPREAD: f64 = 50.0;
pub const FIRE_BASE_SPEED: f64 = 550.0;

/// Snap to the nearest 1/8 with halves away from zero.
pub fn snap_q2_turret_eighth(value: f64) -> f64 {
    (value * 8.0 + if value > 0.0 { 0.5 } else { -0.5 }).trunc() * 0.125
}

/// Normalize an angle into [0, 360] (source quirk: >360, not >=).
pub fn normalize_angle(value: f64) -> f64 {
    let mut value = value;
    while value > 360.0 {
        value -= 360.0;
    }
    while value < 0.0 {
        value += 360.0;
    }
    value
}

/// Shortest signed angle in [-180, 180].
pub fn short_angle(value: f64) -> f64 {
    if value < -180.0 {
        value + 360.0
    } else if value > 180.0 {
        value - 360.0
    } else {
        value
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BreachLimits {
    pub pitch_max: f64,
    pub pitch_min: f64,
    pub yaw_min: f64,
    pub yaw_max: f64,
}

/// Spawn limits: pitch max/min negate the authored fields (defaults -30/+30
/// so the effective max is 30, min -30); yaw min defaults 0, max 360.
pub fn breach_limits(minpitch: f64, maxpitch: f64, minyaw: f64, maxyaw: f64) -> BreachLimits {
    BreachLimits {
        pitch_max: -(if minpitch != 0.0 { minpitch } else { -30.0 }),
        pitch_min: -(if maxpitch != 0.0 { maxpitch } else { 30.0 }),
        yaw_min: minyaw,
        yaw_max: if maxyaw != 0.0 { maxyaw } else { 360.0 },
    }
}

/// Clamp the goal pitch into [pitch_min, pitch_max] after the >180 flip.
pub fn clamp_goal_pitch(pitch: f64, pitch_min: f64, pitch_max: f64) -> f64 {
    let mut pitch = normalize_angle(pitch);
    if pitch > 180.0 {
        pitch -= 360.0;
    }
    pitch.max(pitch_min).min(pitch_max)
}

/// Snap a goal yaw outside [yaw_min, yaw_max] to the closer limit.
pub fn clamp_goal_yaw(yaw: f64, yaw_min: f64, yaw_max: f64) -> f64 {
    let yaw = normalize_angle(yaw);
    if yaw < yaw_min || yaw > yaw_max {
        let min = short_angle((yaw_min - yaw).abs()).abs();
        let max = short_angle((yaw_max - yaw).abs()).abs();
        if min < max {
            yaw_min
        } else {
            yaw_max
        }
    } else {
        yaw
    }
}

/// `turret_breach_think` goal write-back (`breachThink`): pitch/yaw
/// clamped per [`clamp_goal_pitch`]/[`clamp_goal_yaw`], roll preserved.
pub fn clamp_goal(
    goal: [f64; 3],
    pitch_min: f64,
    pitch_max: f64,
    yaw_min: f64,
    yaw_max: f64,
) -> [f64; 3] {
    [
        clamp_goal_pitch(goal[0], pitch_min, pitch_max),
        clamp_goal_yaw(goal[1], yaw_min, yaw_max),
        goal[2],
    ]
}

/// `turret_driver_die` goal reset (`driverDie`): the breach goal pitch
/// is zeroed, yaw/roll preserved.
pub fn reset_goal_pitch(goal: [f64; 3]) -> [f64; 3] {
    [0.0, goal[1], goal[2]]
}

/// Angular velocity for one axis toward the goal, capped at speed*frame.
pub fn angular_step(goal: f64, current: f64, speed: f64, frame: f64) -> f64 {
    let delta = short_angle(goal - normalize_angle(current));
    (delta).clamp(-speed * frame, speed * frame) / frame
}

/// Driver seating target: circle position snapped to 1/8, height follows the
/// breach pitch tangent plus the link height.
pub fn driver_target(
    breach_origin: [f64; 3],
    breach_angles: [f64; 3],
    radius: f64,
    yaw_offset: f64,
    height: f64,
) -> [f64; 3] {
    let radians = (breach_angles[1] + yaw_offset) * std::f64::consts::PI / 180.0;
    [
        snap_q2_turret_eighth(breach_origin[0] + radians.cos() * radius),
        snap_q2_turret_eighth(breach_origin[1] + radians.sin() * radius),
        snap_q2_turret_eighth(
            breach_origin[2]
                + radius * (breach_angles[0] * std::f64::consts::PI / 180.0).tan()
                + height,
        ),
    ]
}

/// Attack reaction time: 3 - skill (skill 0..3).
pub fn reaction_time(skill: i32) -> f64 {
    3.0 - skill as f64
}

/// Rocket fire parameters for one turret shot.
pub fn fire_params(random: f64, skill: i32) -> (i32, f64) {
    (
        (FIRE_BASE_DAMAGE + random * FIRE_DAMAGE_SPREAD).trunc() as i32,
        FIRE_BASE_SPEED + 50.0 * skill as f64,
    )
}

/// Driver link: horizontal radius and yaw offset from the breach to the driver.
pub fn link_geometry(delta: [f64; 3]) -> (f64, f64, f64) {
    let radius = (delta[0] * delta[0] + delta[1] * delta[1]).sqrt();
    let yaw_offset = normalize_angle(
        quake_core::math::vector_to_angles_rule(
            quake_contracts::math::Vec3 {
                x: delta[0] as f32,
                y: delta[1] as f32,
                z: delta[2] as f32,
            },
            quake_core::math::VectorToAnglesRule::Native,
        )
        .y as f64,
    );
    (radius, yaw_offset, delta[2])
}

/// `turret_driver_link` breach gate (`driverLink`): the picked target
/// must be non-null and a registered breach, else the host reports
/// `turret_driver has invalid breach <target>` and stops.
pub fn driver_link_valid(has_breach: bool, is_registered: bool) -> bool {
    has_breach && is_registered
}

/// `turret_breach` spawn defaults (`spawn`: `entity.speed ||= 50`,
/// `entity.damage ||= 10`): zero fields fall back to the defaults.
pub fn breach_spawn_defaults(speed: f64, damage: i32) -> (f64, i32) {
    (
        if speed != 0.0 {
            speed
        } else {
            BREACH_DEFAULT_SPEED
        },
        if damage != 0 {
            damage
        } else {
            BREACH_DEFAULT_DAMAGE
        },
    )
}

/// `turret_breach` spawn goal (`spawn`): zero pitch/roll, yaw from
/// the body angles at spawn time.
pub fn breach_goal_init(yaw: f64) -> [f64; 3] {
    [0.0, yaw, 0.0]
}

/// `turret_breach_think` angular velocity for pitch/yaw (`breachThink`):
/// `clamp(pitch/yaw - normalize(angles))` with the roll axis held at 0.
/// `goal` is the already-clamped goal ([pitch, yaw]).
pub fn breach_angular_velocity(
    goal: [f64; 2],
    angles: [f64; 2],
    speed: f64,
    frame: f64,
) -> [f64; 2] {
    [
        angular_step(goal[0], angles[0], speed, frame),
        angular_step(goal[1], angles[1], speed, frame),
    ]
}

/// `turret_breach_think` driver seating velocity (`breachThink`):
/// `(target - driver origin) / frame`, where `target` comes from
/// [`driver_target`].
pub fn driver_seat_velocity(target: [f64; 3], driver_origin: [f64; 3], frame: f64) -> [f64; 3] {
    [
        (target[0] - driver_origin[0]) / frame,
        (target[1] - driver_origin[1]) / frame,
        (target[2] - driver_origin[2]) / frame,
    ]
}

/// `turret_breach_think` fire-flag consumption (`breachThink`): when the
/// fire bit is set, the caller fires first and then applies the returned
/// flag value; `None` when the bit is unset (no shot).
pub fn take_fire_flag(spawnflags: i32) -> Option<i32> {
    if (spawnflags & FIRE_FLAG) != 0 {
        Some(spawnflags & !FIRE_FLAG)
    } else {
        None
    }
}

/// `turret_driver_think` fire-flag set (`driverThink`): the due attack
/// arms the breach for the next `breachThink` tick.
pub fn set_fire_flag(spawnflags: i32) -> i32 {
    spawnflags | FIRE_FLAG
}

/// `turret_breach_think` team yaw sync (`breachThink`): every team
/// member copies the breach yaw velocity, keeping pitch/roll.
pub fn team_yaw_sync(member_velocity: [f64; 3], breach_yaw_velocity: f64) -> [f64; 3] {
    [member_velocity[0], breach_yaw_velocity, member_velocity[2]]
}

/// `turret_breach_think` driver velocity copy (`breachThink`): the
/// linked driver copies the breach pitch/yaw velocity, keeping roll.
pub fn driver_copy_velocity(driver_velocity: [f64; 3], breach_velocity: [f64; 2]) -> [f64; 3] {
    [breach_velocity[0], breach_velocity[1], driver_velocity[2]]
}

/// `turret_breach_finish_init` muzzle offset (`breachInit`):
/// muzzle origin minus the breach origin. (Distinct from
/// `q2_foundation_muzzle::muzzle_offset`, which is a flash-index table.)
pub fn breach_muzzle_offset(muzzle_origin: [f64; 3], breach_origin: [f64; 3]) -> [f64; 3] {
    [
        muzzle_origin[0] - breach_origin[0],
        muzzle_origin[1] - breach_origin[1],
        muzzle_origin[2] - breach_origin[2],
    ]
}

/// `turret_driver_think` aim goal (`driverThink`): enemy origin raised by
/// the enemy view height (missing entity reads 22), from the breach origin
/// to angles. `view_height` is `None` when the enemy entity is unavailable.
pub fn driver_aim_goal(
    enemy_origin: [f64; 3],
    view_height: Option<f64>,
    breach_origin: [f64; 3],
) -> [f64; 3] {
    let delta = [
        enemy_origin[0] - breach_origin[0],
        enemy_origin[1] - breach_origin[1],
        enemy_origin[2] + view_height.unwrap_or(22.0) - breach_origin[2],
    ];
    let angles = quake_core::math::vector_to_angles_rule(
        quake_contracts::math::Vec3 {
            x: delta[0] as f32,
            y: delta[1] as f32,
            z: delta[2] as f32,
        },
        quake_core::math::VectorToAnglesRule::Native,
    );
    [angles.x as f64, angles.y as f64, angles.z as f64]
}

/// `turret_driver_think` enemy invalidation (`driverThink`): a non-null
/// enemy that is gone or at non-positive health frees the driver to find a
/// new target.
pub fn enemy_gone(is_live: bool, health: f64) -> bool {
    !is_live || health <= 0.0
}

/// `turret_driver_think` attack gate (`driverThink`): when due, returns the
/// new attack-finished deadline (`now + reaction + 1`) and the caller sets
/// the breach fire flag; `None` while cooling down or inside the reaction
/// window (`reaction_time`).
pub fn driver_fire_gate(
    now: f64,
    trail_time: f64,
    attack_finished: f64,
    skill: i32,
) -> Option<f64> {
    if now < attack_finished {
        return None;
    }
    let reaction = reaction_time(skill);
    if now - trail_time < reaction {
        return None;
    }
    Some(now + reaction + 1.0)
}

/// Driver link flag (`driverLink` sets `flags |= 1024`; `driverDie`
/// clears it).
pub const DRIVER_LINK_FLAG: i32 = 1024;

/// `turret_driver_link` flag set (`driverLink`).
pub fn set_driver_link_flag(flags: i32) -> i32 {
    flags | DRIVER_LINK_FLAG
}

/// `turret_driver_die` flag clear (`driverDie`).
pub fn clear_driver_link_flag(flags: i32) -> i32 {
    flags & !DRIVER_LINK_FLAG
}
/// `turret_driver` spawn flags (`spawn`).
pub const DRIVER_SPAWN_FLAGS: i32 = 2048;
/// `turret_driver` spawn server flags (`spawn`).
pub const DRIVER_SERVER_FLAGS: i32 = 4;
/// `turret_driver` spawn render flags (`spawn`).
pub const DRIVER_RENDER_FLAGS: i32 = 64;
/// `turret_driver` view height (`spawn`).
pub const DRIVER_VIEW_HEIGHT: f64 = 24.0;
/// `turret_blocked` knockback and means of death (`turretBlocked`).
pub const BLOCKED_KNOCKBACK: f64 = 10.0;
/// `turret_blocked` knockback and means of death (`turretBlocked`).
pub const BLOCKED_MEANS: i32 = 20;

/// `turret_blocked` gate (`turretBlocked`): the other entity needs
/// both a body and `canTakeDamage`; the host then damages it with
/// [`BLOCKED_KNOCKBACK`]/[`BLOCKED_MEANS`].
pub fn blocked_applies(has_body: bool, can_take_damage: bool) -> bool {
    has_body && can_take_damage
}

/// `turret_blocked` attacker (`turretBlocked`): the team master owner
/// when set, else the master itself; the amount is the master damage
/// (host-owned), passed through unchanged.
pub fn blocked_attacker<T: Copy>(master_owner: Option<T>, master: T) -> T {
    match master_owner {
        Some(owner) => owner,
        None => master,
    }
}

/// `fire` rocket spawn point and direction: the breach origin offset by the
/// muzzle along the breach axes
/// (`origin + forward*muzzle.x + right*muzzle.y + up*muzzle.z`, native
/// angle vectors). Returns `(start, forward)` for `fireRocket`; the
/// `weapons/rocklf1a.wav` sound reuses
/// `q2_base_entity_hooks::ROCKET_LAUNCH_SOUND`.
pub fn fire_start(origin: [f64; 3], angles: [f64; 3], muzzle: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let axes = quake_core::math::angle_vectors_rule(
        quake_contracts::math::Vec3 {
            x: angles[0] as f32,
            y: angles[1] as f32,
            z: angles[2] as f32,
        },
        quake_core::math::AngleMathRule::Native,
    );
    let forward = [
        axes.forward.x as f64,
        axes.forward.y as f64,
        axes.forward.z as f64,
    ];
    let right = [
        axes.right.x as f64,
        axes.right.y as f64,
        axes.right.z as f64,
    ];
    let up = [axes.up.x as f64, axes.up.y as f64, axes.up.z as f64];
    let start = [
        origin[0] + forward[0] * muzzle[0] + right[0] * muzzle[1] + up[0] * muzzle[2],
        origin[1] + forward[1] * muzzle[0] + right[1] * muzzle[1] + up[1] * muzzle[2],
        origin[2] + forward[2] * muzzle[0] + right[2] * muzzle[1] + up[2] * muzzle[2],
    ];
    (start, forward)
}

/// `turret_driver_think` sight state (`driverThink`): with no enemy yet the
/// freshly found target restarts the trail (`trailTime = now`,
/// `lostSight = false`); a visible enemy regains the trail only after lost
/// sight; an unseen enemy sets `lostSight` and the driver waits this tick.
/// Returns `(new trail time, new lost-sight flag, proceed)`.
pub fn driver_sight(
    has_enemy: bool,
    visible: bool,
    trail_time: f64,
    lost_sight: bool,
    now: f64,
) -> (f64, bool, bool) {
    if !has_enemy {
        (now, false, true)
    } else if visible {
        if lost_sight {
            (now, false, true)
        } else {
            (trail_time, false, true)
        }
    } else {
        (trail_time, true, false)
    }
}

/// Team members from the master down the chain (`team`): indices reachable
/// from `master` by following `teamChain` links by index (`None` ends the
/// chain; the caller falls back to `[self]` when no master is set).
pub fn team_members(chain: &[Option<usize>], master: usize) -> Vec<usize> {
    let mut members = Vec::new();
    let mut current = Some(master);
    while let Some(index) = current {
        if members.contains(&index) {
            break;
        }
        members.push(index);
        current = chain.get(index).copied().flatten();
    }
    members
}

/// Team fallback by spawn name (`team`): without a master, a missing
/// `team` value is `[self]`; otherwise every entity sharing the value
/// in table order. `teams` is the spawn `team` per entity
/// (`None` = missing); the caller supplies [`team_members`] for the
/// master-chain case.
pub fn team_by_name(teams: &[Option<&str>], self_index: usize) -> Vec<usize> {
    let team = match teams.get(self_index) {
        Some(team) => *team,
        None => None,
    };
    match team {
        None => vec![self_index],
        Some(team) => teams
            .iter()
            .enumerate()
            .filter(|(_, value)| **value == Some(team))
            .map(|(index, _)| index)
            .collect(),
    }
}

/// Driver link tail (`driverLink`): the last team member's chain points at
/// the driver (the driver itself then tails the master).
pub fn team_link(chain: &mut [Option<usize>], last: usize, driver: usize) {
    if let Some(slot) = chain.get_mut(last) {
        *slot = Some(driver);
    }
}

/// Driver death unlink (`driverDie`): the first team member whose chain
/// points at the driver takes over the driver's own chain link.
pub fn team_unlink(chain: &mut [Option<usize>], master: usize, driver: usize) {
    let driver_chain = chain.get(driver).copied().flatten();
    for member in team_members(chain, master) {
        if chain[member] == Some(driver) {
            chain[member] = driver_chain;
            break;
        }
    }
}

/// `turret_driver_die` monster resume (`driverDie`): after the bound
/// monster death, an ungibbed survivor resumes monster behavior.
pub fn should_resume_monster(gibbed: bool, is_live: bool) -> bool {
    !gibbed && is_live
}

// ---------------------------------------------------------------------------
// `createRogueTurretDefinition` row (TS `turret.ts`). Species stats and
// bounds are single-sourced in `q2_missionpack_support` /
// `q2_missionpack_live_ai`; the aim/fire/wake/activate kernels live in
// `q2_missionpack_support`, `q2_missionpack_live_ai`, and
// `q2_rerelease_live_ai`. Mirrors `gekk_definition` in
// `q2_missionpack_gekk` / `supertank_definition` in
// `q2_rerelease_supertank`.
// ---------------------------------------------------------------------------

use crate::q2_foundation::Q2MonsterDefinition;

/// Assemble the Rerelease `monster_turret` definition row (`m_rogue_turret.cpp`:
/// health 50 + 50 combat armor, gib -100, mass 250, scale 3.5, ±12 bounds,
/// `turret_move_stand`, `blind_fire`).
pub fn rogue_turret_definition() -> Q2MonsterDefinition {
    rogue_turret_definition_for_edition(true)
}

/// Edition-selected Rogue `monster_turret` definition row:
/// Classic Rogue (`rerelease == false`, `rogue/m_turret.c`): `240` HP, `0` armor, scale `1.0`.
/// Rerelease (`rerelease == true`, `m_rogue_turret.cpp`): `50` HP + `50` combat armor, scale `3.5`.
pub fn rogue_turret_definition_for_edition(rerelease: bool) -> Q2MonsterDefinition {
    use crate::q2_missionpack_live_ai::TURRET_BOUNDS;
    use crate::q2_missionpack_support::{
        turret_health_for_edition, turret_scale_for_edition, TURRET_CLASSNAME, TURRET_GIB,
        TURRET_INITIAL_MOVE, TURRET_KIND, TURRET_MASS, TURRET_MODEL,
    };
    Q2MonsterDefinition {
        classname: TURRET_CLASSNAME,
        kind: TURRET_KIND,
        model: TURRET_MODEL,
        health: turret_health_for_edition(rerelease),
        gib_health: TURRET_GIB,
        mass: TURRET_MASS,
        bounds_min: TURRET_BOUNDS.0,
        bounds_max: TURRET_BOUNDS.1,
        scale: turret_scale_for_edition(rerelease),
        initial_move: TURRET_INITIAL_MOVE,
        has_melee: false,
        has_ranged: true,
        blind_fire: true,
        skin: 0,
        count: 0,
        expansion: Some("missionpack"),
    }
}

/// Rerelease turret combat armor power (`50`) and lasersight skin (`0xf2f2f0f0`).
pub const ROGUE_TURRET_COMBAT_ARMOR: i32 = crate::q2_missionpack_support::TURRET_ARMOR_POWER;
pub const ROGUE_TURRET_LASERSIGHT_SKIN: u32 = crate::q2_missionpack_support::TURRET_LASERSIGHT_SKIN;

/// Rerelease turret yaw speed (`10 * skill`).
pub fn rogue_turret_yaw_speed(skill: i32) -> f64 {
    crate::q2_missionpack_support::turret_yaw_speed(skill)
}

// ---------------------------------------------------------------------------
// `turret_invisible_brain` (`quake2-rerelease-dll/rerelease/g_turret.cpp:473-658`,
// also Classic Rogue `rhangar1` ceiling barrier puzzle).
// ---------------------------------------------------------------------------

/// Entity classname for `turret_invisible_brain`.
pub const TURRET_BRAIN_CLASSNAME: &str = "turret_invisible_brain";
/// Ignore line-of-sight trace spawnflag (`SPAWNFLAG_TURRET_BRAIN_IGNORE_SIGHT = 1`).
pub const SPAWNFLAG_TURRET_BRAIN_IGNORE_SIGHT: i32 = 1;
/// Default initial wait before firing on activation (`3.0s`).
pub const TURRET_BRAIN_DEFAULT_WAIT: f64 = 3.0;
/// `FL_TEAMSLAVE` bit set when linking into the breach team chain.
pub const FL_TEAMSLAVE: i32 = 0x0000_0400;

/// Validate `SP_turret_invisible_brain` spawn fields (`g_turret.cpp:631-645`).
pub fn turret_brain_spawn_valid(
    target: Option<&str>,
    killtarget: Option<&str>,
) -> Result<(), &'static str> {
    if killtarget.is_none_or(|s| s.is_empty()) {
        return Err("turret_invisible_brain with no killtarget!\n");
    }
    if target.is_none_or(|s| s.is_empty()) {
        return Err("turret_invisible_brain with no target!\n");
    }
    Ok(())
}

/// Compute `move_origin` `(horiz_dist, yaw, z_diff)` for `turret_brain_link`
/// (`g_turret.cpp:565-575`).
pub fn turret_brain_link_offset(brain_origin: [f64; 3], breach_origin: [f64; 3]) -> [f64; 3] {
    let dx = breach_origin[0] - brain_origin[0];
    let dy = breach_origin[1] - brain_origin[1];
    let horiz = (dx * dx + dy * dy).sqrt();
    let delta = [
        brain_origin[0] - breach_origin[0],
        brain_origin[1] - breach_origin[1],
        brain_origin[2] - breach_origin[2],
    ];
    let yaw = normalize_angle(
        quake_core::math::vector_to_angles_rule(
            quake_contracts::math::Vec3 {
                x: delta[0] as f32,
                y: delta[1] as f32,
                z: delta[2] as f32,
            },
            quake_core::math::VectorToAnglesRule::Native,
        )
        .y as f64,
    );
    [horiz, yaw, delta[2]]
}

/// Outcome of one `turret_brain_think` tick (`g_turret.cpp:475-543`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TurretBrainThinkOutcome {
    /// Updated breach `move_angles`, when target is acquired and in sight.
    pub breach_move_angles: Option<[f64; 3]>,
    /// True when the breach should have `FIRE_FLAG` set (`SPAWNFLAG_TURRET_BREACH_FIRE`).
    pub fire_breach: bool,
    /// True if `self.enemy` was cleared because it died or vanished.
    pub cleared_enemy: bool,
}

/// Live state machine for `turret_invisible_brain` (`g_turret.cpp:473-658`).
#[derive(Clone, Debug, PartialEq)]
pub struct TurretInvisibleBrain {
    pub target: String,
    pub killtarget: String,
    pub targetname: Option<String>,
    pub spawnflags: i32,
    pub delay: f64,
    pub wait: f64,
    pub active: bool,
    pub linked: bool,
    pub deactivated: bool,
    pub activator: Option<i32>,
    pub enemy: Option<i32>,
    pub trail_time: f64,
    pub lost_sight: bool,
    pub attack_finished: f64,
    pub move_origin: [f64; 3],
    pub flags: i32,
}

impl TurretInvisibleBrain {
    /// `SP_turret_invisible_brain`: validates `killtarget` and `target`.
    /// When `targetname` is absent, arms immediate linking; otherwise waits for `activate`.
    pub fn spawn(
        target: Option<&str>,
        killtarget: Option<&str>,
        targetname: Option<&str>,
        spawnflags: i32,
        delay: f64,
        wait: f64,
    ) -> Result<Self, &'static str> {
        turret_brain_spawn_valid(target, killtarget)?;
        let has_targetname = targetname.is_some_and(|s| !s.is_empty());
        Ok(Self {
            target: target.unwrap_or_default().to_string(),
            killtarget: killtarget.unwrap_or_default().to_string(),
            targetname: targetname.filter(|s| !s.is_empty()).map(str::to_string),
            spawnflags,
            delay,
            wait,
            active: !has_targetname,
            linked: false,
            deactivated: false,
            activator: None,
            enemy: None,
            trail_time: 0.0,
            lost_sight: false,
            attack_finished: 0.0,
            move_origin: [0.0; 3],
            flags: 0,
        })
    }

    /// `turret_brain_activate` / `turret_brain_deactivate` (`g_turret.cpp:588-617`):
    /// first use activates and forwards `activator` to the breach/rocket owner;
    /// second use permanently deactivates the brain.
    pub fn trigger(&mut self, activator: Option<i32>, now: f64) -> bool {
        if self.deactivated {
            return false;
        }
        if self.active {
            // `turret_brain_deactivate`
            self.active = false;
            self.deactivated = true;
            return false;
        }
        if self.enemy.is_none() {
            self.enemy = activator;
        }
        let wait_secs = if self.wait != 0.0 {
            self.wait
        } else {
            TURRET_BRAIN_DEFAULT_WAIT
        };
        self.attack_finished = now + wait_secs;
        self.activator = activator;
        self.active = true;
        true
    }

    /// `turret_brain_link` (`g_turret.cpp:547-584`): resolves `killtarget` enemy,
    /// records `move_origin`, marks `FL_TEAMSLAVE`, and returns the forwarded `activator`.
    pub fn link(
        &mut self,
        brain_origin: [f64; 3],
        breach_origin: [f64; 3],
        killtarget_entity: Option<i32>,
    ) -> Option<i32> {
        if killtarget_entity.is_some() {
            self.enemy = killtarget_entity;
        }
        self.move_origin = turret_brain_link_offset(brain_origin, breach_origin);
        self.flags |= FL_TEAMSLAVE;
        self.linked = true;
        self.activator
    }

    /// `turret_brain_think` (`g_turret.cpp:475-543`): aims the breach at the enemy
    /// bounding-box center `(absmin + absmax) * 0.5` and sets `FIRE_FLAG` when
    /// `attack_finished` and reaction delay (`self.delay` or `3 - skill`) have elapsed.
    pub fn think(
        &mut self,
        now: f64,
        skill: i32,
        breach_origin: [f64; 3],
        enemy_inuse: bool,
        enemy_takedamage: bool,
        enemy_health: f64,
        enemy_absmin: [f64; 3],
        enemy_absmax: [f64; 3],
        trace_clear: bool,
    ) -> TurretBrainThinkOutcome {
        let mut outcome = TurretBrainThinkOutcome {
            breach_move_angles: None,
            fire_breach: false,
            cleared_enemy: false,
        };
        if !self.active || self.deactivated {
            return outcome;
        }
        if self.enemy.is_some() && (!enemy_inuse || (enemy_takedamage && enemy_health <= 0.0)) {
            self.enemy = None;
            outcome.cleared_enemy = true;
        }
        if self.enemy.is_none() {
            return outcome;
        }
        let endpos = [
            (enemy_absmin[0] + enemy_absmax[0]) * 0.5,
            (enemy_absmin[1] + enemy_absmax[1]) * 0.5,
            (enemy_absmin[2] + enemy_absmax[2]) * 0.5,
        ];
        if (self.spawnflags & SPAWNFLAG_TURRET_BRAIN_IGNORE_SIGHT) == 0 {
            if trace_clear {
                if self.lost_sight {
                    self.trail_time = now;
                    self.lost_sight = false;
                }
            } else {
                self.lost_sight = true;
                return outcome;
            }
        }
        let dir = [
            endpos[0] - breach_origin[0],
            endpos[1] - breach_origin[1],
            endpos[2] - breach_origin[2],
        ];
        let angles = quake_core::math::vector_to_angles_rule(
            quake_contracts::math::Vec3 {
                x: dir[0] as f32,
                y: dir[1] as f32,
                z: dir[2] as f32,
            },
            quake_core::math::VectorToAnglesRule::Native,
        );
        outcome.breach_move_angles = Some([angles.x as f64, angles.y as f64, angles.z as f64]);
        if now < self.attack_finished {
            return outcome;
        }
        let reaction = if self.delay != 0.0 {
            self.delay
        } else {
            reaction_time(skill)
        };
        if (now - self.trail_time) < reaction {
            return outcome;
        }
        self.attack_finished = now + reaction + 1.0;
        outcome.fire_breach = true;
        outcome
    }
}

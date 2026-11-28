// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack fixbot/turret/medic kernels. Pure core of
//! `src/content/q2/missionpacks/monsters/fixbot.ts`, `turret.ts`, and
//! `medic.ts`, plus the live decision kernels no other module owns.
//! AI wiring, trace, and weapons stay host-bound.

/// Fixbot species stats.
pub const FIXBOT_HEALTH: f64 = 150.0;
pub const FIXBOT_GIB: f64 = 0.0;
pub const FIXBOT_MASS: f64 = 150.0;
pub const FIXBOT_SCALE: f64 = 1.0;
pub const FIXBOT_MODEL: &str = "models/monsters/fixbot/tris.md2";
pub const FIXBOT_CLASSNAME: &str = "monster_fixbot";
pub const FIXBOT_KIND: &str = "fixbot";
pub const FIXBOT_INITIAL_MOVE: &str = "fixbot_move_stand";
/// Fixbot bounds (min/max) and locomotion.
pub const FIXBOT_BOUNDS: ([f64; 3], [f64; 3]) = ([-32.0, -32.0, -24.0], [32.0, 32.0, 24.0]);
/// Fixbot landing trace lengths: long 8096, short 128.
pub const FIXBOT_DROP_LONG: f64 = 8096.0;
pub const FIXBOT_DROP_SHORT: f64 = 128.0;
/// Fixbot patient scan radius (1024) and weld range (32).
pub const FIXBOT_SCAN: f64 = 1024.0;
pub const FIXBOT_WELD: f64 = 32.0;
/// Fixbot pain: <=10 pain3, <=25 painb, else paina.
pub fn fixbot_pain(damage: f64) -> &'static str {
    if damage <= 10.0 {
        "fixbot_move_pain3"
    } else if damage <= 25.0 {
        "fixbot_move_painb"
    } else {
        "fixbot_move_paina"
    }
}

// ---------------------------------------------------------------------------
// `createFixbotDefinition` row (TS `createFixbotDefinition`). The hooks
// (run/attack/walk/pain/die + the named callbacks) execute via
// `q2_missionpack_live_ai`; the moves live in `q2_missionpack_frames`
// (`XATRIX_FIXBOT_MOVES`). Locomotion `fly` has no foundation-row slot:
// the host routes fly AI by kind `fixbot`.
// ---------------------------------------------------------------------------

/// Assemble the `createFixbotDefinition` row (health 150, gib 0, mass 150,
/// scale 1, ±32/32/24 bounds, `fixbot_move_stand`). Mirrors
/// `rogue_turret_definition` in `q2_turrets` over the spec consts above.
/// `has_melee` is false (TS defines no `melee` handler, and the foundation
/// derives `hasMelee = definition.melee !== undefined`); `has_ranged`
/// stays true (TS never clears `hasRangedAttack`); `blind_fire` is false
/// (TS never sets `blindFire`); `skin`/`count` seed 0 as in the siblings.
pub fn fixbot_definition() -> crate::q2_foundation::Q2MonsterDefinition {
    crate::q2_foundation::Q2MonsterDefinition {
        classname: FIXBOT_CLASSNAME,
        kind: FIXBOT_KIND,
        model: FIXBOT_MODEL,
        health: FIXBOT_HEALTH,
        gib_health: FIXBOT_GIB,
        mass: FIXBOT_MASS,
        bounds_min: FIXBOT_BOUNDS.0,
        bounds_max: FIXBOT_BOUNDS.1,
        scale: FIXBOT_SCALE,
        initial_move: FIXBOT_INITIAL_MOVE,
        has_melee: false,
        has_ranged: true,
        blind_fire: false,
        skin: 0,
        count: 0,
        expansion: Some("missionpack"),
    }
}

/// Turret species stats (`m_rogue_turret.cpp` Rerelease: 50 HP + 50 combat armor, `MODEL_SCALE = 3.5`).
pub const TURRET_HEALTH: f64 = 50.0;
/// Turret Rerelease regular combat armor (`50` combat armor).
pub const TURRET_ARMOR_POWER: i32 = 50;
/// Classic Rogue `monster_turret` stats (`rogue/m_turret.c`: 240 HP, no armor, scale 1.0, `yaw_speed = 45`).
pub const TURRET_CLASSIC_HEALTH: f64 = 240.0;
pub const TURRET_CLASSIC_ARMOR_POWER: i32 = 0;
pub const TURRET_CLASSIC_SCALE: f64 = 1.0;
pub const TURRET_CLASSIC_YAW_SPEED: f64 = 45.0;
pub const TURRET_GIB: f64 = -100.0;
pub const TURRET_MASS: f64 = 250.0;
pub const TURRET_SCALE: f64 = 3.5;
/// Edition-selected turret spawn health (`240.0` Classic Rogue, `50.0` Rerelease).
pub fn turret_health_for_edition(rerelease: bool) -> f64 {
    if rerelease {
        TURRET_HEALTH
    } else {
        TURRET_CLASSIC_HEALTH
    }
}
/// Edition-selected turret combat armor (`0` Classic Rogue, `50` Rerelease).
pub fn turret_armor_for_edition(rerelease: bool) -> i32 {
    if rerelease {
        TURRET_ARMOR_POWER
    } else {
        TURRET_CLASSIC_ARMOR_POWER
    }
}
/// Edition-selected turret model scale (`1.0` Classic Rogue, `3.5` Rerelease).
pub fn turret_scale_for_edition(rerelease: bool) -> f64 {
    if rerelease {
        TURRET_SCALE
    } else {
        TURRET_CLASSIC_SCALE
    }
}
/// Turret Rerelease yaw speed (`yaw_speed = 10 * skill`).
pub fn turret_yaw_speed(skill: i32) -> f64 {
    10.0 * skill as f64
}
/// Edition-selected turret yaw speed (`45.0` Classic Rogue, `10.0 * skill` Rerelease).
pub fn turret_yaw_speed_for_edition(skill: i32, rerelease: bool) -> f64 {
    if rerelease {
        turret_yaw_speed(skill)
    } else {
        TURRET_CLASSIC_YAW_SPEED
    }
}
/// Turret Rerelease bullet windup (1.0s) and burst duration (`2.0 + frandom(skill)` at 10Hz).
pub const TURRET_BULLET_WINDUP: f64 = 1.0;
pub fn turret_bullet_burst_duration(skill: i32, random: f64) -> f64 {
    2.0 + random * skill as f64
}
/// Turret Rerelease red lasersight skin (`0xf2f2f0f0`).
pub const TURRET_LASERSIGHT_SKIN: u32 = 0xf2f2f0f0;
pub const TURRET_MODEL: &str = "models/monsters/turret/tris.md2";
pub const TURRET_CLASSNAME: &str = "monster_turret";
pub const TURRET_KIND: &str = "turret";
pub const TURRET_INITIAL_MOVE: &str = "turret_move_stand";
/// Turret `fire` aim lead (partial kernel): within 512 and
/// `random + (3 - skill) * 0.1 < 0.8`. Full TS gate also requires the
/// host to check `!blind` and `(spawnflags & 80) == 0` before calling;
/// the host then leads by `distance / 1000` of the enemy velocity.
pub const TURRET_LEAD_RANGE: f64 = 512.0;
pub fn turret_lead(distance: f64, random: f64, skill: i32) -> bool {
    distance < TURRET_LEAD_RANGE && random + (3 - skill) as f64 * 0.1 < 0.8
}
/// Turret flag-32 trace slack (72).
pub const TURRET_TRACE_SLACK: f64 = 72.0;

/// Medic missionpack species stats (base + commander).
pub const MP_MEDIC_HEALTH: f64 = 300.0;
pub const MP_MEDIC_GIB: f64 = -130.0;
pub const MP_MEDIC_MASS: f64 = 400.0;
pub const MP_MEDIC_SCALE: f64 = 1.0;
pub const MP_MEDIC_MODEL: &str = "models/monsters/medic/tris.md2";
pub const MP_MEDIC_CLASSNAME: &str = "monster_medic";
pub const MP_MEDIC_KIND: &str = "medic";
pub const MP_MEDIC_COMMANDER_HEALTH: f64 = 600.0;
pub const MP_MEDIC_COMMANDER_MASS: f64 = 600.0;
pub const MP_MEDIC_COMMANDER_YAW: f64 = 40.0;
/// Medic blocked-shot chance: 0.25 + 0.05 * skill.
pub fn medic_blocked(skill: i32) -> f64 {
    0.25 + 0.05 * skill as f64
}

// ---------------------------------------------------------------------------
// Live decision kernels: pure think/attack branches of the same three TS
// files (`fixbot.ts` search/laser/roam/vertical, `medic.ts` coop/spawn/
// cable/findDead/checkAttack, `turret.ts` fire/initialize/aim-step/activate)
// that follow the `q2_missionpack_live_ai` pattern
// (registration + executor there; here only what no other module owns).
//
// HOST REMAINDER (documented, not faked): world trace (`game.host.trace`),
// `nearby`/`visible` scans, weapons `fire*` calls, `game.create` spawns,
// `game.move`/`game.schedule` mutation, `findRogueSpawnPoint` search,
// `monsters.respawn`, and combat `damage`/`setHealth` stay host-bound.
// Every function below is a pure branch over the host's inputs: the host
// passes filtered healths/dots/spawnflags/yaw and then performs the effect.
// No function invents a trace result or a spawned entity.
// ---------------------------------------------------------------------------

// --- Fixbot search/laser (`fixbot.ts`) ---

/// Fixbot `search` pick over already-eligible nearby candidates: the index
/// of the highest `maxHealth`, first winning ties (`candidate.maxHealth >
/// best.maxHealth` keeps the earlier entry). The host filters the candidate
/// set (serverFlags, goodGuy, owner, health, nextThink, visible); this only
/// takes the argmax. `None` when no candidate is eligible.
pub fn fixbot_search_pick(max_healths: &[f64]) -> Option<usize> {
    let mut best: Option<usize> = None;
    let mut best_health = f64::NEG_INFINITY;
    for (i, h) in max_healths.iter().enumerate() {
        if best.is_none() || *h > best_health {
            best = Some(i);
            best_health = *h;
        }
    }
    best
}

/// Fixbot `fixbot_fire_laser` branch over the patient health: at/below
/// `gibHealth` stand down; at/below `mass / 10` set `resurrecting` and
/// return; otherwise finalize (upward trace, gib/flag reset, respawn,
/// lift, stand). The dabeam effect, upward trace, `respawn`, and flag
/// resets stay host-bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixbotLaser {
    Stand,
    Resurrecting,
    Finalize,
}

pub fn fixbot_laser(health: f64, gib_health: f64, mass: f64) -> FixbotLaser {
    if health <= gib_health {
        FixbotLaser::Stand
    } else if health <= mass / 10.0 {
        FixbotLaser::Resurrecting
    } else {
        FixbotLaser::Finalize
    }
}

/// Fixbot `verticalGoal` move after the trace: landing vs takeoff.
pub fn fixbot_vertical_move(landing: bool) -> &'static str {
    if landing {
        "fixbot_move_landing"
    } else {
        "fixbot_move_takeoff"
    }
}

/// Fixbot `verticalGoal` trace length along the up vector: long
/// (`FIXBOT_DROP_LONG`, backward `scale(up, -8096)`) vs short
/// (`FIXBOT_DROP_SHORT`, `scale(up, 128)`).
pub fn fixbot_vertical_drop(landing: bool) -> f64 {
    if landing {
        FIXBOT_DROP_LONG
    } else {
        FIXBOT_DROP_SHORT
    }
}

/// Fixbot `change_to_roam` outcome when `search` finds no patient: the
/// first spawnflag bit (16, then 8, then 4) picks landing/takeoff/roam
/// and clears to 32; flag 0 stands (`fixbot_move_stand2`); any other
/// flags stay on `fixbot_move_roamgoal`. The host creates the goal
/// entity, traces, and applies the move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixbotRoam {
    Found,
    Landing,
    Takeoff,
    Roam,
    Stand2,
}

pub fn fixbot_change_to_roam(spawnflags: i32, search_found: bool) -> FixbotRoam {
    if search_found {
        return FixbotRoam::Found;
    }
    if (spawnflags & 16) != 0 {
        FixbotRoam::Landing
    } else if (spawnflags & 8) != 0 {
        FixbotRoam::Takeoff
    } else if (spawnflags & 4) != 0 {
        FixbotRoam::Roam
    } else if spawnflags == 0 {
        FixbotRoam::Stand2
    } else {
        FixbotRoam::Roam
    }
}

/// Fixbot `fly_vertical2` leave gate: `turn()` (`Math.trunc(length)`
/// to the goal) below 32 drops the goal. The host passes the
/// truncated distance and performs `leaveGoal`.
pub fn fixbot_fly_vertical2_leave(distance: f64) -> bool {
    distance < FIXBOT_WELD
}

/// Fixbot `roam_goal` ray yaw offsets: 12 rays from
/// `FIXBOT_ROAM_RANGE` forward, yaw `+i * 30` for `i < 6` else
/// `-(i - 6) * 30`, longest trace wins (first max, via
/// `fixbot_search_pick` over the truncated lengths). Traces stay
/// host-bound.
pub const FIXBOT_ROAM_RAYS: usize = 12;
/// Fixbot `roam_goal` ray length (8192).
pub const FIXBOT_ROAM_RANGE: f64 = 8192.0;

pub fn fixbot_roam_yaw_offset(index: usize) -> f64 {
    if index < 6 {
        index as f64 * 30.0
    } else {
        -((index - 6) as f64 * 30.0)
    }
}

/// Fixbot `fly_vertical` shotgun spread: `500 + frame - takeoff_01`
/// (`takeoff_01` frame 105), 10 shots, host fires `fireShotgun`.
pub const FIXBOT_TAKEOFF_01_FRAME: i32 = 105;
pub const FIXBOT_SHOTGUN_SHOTS: usize = 10;

pub fn fixbot_shotgun_spread(frame: i32) -> f64 {
    500.0 + frame as f64 - FIXBOT_TAKEOFF_01_FRAME as f64
}

/// Fixbot `fly_vertical` landing-frame leave: `landing_58` (88) or
/// `takeoff_16` (120) drops the goal.
pub const FIXBOT_LANDING_58_FRAME: i32 = 88;
pub const FIXBOT_TAKEOFF_16_FRAME: i32 = 120;

pub fn fixbot_landing_frame_hit(frame: i32) -> bool {
    frame == FIXBOT_LANDING_58_FRAME || frame == FIXBOT_TAKEOFF_16_FRAME
}

// --- Medic coop/spawn (`medic.ts`) ---

/// `pickRogueCoopTarget` index over the host-filtered visible-player list
/// (live players, coop mode): `min(len - 1, floor(random * len))`, `None`
/// when the list is empty. The host filters; this only picks the slot.
pub fn pick_rogue_coop(player_count: usize, random: f64) -> Option<usize> {
    if player_count == 0 {
        return None;
    }
    let slot = (random * player_count as f64).floor() as usize;
    Some(slot.min(player_count - 1))
}

/// Medic reinforcement offsets (`reinforcementPositions`): front positions
/// passed through `projectFlash` by the host, z + 10 before the spawn
/// search. Behind spawns negate x/y.
pub const MEDIC_SPAWN_POSITIONS: [[f64; 3]; 5] = [
    [80.0, 0.0, 0.0],
    [40.0, 60.0, 0.0],
    [40.0, -60.0, 0.0],
    [0.0, 80.0, 0.0],
    [0.0, -80.0, 0.0],
];

/// `eachSpawn` reinforcement index for iteration `i` at summon `strength`:
/// `strength - i - (i % 2)`. The host walks positions 0..count and breaks
/// on the first successful spawn check.
pub fn medic_spawn_index(strength: i32, i: i32) -> i32 {
    strength - i - (i % 2)
}

/// `medic_spawngrows` growth flag: `index > 3 ? 1 : 0` (`rogueSpawnGrow`).
pub fn medic_spawn_grow(index: i32) -> bool {
    index > 3
}

/// `angleModScaled`: ((trunc(a * 65536 / 360) & 65535) * 360) / 65536.
pub fn medic_angle_mod(angle: f64) -> f64 {
    ((angle * 65536.0 / 360.0).trunc() as i64 & 65535) as f64 * 360.0 / 65536.0
}

/// `medic_spawngrows` manual-steering hold: hold the frame while yaw is
/// more than 0.1 from `ideal_yaw` (both compared through `angleModScaled`).
pub fn medic_spawngrows_hold(yaw: f64, ideal_yaw: f64) -> bool {
    (medic_angle_mod(yaw) - ideal_yaw).abs() > 0.1
}

/// Medic `cableOffsets` (`medic.ts`): `projectFlash` source points
/// indexed by `frame - attack42` (attack42 frame 218). The last two
/// entries duplicate, as in TS.
pub const MEDIC_CABLE_FIRST_FRAME: i32 = 218;
pub const MEDIC_CABLE_OFFSETS: [[f64; 3]; 10] = [
    [45.0, -9.2, 15.5],
    [48.4, -9.7, 15.2],
    [47.8, -9.8, 15.8],
    [47.3, -9.3, 14.3],
    [45.4, -10.1, 13.1],
    [41.9, -12.7, 12.0],
    [37.8, -15.8, 11.2],
    [34.3, -18.4, 10.7],
    [32.7, -19.7, 10.4],
    [32.7, -19.7, 10.4],
];

/// `cable` source point for the current frame: `None` outside
/// `attack42..attack42 + 10`. The host projects through `projectFlash`
/// and traces.
pub fn medic_cable_offset(frame: i32) -> Option<[f64; 3]> {
    let index = frame - MEDIC_CABLE_FIRST_FRAME;
    if index < 0 || index as usize >= MEDIC_CABLE_OFFSETS.len() {
        None
    } else {
        Some(MEDIC_CABLE_OFFSETS[index as usize])
    }
}

/// Medic `cable` frame actions (`medic.ts`): attack43 sets
/// `resurrecting`/`canTakeDamage = false` plus heal effects, attack44
/// plays the attack sound, attack50 runs the revive flag reset +
/// clear-trace gate + `respawn` + enemy restore. The host performs
/// each effect.
pub const MEDIC_ATTACK43_FRAME: i32 = 219;
pub const MEDIC_ATTACK44_FRAME: i32 = 220;
pub const MEDIC_ATTACK50_FRAME: i32 = 226;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MedicCableFrame {
    None,
    Resurrect,
    Sound,
    Revive,
}

pub fn medic_cable_frame(frame: i32) -> MedicCableFrame {
    if frame == MEDIC_ATTACK43_FRAME {
        MedicCableFrame::Resurrect
    } else if frame == MEDIC_ATTACK44_FRAME {
        MedicCableFrame::Sound
    } else if frame == MEDIC_ATTACK50_FRAME {
        MedicCableFrame::Revive
    } else {
        MedicCableFrame::None
    }
}

/// Medic `findDead` scan (`medic.ts`): radius 400 when stand-ground,
/// else 1024; distance <= 32 is skipped; the highest `maxHealth`
/// wins (first on ties); a hit stamps `timestamp = now + 10`. The
/// host filters corpse eligibility and stamps the timestamp.
pub const MEDIC_FIND_DEAD_RADIUS_STAND: f64 = 400.0;
pub const MEDIC_FIND_DEAD_RADIUS: f64 = 1024.0;
pub const MEDIC_FIND_DEAD_MIN_DIST: f64 = 32.0;
pub const MEDIC_FIND_DEAD_STAMP: f64 = 10.0;

pub fn medic_find_dead_radius(stand_ground: bool) -> f64 {
    if stand_ground {
        MEDIC_FIND_DEAD_RADIUS_STAND
    } else {
        MEDIC_FIND_DEAD_RADIUS
    }
}

/// `findDead` pick: the index of the highest `maxHealth` among
/// candidates whose distance exceeds `MEDIC_FIND_DEAD_MIN_DIST`
/// (first winning ties). `distances`/`max_healths` are the host's
/// post-filter scan order; `None` when every candidate is within
/// range or the scan is empty.
pub fn medic_find_dead_pick(distances: &[f64], max_healths: &[f64]) -> Option<usize> {
    let mut best: Option<usize> = None;
    let mut best_health = f64::NEG_INFINITY;
    for i in 0..distances.len().min(max_healths.len()) {
        if !matches!(
            distances[i].partial_cmp(&MEDIC_FIND_DEAD_MIN_DIST),
            Some(std::cmp::Ordering::Greater)
        ) {
            continue;
        }
        if best.is_none() || max_healths[i] > best_health {
            best = Some(i);
            best_health = max_healths[i];
        }
    }
    best
}

/// Medic `cable` trace-failure branch (`medic.ts`): world-hit traces
/// retry via `medicTries` (`> 1` aborts and marks the patient,
/// otherwise increment + cleanup), other blocks abort outright.
/// `medic_tries` is the patient's `medicTries` before this frame;
/// the host increments/prints and performs abort/cleanup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MedicCableTries {
    AbortMark,
    CleanupRetry,
}

pub fn medic_cable_tries(medic_tries: i32) -> MedicCableTries {
    if medic_tries > 1 {
        MedicCableTries::AbortMark
    } else {
        MedicCableTries::CleanupRetry
    }
}

/// Medic `cable` too-close abort (`medic.ts`): `length(start -
/// target.origin) < 32` aborts with a gib.
pub fn medic_cable_close(distance: f64) -> bool {
    distance < MEDIC_FIND_DEAD_MIN_DIST
}

/// Medic `checkAttack` medic branch (`medic.ts`): dead enemy aborts,
/// expired `timestamp` aborts (and clears), inside 410 attacks,
/// otherwise straight. Non-medic `checkAttack` routing lives in
/// `q2_missionpack_live_ai`; the host performs abort/attack.
pub const MEDIC_CHECK_ATTACK_RANGE: f64 = 410.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MedicCheckAttack {
    Abort,
    Attack,
    Straight,
}

pub fn medic_check_attack_medic(
    enemy_alive: bool,
    timestamp_expired: bool,
    distance: f64,
) -> MedicCheckAttack {
    if !enemy_alive || timestamp_expired {
        MedicCheckAttack::Abort
    } else if distance < MEDIC_CHECK_ATTACK_RANGE {
        MedicCheckAttack::Attack
    } else {
        MedicCheckAttack::Straight
    }
}

// --- Turret fire/setup (`turret.ts`) ---

/// `fire` aim gate: the computed direction must agree with the body
/// forward (`dot >= 0.98`), else nothing fires.
pub fn turret_fire_aimed(dot: f64) -> bool {
    dot >= 0.98
}

/// `fire` trace gate (`targetOrWorld`): `none`/`world` hits pass; actor
/// hits pass only for the world actor or the current enemy. The host
/// supplies which arrived; blind fire has no trace and skips this gate.
pub fn turret_trace_at_target(
    hit_is_none_or_world: bool,
    hit_is_world_actor: bool,
    hit_is_enemy: bool,
) -> bool {
    hit_is_none_or_world || hit_is_world_actor || hit_is_enemy
}

/// Turret `aim` pitch/yaw delta normalization (`turret.ts`): pitch
/// wraps at 360 then at 90, yaw wraps only if it lands outside
/// +-180. The host applies these deltas; `turret_angle_step`
/// composes them.
pub fn turret_pitch_move(ideal: f64, body: f64) -> f64 {
    let mut delta = ideal - body;
    while delta >= 360.0 {
        delta -= 360.0;
    }
    if delta >= 90.0 {
        delta -= 360.0;
    }
    while delta <= -360.0 {
        delta += 360.0;
    }
    if delta <= -90.0 {
        delta += 360.0;
    }
    delta
}

pub fn turret_yaw_move(ideal: f64, body: f64) -> f64 {
    let mut delta = ideal - body;
    if delta >= 180.0 {
        delta -= 360.0;
    }
    if delta <= -180.0 {
        delta += 360.0;
    }
    delta
}

/// Turret `aim` body step (`turret.ts`): the clamped ideal angle
/// moves toward the body by at most `yaw_speed` per frame through
/// `angleModScaled` (`medic_angle_mod`). An already-aligned axis is
/// left untouched (no quantization). The host writes the body
/// angles.
pub fn turret_angle_step(
    body_pitch: f64,
    body_yaw: f64,
    ideal_pitch: f64,
    ideal_yaw: f64,
    yaw_speed: f64,
) -> (f64, f64) {
    let pitch = if ideal_pitch == body_pitch {
        body_pitch
    } else {
        medic_angle_mod(
            body_pitch + turret_pitch_move(ideal_pitch, body_pitch).clamp(-yaw_speed, yaw_speed),
        )
    };
    let yaw = if ideal_yaw == body_yaw {
        body_yaw
    } else {
        medic_angle_mod(
            body_yaw + turret_yaw_move(ideal_yaw, body_yaw).clamp(-yaw_speed, yaw_speed),
        )
    };
    (pitch, yaw)
}

/// Turret `activate` push direction (`turret.ts`): pitch 270 -> up,
/// pitch 90 -> down, yaw cardinals -> axis unit vectors, else zero.
/// The host moves the turret (and base) 32 along it.
pub fn turret_activate_forward(angles_x: f64, angles_y: f64) -> [f64; 3] {
    if angles_x == 270.0 {
        [0.0, 0.0, 1.0]
    } else if angles_x == 90.0 {
        [0.0, 0.0, -1.0]
    } else if angles_y == 0.0 {
        [1.0, 0.0, 0.0]
    } else if angles_y == 90.0 {
        [0.0, 1.0, 0.0]
    } else if angles_y == 180.0 {
        [-1.0, 0.0, 0.0]
    } else if angles_y == 270.0 {
        [0.0, -1.0, 0.0]
    } else {
        [0.0, 0.0, 0.0]
    }
}

/// Turret `walk` frame gate (`turret.ts`): below `run01` (8) the
/// gun readies, thereafter it seeks. `run` uses the same run01
/// gate (`q2_missionpack_live_ai` `run_dispatch`).
pub const TURRET_RUN01_FRAME: i32 = 8;

pub fn turret_walk_move(frame: i32) -> &'static str {
    if frame < TURRET_RUN01_FRAME {
        "turret_move_ready_gun"
    } else {
        "turret_move_seek"
    }
}

/// Turret `afterSpawn` skin by spawnflags: bit 16 -> 1, else bit 32 -> 2, else
/// `None` (host sets bit 8 instead).
pub fn turret_skin(spawnflags: i32) -> Option<i32> {
    if (spawnflags & 16) != 0 {
        Some(1)
    } else if (spawnflags & 32) != 0 {
        Some(2)
    } else {
        None
    }
}

/// `afterSpawn` wall orientation from the body angles: pitch 90 -> -1,
/// pitch 270 -> -2, otherwise truncated yaw.
pub fn turret_wall_orientation(angles_x: f64, angles_y: f64) -> i32 {
    if angles_x == 90.0 {
        -1
    } else if angles_x == 270.0 {
        -2
    } else {
        angles_y.trunc() as i32
    }
}

/// `afterSpawn` wall bounds per orientation; unknown orientation builds
/// no wall (`None`).
pub fn turret_wall_bounds(orientation: i32) -> Option<([f64; 3], [f64; 3])> {
    Some(match orientation {
        -1 => ([-16.0, -16.0, -8.0], [16.0, 16.0, 0.0]),
        -2 => ([-16.0, -16.0, 0.0], [16.0, 16.0, 8.0]),
        0 => ([-8.0, -16.0, -16.0], [0.0, 16.0, 16.0]),
        90 => ([-16.0, -8.0, -16.0], [16.0, 0.0, 16.0]),
        180 => ([0.0, -16.0, -16.0], [8.0, 16.0, 16.0]),
        270 => ([-16.0, 0.0, -16.0], [16.0, 8.0, 16.0]),
        _ => return None,
    })
}

/// `initialize` body shift per `turretOrientation` (`trunc(yaw)`): the
/// origin delta and, for the ceiling/floor orientations, the replacement
/// (pitch, yaw); unknown orientation shifts nothing (`None`).
pub fn turret_initialize_shift(orientation: i32) -> Option<([f64; 3], Option<(f64, f64)>)> {
    Some(match orientation {
        -1 => ([0.0, 0.0, 2.0], Some((270.0, 0.0))),
        -2 => ([0.0, 0.0, -2.0], Some((90.0, 0.0))),
        0 => ([2.0, 0.0, 0.0], None),
        90 => ([0.0, 2.0, 0.0], None),
        180 => ([-2.0, 0.0, 0.0], None),
        270 => ([0.0, -2.0, 0.0], None),
        _ => return None,
    })
}

// --- Medic dodge/moves (`medic.ts` duck/sidestep/attacking) ---

/// `attacking`: the current move is one of the four medic attack moves.
/// Drives the `duck`/`sidestep` early-outs below.
pub fn medic_attacking(current_move: &str) -> bool {
    matches!(
        current_move,
        "medic_move_attackHyperBlaster"
            | "medic_move_attackCable"
            | "medic_move_attackBlaster"
            | "medic_move_callReinforcements"
    )
}

/// `duck` early-out: medics never duck, and an attacking medic cancels the
/// duck (`ducked = false`). The caller stamps `duckWait` with
/// `medic_duck_wait`, ducks, sets `nextFrame = duck1` (131), and moves to
/// `medic_move_duck`.
pub fn medic_should_duck(medic: bool, attacking: bool) -> bool {
    !medic && !attacking
}

/// `duck` wait stamp: `now + eta + (skill == 0 ? 1 : 0.1 * (3 - skill))`.
pub fn medic_duck_wait(now: f64, eta: f64, skill: i32) -> f64 {
    now + eta
        + if skill == 0 {
            1.0
        } else {
            0.1 * (3 - skill) as f64
        }
}

/// `duck` move frame (`duck1`).
pub const MEDIC_DUCK1_FRAME: i32 = 131;

/// `sidestep` outcome: an attacking medic above skill 0 cancels the dodge;
/// otherwise the run move is set (unless already running).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MedicSidestep {
    Cancel,
    Run,
    Stay,
}

pub fn medic_sidestep(attacking: bool, skill: i32, current_move: &str) -> MedicSidestep {
    if attacking && skill != 0 {
        MedicSidestep::Cancel
    } else if current_move == "medic_move_run" {
        MedicSidestep::Stay
    } else {
        MedicSidestep::Run
    }
}

/// `medicSound` branch: the base medic (`mass == 400`) uses the
/// `medic/<name>.wav` set; any other mass uses the commander set.
pub fn medic_sound_commander(mass: f64) -> bool {
    mass != MP_MEDIC_MASS
}

/// `abort` patient mark slot (`badMedic1`/`badMedic2`): when the previous
/// claimant is a medic-class entity the new claimant is tracked in slot 2,
/// otherwise slot 1. `previous_is_medic_claimant` folds the TS null check
/// (`previous !== null`) with the `monster_medic` prefix check.
pub fn medic_abort_mark_slot(previous_is_medic_claimant: bool) -> u8 {
    if previous_is_medic_claimant {
        2
    } else {
        1
    }
}

/// `abort` gib damage over the patient gib threshold: `500` when the
/// threshold is zero, else `-threshold`.
pub fn medic_abort_gib_damage(threshold: f64) -> f64 {
    if threshold == 0.0 {
        500.0
    } else {
        -threshold
    }
}

/// `medic_finish_spawn` coop enemy: repick when the first pick equals the
/// parent's enemy (and is present); fall back to the parent's enemy when the
/// (re)pick is empty. `first`/`second` are the two `pick_rogue_coop` slots
/// (already filtered/picked by the host).
pub fn medic_coop_enemy(
    first: Option<u32>,
    second: Option<u32>,
    parent_enemy: Option<u32>,
) -> Option<u32> {
    let enemy = if first.is_some() && first == parent_enemy {
        second
    } else {
        first
    };
    enemy.or(parent_enemy)
}

/// `cable` beam start forward offset (8).
pub const MEDIC_CABLE_FORWARD: f64 = 8.0;

/// `cable` beam end height: `origin.z + (bounds.min.z + bounds.max.z) / 2`.
pub fn medic_cable_beam_end_z(origin_z: f64, bounds_min_z: f64, bounds_max_z: f64) -> f64 {
    origin_z + (bounds_min_z + bounds_max_z) / 2.0
}

/// `medic_determine_spawn` steering yaw after a behind-spawn success:
/// `angleModScaled(yaw) + 180`, wrapped down by 360 when above 360.
pub fn medic_behind_ideal_yaw(yaw: f64) -> f64 {
    let yaw = medic_angle_mod(yaw) + 180.0;
    if yaw > 360.0 {
        yaw - 360.0
    } else {
        yaw
    }
}

/// `medic_fire_blaster` damage: 3 against the tesla variant, else 2. The
/// host resolves the edition-specific tesla classname
/// (`tesla_mine` rerelease, `tesla` classic).
pub fn medic_blaster_damage(enemy_is_tesla: bool) -> f64 {
    if enemy_is_tesla {
        3.0
    } else {
        2.0
    }
}

/// Spawn ceremony frames (`medic_start_spawn` -> `attack48`, `cleanup` ->
/// `attack52`, `medic_determine_spawn`/`medic_spawngrows` failure ->
/// `attack53`).
pub const MEDIC_ATTACK48_FRAME: i32 = 224;
pub const MEDIC_ATTACK52_FRAME: i32 = 228;
pub const MEDIC_ATTACK53_FRAME: i32 = 229;

/// `medic_determine_spawn` failure frame: both the front and behind spawn
/// checks failed, so the ceremony ends on `attack53`; on success the move
/// stays on `attack48` (already stamped by `medic_start_spawn`).
pub fn medic_determine_spawn_frame(spawn_ok: bool) -> Option<i32> {
    if spawn_ok {
        None
    } else {
        Some(MEDIC_ATTACK53_FRAME)
    }
}

/// `checkAttack` non-medic branch (`medic.ts`): invisible player with
/// slots > 2 goes blind; the blocked roll (0.8, slots > 5, range > 150)
/// marks the medic blocked and attacks; stand-ground above skill 0 attacks;
/// otherwise the host falls through to `defaultCheckAttack`.
/// `enemy_is_player` folds the TS null check with `isPlayer`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MedicCheckAttackNonMedic {
    Blind,
    MissileBlocked,
    MissileStand,
    Fallthrough,
}

pub fn medic_check_attack_nonmedic(
    enemy_is_player: bool,
    visible: bool,
    slots: i32,
    random: f64,
    distance: f64,
    skill: i32,
    stand_ground: bool,
) -> MedicCheckAttackNonMedic {
    if enemy_is_player && !visible && slots > 2 {
        MedicCheckAttackNonMedic::Blind
    } else if random < 0.8 && slots > 5 && distance > 150.0 {
        MedicCheckAttackNonMedic::MissileBlocked
    } else if skill > 0 && stand_ground {
        MedicCheckAttackNonMedic::MissileStand
    } else {
        MedicCheckAttackNonMedic::Fallthrough
    }
}

// --- Fixbot search/scan/weld (`fixbot.ts`) ---

/// `run`: stand-ground vs run move.
pub fn fixbot_run_move(stand_ground: bool) -> &'static str {
    if stand_ground {
        "fixbot_move_stand"
    } else {
        "fixbot_move_run"
    }
}

/// `ai_facing`: in front of the goal -> forward move, else turn toward it
/// (`turn()`, no move).
pub fn fixbot_ai_facing(in_front: bool) -> Option<&'static str> {
    if in_front {
        Some("fixbot_move_forward")
    } else {
        None
    }
}

/// `use_scanner` fresh-scan candidacy with the 1024 radius applied by the
/// host: repair objects at 100+ health that are visible. The `serverFlags`,
/// `goodGuy`, `owner`, `nextThink` filters stay host-bound.
pub fn fixbot_scanner_candidate(health: f64, is_object_repair: bool, visible: bool) -> bool {
    is_object_repair && health >= 100.0 && visible
}

/// `use_scanner` fresh-find follow-up: within weld range starts welding.
pub fn fixbot_scanner_new_target(distance: f64) -> Option<&'static str> {
    if distance < FIXBOT_WELD {
        Some("fixbot_move_weld_start")
    } else {
        None
    }
}

/// `use_scanner` with the goal already set: drops a missing goal, leaves a
/// non-repair goal up close or when stuck, welds a repair goal up close,
/// stands under a repair goal when stuck, else waits. `goal_is_repair`
/// names the current goal's repair-ness (`None` = no goal); `moved` is
/// the raw distance travelled since `ai_movetogoal` (this kernel
/// truncates per TS `Math.trunc` before the stuck check).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixbotScannerMove {
    Drop,
    Leave,
    WeldStart,
    Stand,
    None,
}

pub fn fixbot_scanner_goal_move(
    goal_is_repair: Option<bool>,
    distance: f64,
    moved: f64,
) -> FixbotScannerMove {
    match goal_is_repair {
        None => FixbotScannerMove::Drop,
        Some(is_repair) => {
            if distance < FIXBOT_WELD {
                if is_repair {
                    FixbotScannerMove::WeldStart
                } else {
                    FixbotScannerMove::Leave
                }
            } else if moved.trunc() == 0.0 {
                if is_repair {
                    FixbotScannerMove::Stand
                } else {
                    FixbotScannerMove::Leave
                }
            } else {
                FixbotScannerMove::None
            }
        }
    }
}

/// `weldstate` frames (`weldstart_10`, `weldmiddle_07`) and the heal amount.
pub const FIXBOT_WELDSTART_10_FRAME: i32 = 197;
pub const FIXBOT_WELDMIDDLE_07_FRAME: i32 = 204;
/// `weldstate` heals 10 per middle frame (`setHealth(hp - 10)`).
pub const FIXBOT_WELD_DAMAGE: f64 = 10.0;

/// `weldstate` frame branch: start -> weld; middle -> heal or weld-end when
/// the patient is below zero health (the host frees the enemy owner);
/// any other frame clears the goal and stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixbotWeldstate {
    Weld,
    WeldEnd,
    Heal,
    Stand,
}

pub fn fixbot_weldstate(frame: i32, patient_health: f64) -> FixbotWeldstate {
    if frame == FIXBOT_WELDSTART_10_FRAME {
        FixbotWeldstate::Weld
    } else if frame == FIXBOT_WELDMIDDLE_07_FRAME {
        if patient_health <= 0.0 {
            FixbotWeldstate::WeldEnd
        } else {
            FixbotWeldstate::Heal
        }
    } else {
        FixbotWeldstate::Stand
    }
}

/// `fixbot_fire_welder` spark color: `0xe0 + floor(random * 8)`.
pub fn fixbot_welder_color(random: f64) -> i32 {
    0xe0 + (random * 8.0).floor() as i32
}

/// `fixbot_fire_welder` sound: plays only when `random > 0.8`, picking
/// welder1/2/3 by the second roll's thirds.
pub fn fixbot_welder_sound(random: f64, r: f64) -> Option<&'static str> {
    if random <= 0.8 {
        return None;
    }
    if r < 0.33 {
        Some("misc/welder1.wav")
    } else if r < 0.66 {
        Some("misc/welder2.wav")
    } else {
        Some("misc/welder3.wav")
    }
}

/// `fixbot_fire_blaster` shot: blaster 15 at speed 1000 with 8 effects,
/// aimed from the flash offset 58.
pub const FIXBOT_BLASTER_DAMAGE: f64 = 15.0;
pub const FIXBOT_BLASTER_SPEED: f64 = 1000.0;
pub const FIXBOT_BLASTER_EFFECTS: i32 = 8;
pub const FIXBOT_BLASTER_OFFSET: f64 = 58.0;

/// `fixbot_fire_laser` upward headroom trace length (48 up) and the
/// blocking-victim gib write (`setHealth(-1000)`).
pub const FIXBOT_LASER_LIFT: f64 = 48.0;
pub const FIXBOT_LASER_GIB: f64 = -1000.0;

// --- Turret fire/setup (`turret.ts` attack/start/wake/die) ---

/// `attack`/`aim` frames (`active01`, `pow01`); `run01` already names
/// the shared `TURRET_RUN01_FRAME` gate.
pub const TURRET_ACTIVE01_FRAME: i32 = 2;
pub const TURRET_POW01_FRAME: i32 = 10;

/// `startMode`: manual when spawnflag 128 is set, else automatic.
pub fn turret_start_mode(spawnflags: i32) -> &'static str {
    if (spawnflags & 128) != 0 {
        "manual"
    } else {
        "automatic"
    }
}

/// `initialize` spawnflag normalization: with no weapon bit (120) the
/// blaster bit (8) is set; the push bit (64) is cleared into the blaster
/// bit. Other bits (128 manual, 16/32 weapons) pass through.
pub fn turret_normalize_spawnflags(spawnflags: i32) -> i32 {
    let mut flags = spawnflags;
    if (flags & 120) == 0 {
        flags |= 8;
    }
    if (flags & 64) != 0 {
        flags = (flags & !64) | 8;
    }
    flags
}

/// `attack` frame gate: at/after `run01` the gun may fire; below it the
/// move readies (`turret_move_ready_gun`).
pub fn turret_attack_can_fire(frame: i32) -> bool {
    frame >= TURRET_RUN01_FRAME
}

/// `attack` move after the frame gate: non-blind fires; blind fires only
/// when the host's chance/delay/target gate passes (see
/// `turret_blind_chance` in `q2_missionpack_live_ai`).
pub fn turret_attack_move(blind: bool, blind_fires: bool) -> Option<&'static str> {
    if blind {
        if blind_fires {
            Some("turret_move_fire_blind")
        } else {
            None
        }
    } else {
        Some("turret_move_fire")
    }
}

/// Blind-fire delay advance: `delay + 3.4 + random * 4`.
pub fn turret_blind_delay_next(delay: f64, random: f64) -> f64 {
    delay + 3.4 + random * 4.0
}

/// `wake` randomized initial frame: `floor(random * 2)`.
pub fn turret_wake_frame(random: f64) -> i32 {
    (random * 2.0).floor() as i32
}

/// `die` debris launch speeds (four `debris1` chunks).
pub fn turret_debris_speeds() -> [f64; 4] {
    [1.0, 2.0, 1.0, 2.0]
}

/// `fire` weapon kind for one shot: blaster (8) outranks bullet (16,
/// direct fire only), which outranks rocket (32). The rocket 72 trace
/// gate (`TURRET_TRACE_SLACK`) stays host-bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurretFireKind {
    Blaster,
    Bullet,
    Rocket,
}

/// `fire` branch selection for `TurretFire` (`blind = false`) and
/// `TurretFireBlind`. `None` means no weapon fired.
pub fn turret_fire_kind(spawnflags: i32, blind: bool) -> Option<TurretFireKind> {
    if (spawnflags & 8) != 0 {
        Some(TurretFireKind::Blaster)
    } else if !blind && (spawnflags & 16) != 0 {
        Some(TurretFireKind::Bullet)
    } else if (spawnflags & 32) != 0 {
        Some(TurretFireKind::Rocket)
    } else {
        None
    }
}

/// `fire` per-weapon shot parameters for one shot. `speed` is the host's
/// computed projectile speed (`turret_rocket_speed` when flag 32, else
/// 600/800/1000 by skill); blaster blind fire overrides it to 1000.
/// TS call args: blaster `fireBlaster(..., 20, speed, 8)`,
/// bullet `fireBullet(..., 4, 0, 300, 500, 0)`,
/// rocket `fireRocket(..., 50, speed, 70, 50)`.
/// Bullet slots carry the spread args positionally: `speed` holds the
/// horizontal spread (300), `radius_damage` the vertical spread (500),
/// `radius` the kick (0), and `effects` the mod (0); bullets have no
/// projectile-speed arg.
pub struct TurretFireParams {
    pub kind: TurretFireKind,
    pub damage: f64,
    pub speed: f64,
    pub radius: f64,
    pub radius_damage: f64,
    pub effects: i32,
    pub flash: i32,
}

pub fn turret_fire_params(kind: TurretFireKind, speed: f64, blind: bool) -> TurretFireParams {
    turret_fire_params_for_edition(kind, speed, blind, true)
}

/// Edition-selected turret fire parameters:
/// Classic Rogue (`rerelease == false`, `rogue/m_turret.c`): `20 / 4 / 50` damage, blind blaster speed `1000`.
/// Rerelease (`rerelease == true`, `m_rogue_turret.cpp`): `8 / 2 / 40` damage, blind blaster speed `800`.
pub fn turret_fire_params_for_edition(
    kind: TurretFireKind,
    speed: f64,
    blind: bool,
    rerelease: bool,
) -> TurretFireParams {
    let default_blaster_speed = if rerelease { 800.0 } else { 1000.0 };
    match kind {
        TurretFireKind::Blaster => TurretFireParams {
            kind,
            damage: if rerelease { 8.0 } else { 20.0 },
            speed: if blind || speed == 0.0 {
                default_blaster_speed
            } else {
                speed
            },
            radius: 0.0,
            radius_damage: 0.0,
            effects: 8,
            flash: 143,
        },
        TurretFireKind::Bullet => TurretFireParams {
            kind,
            damage: if rerelease { 2.0 } else { 4.0 },
            speed: 300.0,
            radius: 0.0,
            radius_damage: 500.0,
            effects: 0,
            flash: 141,
        },
        TurretFireKind::Rocket => TurretFireParams {
            kind,
            damage: if rerelease { 40.0 } else { 50.0 },
            speed: if speed == 0.0 { 650.0 } else { speed },
            radius: 70.0,
            radius_damage: if rerelease { 40.0 } else { 50.0 },
            effects: 0,
            flash: 142,
        },
    }
}

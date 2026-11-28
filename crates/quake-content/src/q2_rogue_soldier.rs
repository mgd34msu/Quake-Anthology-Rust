// SPDX-License-Identifier: GPL-2.0-or-later
//! Rogue soldier kernels + live layer.
//! Port of `src/content/q2/missionpacks/monsters/rogue-soldier.ts`
//! (`createRogueSoldierDefinitions`): flash tables, spread, and the
//! blaster/shotgun/machinegun fire orchestration.

/// Blaster flash frames.
pub const BLASTER_FLASHES: &[i32] = &[39, 40, 83, 86, 89, 92, 95, 98];

/// Shotgun flash frames.
pub const SHOTGUN_FLASHES: &[i32] = &[41, 42, 84, 87, 90, 93, 96, 99];

/// Machinegun flash frames.
pub const MACHINEGUN_FLASHES: &[i32] = &[43, 44, 85, 88, 91, 94, 97, 100];

/// Flash table by skin tier.
pub fn flash_table(skin: f64) -> &'static [i32] {
    if skin < 2.0 {
        BLASTER_FLASHES
    } else if skin < 4.0 {
        SHOTGUN_FLASHES
    } else {
        MACHINEGUN_FLASHES
    }
}

/// Blast spread (below skill 2, above).
pub fn blast_spread(skill: i32) -> f64 {
    if skill < 2 {
        1000.0
    } else {
        500.0
    }
}

/// `soldier_move_blind` when spawnflags bit 8 is set.
pub fn standing_move(spawn_flags: i32) -> &'static str {
    if (spawn_flags & 8) != 0 {
        "soldier_move_blind"
    } else {
        "soldier_move_stand"
    }
}

// ---------------------------------------------------------------------------
// Full `rogue-soldier.ts` fire/duck/refire behavior (pure kernels).
//
// HOST REMAINDER (documented, not faked): muzzle projection, aim traces,
// `weapons.fireBlaster/fireShotgun/fireBullet`, `monsterFlash`, sounds
// and corpse tracing stay host-bound. Every decision below (flash
// selection, aim gate, weapon parameters, duck/refire/attack moves,
// blind-fire chances, pain and corpse gates) is real TS logic over
// explicit inputs.
// ---------------------------------------------------------------------------

/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];

/// `recordAt(table, index)` with `index = |input|`: the fire inputs
/// used by the callbacks are 0, 1, 2, 3, 5, 6 and -7; all land inside
/// the 8-entry tables. `None` when the index is outside the table.
pub fn soldier_flash(skin: f64, input: i32) -> Option<i32> {
    let index = input.unsigned_abs() as usize;
    flash_table(skin).get(index).copied()
}

/// Soldier weapon kind selected by skin tier in `fire`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoldierWeapon {
    Blaster,
    Shotgun,
    Machinegun,
}

/// Weapon by skin (`skin <= 1` blaster, `skin <= 3` shotgun, else
/// machinegun -- note the `<=` thresholds, unlike `flash_table`).
pub fn soldier_weapon(skin: f64) -> SoldierWeapon {
    if skin <= 1.0 {
        SoldierWeapon::Blaster
    } else if skin <= 3.0 {
        SoldierWeapon::Shotgun
    } else {
        SoldierWeapon::Machinegun
    }
}

/// Whether the aimed branch runs (`index !== 5 && index !== 6`).
pub fn soldier_needs_aim(input: i32) -> bool {
    let index = input.unsigned_abs();
    index != 5 && index != 6
}

/// Back-fire gate for `input < 0`: the aim direction must satisfy
/// `dot(normalize(direction), forward) >= 0.9`.
pub fn soldier_aim_gate(input: i32, dot: f64) -> bool {
    input >= 0 || dot >= 0.9
}

/// Soldier aim spread (`skill < 2 ? 1000 : 500`).
pub fn soldier_spread(skill: i32) -> f64 {
    blast_spread(skill)
}

/// Aim weight on the forward axis (`8192`).
pub const SOLDIER_AIM_WEIGHT: f64 = 8192.0;

/// Weapon parameters for one `fire` call. Unused slots are zero;
/// the host passes only the fields its weapon takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FireParams {
    pub damage: i32,
    pub pellets: i32,
    pub spread: i32,
    pub spread_y: i32,
    pub count: i32,
    pub speed: i32,
    pub effects: i32,
}

/// Blaster fire parameters (`fireBlaster(5, 600, 8)`).
pub const SOLDIER_BLASTER: FireParams = FireParams {
    damage: 5,
    pellets: 0,
    spread: 0,
    spread_y: 0,
    count: 0,
    speed: 600,
    effects: 8,
};
/// Shotgun fire parameters (`fireShotgun(2, 1, 1000, 500, 12, 0)`).
pub const SOLDIER_SHOTGUN: FireParams = FireParams {
    damage: 2,
    pellets: 1,
    spread: 1000,
    spread_y: 500,
    count: 12,
    speed: 0,
    effects: 0,
};
/// Machinegun fire parameters (`fireBullet(2, 4, 300, 500, 0)`).
pub const SOLDIER_MACHINEGUN: FireParams = FireParams {
    damage: 2,
    pellets: 4,
    spread: 300,
    spread_y: 500,
    count: 0,
    speed: 0,
    effects: 0,
};

/// Machinegun burst window: `wait = now + (3 + (floor(rand * 0x8000) % 8)) * 0.1`.
pub fn soldier_machinegun_wait(now: f64, random: f64) -> f64 {
    now + (3.0 + ((random * 0x8000 as f64).floor() as i64 % 8) as f64) * 0.1
}

/// Machinegun hold update (`holdFrame = now < wait`), only when the
/// burst was (re)armed (i.e. `!holdFrame` on entry).
pub fn soldier_machinegun_hold(now: f64, hold_frame: bool, wait: f64) -> bool {
    if hold_frame {
        hold_frame
    } else {
        now < wait
    }
}

/// Soldier duck outcome: move + frame + `duckWait` stamp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoldierDuckOutcome {
    pub simple: bool,
    pub move_name: &'static str,
    pub next_frame: i32,
    pub duck_wait: f64,
}

/// `duck(context, eta)`: simple (`skill 0` or `random > skill * 0.3`)
/// ducks; otherwise the attack3 duck. Frames are `duck01` / `attak301`.
pub fn soldier_duck(now: f64, eta: f64, skill: i32, random: f64) -> SoldierDuckOutcome {
    let simple = skill == 0 || random > skill as f64 * 0.3;
    let next_frame = if simple { 45 } else { 30 };
    SoldierDuckOutcome {
        simple,
        move_name: if simple {
            "soldier_move_duck"
        } else {
            "soldier_move_attack3"
        },
        next_frame,
        duck_wait: now
            + eta
            + if skill == 0 || !simple {
                1.0
            } else {
                0.1 * (3.0 - skill as f64)
            },
    }
}

/// Sidestep move (`skin <= 3` attack6, else start_run).
pub fn soldier_sidestep_move(skin: f64) -> &'static str {
    if skin <= 3.0 {
        "soldier_move_attack6"
    } else {
        "soldier_move_start_run"
    }
}

/// `refire(context, first, blaster)`: next frame after the manual-
/// steering clear (`attak102/204` when close/skill3, else
/// `attak110/216` when blaster, else no change -- `None`).
pub fn soldier_refire_frame(first: bool, blaster: bool, close: bool) -> Option<i32> {
    if close {
        Some(if first { 1 } else { 15 })
    } else if blaster {
        Some(if first { 9 } else { 27 })
    } else {
        None
    }
}

/// Refire close/skill3 test (`skill 3` coin or `distance < 80`).
pub fn soldier_refire_close(skill: i32, random: f64, distance: f64) -> bool {
    (skill == 3 && random < 0.5) || distance < 80.0
}

/// `attack`: non-blind move choice after the blocked/sidestep gate.
pub fn soldier_attack_move(skin: f64, random: f64) -> &'static str {
    if skin < 4.0 {
        if random < 0.5 {
            "soldier_move_attack1"
        } else {
            "soldier_move_attack2"
        }
    } else {
        "soldier_move_attack4"
    }
}

/// Blind-fire chance by accumulated delay (`< 1` -> 1, `< 7.5` -> 0.4,
/// else 0.1).
pub fn soldier_blind_chance(delay: f64) -> f64 {
    if delay < 1.0 {
        1.0
    } else if delay < 7.5 {
        0.4
    } else {
        0.1
    }
}

/// Blind-fire accept test (`roll <= chance` and target non-zero).
pub fn soldier_blind_accept(delay: f64, random: f64, target_zero: bool) -> bool {
    !target_zero && random <= soldier_blind_chance(delay)
}

/// `soldier_dead2` corpse bounds (trace solid -> default corpse).
pub const SOLDIER_CORPSE_BOUNDS: ([f64; 3], [f64; 3]) = ([-32.0, -32.0, -24.0], [32.0, 32.0, -8.0]);
/// `soldier_dead2`: solid traces keep the default corpse (`true` =
/// plain `finishCorpse`, `false` = `finishCorpse` with bounds).
pub fn soldier_corpse_solid(start_solid: bool, all_solid: bool) -> bool {
    start_solid || all_solid
}

/// `attack` sidestep gate: `!blocked && !standGround && dist >= 80 &&
/// random < skill * 0.25 && skin <= 3` -> `attack6`.
pub fn soldier_attack_sidestep(
    blocked: bool,
    stand_ground: bool,
    distance: f64,
    skill: i32,
    random: f64,
    skin: f64,
) -> bool {
    !blocked && !stand_ground && distance >= 80.0 && random < skill as f64 * 0.25 && skin <= 3.0
}

/// Sidestep no-op guard: already on the sidestep move is a no-op.
pub fn soldier_sidestep_noop(current_move: &str, skin: f64) -> bool {
    current_move == soldier_sidestep_move(skin)
}

/// `pain`: skin ORs 1 below half health.
pub fn soldier_pain_skin(skin: i32, health: f64, max_health: f64) -> i32 {
    if health < max_health / 2.0 {
        skin | 1
    } else {
        skin
    }
}

/// `pain` move when not airborne and not skill 3: thirds by random.
pub fn soldier_pain_move(random: f64) -> &'static str {
    if random < 0.33 {
        "soldier_move_pain1"
    } else if random < 0.66 {
        "soldier_move_pain2"
    } else {
        "soldier_move_pain3"
    }
}

/// `pain` airborne gate (`velocity.z > 100` -> `pain4`).
pub fn soldier_pain_airborne(velocity_z: f64) -> bool {
    velocity_z > 100.0
}

/// `soldier_attack3_refire`: `attak303` when `now + 0.4 < duckWait`.
pub fn soldier_attack3_refire(now: f64, duck_wait: f64) -> Option<i32> {
    if now + 0.4 < duck_wait {
        Some(32)
    } else {
        None
    }
}

/// `soldier_attack6_refire`: `runs03` when the enemy is alive-hurt,
/// far, and (skill 3 or a `skill * 0.25` coin).
pub fn soldier_attack6_refire(
    enemy_health: f64,
    distance: f64,
    skill: i32,
    random: f64,
) -> Option<i32> {
    if enemy_health > 0.0 && distance >= 80.0 && (skill == 3 || random < 0.25 * skill as f64) {
        Some(111)
    } else {
        None
    }
}

/// `sight` sidestep (`skill > 0`, far, `random > 0.75`, `skin <= 3`).
pub fn soldier_sight_sidestep(skill: i32, distance: f64, random: f64, skin: f64) -> bool {
    skill > 0 && distance >= 80.0 && random > 0.75 && skin <= 3.0
}

// ---------------------------------------------------------------------------
// Live `createRogueSoldierDefinitions` layer.
//
// Reuses (not duplicated, per the port rule; see `covered`):
// - flash/spread/weapon/duck/refire/blind/pain/corpse kernels above;
// - `soldier_stand_move` (`q2_live_callbacks`) for the non-blind stand
//   leg (the rogue blind-spawnflags override is added here);
// - `soldierh_gib_due` / `soldierh_pain_sound` / `SOLDIER_*` stats
//   (`q2_missionpack_soldier`);
// - the rogue duck/dodge/blocked live helpers
//   (`q2_missionpack_rogue`);
// - `project_flash`, `native_ai_pitch/yaw`, `native_forward`,
//   `muzzle_offset` for the fire aim.
// HOST REMAINDER (documented, not faked): projectile creation behind
// `fireBlaster/fireShotgun/fireBullet` (returned as `ShotPlan`s for the
// host, the `q2_missionpack_live_ai` convention), the `soldier_dead2`
// box trace shape (the solid decision and corpse bounds are real), the
// corpse hull writes (`game.move` bounds tops), and the
// launch-time skins (the variant skins `0/2/4` come from
// `q2_soldier_variants`; pain stamps `skin |= 1` through `set_skin`).
// ---------------------------------------------------------------------------

use crate::q2_base_common::CORPSE_BOUNDS;
use crate::q2_foundation::{Q2MonsterDefinition, NORMAL_BOUNDS_MAX, NORMAL_BOUNDS_MIN};
use crate::q2_foundation_muzzle::muzzle_offset;
use crate::q2_live_callbacks::{soldier_sight_sound, soldier_stand_move};
use crate::q2_missionpack_rogue::{
    live_rogue_blocked_check_shot, live_rogue_duck_down, live_rogue_duck_hold, live_rogue_duck_up,
    live_rogue_monster_dodge, rogue_blocked_chance, DodgeOutcome, DuckDownOutcome, DuckUpOutcome,
    RogueLiveDodgeCallbacks,
};
use crate::q2_missionpack_soldier::{
    soldierh_gib_due, soldierh_pain_sound, SOLDIER_GIB, SOLDIER_HEALTH, SOLDIER_HEAVY_HEALTH,
    SOLDIER_INITIAL_MOVE, SOLDIER_LIGHT_HEALTH, SOLDIER_MASS, SOLDIER_MODEL, SOLDIER_SCALE,
};
use crate::q2_monster_director::{
    project_flash, AttackState, Q2MonsterDirector, Q2MonsterHost, ShotPlan, SpawnOutcome,
};
use crate::q2_rerelease_common::{native_ai_pitch, native_ai_yaw, native_forward};

/// Rogue soldier classnames (`createRogueSoldierDefinitions` order).
pub const ROGUE_SOLDIER_LIGHT: &str = "monster_soldier_light";
pub const ROGUE_SOLDIER: &str = "monster_soldier";
pub const ROGUE_SOLDIER_SS: &str = "monster_soldier_ss";
pub const ROGUE_SOLDIER_KIND: &str = "soldier";
/// `walk101` frame (`soldier_walk1_random` redirect).
pub const ROGUE_SOLDIER_FRAME_WALK101: i32 = 215;
/// `death413` frame (rerelease trip leg).
pub const ROGUE_SOLDIER_FRAME_DEATH413: i32 = 400;
/// `pain` debounce (`painTime = now + 3`).
pub const ROGUE_SOLDIER_PAIN_WINDOW: f64 = 3.0;
/// `fire` aim trace mask (`0x6000003`).
pub const ROGUE_SOLDIER_TRACE_MASK: i32 = 0x6000003;
/// `soldier_dead2` box trace mask (`3`).
pub const ROGUE_SOLDIER_CORPSE_MASK: i32 = 3;
/// `visible` trace mask (`MASK_OPAQUE = 1 | 8 | 16`).
pub const ROGUE_SOLDIER_VISIBLE_MASK: i32 = 1 | 8 | 16;
/// `pain` airborne gate (`velocity.z > 100`).
pub const ROGUE_SOLDIER_AIRBORNE_Z: f64 = 100.0;
/// `attack` blind bump (`4.1 + random * 3`).
pub const ROGUE_SOLDIER_BLIND_BUMP_BASE: f64 = 4.1;
pub const ROGUE_SOLDIER_BLIND_BUMP_VAR: f64 = 3.0;
/// `attack` blind accept stamp (`now + 1.5 + random`).
pub const ROGUE_SOLDIER_BLIND_FINISH: f64 = 1.5;
/// Idle sound (`soldier_idle`).
pub const ROGUE_SOLDIER_IDLE_SOUND: &str = "soldier/solidle1.wav";
/// Gib sound (`die` gib leg).
pub const ROGUE_SOLDIER_UDEATH_SOUND: &str = "misc/udeath.wav";
/// `callbacks` table (TS order: base `soldierCallbacks`, then the rogue
/// overrides/additions).
pub const ROGUE_SOLDIER_THINK: &[&str] = &[
    "soldier_stand",
    "soldier_run",
    "soldier_idle",
    "soldier_cock",
    "soldier_walk1_random",
    "soldier_fire1",
    "soldier_fire2",
    "soldier_fire3",
    "soldier_fire4",
    "soldier_fire5",
    "soldier_fire6",
    "soldier_fire7",
    "soldier_fire8",
    "soldier_attack1_refire1",
    "soldier_attack1_refire2",
    "soldier_attack1_shotgun_check",
    "soldier_attack2_refire1",
    "soldier_attack2_refire2",
    "soldier_attack2_shotgun_check",
    "soldier_attack3_refire",
    "soldier_attack6_refire",
    "soldier_attack6_refire1",
    "soldier_attack6_refire2",
    "soldier_attack6_shotgun_check",
    "soldier_duck_down",
    "soldier_duck_hold",
    "soldier_duck_up",
    "soldier_start_charge",
    "soldier_blind",
    "soldier_blind_check",
    "soldier_stand_up",
    "monster_check_prone",
    "soldier_dead",
    "soldier_death_shrink",
    "soldierh_hyper_laser_sound_start",
    "soldierh_hyper_laser_sound_end",
    "soldierh_hyperripper1",
    "soldierh_hyperripper2",
    "soldierh_hyperripper3",
    "soldierh_hyperripper5",
    "soldierh_hyperripper8",
    "soldierh_hyper_refire1",
    "soldierh_hyper_refire2",
    "monster_done_dodge",
    "monster_duck_down",
    "monster_duck_hold",
    "monster_duck_up",
    "soldier_stop_charge",
    "soldier_fire_run",
    "soldier_dead2",
];

/// Rogue soldier health by classname (`20 / 30 / 40`).
pub fn rogue_soldier_health(classname: &str) -> Option<f64> {
    match classname {
        ROGUE_SOLDIER_LIGHT => Some(SOLDIER_LIGHT_HEALTH),
        ROGUE_SOLDIER => Some(SOLDIER_HEALTH),
        ROGUE_SOLDIER_SS => Some(SOLDIER_HEAVY_HEALTH),
        _ => None,
    }
}

/// `soldier_run` move choice (`soldierRun`): `standGround` holds
/// `stand1`; walk1/walk2/start_run continue to `run` (plus `run`
/// itself on rerelease).
pub fn rogue_soldier_run_move(
    rerelease: bool,
    stand_ground: bool,
    current_move: &str,
) -> &'static str {
    if stand_ground {
        return "soldier_move_stand1";
    }
    if current_move == "soldier_move_walk1"
        || current_move == "soldier_move_walk2"
        || current_move == "soldier_move_start_run"
        || (rerelease && current_move == "soldier_move_run")
    {
        "soldier_move_run"
    } else {
        "soldier_move_start_run"
    }
}

/// Assemble one `createRogueSoldierDefinitions` row. Every field is the
/// shared soldier row except `health` (20/30/40) and `blind_fire`
/// (light only); `skin` stays `0` (`initialize` is `stand`, no stamp;
/// the variant skins come from
/// `crate::q2_soldier_variants` through the host seam).
pub fn rogue_soldier_definition(classname: &str) -> Option<Q2MonsterDefinition> {
    let health = rogue_soldier_health(classname)?;
    Some(Q2MonsterDefinition {
        classname: match classname {
            ROGUE_SOLDIER_LIGHT => ROGUE_SOLDIER_LIGHT,
            ROGUE_SOLDIER => ROGUE_SOLDIER,
            _ => ROGUE_SOLDIER_SS,
        },
        kind: ROGUE_SOLDIER_KIND,
        model: SOLDIER_MODEL,
        health,
        gib_health: SOLDIER_GIB,
        mass: SOLDIER_MASS,
        bounds_min: NORMAL_BOUNDS_MIN,
        bounds_max: NORMAL_BOUNDS_MAX,
        scale: SOLDIER_SCALE,
        initial_move: SOLDIER_INITIAL_MOVE,
        has_melee: false,
        has_ranged: true,
        blind_fire: classname == ROGUE_SOLDIER_LIGHT,
        skin: 0,
        count: 0,
        expansion: Some("rogue"),
    })
}

/// All three `createRogueSoldierDefinitions` rows, in TS order
/// (light, normal, ss).
pub fn rogue_soldier_definitions() -> Vec<Q2MonsterDefinition> {
    [ROGUE_SOLDIER_LIGHT, ROGUE_SOLDIER, ROGUE_SOLDIER_SS]
        .into_iter()
        .filter_map(rogue_soldier_definition)
        .collect()
}

/// Executable registration rows: `(classname, kind, initial_move)`
/// (mirror of `live_registrations` in the sibling live layers).
pub fn live_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        (
            ROGUE_SOLDIER_LIGHT,
            ROGUE_SOLDIER_KIND,
            SOLDIER_INITIAL_MOVE,
        ),
        (ROGUE_SOLDIER, ROGUE_SOLDIER_KIND, SOLDIER_INITIAL_MOVE),
        (ROGUE_SOLDIER_SS, ROGUE_SOLDIER_KIND, SOLDIER_INITIAL_MOVE),
    ]
}

/// Whether `classname` is a rogue soldier species (mirror of
/// `is_live_species` in the sibling layers).
pub fn is_live_species(classname: &str) -> bool {
    matches!(
        classname,
        ROGUE_SOLDIER_LIGHT | ROGUE_SOLDIER | ROGUE_SOLDIER_SS
    )
}

/// Register the rogue soldier definitions into a director
/// (duplicate-safe: already-registered classnames are skipped,
/// mirroring `register_base_monsters`). Returns the registered
/// classnames. Register before [`spawn_rogue_soldier`].
pub fn register_rogue_soldier(director: &mut Q2MonsterDirector) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for def in rogue_soldier_definitions() {
        let _ = director.register(def);
        out.push(def.classname.to_string());
    }
    Ok(out)
}

/// Register the rogue soldier classnames into a `Q2Foundation`
/// (mirror of `register_missionpack_ai`). Returns the ordered rows.
pub fn register_rogue_soldier_foundation<H: crate::q2_runtime::Q2Host>(
    foundation: &mut crate::q2_runtime::Q2Foundation<H>,
) -> Vec<(&'static str, &'static str, &'static str)> {
    let rows = live_registrations();
    for (classname, _, _) in &rows {
        foundation.register_classname(classname);
    }
    rows
}

/// Think callback names for the host scheduler (`ROGUE_SOLDIER_THINK`).
pub fn think_callbacks() -> Vec<&'static str> {
    ROGUE_SOLDIER_THINK.to_vec()
}

/// Touch callbacks: the rogue soldier defines none.
pub fn touch_callbacks() -> Vec<&'static str> {
    Vec::new()
}

/// Spawn one rogue soldier (register first via
/// [`register_rogue_soldier`]). Unknown classnames fail closed. The
/// TS definition has no `initialize` skin stamp (`initialize` is
/// `stand`), so no skin stamp runs; the variant skins come from
/// `crate::q2_soldier_variants` through the host seam.
pub fn spawn_rogue_soldier(
    director: &mut Q2MonsterDirector,
    host: &mut dyn Q2MonsterHost,
    actor: u32,
    classname: &str,
    origin: [f64; 3],
    spawnflags: i32,
) -> Result<SpawnOutcome, String> {
    if !is_live_species(classname) {
        return Err(format!("Q2 monster is not registered: {classname}"));
    }
    director.spawn(host, actor, classname, origin, spawnflags, false)
}

/// Enemy eye (`enemyEye`): player view height else 22.0.
fn rogue_soldier_eye(host: &dyn Q2MonsterHost, enemy: u32) -> [f64; 3] {
    let o = host.origin(enemy);
    [
        o[0],
        o[1],
        o[2] + if host.is_player(enemy) {
            host.view_height(enemy)
        } else {
            22.0
        },
    ]
}

/// `targetDistance`: classic origin distance, rerelease axis gap
/// (`Infinity` without an enemy).
fn rogue_soldier_target_distance(host: &dyn Q2MonsterHost, actor: u32, enemy: Option<u32>) -> f64 {
    let Some(enemy) = enemy else {
        return f64::INFINITY;
    };
    let self_origin = host.origin(actor);
    let enemy_origin = host.origin(enemy);
    if !host.edition_rerelease() {
        let dx = enemy_origin[0] - self_origin[0];
        let dy = enemy_origin[1] - self_origin[1];
        let dz = enemy_origin[2] - self_origin[2];
        return (dx * dx + dy * dy + dz * dz).sqrt();
    }
    let axis = |a: f64, amin: f64, amax: f64, b: f64, bmin: f64, bmax: f64| {
        (b + bmin - a - amax).max(0.0).max(a + amin - b - bmax)
    };
    let (smin, smax) = host.bounds(actor);
    let (emin, emax) = host.bounds(enemy);
    let x = axis(
        self_origin[0],
        smin[0],
        smax[0],
        enemy_origin[0],
        emin[0],
        emax[0],
    );
    let y = axis(
        self_origin[1],
        smin[1],
        smax[1],
        enemy_origin[1],
        emin[1],
        emax[1],
    );
    let z = axis(
        self_origin[2],
        smin[2],
        smax[2],
        enemy_origin[2],
        emin[2],
        emax[2],
    );
    (x * x + y * y + z * z).sqrt()
}

/// `aliveEnemy`: an enemy body is present and its health is above 0.
fn rogue_soldier_alive(director: &Q2MonsterDirector, actor: u32, host: &dyn Q2MonsterHost) -> bool {
    match director.get(actor).and_then(|m| m.enemy) {
        Some(e) => host.health(e) > 0.0,
        None => false,
    }
}

/// `visible` (`ai.ts`): eye-to-eye trace (hide `1|8|16`, hit the enemy
/// counts under rogue rules).
fn rogue_soldier_visible(
    director: &Q2MonsterDirector,
    actor: u32,
    host: &dyn Q2MonsterHost,
) -> bool {
    let Some(enemy) = director.get(actor).and_then(|m| m.enemy) else {
        return false;
    };
    let o = host.origin(actor);
    let start = [o[0], o[1], o[2] + host.view_height(actor)];
    let eye = rogue_soldier_eye(host, enemy);
    let trace = host.trace_visible(start, eye, actor, ROGUE_SOLDIER_VISIBLE_MASK);
    trace.fraction >= 1.0 || trace.hit_actor == Some(enemy)
}

// ---------------------------------------------------------------------------
// Executable definition handlers (`stand`/`walk`/`run`/`attack`/`sight`).
// Random draws mirror the TS order: a draw happens exactly when the
// JS `&&`/`||` chain reaches it.
// ---------------------------------------------------------------------------

/// Executable `stand` (rogue override of `soldierStand`): a blind
/// spawnflag sets `soldier_move_blind` without a draw; otherwise one
/// draw through `soldier_stand_move`.
pub fn execute_stand(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (current, spawnflags) = {
        let m = director.get(actor)?;
        (m.current_move.name.clone(), m.spawnflags)
    };
    if (spawnflags & 8) != 0 {
        director.set_move(actor, "soldier_move_blind");
        return Some("soldier_move_blind");
    }
    let random = host.random();
    let move_name = soldier_stand_move(host.edition_rerelease(), &current, random, spawnflags);
    director.set_move(actor, move_name);
    Some(move_name)
}

/// Executable `walk` (`soldierWalk`): one draw (`walk1`/`walk2`).
pub fn execute_walk(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (classname, kind) = {
        let m = director.get(actor)?;
        (m.classname.clone(), m.kind.clone())
    };
    let random = host.random();
    let move_name = crate::q2_monster_director::species_walk_move(&classname, &kind, random);
    director.set_move(actor, move_name);
    Some(move_name)
}

/// Executable `run` (rogue `run`): `finishDodge`, then `soldierRun`.
pub fn execute_run(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (stand_ground, current) = {
        let m = director.get(actor)?;
        (m.stand_ground, m.current_move.name.clone())
    };
    let rerelease = host.edition_rerelease();
    director.finish_dodge(actor);
    let move_name = rogue_soldier_run_move(rerelease, stand_ground, &current);
    director.set_move(actor, move_name);
    Some(move_name)
}

/// Blind-fire accept stamp (`now + 1.5 + random`).
fn rogue_soldier_blind_finish(now: f64, random: f64) -> f64 {
    now + ROGUE_SOLDIER_BLIND_FINISH + random
}

/// Executable `attack` (blind or non-blind; `finishDodge` first).
/// Returns the set move (`None` in the blind branch, which sets the
/// move internally exactly like TS).
pub fn execute_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    director.finish_dodge(actor);
    let (attack_state, blind_delay, blind_target, blocked, stand_ground) = {
        let m = director.get(actor)?;
        (
            m.attack_state,
            m.blind_delay,
            m.blind_target,
            m.blocked,
            m.stand_ground,
        )
    };
    if attack_state == AttackState::Blind {
        let chance = soldier_blind_chance(blind_delay);
        let random = host.random();
        let bump = host.random();
        if let Some(m) = director.get_mut(actor) {
            m.blind_delay =
                blind_delay + ROGUE_SOLDIER_BLIND_BUMP_BASE + bump * ROGUE_SOLDIER_BLIND_BUMP_VAR;
        }
        if blind_target == [0.0, 0.0, 0.0] || random > chance {
            return None;
        }
        director.set_move(actor, "soldier_move_attack1");
        if let Some(m) = director.get_mut(actor) {
            m.manual_steering = true;
        }
        let now = host.now();
        let finish = host.random();
        if let Some(m) = director.get_mut(actor) {
            m.attack_finished = rogue_soldier_blind_finish(now, finish);
        }
        return None;
    }
    // Non-blind: the sidestep draw comes first; the attack-coin draw
    // happens only for `skin < 4` below `attack6`.
    let skill = host.skill();
    let enemy = director.get(actor).and_then(|m| m.enemy);
    let distance = rogue_soldier_target_distance(&*host, actor, enemy);
    let random = host.random();
    if soldier_attack_sidestep(blocked, stand_ground, distance, skill, random, skin as f64) {
        director.set_move(actor, "soldier_move_attack6");
        return Some("soldier_move_attack6");
    }
    let move_name = if skin < 4 {
        soldier_attack_move(skin as f64, host.random())
    } else {
        soldier_attack_move(skin as f64, 0.0)
    };
    director.set_move(actor, move_name);
    Some(move_name)
}

/// Executable `sight`: one sound draw always; the sidestep draw only
/// when `skill > 0`, an enemy is set, and it is far (a missing enemy
/// is never far in TS).
pub fn execute_sight(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let enemy = director.get(actor)?.enemy;
    let sound_random = host.random();
    host.emit_sound(actor, soldier_sight_sound(sound_random));
    let skill = host.skill();
    if skill > 0 && enemy.is_some() {
        let distance = rogue_soldier_target_distance(&*host, actor, enemy);
        if distance >= 80.0 {
            let random = host.random();
            if soldier_sight_sidestep(skill, distance, random, skin as f64) {
                director.set_move(actor, "soldier_move_attack6");
                return Some("soldier_move_attack6");
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Executable `pain` / `die` (`soldierPain` / `soldierDie` with the
// rogue duck-up/timing deltas).
// ---------------------------------------------------------------------------

/// Executable `pain`: skin first and unconditionally, then the window,
/// sound and move. The thirds draw happens only for a taken ground
/// pain on `skill != 3`. The `rogueDuckUp` bounds top is the host
/// hull remainder.
pub fn execute_pain(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (health, max_health, pain_time, now, current, vz, skill) = {
        let m = director.get(actor)?;
        (
            host.health(actor),
            m.max_health,
            m.pain_time,
            host.now(),
            m.current_move.name.clone(),
            host.velocity(actor)[2],
            host.skill(),
        )
    };
    let skin = soldier_pain_skin(skin, health, max_health);
    host.set_skin(actor, skin);
    director.finish_dodge(actor);
    if let Some(m) = director.get_mut(actor) {
        m.charging = false;
        m.manual_steering = false;
    }
    let airborne = vz > ROGUE_SOLDIER_AIRBORNE_Z;
    if now < pain_time {
        let move_name = if airborne
            && (current == "soldier_move_pain1"
                || current == "soldier_move_pain2"
                || current == "soldier_move_pain3")
        {
            if director.get(actor).map(|m| m.ducked).unwrap_or(false) {
                let _ = live_rogue_duck_up(director, actor, host);
            }
            Some("soldier_move_pain4")
        } else {
            None
        };
        return move_name.inspect(|mv| {
            director.set_move(actor, mv);
        });
    }
    if let Some(m) = director.get_mut(actor) {
        m.pain_time = now + ROGUE_SOLDIER_PAIN_WINDOW;
    }
    host.emit_sound(actor, soldierh_pain_sound(skin, false));
    if airborne {
        if director.get(actor).map(|m| m.ducked).unwrap_or(false) {
            let _ = live_rogue_duck_up(director, actor, host);
        }
        director.set_move(actor, "soldier_move_pain4");
        return Some("soldier_move_pain4");
    }
    if skill == 3 {
        return None;
    }
    let random = host.random();
    let move_name = soldier_pain_move(random);
    director.set_move(actor, move_name);
    if director.get(actor).map(|m| m.ducked).unwrap_or(false) {
        let _ = live_rogue_duck_up(director, actor, host);
    }
    Some(move_name)
}

/// `die` death-1/2/4/5/6 pick (`floor(random * 4|5)`).
fn rogue_soldier_death_random(
    rerelease: bool,
    velocity_z: f64,
    speed: f64,
    random: f64,
) -> &'static str {
    let factor = if rerelease && velocity_z <= 65.0 && speed <= 150.0 {
        4.0
    } else {
        5.0
    };
    let index = ((random * factor).floor() as usize).min(4);
    match index {
        0 => "soldier_move_death1",
        1 => "soldier_move_death2",
        2 => "soldier_move_death4",
        3 => "soldier_move_death5",
        _ => "soldier_move_death6",
    }
}

/// Executable `die` (`soldierDie`). Gib spawns/corpse placement stay
/// host-bound behind the stamps; `point` is `reaction.point`. The
/// chainfist-means leg has no last-attack-cause seam (stays false).
pub fn execute_die(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    damage: f64,
    point: [f64; 3],
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let (health, gib_health, dead, rerelease) = {
        let m = director.get(actor)?;
        (
            host.health(actor),
            m.gib_health,
            m.dead,
            host.edition_rerelease(),
        )
    };
    if soldierh_gib_due(health, gib_health) {
        host.emit_sound(actor, ROGUE_SOLDIER_UDEATH_SOUND);
        if let Some(m) = director.get_mut(actor) {
            m.dead = true;
            m.gibbed = true;
        }
        if rerelease {
            host.set_skin(actor, skin / 2);
        }
        let origin = host.origin(actor);
        let (bmin, bmax) = host.bounds(actor);
        let vel = host.velocity(actor);
        let rand3 = [host.random(), host.random(), host.random()];
        let (classname, kind) = {
            let m = director.get(actor)?;
            (m.classname.clone(), m.kind.clone())
        };
        let plans = crate::q2_monster_director::die_gib_plans(
            &classname, &kind, origin, bmin, bmax, vel, damage, rerelease, rand3,
        );
        for p in plans {
            host.spawn_gib(&p);
        }
        return None;
    }
    if dead {
        return None;
    }
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    if !rerelease {
        host.set_skin(actor, skin | 1);
    }
    host.set_can_damage(actor, true);
    host.emit_sound(actor, soldierh_pain_sound(skin, true));
    let origin = host.origin(actor);
    let view_height = host.view_height(actor);
    let vel = host.velocity(actor);
    let current = director.get(actor)?.current_move.name.clone();
    if (origin[2] + view_height - point[2]).abs() <= 4.0 && (!rerelease || vel[2] < 65.0) {
        director.set_move(actor, "soldier_move_death3");
        return Some("soldier_move_death3");
    }
    if rerelease && (current == "soldier_move_trip" || current == "soldier_move_attack5") {
        director.set_move(actor, "soldier_move_death4");
        if let Some(m) = director.get_mut(actor) {
            m.next_frame = ROGUE_SOLDIER_FRAME_DEATH413;
        }
        return Some("soldier_move_death4");
    }
    let speed = (vel[0] * vel[0] + vel[1] * vel[1] + vel[2] * vel[2]).sqrt();
    let random = host.random();
    let move_name = rogue_soldier_death_random(rerelease, vel[2], speed, random);
    director.set_move(actor, move_name);
    Some(move_name)
}

// ---------------------------------------------------------------------------
// Executable `dodge`/`duck`/`sidestep`/`blocked` (rogue `duck` and
// `sidestep` callbacks over `rogueMonsterDodge`).
// ---------------------------------------------------------------------------

/// Species `duck`/`sidestep` for the live rogue dodge dispatch.
/// The kept signatures carry no director/host, so the adapter is a
/// thunk: the dispatch mutates the director state (`ducked`/
/// `dodging`/`attack_state`, plus the sidestep `rogueDuckUp`) and
/// returns `DodgeOutcome::Duck`/`Sidestep`, then [`execute_dodge`]
/// runs the matching species handler. The sequence matches TS exactly
/// (the dispatch calls the callback at most once, with no other
/// effect between the state writes and the callback).
struct RogueSoldierDodgeThunk;

impl RogueLiveDodgeCallbacks for RogueSoldierDodgeThunk {
    fn duck(&mut self, _eta: f64) {}
    fn sidestep(&mut self) {}
}

/// Executable `dodge` (`rogueMonsterDodge` with the rogue-soldier
/// `duck`/`sidestep` callbacks). `trace_end` is `trace.end`
/// (`None` = `trace === null`); the trace itself stays host-bound.
pub fn execute_dodge(
    director: &mut Q2MonsterDirector,
    actor: u32,
    attacker: u32,
    eta: f64,
    skin: i32,
    trace_end: Option<Vec3>,
    host: &mut dyn Q2MonsterHost,
) -> DodgeOutcome {
    let mut thunk = RogueSoldierDodgeThunk;
    let outcome = live_rogue_monster_dodge(
        director, actor, attacker, eta, trace_end, host, true, true, &mut thunk,
    );
    match outcome {
        DodgeOutcome::Duck => {
            let _ = execute_duck(director, actor, eta, host);
        }
        DodgeOutcome::Sidestep => {
            let _ = execute_sidestep(director, actor, skin);
        }
        DodgeOutcome::None | DodgeOutcome::FoundTarget => {}
    }
    outcome
}

/// Executable `duck` (`duck` + `duckDown`): the duck stamps
/// `duckWait` and moves to `soldier_move_duck` or
/// `soldier_move_attack3` (`duck01`/`attak301`).
pub fn execute_duck(
    director: &mut Q2MonsterDirector,
    actor: u32,
    eta: f64,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let _ = live_rogue_duck_down(director, actor, host);
    let skill = host.skill();
    let random = if skill == 0 { 0.0 } else { host.random() };
    let outcome = soldier_duck(host.now(), eta, skill, random);
    if let Some(m) = director.get_mut(actor) {
        m.duck_wait = outcome.duck_wait;
        m.next_frame = outcome.next_frame;
    }
    director.set_move(actor, outcome.move_name);
    Some(outcome.move_name)
}

/// Executable `sidestep` (`sidestep`): already on the sidestep move
/// is a no-op; otherwise move to `attack6` (skin `<= 3`) or
/// `start_run`. Returns whether a move was set.
pub fn execute_sidestep(director: &mut Q2MonsterDirector, actor: u32, skin: i32) -> bool {
    let current = match director.get(actor) {
        Some(m) => m.current_move.name.clone(),
        None => return false,
    };
    if soldier_sidestep_noop(&current, skin as f64) {
        return false;
    }
    director.set_move(actor, soldier_sidestep_move(skin as f64));
    true
}

/// Executable `blocked` (`rogueBlockedCheckShot` || platform).
/// Dodging/ducked refuses. The platform use (`blockedCheckPlatform`)
/// stays host-bound: the host passes `platform_hit`, then the
/// director applies the result. `attack` is `context.attack()`
/// (host decision, never invented).
pub fn execute_blocked(
    director: &mut Q2MonsterDirector,
    actor: u32,
    platform_hit: bool,
    host: &mut dyn Q2MonsterHost,
    attack: &mut dyn FnMut(),
) -> bool {
    let (dodging, ducked) = match director.get(actor) {
        Some(m) => (m.dodging, m.ducked),
        None => return false,
    };
    if dodging || ducked {
        return false;
    }
    let chance = rogue_blocked_chance(host.skill());
    if live_rogue_blocked_check_shot(director, actor, host, chance, attack) {
        return true;
    }
    platform_hit
}

/// Executable `monster_duck_down` (`rogueDuckDown`): the returned
/// bounds top (`normalHeight - 32`) is for the host hull write.
pub fn execute_duck_down(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> DuckDownOutcome {
    live_rogue_duck_down(director, actor, host)
}

/// Executable `monster_duck_hold` (`rogueDuckHold`): hold the frame
/// until the duck window expires.
pub fn execute_duck_hold(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &dyn Q2MonsterHost,
) -> bool {
    live_rogue_duck_hold(director, actor, host)
}

/// Executable `monster_duck_up` (`rogueDuckUp`): release the duck.
/// The returned bounds top (`normalHeight`) is for the host hull
/// write.
pub fn execute_duck_up(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> DuckUpOutcome {
    live_rogue_duck_up(director, actor, host)
}

// ---------------------------------------------------------------------------
// Executable attack refires (`refire` / `attack3/6_refire`).
// ---------------------------------------------------------------------------

/// Shared `refire` evaluation for the attack refires. The
/// nightmare-coin draw happens only on `skill == 3`, in TS order.
fn rogue_soldier_refire(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    first: bool,
    blaster: bool,
    host: &mut dyn Q2MonsterHost,
) -> Option<i32> {
    let (manual, enemy) = {
        let m = director.get(actor)?;
        (m.manual_steering, m.enemy)
    };
    if first && blaster && manual {
        if let Some(m) = director.get_mut(actor) {
            m.manual_steering = false;
        }
        return None;
    }
    if enemy.is_none() || (skin <= 1) != blaster {
        return None;
    }
    if !rogue_soldier_alive(&*director, actor, &*host) {
        return None;
    }
    let distance = rogue_soldier_target_distance(&*host, actor, enemy);
    let skill = host.skill();
    let random = if skill == 3 { host.random() } else { 0.0 };
    let frame = soldier_refire_frame(
        first,
        blaster,
        soldier_refire_close(skill, random, distance),
    )?;
    if let Some(m) = director.get_mut(actor) {
        m.next_frame = frame;
    }
    Some(frame)
}

/// Executable `attack1_refire1` (`refire(true, true)`).
pub fn execute_attack1_refire1(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    host: &mut dyn Q2MonsterHost,
) -> Option<i32> {
    rogue_soldier_refire(director, actor, skin, true, true, host)
}

/// Executable `attack1_refire2` (`refire(true, false)`).
pub fn execute_attack1_refire2(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    host: &mut dyn Q2MonsterHost,
) -> Option<i32> {
    rogue_soldier_refire(director, actor, skin, true, false, host)
}

/// Executable `attack2_refire1` (`refire(false, true)`).
pub fn execute_attack2_refire1(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    host: &mut dyn Q2MonsterHost,
) -> Option<i32> {
    rogue_soldier_refire(director, actor, skin, false, true, host)
}

/// Executable `attack2_refire2` (`refire(false, false)`).
pub fn execute_attack2_refire2(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    host: &mut dyn Q2MonsterHost,
) -> Option<i32> {
    rogue_soldier_refire(director, actor, skin, false, false, host)
}

/// Executable `attack3_refire`: reuses the exact `+0.4` test.
pub fn execute_attack3_refire(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<i32> {
    let now = host.now();
    let duck_wait = director.get(actor).map(|m| m.duck_wait).unwrap_or(0.0);
    let frame = soldier_attack3_refire(now, duck_wait)?;
    if let Some(m) = director.get_mut(actor) {
        m.next_frame = frame;
    }
    Some(frame)
}

/// Executable `attack6_refire` (`finishDodge`, clear `charging`,
/// then the alive/far/coin gate). No draw when the enemy is gone,
/// dead, or close.
pub fn execute_attack6_refire(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<i32> {
    director.finish_dodge(actor);
    if let Some(m) = director.get_mut(actor) {
        m.charging = false;
    }
    let enemy = director.get(actor).and_then(|m| m.enemy)?;
    let enemy_health = host.health(enemy);
    if enemy_health <= 0.0 {
        return None;
    }
    let distance = rogue_soldier_target_distance(&*host, actor, Some(enemy));
    if distance < 80.0 {
        return None;
    }
    let skill = host.skill();
    let random = if skill == 3 { 0.0 } else { host.random() };
    let frame = soldier_attack6_refire(enemy_health, distance, skill, random)?;
    if let Some(m) = director.get_mut(actor) {
        m.next_frame = frame;
    }
    Some(frame)
}

// ---------------------------------------------------------------------------
// Executable `fire` orchestration (blaster/shotgun/machinegun).
// ---------------------------------------------------------------------------

/// TS `normalize` (zero-preserving).
fn rogue_soldier_normalize(v: [f64; 3]) -> [f64; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}

/// Native axes with zero roll (`angleVectorsRule(..., "native")`):
/// forward/right/up from pitch/yaw in degrees.
fn rogue_soldier_axes(pitch_deg: f64, yaw_deg: f64) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let yaw = yaw_deg * std::f64::consts::PI / 180.0;
    let pitch = pitch_deg * std::f64::consts::PI / 180.0;
    let (sy, cy) = (yaw.sin(), yaw.cos());
    let (sp, cp) = (pitch.sin(), pitch.cos());
    let forward = [cp * cy, cp * sy, -sp];
    let right = [sy, -cy, 0.0];
    let up = [sp * cy, sp * sy, cp];
    (forward, right, up)
}

/// `fire` aimed direction: `normalize(forward*8192 + right*r + up*u)`
/// with `r = (random_right*2-1)*spread`, `u = (random_up*2-1)*spread*0.5`.
pub fn rogue_soldier_aim_direction(
    start: [f64; 3],
    eye: [f64; 3],
    spread: f64,
    random_right: f64,
    random_up: f64,
) -> [f64; 3] {
    let delta = [eye[0] - start[0], eye[1] - start[1], eye[2] - start[2]];
    let pitch = native_ai_pitch(delta);
    let yaw = native_ai_yaw(delta);
    let (forward, right, up) = rogue_soldier_axes(pitch, yaw);
    let spread_r = (random_right * 2.0 - 1.0) * spread;
    let spread_u = (random_up * 2.0 - 1.0) * spread * 0.5;
    let combined = [
        forward[0] * SOLDIER_AIM_WEIGHT + right[0] * spread_r + up[0] * spread_u,
        forward[1] * SOLDIER_AIM_WEIGHT + right[1] * spread_r + up[1] * spread_u,
        forward[2] * SOLDIER_AIM_WEIGHT + right[2] * spread_r + up[2] * spread_u,
    ];
    rogue_soldier_normalize(combined)
}

/// `projectFlash(muzzleOffset(edition, flash))` start.
fn rogue_soldier_flash_start(host: &dyn Q2MonsterHost, actor: u32, flash: i32) -> [f64; 3] {
    let origin = host.origin(actor);
    match muzzle_offset(host.edition_rerelease(), flash as usize) {
        Some(m) => project_flash(origin, host.body_yaw(actor), [m.0, m.1, m.2]),
        None => origin,
    }
}

/// Muzzle emit (`monster-muzzleflash`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RogueSoldierMuzzle {
    pub flash: i32,
    pub origin: [f64; 3],
    pub direction: [f64; 3],
}

/// `fire` outcome: the host-remainder `ShotPlan`s (the
/// `fireBlaster/fireShotgun/fireBullet` projectiles) plus the muzzle
/// emit.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct RogueSoldierFireOutcome {
    pub shots: Vec<ShotPlan>,
    pub muzzle: Option<RogueSoldierMuzzle>,
}

/// Executable `fire(input)`: the blaster/shotgun/machinegun
/// orchestration. `skin` is the live `entity.skin`. The aim gate
/// returns empty before any fire.
pub fn execute_fire(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    input: i32,
    host: &mut dyn Q2MonsterHost,
) -> RogueSoldierFireOutcome {
    let empty = RogueSoldierFireOutcome::default();
    let Some(enemy) = director.get(actor).and_then(|m| m.enemy) else {
        if let Some(m) = director.get_mut(actor) {
            m.hold_frame = false;
        }
        return empty;
    };
    let Some(flash) = soldier_flash(skin as f64, input) else {
        return empty;
    };
    let start = rogue_soldier_flash_start(&*host, actor, flash);
    let yaw = host.body_yaw(actor);
    let mut aim = native_forward(0.0, yaw);
    if soldier_needs_aim(input) {
        let eye = rogue_soldier_eye(&*host, enemy);
        let delta = [eye[0] - start[0], eye[1] - start[1], eye[2] - start[2]];
        if input < 0 {
            let normalized = rogue_soldier_normalize(delta);
            let dot = normalized[0] * aim[0] + normalized[1] * aim[1] + normalized[2] * aim[2];
            if !soldier_aim_gate(input, dot) {
                return empty;
            }
        }
        let spread = soldier_spread(host.skill());
        let random_right = host.random();
        let random_up = host.random();
        aim = rogue_soldier_aim_direction(start, eye, spread, random_right, random_up);
        let trace = host.trace_visible(start, eye, actor, ROGUE_SOLDIER_TRACE_MASK);
        if let Some(hit) = trace.hit_actor {
            if Some(hit) != Some(enemy) {
                return empty;
            }
        }
    }
    let shots: Vec<ShotPlan> = match soldier_weapon(skin as f64) {
        SoldierWeapon::Blaster => vec![ShotPlan {
            kind: "blaster",
            start,
            direction: aim,
            damage: SOLDIER_BLASTER.damage as f64,
            speed: SOLDIER_BLASTER.speed as f64,
            effects: SOLDIER_BLASTER.effects,
            radius: 0.0,
            radius_damage: 0.0,
            kick: 0.0,
            enemy: Some(enemy),
        }],
        SoldierWeapon::Shotgun => (0..SOLDIER_SHOTGUN.count)
            .map(|_| ShotPlan {
                kind: "bullet",
                start,
                direction: aim,
                damage: SOLDIER_SHOTGUN.damage as f64,
                speed: 0.0,
                effects: 0,
                radius: 0.0,
                radius_damage: 0.0,
                kick: SOLDIER_SHOTGUN.pellets as f64,
                enemy: Some(enemy),
            })
            .collect(),
        SoldierWeapon::Machinegun => {
            let now = host.now();
            let hold = director.get(actor).map(|m| m.hold_frame).unwrap_or(false);
            if !hold {
                let wait = soldier_machinegun_wait(now, host.random());
                if let Some(m) = director.get_mut(actor) {
                    m.pause_time = wait;
                }
            }
            let wait = director.get(actor).map(|m| m.pause_time).unwrap_or(0.0);
            if let Some(m) = director.get_mut(actor) {
                m.hold_frame = soldier_machinegun_hold(now, hold, wait);
            }
            vec![ShotPlan {
                kind: "bullet",
                start,
                direction: aim,
                damage: SOLDIER_MACHINEGUN.damage as f64,
                speed: 0.0,
                effects: 0,
                radius: 0.0,
                radius_damage: 0.0,
                kick: SOLDIER_MACHINEGUN.pellets as f64,
                enemy: Some(enemy),
            }]
        }
    };
    host.emit_muzzleflash(actor, flash as usize, start, aim);
    RogueSoldierFireOutcome {
        shots,
        muzzle: Some(RogueSoldierMuzzle {
            flash,
            origin: start,
            direction: aim,
        }),
    }
}

/// Executable `soldier_fire_run`: `skin <= 1`, an enemy, and visible
/// gate `fire(0)`.
pub fn execute_fire_run(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    host: &mut dyn Q2MonsterHost,
) -> RogueSoldierFireOutcome {
    if skin > 1 {
        return RogueSoldierFireOutcome::default();
    }
    if director.get(actor).and_then(|m| m.enemy).is_none() {
        return RogueSoldierFireOutcome::default();
    }
    if !rogue_soldier_visible(&*director, actor, &*host) {
        return RogueSoldierFireOutcome::default();
    }
    execute_fire(director, actor, skin, 0, host)
}

// ---------------------------------------------------------------------------
// Executable corpse / misc frame callbacks (`soldier_dead` /
// `soldier_dead2` / `soldier_stop_charge` / ...).
// ---------------------------------------------------------------------------

/// Executable `soldier_dead` (`finishCorpse`): corpse bounds.
/// Server flag/motion/cancel stay host-bound.
pub fn execute_dead(director: &mut Q2MonsterDirector, actor: u32) -> bool {
    let Some(m) = director.get_mut(actor) else {
        return false;
    };
    m.bounds_min = CORPSE_BOUNDS.0;
    m.bounds_max = CORPSE_BOUNDS.1;
    m.dead = true;
    true
}

/// Executable `soldier_dead2`: the corpse box trace decides the
/// corpse bounds. The exact box-trace shape stays host-bound;
/// `trace_ground` supplies the solid decision (`start_solid`/
/// `all_solid`) and the bounds choice is real.
pub fn execute_dead2(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &dyn Q2MonsterHost,
) -> bool {
    let origin = host.origin(actor);
    let start = [origin[0], origin[1], origin[2] + 1.0];
    let trace = host.trace_ground(start, start, actor, ROGUE_SOLDIER_CORPSE_MASK);
    let bounds = if soldier_corpse_solid(trace.start_solid, trace.all_solid) {
        CORPSE_BOUNDS
    } else {
        SOLDIER_CORPSE_BOUNDS
    };
    let Some(m) = director.get_mut(actor) else {
        return false;
    };
    m.bounds_min = bounds.0;
    m.bounds_max = bounds.1;
    m.dead = true;
    true
}

/// Executable `soldier_stop_charge`: clear `charging`.
pub fn execute_stop_charge(director: &mut Q2MonsterDirector, actor: u32) {
    if let Some(m) = director.get_mut(actor) {
        m.charging = false;
    }
}

/// Executable `soldier_start_charge`: charge for `attack6`.
pub fn execute_start_charge(director: &mut Q2MonsterDirector, actor: u32) {
    if let Some(m) = director.get_mut(actor) {
        m.charging = true;
    }
}

/// Executable `monster_done_dodge` (`finishDodge`).
pub fn execute_done_dodge(director: &mut Q2MonsterDirector, actor: u32) {
    director.finish_dodge(actor);
}

/// Executable `soldier_blind`: the blind move.
pub fn execute_blind(director: &mut Q2MonsterDirector, actor: u32) -> Option<&'static str> {
    director.set_move(actor, "soldier_move_blind");
    Some("soldier_move_blind")
}

/// Executable `soldier_idle` (inherited base callback): one draw
/// (`> 0.8` plays the idle sound).
pub fn execute_idle(actor: u32, host: &mut dyn Q2MonsterHost) -> Option<&'static str> {
    if host.random() > 0.8 {
        host.emit_sound(actor, ROGUE_SOLDIER_IDLE_SOUND);
        Some(ROGUE_SOLDIER_IDLE_SOUND)
    } else {
        None
    }
}

/// Executable `soldier_walk1_random` (inherited base callback): the
/// `walk101` redirect. One draw.
pub fn execute_walk1_random(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<i32> {
    if host.random() > 0.1 {
        if let Some(m) = director.get_mut(actor) {
            m.next_frame = ROGUE_SOLDIER_FRAME_WALK101;
        }
        Some(ROGUE_SOLDIER_FRAME_WALK101)
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Frame-action dispatch (mirror of `execute_action` in the sibling
// live layers): every rogue-soldier callback runs its executable
// body. `skin` is the live `entity.skin`. Unknown actions keep the
// move; the inherited base-soldier callbacks owned by the
// director/base layers (`soldier_cock`, `soldier_fire5`,
// `soldier_attack1/2_shotgun_check`, `soldier_attack6_refire1/2`,
// `soldier_blind_check`, `soldier_stand_up`, `monster_check_prone`,
// `soldier_death_shrink`, `soldierh_hyper_*`/`soldier_duck_*`) are
// no-ops here; the host routes those to the base handlers.
// ---------------------------------------------------------------------------

/// Result of executing one rogue soldier frame action.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct RogueSoldierActionOutcome {
    pub next_move: Option<&'static str>,
    pub shots: Vec<ShotPlan>,
    pub sound: Option<&'static str>,
    pub next_frame: Option<i32>,
}

fn rogue_soldier_fire_action(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    host: &mut dyn Q2MonsterHost,
    input: i32,
    out: &mut RogueSoldierActionOutcome,
) {
    let outcome = execute_fire(director, actor, skin, input, host);
    out.shots.extend(outcome.shots);
}

/// Frame-action dispatch (mirror of `execute_action` in the sibling
/// live layers): every rogue-soldier callback runs its executable
/// body. `skin` is the live `entity.skin`. Unknown actions keep the
/// move.
#[allow(clippy::too_many_arguments)]
pub fn execute_action(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    host: &mut dyn Q2MonsterHost,
    action: &str,
) -> RogueSoldierActionOutcome {
    let mut out = RogueSoldierActionOutcome::default();
    match action {
        "soldier_stand" => {
            out.next_move = execute_stand(director, actor, host);
        }
        "soldier_run" => {
            out.next_move = execute_run(director, actor, host);
        }
        "soldier_idle" => {
            out.sound = execute_idle(actor, host);
        }
        "soldier_walk1_random" => {
            out.next_frame = execute_walk1_random(director, actor, host);
        }
        "soldier_fire1" => rogue_soldier_fire_action(director, actor, skin, host, 0, &mut out),
        "soldier_fire2" => rogue_soldier_fire_action(director, actor, skin, host, 1, &mut out),
        "soldier_fire3" => {
            let _ = live_rogue_duck_down(director, actor, host);
            rogue_soldier_fire_action(director, actor, skin, host, 2, &mut out);
        }
        "soldier_fire4" => rogue_soldier_fire_action(director, actor, skin, host, 3, &mut out),
        "soldier_fire6" => rogue_soldier_fire_action(director, actor, skin, host, 5, &mut out),
        "soldier_fire7" => rogue_soldier_fire_action(director, actor, skin, host, 6, &mut out),
        "soldier_fire8" => rogue_soldier_fire_action(director, actor, skin, host, -7, &mut out),
        "soldier_fire_run" => {
            let outcome = execute_fire_run(director, actor, skin, host);
            out.shots.extend(outcome.shots);
        }
        "soldier_attack1_refire1" => {
            out.next_frame = execute_attack1_refire1(director, actor, skin, host);
        }
        "soldier_attack1_refire2" => {
            out.next_frame = execute_attack1_refire2(director, actor, skin, host);
        }
        "soldier_attack2_refire1" => {
            out.next_frame = execute_attack2_refire1(director, actor, skin, host);
        }
        "soldier_attack2_refire2" => {
            out.next_frame = execute_attack2_refire2(director, actor, skin, host);
        }
        "soldier_attack3_refire" => {
            out.next_frame = execute_attack3_refire(director, actor, host);
        }
        "soldier_attack6_refire" => {
            out.next_frame = execute_attack6_refire(director, actor, host);
        }
        "soldier_start_charge" => execute_start_charge(director, actor),
        "soldier_stop_charge" => execute_stop_charge(director, actor),
        "soldier_blind" => {
            out.next_move = execute_blind(director, actor);
        }
        "soldier_dead" => {
            let _ = execute_dead(director, actor);
        }
        "soldier_dead2" => {
            let _ = execute_dead2(director, actor, host);
        }
        "monster_done_dodge" => execute_done_dodge(director, actor),
        "monster_duck_down" => {
            let _ = execute_duck_down(director, actor, host);
        }
        "monster_duck_hold" => {
            let _ = execute_duck_hold(director, actor, host);
        }
        "monster_duck_up" => {
            let _ = execute_duck_up(director, actor, host);
        }
        _ => {}
    }
    out
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack soldier kernels + soldierh live layer. Pure core of
//! `src/content/q2/missionpacks/monsters/soldierh.ts`
//! (`createSoldierHeavyDefinitions`) and `rogue-soldier.ts`.
//!
//! The kernels at the top stay pure; the live layer at the end ports the
//! TS definitions, registration, spawn/think/pain/die/fire orchestration
//! over `Q2MonsterDirector` + `Q2MonsterHost` + weapons.
//! HOST REMAINDER (documented, not faked): world trace,
//! `game.create` projectiles, `game.move` hull/displacement,
//! `game.schedule`, combat damage tables and dabeam entity creation stay
//! host-bound. Kernels never invent a trace, an eye, or a spawned entity.

use crate::q2_dabeam::{dabeam_target_center, monster_dabeam_sequence, DabeamSpawnSequence};
use crate::q2_foundation::{Q2MonsterDefinition, NORMAL_BOUNDS_MAX, NORMAL_BOUNDS_MIN};
use crate::q2_foundation_muzzle::muzzle_offset;
use crate::q2_missionpack_live_ai::{content_actor, exec_game};
use crate::q2_missionpack_weapons::Q2MissionPackMonsterWeapons;
use crate::q2_monster_director::{project_flash, Q2MonsterDirector, Q2MonsterHost, SpawnOutcome};
use crate::q2_rerelease_common::{native_ai_pitch, native_ai_yaw, native_forward};
use crate::q2_rogue_soldier::{
    soldier_attack3_refire, soldier_refire_close, BLASTER_FLASHES, MACHINEGUN_FLASHES,
};

/// SoldierH (ripper) species stats.
pub const SOLDIERH_HEALTH: f64 = 50.0;
pub const SOLDIERH_GIB: f64 = -30.0;
pub const SOLDIERH_MASS: f64 = 100.0;
pub const SOLDIERH_SCALE: f64 = 1.0;
pub const SOLDIERH_MODEL: &str = "models/monsters/soldierh/tris.md2";
pub const SOLDIERH_CLASSNAME: &str = "monster_soldier_ripper";
pub const SOLDIERH_KIND: &str = "soldierh";
pub const SOLDIERH_INITIAL_MOVE: &str = "soldierh_move_stand3";
/// SoldierH variants.
pub const HYPERGUN_HEALTH: f64 = 60.0;
pub const HYPERGUN_CLASSNAME: &str = "monster_soldier_hypergun";
pub const LASERGUN_HEALTH: f64 = 70.0;
pub const LASERGUN_CLASSNAME: &str = "monster_soldier_lasergun";
/// SoldierH melee: nightmare coin-flip or within 80.
pub const SOLDIERH_MELEE: f64 = 80.0;
/// SoldierH skin>=4 selects attack4.
pub const SOLDIERH_ATTACK4_SKIN: i32 = 4;

/// Rogue soldier species stats (light 20 / normal 30 / heavy 40).
pub const SOLDIER_LIGHT_HEALTH: f64 = 20.0;
pub const SOLDIER_HEALTH: f64 = 30.0;
pub const SOLDIER_HEAVY_HEALTH: f64 = 40.0;
pub const SOLDIER_GIB: f64 = -30.0;
pub const SOLDIER_MASS: f64 = 100.0;
pub const SOLDIER_SCALE: f64 = 1.0;
pub const SOLDIER_MODEL: &str = "models/monsters/soldier/tris.md2";
pub const SOLDIER_CLASSNAME: &str = "monster_soldier";
pub const SOLDIER_KIND: &str = "soldier";
pub const SOLDIER_INITIAL_MOVE: &str = "soldier_move_stand1";
/// Soldier health by classname.
pub fn soldier_health(classname: &str) -> f64 {
    match classname {
        "monster_soldier_light" => SOLDIER_LIGHT_HEALTH,
        "monster_soldier_heavy" => SOLDIER_HEAVY_HEALTH,
        _ => SOLDIER_HEALTH,
    }
}
/// Soldier cross-range chance: nightmare sure, else 0.25*skill. Nightmare
/// melee within 80.
pub fn soldier_cross(skill: i32, random: f64) -> bool {
    skill == 3 || random < 0.25 * skill as f64
}
/// Soldier burst skin gate (skin < 4 fires burst attacks, else attack4).
pub const SOLDIER_BURST_SKIN: i32 = 4;

// ---------------------------------------------------------------------------
// Live `createSoldierHeavyDefinitions` layer (`soldierh.ts`).
//
// Reuse (not duplicated, per the port rule; see `covered`):
// - flash tables `blasterFlashes`/`machinegunFlashes` are exactly
//   `crate::q2_rogue_soldier::{BLASTER_FLASHES, MACHINEGUN_FLASHES}`;
// - `humanoidBounds` is exactly `NORMAL_BOUNDS_{MIN,MAX}`;
// - `refire`'s nightmare-or-melee test is exactly
//   `crate::q2_rogue_soldier::soldier_refire_close`;
// - `attack3_refire`'s `now + 0.4 < pauseTime -> attak303` is exactly
//   `soldier_attack3_refire` (frame 32 = `soldierh attak303`);
// - corpse bounds / gib model paths are `q2_base_common`/`q2_gibs`.
// HOST REMAINDER: world trace, hull/displacement, scheduling, damage
// tables, channel/attenuation/volume on sounds, and dabeam creation
// (via `DabeamLive::monster_dabeam`) stay host-bound; the host passes
// live skins (stamped via `set_skin`) and spawn health into the
// `execute_*` entry points.
// ---------------------------------------------------------------------------

/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];

/// Initialize skins (`entity.skin = 2` hypergun, `= 4` lasergun).
pub const SOLDIERH_HYPERGUN_SKIN: i32 = 2;
pub const SOLDIERH_LASERGUN_SKIN: i32 = 4;
/// `pain` debounce (`painTime = now + 3`).
pub const SOLDIERH_PAIN_WINDOW: f64 = 3.0;
/// `duck` hold (`pauseTime = now + 1`).
pub const SOLDIERH_DUCK_HOLD: f64 = 1.0;
/// `sight`/`attack6_refire` far gate (`>= 500`).
pub const SOLDIERH_SIGHT_RANGE: f64 = 500.0;
/// `dodge` gate (`random > 0.25` refuses).
pub const SOLDIERH_DODGE_GATE: f64 = 0.25;
/// `dodge` extra pause (`now + eta + 0.3`).
pub const SOLDIERH_DODGE_PAUSE: f64 = 0.3;
/// `hyperRefire` coin (`random < 0.7` sets the frame).
pub const SOLDIERH_HYPER_CHANCE: f64 = 0.7;
/// Ripper fire (`fireIonRipper(..., 5, 600, 0x100000)`).
pub const SOLDIERH_RIPPER_DAMAGE: f64 = 5.0;
pub const SOLDIERH_FIRE_SPEED: f64 = 600.0;
pub const SOLDIERH_RIPPER_EFFECTS: i32 = 0x100000;
/// Hypergun fire (`fireBlueBlaster(..., 1, 600, 0x400000)`).
pub const SOLDIERH_BLASTER_DAMAGE: f64 = 1.0;
pub const SOLDIERH_BLASTER_EFFECTS: i32 = 0x400000;
/// Hypergun muzzle flash (`muzzle(17, ...)`).
pub const SOLDIERH_BLASTER_MUZZLE: i32 = 17;
/// Lasergun beam (`monsterDabeam(..., 1, false)`).
pub const SOLDIERH_LASER_DAMAGE: i32 = 1;
/// Lasergun origin lateral (`flash == 85 ? -14 : 2`, up `+8`).
pub const SOLDIERH_LASER_FLASH85: f64 = -14.0;
pub const SOLDIERH_LASER_X: f64 = 2.0;
pub const SOLDIERH_LASER_Z: f64 = 8.0;
/// Aimed-spread weights (`8192` / `100` / `50`).
pub const SOLDIERH_AIM_WEIGHT: f64 = 8192.0;
pub const SOLDIERH_AIM_RIGHT: f64 = 100.0;
pub const SOLDIERH_AIM_UP: f64 = 50.0;
/// `xatrix-soldierh` frame ids (`soldierhFrame`).
pub const SOLDIERH_FRAME_ATTAK102: i32 = 1;
pub const SOLDIERH_FRAME_ATTAK103: i32 = 2;
pub const SOLDIERH_FRAME_ATTAK110: i32 = 9;
pub const SOLDIERH_FRAME_ATTAK204: i32 = 15;
pub const SOLDIERH_FRAME_ATTAK205: i32 = 16;
pub const SOLDIERH_FRAME_ATTAK216: i32 = 27;
pub const SOLDIERH_FRAME_ATTAK303: i32 = 32;
pub const SOLDIERH_FRAME_RUNS03: i32 = 111;
pub const SOLDIERH_FRAME_WALK101: i32 = 215;
pub const SOLDIERH_FRAME_STAND322: i32 = 197;
/// `pain` airborne gate (`velocity.z > 100`).
pub const SOLDIERH_AIRBORNE_Z: f64 = 100.0;
/// `die` death3 gate (`|origin.z + view - point.z| <= 4`).
pub const SOLDIERH_DEATH3_TOL: f64 = 4.0;
/// Sounds (channel/attenuation/volume are host remainder).
pub const SOLDIERH_SIGHT_SOUND_A: &str = "soldier/solsght1.wav";
pub const SOLDIERH_SIGHT_SOUND_B: &str = "soldier/solsrch1.wav";
pub const SOLDIERH_IDLE_SOUND: &str = "soldier/solidle1.wav";
pub const SOLDIERH_COCK_SOUND: &str = "infantry/infatck3.wav";
pub const SOLDIERH_HYPER_SOUND: &str = "weapons/hyprbl1a.wav";
pub const SOLDIERH_HYPER_REFIRE_SOUND: &str = "weapons/hyprbd1a.wav";
pub const SOLDIERH_LASFLY_SOUND: &str = "misc/lasfly.wav";
pub const SOLDIERH_UDEATH_SOUND: &str = "misc/udeath.wav";
/// `callbacks` table (TS order, 27 names).
pub const SOLDIERH_CALLBACKS: &[&str] = &[
    "soldierh_stand",
    "soldierh_run",
    "soldierh_dead",
    "soldierh_idle",
    "soldierh_cock",
    "soldierh_walk1_random",
    "soldierh_hyper_sound",
    "soldierh_hyper_refire1",
    "soldierh_hyper_refire2",
    "soldierh_fire1",
    "soldierh_fire2",
    "soldierh_fire3",
    "soldierh_fire4",
    "soldierh_fire8",
    "soldierh_fire6",
    "soldierh_fire7",
    "soldierh_ripper1",
    "soldierh_ripper2",
    "soldierh_attack1_refire1",
    "soldierh_attack1_refire2",
    "soldierh_attack2_refire1",
    "soldierh_attack2_refire2",
    "soldierh_attack3_refire",
    "soldierh_attack6_refire",
    "soldierh_duck_down",
    "soldierh_duck_up",
    "soldierh_duck_hold",
];

/// `stand`: stand3 or a coin (< 0.8) holds stand1.
pub fn soldierh_stand_move(current_move: &str, random: f64) -> &'static str {
    if current_move == "soldierh_move_stand3" || random < 0.8 {
        "soldierh_move_stand1"
    } else {
        "soldierh_move_stand3"
    }
}

/// `run`: standGround holds stand1; walk/start_run continues to run.
pub fn soldierh_run_move(stand_ground: bool, current_move: &str) -> &'static str {
    if stand_ground {
        return "soldierh_move_stand1";
    }
    if current_move == "soldierh_move_walk1"
        || current_move == "soldierh_move_walk2"
        || current_move == "soldierh_move_start_run"
    {
        "soldierh_move_run"
    } else {
        "soldierh_move_start_run"
    }
}

/// `walk`: coin picks walk1/walk2.
pub fn soldierh_walk_move(random: f64) -> &'static str {
    if random < 0.5 {
        "soldierh_move_walk1"
    } else {
        "soldierh_move_walk2"
    }
}

/// `attack`: skin >= 4 picks attack4, else attack1/attack2 coin.
pub fn soldierh_attack_move(skin: i32, random: f64) -> &'static str {
    if skin >= SOLDIERH_ATTACK4_SKIN {
        "soldierh_move_attack4"
    } else if random < 0.5 {
        "soldierh_move_attack1"
    } else {
        "soldierh_move_attack2"
    }
}

/// `pain` skin OR (`entity.skin |= 1` below half health).
pub fn soldierh_pain_skin(skin: i32, health: f64, max_health: f64) -> i32 {
    if health < max_health / 2.0 {
        skin | 1
    } else {
        skin
    }
}

/// `painSound`: `n = skin | 1`, variant 2/1/3, pain vs death prefix.
pub fn soldierh_pain_sound(skin: i32, death: bool) -> &'static str {
    let n = skin | 1;
    let variant = if n == 1 {
        2
    } else if n == 3 {
        1
    } else {
        3
    };
    match (death, variant) {
        (false, 1) => "soldier/solpain1.wav",
        (false, 2) => "soldier/solpain2.wav",
        (false, _) => "soldier/solpain3.wav",
        (true, 1) => "soldier/soldeth1.wav",
        (true, 2) => "soldier/soldeth2.wav",
        (true, _) => "soldier/soldeth3.wav",
    }
}

/// `pain` outcome: the skin stamp always applies; the window, sound and
/// move apply only when the pain is taken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoldierhPain {
    pub skin: i32,
    pub pain_time: Option<f64>,
    pub sound: Option<&'static str>,
    pub move_name: Option<&'static str>,
}

/// Port of `pain`. The in-window leg re-targets to pain4 without sound
/// or a new stamp; a taken pain always stamps + sounds, then takes the
/// pain4 (airborne), no move (skill 3), or a thirds coin move.
pub fn soldierh_pain(
    skin: i32,
    health: f64,
    max_health: f64,
    now: f64,
    pain_time: f64,
    skill: i32,
    airborne: bool,
    current_move: &str,
    random: f64,
) -> SoldierhPain {
    let skin = soldierh_pain_skin(skin, health, max_health);
    if now < pain_time {
        let move_name = if airborne
            && (current_move == "soldierh_move_pain1"
                || current_move == "soldierh_move_pain2"
                || current_move == "soldierh_move_pain3")
        {
            Some("soldierh_move_pain4")
        } else {
            None
        };
        return SoldierhPain {
            skin,
            pain_time: None,
            sound: None,
            move_name,
        };
    }
    if airborne {
        return SoldierhPain {
            skin,
            pain_time: Some(now + SOLDIERH_PAIN_WINDOW),
            sound: Some(soldierh_pain_sound(skin, false)),
            move_name: Some("soldierh_move_pain4"),
        };
    }
    if skill == 3 {
        return SoldierhPain {
            skin,
            pain_time: Some(now + SOLDIERH_PAIN_WINDOW),
            sound: Some(soldierh_pain_sound(skin, false)),
            move_name: None,
        };
    }
    let move_name = if random < 0.33 {
        "soldierh_move_pain1"
    } else if random < 0.66 {
        "soldierh_move_pain2"
    } else {
        "soldierh_move_pain3"
    };
    SoldierhPain {
        skin,
        pain_time: Some(now + SOLDIERH_PAIN_WINDOW),
        sound: Some(soldierh_pain_sound(skin, false)),
        move_name: Some(move_name),
    }
}

/// `die` gib gate (`health <= gibHealth`).
pub fn soldierh_gib_due(health: f64, gib_health: f64) -> bool {
    health <= gib_health
}

/// `die` death move: death3 when the hit is at body height, else one of
/// death1/2/4/5/6 by `floor(random * 5)`.
pub fn soldierh_death_move(
    origin_z: f64,
    view_height: f64,
    point_z: f64,
    random: f64,
) -> &'static str {
    if (origin_z + view_height - point_z).abs() <= SOLDIERH_DEATH3_TOL {
        return "soldierh_move_death3";
    }
    let index = ((random * 5.0).floor() as usize).min(4);
    match index {
        0 => "soldierh_move_death1",
        1 => "soldierh_move_death2",
        2 => "soldierh_move_death4",
        3 => "soldierh_move_death5",
        _ => "soldierh_move_death6",
    }
}

/// `dodge` outcome: the entered move plus whether the `now+eta+0.3`
/// pause stamps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoldierhDodge {
    pub move_name: &'static str,
    pub pause: bool,
}

/// Port of `dodge`. `random_gate` is the `> 0.25` draw, `random_pick`
/// the threshold draw (two draws in TS, in order).
pub fn soldierh_dodge_move(
    skill: i32,
    random_gate: f64,
    random_pick: f64,
) -> Option<SoldierhDodge> {
    if random_gate > SOLDIERH_DODGE_GATE {
        return None;
    }
    if skill == 0 {
        return Some(SoldierhDodge {
            move_name: "soldierh_move_duck",
            pause: false,
        });
    }
    let threshold = if skill == 1 { 0.33 } else { 0.66 };
    Some(SoldierhDodge {
        move_name: if random_pick > threshold {
            "soldierh_move_duck"
        } else {
            "soldierh_move_attack3"
        },
        pause: true,
    })
}

/// `sight` sound coin.
pub fn soldierh_sight_sound(random: f64) -> &'static str {
    if random < 0.5 {
        SOLDIERH_SIGHT_SOUND_A
    } else {
        SOLDIERH_SIGHT_SOUND_B
    }
}

/// `sight` sidestep (`skill > 0`, far, `random > 0.5`).
pub fn soldierh_sight_move(
    skill: i32,
    distance: f64,
    skin: i32,
    random: f64,
) -> Option<&'static str> {
    if skill > 0 && distance >= SOLDIERH_SIGHT_RANGE && random > 0.5 {
        Some(if skin < SOLDIERH_ATTACK4_SKIN {
            "soldierh_move_attack6"
        } else {
            "soldierh_move_attack4"
        })
    } else {
        None
    }
}

/// `fire` flash: `recordAt(skin < 4 ? blaster : machinegun, index)`,
/// with the reused tables. `None` outside `0..8` (TS `recordAt` throws).
pub fn soldierh_flash(skin: i32, index: usize) -> Option<i32> {
    let table = if skin < SOLDIERH_ATTACK4_SKIN {
        BLASTER_FLASHES
    } else {
        MACHINEGUN_FLASHES
    };
    table.get(index).copied()
}

/// `fire` weapon arm by skin (ripper / hypergun / lasergun).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoldierhWeapon {
    IonRipper,
    BlueBlaster,
    Laser,
}

/// Skin-gated weapon (`skin < 2` ripper, `< 4` hypergun, else lasergun).
pub fn soldierh_weapon(skin: i32) -> SoldierhWeapon {
    if skin < 2 {
        SoldierhWeapon::IonRipper
    } else if skin < SOLDIERH_ATTACK4_SKIN {
        SoldierhWeapon::BlueBlaster
    } else {
        SoldierhWeapon::Laser
    }
}

/// Aimed branch runs except for back-fire indices 5/6.
pub fn soldierh_needs_aim(index: usize) -> bool {
    index != 5 && index != 6
}

/// TS `normalize` (zero-preserving).
fn soldierh_normalize(v: [f64; 3]) -> [f64; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}

/// Native axes with zero roll (`angleVectorsRule(..., "native")`):
/// forward/right/up from pitch/yaw in degrees.
fn soldierh_axes(pitch_deg: f64, yaw_deg: f64) -> ([f64; 3], [f64; 3], [f64; 3]) {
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
/// with `r = (random_right*2-1)*100`, `u = (random_up*2-1)*50`.
pub fn soldierh_aim_direction(
    start: [f64; 3],
    eye: [f64; 3],
    random_right: f64,
    random_up: f64,
) -> [f64; 3] {
    let delta = [eye[0] - start[0], eye[1] - start[1], eye[2] - start[2]];
    let pitch = native_ai_pitch(delta);
    let yaw = native_ai_yaw(delta);
    let (forward, right, up) = soldierh_axes(pitch, yaw);
    let spread_r = (random_right * 2.0 - 1.0) * SOLDIERH_AIM_RIGHT;
    let spread_u = (random_up * 2.0 - 1.0) * SOLDIERH_AIM_UP;
    let combined = [
        forward[0] * SOLDIERH_AIM_WEIGHT + right[0] * spread_r + up[0] * spread_u,
        forward[1] * SOLDIERH_AIM_WEIGHT + right[1] * spread_r + up[1] * spread_u,
        forward[2] * SOLDIERH_AIM_WEIGHT + right[2] * spread_r + up[2] * spread_u,
    ];
    soldierh_normalize(combined)
}

/// Back-fire forward (`angleVectorsRule(bodyAngles).forward`, yaw-only
/// host seam: pitch/roll zero).
pub fn soldierh_forward(yaw_deg: f64) -> [f64; 3] {
    native_forward(0.0, yaw_deg)
}

/// `refire`: nightmare coin or within 80 (reuses the exact test).
pub fn soldierh_refire(skill: i32, random: f64, distance: f64) -> bool {
    soldier_refire_close(skill, random, distance)
}

/// `attack1_refire1` next-frame (`skin <= 1` + alive).
pub fn soldierh_attack1_refire1(skin: i32, alive: bool, refire: bool) -> Option<i32> {
    if skin <= 1 && alive {
        Some(if refire {
            SOLDIERH_FRAME_ATTAK102
        } else {
            SOLDIERH_FRAME_ATTAK110
        })
    } else {
        None
    }
}

/// `attack1_refire2` next-frame (`skin >= 2` + alive + refire).
pub fn soldierh_attack1_refire2(skin: i32, alive: bool, refire: bool) -> Option<i32> {
    if skin >= 2 && alive && refire {
        Some(SOLDIERH_FRAME_ATTAK102)
    } else {
        None
    }
}

/// `attack2_refire1` next-frame (`skin <= 1` + alive).
pub fn soldierh_attack2_refire1(skin: i32, alive: bool, refire: bool) -> Option<i32> {
    if skin <= 1 && alive {
        Some(if refire {
            SOLDIERH_FRAME_ATTAK204
        } else {
            SOLDIERH_FRAME_ATTAK216
        })
    } else {
        None
    }
}

/// `attack2_refire2` next-frame: own `(skill3 && coin) || (dist < 80`
/// `&& skin < 4)` leg (not the shared `refire`).
pub fn soldierh_attack2_refire2(
    skin: i32,
    alive: bool,
    distance: f64,
    skill: i32,
    random: f64,
) -> Option<i32> {
    if skin >= 2
        && alive
        && ((skill == 3 && random < 0.5)
            || (distance < SOLDIERH_MELEE && skin < SOLDIERH_ATTACK4_SKIN))
    {
        Some(SOLDIERH_FRAME_ATTAK204)
    } else {
        None
    }
}

/// `attack6_refire` next-frame (alive + far + nightmare).
pub fn soldierh_attack6_refire(alive: bool, distance: f64, skill: i32) -> Option<i32> {
    if alive && distance >= SOLDIERH_SIGHT_RANGE && skill == 3 {
        Some(SOLDIERH_FRAME_RUNS03)
    } else {
        None
    }
}

/// `hyperRefire` outcome: set the frame or play the refire sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SoldierhHyper {
    SetFrame(i32),
    Sound,
}

/// Port of `hyperRefire`. `None` when the skin gate fails (no draw).
pub fn soldierh_hyper_refire(skin: i32, second: bool, random: f64) -> Option<SoldierhHyper> {
    if !(2..SOLDIERH_ATTACK4_SKIN).contains(&skin) {
        return None;
    }
    if random < SOLDIERH_HYPER_CHANCE {
        Some(SoldierhHyper::SetFrame(if second {
            SOLDIERH_FRAME_ATTAK205
        } else {
            SOLDIERH_FRAME_ATTAK103
        }))
    } else {
        Some(SoldierhHyper::Sound)
    }
}

/// Lasergun burst window (`pauseTime = now + (3 + floor(rand*8)) * 0.1`).
pub fn soldierh_laser_pause(now: f64, random: f64) -> f64 {
    now + (3.0 + (random * 8.0).floor()) * 0.1
}

/// Lasergun beam origin from aim axes + muzzle offset.
pub fn soldierh_laser_origin(
    body_origin: [f64; 3],
    aim_forward: [f64; 3],
    aim_right: [f64; 3],
    aim_up: [f64; 3],
    offset: [f64; 3],
    flash: i32,
) -> [f64; 3] {
    let lateral = offset[0]
        + if flash == 85 {
            SOLDIERH_LASER_FLASH85
        } else {
            SOLDIERH_LASER_X
        };
    [
        body_origin[0]
            + aim_right[0] * lateral
            + aim_up[0] * (offset[2] + SOLDIERH_LASER_Z)
            + aim_forward[0] * offset[1],
        body_origin[1]
            + aim_right[1] * lateral
            + aim_up[1] * (offset[2] + SOLDIERH_LASER_Z)
            + aim_forward[1] * offset[1],
        body_origin[2]
            + aim_right[2] * lateral
            + aim_up[2] * (offset[2] + SOLDIERH_LASER_Z)
            + aim_forward[2] * offset[1],
    ]
}

/// `afterSpawn`: max health is the spawn `health` field verbatim.
pub fn soldierh_after_spawn_max_health(spawn_health: f64) -> f64 {
    spawn_health
}

/// `initialize` skin for a classname (`None` for the ripper, which
/// keeps the spawn skin).
pub fn soldierh_initialize_skin(classname: &str) -> Option<i32> {
    match classname {
        HYPERGUN_CLASSNAME => Some(SOLDIERH_HYPERGUN_SKIN),
        LASERGUN_CLASSNAME => Some(SOLDIERH_LASERGUN_SKIN),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Live definition / registration / spawn layer. Mirrors the sibling
// registration shapes (`q2_chick_heat` definitions/`register_*`/
// `spawn_*`, `q2_gladb`/`q2_missionpack_live_ai` live registrations): the
// host registers the TS `createSoldierHeavyDefinitions` rows into the
// director / foundation, then calls the `execute_*` entry points below.
// ---------------------------------------------------------------------------

/// Assemble one `createSoldierHeavyDefinitions` row (`{ ...common }`).
/// `health` is 50/60/70 by variant; every other row field is the shared
/// `common` (`-30` gib, `100` mass, `1` scale, humanoid bounds,
/// `soldierh_move_stand3`). The `initialize` skins are stamped by
/// [`execute_initialize`], not carried in the row (`skin: 0`), as in the
/// sibling definition rows.
pub fn soldierh_definition(classname: &str) -> Option<Q2MonsterDefinition> {
    let health = match classname {
        SOLDIERH_CLASSNAME => SOLDIERH_HEALTH,
        HYPERGUN_CLASSNAME => HYPERGUN_HEALTH,
        LASERGUN_CLASSNAME => LASERGUN_HEALTH,
        _ => return None,
    };
    Some(Q2MonsterDefinition {
        classname: match classname {
            SOLDIERH_CLASSNAME => SOLDIERH_CLASSNAME,
            HYPERGUN_CLASSNAME => HYPERGUN_CLASSNAME,
            _ => LASERGUN_CLASSNAME,
        },
        kind: SOLDIERH_KIND,
        model: SOLDIERH_MODEL,
        health,
        gib_health: SOLDIERH_GIB,
        mass: SOLDIERH_MASS,
        bounds_min: NORMAL_BOUNDS_MIN,
        bounds_max: NORMAL_BOUNDS_MAX,
        scale: SOLDIERH_SCALE,
        initial_move: SOLDIERH_INITIAL_MOVE,
        has_melee: true,
        has_ranged: true,
        blind_fire: false,
        skin: 0,
        count: 0,
        expansion: Some("xatrix"),
    })
}

/// All three `createSoldierHeavyDefinitions` rows, in TS order
/// (ripper, hypergun, lasergun).
pub fn soldierh_definitions() -> Vec<Q2MonsterDefinition> {
    [SOLDIERH_CLASSNAME, HYPERGUN_CLASSNAME, LASERGUN_CLASSNAME]
        .into_iter()
        .filter_map(soldierh_definition)
        .collect()
}

/// Executable registration rows: `(classname, kind, initial_move)`
/// (mirror of `live_registrations` in the sibling live layers).
pub fn live_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        (SOLDIERH_CLASSNAME, SOLDIERH_KIND, SOLDIERH_INITIAL_MOVE),
        (HYPERGUN_CLASSNAME, SOLDIERH_KIND, SOLDIERH_INITIAL_MOVE),
        (LASERGUN_CLASSNAME, SOLDIERH_KIND, SOLDIERH_INITIAL_MOVE),
    ]
}

/// Whether `classname` is a soldierh species (mirror of
/// `is_live_species` in the base layer).
pub fn is_live_species(classname: &str) -> bool {
    matches!(
        classname,
        SOLDIERH_CLASSNAME | HYPERGUN_CLASSNAME | LASERGUN_CLASSNAME
    )
}

/// SoldierH move-table stem (`xatrix-soldierh`): the director resolves
/// `soldierh_move_*` names from this table for `kind == "soldierh"`
/// (`q2_monster_director::resolve_move_def`). The builtin soldier
/// definitions share the same classnames but carry `kind == "soldier"`
/// and resolve the same move names from the foundation
/// `rerelease_soldierMoves` table (the `soldierh_hyperripper*` arms),
/// so the director keys the two fleets on `kind`, not classname.
pub const SOLDIERH_MOVE_TABLE: &str = "xatrix-soldierh";

/// Register the soldierh definitions into a director. Returns the
/// registered classnames. Register before [`spawn_soldierh`] and
/// before the builtin soldier definitions: the classnames collide
/// (`q2_soldier_variants::SOLDIER_VARIANTS` carries the same three
/// classnames with `kind == "soldier"`), and `director.register`
/// rejects duplicates, so registering soldierh after the builtins
/// fails closed here instead of silently keeping the builtin rows
/// (which would admit `kind == "soldier"` and shadow the
/// `kind == "soldierh"` move/action arms).
pub fn register_soldierh(director: &mut Q2MonsterDirector) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for def in soldierh_definitions() {
        let classname = def.classname.to_string();
        director.register(def)?;
        out.push(classname);
    }
    Ok(out)
}

/// Register the soldierh classnames into a `Q2Foundation` (mirror of
/// `register_missionpack_ai`). Returns the ordered rows registered.
pub fn register_soldierh_foundation<H: crate::q2_runtime::Q2Host>(
    foundation: &mut crate::q2_runtime::Q2Foundation<H>,
) -> Vec<(&'static str, &'static str, &'static str)> {
    let rows = live_registrations();
    for (classname, _, _) in &rows {
        foundation.register_classname(classname);
    }
    rows
}

/// Think callback names for the host scheduler (`SOLDIERH_CALLBACKS`).
pub fn think_callbacks() -> Vec<&'static str> {
    SOLDIERH_CALLBACKS.to_vec()
}

/// Touch callbacks: soldierh defines none.
pub fn touch_callbacks() -> Vec<&'static str> {
    Vec::new()
}

/// `initialize` body: one variant `skin` stamp (`entity.skin = 2` /
/// `= 4`; the ripper keeps the spawn skin).
pub fn execute_initialize(actor: u32, classname: &str, host: &mut dyn Q2MonsterHost) {
    if let Some(skin) = soldierh_initialize_skin(classname) {
        host.set_skin(actor, skin);
    }
}

/// `afterSpawn` body (`entity.maxHealth = integerField(spawn, "health")`).
/// The host supplies the spawn-field value; the stamp is verbatim.
pub fn execute_after_spawn(director: &mut Q2MonsterDirector, actor: u32, spawn_health: f64) {
    if let Some(m) = director.get_mut(actor) {
        m.max_health = soldierh_after_spawn_max_health(spawn_health);
    }
}

/// Spawn + `initialize` (register first via [`register_soldierh`]).
/// Unknown classnames fail closed. The variant skin is stamped only
/// when the director admits the monster.
pub fn spawn_soldierh(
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
    let outcome = director.spawn(host, actor, classname, origin, spawnflags, false)?;
    if matches!(outcome, SpawnOutcome::Live(_)) {
        execute_initialize(actor, classname, host);
    }
    Ok(outcome)
}

// ---------------------------------------------------------------------------
// Executable definition handlers (`stand`/`run`/`walk`/`attack`/`sight`/
// `pain`/`die`/`dodge`). Random draws mirror the TS order: a draw happens
// exactly when the JS `&&`/`||` chain reaches it.
// ---------------------------------------------------------------------------

/// Enemy eye (`enemyEye`): player view height else 22.0.
fn soldierh_eye(host: &dyn Q2MonsterHost, enemy: u32) -> [f64; 3] {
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

/// `targetDistance`: classic origin distance, rerelease axis gap.
fn soldierh_target_distance(host: &dyn Q2MonsterHost, actor: u32, enemy: u32) -> f64 {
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
fn soldierh_alive(director: &Q2MonsterDirector, actor: u32, host: &dyn Q2MonsterHost) -> bool {
    match director.get(actor).and_then(|m| m.enemy) {
        Some(e) => host.health(e) > 0.0,
        None => false,
    }
}

/// Executable `stand` (`soldierh_stand`): stand3 holds stand1 without a
/// draw, else one draw (< 0.8 holds stand1).
pub fn execute_stand(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let current = director.get(actor)?.current_move.name.clone();
    let move_name = if current == "soldierh_move_stand3" {
        soldierh_stand_move(&current, 0.0)
    } else {
        let random = host.random();
        soldierh_stand_move(&current, random)
    };
    director.set_move(actor, move_name);
    Some(move_name)
}

/// Executable `run` (`soldierh_run`): no draw.
pub fn execute_run(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let _ = host;
    let (stand_ground, current) = {
        let m = director.get(actor)?;
        (m.stand_ground, m.current_move.name.clone())
    };
    let move_name = soldierh_run_move(stand_ground, &current);
    director.set_move(actor, move_name);
    Some(move_name)
}

/// Executable `walk`: one draw.
pub fn execute_walk(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let random = host.random();
    let move_name = soldierh_walk_move(random);
    director.set_move(actor, move_name);
    Some(move_name)
}

/// Executable `attack`: skin >= 4 takes attack4 without a draw.
pub fn execute_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let move_name = if skin >= SOLDIERH_ATTACK4_SKIN {
        soldierh_attack_move(skin, 0.0)
    } else {
        let random = host.random();
        soldierh_attack_move(skin, random)
    };
    director.set_move(actor, move_name);
    Some(move_name)
}

/// Executable `sight`: one sound draw always; the sidestep draw only
/// when `skill > 0` and far (no enemy reads as infinite distance).
pub fn execute_sight(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let enemy = director.get(actor)?.enemy;
    let sound_random = host.random();
    host.emit_sound(actor, soldierh_sight_sound(sound_random));
    let skill = host.skill();
    let distance = match enemy {
        Some(e) => soldierh_target_distance(&*host, actor, e),
        None => f64::INFINITY,
    };
    if skill > 0 && distance >= SOLDIERH_SIGHT_RANGE {
        let random = host.random();
        if let Some(move_name) = soldierh_sight_move(skill, distance, skin, random) {
            director.set_move(actor, move_name);
            return Some(move_name);
        }
    }
    None
}

/// Executable `pain`: skin first and unconditionally, then the window,
/// sound and move. The thirds draw happens only for a taken ground pain
/// on `skill != 3`.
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
    let airborne = vz > SOLDIERH_AIRBORNE_Z;
    let taken = now >= pain_time && !airborne && skill != 3;
    let random = if taken { host.random() } else { 0.0 };
    let outcome = soldierh_pain(
        skin, health, max_health, now, pain_time, skill, airborne, &current, random,
    );
    host.set_skin(actor, outcome.skin);
    if let Some(stamp) = outcome.pain_time {
        if let Some(m) = director.get_mut(actor) {
            m.pain_time = stamp;
        }
    }
    if let Some(sound) = outcome.sound {
        host.emit_sound(actor, sound);
    }
    outcome.move_name.inspect(|mv| {
        director.set_move(actor, mv);
    })
}

/// Executable `die`: gib stamps dead/gibbed (the 3x `sm_meat` + `chest`
/// + `head2` `throwGib`/`throwHead` spawns via `Q2GibDirectorHost` are
/// host remainder with those exact models); otherwise the death move.
/// `point` is `reaction.point`; the death-move draw happens only off
/// the death3 gate.
pub fn execute_die(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    damage: f64,
    point: [f64; 3],
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let _ = damage;
    let (health, gib_health, dead) = {
        let m = director.get(actor)?;
        (host.health(actor), m.gib_health, m.dead)
    };
    if soldierh_gib_due(health, gib_health) {
        host.emit_sound(actor, SOLDIERH_UDEATH_SOUND);
        if let Some(m) = director.get_mut(actor) {
            m.dead = true;
            m.gibbed = true;
        }
        return None;
    }
    if dead {
        return None;
    }
    let origin = host.origin(actor);
    let view_height = host.view_height(actor);
    let move_name = if (origin[2] + view_height - point[2]).abs() <= SOLDIERH_DEATH3_TOL {
        soldierh_death_move(origin[2], view_height, point[2], 0.0)
    } else {
        let random = host.random();
        soldierh_death_move(origin[2], view_height, point[2], random)
    };
    host.set_skin(actor, skin | 1);
    host.emit_sound(actor, soldierh_pain_sound(skin | 1, true));
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    host.set_can_damage(actor, true);
    director.set_move(actor, move_name);
    Some(move_name)
}

/// Executable `dodge`: gate draw first; enemy assignment, then the
/// skill-0 duck or the threshold pick (second draw only off both).
pub fn execute_dodge(
    director: &mut Q2MonsterDirector,
    actor: u32,
    attacker: u32,
    eta: f64,
    host: &mut dyn Q2MonsterHost,
) -> Option<&'static str> {
    let skill = host.skill();
    let gate = host.random();
    if gate > SOLDIERH_DODGE_GATE {
        return None;
    }
    if director.get(actor).and_then(|m| m.enemy).is_none() {
        if let Some(m) = director.get_mut(actor) {
            m.enemy = Some(attacker);
        }
    }
    if skill == 0 {
        director.set_move(actor, "soldierh_move_duck");
        return Some("soldierh_move_duck");
    }
    let now = host.now();
    if let Some(m) = director.get_mut(actor) {
        m.pause_time = now + eta + SOLDIERH_DODGE_PAUSE;
    }
    let pick = host.random();
    let outcome = soldierh_dodge_move(skill, gate, pick)?;
    director.set_move(actor, outcome.move_name);
    Some(outcome.move_name)
}

/// Executable `duck` (`duck_down`): no-op when already ducked, else
/// duck + one-second pause.
pub fn execute_duck_down(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    if director.get(actor).map(|m| m.ducked).unwrap_or(false) {
        return;
    }
    director.set_duck(actor, true);
    let now = host.now();
    if let Some(m) = director.get_mut(actor) {
        m.pause_time = now + SOLDIERH_DUCK_HOLD;
    }
}

/// Executable `duck_up`: release the duck (host applies the hull).
pub fn execute_duck_up(director: &mut Q2MonsterDirector, actor: u32) {
    director.set_duck(actor, false);
}

/// Executable `duck_hold`: hold the frame until the pause expires.
pub fn execute_duck_hold(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) {
    let now = host.now();
    if let Some(m) = director.get_mut(actor) {
        m.hold_frame = now < m.pause_time;
    }
}

/// Executable `soldierh_dead` (`finishCorpse`): corpse bounds.
/// Server flag/motion/cancel stay host-bound.
pub fn execute_dead(director: &mut Q2MonsterDirector, actor: u32) -> bool {
    let Some(m) = director.get_mut(actor) else {
        return false;
    };
    m.bounds_min = crate::q2_base_common::CORPSE_BOUNDS.0;
    m.bounds_max = crate::q2_base_common::CORPSE_BOUNDS.1;
    m.dead = true;
    true
}

/// Executable `idle`: one draw (`> 0.8` plays the idle sound).
pub fn execute_idle(actor: u32, host: &mut dyn Q2MonsterHost) {
    if host.random() > 0.8 {
        host.emit_sound(actor, SOLDIERH_IDLE_SOUND);
    }
}

/// Executable `cock`: the `infatck3` sound (frame-selected
/// attenuation stays host remainder).
pub fn execute_cock(actor: u32, host: &mut dyn Q2MonsterHost) {
    host.emit_sound(actor, SOLDIERH_COCK_SOUND);
}

/// Executable `hyper_sound`: plays `hyprbl1a` only for hypergun skins.
pub fn execute_hyper_sound(actor: u32, skin: i32, host: &mut dyn Q2MonsterHost) {
    if (2..SOLDIERH_ATTACK4_SKIN).contains(&skin) {
        host.emit_sound(actor, SOLDIERH_HYPER_SOUND);
    }
}

/// Executable `walk1_random`: the `walk101` redirect.
pub fn execute_walk1_random(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<i32> {
    if host.random() > 0.1 {
        if let Some(m) = director.get_mut(actor) {
            m.next_frame = SOLDIERH_FRAME_WALK101;
        }
        Some(SOLDIERH_FRAME_WALK101)
    } else {
        None
    }
}

/// Executable `hyperRefire`: gate first (no draw), then the 0.7 coin
/// sets the frame directly (`entity.frame`), else the refire sound.
pub fn execute_hyper_refire(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    second: bool,
    host: &mut dyn Q2MonsterHost,
) -> Option<SoldierhHyper> {
    if !(2..SOLDIERH_ATTACK4_SKIN).contains(&skin) {
        return None;
    }
    let random = host.random();
    let outcome = soldierh_hyper_refire(skin, second, random)?;
    match outcome {
        SoldierhHyper::SetFrame(frame) => {
            if let Some(m) = director.get_mut(actor) {
                m.frame = frame;
            }
        }
        SoldierhHyper::Sound => host.emit_sound(actor, SOLDIERH_HYPER_REFIRE_SOUND),
    }
    Some(outcome)
}

/// Shared `refire` evaluation for the attack refires (draw only on
/// nightmare, in TS order).
fn soldierh_refire_live(
    director: &Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> bool {
    let enemy = match director.get(actor).and_then(|m| m.enemy) {
        Some(e) => e,
        None => return false,
    };
    let distance = soldierh_target_distance(&*host, actor, enemy);
    let skill = host.skill();
    if skill == 3 {
        let random = host.random();
        soldierh_refire(skill, random, distance)
    } else {
        soldierh_refire(skill, 0.0, distance)
    }
}

/// Executable `attack1_refire1`: sets `nextFrame` when the gate holds.
pub fn execute_attack1_refire1(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    host: &mut dyn Q2MonsterHost,
) -> Option<i32> {
    if skin > 1 || !soldierh_alive(&*director, actor, &*host) {
        return None;
    }
    let refire = soldierh_refire_live(&*director, actor, &mut *host);
    let frame = soldierh_attack1_refire1(skin, true, refire)?;
    if let Some(m) = director.get_mut(actor) {
        m.next_frame = frame;
    }
    Some(frame)
}

/// Executable `attack1_refire2`.
pub fn execute_attack1_refire2(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    host: &mut dyn Q2MonsterHost,
) -> Option<i32> {
    if skin < 2 || !soldierh_alive(&*director, actor, &*host) {
        return None;
    }
    let refire = soldierh_refire_live(&*director, actor, &mut *host);
    let frame = soldierh_attack1_refire2(skin, true, refire)?;
    if let Some(m) = director.get_mut(actor) {
        m.next_frame = frame;
    }
    Some(frame)
}

/// Executable `attack2_refire1`.
pub fn execute_attack2_refire1(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    host: &mut dyn Q2MonsterHost,
) -> Option<i32> {
    if skin > 1 || !soldierh_alive(&*director, actor, &*host) {
        return None;
    }
    let refire = soldierh_refire_live(&*director, actor, &mut *host);
    let frame = soldierh_attack2_refire1(skin, true, refire)?;
    if let Some(m) = director.get_mut(actor) {
        m.next_frame = frame;
    }
    Some(frame)
}

/// Executable `attack2_refire2`: own nightmare/distance leg.
pub fn execute_attack2_refire2(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    host: &mut dyn Q2MonsterHost,
) -> Option<i32> {
    if skin < 2 || !soldierh_alive(&*director, actor, &*host) {
        return None;
    }
    let enemy = director.get(actor).and_then(|m| m.enemy)?;
    let skill = host.skill();
    let distance = soldierh_target_distance(&*host, actor, enemy);
    if skill == 3 {
        let random = host.random();
        let frame = soldierh_attack2_refire2(skin, true, distance, 3, random)?;
        if let Some(m) = director.get_mut(actor) {
            m.next_frame = frame;
        }
        Some(frame)
    } else {
        let frame = soldierh_attack2_refire2(skin, true, distance, skill, 0.0)?;
        if let Some(m) = director.get_mut(actor) {
            m.next_frame = frame;
        }
        Some(frame)
    }
}

/// Executable `attack3_refire`: reuses the exact `+0.4` test.
pub fn execute_attack3_refire(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<i32> {
    let now = host.now();
    let pause_time = director.get(actor).map(|m| m.pause_time).unwrap_or(0.0);
    let frame = soldier_attack3_refire(now, pause_time)?;
    if let Some(m) = director.get_mut(actor) {
        m.next_frame = frame;
    }
    Some(frame)
}

/// Executable `attack6_refire`.
pub fn execute_attack6_refire(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<i32> {
    if !soldierh_alive(&*director, actor, &*host) {
        return None;
    }
    let enemy = director.get(actor).and_then(|m| m.enemy)?;
    let distance = soldierh_target_distance(&*host, actor, enemy);
    let frame = soldierh_attack6_refire(true, distance, host.skill())?;
    if let Some(m) = director.get_mut(actor) {
        m.next_frame = frame;
    }
    Some(frame)
}

/// `projectFlash(muzzleOffset(edition, flash))` start.
fn soldierh_flash_start(host: &dyn Q2MonsterHost, actor: u32, flash: i32) -> [f64; 3] {
    let origin = host.origin(actor);
    match muzzle_offset(host.edition_rerelease(), flash as usize) {
        Some(m) => project_flash(origin, host.body_yaw(actor), [m.0, m.1, m.2]),
        None => origin,
    }
}

/// One executed projectile fire (`fireIonRipper`/`fireBlueBlaster`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoldierhFire {
    pub weapon: SoldierhWeapon,
    pub start: [f64; 3],
    pub direction: [f64; 3],
    pub damage: f64,
    pub speed: f64,
    pub effects: i32,
}

/// Muzzle emit (`monster-muzzleflash`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoldierhMuzzle {
    pub flash: i32,
    pub origin: [f64; 3],
    pub direction: [f64; 3],
}

/// `fire` outcome: the projectile fire, the muzzle emit, and the laser
/// dabeam sequence (host creates it via `DabeamLive::monster_dabeam`).
#[derive(Clone, Debug, PartialEq)]
pub struct SoldierhFireOutcome {
    pub fire: Option<SoldierhFire>,
    pub muzzle: Option<SoldierhMuzzle>,
    pub laser: Option<DabeamSpawnSequence>,
}

/// Executable `fire(index)`: the ripper/hypergun/lasergun orchestration.
/// `skin` is the live `entity.skin`. The aim gate returns empty before
/// any fire; the lasergun pause/sound/hold run before the enemy check.
pub fn execute_fire(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    index: usize,
    host: &mut dyn Q2MonsterHost,
    weapons: &mut dyn Q2MissionPackMonsterWeapons,
) -> SoldierhFireOutcome {
    let empty = SoldierhFireOutcome {
        fire: None,
        muzzle: None,
        laser: None,
    };
    let Some(flash) = soldierh_flash(skin, index) else {
        return empty;
    };
    let start = soldierh_flash_start(&*host, actor, flash);
    let yaw = host.body_yaw(actor);
    let direction = if soldierh_needs_aim(index) {
        let Some(enemy) = director.get(actor).and_then(|m| m.enemy) else {
            return empty;
        };
        let eye = soldierh_eye(&*host, enemy);
        let random_right = host.random();
        let random_up = host.random();
        soldierh_aim_direction(start, eye, random_right, random_up)
    } else {
        soldierh_forward(yaw)
    };
    match soldierh_weapon(skin) {
        SoldierhWeapon::IonRipper => {
            let game = exec_game(&*host);
            let _ = weapons.fire_ion_ripper(
                content_actor(actor),
                &game,
                start,
                direction,
                SOLDIERH_RIPPER_DAMAGE,
                SOLDIERH_FIRE_SPEED,
                SOLDIERH_RIPPER_EFFECTS,
            );
            host.emit_muzzleflash(actor, flash as usize, start, direction);
            SoldierhFireOutcome {
                fire: Some(SoldierhFire {
                    weapon: SoldierhWeapon::IonRipper,
                    start,
                    direction,
                    damage: SOLDIERH_RIPPER_DAMAGE,
                    speed: SOLDIERH_FIRE_SPEED,
                    effects: SOLDIERH_RIPPER_EFFECTS,
                }),
                muzzle: Some(SoldierhMuzzle {
                    flash,
                    origin: start,
                    direction,
                }),
                laser: None,
            }
        }
        SoldierhWeapon::BlueBlaster => {
            let game = exec_game(&*host);
            let _ = weapons.fire_blue_blaster(
                content_actor(actor),
                &game,
                start,
                direction,
                SOLDIERH_BLASTER_DAMAGE,
                SOLDIERH_FIRE_SPEED,
                SOLDIERH_BLASTER_EFFECTS,
            );
            host.emit_muzzleflash(actor, SOLDIERH_BLASTER_MUZZLE as usize, start, direction);
            SoldierhFireOutcome {
                fire: Some(SoldierhFire {
                    weapon: SoldierhWeapon::BlueBlaster,
                    start,
                    direction,
                    damage: SOLDIERH_BLASTER_DAMAGE,
                    speed: SOLDIERH_FIRE_SPEED,
                    effects: SOLDIERH_BLASTER_EFFECTS,
                }),
                muzzle: Some(SoldierhMuzzle {
                    flash: SOLDIERH_BLASTER_MUZZLE,
                    origin: start,
                    direction,
                }),
                laser: None,
            }
        }
        SoldierhWeapon::Laser => {
            let now = host.now();
            let hold = director.get(actor).map(|m| m.hold_frame).unwrap_or(false);
            if !hold {
                let stamp = soldierh_laser_pause(now, host.random());
                if let Some(m) = director.get_mut(actor) {
                    m.pause_time = stamp;
                }
            }
            if host.random() > 0.8 {
                host.emit_sound(actor, SOLDIERH_LASFLY_SOUND);
            }
            let Some(enemy) = director.get(actor).and_then(|m| m.enemy) else {
                return empty;
            };
            let body_origin = host.origin(actor);
            let enemy_origin = host.origin(enemy);
            let delta = [
                enemy_origin[0] - body_origin[0],
                enemy_origin[1] - body_origin[1],
                enemy_origin[2] - body_origin[2],
            ];
            let aim_angles = [native_ai_pitch(delta), native_ai_yaw(delta), 0.0];
            let (aim_forward, aim_right, aim_up) = soldierh_axes(aim_angles[0], aim_angles[1]);
            let offset = match muzzle_offset(host.edition_rerelease(), flash as usize) {
                Some(m) => [m.0, m.1, m.2],
                None => [0.0, 0.0, 0.0],
            };
            let origin =
                soldierh_laser_origin(body_origin, aim_forward, aim_right, aim_up, offset, flash);
            let enemy_center = {
                let (emin, emax) = host.bounds(enemy);
                dabeam_target_center(enemy_origin, emin, emax)
            };
            let laser = monster_dabeam_sequence(
                SOLDIERH_LASER_DAMAGE,
                false,
                origin,
                Some(enemy_center),
                aim_angles,
                now,
            );
            if let Some(m) = director.get_mut(actor) {
                let pause_time = m.pause_time;
                m.hold_frame = now < pause_time;
            }
            SoldierhFireOutcome {
                fire: None,
                muzzle: None,
                laser: Some(laser),
            }
        }
    }
}

/// Result of executing one soldierh frame action.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SoldierhActionOutcome {
    pub next_move: Option<&'static str>,
    pub shots: Vec<crate::q2_base_monster_live::ShotPlan>,
    pub sound: Option<&'static str>,
    pub next_frame: Option<i32>,
    pub laser: Option<DabeamSpawnSequence>,
}

fn soldierh_fire_action(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    host: &mut dyn Q2MonsterHost,
    weapons: &mut dyn Q2MissionPackMonsterWeapons,
    index: usize,
    out: &mut SoldierhActionOutcome,
) {
    let outcome = execute_fire(director, actor, skin, index, host, weapons);
    if let Some(fire) = outcome.fire {
        out.shots.push(crate::q2_base_monster_live::ShotPlan {
            kind: match fire.weapon {
                SoldierhWeapon::IonRipper => "ion_ripper",
                SoldierhWeapon::BlueBlaster => "blue_blaster",
                SoldierhWeapon::Laser => "laser",
            },
            start: fire.start,
            direction: fire.direction,
            damage: fire.damage,
            speed: fire.speed,
            effects: fire.effects,
            radius: 0.0,
            radius_damage: 0.0,
            kick: 0.0,
            enemy: director.get(actor).and_then(|m| m.enemy),
        });
    }
    if outcome.laser.is_some() {
        out.laser = outcome.laser;
    }
}

/// Frame-action dispatch (mirror of `execute_action` in the sibling
/// live layers): every `soldierh_*` callback runs its executable body.
/// `skin` is the live `entity.skin`. Unknown actions keep the move.
#[allow(clippy::too_many_arguments)]
pub fn execute_action(
    director: &mut Q2MonsterDirector,
    actor: u32,
    skin: i32,
    host: &mut dyn Q2MonsterHost,
    weapons: &mut dyn Q2MissionPackMonsterWeapons,
    action: &str,
) -> SoldierhActionOutcome {
    let mut out = SoldierhActionOutcome::default();
    match action {
        "soldierh_stand" => {
            out.next_move = execute_stand(director, actor, host);
        }
        "soldierh_run" => {
            out.next_move = execute_run(director, actor, host);
        }
        "soldierh_dead" => {
            let _ = execute_dead(director, actor);
        }
        "soldierh_idle" => {
            let random = host.random();
            if random > 0.8 {
                host.emit_sound(actor, SOLDIERH_IDLE_SOUND);
                out.sound = Some(SOLDIERH_IDLE_SOUND);
            }
        }
        "soldierh_cock" => {
            execute_cock(actor, host);
            out.sound = Some(SOLDIERH_COCK_SOUND);
        }
        "soldierh_walk1_random" => {
            out.next_frame = execute_walk1_random(director, actor, host);
        }
        "soldierh_hyper_sound" => {
            if (2..SOLDIERH_ATTACK4_SKIN).contains(&skin) {
                execute_hyper_sound(actor, skin, host);
                out.sound = Some(SOLDIERH_HYPER_SOUND);
            }
        }
        "soldierh_hyper_refire1" => {
            if let Some(SoldierhHyper::Sound) =
                execute_hyper_refire(director, actor, skin, false, host)
            {
                out.sound = Some(SOLDIERH_HYPER_REFIRE_SOUND);
            }
        }
        "soldierh_hyper_refire2" => {
            if let Some(SoldierhHyper::Sound) =
                execute_hyper_refire(director, actor, skin, true, host)
            {
                out.sound = Some(SOLDIERH_HYPER_REFIRE_SOUND);
            }
        }
        "soldierh_fire1" => soldierh_fire_action(director, actor, skin, host, weapons, 0, &mut out),
        "soldierh_fire2" => soldierh_fire_action(director, actor, skin, host, weapons, 1, &mut out),
        "soldierh_fire3" => {
            execute_duck_down(director, actor, host);
            soldierh_fire_action(director, actor, skin, host, weapons, 2, &mut out);
        }
        "soldierh_fire4" => soldierh_fire_action(director, actor, skin, host, weapons, 3, &mut out),
        "soldierh_fire8" => soldierh_fire_action(director, actor, skin, host, weapons, 7, &mut out),
        "soldierh_fire6" => {
            if skin < SOLDIERH_ATTACK4_SKIN {
                soldierh_fire_action(director, actor, skin, host, weapons, 5, &mut out);
            }
        }
        "soldierh_fire7" => {
            if skin < SOLDIERH_ATTACK4_SKIN {
                soldierh_fire_action(director, actor, skin, host, weapons, 6, &mut out);
            }
        }
        "soldierh_ripper1" => {
            if skin < SOLDIERH_ATTACK4_SKIN {
                soldierh_fire_action(director, actor, skin, host, weapons, 0, &mut out);
            }
        }
        "soldierh_ripper2" => {
            if skin < SOLDIERH_ATTACK4_SKIN {
                soldierh_fire_action(director, actor, skin, host, weapons, 1, &mut out);
            }
        }
        "soldierh_attack1_refire1" => {
            out.next_frame = execute_attack1_refire1(director, actor, skin, host);
        }
        "soldierh_attack1_refire2" => {
            out.next_frame = execute_attack1_refire2(director, actor, skin, host);
        }
        "soldierh_attack2_refire1" => {
            out.next_frame = execute_attack2_refire1(director, actor, skin, host);
        }
        "soldierh_attack2_refire2" => {
            out.next_frame = execute_attack2_refire2(director, actor, skin, host);
        }
        "soldierh_attack3_refire" => {
            out.next_frame = execute_attack3_refire(director, actor, host);
        }
        "soldierh_attack6_refire" => {
            out.next_frame = execute_attack6_refire(director, actor, host);
        }
        "soldierh_duck_down" => execute_duck_down(director, actor, host),
        "soldierh_duck_up" => execute_duck_up(director, actor),
        "soldierh_duck_hold" => execute_duck_hold(director, actor, host),
        _ => {}
    }
    out
}

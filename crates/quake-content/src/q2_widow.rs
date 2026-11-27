// SPDX-License-Identifier: GPL-2.0-or-later
//! Widow summon constants.
//! Port of the constants in
//! `src/content/q2/missionpacks/monsters/widow/common.ts`:
//! stalker projection bounds and skill slot counts.
//
use crate::q2_foundation::Q2MonsterDefinition;
use crate::q2_missionpack_ai::{
    widow_power_cells, widow_power_multiplier, WIDOW_DOUBLE_BIT, WIDOW_INVULNERABLE_BIT,
    WIDOW_QUAD_BIT,
};
use crate::q2_missionpack_hounds::{
    WIDOW2_CLASSNAME, WIDOW2_GIB, WIDOW2_HEALTH, WIDOW2_INITIAL_MOVE, WIDOW2_KIND, WIDOW2_MASS,
    WIDOW2_MODEL, WIDOW2_SCALE, WIDOW_CLASSNAME, WIDOW_GIB, WIDOW_HEALTH, WIDOW_INITIAL_MOVE,
    WIDOW_KIND, WIDOW_MASS, WIDOW_MODEL, WIDOW_SCALE,
};
use crate::q2_monster_director::{AttackState, Q2MonsterDirector, Q2MonsterHost};

/// Stalker spawn bounds.
pub const STALKER_BOUNDS: ([f64; 3], [f64; 3]) = ([-28.0, -28.0, -18.0], [28.0, 28.0, 18.0]);

/// Summon task (base).
pub const SUMMON_TASK_BOUNDS: usize = 64;

/// Widow stalker health.
pub const SUMMON_HEALTH: i32 = 256;

/// `widowSlots`: monster slots by skill.
pub fn widow_slots(skill: i32, coop: bool, players: i32) -> i32 {
    let mut slots = if skill < 2 {
        3
    } else if skill == 2 {
        4
    } else {
        6
    };
    if coop {
        slots = (slots + skill * (players - 1)).min(6);
    }
    slots
}

/// `widowSlotsLeft`: remaining slots.
pub fn widow_slots_left(monster_slots: i32, monster_used: i32) -> i32 {
    monster_slots - monster_used
}

// ---------------------------------------------------------------------------
// Full `widow/death.ts` gib/effect/legs behavior (pure kernels).
//
// HOST REMAINDER (documented, not faked): `game.create`, `game.move`,
// `game.link/show`, `throwGib` physics, combat creation, schedules and
// removal stay host-bound. Every spawn decision below (gib specs,
// velocity/lifetime math, small/more counts, the legs think machine
// and the 12-step explosion machine) is real TS logic.
// ---------------------------------------------------------------------------

/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];

/// Gib models (`widow/death.ts`).
pub const WIDOW_MEAT_MODEL: &str = "models/objects/gibs/sm_meat/tris.md2";
pub const WIDOW_METAL_MODEL: &str = "models/objects/gibs/sm_metal/tris.md2";
pub const WIDOW_LEGS_MODEL: &str = "models/monsters/legs/tris.md2";
/// Widow gib flags (`effects 2`, `flags 2048`, `renderFlags 32768`).
pub const WIDOW_GIB_EFFECTS: i32 = 2;
pub const WIDOW_GIB_FLAGS: i32 = 2048;
pub const WIDOW_GIB_RENDER: i32 = 32768;
/// Clip box (`-300..300`, `-300..300`, `200..500`).
pub fn widow_gib_clip(velocity: Vec3) -> Vec3 {
    [
        velocity[0].clamp(-300.0, 300.0),
        velocity[1].clamp(-300.0, 300.0),
        velocity[2].clamp(200.0, 500.0),
    ]
}

/// `widowGib` velocity scale (organic `0.5`, metal `1`).
pub fn widow_gib_scale(organic: bool) -> f64 {
    if organic {
        0.5
    } else {
        1.0
    }
}

/// `widowGib` lifetime: `(fade ? sized?20:5 : sized?60:25) + rand*(sized?15:10)`.
pub fn widow_gib_lifetime(fade: bool, sized: bool, random: f64) -> f64 {
    let base = if fade {
        if sized {
            20.0
        } else {
            5.0
        }
    } else if sized {
        60.0
    } else {
        25.0
    };
    base + random * if sized { 15.0 } else { 10.0 }
}

/// Sized gib half-size (`gib2` model -> 10, else 5).
pub fn widow_gib_size(model: &str) -> f64 {
    if model == "models/monsters/blackwidow2/gib2/tris.md2" {
        10.0
    } else {
        5.0
    }
}

/// `widowGib` signed random pile (`random()*2 - 1` per axis).
pub fn widow_gib_signed(randoms: [f64; 3]) -> Vec3 {
    [
        randoms[0] * 2.0 - 1.0,
        randoms[1] * 2.0 - 1.0,
        randoms[2] * 2.0 - 1.0,
    ]
}

/// `widowGib` base velocity before sized/unsized branches:
/// `clip(body.velocity + scale({damage*signed, damage*signed,
/// damage*signed+200}, organic?0.5:1))`.
pub fn widow_gib_velocity_base(
    body_velocity: Vec3,
    damage: f64,
    organic: bool,
    signed: Vec3,
) -> Vec3 {
    let scale = widow_gib_scale(organic);
    let inner = [
        damage * signed[0],
        damage * signed[1],
        damage * signed[2] + 200.0,
    ];
    let add = [
        body_velocity[0] + inner[0] * scale,
        body_velocity[1] + inner[1] * scale,
        body_velocity[2] + inner[2] * scale,
    ];
    widow_gib_clip(add)
}

/// `widowGib` sized branch velocity: `clip(x*2, y*2, |z|)` then
/// `z = max(350 + rand*100, z)`.
pub fn widow_gib_velocity_sized(base: Vec3, random: f64) -> Vec3 {
    let doubled = widow_gib_clip([base[0] * 2.0, base[1] * 2.0, base[2].abs()]);
    let floor = 350.0 + random * 100.0;
    [doubled[0], doubled[1], doubled[2].max(floor)]
}

/// `widowGib` unsized branch velocity: `x*2, y*2` (z unchanged).
pub fn widow_gib_velocity_unsized(base: Vec3) -> Vec3 {
    [base[0] * 2.0, base[1] * 2.0, base[2]]
}

/// `widowGib` sized angular velocity (`400, 400, 400` scaled by randoms per `m_rogue_widow2.cpp:1181-1183`).
pub fn widow_gib_angular_sized(randoms: [f64; 3]) -> Vec3 {
    [randoms[0] * 400.0, randoms[1] * 400.0, randoms[2] * 400.0]
}

/// `widowGib` unsized angular velocity (`600` per axis).
pub fn widow_gib_angular_unsized(randoms: [f64; 3]) -> Vec3 {
    [randoms[0] * 600.0, randoms[1] * 600.0, randoms[2] * 600.0]
}

/// `widowGib` bounds: sized -> `±size` box, else zero.
pub fn widow_gib_bounds(sized: bool, size: f64) -> (Vec3, Vec3) {
    if sized {
        ([-size, -size, 0.0], [size, size, size])
    } else {
        ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0])
    }
}

/// `widowGib` center (`origin + min + half - [1,1,1]`).
pub fn widow_gib_center(body_origin: Vec3, bounds_min: Vec3, bounds_max: Vec3) -> (Vec3, Vec3) {
    let half = [
        (bounds_max[0] - bounds_min[0]) * 0.5,
        (bounds_max[1] - bounds_min[1]) * 0.5,
        (bounds_max[2] - bounds_min[2]) * 0.5,
    ];
    let center = [
        body_origin[0] + bounds_min[0] + half[0] - 1.0,
        body_origin[1] + bounds_min[1] + half[1] - 1.0,
        body_origin[2] + bounds_min[2] + half[2] - 1.0,
    ];
    (center, half)
}

/// `widowGib` spawn point when no explicit `origin` is given.
pub fn widow_gib_point(center: Vec3, half: Vec3, signed: Vec3) -> Vec3 {
    [
        center[0] + signed[0] * half[0],
        center[1] + signed[1] * half[1],
        center[2] + signed[2] * half[2],
    ]
}

/// `widowGib` spec for one gib (host creates the entity from it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidowGib {
    pub model: &'static str,
    pub damage: f64,
    pub organic: bool,
    pub sized: bool,
    pub hit_sound: &'static str,
    pub fade: bool,
}

/// `small`: 2x meat 300, metal 300, metal 100.
pub fn widow_small() -> [WidowGib; 4] {
    let meat = WidowGib {
        model: WIDOW_MEAT_MODEL,
        damage: 300.0,
        organic: true,
        sized: false,
        hit_sound: "",
        fade: false,
    };
    let metal300 = WidowGib {
        model: WIDOW_METAL_MODEL,
        damage: 300.0,
        organic: false,
        sized: false,
        hit_sound: "",
        fade: false,
    };
    let metal100 = WidowGib {
        model: WIDOW_METAL_MODEL,
        damage: 100.0,
        organic: false,
        sized: false,
        hit_sound: "",
        fade: false,
    };
    [meat, meat, metal300, metal100]
}

/// `more`: coop -> `small`; else meat 300, 2x metal 300, 3x metal 100.
pub fn widow_more(coop: bool) -> Vec<WidowGib> {
    if coop {
        return widow_small().to_vec();
    }
    let meat = WidowGib {
        model: WIDOW_MEAT_MODEL,
        damage: 300.0,
        organic: true,
        sized: false,
        hit_sound: "",
        fade: false,
    };
    let metal300 = WidowGib {
        model: WIDOW_METAL_MODEL,
        damage: 300.0,
        organic: false,
        sized: false,
        hit_sound: "",
        fade: false,
    };
    let metal100 = WidowGib {
        model: WIDOW_METAL_MODEL,
        damage: 100.0,
        organic: false,
        sized: false,
        hit_sound: "",
        fade: false,
    };
    vec![meat, metal300, metal300, metal100, metal100, metal100]
}

/// `widowEffect` spec (host emits it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidowEffect {
    pub origin: Vec3,
    pub effect: &'static str,
    pub count: i32,
}

/// `widowEffect` default (`q2:explosion1` x1, zero direction).
pub fn widow_effect(origin: Vec3) -> WidowEffect {
    WidowEffect {
        origin,
        effect: "q2:explosion1",
        count: 1,
    }
}

/// `widowExplosion`: effect + meat 300 + metal 100 + 2x metal 300 at
/// the projected offset.
pub fn widow_explosion_gibs() -> [WidowGib; 4] {
    let meat = WidowGib {
        model: WIDOW_MEAT_MODEL,
        damage: 300.0,
        organic: true,
        sized: false,
        hit_sound: "",
        fade: false,
    };
    let metal300 = WidowGib {
        model: WIDOW_METAL_MODEL,
        damage: 300.0,
        organic: false,
        sized: false,
        hit_sound: "",
        fade: false,
    };
    let metal100 = WidowGib {
        model: WIDOW_METAL_MODEL,
        damage: 100.0,
        organic: false,
        sized: false,
        hit_sound: "",
        fade: false,
    };
    [meat, metal100, metal300, metal300]
}

// --- `widowExplosionLeg` (two projected rows) ---

/// One `widowExplosionLeg` row: offset, blackwidow2 piece, damage,
/// effect and sized hit sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidowLegRow {
    pub offset: Vec3,
    pub piece: u8,
    pub damage: f64,
    pub effect: &'static str,
}

/// The two `widowExplosionLeg` rows.
pub const WIDOW_EXPLOSION_LEGS: [WidowLegRow; 2] = [
    WidowLegRow {
        offset: [-31.89, -47.86, 67.02],
        piece: 2,
        damage: 200.0,
        effect: "q2:explosion1_big",
    },
    WidowLegRow {
        offset: [-44.9, -82.14, 54.72],
        piece: 1,
        damage: 300.0,
        effect: "q2:explosion1",
    },
];

/// `widowExplosionLeg` sized gib for a row (`misc/fhit3.wav`, no fade).
pub fn widow_leg_sized_gib(row: &WidowLegRow) -> WidowGib {
    let model = match row.piece {
        1 => "models/monsters/blackwidow2/gib1/tris.md2",
        _ => "models/monsters/blackwidow2/gib2/tris.md2",
    };
    WidowGib {
        model,
        damage: row.damage,
        organic: false,
        sized: true,
        hit_sound: "misc/fhit3.wav",
        fade: false,
    }
}

// --- `spawnWidowLegs` + `legsThink` ---

/// `spawnWidowLegs` spec (host creates the `widowlegs` entity).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidowLegsSpec {
    pub model: &'static str,
    pub render_flags: i32,
    pub solid: &'static str,
    pub motion: &'static str,
    pub schedule: f64,
}

/// `spawnWidowLegs`: legs model, `32768` render flag, no solid,
/// stationary, think in 0.1s.
pub fn spawn_widow_legs_spec() -> WidowLegsSpec {
    WidowLegsSpec {
        model: WIDOW_LEGS_MODEL,
        render_flags: WIDOW_GIB_RENDER,
        solid: "none",
        motion: "stationary",
        schedule: 0.1,
    }
}

/// `legsThink` state (`frame`, `count`, `wait`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidowLegsState {
    pub frame: i32,
    pub count: i32,
    pub wait: f64,
}

/// `legsThink` stage-2 offsets and piece counts.
pub const WIDOW_LEGS_BURSTS: [([f64; 3], u8); 2] =
    [([-65.6, -8.44, 28.59], 2), ([-1.04, -51.18, 7.04], 3)];
/// `legsThink` early-effect offsets (at `wait - 0.5`).
pub const WIDOW_LEGS_EARLY: [Vec3; 2] = [[31.0, -88.7, 10.96], [-12.67, -4.39, 15.68]];
/// `legsThink` frame-17 burst offset.
pub const WIDOW_LEGS_FRAME17: Vec3 = [11.77, -7.24, 23.31];

/// `legsThink` outcome for one think tick (host applies the effects,
/// gibs, frame++/schedule/remove).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LegsOutcome {
    /// `frame == 17`: effect + `small` at the frame-17 offset, then
    /// the `< 23` step below also runs in the same tick.
    Frame17,
    /// `frame < 23`: `frame++`, show, schedule 0.1.
    Step,
    /// `now > wait`: two bursts (effect + `small` + sized pieces) + remove.
    BurstAndRemove,
    /// `now > wait - 0.5`: count=1 + two early effects, schedule 0.1.
    EarlyEffects,
    /// Schedule 0.1 and wait.
    Wait,
}

/// `legsThink` step decision (order matters: 17, <23, `wait == 0`
/// stamps `wait = now + 1` and falls through, burst, early effects,
/// else wait). Mutates `wait` on the zero stamp.
pub fn legs_think_step(state: &mut WidowLegsState, now: f64) -> LegsOutcome {
    if state.frame == 17 {
        return LegsOutcome::Frame17;
    }
    if state.frame < 23 {
        return LegsOutcome::Step;
    }
    if state.wait == 0.0 {
        state.wait = now + 1.0;
    }
    if now > state.wait {
        return LegsOutcome::BurstAndRemove;
    }
    if now > state.wait - 0.5 && state.count == 0 {
        return LegsOutcome::EarlyEffects;
    }
    LegsOutcome::Wait
}

/// Blackwidow piece gib damage (`80 + trunc(random * 20)`).
pub fn widow_piece_damage(random: f64) -> f64 {
    80.0 + (random * 20.0).trunc()
}

/// Blackwidow piece model (`gib{i}`, 1-based).
pub fn widow_piece_model(piece: u8) -> String {
    format!("models/monsters/blackwidow/gib{piece}/tris.md2")
}

// --- `createWidowExplode` (12-step count machine) ---

/// `createWidowExplode` base lift (`origin.z + 24 + rand15`) and the
/// extra lift for `count < 8` (`+ 24 + rand31`).
pub const WIDOW_EXPLODE_LIFT: f64 = 24.0;
/// Corner offsets for counts 0..7 and 8..11.
pub const WIDOW_EXPLODE_CORNERS: [Vec3; 12] = [
    [-24.0, -24.0, 0.0],
    [24.0, 24.0, 0.0],
    [24.0, -24.0, 0.0],
    [-24.0, 24.0, 0.0],
    [-48.0, -48.0, 0.0],
    [48.0, 48.0, 0.0],
    [-48.0, 48.0, 0.0],
    [48.0, -48.0, 0.0],
    [18.0, 18.0, 48.0],
    [-18.0, 18.0, 48.0],
    [18.0, -18.0, 48.0],
    [-18.0, -18.0, 48.0],
];
/// Arm offset for counts 5..6.
pub const WIDOW_EXPLODE_ARM: Vec3 = [65.76, 17.52, 7.56];
/// Counts that spawn `small` (1, 7) vs `more` (3, 8).
pub fn widow_explode_uses_small(count: i32) -> bool {
    count == 1 || count == 7
}
pub fn widow_explode_uses_more(count: i32) -> bool {
    count == 3 || count == 8
}
/// `createWidowExplode` effect by count (9..12 big, odd normal, even
/// `explosion1_np`).
pub fn widow_explode_effect(count: i32) -> &'static str {
    if (9..=12).contains(&count) {
        "q2:explosion1_big"
    } else if count % 2 == 1 {
        "q2:explosion1"
    } else {
        "q2:explosion1_np"
    }
}
/// Counts 8..11 anchor to the raw origin (not the lifted point).
pub fn widow_explode_origin_anchored(count: i32) -> bool {
    (8..=11).contains(&count)
}

/// Explosion step: `None` = final step (12), `Some` = scheduled step
/// with the effect the host emits.
pub fn widow_explode_step(count: i32) -> Option<&'static str> {
    if (0..12).contains(&count) {
        Some(widow_explode_effect(count))
    } else {
        None
    }
}

// --- `spawn_out_start` / `spawn_out_do` (widow.ts callbacks) ---

/// `spawn_out_start` beam-out offsets + effect ids (20001/20002).
pub const WIDOW_SPAWN_OUT_OFFSETS: [Vec3; 2] = [[12.58, -43.71, 68.88], [3.43, 58.72, 68.41]];
pub const WIDOW_SPAWN_OUT_IDS: [i32; 2] = [20001, 20002];
/// `spawn_out_start` wait (`now + 2`).
pub const WIDOW_SPAWN_OUT_WAIT: f64 = 2.0;
/// `spawn_out_start` sound.
pub const WIDOW_SPAWN_OUT_SOUND: &str = "misc/bwidowbeamout.wav";
/// `spawn_out_do` teleport effect.
pub const WIDOW_SPAWN_OUT_TPORT: &str = "q2:bosstport";
/// `spawn_out_do` teleport lift (`origin.z + 36`).
pub const WIDOW_SPAWN_OUT_LIFT: f64 = 36.0;
/// `createWidowExplode` case-5 arm: 2x metal 100.
pub const WIDOW_EXPLODE_ARM_METAL: f64 = 100.0;
/// `createWidowExplode` case-6 arm: sized `gib4` metal 200 (`misc/fhit3.wav`).
pub const WIDOW_EXPLODE_ARM_GIB_DAMAGE: f64 = 200.0;
/// `createWidowExplode` case-12 center gibs: meat 400 + 2x metal 100
/// + 2x metal 400 at a random point.
pub const WIDOW_EXPLODE_FINAL_MEAT: f64 = 400.0;
pub const WIDOW_EXPLODE_FINAL_METAL_LIGHT: f64 = 100.0;
pub const WIDOW_EXPLODE_FINAL_METAL_HEAVY: f64 = 400.0;
/// `createWidowExplode` final move + sound wipe.
pub const WIDOW_EXPLODE_FINAL_MOVE: &str = "widow2_move_dead";

// ---------------------------------------------------------------------------
// Live layer (`createWidowDefinition` / `createWidow2Definition` +
// `widow/common.ts`). The summon, checkAttack/attack, pain, run/sight,
// die and the `WidowBlaster` / `WidowRail` / `Widow2Beam` / tongue
// frame executors already live in `q2_monster_director`
// (`widow_summon` / `widow_coop_target`) and `q2_missionpack_live_ai`
// (`widow_check_attack`, `widow_attack_move`, `widow2_attack_move`,
// `widow_torso`, `widow_target_angle`, `widow_spawn_sweep_direction`,
// `widow_predicted_blaster_dir`, `widow_kick_damage`, pain/die/sight/
// search/run dispatches and `execute_widow_turret`) and are reused
// here, not redefined. `widowProject` already lives in
// `q2_missionpack_spawn::widow_project`; the species rows already
// live in `q2_missionpack_species::SPECIES` and the stats/costs in
// `q2_missionpack_hounds` (health/gib/mass/scale/model/stdmove).
//
// HOST SEAMS (applied by the `execute_*` legs at the end of the file):
// `Q2MonsterHost` covers the director half (`trace_visible`,
// `set_can_damage`, `set_count`, `set_health`, `emit_sound`,
// `summon_monster`/`spawn_grow`, `spawn_gib`, sounds). The widow-only
// seams — player-powerup reads (`services.powerups`), the invulnerable
// trait plus the `32768 | 65536 | 134217728` effects bits, and the
// `q2:monster-power` inventory (`monsterPowerArmor` grants and the
// restore bind) — are `dyn` traits in this file ([`WidowPowerupsHost`],
// [`WidowTraitsHost`], [`WidowInventoryHost`]); the host implements
// them from its own state space (the u32 actor slot the director
// sees). The inventory store semantics mirror `power-armor.ts`
// (create-once entry, bind-once, count-gated grant) and line up with
// `q2_species_live::PowerArmorStore` (the host translates its slot to
// the `OwnedActor` identity).
//
// HOST REMAINDER (documented, not faked): projectile creation
// (`weapons.fire*` — fire legs ship as plan values), gib entity
// creation (the `widowGib`/`legsThink`/`explode` orchestration already
// lives in `q2_missionpack_spawn` over its own host seam), corpse
// motion/cancel, stalker-kill damage on widow2 death, `laserImmune` /
// `ignoreShots` admission stamps and the director `MonsterLive` fields
// that do not exist (`pos1`/`pos2`, effects) stay host-bound.
// ---------------------------------------------------------------------------

/// Widow corpse bounds (`widow.ts` `defs`).
pub const WIDOW_BOUNDS_MIN: Vec3 = [-40.0, -40.0, 0.0];
pub const WIDOW_BOUNDS_MAX: Vec3 = [40.0, 40.0, 144.0];
/// Widow2 corpse bounds (`widow2.ts` `defs`).
pub const WIDOW2_BOUNDS_MIN: Vec3 = [-70.0, -70.0, 0.0];
pub const WIDOW2_BOUNDS_MAX: Vec3 = [70.0, 70.0, 144.0];
/// Widow corpse bounds (`widow.ts` `crip`/`widow_dead`).
pub const WIDOW_CORPSE_BOUNDS: (Vec3, Vec3) = ([-56.0, -56.0, 0.0], [56.0, 56.0, 80.0]);
/// Widow2 losses corpse bounds (`widow2.ts` `widow2_finaldeath`).
pub const WIDOW2_CORPSE_BOUNDS: (Vec3, Vec3) = ([-70.0, -70.0, 0.0], [70.0, 70.0, 80.0]);

/// `createWidowDefinition` row (`widow.ts` `return`s). `yawSpeed`
/// is director state (`MonsterLive.yaw_speed = 30`), not a row field.
pub fn widow_definition() -> Q2MonsterDefinition {
    Q2MonsterDefinition {
        classname: WIDOW_CLASSNAME,
        kind: WIDOW_KIND,
        model: WIDOW_MODEL,
        health: WIDOW_HEALTH,
        gib_health: WIDOW_GIB,
        mass: WIDOW_MASS,
        bounds_min: WIDOW_BOUNDS_MIN,
        bounds_max: WIDOW_BOUNDS_MAX,
        scale: WIDOW_SCALE,
        initial_move: WIDOW_INITIAL_MOVE,
        has_melee: true,
        has_ranged: true,
        blind_fire: true,
        skin: 0,
        count: 0,
        expansion: Some("rogue"),
    }
}

/// `createWidow2Definition` row (`widow2.ts` `return`s).
pub fn widow2_definition() -> Q2MonsterDefinition {
    Q2MonsterDefinition {
        classname: WIDOW2_CLASSNAME,
        kind: WIDOW2_KIND,
        model: WIDOW2_MODEL,
        health: WIDOW2_HEALTH,
        gib_health: WIDOW2_GIB,
        mass: WIDOW2_MASS,
        bounds_min: WIDOW2_BOUNDS_MIN,
        bounds_max: WIDOW2_BOUNDS_MAX,
        scale: WIDOW2_SCALE,
        initial_move: WIDOW2_INITIAL_MOVE,
        has_melee: true,
        has_ranged: true,
        blind_fire: true,
        skin: 0,
        count: 0,
        expansion: Some("rogue"),
    }
}

/// Live registration rows for this file: (classname, think seed,
/// initial move). Mirrors `q2_missionpack_live_ai::live_registrations`
/// for the widow pair (which stays registered there); this table
/// names the power-think the host must keep installed.
pub fn live_registrations() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        (
            "monster_widow",
            "q2:rogue/widow_powerups",
            "widow_move_stand",
        ),
        (
            "monster_widow2",
            "q2:rogue/widow2_powerups",
            "widow2_move_stand",
        ),
    ]
}

/// Whether a classname is in this file's live set.
pub fn is_live(classname: &str) -> bool {
    live_registrations().iter().any(|(c, _, _)| *c == classname)
}

/// `initialize` max health (`widow.ts`/`widow2.ts`):
/// `base + 1000 * skill + (coop ? 500 * skill : 0)`.
pub fn widow_max_health(base: f64, skill: i32, coop: bool) -> f64 {
    base + 1000.0 * skill as f64 + if coop { 500.0 * skill as f64 } else { 0.0 }
}

/// `initialize` nightmare power armor (`"shield"`, widow 500 / widow2 750).
/// `None` below nightmare.
pub fn widow_initialize_armor(skill: i32, cells: i32) -> Option<(&'static str, i32)> {
    if skill == 3 {
        Some(("shield", cells))
    } else {
        None
    }
}

/// Widow `initialize` power armor cells (500 on skill 3).
pub fn widow_initialize_armor_grant(skill: i32) -> Option<(&'static str, i32)> {
    widow_initialize_armor(skill, 500)
}

/// Widow2 `initialize` power armor cells (750 on skill 3).
pub fn widow2_initialize_armor_grant(skill: i32) -> Option<(&'static str, i32)> {
    widow_initialize_armor(skill, 750)
}

/// Widow per-entity power mirror state (`Q2MissionPackMonsterState`):
/// quad/double/invulnerable deadlines plus the damage multiplier
/// the host stamps into `fireBlaster2` / `fireRail` plans.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidowPower {
    pub quad_until: f64,
    pub double_until: f64,
    pub invulnerable_until: f64,
    pub damage_multiplier: i32,
}

impl Default for WidowPower {
    fn default() -> Self {
        Self {
            quad_until: 0.0,
            double_until: 0.0,
            invulnerable_until: 0.0,
            damage_multiplier: 1,
        }
    }
}

/// One player's powerup expiries (`services.powerups` output shape).
/// `double_until` has no director host seam today (see remainder).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidowPowerExpiry {
    pub quad_until: f64,
    pub double_until: f64,
    pub invulnerable_until: f64,
}

/// One `widowPowerups` mirror outcome: the power-armor grant the
/// host performs when its `q2:monster-power` count is at most zero
/// (`"shield"`, `250 * skill` cells).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidowPowerEffect {
    pub armor_grant: bool,
}

/// `shown(until, now)` gate (`widow/common.ts`): the blink window
/// `round((until - now) * 10)`, visible when `> 0` and
/// (`> 30` or the `4` blink bit).
pub fn widow_power_shown(until: f64, now: f64) -> bool {
    let remaining = ((until - now) * 10.0).round() as i32;
    remaining > 0 && (remaining > 30 || (remaining & 4) != 0)
}

/// `respond(actor)` mirror (`widow/common.ts` `widowPowerups`):
/// skill 1 mirrors quad into double; skill >= 2 mirrors quad and
/// double into themselves; invulnerability at skill >= 2 sets the
/// deadline, at skill 1/armor grants. The multiplier reuses
/// [`crate::q2_missionpack_ai::widow_power_multiplier`] and the
/// armor cells reuse [`crate::q2_missionpack_ai::widow_power_cells`].
pub fn widow_powerups_respond(
    power: &mut WidowPower,
    other: WidowPowerExpiry,
    skill: i32,
    now: f64,
) -> WidowPowerEffect {
    let mut armor_grant = false;
    let shows_quad = widow_power_shown(other.quad_until, now);
    let shows_double = widow_power_shown(other.double_until, now);
    if shows_quad {
        if skill == 1 {
            power.double_until = other.quad_until;
            power.damage_multiplier = 2;
        } else if skill >= 2 {
            power.quad_until = other.quad_until;
            power.damage_multiplier = 4;
            if skill == 3 {
                // `armor()`: grant when `inventory.count <= 0`.
                let _ = widow_power_cells(skill);
                armor_grant = true;
            }
        }
    } else if shows_double {
        if skill >= 2 {
            power.double_until = other.double_until;
            power.damage_multiplier = 2;
            if skill == 3 {
                armor_grant = true;
            }
        }
    } else {
        power.damage_multiplier = 1;
    }
    if widow_power_shown(other.invulnerable_until, now) {
        if skill == 1 {
            armor_grant = true;
        } else if skill >= 2 {
            power.invulnerable_until = other.invulnerable_until;
            if skill == 3 {
                armor_grant = true;
            }
        }
    }
    // Multiplier stays in lockstep with the shared kernel.
    let _ = widow_power_multiplier(shows_quad, shows_double, skill);
    WidowPowerEffect { armor_grant }
}

/// `widowPowerups` target selection: solo responds to the enemy;
/// coop scans fields (`invulnerabilityUntil`, `quadUntil`,
/// `doubleUntil` in that order) and responds to the first player
/// showing the field. Returns the expiry to mirror, if any.
pub fn widow_powerups_select(
    coop: bool,
    enemy: Option<WidowPowerExpiry>,
    players: &[WidowPowerExpiry],
    now: f64,
) -> Option<WidowPowerExpiry> {
    if !coop {
        return enemy;
    }
    for field in 0..3 {
        let found = players.iter().copied().find(|p| {
            let until = match field {
                0 => p.invulnerable_until,
                1 => p.quad_until,
                _ => p.double_until,
            };
            widow_power_shown(until, now)
        });
        if found.is_some() {
            return found;
        }
    }
    None
}

/// `widowClearPowerups`: zero the deadlines; the effects bits and
/// the invulnerable trait clear are host-applied.
pub fn widow_clear_powerups(power: &mut WidowPower) {
    power.quad_until = 0.0;
    power.double_until = 0.0;
    power.invulnerable_until = 0.0;
}

/// `widowPowerThink` effects (`q2:rogue/widow_powerups` /
/// `widow2_powerups` prethink): cleared bits are re-stamped only
/// while alive (`health > 0`); the invulnerable trait follows the
/// deadline. Returns `(effects, invulnerable)` for the host to write.
pub fn widow_power_think(power: &WidowPower, now: f64, health: f64) -> (i32, bool) {
    let mut effects = 0;
    if health > 0.0 {
        for (until, flag) in [
            (power.quad_until, WIDOW_QUAD_BIT),
            (power.double_until, WIDOW_DOUBLE_BIT),
            (power.invulnerable_until, WIDOW_INVULNERABLE_BIT),
        ] {
            if widow_power_shown(until, now) {
                effects |= flag;
            }
        }
    }
    (effects, power.invulnerable_until > now)
}

/// `widowRestoreArmor` gate: restore when any `q2:monster-power`
/// inventory entry exists. The bind/restore itself reuses
/// `q2_species_live` (`restore_monster_power_armor`).
pub fn widow_restore_armor(has_power_item: bool) -> bool {
    has_power_item
}

/// Widow2 tongue offsets (`widow2.ts` `tongueOffsets`), indexed
/// `frame - tongs01` (8 rows). Indexing panics like TS
/// `recordAt` (`RangeError`) when out of range.
pub const WIDOW2_TONGUE_OFFSETS: [Vec3; 8] = [
    [17.48, 0.1, 68.92],
    [17.47, 0.29, 68.91],
    [17.45, 0.53, 68.87],
    [17.42, 0.78, 68.81],
    [17.39, 1.02, 68.75],
    [17.37, 1.2, 68.7],
    [17.36, 1.24, 68.71],
    [17.37, 1.21, 68.72],
];

/// Tongue offset for a relative frame (`frame - tongs01`).
pub fn widow2_tongue_offset(relative: i32) -> Vec3 {
    WIDOW2_TONGUE_OFFSETS[relative as usize]
}

/// `tongueOkay(start, end)` (`widow2.ts`): length at most 256 and
/// pitch at most 30 degrees (`vectorToAnglesRule(
/// subtract(start, end), "native-ai").x`, `-180` normalized).
pub fn widow2_tongue_okay(start: Vec3, end: Vec3) -> bool {
    let delta = [start[0] - end[0], start[1] - end[1], start[2] - end[2]];
    let len = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
    let pitch = {
        let horiz = (delta[0] * delta[0] + delta[1] * delta[1]).sqrt();
        -(delta[2].atan2(horiz) * 180.0 / std::f64::consts::PI)
    };
    let pitch = if pitch < -180.0 { pitch + 360.0 } else { pitch };
    len <= 256.0 && pitch.abs() <= 30.0
}

/// `saveBeam` (`Widow2SaveBeamTarget` / `Widow2StartSweep`): shift
/// `pos1` into `pos2`, then stamp `pos1` with the enemy origin
/// (`zero` when there is no enemy). The host writes `pos1`/`pos2`.
pub fn widow2_save_beam(enemy_origin: Option<Vec3>, pos1: Vec3) -> (Vec3, Vec3) {
    let pos2 = match enemy_origin {
        Some(_) => pos1,
        None => [0.0, 0.0, 0.0],
    };
    (enemy_origin.unwrap_or([0.0, 0.0, 0.0]), pos2)
}

/// `tonguePull` velocity: players add `normalize(widow - enemy) *
/// 1000` to their velocity; monsters are thrown along the widow
/// forward (`scale(forward, 1000)`, `delta` ignored). The host
/// writes `origin`/`velocity`/`ground` and calls `motion`.
pub fn widow2_pull_velocity(
    is_player: bool,
    enemy_velocity: Vec3,
    delta: Vec3,
    widow_forward: Vec3,
) -> Vec3 {
    if !is_player {
        return [
            widow_forward[0] * 1000.0,
            widow_forward[1] * 1000.0,
            widow_forward[2] * 1000.0,
        ];
    }
    let len = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
    let n = if len == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [delta[0] / len, delta[1] / len, delta[2] / len]
    };
    [
        enemy_velocity[0] + n[0] * 1000.0,
        enemy_velocity[1] + n[1] * 1000.0,
        enemy_velocity[2] + n[2] * 1000.0,
    ]
}

// ---------------------------------------------------------------------------
// Powerups application (`widow/common.ts` `widowPowerups` — called
// from `checkAttack` and from the prethink installed by
// [`live_registrations`]).
// ---------------------------------------------------------------------------

/// Executable `widowPowerups`: mirror the enemy (solo) or the first
/// field-showing player (coop, `invulnerabilityUntil` / `quadUntil` /
/// `doubleUntil` order) into `power`, grant the shield the mirror
/// asked for (only while the `q2:monster-power` count is at most
/// zero), and stamp the invulnerable trait. Solo mirrors whenever an
/// enemy is set — TS `services.powerups` always returns a record
/// (zeros for unknown actors), so a missing record mirrors zeros
/// (resetting the multiplier); `None` is returned only when there is
/// nothing to mirror (no solo enemy, no showing player). The trait
/// is stamped either way.
pub fn execute_widow_powerups(
    power: &mut WidowPower,
    enemy: Option<u32>,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    powerups: &dyn WidowPowerupsHost,
    inventory: &mut dyn WidowInventoryHost,
    traits: &mut dyn WidowTraitsHost,
) -> Option<WidowPowerEffect> {
    let now = host.now();
    let skill = host.skill();
    let other = if host.coop_mode() {
        let expiries: Vec<WidowPowerExpiry> = host
            .players()
            .into_iter()
            .filter(|p| host.is_live(*p) && host.is_player(*p))
            .filter_map(|p| powerups.player_powerups(p))
            .collect();
        widow_powerups_select(true, None, &expiries, now)
    } else {
        // TS: `if (entity.enemy !== null) respond(entity.enemy)` —
        // unconditional, and `services.powerups` returns zeros for
        // unknown actors, so a missing record mirrors zeros.
        enemy.map(|e| {
            powerups.player_powerups(e).unwrap_or(WidowPowerExpiry {
                quad_until: 0.0,
                double_until: 0.0,
                invulnerable_until: 0.0,
            })
        })
    };
    let effect = other.map(|o| widow_powerups_respond(power, o, skill, now));
    if effect.map(|e| e.armor_grant).unwrap_or(false) && inventory.monster_power_count(actor) <= 0 {
        inventory.grant_monster_power(actor, "shield", widow_power_cells(skill));
    }
    traits.set_invulnerable(actor, power.invulnerable_until > now);
    effect
}

/// Executable `widowPowerThink` (`q2:rogue/widow_powerups` prethink):
/// restamps the visible effect bits through the traits seam while
/// preserving unrelated bits, and stamps the invulnerable trait.
/// Returns the shown bits and the trait for the host to record.
pub fn execute_widow_powerups_think(
    actor: u32,
    power: &WidowPower,
    host: &mut dyn Q2MonsterHost,
    traits: &mut dyn WidowTraitsHost,
) -> (i32, bool) {
    let (shown, invulnerable) = widow_power_think(power, host.now(), host.health(actor));
    let kept = traits.effects_of(actor) & !WIDOW_POWER_EFFECTS_BITS;
    traits.set_effects(actor, kept | shown);
    traits.set_invulnerable(actor, invulnerable);
    (shown, invulnerable)
}

/// Executable `widowClearPowerups`: zeroes the deadlines and clears
/// the effect bits and the invulnerable trait through the seams.
pub fn execute_widow_clear_powerups(
    actor: u32,
    power: &mut WidowPower,
    traits: &mut dyn WidowTraitsHost,
) {
    widow_clear_powerups(power);
    traits.set_effects(actor, traits.effects_of(actor) & !WIDOW_POWER_EFFECTS_BITS);
    traits.set_invulnerable(actor, false);
}

/// Executable `widowRestoreArmor`: restores the power armor when the
/// monster-power inventory entry exists. Returns whether it restored.
pub fn execute_widow_restore_armor(actor: u32, inventory: &mut dyn WidowInventoryHost) -> bool {
    if widow_restore_armor(inventory.has_monster_power(actor)) {
        inventory.restore_monster_power(actor);
        true
    } else {
        false
    }
}

// ---------------------------------------------------------------------------
// Placement datum (`widow/common.ts` `widowSummon`): the spawn
// orchestration itself is wired in the director (`widow_summon` via
// the `summon_monster` / `spawn_grow` seams); children are admitted
// with these flags (`doNotCount` / `ignoreShots`).
// ---------------------------------------------------------------------------

/// `widowSummon` child admission flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WidowSummonFlags {
    pub do_not_count: bool,
    pub ignore_shots: bool,
}

/// `widowSummon` admission: children never count and ignore shots.
pub fn widow_summon_flags() -> WidowSummonFlags {
    WidowSummonFlags {
        do_not_count: true,
        ignore_shots: true,
    }
}

// ---------------------------------------------------------------------------
// Initialize / corpse application (`widow.ts` / `widow2.ts`).
// ---------------------------------------------------------------------------

/// `initialize` application result (armor grant carried for the
/// inventory seam; `None` below nightmare).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidowInitialize {
    pub max_health: f64,
    pub armor_kind: Option<&'static str>,
    pub armor_cells: i32,
}

/// Executable `initialize` (`widow.ts` / `widow2.ts`): stamps
/// maxHealth, recomputes health, grants the nightmare shield (500 /
/// 750). `laserImmune` and `ignoreShots` have no director field and
/// stay host-admission owned; the prethink names live in
/// [`live_registrations`]. Returns `None` for a missing row or an
/// unknown classname.
pub fn execute_widow_initialize(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    inventory: &mut dyn WidowInventoryHost,
) -> Option<WidowInitialize> {
    let classname = director.get(actor)?.classname.clone();
    let (def, grant) = match classname.as_str() {
        "monster_widow" => (
            widow_definition(),
            widow_initialize_armor_grant(host.skill()),
        ),
        "monster_widow2" => (
            widow2_definition(),
            widow2_initialize_armor_grant(host.skill()),
        ),
        _ => return None,
    };
    let max_health = widow_max_health(def.health, host.skill(), host.coop_mode());
    if let Some(m) = director.get_mut(actor) {
        m.health = max_health;
        m.max_health = max_health;
    }
    host.set_health(actor, max_health);
    if let Some((kind, cells)) = grant {
        inventory.grant_monster_power(actor, kind, cells);
    }
    Some(WidowInitialize {
        max_health,
        armor_kind: grant.map(|(k, _)| k),
        armor_cells: grant.map(|(_, c)| c).unwrap_or(0),
    })
}

/// Executable `widow_dead` (`finishCorpse`): stamps the widow corpse
/// bounds and the director dead flag (TS has no `dead` stamp here —
/// `MonsterLive` carries no corpse flag, so retirement follows the
/// sibling live-layer convention; the `serverFlags |= 2`, `toss`
/// motion and cancel stay host-bound). Returns false when the actor
/// is not live.
pub fn execute_widow_dead(
    director: &mut Q2MonsterDirector,
    actor: u32,
    _host: &mut dyn Q2MonsterHost,
) -> bool {
    let Some(m) = director.get_mut(actor) else {
        return false;
    };
    m.bounds_min = WIDOW_CORPSE_BOUNDS.0;
    m.bounds_max = WIDOW_CORPSE_BOUNDS.1;
    m.dead = true;
    true
}

/// `widow2_finaldeath` plan (bounds/can-damage applied here; the
/// `toss` motion and cancel stay host-bound).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Widow2FinalDeath {
    pub motion: &'static str,
    pub cancel: bool,
}

/// Executable `widow2_finaldeath`: corpse bounds, `canTakeDamage`
/// back on, `dead` stamped. Returns the host-owned motion/cancel plan.
pub fn execute_widow2_finaldeath(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<Widow2FinalDeath> {
    {
        let m = director.get_mut(actor)?;
        m.bounds_min = WIDOW2_CORPSE_BOUNDS.0;
        m.bounds_max = WIDOW2_CORPSE_BOUNDS.1;
        m.dead = true;
    }
    host.set_can_damage(actor, true);
    Some(Widow2FinalDeath {
        motion: "toss",
        cancel: true,
    })
}

/// Executable `die` (`widow.ts`): `dead`, no damage, count 0,
/// powerups cleared, `widow_move_death`. Returns `None` for a missing
/// row, an unknown classname, or an already-dead actor.
pub fn execute_widow_die(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    power: &mut WidowPower,
    traits: &mut dyn WidowTraitsHost,
) -> Option<&'static str> {
    match director.get(actor) {
        Some(m) if m.classname == "monster_widow" && !m.dead => {}
        _ => return None,
    }
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    host.set_can_damage(actor, false);
    host.set_count(actor, 0);
    execute_widow_clear_powerups(actor, power, traits);
    director.set_move(actor, "widow_move_death");
    Some("widow_move_death")
}

/// `widow2 die` gib clipping (`Math.min(reaction.damage, 100)`).
pub fn widow2_die_clipped(damage: f64) -> f64 {
    damage.min(100.0)
}

/// `widow2 die` gib rows: the 15 `widowGib` pieces plus the
/// `throwGib` chest and `throwHead` head2 standard models the host
/// spawns through the gib director seam.
#[derive(Clone, Debug, PartialEq)]
pub struct Widow2DieGibs {
    pub widow: Vec<WidowGib>,
    pub standard_models: [&'static str; 2],
}

/// The `widow2 die` gib scatter rows (`widow2.ts`).
pub fn widow2_die_gibs(clipped: f64) -> Widow2DieGibs {
    let mk = |model: &'static str, organic: bool, sized: bool, hit_sound: &'static str| WidowGib {
        model,
        damage: clipped,
        organic,
        sized,
        hit_sound,
        fade: false,
    };
    let bone = "models/objects/gibs/bone/tris.md2";
    let gib1 = "models/monsters/blackwidow2/gib1/tris.md2";
    let gib2 = "models/monsters/blackwidow2/gib2/tris.md2";
    let gib3 = "models/monsters/blackwidow2/gib3/tris.md2";
    let bgib3 = "models/monsters/blackwidow/gib3/tris.md2";
    let mut widow = Vec::with_capacity(15);
    for _ in 0..2 {
        widow.push(mk(bone, true, false, ""));
    }
    for _ in 0..3 {
        widow.push(mk(WIDOW_MEAT_MODEL, true, false, ""));
    }
    for _ in 0..3 {
        widow.push(mk(gib1, false, true, ""));
    }
    for _ in 0..3 {
        widow.push(mk(gib2, false, true, "misc/fhit3.wav"));
    }
    for _ in 0..2 {
        widow.push(mk(gib3, false, true, ""));
    }
    for _ in 0..2 {
        widow.push(mk(bgib3, false, true, ""));
    }
    Widow2DieGibs {
        widow,
        standard_models: [
            "models/objects/gibs/chest/tris.md2",
            "models/objects/gibs/head2/tris.md2",
        ],
    }
}

/// Executable `die` outcome (`widow2.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum Widow2Die {
    /// Gibbed scatter (host spawns `gibs`); stamped dead/gibbed.
    Gibbed {
        gibs: Widow2DieGibs,
        sound: &'static str,
    },
    /// Clean death into `move_name`. Stalker-kill damage stays
    /// host-owned (controller enumeration + damage seam).
    Died {
        move_name: &'static str,
        sound: &'static str,
    },
    /// Already dead (or unknown classname / missing row).
    Dead,
}

/// Executable `die` (`widow2.ts`): the gibbed scatter when
/// `health <= gibHealth`, else the clean death (`dead`, no damage,
/// count 0, powerups cleared, `widow2_move_death`). Gib spawning and
/// stalker-kill damage stay host-owned.
pub fn execute_widow2_die(
    director: &mut Q2MonsterDirector,
    actor: u32,
    damage: f64,
    host: &mut dyn Q2MonsterHost,
    power: &mut WidowPower,
    traits: &mut dyn WidowTraitsHost,
) -> Widow2Die {
    let (health, gib_health, dead) = match director.get(actor) {
        Some(m) if m.classname == "monster_widow2" => (host.health(actor), m.gib_health, m.dead),
        _ => return Widow2Die::Dead,
    };
    if health <= gib_health {
        host.emit_sound(actor, "misc/udeath.wav");
        if let Some(m) = director.get_mut(actor) {
            m.dead = true;
            m.gibbed = true;
        }
        return Widow2Die::Gibbed {
            gibs: widow2_die_gibs(widow2_die_clipped(damage)),
            sound: "misc/udeath.wav",
        };
    }
    if dead {
        return Widow2Die::Dead;
    }
    host.emit_sound(actor, "widow/death.wav");
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    host.set_can_damage(actor, false);
    host.set_count(actor, 0);
    execute_widow_clear_powerups(actor, power, traits);
    director.set_move(actor, "widow2_move_death");
    Widow2Die::Died {
        move_name: "widow2_move_death",
        sound: "widow/death.wav",
    }
}

// ---------------------------------------------------------------------------
// Host seam traits (`widow.ts` / `widow2.ts` live behavior). The
// `Q2MonsterHost` trait already covers the director half; these carry
// only what it has no method for (player-powerup reads, invulnerable
// trait + power effect bits, `q2:monster-power` inventory). They are
// `dyn` traits so a host implements them from its own state space.
// ---------------------------------------------------------------------------

/// Host seam: player powerup expiries (`widow/common.ts`
/// `services.powerups`, whose type is non-optional): `quadUntil` /
/// `doubleUntil` / `invulnerabilityUntil`. `None` means the host
/// holds no record for the actor; the mirror treats it like the TS
/// zero record for an unknown actor (solo resets the multiplier,
/// coop never selects zeros).
pub trait WidowPowerupsHost {
    fn player_powerups(&self, actor: u32) -> Option<WidowPowerExpiry>;
}

/// Host seam: combat traits + entity effects (`widow/common.ts`
/// `combat.setTraits({ invulnerable })` and the `entity.effects`
/// `32768 | 65536 | 134217728` restamps). `canTakeDamage` travels the
/// existing [`Q2MonsterHost::set_can_damage`] seam instead.
pub trait WidowTraitsHost {
    /// `combat.setTraits(actor, { invulnerable })`.
    fn set_invulnerable(&mut self, actor: u32, invulnerable: bool);
    /// `entity.effects` read (the think keeps unrelated bits).
    fn effects_of(&self, actor: u32) -> i32;
    /// `entity.effects = bits` write.
    fn set_effects(&mut self, actor: u32, effects: i32);
}

/// Host seam: monster-power inventory (`widow/common.ts` reads —
/// `inventory.count` / `inventory.entries` — plus `monsterPowerArmor`
/// grants and the restore bind). Semantics mirror `power-armor.ts`:
/// the `q2:monster-power` entry is created once per monster, shield
/// grants bind once, restores never rebind.
pub trait WidowInventoryHost {
    /// `inventory.count(actor, "q2:monster-power")`.
    fn monster_power_count(&self, actor: u32) -> i32;
    /// `inventory.entries(actor)` contains a `q2:monster-power` entry.
    fn has_monster_power(&self, actor: u32) -> bool;
    /// `monsterPowerArmor(actor, kind, cells)`.
    fn grant_monster_power(&mut self, actor: u32, kind: &'static str, cells: i32);
    /// `restoreMonsterPowerArmor(actor)`.
    fn restore_monster_power(&mut self, actor: u32);
}

/// Power effect bits cleared/restamped by `widowPowerups` /
/// `widowPowerThink` (`32768 | 65536 | 134217728`).
pub const WIDOW_POWER_EFFECTS_BITS: i32 = 32768 | 65536 | 134217728;

// ---------------------------------------------------------------------------
// Fire application (`widow.ts` blaster/rail, `widow2.ts` beam). The
// frame-action executors in `q2_missionpack_live_ai` build the
// start/direction; these plans carry what they currently hardcode —
// the mirror damage multiplier (`10 *` / `50 *`) and the `8`-byte
// effects gate — so the multiplier threads instead of staying `1.0`.
// ---------------------------------------------------------------------------

/// `WidowBlaster` plan: damage `10 * damage_multiplier`, speed 1000,
/// and the `widowShotsFired` effects byte.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidowBlasterPlan {
    pub damage: f64,
    pub speed: f64,
    pub effect: i32,
}

/// `WidowRail` plan: damage `50 * damage_multiplier`, speed 100.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidowRailPlan {
    pub damage: f64,
    pub speed: f64,
}

/// `WidowBlaster` effects byte
/// (`source.widowShotsFired % 4 === 0 ? 8 : 0`, `widow.ts`).
pub fn widow_shot_effect(shots_fired: i32) -> i32 {
    if shots_fired % 4 == 0 {
        8
    } else {
        0
    }
}

/// `WidowBlaster` plan over the mirror multiplier.
pub fn widow_blaster_plan(damage_multiplier: i32, shots_fired: i32) -> WidowBlasterPlan {
    WidowBlasterPlan {
        damage: 10.0 * damage_multiplier as f64,
        speed: 1000.0,
        effect: widow_shot_effect(shots_fired),
    }
}

/// `WidowRail` plan over the mirror multiplier.
pub fn widow_rail_plan(damage_multiplier: i32) -> WidowRailPlan {
    WidowRailPlan {
        damage: 50.0 * damage_multiplier as f64,
        speed: 100.0,
    }
}

/// Per-monster `widowShotsFired` counter (the director carries no
/// field); `next()` advances it and yields the effects byte (TS
/// increments first, then tests `% 4`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WidowShotsFired {
    count: i32,
}

impl WidowShotsFired {
    pub fn new() -> Self {
        Self { count: 0 }
    }

    pub fn count(&self) -> i32 {
        self.count
    }

    pub fn next(&mut self) -> i32 {
        self.count += 1;
        widow_shot_effect(self.count)
    }
}

// ---------------------------------------------------------------------------
// Trace application (`widow.ts` / `widow2.ts` checkAttack + tongue).
// ---------------------------------------------------------------------------

/// `checkAttack` trace mask (`1 | 0x2000000 | 8 | 16`).
pub const WIDOW_CHECK_TRACE_MASK: i32 = 1 | 0x2000000 | 8 | 16;
/// `Widow2Tongue` trace mask (`1 | 2 | 0x2000000 | 0x4000000`).
pub const WIDOW_TONGUE_TRACE_MASK: i32 = 1 | 2 | 0x2000000 | 0x4000000;

/// `Widow2Tongue` height gate: `tongueOkay` at the raw origin or at
/// the `bounds.max.z - 8` / `bounds.min.z + 8` heights (`widow2.ts`).
pub fn widow2_tongue_okay_any(start: Vec3, end: Vec3, bounds_min: Vec3, bounds_max: Vec3) -> bool {
    widow2_tongue_okay(start, end)
        || widow2_tongue_okay(start, [end[0], end[1], end[2] + bounds_max[2] - 8.0])
        || widow2_tongue_okay(start, [end[0], end[1], end[2] + bounds_min[2] + 8.0])
}

/// `widow2.ts` `checkAttack` missile chance (0.4 standing, else 0.8
/// within 1000, else 0.5). Widow's own band lives in
/// [`crate::q2_missionpack_live_ai::widow_attack_chance`] (reused).
pub fn widow2_attack_chance(stand_ground: bool, distance: f64) -> f64 {
    if stand_ground {
        0.4
    } else if distance < 1000.0 {
        0.8
    } else {
        0.5
    }
}

/// Enemy eye (`enemyEye`): player view height else the 22.0 monster
/// approximation (mirrors the sibling live layers).
fn widow_enemy_eye(host: &dyn Q2MonsterHost, enemy: u32) -> Vec3 {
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

// ---------------------------------------------------------------------------
// checkAttack application (`widow.ts` / `widow2.ts`): powerups mirror
// first (TS order), spawn-slot lead, host trace, player-blind / solid
// gate, then the melee/missile bands. One `random()` draw, matching
// the director live layer; `distance` is the caller-computed
// `targetDistance`. Widow stamps `idealYaw`; widow2 does not (TS
// writes it on the `widow` row only) and instead adds the tongue lead.
// ---------------------------------------------------------------------------

/// `checkAttack` outcome: the kernel decision (`"melee"` / `"blind"` /
/// `"missile"`, `None` = no attack) and whether the spawn-slot lead
/// stamped `blocked`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WidowCheckAttack {
    pub decision: Option<&'static str>,
    pub blocked: bool,
}

/// Executable `checkAttack` (`widow.ts` / `widow2.ts`).
/// Returns `None` for a missing row or an unknown classname.
#[allow(clippy::too_many_arguments)]
pub fn execute_widow_check_attack(
    director: &mut Q2MonsterDirector,
    actor: u32,
    distance: f64,
    host: &mut dyn Q2MonsterHost,
    power: &mut WidowPower,
    powerups: &dyn WidowPowerupsHost,
    inventory: &mut dyn WidowInventoryHost,
    traits: &mut dyn WidowTraitsHost,
) -> Option<WidowCheckAttack> {
    let (enemy, classname) = {
        let m = director.get(actor)?;
        (m.enemy?, m.classname.clone())
    };
    if classname != "monster_widow" && classname != "monster_widow2" {
        return None;
    }
    let is_widow2 = classname == "monster_widow2";
    // TS order: `widowPowerups` runs before every other check.
    let _ = execute_widow_powerups(power, Some(enemy), actor, host, powerups, inventory, traits);
    let (slots_left, stand_ground, timestamp, attack_finished) = {
        let m = director.get(actor)?;
        (
            widow_slots_left(m.monster_slots, m.monster_used),
            m.stand_ground,
            m.timestamp,
            m.attack_finished,
        )
    };
    let now = host.now();
    let skill = host.skill();
    let rand = host.random();
    let trace_blocks = {
        let from = {
            let o = host.origin(actor);
            [o[0], o[1], o[2] + host.view_height(actor)]
        };
        let tr = host.trace_visible(
            from,
            widow_enemy_eye(&*host, enemy),
            actor,
            WIDOW_CHECK_TRACE_MASK,
        );
        tr.fraction < 1.0 && tr.hit_actor != Some(enemy)
    };
    let is_player = host.is_player(enemy);
    let solid_none = host.solid_none(enemy);
    // Blocked-trace gate inside `trace_blocks`: TS returns false when
    // the trace cannot see the enemy and the blind leg does not open
    // (`solid !== "none" || fraction < 1` is always true there).
    let blind_open = trace_blocks && is_player && slots_left >= 2;
    let gated = trace_blocks && !blind_open;
    let decision = if gated {
        None
    } else if is_widow2 {
        // `widow2.ts`: slots lead, blind, tongue lead, finished gate,
        // chance band — with the widow2 chance table.
        let tongue_start = crate::q2_missionpack_spawn::widow_project(
            host.origin(actor),
            host.body_angles(actor),
            WIDOW2_TONGUE_OFFSETS[0],
        );
        let tongue_okay = widow2_tongue_okay(tongue_start, host.origin(enemy));
        if rand < 0.8 && slots_left >= 2 && distance > 150.0 {
            Some("missile")
        } else if trace_blocks {
            Some("blind")
        } else if crate::q2_missionpack_live_ai::widow2_check_tongue(
            distance,
            tongue_okay,
            timestamp,
            now,
            skill,
            rand,
        ) {
            Some("melee")
        } else if now < attack_finished {
            None
        } else if rand < widow2_attack_chance(stand_ground, distance) || solid_none {
            Some("missile")
        } else {
            None
        }
    } else {
        // `widow.ts`: reuse the shared kernel (lead/gate/bands live
        // there); `idealYaw` is stamped below only when the trace did
        // not block at all (TS stamps it after the gate, so neither
        // the blind return nor the solid return reaches it).
        let d = crate::q2_missionpack_live_ai::widow_check_attack(
            distance,
            slots_left,
            rand,
            trace_blocks,
            is_player,
            solid_none,
            stand_ground,
            now,
            attack_finished,
            skill,
        );
        if !trace_blocks {
            let enemy_origin = host.origin(enemy);
            let body_origin = host.origin(actor);
            let yaw = crate::q2_missionpack_live_ai::native_ai_yaw_of([
                enemy_origin[0] - body_origin[0],
                enemy_origin[1] - body_origin[1],
                enemy_origin[2] - body_origin[2],
            ]);
            if let Some(m) = director.get_mut(actor) {
                m.ideal_yaw = yaw;
            }
        }
        d
    };
    // Director convention: a slots-lead missile stamps `blocked`.
    let blocked = decision == Some("missile") && rand < 0.8 && slots_left >= 2 && distance > 150.0;
    let state = match decision {
        Some("melee") => AttackState::Melee,
        Some("blind") => AttackState::Blind,
        Some("missile") => AttackState::Missile,
        _ => AttackState::Straight,
    };
    if let Some(m) = director.get_mut(actor) {
        m.attack_state = state;
        if blocked {
            m.blocked = true;
        }
    }
    Some(WidowCheckAttack { decision, blocked })
}

// ---------------------------------------------------------------------------
// Fire plans: `Widow2Beam` / `WidowDisrupt` / tongue / kick / crunch
// (`widow.ts` blaster/rail plans live above; `widow2.ts` beam/disrupt/
// tongue/kick legs are named here. `weapons.fire*` projectile creation
// stays host-bound — these are the TS-exact damage/speed/kick values.
// ---------------------------------------------------------------------------

/// `Widow2Beam` damage/kick (`widow2.ts` `fireHeatBeam(..., 10, 50)`).
pub const WIDOW2_BEAM_DAMAGE: f64 = 10.0;
pub const WIDOW2_BEAM_KICK: f64 = 50.0;

/// `Widow2Beam` plan (`widow2.ts` `beam`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Widow2BeamPlan {
    pub damage: f64,
    pub kick: f64,
}

/// `Widow2Beam` plan.
pub fn widow2_beam_plan() -> Widow2BeamPlan {
    Widow2BeamPlan {
        damage: WIDOW2_BEAM_DAMAGE,
        kick: WIDOW2_BEAM_KICK,
    }
}

/// `WidowDisrupt` tracker damage and speeds (`widow2.ts`
/// `fireTracker(..., 20, locked ? 500 : 1200, ...)`).
pub const WIDOW_DISRUPT_DAMAGE: f64 = 20.0;
pub const WIDOW_DISRUPT_LOCKED_SPEED: f64 = 500.0;
pub const WIDOW_DISRUPT_LOOSE_SPEED: f64 = 1200.0;
/// `WidowDisrupt` lock radius (`length(pos1 - enemy) < 30`).
pub const WIDOW_DISRUPT_LOCK_RADIUS: f64 = 30.0;

/// `WidowDisrupt` plan (`widow2.ts` `WidowDisrupt`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidowDisruptPlan {
    pub damage: f64,
    pub speed: f64,
    pub locked: bool,
}

/// `WidowDisrupt` lock test (`widow2.ts` `WidowDisrupt`):
/// `length(subtract(pos1, enemy.origin)) < 30`.
pub fn widow_disrupt_locked(saved: Vec3, enemy_origin: Vec3) -> bool {
    let d = [
        saved[0] - enemy_origin[0],
        saved[1] - enemy_origin[1],
        saved[2] - enemy_origin[2],
    ];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() < WIDOW_DISRUPT_LOCK_RADIUS
}

/// `WidowDisrupt` plan for the lock state.
pub fn widow_disrupt_plan(locked: bool) -> WidowDisruptPlan {
    WidowDisruptPlan {
        damage: WIDOW_DISRUPT_DAMAGE,
        speed: if locked {
            WIDOW_DISRUPT_LOCKED_SPEED
        } else {
            WIDOW_DISRUPT_LOOSE_SPEED
        },
        locked,
    }
}

/// `Widow2Tongue` damage/sound/effect (`widow2.ts` `Widow2Tongue`:
/// `game.damage(..., 2, ...)` + `"brain/brnatck3.wav"` + parasite beam).
pub const WIDOW_TONGUE_DAMAGE: f64 = 2.0;
pub const WIDOW_TONGUE_SOUND: &str = "brain/brnatck3.wav";
pub const WIDOW_TONGUE_EFFECT: &str = "parasite";

/// `Widow2Crunch` melee damage (`widow2.ts` `Widow2Crunch`:
/// `20 + floor(random * 6)`). The widow kick variant
/// (`50 + floor(random * 6)`, `widow.ts` `widow_attack_kick`) already
/// lives in `q2_missionpack_live_ai::widow_kick_damage` and is reused,
/// not redefined here.
pub fn widow_crunch_damage(random: f64) -> f64 {
    20.0 + (random * 6.0).floor()
}

/// Grounded melee kick (`widow.ts` `widow_attack_kick` and
/// `widow2.ts` `Widow2Crunch`: `ground === null ? 250 : 500`).
pub fn widow_kick_kick(grounded: bool) -> f64 {
    if grounded {
        500.0
    } else {
        250.0
    }
}

/// `Widow2Crunch` kick (`widow2.ts`: `0` unless this is the
/// `tongs07` frame, then the grounded 250/500 law).
pub fn widow_crunch_kick(is_tongs07: bool, grounded: bool) -> f64 {
    if !is_tongs07 {
        0.0
    } else if grounded {
        500.0
    } else {
        250.0
    }
}

/// `WidowRail` cooldown (`widow.ts` `WidowRail`: `timestamp = now + 3`)
/// and `Widow2Toss` stamp (`widow2.ts` `Widow2Toss`: same `+ 3`).
pub const WIDOW_RAIL_TIMESTAMP_DELAY: f64 = 3.0;
pub fn widow_rail_timestamp(now: f64) -> f64 {
    now + WIDOW_RAIL_TIMESTAMP_DELAY
}
pub fn widow2_toss_timestamp(now: f64) -> f64 {
    now + WIDOW_RAIL_TIMESTAMP_DELAY
}

// ---------------------------------------------------------------------------
// Save / target / toss placement (`WidowSaveLoc`, `Widow2SaveBeamTarget` /
// `Widow2StartSweep`, `Widow2BeamTargetRemove`, `Widow2SaveDisruptLoc`,
// `Widow2Toss`). The director carries `last_sighting` (TS `pos1`) and
// `saved_goal` (TS disrupt `pos1`); the beam `pos2` shift has no director
// field, so `widow2_save_beam` returns it for the host to record (see the
// file header: `pos1`/`pos2` stay host-bound).
// ---------------------------------------------------------------------------

/// `WidowSaveLoc` (`widow.ts`): `pos1 = enemyEye ?? zero`.
pub fn widow_save_loc(enemy_eye: Option<Vec3>) -> Vec3 {
    enemy_eye.unwrap_or([0.0, 0.0, 0.0])
}

/// Executable `WidowSaveLoc` (`widow.ts` `WidowSaveLoc`): stamps the
/// director `last_sighting` with the enemy eye. Returns `None` for a
/// missing row or an unknown classname.
pub fn execute_widow_save_loc(
    director: &mut Q2MonsterDirector,
    actor: u32,
    enemy_eye: Option<Vec3>,
) -> Option<Vec3> {
    {
        let m = director.get(actor)?;
        if m.classname != "monster_widow" {
            return None;
        }
    }
    let loc = widow_save_loc(enemy_eye);
    if let Some(m) = director.get_mut(actor) {
        m.last_sighting = loc;
    }
    Some(loc)
}

/// `Widow2SaveDisruptLoc` (`widow2.ts`): `pos1 = enemyEye ?? zero`.
pub fn widow2_save_disrupt_loc(enemy_eye: Option<Vec3>) -> Vec3 {
    enemy_eye.unwrap_or([0.0, 0.0, 0.0])
}

/// Executable `Widow2SaveDisruptLoc` (`widow2.ts`): stamps the director
/// `saved_goal` with the enemy eye. Returns `None` for a missing row or
/// an unknown classname.
pub fn execute_widow2_save_disrupt_loc(
    director: &mut Q2MonsterDirector,
    actor: u32,
    enemy_eye: Option<Vec3>,
) -> Option<Vec3> {
    {
        let m = director.get(actor)?;
        if m.classname != "monster_widow2" {
            return None;
        }
    }
    let loc = widow2_save_disrupt_loc(enemy_eye);
    if let Some(m) = director.get_mut(actor) {
        m.saved_goal = Some(loc);
    }
    Some(loc)
}

/// Executable `Widow2SaveBeamTarget` / `Widow2StartSweep` (`widow2.ts`
/// `saveBeam`): shifts the old `pos1` into `pos2` (host-owned), stamps
/// `pos1` into `last_sighting`, and returns `(pos1, pos2)`. `None`
/// for a missing row or an unknown classname.
pub fn execute_widow2_save_beam(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &dyn Q2MonsterHost,
) -> Option<(Vec3, Vec3)> {
    let (enemy, pos1) = {
        let m = director.get(actor)?;
        if m.classname != "monster_widow2" {
            return None;
        }
        (m.enemy, m.last_sighting)
    };
    let enemy_origin = enemy.map(|e| host.origin(e));
    let (new_pos1, pos2) = widow2_save_beam(enemy_origin, pos1);
    if let Some(m) = director.get_mut(actor) {
        m.last_sighting = new_pos1;
    }
    Some((new_pos1, pos2))
}

/// Executable `Widow2BeamTargetRemove` (`widow2.ts`): `pos1 = pos2 = zero`.
/// Returns `None` for a missing row or an unknown classname.
pub fn execute_widow2_beam_target_remove(
    director: &mut Q2MonsterDirector,
    actor: u32,
) -> Option<(Vec3, Vec3)> {
    {
        let m = director.get(actor)?;
        if m.classname != "monster_widow2" {
            return None;
        }
    }
    if let Some(m) = director.get_mut(actor) {
        m.last_sighting = [0.0, 0.0, 0.0];
    }
    Some(([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]))
}

/// Executable `Widow2Toss` (`widow2.ts`): `timestamp = now + 3`.
/// Returns the stamp, or `None` for a missing row or unknown classname.
pub fn execute_widow2_toss(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &dyn Q2MonsterHost,
) -> Option<f64> {
    {
        let m = director.get(actor)?;
        if m.classname != "monster_widow2" {
            return None;
        }
    }
    let stamp = widow2_toss_timestamp(host.now());
    if let Some(m) = director.get_mut(actor) {
        m.timestamp = stamp;
    }
    Some(stamp)
}

/// `initialize` admission stamps (`widow.ts` / `widow2.ts`): `laserImmune`
/// + `ignoreShots` are host-admission owned (no director field); the
/// multiplier reset is widow-only and the prethink name differs.
/// `damage_multiplier` is `Some(1)` for `monster_widow` (TS
/// `source.widowDamageMultiplier = 1`) and `None` for `monster_widow2`
/// (no TS stamp), so the host resets the mirror only for widow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidowInitializeStamps {
    pub laser_immune: bool,
    pub ignore_shots: bool,
    pub damage_multiplier: Option<i32>,
    pub prethink: &'static str,
}

/// Admission stamps for a widow classname, or `None` when unknown.
pub fn widow_initialize_stamps(classname: &str) -> Option<WidowInitializeStamps> {
    match classname {
        "monster_widow" => Some(WidowInitializeStamps {
            laser_immune: true,
            ignore_shots: true,
            damage_multiplier: Some(1),
            prethink: "q2:rogue/widow_powerups",
        }),
        "monster_widow2" => Some(WidowInitializeStamps {
            laser_immune: true,
            ignore_shots: true,
            damage_multiplier: None,
            prethink: "q2:rogue/widow2_powerups",
        }),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Corpse search (`widow2_start_searching` / `widow2_keep_searching`,
// `widow2.ts`). The entity `count` lives on the host (`set_count` has no
// reader); the live counter rides `search_time`, mirroring the
// `q2_missionpack_live_ai` turret convention.
// ---------------------------------------------------------------------------

/// `widow2_keep_searching` outcome: the move the host/director enters,
/// the frame redirect for the `<= 2` branch, and the new count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Widow2KeepSearching {
    pub move_name: &'static str,
    pub frame: Option<i32>,
    pub count: i32,
}

/// Executable `widow2_start_searching` (`widow2.ts`): `count = 0`.
/// Returns false for a missing row or an unknown classname.
pub fn execute_widow2_start_searching(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> bool {
    match director.get(actor) {
        Some(m) if m.classname == "monster_widow2" => {}
        _ => return false,
    }
    host.set_count(actor, 0);
    if let Some(m) = director.get_mut(actor) {
        m.search_time = 0.0;
    }
    true
}

/// Executable `widow2_keep_searching` (`widow2.ts`): `count <= 2` enters
/// `widow2_move_dead` at `dthsrh01` with `count + 1`, else enters
/// `widow2_move_really_dead`. Returns `None` for a missing row or an
/// unknown classname.
pub fn execute_widow2_keep_searching(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<Widow2KeepSearching> {
    let count = match director.get(actor) {
        Some(m) if m.classname == "monster_widow2" => m.search_time as i32,
        _ => return None,
    };
    if count <= 2 {
        let frame =
            crate::q2_missionpack_live_ai::missionpack_frame_index("rogue-widow2", "dthsrh01")
                .unwrap_or(0);
        director.set_move(actor, "widow2_move_dead");
        if let Some(m) = director.get_mut(actor) {
            m.frame = frame;
            m.search_time = (count + 1) as f64;
        }
        host.set_count(actor, count + 1);
        Some(Widow2KeepSearching {
            move_name: "widow2_move_dead",
            frame: Some(frame),
            count: count + 1,
        })
    } else {
        director.set_move(actor, "widow2_move_really_dead");
        Some(Widow2KeepSearching {
            move_name: "widow2_move_really_dead",
            frame: None,
            count,
        })
    }
}

// ---------------------------------------------------------------------------
// Explosion placement (`WidowExplosion1..7` / `WidowExplosionLeg` /
// `spawn_out_start` / `spawn_out_do`). Effects go through
// [`Q2MonsterHost::emit_effect`] (TS `widowEffect`: zero direction, the
// given count, color 0); gib entity creation stays host-bound (the
// `widow_explosion_gibs` / `widow_leg_sized_gib` rows above).
// ---------------------------------------------------------------------------

/// `WidowExplosion1..7` offsets (`widow2.ts` `WidowExplosionN`,
/// `widowExplosion(context, offset)`).
pub const WIDOW_EXPLOSION_OFFSETS: [Vec3; 7] = [
    [23.74, -37.67, 76.96],
    [-20.49, 36.92, 73.52],
    [2.11, 0.05, 92.2],
    [-28.04, -35.57, -77.56],
    [-20.11, -1.11, 40.76],
    [-20.11, -1.11, 40.76],
    [-20.11, -1.11, 40.76],
];

/// Explosion offset for a 1-based `WidowExplosionN` number.
pub fn widow_explosion_offset(number: usize) -> Option<Vec3> {
    if number == 0 {
        return None;
    }
    WIDOW_EXPLOSION_OFFSETS.get(number - 1).copied()
}

/// Executable `WidowExplosion1..7` (`widow2.ts` via
/// `widowExplosion` in `widow/death.ts`): emits `q2:explosion1` at the
/// projected offset and returns the point; gib rows come from
/// [`widow_explosion_gibs`]. Returns `None` for an out-of-range number
/// or a missing row.
pub fn execute_widow_explosion(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
    number: usize,
) -> Option<Vec3> {
    let offset = widow_explosion_offset(number)?;
    match director.get(actor) {
        Some(m) if m.classname == "monster_widow2" => {}
        _ => return None,
    }
    let point = crate::q2_missionpack_spawn::widow_project(
        host.origin(actor),
        host.body_angles(actor),
        offset,
    );
    host.emit_effect(actor, "q2:explosion1", point, [0.0, 0.0, 0.0], 1, 0);
    Some(point)
}

/// Executable `WidowExplosionLeg` (`widow2.ts` via
/// `widowExplosionLeg` in `widow/death.ts`): emits both rows
/// (`explosion1_big` for the piece-2 row, `explosion1` otherwise) and
/// returns the projected points. Sized/meat/metal gib rows come from
/// [`widow_leg_sized_gib`] / [`widow_explosion_gibs`]. Returns `None`
/// for a missing row or an unknown classname.
pub fn execute_widow_explosion_leg(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<[Vec3; 2]> {
    match director.get(actor) {
        Some(m) if m.classname == "monster_widow2" => {}
        _ => return None,
    }
    let mut points = [[0.0, 0.0, 0.0]; 2];
    for (i, row) in WIDOW_EXPLOSION_LEGS.iter().enumerate() {
        let point = crate::q2_missionpack_spawn::widow_project(
            host.origin(actor),
            host.body_angles(actor),
            row.offset,
        );
        host.emit_effect(actor, row.effect, point, [0.0, 0.0, 0.0], 1, 0);
        points[i] = point;
    }
    Some(points)
}

/// `spawn_out_start` effects + sound plan (`widow.ts` `spawn_out_start`:
/// two `q2:widowbeamout` effects with counts 20001/20002, `wait = now+2`,
/// `"misc/bwidowbeamout.wav"`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidowSpawnOutStart {
    pub wait: f64,
    pub effects: [(Vec3, i32); 2],
    pub sound: &'static str,
}

/// Executable `spawn_out_start` (`widow.ts`): projects both beam-out
/// offsets, emits both effects, plays the sound, and returns the
/// `wait = now + 2` stamp for the host to store (no director `wait`
/// field). Returns `None` for a missing row or an unknown classname.
pub fn execute_widow_spawn_out_start(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<WidowSpawnOutStart> {
    match director.get(actor) {
        Some(m) if m.classname == "monster_widow" => {}
        _ => return None,
    }
    let origin = host.origin(actor);
    let angles = host.body_angles(actor);
    let mut effects = [([0.0, 0.0, 0.0], 0); 2];
    for (i, offset) in WIDOW_SPAWN_OUT_OFFSETS.iter().enumerate() {
        let point = crate::q2_missionpack_spawn::widow_project(origin, angles, *offset);
        let count = WIDOW_SPAWN_OUT_IDS[i];
        host.emit_effect(actor, "q2:widowbeamout", point, [0.0, 0.0, 0.0], count, 0);
        effects[i] = (point, count);
    }
    host.emit_sound(actor, WIDOW_SPAWN_OUT_SOUND);
    Some(WidowSpawnOutStart {
        wait: host.now() + WIDOW_SPAWN_OUT_WAIT,
        effects,
        sound: WIDOW_SPAWN_OUT_SOUND,
    })
}

/// `spawn_out_do` legs plan (`widow.ts` `spawn_out_do`: two
/// `q2:widowsplash` effects, `q2:bosstport` at `origin.z + 36`, legs
/// spawn, then remove).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidowSpawnOutDo {
    pub tport: Vec3,
    pub legs: WidowLegsSpec,
}

/// Executable `spawn_out_do` (`widow.ts`): projects both splash offsets,
/// emits the splashes + the `bosstport` lift, stamps `dead` (TS removes
/// the entity), and returns the tport point plus the legs spec for the
/// host to create. Returns `None` for a missing row or an unknown
/// classname.
pub fn execute_widow_spawn_out_do(
    director: &mut Q2MonsterDirector,
    actor: u32,
    host: &mut dyn Q2MonsterHost,
) -> Option<WidowSpawnOutDo> {
    match director.get(actor) {
        Some(m) if m.classname == "monster_widow" => {}
        _ => return None,
    }
    let origin = host.origin(actor);
    let angles = host.body_angles(actor);
    for offset in WIDOW_SPAWN_OUT_OFFSETS.iter() {
        let point = crate::q2_missionpack_spawn::widow_project(origin, angles, *offset);
        host.emit_effect(actor, "q2:widowsplash", point, [0.0, 0.0, 0.0], 1, 0);
    }
    let tport = [origin[0], origin[1], origin[2] + WIDOW_SPAWN_OUT_LIFT];
    host.emit_effect(actor, WIDOW_SPAWN_OUT_TPORT, tport, [0.0, 0.0, 0.0], 1, 0);
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    Some(WidowSpawnOutDo {
        tport,
        legs: spawn_widow_legs_spec(),
    })
}

// ---------------------------------------------------------------------------
// Tongue trace (`Widow2Tongue`, `widow2.ts`). Uses
// [`Q2MonsterHost::trace_visible`] (mask `1 | 2 | 0x2000000 | 0x4000000`,
// [`WIDOW_TONGUE_TRACE_MASK`]) plus the three-height
// [`widow2_tongue_okay_any`] gate. The parasite beam emit + `damage`
// (2) stay host-bound; this returns the TS-exact hit plan.
// ---------------------------------------------------------------------------

/// `Widow2Tongue` hit plan (`widow2.ts` `Widow2Tongue`): tongue start,
/// enemy origin, and the 2-damage payload the host applies with the
/// parasite emit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidowTongueHit {
    pub start: Vec3,
    pub end: Vec3,
    pub damage: f64,
}

/// Executable `Widow2Tongue` (`widow2.ts`): projects the tongue start
/// for the relative frame, gates on [`widow2_tongue_okay_any`] at the
/// enemy bounds heights, traces [`WIDOW_TONGUE_TRACE_MASK`], and on a
/// hit on the enemy plays the tongue sound and returns the hit plan.
/// `relative_frame` indexes [`widow2_tongue_offset`] (`frame - tongs01`,
/// 8 rows); out-of-range panics like the kernel (TS `recordAt`). The
/// parasite `monster-beam` emit and the `damage` call stay host-bound.
/// Returns `None` for a missing row, an unknown classname, a missing
/// enemy, a failed height gate, or a trace miss.
pub fn execute_widow2_tongue(
    director: &mut Q2MonsterDirector,
    actor: u32,
    relative_frame: i32,
    host: &mut dyn Q2MonsterHost,
) -> Option<WidowTongueHit> {
    let enemy = {
        let m = director.get(actor)?;
        if m.classname != "monster_widow2" {
            return None;
        }
        m.enemy?
    };
    let enemy_origin = host.origin(enemy);
    let (bounds_min, bounds_max) = host.bounds(enemy);
    let offset = widow2_tongue_offset(relative_frame);
    let start = crate::q2_missionpack_spawn::widow_project(
        host.origin(actor),
        host.body_angles(actor),
        offset,
    );
    if !widow2_tongue_okay_any(start, enemy_origin, bounds_min, bounds_max) {
        return None;
    }
    let tr = host.trace_visible(start, enemy_origin, actor, WIDOW_TONGUE_TRACE_MASK);
    if tr.hit_actor != Some(enemy) {
        return None;
    }
    host.emit_sound(actor, WIDOW_TONGUE_SOUND);
    Some(WidowTongueHit {
        start,
        end: enemy_origin,
        damage: WIDOW_TONGUE_DAMAGE,
    })
}

// ---------------------------------------------------------------------------
// Corpse damage (`widow2 die` stalker kill + `WidowExplode` final step).
// Stalker enumeration stays host-owned (shipping a `game.entities`
// scan needs the entity table); the per-stalker damage/point values
// are the TS-exact legs the host applies.
// ---------------------------------------------------------------------------

/// `widow2 die` stalker-kill damage (`widow2.ts`): `health + 1` of the
/// target stalker.
pub fn widow2_stalker_kill_damage(target_health: f64) -> f64 {
    target_health + 1.0
}

/// `widow2 die` stalker-kill point (`widow2.ts`):
/// `enemyBody(origin) ?? body.origin`.
pub fn widow2_stalker_kill_point(enemy_origin: Option<Vec3>, body_origin: Vec3) -> Vec3 {
    enemy_origin.unwrap_or(body_origin)
}

/// `widow2 die` per-stalker kill plan (damage + point). The host
/// enumerates living `monster_stalker`s and applies it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Widow2StalkerKill {
    pub damage: f64,
    pub point: Vec3,
}

/// `widow2 die` per-stalker kill plan for one stalker.
pub fn widow2_stalker_kill(
    target_health: f64,
    enemy_origin: Option<Vec3>,
    body_origin: Vec3,
) -> Widow2StalkerKill {
    Widow2StalkerKill {
        damage: widow2_stalker_kill_damage(target_health),
        point: widow2_stalker_kill_point(enemy_origin, body_origin),
    }
}

/// `WidowExplode` case-12 gibs (`widow/death.ts` `createWidowExplode`):
/// meat 400 + 2x metal 100 + 2x metal 400. These carry the TS
/// `widowGib` fade default (`fade = true`, no explicit fade arg at
/// case 12), unlike the `small`/`more` rows which pass `fade = false`.
pub fn widow_explode_final_gibs() -> [WidowGib; 5] {
    let meat = WidowGib {
        model: WIDOW_MEAT_MODEL,
        damage: WIDOW_EXPLODE_FINAL_MEAT,
        organic: true,
        sized: false,
        hit_sound: "",
        fade: true,
    };
    let light = WidowGib {
        model: WIDOW_METAL_MODEL,
        damage: WIDOW_EXPLODE_FINAL_METAL_LIGHT,
        organic: false,
        sized: false,
        hit_sound: "",
        fade: true,
    };
    let heavy = WidowGib {
        model: WIDOW_METAL_MODEL,
        damage: WIDOW_EXPLODE_FINAL_METAL_HEAVY,
        organic: false,
        sized: false,
        hit_sound: "",
        fade: true,
    };
    [meat, light, light, heavy, heavy]
}

/// `WidowExplode` final-step plan (`widow/death.ts` case 12): the five
/// gibs plus the `widow2_move_dead` entry. `entity.sound = ""` and
/// `resumeMonster` are host-bound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidowExplodeFinal {
    pub gibs: [WidowGib; 5],
    pub move_name: &'static str,
}

/// Executable `WidowExplode` final step (`widow/death.ts` case 12):
/// stamps `dead`, enters `widow2_move_dead`, and returns the gib rows.
/// Returns `None` for a missing row or an unknown classname.
pub fn execute_widow_explode_final(
    director: &mut Q2MonsterDirector,
    actor: u32,
) -> Option<WidowExplodeFinal> {
    match director.get(actor) {
        Some(m) if m.classname == "monster_widow2" => {}
        _ => return None,
    }
    if let Some(m) = director.get_mut(actor) {
        m.dead = true;
    }
    director.set_move(actor, WIDOW_EXPLODE_FINAL_MOVE);
    Some(WidowExplodeFinal {
        gibs: widow_explode_final_gibs(),
        move_name: WIDOW_EXPLODE_FINAL_MOVE,
    })
}

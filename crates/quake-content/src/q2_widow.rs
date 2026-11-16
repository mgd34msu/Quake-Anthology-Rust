// SPDX-License-Identifier: GPL-2.0-or-later
//! Widow summon constants.
//! Port of the constants in
//! `src/content/q2/missionpacks/monsters/widow/common.ts`:
//! stalker projection bounds and skill slot counts.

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
    if organic { 0.5 } else { 1.0 }
}

/// `widowGib` lifetime: `(fade ? sized?20:5 : sized?60:25) + rand*(sized?15:10)`.
pub fn widow_gib_lifetime(fade: bool, sized: bool, random: f64) -> f64 {
    let base = if fade {
        if sized { 20.0 } else { 5.0 }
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
pub fn widow_gib_velocity_base(body_velocity: Vec3, damage: f64, organic: bool, signed: Vec3) -> Vec3 {
    let scale = widow_gib_scale(organic);
    let inner = [
        damage * signed[0],
        damage * signed[1],
        damage * signed[2] + 200.0,
    ];
    let add = [body_velocity[0] + inner[0] * scale, body_velocity[1] + inner[1] * scale, body_velocity[2] + inner[2] * scale];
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

/// `widowGib` sized angular velocity (`400, 400, 200` scaled by randoms).
pub fn widow_gib_angular_sized(randoms: [f64; 3]) -> Vec3 {
    [randoms[0] * 400.0, randoms[1] * 400.0, randoms[2] * 200.0]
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
    [center[0] + signed[0] * half[0], center[1] + signed[1] * half[1], center[2] + signed[2] * half[2]]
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
pub const WIDOW_LEGS_BURSTS: [([f64; 3], u8); 2] = [
    ([-65.6, -8.44, 28.59], 2),
    ([-1.04, -51.18, 7.04], 3),
];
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widow_slot_counts() {
        assert_eq!(widow_slots(1, false, 1), 3);
        assert_eq!(widow_slots(2, false, 1), 4);
        assert_eq!(widow_slots(3, false, 1), 6);
        assert_eq!(widow_slots(1, true, 3), 5);
        assert_eq!(widow_slots(2, true, 5), 6);
        assert_eq!(widow_slots_left(6, 2), 4);
        assert_eq!(STALKER_BOUNDS.0, [-28.0, -28.0, -18.0]);
        assert_eq!(SUMMON_HEALTH, 256);
    }
}

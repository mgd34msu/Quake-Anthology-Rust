// SPDX-License-Identifier: GPL-2.0-or-later
//! Rogue flyer constants and live `flyer.ts` orchestration.
//! Port of the constants, the `createRogueFlyerDefinitions`
//! definition rows, and the kamikaze attack/detonation drivers
//! in `src/content/q2/missionpacks/monsters/flyer.ts`.

use crate::q2_foundation::Q2MonsterDefinition;

/// Rogue flyer bounds.
pub const FLYER_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 16.0]);

/// Kamikaze mass cutoff.
pub const KAMIKAZE_MASS: f64 = 50.0;

/// Kamikaze trigger distance.
pub const KAMIKAZE_DISTANCE: f64 = 90.0;

/// Kamikaze damage.
pub const KAMIKAZE_DAMAGE: i32 = 50;

/// Move selection by mass.
pub fn flyer_run_move(mass: f64, stand_ground: bool) -> &'static str {
    if mass > KAMIKAZE_MASS {
        "flyer_move_kamikaze"
    } else if stand_ground {
        "flyer_move_stand"
    } else {
        "flyer_move_run"
    }
}

/// Kamikaze check.
pub fn kamikaze_detonates(distance: f64) -> bool {
    distance < KAMIKAZE_DISTANCE
}

// ---------------------------------------------------------------------------
// Full `flyer.ts` run/stand/melee/blocked/kamikaze behavior.
// HOST REMAINDER (documented, not faked): carrier slot bookkeeping,
// damage/explosion emissions and actor removal stay host-bound.
// ---------------------------------------------------------------------------

/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];

/// Kamikaze classname / kind / mass.
pub const KAMIKAZE_CLASSNAME: &str = "monster_kamikaze";
pub const KAMIKAZE_KIND: &str = "kamikaze";
/// Kamikaze mass.
pub const KAMIKAZE_MASS_EXACT: f64 = 100.0;
/// Kamikaze initialize effects bit (`effects |= 16`).
pub const KAMIKAZE_EFFECTS: i32 = 16;
/// Kamikaze explosion sound.
pub const KAMIKAZE_SOUND: &str = "flyer/flydeth1.wav";
/// Kamikaze idle sound (emitted at initialize).
pub const KAMIKAZE_IDLE_SOUND: &str = "flyer/flyidle1.wav";
/// Kamikaze explosion effect (the `blocked` still-live path).
pub const KAMIKAZE_EFFECT: &str = "q2:rocket-explosion";
/// Kamikaze death effect emitted by the shared `explode` helper
/// (`q2:explosion1`, count 1, color 0, zero direction, at the body
/// origin) alongside the death sound and removal.
pub const KAMIKAZE_DEATH_EFFECT: &str = "q2:explosion1";
/// Post-kamikaze effect backtrack (`origin - velocity * 0.02`).
pub const KAMIKAZE_BACKTRACK: f64 = 0.02;
/// Carrier commander classname for `returnSlot`.
pub const KAMIKAZE_COMMANDER: &str = "monster_carrier";

/// `stand`/`walk`/`melee` for kamikaze mass: `> 50` runs instead.
pub fn flyer_stand_move(mass: f64) -> &'static str {
    if mass > KAMIKAZE_MASS {
        "flyer_move_kamikaze"
    } else {
        "flyer_move_stand"
    }
}
pub fn flyer_walk_move(mass: f64) -> &'static str {
    if mass > KAMIKAZE_MASS {
        "flyer_move_kamikaze"
    } else {
        "flyer_move_walk"
    }
}
pub fn flyer_melee_move(mass: f64) -> &'static str {
    if mass > KAMIKAZE_MASS {
        "flyer_move_kamikaze"
    } else {
        "flyer_move_start_melee"
    }
}

/// `attack`: `> 50` runs; otherwise straight (`attack2`) vs sliding
/// (`attack3`) by `chance = skill == 0 ? 0 : 1 - 0.5 / skill`.
pub fn flyer_attack_chance(skill: i32) -> f64 {
    if skill == 0 {
        0.0
    } else {
        1.0 - 0.5 / skill as f64
    }
}

/// `attack` straight test (`random > chance`).
pub fn flyer_attack_straight(skill: i32, random: f64) -> bool {
    random > flyer_attack_chance(skill)
}

/// `attack` sliding outcome: `attackState = "sliding"`, lefty coin flip.
pub fn flyer_attack_slide_move() -> &'static str {
    "flyer_move_attack3"
}
/// `attack` straight outcome: `attackState = "straight"`.
pub fn flyer_attack_straight_move() -> &'static str {
    "flyer_move_attack2"
}

/// `pain`: only the mass-50 flyer takes the base pain.
pub fn flyer_pain_taken(mass: f64) -> bool {
    mass == 50.0
}

/// `kamikazeCheck`: detonate when the target is gone (or lost) or
/// within 90. `target_present` covers `enemy !== null && isLive`.
pub fn kamikaze_check_detonates(target_present: bool, distance: f64) -> bool {
    !target_present || kamikaze_detonates(distance)
}

/// `blocked` for the exact kamikaze mass (100): `kamikazeCheck` then
/// the rocket-explosion effect + removal when still live.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlyerBlockedOutcome {
    /// Mass 100 and detonated/removed; caller removes the actor.
    Detonate,
    /// Mass 100 but still live after `kamikazeCheck` (effects, then
    /// removal); the source also returns `true`.
    DetonateLive,
    /// Non-100 mass: blocked-shot roll applies.
    ShotCheck,
}

/// `blocked`: mass 100 detonates; anything else is the shot check
/// (rerelease: never; classic: the rogue blocked roll).
pub fn flyer_blocked_mass(mass: f64, still_live: bool) -> FlyerBlockedOutcome {
    if mass == KAMIKAZE_MASS_EXACT {
        if still_live {
            FlyerBlockedOutcome::DetonateLive
        } else {
            FlyerBlockedOutcome::Detonate
        }
    } else {
        FlyerBlockedOutcome::ShotCheck
    }
}

/// `blocked` classic-edition chance (`rogueBlockedCheckShot(0.25 +
/// 0.05 * skill, source)`); the shared formula lives in
/// `q2_missionpack_rogue::rogue_blocked_chance` and is reused here.
pub fn flyer_blocked_chance(skill: i32) -> f64 {
    crate::q2_missionpack_rogue::rogue_blocked_chance(skill)
}

/// `blocked` shot-check result for non-100 mass by edition.
pub fn flyer_blocked_shot(mass: f64, rerelease: bool, rogue_roll_would_fire: bool) -> bool {
    if mass == KAMIKAZE_MASS_EXACT {
        true
    } else if rerelease {
        false
    } else {
        rogue_roll_would_fire
    }
}

/// Post-detonation effect origin (`origin - velocity * 0.02`).
pub fn kamikaze_effect_origin(origin: Vec3, velocity: Vec3) -> Vec3 {
    [
        origin[0] - velocity[0] * KAMIKAZE_BACKTRACK,
        origin[1] - velocity[1] * KAMIKAZE_BACKTRACK,
        origin[2] - velocity[2] * KAMIKAZE_BACKTRACK,
    ]
}

/// `returnSlot`: the carrier commander gets its slot back. TS requires
/// the commander to exist, be `monster_carrier`, *and* have resolved
/// combat state (`commanderState !== undefined`); `commander` carries
/// `(classname, has_state)`, `None` when there is no commander.
pub fn kamikaze_returns_slot(commander: Option<(&str, bool)>) -> bool {
    matches!(commander, Some((classname, true)) if classname == KAMIKAZE_COMMANDER)
}

/// `flyer_setstart` next-move stamp written to the mission-pack source
/// state (`source.flyerNextMove = "run"`).
pub const FLYER_SETSTART_NEXT: &str = "run";

/// `flyer_setstart` move + next-move stamp.
pub fn flyer_setstart_move() -> &'static str {
    "flyer_move_start"
}
/// `flyer_nextmove`: next stamp `"run"` -> run, else no-op.
pub fn flyer_nextmove(next: &str) -> Option<&'static str> {
    if next == FLYER_SETSTART_NEXT {
        Some("flyer_move_run")
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Live `createRogueFlyerDefinitions` layer (`flyer.ts`).
//
// HOST REMAINDER (documented, not faked): the carrier `monsterSlots++`,
// the `game.damage`, the `explode` sound/effect/removal, the
// `flyer_setstart` stamp, the goal assignment, the `effects |= 16` stamp
// and the looped idle sound stay host-bound. Every driver below is pure
// TS logic over explicit inputs: the host passes liveness/origins in
// and performs the recorded effects from the returned plan.
// ---------------------------------------------------------------------------

/// Rogue flyer classname/kind/model (`...flyerDefinition` spread).
pub const ROGUE_FLYER_CLASSNAME: &str = "monster_flyer";
/// Rogue flyer kind.
pub const ROGUE_FLYER_KIND: &str = "flyer";
/// Rogue flyer model (inherited from `flyerDefinition`).
pub const ROGUE_FLYER_MODEL: &str = "models/monsters/flyer/tris.md2";
/// Rogue flyer health / gib health (inherited from `flyerDefinition`).
pub const ROGUE_FLYER_HEALTH: f64 = 50.0;
pub const ROGUE_FLYER_GIB_HEALTH: f64 = 0.0;
/// Rogue flyer mass (inherited from `flyerDefinition`: 50).
pub const ROGUE_FLYER_MASS: f64 = 50.0;
/// Rogue flyer initial move (inherited from `flyerDefinition`).
pub const ROGUE_FLYER_INITIAL_MOVE: &str = "flyer_move_stand";
/// Rogue flyer expansion tag.
pub const ROGUE_FLYER_EXPANSION: &str = "rogue";

/// Rogue flyer definition (`{ ...flyerDefinition, bounds, moves: flyerMoves, ... }`).
/// Bounds are the rogue override ([`FLYER_BOUNDS`]); moves come from the
/// rogue table (`flyerMoves` in `tables/rogue-flyer.ts`, ported as
/// `ROGUE_FLYER_MOVES`); `has_melee`/`has_ranged` reflect the `melee`/
/// `attack` handlers the TS spreads from `flyerDefinition`.
pub fn rogue_flyer_definition() -> Q2MonsterDefinition {
    Q2MonsterDefinition {
        classname: ROGUE_FLYER_CLASSNAME,
        kind: ROGUE_FLYER_KIND,
        model: ROGUE_FLYER_MODEL,
        health: ROGUE_FLYER_HEALTH,
        gib_health: ROGUE_FLYER_GIB_HEALTH,
        mass: ROGUE_FLYER_MASS,
        bounds_min: FLYER_BOUNDS.0,
        bounds_max: FLYER_BOUNDS.1,
        scale: 1.0,
        initial_move: ROGUE_FLYER_INITIAL_MOVE,
        has_melee: true,
        has_ranged: true,
        blind_fire: false,
        skin: 0,
        count: 0,
        expansion: Some(ROGUE_FLYER_EXPANSION),
    }
}

/// Kamikaze definition (`{ ..., classname, kind, mass: 100, initialize }`).
/// Inherits model/health/initial move from the rogue flyer row (which
/// itself spreads `flyerDefinition`); only the identity/mass and the
/// `initialize` effects/sound differ.
pub fn kamikaze_definition() -> Q2MonsterDefinition {
    Q2MonsterDefinition {
        classname: KAMIKAZE_CLASSNAME,
        kind: KAMIKAZE_KIND,
        model: ROGUE_FLYER_MODEL,
        health: ROGUE_FLYER_HEALTH,
        gib_health: ROGUE_FLYER_GIB_HEALTH,
        mass: KAMIKAZE_MASS_EXACT,
        bounds_min: FLYER_BOUNDS.0,
        bounds_max: FLYER_BOUNDS.1,
        scale: 1.0,
        initial_move: ROGUE_FLYER_INITIAL_MOVE,
        has_melee: true,
        has_ranged: true,
        blind_fire: false,
        skin: 0,
        count: 0,
        expansion: Some(ROGUE_FLYER_EXPANSION),
    }
}

/// `createRogueFlyerDefinitions` row list: the rogue flyer, then the
/// kamikaze spread.
pub fn rogue_flyer_definitions() -> Vec<Q2MonsterDefinition> {
    vec![rogue_flyer_definition(), kamikaze_definition()]
}

/// Callback table (`{ ...flyerDefinition.callbacks, flyer_run,
/// flyer_kamikaze, flyer_kamikaze_check, flyer_setstart, flyer_nextmove }`,
/// `(name, handler)` pairs in the base-table style). The three
/// overridden names keep their base positions; the two new names
/// (`flyer_kamikaze` = `move("flyer_move_kamikaze")`, and
/// `flyer_kamikaze_check`) append, mirroring JS object-spread order.
pub const ROGUE_FLYER_CALLBACKS: &[(&str, &str)] = &[
    ("flyer_run", "flyer_run"),
    ("flyer_pop_blades", "sound:flyer/flyatck1.wav"),
    ("flyer_loop_melee", "move:flyer_move_loop_melee"),
    ("flyer_fireleft", "flyer_fireleft"),
    ("flyer_fireright", "flyer_fireright"),
    ("flyer_slash_left", "flyer_slash_left"),
    ("flyer_slash_right", "flyer_slash_right"),
    ("flyer_check_melee", "flyer_check_melee"),
    ("flyer_setstart", "flyer_setstart"),
    ("flyer_nextmove", "flyer_nextmove"),
    ("flyer_kamikaze", "move:flyer_move_kamikaze"),
    ("flyer_kamikaze_check", "flyer_kamikaze_check"),
];

/// Kamikaze `game.damage` radius damage (the second `50` argument).
pub const KAMIKAZE_RADIUS_DAMAGE: i32 = 50;
/// Kamikaze `game.damage` means of death (the `0` argument).
pub const KAMIKAZE_DAMAGE_MEANS: i32 = 0;
/// Kamikaze `game.damage` flags (the `1` argument).
pub const KAMIKAZE_DAMAGE_FLAGS: i32 = 1;
/// Kamikaze `explode` sound channel (`game.sound(entity, path, 2)`).
pub const KAMIKAZE_SOUND_CHANNEL: i32 = 2;

/// `kamikazeExplode` host plan: the carrier slot return, the point
/// damage to the enemy body (only when the enemy *and* its body are
/// present), the death sound and the removal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KamikazeDetonation {
    /// `returnSlot`: the commander is `monster_carrier` (slots++).
    pub return_slot: bool,
    /// `game.damage` applies: `entity.enemy !== null && enemy !== null`.
    pub damage_enemy: bool,
    /// `game.damage(..., 50, 50, ...)` amount and radius damage.
    pub amount: i32,
    pub radius_damage: i32,
    /// `subtract(enemy.origin, body.origin)` (zero when no damage).
    pub direction: Vec3,
    /// `body.origin` (the damage point).
    pub origin: Vec3,
    /// `game.damage` knockback (`zero`).
    pub knockback: Vec3,
    /// `game.damage` means / flags (`0`, `1`).
    pub means: i32,
    pub flags: i32,
    /// `explode(context, "flyer/flydeth1.wav")` sound + removal.
    pub sound: &'static str,
    /// Shared `explode` death effect (`q2:explosion1`) emitted at
    /// `effect_origin` with `effect_count` / `effect_color` / zero
    /// `effect_direction` before the removal.
    pub death_effect: &'static str,
    pub effect_origin: Vec3,
    pub effect_direction: Vec3,
    pub effect_count: i32,
    pub effect_color: i32,
    pub dead: bool,
}

/// `kamikazeExplode`: builds the detonation plan from the live bodies.
/// `enemy_origin` is the enemy body origin (`None` when the enemy body
/// is absent, even if `entity.enemy` is set — TS checks both).
pub fn kamikaze_detonation(
    self_origin: Vec3,
    enemy_origin: Option<Vec3>,
    return_slot: bool,
) -> KamikazeDetonation {
    let (damage_enemy, direction) = match enemy_origin {
        Some(enemy) => (
            true,
            [
                enemy[0] - self_origin[0],
                enemy[1] - self_origin[1],
                enemy[2] - self_origin[2],
            ],
        ),
        None => (false, [0.0, 0.0, 0.0]),
    };
    KamikazeDetonation {
        return_slot,
        damage_enemy,
        amount: KAMIKAZE_DAMAGE,
        radius_damage: KAMIKAZE_RADIUS_DAMAGE,
        direction,
        origin: self_origin,
        knockback: [0.0, 0.0, 0.0],
        means: KAMIKAZE_DAMAGE_MEANS,
        flags: KAMIKAZE_DAMAGE_FLAGS,
        sound: KAMIKAZE_SOUND,
        death_effect: KAMIKAZE_DEATH_EFFECT,
        effect_origin: self_origin,
        effect_direction: [0.0, 0.0, 0.0],
        effect_count: 1,
        effect_color: 0,
        dead: true,
    }
}

/// `kamikazeCheck` outcome: optional goal stamp plus the detonation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KamikazeCheckOutcome {
    /// `entity.goal = entity.enemy` (enemy present and live).
    pub set_goal: bool,
    pub detonates: bool,
    pub detonation: Option<KamikazeDetonation>,
}

/// `kamikazeCheck`: `!isLive(self)` is a no-op (no goal, no detonation);
/// a null/dead enemy detonates with no damage; a live enemy sets the
/// goal and detonates within 90 ([`kamikaze_detonates`]). `enemy_present_live`
/// covers `entity.enemy !== null && isLive(entity.enemy)`; `enemy_origin`
/// is the enemy body origin when the body is present.
pub fn kamikaze_check(
    self_live: bool,
    enemy_present_live: bool,
    enemy_origin: Option<Vec3>,
    self_origin: Vec3,
    distance: f64,
    return_slot: bool,
) -> KamikazeCheckOutcome {
    if !self_live {
        return KamikazeCheckOutcome {
            set_goal: false,
            detonates: false,
            detonation: None,
        };
    }
    if !enemy_present_live {
        return KamikazeCheckOutcome {
            set_goal: false,
            detonates: true,
            detonation: Some(kamikaze_detonation(self_origin, None, return_slot)),
        };
    }
    KamikazeCheckOutcome {
        set_goal: true,
        detonates: kamikaze_detonates(distance),
        detonation: if kamikaze_detonates(distance) {
            Some(kamikaze_detonation(self_origin, enemy_origin, return_slot))
        } else {
            None
        },
    }
}

/// `blocked` host plan. Call [`kamikaze_check`] first for mass-100
/// flyers; when the actor is still live afterwards the host performs
/// `return_slot`, emits the backtracked rocket-explosion effect and
/// removes the actor, then returns `return_value`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlyerBlockedPlan {
    pub outcome: FlyerBlockedOutcome,
    /// Carrier slot return on the mass-100 still-live path.
    pub return_slot: bool,
    /// Rocket-explosion effect origin (`origin - velocity * 0.02`).
    pub effect_origin: Vec3,
    pub remove: bool,
    /// `blocked` return value (`true` on the mass-100 path).
    pub return_value: bool,
}

/// `blocked`: mass 100 detonates (see [`FlyerBlockedOutcome`]);
/// anything else is the shot check (rerelease never fires; classic
/// calls the rogue roll, which the host evaluates and passes as
/// `rogue_roll_would_fire` via [`flyer_blocked_shot`]).
pub fn flyer_blocked_plan(
    mass: f64,
    rerelease: bool,
    rogue_roll_would_fire: bool,
    still_live: bool,
    return_slot: bool,
    origin: Vec3,
    velocity: Vec3,
) -> FlyerBlockedPlan {
    let outcome = flyer_blocked_mass(mass, still_live);
    let remove = outcome == FlyerBlockedOutcome::DetonateLive;
    FlyerBlockedPlan {
        outcome,
        return_slot: return_slot && remove,
        effect_origin: kamikaze_effect_origin(origin, velocity),
        remove,
        return_value: flyer_blocked_shot(mass, rerelease, rogue_roll_would_fire),
    }
}

/// Kamikaze `initialize` host plan: `effects |= 16` plus the looped
/// idle sound (`loopSound` shape: channel 0, volume 1, attenuation 1,
/// non-reliable, `loop: "start"`). The rogue flyer (non-kamikaze) does
/// not apply this — it keeps the base `flyerDefinition.initialize`
/// (the jail5 correction + the same loop sound) with the host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KamikazeInitializePlan {
    /// `context.entity.effects |= 16`.
    pub effects_or: i32,
    pub sound: &'static str,
    pub channel: i32,
    pub volume: f64,
    pub attenuation: f64,
    pub reliable: bool,
    pub loop_start: bool,
}

/// Kamikaze `initialize` plan (base flyers use the base initializer).
pub const KAMIKAZE_INITIALIZE: KamikazeInitializePlan = KamikazeInitializePlan {
    effects_or: KAMIKAZE_EFFECTS,
    sound: KAMIKAZE_IDLE_SOUND,
    channel: 0,
    volume: 1.0,
    attenuation: 1.0,
    reliable: false,
    loop_start: true,
};

/// `attack` outcome: the move plus the `attackState` the TS writes.
/// The kamikaze lane (`mass > 50`) delegates to `run` without touching
/// `attackState` or `lefty`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RogueFlyerAttack {
    pub move_name: &'static str,
    /// `"straight"` / `"sliding"`; `None` on the kamikaze lane.
    pub attack_state: Option<&'static str>,
    /// Lefty after the sliding coin flip (unchanged elsewhere).
    pub lefty: bool,
}

/// `attack`: mass over 50 runs as a kamikaze; otherwise the straight
/// (`flyer_move_attack2`) vs sliding (`flyer_move_attack3`) roll,
/// with the sliding lane flipping `lefty` on `random2 <= 0.5` (TS
/// draws both randoms in order: the chance test, then the flip).
pub fn rogue_flyer_attack(
    mass: f64,
    skill: i32,
    random: f64,
    random2: f64,
    lefty: bool,
) -> RogueFlyerAttack {
    if mass > KAMIKAZE_MASS {
        return RogueFlyerAttack {
            move_name: flyer_run_move(mass, false),
            attack_state: None,
            lefty,
        };
    }
    if flyer_attack_straight(skill, random) {
        return RogueFlyerAttack {
            move_name: flyer_attack_straight_move(),
            attack_state: Some("straight"),
            lefty,
        };
    }
    RogueFlyerAttack {
        move_name: flyer_attack_slide_move(),
        attack_state: Some("sliding"),
        lefty: if random2 <= 0.5 { !lefty } else { lefty },
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 monsters provider kernels. Port of
//! `src/content/q2/foundation/monsters/index.ts` (Q2Monsters provider,
//! permanent shared-actor authority with source animation/AI callbacks).
//! The live class wires perception, movement and sight through the host;
//! the pure spawn/admit, frame-timing, death, pain, dodge and world-effect
//! kernels that the live class delegates to are exact. Reuses
//! `q2_soldier_variants`, `q2_monster_moves` and `q2_runtime` (spawn budget
//! and counters live on `Q2Foundation`).

use crate::q2_foundation::{q2_builtin_monster_definitions, Q2MonsterDefinition};
use crate::q2_monster_moves::MonsterMove;
use crate::q2_runtime::{Q2Foundation, Q2Host};
use crate::q2_soldier_variants::{variant_available, SOLDIER_VARIANTS};

/// Turret driver: infantry with gib 0 and view height 24.
pub const TURRET_DRIVER: &str = "turret_driver";
pub const TURRET_GIB: f64 = 0.0;
pub const TURRET_VIEW_HEIGHT: f64 = 24.0;
/// Classic infantry gib / rerelease infantry gib.
pub const INFANTRY_GIB_CLASSIC: f64 = -40.0;
pub const INFANTRY_GIB_RERELEASE: f64 = -65.0;
/// Shared soldier gib.
pub const SOLDIER_GIB: f64 = -30.0;
/// Triggered spawn kill damage (placeTriggeredMonster).
pub const TRIGGERED_KILL_DAMAGE: f64 = 100000.0;
pub const TRIGGERED_KILL_MOD: i32 = 21;
pub const TRIGGERED_KILL_FLAGS: i32 = 8;
/// Classic think cadence.
pub const CLASSIC_THINK: f64 = 0.1;
/// Rerelease move cadence (M_MoveFrame timestamp).
pub const MOVE_TICK: f64 = 0.1;
/// Power-armor stamp headroom: 0.2 s.
pub const POWER_ARMOR_HEADROOM: f64 = 0.2;
/// Air headroom for walkers.
pub const AIR_HEADROOM: f64 = 12.0;
/// Air headroom for swimmers.
pub const SWIM_HEADROOM: f64 = 9.0;
/// Drowning bite: min(15, 2 + 2*floor(seconds)).
pub const DROWN_CAP: f64 = 15.0;
/// Lava damage per water level.
pub const LAVA_PER_LEVEL: f64 = 10.0;
/// Slime damage per water level.
pub const SLIME_PER_LEVEL: f64 = 4.0;
/// Path-corner idle sentinel.
pub const PATH_IDLE: f64 = 100000000.0;
/// Rerelease dodge: only for infantry/soldier-like families.
pub const RERELEASE_DODGE_KINDS: [&str; 2] = ["infantry", "soldier"];
/// Check-dodge scan box half-extent.
pub const CHECK_DODGE_HALF: f64 = 512.0;
/// Check-dodge minimum projectile speed.
pub const CHECK_DODGE_MIN_SPEED: f64 = 4.0;
/// Check-dodge facing dot.
pub const CHECK_DODGE_DOT: f64 = 0.35;
/// Classic dodge probability.
pub const CLASSIC_DODGE_CHANCE: f64 = 0.25;
/// Rerelease dodge eta window.
pub const DODGE_ETA_MAX: f64 = 2.5;
pub const DODGE_CHANCE: f64 = 0.5;
/// Spawn flags: good-guy rerelease, do-not-count, spawn-dead, trigger.
pub const SPAWNFLAG_GOOD_GUY: i32 = 524288;
pub const SPAWNFLAG_DO_NOT_COUNT: i32 = 65536;
pub const SPAWNFLAG_SPAWN_DEAD: i32 = 262144;
pub const SPAWNFLAG_TRIGGER: i32 = 2;
/// Monster flags: fly 1, swim 2, aggressive 4, water 8, burn 64, lava 128.
pub const FL_FLY: i32 = 1;
pub const FL_SWIM: i32 = 2;
pub const FL_AGGRESSIVE: i32 = 4;
pub const FL_IN_WATER: i32 = 8;
pub const FL_BURN: i32 = 64;
pub const FL_LAVA: i32 = 128;
/// Effect bits: resurrect 256, armor 512, lerp 1<<22 = 4194304.
pub const EFFECT_RESURRECT: i32 = 256;
pub const EFFECT_ARMOR: i32 = 512;
pub const EFFECT_LERP: i32 = 1 << 22;
/// Render bits: resurrect 1024, shield 2048.
pub const RENDER_RESURRECT: i32 = 1024;
pub const RENDER_SHIELD: i32 = 2048;

/// Infantry gib health by edition (deathmatch monsters still spawn checks).
pub fn infantry_gib(rerelease: bool) -> f64 {
    if rerelease {
        INFANTRY_GIB_RERELEASE
    } else {
        INFANTRY_GIB_CLASSIC
    }
}

/// Deathmatch gate: monsters never admit (the entity is removed).
pub fn deathmatch_inhibits(deathmatch: bool) -> bool {
    deathmatch
}

/// `admit` health: rerelease scales by `health_multiplier` (classic 1).
pub fn admit_health(base: f64, health_multiplier: f64, rerelease: bool) -> f64 {
    if rerelease {
        base * health_multiplier
    } else {
        base
    }
}

/// View height: explicit wins; rerelease empty derives from the body height;
/// classic swim 10, otherwise 25.
pub fn view_height(
    explicit: Option<f64>,
    rerelease: bool,
    locomotion_swim: bool,
    normal_height: f64,
) -> f64 {
    if let Some(height) = explicit {
        height
    } else if rerelease {
        (normal_height - 8.0).trunc()
    } else if locomotion_swim {
        10.0
    } else {
        25.0
    }
}

/// Yaw speed default: walkers turn at 20, others at 10.
pub fn yaw_speed(locomotion: &str, explicit: Option<f64>) -> f64 {
    explicit.unwrap_or(if locomotion == "walk" { 20.0 } else { 10.0 })
}

/// Air deadline after spawn.
pub fn air_deadline(now: f64) -> f64 {
    now + AIR_HEADROOM
}

/// `admit` counter gate: count the spawn unless a mission/diversion owns it.
pub fn count_spawn(
    reviving: bool,
    edition_classic: bool,
    good_guy: bool,
    do_not_count: bool,
    spawnflags: i32,
) -> bool {
    if good_guy || do_not_count {
        return false;
    }
    if !(edition_classic || (spawnflags & SPAWNFLAG_DO_NOT_COUNT) == 0) {
        return false;
    }
    !reviving || edition_classic
}

/// Good-guy copy: rerelease flag 524288 forces goodGuy; classic &4 becomes
/// &1 unless already good.
pub fn good_guy_copy(rerelease: bool, spawnflags: i32, already_good: bool) -> bool {
    if rerelease {
        (spawnflags & SPAWNFLAG_GOOD_GUY) != 0
    } else if already_good {
        true
    } else {
        (spawnflags & 4) != 0
    }
}

/// Classic aggressive-bit normalization: &4 moves to &1 for non-good guys.
pub fn aggressive_bits(spawnflags: i32, good_guy: bool) -> i32 {
    if !good_guy && (spawnflags & 4) != 0 {
        (spawnflags & !4) | 1
    } else {
        spawnflags
    }
}

/// Initial frame: uniform in [first, last].
pub fn initial_frame(first: i32, last: i32, random: f64) -> i32 {
    first + (random * (last - first + 1) as f64).floor() as i32
}

/// `moveFrame` frame distance: hold freezes, rerelease scales by time.
pub fn frame_distance(
    frame_distance: f64,
    scale: f64,
    hold: bool,
    rerelease: bool,
    frame_seconds: f64,
) -> f64 {
    if hold {
        0.0
    } else if rerelease {
        frame_distance * scale * frame_seconds * 10.0
    } else {
        frame_distance * scale
    }
}

/// `moveFrame` timestamp rounding.
pub fn move_timestamp(now: f64) -> f64 {
    ((now + MOVE_TICK) * 1000.0).round() / 1000.0
}

/// `moveFrame` wrap: past-last returns to first (unless held/explicit).
pub fn wrap_frame(frame: i32, first: i32, last: i32, hold: bool, explicit: bool) -> i32 {
    if frame < first || frame > last {
        first
    } else if !explicit && !hold && frame > last {
        first
    } else {
        frame
    }
}

/// `moveFrame` normal advance: frame + 1, wrapping past-last to first.
pub fn advance_frame(frame: i32, first: i32, last: i32, hold: bool, explicit: bool) -> i32 {
    if frame < first || frame > last {
        first
    } else if !explicit && !hold {
        if frame + 1 > last {
            first
        } else {
            frame + 1
        }
    } else {
        frame
    }
}

/// Next-move lerp flag: the mover keeps the previous frame as oldFrame.
pub fn lerp_flag(lerp_frame: i32) -> Option<i32> {
    if lerp_frame == -1 {
        None
    } else {
        Some(lerp_frame)
    }
}

/// `die` commander refund table: carrier/medic/widow child slots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommanderRefund {
    None,
    CarrierSlots,
    MedicSlots,
    WidowUsed,
}

/// Commander refund decision (`die`).
pub fn commander_refund(
    spawned_by: &str,
    commander_classname: &str,
    rerelease: bool,
    widow_used: i32,
) -> CommanderRefund {
    match spawned_by {
        "carrier" if commander_classname == "monster_carrier" => CommanderRefund::CarrierSlots,
        "medic" if commander_classname == "monster_medic_commander" && !rerelease => {
            CommanderRefund::MedicSlots
        }
        "widow" if commander_classname.starts_with("monster_widow") && widow_used > 0 => {
            CommanderRefund::WidowUsed
        }
        _ => CommanderRefund::None,
    }
}

/// Rerelease medic refund on gib: the commander loses the child's slots and
/// is forgotten so a revived child cannot refund twice.
pub fn medic_gib_refund(
    rerelease: bool,
    gibbed: bool,
    spawned_by: &str,
    has_commander: bool,
) -> bool {
    rerelease && gibbed && spawned_by == "medic" && has_commander
}

/// `die` counter gate: counted kills only for plain monsters, not for
/// good-guy/do-not-count/mission-owned deaths.
pub fn count_kill(
    good_guy: bool,
    do_not_count: bool,
    has_mission: bool,
    rerelease: bool,
    spawnflags: i32,
) -> bool {
    !good_guy
        && !do_not_count
        && !has_mission
        && (!rerelease || (spawnflags & SPAWNFLAG_DO_NOT_COUNT) == 0)
}

/// `queuePain`: pending damage/kick accumulate across hits.
pub fn queue_damage(previous: f64, current: f64) -> f64 {
    previous + current
}

/// Soldier skin half-health threshold (rerelease only).
pub fn skin_half(health: f64, max_health: f64) -> bool {
    health < max_health / 2.0
}

/// Soldier skin: the low bit set when half-health triggers (rerelease).
pub fn soldier_skin(skin: i32, health: f64, max_health: f64) -> i32 {
    (skin & !1) | if skin_half(health, max_health) { 1 } else { 0 }
}

/// Infantry skin: 1 at half-health, else 0 (rerelease).
pub fn infantry_skin(health: f64, max_health: f64) -> i32 {
    if skin_half(health, max_health) {
        1
    } else {
        0
    }
}

/// Classic dodge probability gate.
pub fn classic_dodge(random: f64, kind: &str) -> Option<&'static str> {
    if random > CLASSIC_DODGE_CHANCE {
        return None;
    }
    match kind {
        "infantry" => Some("infantry_move_duck"),
        "soldier" => Some("soldier_move_duck"),
        _ => None,
    }
}

/// Classic soldier dodge move by skill (skill 0 ducks, others may attack).
pub fn soldier_dodge_move(skill: i32, random: f64) -> &'static str {
    if skill == 0 {
        "soldier_move_duck"
    } else if random > if skill == 1 { 0.33 } else { 0.66 } {
        "soldier_move_duck"
    } else {
        "soldier_move_attack3"
    }
}

/// Soldier dodge pause.
pub fn soldier_dodge_pause(now: f64, eta: f64) -> f64 {
    now + eta + 0.3
}

/// Rerelease dodge eta window.
pub fn dodge_eta_ok(eta: f64, frame_seconds: f64) -> bool {
    eta >= frame_seconds && eta <= DODGE_ETA_MAX
}

/// Rerelease sidestep dodge window.
pub fn sidestep_dodge_time(now: f64, random: f64) -> f64 {
    now + 0.4 + random * 1.6
}

/// Rerelease sidestep skill gate: returns the dodge timestamp offset or None.
pub fn sidestep_skill_gate(skill: i32, random: f64) -> Option<f64> {
    let threshold = if skill == 0 { 0.25 } else { 0.5 };
    if skill < 2 && random >= threshold {
        None
    } else {
        Some(0.8 + random * 0.6)
    }
}

/// Duck wait extension by skill.
pub fn duck_wait_extension(skill: i32, random: f64) -> f64 {
    match skill {
        0 => 0.5 + random * 0.5,
        1 => 0.1 + random * 0.25,
        _ => 0.0,
    }
}

/// Check-dodge scan box half-extent (crate constant re-export).
pub fn check_dodge_half() -> f64 {
    CHECK_DODGE_HALF
}

/// Check-dodge min speed.
pub fn check_dodge_speed_ok(speed: f64) -> bool {
    speed >= CHECK_DODGE_MIN_SPEED
}

/// Check-dodge facing dot.
pub fn check_dodge_facing(dot: f64) -> bool {
    dot > CHECK_DODGE_DOT
}

/// Check-dodge ETA: trace length / speed.
pub fn check_dodge_eta(trace_length: f64, speed: f64) -> f64 {
    trace_length / speed
}

/// `checkGround` downhill velocity gate.
pub fn fall_off_ground(velocity_z: f64, gravity_z: f64) -> bool {
    velocity_z * gravity_z < -100.0
}

/// `categorizePosition` water level from three point probes.
pub fn water_level(feet_wet: bool, mid_wet: bool, head_wet: bool) -> i64 {
    if !feet_wet {
        0
    } else if !mid_wet {
        1
    } else if !head_wet {
        2
    } else {
        3
    }
}

/// Zombie water: swimmers keep the air deadline, land creatures drown at 3.
pub fn needs_air(locomotion_swim: bool, level: i64) -> bool {
    if locomotion_swim {
        level > 0
    } else {
        level < 3
    }
}

/// Drowning bite damage.
pub fn drown_damage(seconds: f64) -> i64 {
    (2.0 + 2.0 * seconds.floor()).min(DROWN_CAP) as i64
}

/// Lava bite damage per water level.
pub fn lava_damage(level: i64) -> i64 {
    (LAVA_PER_LEVEL * level as f64) as i64
}

/// Slime bite damage per water level.
pub fn slime_damage(level: i64) -> i64 {
    (SLIME_PER_LEVEL * level as f64) as i64
}

/// Lava/slime cadence.
pub fn lava_cadence() -> f64 {
    0.2
}
pub fn slime_cadence() -> f64 {
    1.0
}

/// Path-corner idle pause sentinel.
pub fn path_idle_pause() -> f64 {
    PATH_IDLE
}

/// Path-corner wait pause.
pub fn path_wait_pause(wait: f64, now: f64, next_exists: bool) -> f64 {
    if wait != 0.0 {
        now + wait
    } else if next_exists {
        0.0
    } else {
        now + PATH_IDLE
    }
}

/// Power-armor stamp deadline.
pub fn power_armor_deadline(now: f64) -> f64 {
    now + POWER_ARMOR_HEADROOM
}

/// Resurrect effect bits.
pub fn resurrect_effects(effects: i32, render: i32, resurrecting: bool) -> (i32, i32) {
    if resurrecting {
        (effects | EFFECT_RESURRECT, render | RENDER_RESURRECT)
    } else {
        (effects, render)
    }
}

/// Armor effect bits for a powered kind.
pub fn armor_effects(effects: i32, render: i32, powered: &str) -> (i32, i32) {
    match powered {
        "screen" => (effects | EFFECT_ARMOR, render),
        "shield" => (effects | EFFECT_RESURRECT, render | RENDER_SHIELD),
        _ => (effects, render),
    }
}

/// `mergeCallbacks` duplicate guard: the same name must be the same callback.
pub fn duplicate_callback(existing: Option<usize>, incoming: usize) -> bool {
    match existing {
        None => false,
        Some(left) => left != incoming,
    }
}

/// Built-in callback names shared by infantry/soldier.
pub const SHARED_CALLBACK_NAMES: [&str; 5] = [
    "monster_done_dodge",
    "monster_duck_down",
    "monster_duck_hold",
    "monster_duck_up",
    "monster_footstep",
];

/// Built-in shared callback count (soldier + infantry merged).
pub fn shared_callback_count() -> usize {
    5
}

/// Move lookup by name (used by restore/attach).
pub fn move_by_name<'a>(moves: &'a [MonsterMove], name: &str) -> Option<&'a MonsterMove> {
    moves.iter().find(|entry| entry.name == name)
}

// ---------------------------------------------------------------------------
// Provider roster + registration. Port of the `Q2Monsters` built-in roster
// (`builtIn`/`definition`), `register` guards, and `spawn` dispatch in
// `foundation/monsters/index.ts`, registering into `Q2Foundation`.

/// `Q2Monsters::definition` built-ins for an edition: infantry plus the
/// available soldier variants, plus the turret-driver alias (infantry clone
/// with gib 0; view height 24 is host presentation state).
pub fn builtin_definition(classname: &str, rerelease: bool) -> Option<Q2MonsterDefinition> {
    if classname == TURRET_DRIVER {
        let infantry = q2_builtin_monster_definitions(rerelease)
            .into_iter()
            .find(|entry| entry.classname == "monster_infantry")?;
        let mut driver = infantry;
        driver.classname = TURRET_DRIVER;
        driver.gib_health = TURRET_GIB;
        return Some(driver);
    }
    q2_builtin_monster_definitions(rerelease)
        .into_iter()
        .find(|entry| entry.classname == classname)
}

/// `Q2Monsters::spawn` dispatch: the provider handles a classname when a
/// built-in definition exists (externally registered species are host rows).
pub fn provider_handles(classname: &str, rerelease: bool) -> bool {
    builtin_definition(classname, rerelease).is_some()
}

/// Built-in roster classnames for an edition: infantry, available soldiers,
/// and the turret-driver alias.
pub fn provider_roster(rerelease: bool) -> Vec<&'static str> {
    let edition = if rerelease { "rerelease" } else { "classic" };
    let mut roster = vec!["monster_infantry"];
    for variant in SOLDIER_VARIANTS {
        if variant_available(variant, edition) {
            roster.push(variant.classname);
        }
    }
    roster.push(TURRET_DRIVER);
    roster
}

/// `Q2Monsters::register` validation guards: duplicate classnames, incomplete
/// move tables (missing AI or short frame tables), and missing callbacks are
/// host-derived booleans over the definition's move/callback tables.
pub fn register_monster(
    existing: &[&str],
    classname: &str,
    moves_complete: bool,
    callbacks_complete: bool,
) -> Result<(), String> {
    if existing.contains(&classname) {
        return Err(format!("Duplicate Q2 monster definition {}", classname));
    }
    if !moves_complete {
        return Err(format!(
            "Q2 monster {} has an incomplete move table",
            classname
        ));
    }
    if !callbacks_complete {
        return Err(format!(
            "Q2 monster {} references a missing callback",
            classname
        ));
    }
    Ok(())
}

/// Register the built-in roster into `Q2Foundation`.
pub fn register_monster_roster<H: Q2Host>(foundation: &mut Q2Foundation<H>, rerelease: bool) {
    for classname in provider_roster(rerelease) {
        foundation.register_classname(classname);
    }
}

#[cfg(test)]
mod provider_tests {
    use super::*;
    use crate::q2_monster_moves::CLASSIC_SOLDIER_MOVES;

    #[test]
    fn spawn_gates() {
        assert!((infantry_gib(false) - -40.0).abs() < 1e-9);
        assert!((infantry_gib(true) - -65.0).abs() < 1e-9);
        assert!(deathmatch_inhibits(true));
        assert!(!deathmatch_inhibits(false));
        assert!((admit_health(100.0, 2.0, true) - 200.0).abs() < 1e-9);
        assert!((admit_health(100.0, 2.0, false) - 100.0).abs() < 1e-9);
        assert!((view_height(Some(30.0), true, true, 40.0) - 30.0).abs() < 1e-9);
        assert!((view_height(None, true, false, 40.0) - 32.0).abs() < 1e-9);
        assert!((view_height(None, false, true, 40.0) - 10.0).abs() < 1e-9);
        assert!((view_height(None, false, false, 40.0) - 25.0).abs() < 1e-9);
        assert!((yaw_speed("walk", None) - 20.0).abs() < 1e-9);
        assert!((yaw_speed("fly", None) - 10.0).abs() < 1e-9);
        assert!(count_spawn(false, true, false, false, 0));
        assert!(count_spawn(true, true, false, false, 0));
        assert!(!count_spawn(true, false, false, false, 0));
        assert!(!count_spawn(false, true, true, false, 0));
        assert!(good_guy_copy(true, SPAWNFLAG_GOOD_GUY, false));
        assert!(aggressive_bits(4, false) == 1);
        assert_eq!(aggressive_bits(4, true), 4);
        assert!((air_deadline(1.0) - 13.0).abs() < 1e-9);
        assert_eq!(initial_frame(10, 12, 0.0), 10);
        assert_eq!(initial_frame(10, 12, 0.99), 12);
        assert_eq!(TURRET_DRIVER, "turret_driver");
        assert_eq!(TRIGGERED_KILL_DAMAGE, 100000.0);
    }

    #[test]
    fn frame_and_death() {
        assert!((frame_distance(1.0, 2.0, false, false, 0.1) - 2.0).abs() < 1e-9);
        assert!((frame_distance(1.0, 2.0, true, false, 0.1) - 0.0).abs() < 1e-9);
        assert!((frame_distance(1.0, 2.0, false, true, 0.1) - 2.0).abs() < 1e-9);
        assert!((move_timestamp(1.0) - 1.1).abs() < 1e-9);
        assert_eq!(advance_frame(10, 10, 12, false, false), 11);
        assert_eq!(advance_frame(12, 10, 12, false, false), 10);
        assert_eq!(advance_frame(12, 10, 12, true, false), 12);
        assert_eq!(advance_frame(5, 10, 12, false, false), 10);
        assert_eq!(lerp_flag(-1), None);
        assert_eq!(lerp_flag(0), Some(0));
        assert_eq!(
            commander_refund("carrier", "monster_carrier", false, 0),
            CommanderRefund::CarrierSlots
        );
        assert_eq!(
            commander_refund("medic", "monster_medic_commander", false, 0),
            CommanderRefund::MedicSlots
        );
        assert_eq!(
            commander_refund("medic", "monster_medic_commander", true, 0),
            CommanderRefund::None
        );
        assert_eq!(
            commander_refund("widow", "monster_widow1", false, 2),
            CommanderRefund::WidowUsed
        );
        assert_eq!(
            commander_refund("widow", "monster_widow1", false, 0),
            CommanderRefund::None
        );
        assert!(medic_gib_refund(true, true, "medic", true));
        assert!(!medic_gib_refund(true, false, "medic", true));
        assert!(count_kill(false, false, false, true, 0));
        assert!(!count_kill(false, false, true, true, 0));
        assert_eq!(queue_damage(10.0, 5.0), 15.0);
        assert_eq!(soldier_skin(2, 10.0, 40.0), 3);
        assert_eq!(soldier_skin(3, 30.0, 40.0), 2);
        assert_eq!(infantry_skin(10.0, 40.0), 1);
    }

    #[test]
    fn dodge_and_world() {
        assert_eq!(classic_dodge(0.2, "infantry"), Some("infantry_move_duck"));
        assert_eq!(classic_dodge(0.5, "infantry"), None);
        assert_eq!(soldier_dodge_move(0, 0.5), "soldier_move_duck");
        assert_eq!(soldier_dodge_move(1, 0.5), "soldier_move_duck");
        assert_eq!(soldier_dodge_move(1, 0.1), "soldier_move_attack3");
        assert!((soldier_dodge_pause(1.0, 0.5) - 1.8).abs() < 1e-9);
        assert!(dodge_eta_ok(1.0, 0.1));
        assert!(!dodge_eta_ok(3.0, 0.1));
        assert!((sidestep_dodge_time(1.0, 0.5) - 2.2).abs() < 1e-9);
        assert_eq!(sidestep_skill_gate(0, 0.5), None);
        assert_eq!(duck_wait_extension(0, 0.5), 0.75);
        assert!(check_dodge_speed_ok(100.0));
        assert!(!check_dodge_speed_ok(1.0));
        assert!(check_dodge_facing(0.5));
        assert!(!check_dodge_facing(0.2));
        assert!(fall_off_ground(-150.0, 1.0));
        assert_eq!(water_level(false, false, false), 0);
        assert_eq!(water_level(true, false, false), 1);
        assert_eq!(water_level(true, true, false), 2);
        assert_eq!(water_level(true, true, true), 3);
        assert!(needs_air(true, 1));
        assert!(!needs_air(true, 0));
        assert!(needs_air(false, 0));
        assert!(!needs_air(false, 3));
        assert_eq!(drown_damage(0.0), 2);
        assert_eq!(drown_damage(10.0), 15);
        assert_eq!(lava_damage(2), 20);
        assert_eq!(slime_damage(2), 8);
        assert!((path_wait_pause(5.0, 1.0, true) - 6.0).abs() < 1e-9);
        assert!((path_wait_pause(0.0, 1.0, true) - 0.0).abs() < 1e-9);
        assert!((power_armor_deadline(1.0) - 1.2).abs() < 1e-9);
        assert_eq!(
            resurrect_effects(0, 0, true),
            (EFFECT_RESURRECT, RENDER_RESURRECT)
        );
        assert_eq!(armor_effects(0, 0, "screen").0, EFFECT_ARMOR);
        assert_eq!(armor_effects(0, 0, "shield").1, RENDER_SHIELD);
        assert!(duplicate_callback(Some(1), 2));
        assert!(!duplicate_callback(Some(1), 1));
        assert!(move_by_name(CLASSIC_SOLDIER_MOVES, "soldier_move_stand1").is_some());
        assert_eq!(RERELEASE_DODGE_KINDS, ["infantry", "soldier"]);
    }

    #[test]
    fn roster_dispatch_and_register() {
        let classic = provider_roster(false);
        assert_eq!(
            classic,
            [
                "monster_infantry",
                "monster_soldier_light",
                "monster_soldier",
                "monster_soldier_ss",
                "turret_driver"
            ]
        );
        let rerelease = provider_roster(true);
        assert_eq!(rerelease.len(), 8);
        assert!(rerelease.contains(&"monster_soldier_ripper"));
        assert!(rerelease.contains(&"monster_soldier_lasergun"));
        let infantry = builtin_definition("monster_infantry", false).unwrap();
        assert_eq!(infantry.kind, "infantry");
        assert!((infantry.gib_health - -40.0).abs() < 1e-9);
        let driver = builtin_definition("turret_driver", true).unwrap();
        assert_eq!(driver.classname, "turret_driver");
        assert_eq!(driver.kind, "infantry");
        assert_eq!(driver.gib_health, 0.0);
        let soldier = builtin_definition("monster_soldier", false).unwrap();
        assert_eq!(soldier.kind, "soldier");
        assert_eq!(soldier.skin, 2);
        assert!(builtin_definition("monster_soldier_ripper", false).is_none());
        assert!(builtin_definition("monster_soldier_ripper", true).is_some());
        assert!(provider_handles("monster_infantry", false));
        assert!(provider_handles("turret_driver", true));
        assert!(!provider_handles("monster_berserk", false));
        assert!(register_monster(&[], "monster_berserk", true, true).is_ok());
        assert!(register_monster(&["monster_berserk"], "monster_berserk", true, true).is_err());
        assert!(register_monster(&[], "monster_x", false, true).is_err());
        assert!(register_monster(&[], "monster_x", true, false).is_err());
    }
}

// ---------------------------------------------------------------------------
// Q2Monsters pain/noise/frame orchestration completion
// (`foundation/monsters/index.ts` `Q2Monsters`).
// ---------------------------------------------------------------------------

/// `queuePain` accumulation (`index.ts`): pending damage/kick accumulate
/// across hits and keep the original reaction point/attacker.
pub fn queue_pain_damage(previous: f64, current: f64) -> f64 {
    previous + current
}

/// `queuePain` kick accumulation.
pub fn queue_pain_kick(previous: f64, current: f64) -> f64 {
    previous + current
}

/// `processPain` gate: zero damage is a no-op; dead outcomes die.
pub fn process_pain_dies(pending_damage: f64, health: f64) -> bool {
    pending_damage != 0.0 && health <= 0.0
}

/// `endFrame` gate (`index.ts`): rerelease drains pending damage sorted by
/// source slot; classic has no end-frame drain.
pub fn end_frame_drains(rerelease: bool, pending_nonempty: bool) -> bool {
    rerelease && pending_nonempty
}

/// `endFrame` sort key: source slot with the actor slot as fallback.
pub fn end_frame_sort_key(source_slot: Option<i32>, actor_slot: i32) -> i32 {
    source_slot.unwrap_or(actor_slot)
}

/// `reportNoise` primary freshness: secondary noises never displace a fresh
/// primary within 5 s (`perception.ts`).
pub fn report_noise_accepts_primary(now: f64, primary_time: Option<f64>, secondary: bool) -> bool {
    if secondary {
        return true;
    }
    match primary_time {
        Some(time) => now - time > 5.0,
        None => true,
    }
}

/// `spawnSummoned` carrier flag (`index.ts`): summoned monsters never count.
pub fn spawn_summoned_do_not_count() -> bool {
    true
}

/// `respawn` revival admission: prior slotting carries over, count excluded.
pub fn respawn_counts(rerelease: bool, spawnflags: i32) -> bool {
    !rerelease || (spawnflags & SPAWNFLAG_DO_NOT_COUNT) == 0
}

/// `resumeMonster` schedule delay: classic 0.1 s, rerelease one frame.
pub fn resume_delay(rerelease: bool, frame_seconds: f64) -> f64 {
    if rerelease {
        frame_seconds
    } else {
        CLASSIC_THINK
    }
}

/// `spawnInfantryDriver` turret alias gate.
pub fn spawn_driver_plan() -> (&'static str, f64, f64) {
    (TURRET_DRIVER, TURRET_GIB, TURRET_VIEW_HEIGHT)
}

/// `triggerSpawn` ninja-bit lane: spawnflags &2 clears on trigger.
pub fn trigger_clears_bit(spawnflags: i32) -> i32 {
    spawnflags & !SPAWNFLAG_TRIGGER
}

/// `notePowerArmor` stamp: 0.2 s headroom.
pub fn note_power_armor_until(now: f64) -> f64 {
    power_armor_deadline(now)
}

/// `setRoute` pause: a null goal or a future pause keeps the stand.
pub fn route_keeps_stand(goal_none: bool, pause_until: f64, now: f64) -> bool {
    goal_none || pause_until > now
}

/// `touchPathCorner` wait pause.
pub fn touch_path_pause(wait: f64, now: f64, next_exists: bool) -> f64 {
    path_wait_pause(wait, now, next_exists)
}

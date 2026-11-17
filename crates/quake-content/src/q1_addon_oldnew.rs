// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 addon final-boss kernels. Pure core of
//! `src/content/q1/addons/monsters/bosses/oldnew.ts`,
//! `oldnew-projectiles.ts`, `final.ts`.

fn f(value: f64) -> f64 {
    f32::from_le_bytes((value as f32).to_le_bytes()) as f64
}

/// Old/new boss health.
pub const OLDNEW_HEALTH: usize = 12000;
/// Final boss health.
pub const FINAL_HEALTH: usize = 12000;
/// Phase thresholds.
pub const PHASE_THRESHOLDS: [f64; 3] = [0.75, 0.5, 0.25];
/// Next boss phase when health falls below the current phase's threshold.
pub fn boss_phase(phase: i32, health: f64, max_health: f64) -> i32 {
    let fraction = health / max_health;
    match phase {
        1 if fraction < 0.75 => 2,
        2 if fraction < 0.5 => 3,
        3 if fraction < 0.25 => 4,
        _ => phase,
    }
}
/// Autogun allowed: count <= phase+2 and skill+1.
pub fn autogun_allowed(count: i32, phase: i32, skill: i32) -> bool {
    count <= phase + 2 && skill != 0 && count <= skill + 1
}
/// Gib speed: 800 + (rand*2-1)*200.
pub fn gib_speed(rand: f64) -> f64 {
    800.0 + (rand * 2.0 - 1.0) * 200.0
}
/// Gib lifetime: 10 + rand*10.
pub fn gib_lifetime(rand: f64) -> f64 {
    10.0 + rand * 10.0
}
/// Projectile damage.
pub const BOSS_SHOT_DAMAGE: usize = 18;
/// Vortex damage.
pub const VORTEX_DAMAGE: usize = 50000;
/// Final idle face chance.
pub const FINAL_IDLE_CHANCE: f64 = 0.02;
/// Final spiral count.
pub const FINAL_SPIRAL_COUNT: usize = 50;
/// Spike speed ladder.
pub fn final_spike_speed(skill: i32) -> f64 {
    if skill > 2 {
        500.0
    } else if skill > 0 {
        450.0
    } else {
        400.0
    }
}
/// Spike count: floor(rand*6+0.5).
pub fn final_spike_count(rand: f64) -> i32 {
    (rand * 6.0 + 0.5).floor() as i32
}
/// Bullet count by skill.
pub fn final_bullet_count(skill: i32) -> usize {
    match skill {
        0 => 4,
        1 => 8,
        3 => 15,
        _ => 11,
    }
}
/// Damage roll: (r1+r2+r3)*40.
pub fn final_damage(r1: f64, r2: f64, r3: f64) -> f64 {
    f((r1 + r2 + r3) * 40.0)
}

#[cfg(test)]
mod q1_addon_oldnew_tests {
    use super::*;

    #[test]
    fn oldnew() {
        assert_eq!(OLDNEW_HEALTH, 12000);
        assert_eq!(FINAL_HEALTH, 12000);
        assert_eq!(PHASE_THRESHOLDS, [0.75, 0.5, 0.25]);
        assert_eq!(boss_phase(1, 10000.0, 12000.0), 1);
        assert_eq!(boss_phase(1, 8000.0, 12000.0), 2);
        assert_eq!(boss_phase(2, 5000.0, 12000.0), 3);
        assert_eq!(boss_phase(3, 100.0, 12000.0), 4);
        assert_eq!(boss_phase(3, 8000.0, 12000.0), 3);
        assert!(autogun_allowed(3, 1, 2));
        assert!(!autogun_allowed(4, 1, 2));
        assert!(!autogun_allowed(1, 5, 0));
        assert!(!autogun_allowed(3, 5, 1));
        assert_eq!(gib_speed(0.5), 800.0);
        assert_eq!(gib_speed(1.0), 1000.0);
        assert_eq!(gib_lifetime(0.0), 10.0);
        assert_eq!(BOSS_SHOT_DAMAGE, 18);
        assert_eq!(VORTEX_DAMAGE, 50000);
    }

    #[test]
    fn final_boss() {
        assert_eq!(FINAL_IDLE_CHANCE, 0.02);
        assert_eq!(FINAL_SPIRAL_COUNT, 50);
        assert_eq!(final_spike_speed(3), 500.0);
        assert_eq!(final_spike_speed(1), 450.0);
        assert_eq!(final_spike_speed(0), 400.0);
        assert_eq!(final_spike_count(0.0), 0);
        assert_eq!(final_spike_count(0.99), 6);
        assert_eq!(final_bullet_count(0), 4);
        assert_eq!(final_bullet_count(1), 8);
        assert_eq!(final_bullet_count(2), 11);
        assert_eq!(final_bullet_count(3), 15);
        assert_eq!(final_damage(1.0, 1.0, 1.0), 120.0);
    }
}

// ---- Old/new children (`monsters/bosses/oldnew-children.ts` helpers) ----

use std::sync::Arc;

use crate::q1_callbacks::Q1CallbackHandlers;

/// Spammer angular offsets (`spammer_think`).
pub const SPAMMER_OFFSETS: [i64; 13] = [0, 1, -3, 2, -2, 3, -1, 4, 2, -1, -3, 2, -4];

/// Blast spiral side (`blast`): `cos(count * 15) * 0.5 * aflag`.
pub fn blast_swing(count: f64, aflag: f64) -> f64 {
    crate::q1_addon_kernels::qc_cos(count * 15.0) * 0.5 * aflag
}

/// Spammer offset at a count, or None past the volley.
pub fn spammer_offset(count: usize) -> Option<i64> {
    SPAMMER_OFFSETS.get(count).copied()
}

/// Register blast/vortex/spammer/swipe thinks for old/new children.
pub fn register_oldnew_children_rest(game: &mut crate::q1_entity_services::Q1EntityServices) -> Result<(), String> {
    for name in ["blast", "vortex_think_alt"] {
        game.named.register(
            &format!("{}:{}", crate::q1_addon_boss_runtime::OLDNEW_PREFIX.trim_end_matches(':'), name),
            {
                let mut handlers = Q1CallbackHandlers::none();
                let name_owned = name.to_string();
                handlers.action = Some(Arc::new(move |game, token| {
                    let count = game.entity(token).map(|e| e.count).unwrap_or(0.0);
                    if let Some(actor) = game.entity_mut(token) {
                        actor.count = count + 1.0;
                        if actor.count > 72.0 {
                            let world = game.world_token.unwrap_or(token);
                            let _ = game.damage(token, world, Some(world), 500.0, "bullet");
                        }
                    }
                    crate::q1_addon_boss_runtime::boss_later(game, token, &name_owned, 0.2);
                    Ok(())
                }));
                handlers
            },
        )?;
    }
    game.named.register(
        &format!("{}blast_touch", crate::q1_addon_boss_runtime::OLDNEW_PREFIX),
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.touch = Some(Arc::new(|game, token, other, _normal| {
                if Some(other) == game.world_token {
                    game.remove(token)?;
                    return Ok(());
                }
                if game.classname(other) == "sphere" || game.entity(token).and_then(|e| e.owner) == Some(other) {
                    return Ok(());
                }
                if game.classname(other) == "monster_oldone_new" {
                    game.remove(token)?;
                    return Ok(());
                }
                if game.entity(other).map(|e| e.solid.as_str()) == Some("trigger") {
                    return Ok(());
                }
                if game.host.health_of(other) != 0.0 {
                    let _ = game.damage(other, token, game.entity(token).and_then(|e| e.owner), 15.0, "bullet");
                }
                game.remove(token)
            }));
            handlers
        },
    )?;
    game.named.register(
        &format!("{}spammer_think", crate::q1_addon_boss_runtime::OLDNEW_PREFIX),
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.action = Some(Arc::new(|game, token| {
                let count = game.entity(token).map(|e| e.count).unwrap_or(0.0) as usize;
                if spammer_offset(count).is_none() {
                    game.remove(token)?;
                    return Ok(());
                }
                if let Some(actor) = game.entity_mut(token) {
                    actor.count = count as f64 + 1.0;
                }
                crate::q1_addon_boss_runtime::boss_later(game, token, "spammer_think", 0.1);
                Ok(())
            }));
            handlers
        },
    )?;
    Ok(())
}

#[cfg(test)]
mod q1_addon_oldnew_children_tests {
    use super::*;

    #[test]
    fn swing_and_offsets() {
        assert_eq!(spammer_offset(0), Some(0));
        assert_eq!(spammer_offset(4), Some(-2));
        assert_eq!(spammer_offset(13), None);
        assert!(blast_swing(0.0, 1.0).abs() - 0.5 < 1e-6);
    }

    #[test]
    fn register_rest() {
        let mut game = crate::q1_entity_services::Q1EntityServices::default();
        register_oldnew_children_rest(&mut game).unwrap();
        assert!(game.named.contains("mg3:bosses:blast"));
    }
}

// ---- Vector helpers (TS `normalize` maps the zero vector to itself) ----

fn vadd(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn vsub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn vscale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn vlen(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}
fn vnorm(a: [f64; 3]) -> [f64; 3] {
    let magnitude = vlen(a);
    if magnitude == 0.0 { [0.0, 0.0, 0.0] } else { vscale(a, 1.0 / magnitude) }
}
fn vdot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn vcross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
/// `flatDot` (`oldnew-projectiles.ts`): dot of the z-flattened,
/// normalized vectors.
pub fn flat_dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    vdot(vnorm([a[0], a[1], 0.0]), vnorm([b[0], b[1], 0.0]))
}

// ---- Old/new boss live remainder (`monsters/bosses/oldnew.ts`) ----

/// Old/new callback prefix (`mg3:oldnew`, distinct from the children
/// prefix `mg3:bosses:`).
pub const OLDNEW_CALLBACK_PREFIX: &str = "mg3:oldnew";
/// Old/new spec bounds.
pub const OLDNEW_BOUNDS_MIN: [f64; 3] = [-128.0, -128.0, -24.0];
/// Old/new spec bounds.
pub const OLDNEW_BOUNDS_MAX: [f64; 3] = [128.0, 128.0, 256.0];
/// Old/new model set at spawn.
pub const OLDNEW_MODEL: &str = "progs/oldone.mdl";
/// Old/new `yawSpeed` at spawn.
pub const OLDNEW_YAW_SPEED: f64 = 10.0;
/// Old/new `movementFlags` at spawn.
pub const OLDNEW_MOVEMENT_FLAGS: i64 = 32;
/// Old/new `view_ofs` z at spawn.
pub const OLDNEW_VIEW_OFS_Z: f64 = 24.0;
/// Old/new spawn `delay(0.1)` before the first frame runs.
pub const OLDNEW_SPAWN_DELAY: f64 = 0.1;
/// Spawn bounds: spawnflags bit 128 shrinks to the point hull
/// `(1,1,-24)-(1,1,0)`, else the spec bounds.
pub fn oldnew_spawn_bounds(spawnflags: i64) -> ([f64; 3], [f64; 3]) {
    if spawnflags & 128 != 0 {
        ([1.0, 1.0, -24.0], [1.0, 1.0, 0.0])
    } else {
        (OLDNEW_BOUNDS_MIN, OLDNEW_BOUNDS_MAX)
    }
}
/// Pain is ignored while `boss_immune !== 0` (after `retaliate`, which
/// always runs first and is not modeled here).
pub fn oldnew_pain_ignored(boss_immune: f64) -> bool {
    boss_immune != 0.0
}
/// Outcome of one `pain` call. `phase` is the phase to store; when
/// `triggered` the caller sets `boss_immune` 1, plays `orb/orb_pain.wav`,
/// sets `painFinished = time + 2.1` and plays `oldnew_thrash1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OldnewPainStep {
    /// Phase after the sequential cascade.
    pub phase: i32,
    /// Any step fired this call.
    pub triggered: bool,
    /// The 1->2 step fired: `spawnEye` runs.
    pub spawn_eye: bool,
    /// `wave("wave1")` runs (1->2 step).
    pub wave1: bool,
    /// `wave("wave2")` runs (2->3 and/or 3->4 step).
    pub wave2: bool,
}
/// `pain` phase cascade. The steps run sequentially in one call, so a
/// deep health drop advances several phases (and fires several waves)
/// at once; phase 0 always triggers into phase 1. Caller gates with
/// `oldnew_pain_ignored` first. Unlike `boss_phase` above (single-step
/// kernel kept for its existing callers), this is the full TS ladder.
pub fn oldnew_pain_step(phase: i32, health: f64, max_health: f64) -> OldnewPainStep {
    let mut step = OldnewPainStep { phase, triggered: false, spawn_eye: false, wave1: false, wave2: false };
    if step.phase == 0 {
        step.triggered = true;
        step.phase = 1;
    }
    if step.phase == 1 && health < max_health * 0.75 {
        step.triggered = true;
        step.phase = 2;
        step.spawn_eye = true;
        step.wave1 = true;
    }
    if step.phase == 2 && health < max_health * 0.5 {
        step.triggered = true;
        step.phase = 3;
        step.wave2 = true;
    }
    if step.phase == 3 && health < max_health * 0.25 {
        step.triggered = true;
        step.phase = 4;
        step.wave2 = true;
    }
    step
}
/// `painFinished` after a triggered pain: `time + 2.1`.
pub fn oldnew_pain_finished(now: f64) -> f64 {
    now + 2.1
}
/// `wave` is a no-op when the named field reads empty; otherwise the
/// caller swaps `target` to it, fires `useTargets`, and restores it.
pub fn oldnew_wave_fires(wave_target: &str) -> bool {
    !wave_target.is_empty()
}
/// Sphere-manager `maximum` on `die` / `oldnew_thrash14`: the current
/// `boss_phase` on nightmare (`skill > 2`), else 1.
pub fn oldnew_sphere_manager_maximum(skill: i32, boss_phase: f64) -> f64 {
    if skill > 2 { boss_phase } else { 1.0 }
}
/// What one `attack` call spawns.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OldnewAttackSpawn {
    /// Nothing: immune, or a phase/count pair with no table entry.
    None,
    /// `spawnSphereChunkManager` with this `maximum` (`cnt` cap).
    SphereChunk(i32),
    /// `spawnSpammer`.
    Spammer,
    /// `spawnSwiper`.
    Swiper,
    /// `spawnVortex`.
    Vortex,
    /// `spawnBlaster` (both armed eyes).
    Blaster,
    /// `spawnEye`.
    Eye,
}
/// Outcome of one `attack` call: the spawn plus the `count`/`cnt`
/// values to store. While immune both counters are returned unchanged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OldnewAttackStep {
    /// The child/manager to spawn, if any.
    pub spawn: OldnewAttackSpawn,
    /// Rotation counter after the call.
    pub count: i32,
    /// Every-third-attack counter after the call.
    pub cnt: i32,
}
/// `attack` dispatch. Two of every three attacks are sphere chunks
/// (`phase <= 3 ? 1 : 2`); the third rotates through the phase table
/// and only that branch advances/wraps `count` (wrap above 1/2/3 for
/// phases 1/2/other). `cnt` increments on every non-immune call.
pub fn oldnew_attack_step(boss_immune: f64, phase: i32, count: i32, cnt: i32) -> OldnewAttackStep {
    if boss_immune != 0.0 {
        return OldnewAttackStep { spawn: OldnewAttackSpawn::None, count, cnt };
    }
    let (spawn, next_count) = if cnt % 3 != 0 {
        (OldnewAttackSpawn::SphereChunk(if phase <= 3 { 1 } else { 2 }), count)
    } else if phase == 0 {
        (OldnewAttackSpawn::SphereChunk(1), count)
    } else {
        let spawn = match (phase, count) {
            (1, 0) => OldnewAttackSpawn::Spammer,
            (1, 1) => OldnewAttackSpawn::Swiper,
            (2, 0) => OldnewAttackSpawn::Vortex,
            (2, 1) => OldnewAttackSpawn::Swiper,
            (2, 2) => OldnewAttackSpawn::Spammer,
            (3, 0) => OldnewAttackSpawn::Blaster,
            (3, 1..=3) => OldnewAttackSpawn::Swiper,
            (4.., 0) => OldnewAttackSpawn::Spammer,
            (4.., 1) => OldnewAttackSpawn::Eye,
            (4.., 2) => OldnewAttackSpawn::Swiper,
            (4.., 3) => OldnewAttackSpawn::Blaster,
            _ => OldnewAttackSpawn::None,
        };
        let advanced = count + 1;
        let limit = if phase == 1 { 1 } else if phase == 2 { 2 } else { 3 };
        (spawn, if advanced > limit { 0 } else { advanced })
    };
    OldnewAttackStep { spawn, count: next_count, cnt: cnt + 1 }
}
/// Full `autoGun` method gate: immune, phase cap, and skill cap
/// (`autogun_allowed` above covers the count/phase/skill half).
pub fn oldnew_auto_gun_gate(boss_immune: f64, count: i32, phase: i32, skill: i32) -> bool {
    boss_immune == 0.0 && autogun_allowed(count, phase, skill)
}
/// `autoGun` muzzle: `origin + (0,0,80) + right * (side * 64)`, with
/// `weapons/spike2.wav` on the weapon channel.
pub fn oldnew_auto_gun_origin(origin: [f64; 3], right: [f64; 3], side: f64) -> [f64; 3] {
    vadd(vadd(origin, [0.0, 0.0, 80.0]), vscale(right, side * 64.0))
}
/// Walk-frame `autoGun(side, offset, count)` calls (prefix optional).
/// Every listed frame also faces the enemy first.
pub fn oldnew_walk_auto_gun(action: &str) -> Option<(i32, f64, i32)> {
    match action.strip_prefix("oldnew:").unwrap_or(action) {
        "oldnew_walk21" => Some((1, 0.05, 1)),
        "oldnew_walk22" => Some((1, 0.0, 2)),
        "oldnew_walk23" => Some((1, -0.05, 3)),
        "oldnew_walk24" => Some((1, -0.1, 4)),
        "oldnew_walk25" => Some((1, -0.15, 5)),
        "oldnew_walk36" => Some((-1, -0.05, 1)),
        "oldnew_walk37" => Some((-1, 0.0, 2)),
        "oldnew_walk38" => Some((-1, 0.05, 3)),
        "oldnew_walk39" => Some((-1, 0.1, 4)),
        "oldnew_walk40" => Some((-1, 0.15, 5)),
        _ => None,
    }
}
/// Walk frames that also call `spawnShubZombie` (`walk23` before its
/// autogun shot, `walk45` alone).
pub fn oldnew_walk_spawns_szombie(action: &str) -> bool {
    matches!(action.strip_prefix("oldnew:").unwrap_or(action), "oldnew_walk23" | "oldnew_walk45")
}
/// `oldnew_death15`: `cnt` increments and the death sequence loops
/// back to `oldnew_death1` unless the new `cnt` is exactly 3.
/// Returns (new cnt, loops).
pub fn oldnew_death15(cnt: f64) -> (f64, bool) {
    let next = cnt + 1.0;
    (next, next != 3.0)
}
/// `oldnew_death16..19` lightstyle-0 patterns.
pub fn oldnew_death_lightstyle(action: &str) -> Option<&'static str> {
    match action.strip_prefix("oldnew:").unwrap_or(action) {
        "oldnew_death16" => Some("g"),
        "oldnew_death17" => Some("c"),
        "oldnew_death18" => Some("b"),
        "oldnew_death19" => Some("a"),
        _ => None,
    }
}
/// `finish` gate: outside coop, a missing or dead first player sends
/// the boss back to `oldnew_idle1` instead of bursting. `None` is a
/// missing first player.
pub fn oldnew_finish_replays_idle(coop: bool, first_player_health: Option<f64>) -> bool {
    !coop && first_player_health.map(|health| health <= 0.0).unwrap_or(true)
}
/// Finish/death gibs are thrown only for upper-hemisphere points.
pub fn oldnew_gib_thrown(point: [f64; 3]) -> bool {
    point[2] > 0.0
}
/// Finish gib origin: `origin + point * 64 + (0,0,48)`; the point
/// itself is the throw direction.
pub fn oldnew_gib_origin(origin: [f64; 3], point: [f64; 3]) -> [f64; 3] {
    vadd(vadd(origin, vscale(point, 64.0)), [0.0, 0.0, 48.0])
}
/// Music track emitted by `finish` (also the loop track).
pub const OLDNEW_FINISH_MUSIC_TRACK: i64 = 3;
/// Lightstyle-0 pattern emitted by `finish`.
pub const OLDNEW_FINISH_LIGHTSTYLE: &str = "m";
/// `oldnewCredits` intermission text; travel begins at `start`.
pub const OLDNEW_CREDITS_INTERMISSION: &str = "$map_dopa_endtext_final";
/// `oldnewCredits` destination map.
pub const OLDNEW_CREDITS_MAP: &str = "start";
/// `throwGibVector` gib model thirds: <0.3 gib1, <0.6 gib2, else gib3.
pub fn gib_model(rand: f64) -> &'static str {
    if rand < 0.3 { "progs/gib1.mdl" } else if rand < 0.6 { "progs/gib2.mdl" } else { "progs/gib3.mdl" }
}
/// `throwGibVector` velocity: `direction * gib_speed` (the direction
/// is used as passed, not renormalized).
pub fn gib_velocity(direction: [f64; 3], rand: f64) -> [f64; 3] {
    vscale(direction, gib_speed(rand))
}
/// `throwGibVector` angular velocity: `random * 600` per axis,
/// rolled x, y, z in order. Movement `bounce`, solid `none`.
pub fn gib_angular(rand_x: f64, rand_y: f64, rand_z: f64) -> [f64; 3] {
    [rand_x * 600.0, rand_y * 600.0, rand_z * 600.0]
}
/// `registerOldnew` damage gate (`mg3:oldone` `beforeHealth`): health
/// damage passes unless the target is the old/new boss with
/// `boss_immune` exactly 1 (sic: not merely nonzero).
pub fn oldnew_damage_allowed(classname: &str, boss_immune: f64) -> bool {
    classname != "monster_oldone_new" || boss_immune != 1.0
}

// ---- Projectiles / sphere managers (`monsters/bosses/oldnew-projectiles.ts`) ----

/// `spawnSphereManager` `aflag`: `flatDot(right, cross(direction, up)) > 1`
/// (sic: a flat dot of normalized vectors exceeds 1 only through
/// rounding). `direction` is the flat-normalized source-to-enemy
/// vector; `right` is from the source angles basis.
pub fn sphere_manager_aflag(right: [f64; 3], direction: [f64; 3]) -> f64 {
    if flat_dot(right, vcross(direction, [0.0, 0.0, 1.0])) > 1.0 { 1.0 } else { 0.0 }
}
/// Sphere-manager first `actual_sphere` delay.
pub const ACTUAL_SPHERE_FIRST_DELAY: f64 = 0.1;
/// `actual_sphere` reschedule delay between volleys.
pub const ACTUAL_SPHERE_DELAY: f64 = 0.8;
/// Missiles per `actual_sphere` volley (the sphere-point table size).
pub const ACTUAL_SPHERE_COUNT: usize = 100;
/// `actual_sphere` aim: `forward * 0.65 + normalize(point) * 0.35`
/// (not renormalized; the velocity scales this blend directly).
pub fn actual_sphere_aim(forward: [f64; 3], point: [f64; 3]) -> [f64; 3] {
    vadd(vscale(forward, 0.65), vscale(vnorm(point), 0.35))
}
/// `actual_sphere` missile origin: `origin + (0,0,32) + point * 32`
/// (the raw table point, unlike the normalized aim blend).
pub fn actual_sphere_origin(origin: [f64; 3], point: [f64; 3]) -> [f64; 3] {
    vadd(vadd(origin, [0.0, 0.0, 32.0]), vscale(point, 32.0))
}
/// `actual_sphere` missile velocity: `aim * 800`, model
/// `progs/rogue/sphere.mdl`, damage `BOSS_SHOT_DAMAGE`.
pub fn actual_sphere_velocity(aim: [f64; 3]) -> [f64; 3] {
    vscale(aim, 800.0)
}
/// Charged `actual_sphere` missile (`effects = 64`) every fifth shot.
pub fn actual_sphere_is_charged(index: usize) -> bool {
    index % 5 == 0
}
/// `actual_sphere` tail: `count` decrements, the manager is removed
/// at `<= 0`, else it reschedules and yaws by `actual_sphere_yaw_step`.
/// Returns (new count, removed).
pub fn actual_sphere_tail(count: f64) -> (f64, bool) {
    let next = count - 1.0;
    (next, next <= 0.0)
}
/// `actual_sphere` yaw step between volleys: +20 with `aflag`, else -20.
pub fn actual_sphere_yaw_step(aflag: f64) -> f64 {
    if aflag != 0.0 { 20.0 } else { -20.0 }
}
/// `spawn_sphere` columns per row: the middle row (`y === 0`) fires
/// 44, the outer rows 45, at 8-degree yaw steps. Rows run y -1, 0, 1.
pub fn spawn_sphere_columns(row_y: i32) -> i32 {
    if row_y == 0 { 44 } else { 45 }
}
/// Fan yaw step shared by `spawn_sphere` and `sphere_chunk`.
pub const SPHERE_FAN_YAW_STEP: f64 = 8.0;
/// `spawn_sphere` exclusion: a column is skipped when its forward is
/// within `|flatDot| >= 0.9` of the initial forward or initial right.
pub fn spawn_sphere_excluded(forward: [f64; 3], excluded_forward: [f64; 3], excluded_right: [f64; 3]) -> bool {
    flat_dot(forward, excluded_forward).abs() >= 0.9 || flat_dot(forward, excluded_right).abs() >= 0.9
}
/// `spawn_sphere` missile origin:
/// `origin + forward * 64 + up * (y * 16) + (0,0,24)`.
pub fn spawn_sphere_origin(origin: [f64; 3], forward: [f64; 3], up: [f64; 3], row_y: i32) -> [f64; 3] {
    vadd(vadd(vadd(origin, vscale(forward, 64.0)), vscale(up, row_y as f64 * 16.0)), [0.0, 0.0, 24.0])
}
/// Fan missile velocity (`spawn_sphere` / `sphere_chunk`):
/// `normalize(forward) * 400`, model `progs/diamond.mdl`, angular
/// velocity `(0,0,-100)`. The `launchSpike` direction argument is
/// `forward * 200` before this velocity override.
pub fn sphere_fan_velocity(forward: [f64; 3]) -> [f64; 3] {
    vscale(vnorm(forward), 400.0)
}
/// Fan missile angular velocity.
pub const SPHERE_FAN_ANGULAR: [f64; 3] = [0.0, 0.0, -100.0];
/// Charged `spawn_sphere` missile: top row (`y === -1`), even column.
pub fn spawn_sphere_is_charged(row_y: i32, column_x: i32) -> bool {
    row_y == -1 && column_x % 2 == 0
}
/// Yaw added after each `spawn_sphere` row.
pub const SPAWN_SPHERE_ROW_YAW: f64 = 4.0;
/// `spawn_sphere` closing yaw: `aflag * wait` (`wait` is the chunk
/// manager's 22.5 field; plain sphere managers leave it 0).
pub fn spawn_sphere_closing_yaw(aflag: f64, wait: f64) -> f64 {
    aflag * wait
}
/// `spawn_sphere` tail. TS reschedules at `entity.delay` BEFORE this
/// check, so a finished manager is still scheduled once more and then
/// removed; finishing also clears the owner's `boss_immune`.
/// Returns (new count, finished).
pub fn spawn_sphere_tail(count: f64, cnt: f64) -> (f64, bool) {
    let next = count + 1.0;
    (next, next > cnt)
}
/// `sphere_chunk` rows run y -1, 0 only, always 45 columns.
pub const SPHERE_CHUNK_COLUMNS: i32 = 45;
/// `sphere_chunk` keeps a column only when it faces the attack
/// direction (`flatDot > 0.5`) and is not within `flatDot > 0.985` of
/// either excluded edge (attack yaw +/- 22.5 degrees).
pub fn sphere_chunk_keeps(forward: [f64; 3], attack: [f64; 3], excluded_a: [f64; 3], excluded_b: [f64; 3]) -> bool {
    flat_dot(forward, attack) > 0.5 && flat_dot(forward, excluded_a) <= 0.985 && flat_dot(forward, excluded_b) <= 0.985
}
/// `sphere_chunk` excluded-edge yaw offsets from the attack yaw.
pub const SPHERE_CHUNK_EXCLUDED_YAW: f64 = 22.5;
/// `sphere_chunk` missile origin: like `spawn_sphere_origin` but the
/// z lift is 8, not 24.
pub fn sphere_chunk_origin(origin: [f64; 3], forward: [f64; 3], up: [f64; 3], row_y: i32) -> [f64; 3] {
    vadd(vadd(vadd(origin, vscale(forward, 64.0)), vscale(up, row_y as f64 * 16.0)), [0.0, 0.0, 8.0])
}
/// Charged `sphere_chunk` missile: bottom row (`y === 0`), even column.
pub fn sphere_chunk_is_charged(row_y: i32, column_x: i32) -> bool {
    row_y == 0 && column_x % 2 == 0
}
/// `sphere_chunk` tail: `count` increments and the manager is removed
/// above `cnt`. TS never reschedules here, so an unfinished manager
/// simply stops after this one volley. Returns (new count, removed).
pub fn sphere_chunk_tail(count: f64, cnt: f64) -> (f64, bool) {
    let next = count + 1.0;
    (next, next > cnt)
}
/// `spawnSphereChunkManager` `wait` field.
pub const SPHERE_CHUNK_WAIT: f64 = 22.5;
/// `spawnSphereChunkManager` `delay` field.
pub const SPHERE_CHUNK_DELAY: f64 = 0.8;
/// `spawnSphereChunkManager` `aflag` field.
pub const SPHERE_CHUNK_AFLAG: f64 = 1.0;
/// `autoGun` projectile direction: `normalize(target - origin)`, then
/// for a nonzero `offset` blended as
/// `cross(dir, up) * offset + dir * (1 - |offset|)` and NOT
/// renormalized. A missing player reads as the zero target.
pub fn auto_gun_direction(target: [f64; 3], origin: [f64; 3], offset: f64) -> [f64; 3] {
    let direction = vnorm(vsub(target, origin));
    if offset != 0.0 {
        vadd(vscale(vcross(direction, [0.0, 0.0, 1.0]), offset), vscale(direction, 1.0 - offset.abs()))
    } else {
        direction
    }
}
/// `autoGun` shot speed: 600 straight (`offset === 0`), else 800.
/// Model `progs/rogue/sphere.mdl`, effects 64.
pub fn auto_gun_shot_speed(offset: f64) -> f64 {
    if offset == 0.0 { 600.0 } else { 800.0 }
}
/// `autoGun` shot velocity: the blended direction times the speed.
pub fn auto_gun_velocity(direction: [f64; 3], offset: f64) -> [f64; 3] {
    vscale(direction, auto_gun_shot_speed(offset))
}
/// Charged-shot effects value shared by the sphere/autogun/blast shots.
pub const BOSS_SHOT_EFFECTS: i64 = 64;
/// `spawnBossTeledeath` bounds: the owner hull expanded by 1 per side.
pub fn teledeath_bounds(bounds_min: [f64; 3], bounds_max: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    (vsub(bounds_min, [1.0, 1.0, 1.0]), vadd(bounds_max, [1.0, 1.0, 1.0]))
}
/// `spawnBossTeledeath` `SUB_Remove` delay; it also sets
/// `forceRetouch = TELEDEATH_FORCE_RETOUCH`.
pub const TELEDEATH_REMOVE_DELAY: f64 = 0.2;
/// `forceRetouch` value stamped by `spawnBossTeledeath`.
pub const TELEDEATH_FORCE_RETOUCH: i64 = 2;
/// `sphere_mis_touch` outcomes, in TS branch order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SphereMisTouch {
    /// Touched its owner, or a trigger solid: passes through.
    PassThrough,
    /// Child/eye/szombie other, sky contents, or a plain
    /// non-damageable hit: removed with no damage.
    RemoveSilent,
    /// Damageable other: `BOSS_SHOT_DAMAGE`, removed.
    DamageAndRemove,
}
/// `sphere_mis_touch` decision. `can_take_damage` is the TS combat
/// read `canTakeDamage === true`; a missing other passes `""` solids.
pub fn sphere_mis_touch(is_owner: bool, other_classname: &str, other_solid: &str, contents_is_sky: bool, can_take_damage: bool) -> SphereMisTouch {
    if is_owner {
        SphereMisTouch::PassThrough
    } else if other_classname == "oldnew_child" || other_classname == "oldnew_eye" || other_classname == "monster_szombie" {
        SphereMisTouch::RemoveSilent
    } else if other_solid == "trigger" {
        SphereMisTouch::PassThrough
    } else if contents_is_sky {
        SphereMisTouch::RemoveSilent
    } else if can_take_damage {
        SphereMisTouch::DamageAndRemove
    } else {
        SphereMisTouch::RemoveSilent
    }
}
/// Who `tdeath_boss_touch` damages for `VORTEX_DAMAGE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TdeathDamage {
    /// Nobody: owner touch, or a healthless other outside the branch.
    None,
    /// The teledeath owner (player/boss other, non-player owner).
    Owner,
    /// The touched actor.
    Other,
}
/// Outcome of `tdeath_boss_touch`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TdeathOutcome {
    /// An invulnerable player/boss other renames the teledeath to
    /// `teledeath2` before any damage decision.
    pub mark_teledeath2: bool,
    /// The damage victim, if any.
    pub damage: TdeathDamage,
}
/// `tdeath_boss_touch` decision. `other_invulnerable` is the TS check
/// `invulnerability powerup time > time`, only consulted for a player
/// or `monster_oldone_new` other; `other_has_health` is
/// `health(other) !== 0`.
pub fn tdeath_boss_touch(is_owner: bool, other_is_player: bool, other_classname: &str, other_invulnerable: bool, has_owner: bool, owner_is_player: bool, other_has_health: bool) -> TdeathOutcome {
    if is_owner {
        return TdeathOutcome { mark_teledeath2: false, damage: TdeathDamage::None };
    }
    let mut mark_teledeath2 = false;
    if other_is_player || other_classname == "monster_oldone_new" {
        mark_teledeath2 = other_invulnerable;
        if !owner_is_player {
            return TdeathOutcome { mark_teledeath2, damage: if has_owner { TdeathDamage::Owner } else { TdeathDamage::None } };
        }
    }
    TdeathOutcome { mark_teledeath2, damage: if other_has_health { TdeathDamage::Other } else { TdeathDamage::None } }
}

// ---- Summoned children (`monsters/bosses/oldnew-children.ts`) ----

/// Large hull shared by the eye and the armed eyes.
pub const OLDNEW_CHILD_BOUNDS_MIN: [f64; 3] = [-32.0, -32.0, -24.0];
/// Large hull shared by the eye and the armed eyes.
pub const OLDNEW_CHILD_BOUNDS_MAX: [f64; 3] = [32.0, 32.0, 64.0];
/// Eye/armed-eye model.
pub const OLDNEW_EYE_MODEL: &str = "progs/teleporter_eye.mdl";
/// `spawnSpammer` first `spammer_think` delay.
pub const SPAMMER_FIRST_DELAY: f64 = 0.1;
/// `spawnSwiper` first `oldnew_swipe` delay; the swiper copies the
/// owner's angles and `aflag`, plays `weapons/lstart.wav` on the
/// owner, then the owner's `aflag` toggles (see below).
pub const SWIPER_FIRST_DELAY: f64 = 0.025;
/// Owner `aflag` after `spawnSwiper`: `1 - aflag`.
pub fn swiper_owner_aflag_after(aflag: f64) -> f64 {
    1.0 - aflag
}
/// `spawnEye` origin: `owner origin + (0,0,300)`, with teleport fog.
pub fn eye_origin(owner_origin: [f64; 3]) -> [f64; 3] {
    vadd(owner_origin, [0.0, 0.0, 300.0])
}
/// `spawnEye` health (also `maxHealth`); solid `slidebox`, movement
/// `fly`, first `eye_chase` at `EYE_FIRST_DELAY`.
pub const EYE_HEALTH: f64 = 300.0;
/// `spawnEye` initial `speed` field.
pub const EYE_SPEED: f64 = 100.0;
/// `spawnEye` first chase delay.
pub const EYE_FIRST_DELAY: f64 = 0.1;
/// Armed-eye origin (`armedEye`):
/// `origin + right * (offset * 300) + up * 80 + forward * 200`, basis
/// from the owner angles. Spawns a boss teledeath at the same origin.
pub fn armed_eye_origin(owner_origin: [f64; 3], forward: [f64; 3], right: [f64; 3], up: [f64; 3], offset: f64) -> [f64; 3] {
    vadd(vadd(vadd(owner_origin, vscale(right, offset * 300.0)), vscale(up, 80.0)), vscale(forward, 200.0))
}
/// Armed-eye health (also `maxHealth`); movement `step`, effects 64,
/// and it counts toward `totalMonsters`.
pub const ARMED_EYE_HEALTH: f64 = 120.0;
/// Armed-eye `movementFlags` (the `eye_die` counted-kill bit 32 plus 1).
pub const ARMED_EYE_MOVEMENT_FLAGS: i64 = 33;
/// `spawnBlaster` armed-eye offsets, in spawn order.
pub const BLASTER_OFFSETS: [f64; 2] = [1.0, -1.0];
/// `spawnBlaster` per-eye `damage` field: `-offset` (its `aflag` is
/// `offset`, its armed think is `blast`).
pub fn blaster_damage(offset: f64) -> f64 {
    -offset
}
/// Armed-eye warm-up before `blast` / `vortex_think_alt` first fires.
pub const ARMED_EYE_FIRST_DELAY: f64 = 2.0;
/// `spawnVortex` side and the owner's toggled `ammo_cells`: the side
/// is +1 while `ammo_cells !== 0`, else -1, and the owner field flips
/// to `1 - ammo_cells`. Returns (side/aflag, new owner ammo_cells).
pub fn vortex_side(owner_ammo_cells: f64) -> (f64, f64) {
    (if owner_ammo_cells != 0.0 { 1.0 } else { -1.0 }, 1.0 - owner_ammo_cells)
}
/// `eye_die` counts a monster kill (and fires targets with the eye's
/// enemy set to the attacker) only while movement flag 32 is set;
/// either way a colored explosion fires and the eye is removed.
pub fn eye_die_counts_kill(movement_flags: i64) -> bool {
    movement_flags & 32 != 0
}
/// `eye_die` movement flags after a counted kill: `flags & !3`.
pub fn eye_die_flags_after(movement_flags: i64) -> i64 {
    movement_flags & !3
}
/// Colored-explosion color start (`eye_die`, `spam2`).
pub const OLDNEW_EXPLOSION_COLOR_START: usize = 244;
/// Colored-explosion color length (`eye_die`, `spam2`).
pub const OLDNEW_EXPLOSION_COLOR_LENGTH: usize = 3;
/// `armed_eye_pain`: a hit armed eye restarts its armed think in
/// 0.1 s instead of finishing the warm-up, but only when a think is
/// recorded and more than 0.1 s of warm-up remains.
pub fn armed_eye_pain_reschedules(armed_think: &str, next_think: f64, now: f64) -> bool {
    !armed_think.is_empty() && next_think - now > 0.1
}
/// `eye_pain` knockback impulse added to the velocity:
/// `(normalize(flat(origin - attacker)) * 0.8 + (0,0,0.2)) * take * 10`.
/// A missing attacker reads as the zero origin.
pub fn eye_pain_impulse(origin: [f64; 3], attacker_origin: [f64; 3], take: f64) -> [f64; 3] {
    let delta = vsub(origin, attacker_origin);
    vscale(vadd(vscale(vnorm([delta[0], delta[1], 0.0]), 0.8), [0.0, 0.0, 0.2]), take * 10.0)
}
/// `eye_touch` damage to a touched actor with health; the eye itself
/// is never removed by the touch.
pub const EYE_TOUCH_DAMAGE: f64 = 500.0;
/// `eye_touch` decision: world and owner touches are ignored, any
/// other actor with `health !== 0` takes `EYE_TOUCH_DAMAGE`.
pub fn eye_touch_damages(is_world: bool, is_owner: bool, other_has_health: bool) -> bool {
    !is_world && !is_owner && other_has_health
}
/// `eye_chase` speed: the current velocity length, +10 while under 300.
pub fn eye_chase_speed(velocity: [f64; 3]) -> f64 {
    let speed = vlen(velocity);
    if speed < 300.0 { speed + 10.0 } else { speed }
}
/// `eye_chase` heading: `normalize(target - origin) * 0.3 +
/// normalize(velocity) * 0.7`, flattened (and only then normalized)
/// while the eye is below `target z + 32`. The caller scales the
/// result by `eye_chase_speed` and reschedules at 0.1.
pub fn eye_chase_direction(origin: [f64; 3], target: [f64; 3], velocity: [f64; 3]) -> [f64; 3] {
    let blended = vadd(vscale(vnorm(vsub(target, origin)), 0.3), vscale(vnorm(velocity), 0.7));
    if origin[2] < target[2] + 32.0 { vnorm([blended[0], blended[1], 0.0]) } else { blended }
}
/// `eye_chase` blink (`effects |= 2` plus `misc/power.wav`) on even
/// counts, tested BEFORE `count` increments.
pub fn eye_chase_blinks(count: f64) -> bool {
    count % 2.0 == 0.0
}
/// `blast` / `vortex_think_alt` shot direction:
/// `normalize(dir + cross(dir, up) * blast_swing)` where `dir` is the
/// normalized eye-to-enemy vector. A missing/non-player enemy first
/// falls back to the first player (caller resolves the target).
pub fn blast_direction(origin: [f64; 3], target: [f64; 3], count: f64, aflag: f64) -> [f64; 3] {
    let direction = vnorm(vsub(target, origin));
    vnorm(vadd(direction, vscale(vcross(direction, [0.0, 0.0, 1.0]), blast_swing(count, aflag))))
}
/// Blast shot origin: `origin + direction * 8`; model
/// `progs/rogue/sphere.mdl`, effects 64, `weapons/spike2.wav`.
pub fn blast_shot_origin(origin: [f64; 3], direction: [f64; 3]) -> [f64; 3] {
    vadd(origin, vscale(direction, 8.0))
}
/// Blast shot velocity: `direction * 500`.
pub fn blast_velocity(direction: [f64; 3]) -> [f64; 3] {
    vscale(direction, 500.0)
}
/// Blast shot angular velocity: `(300,300,300) * (random * 2 - 1)` —
/// ONE roll scales all three axes.
pub fn blast_angular(rand: f64) -> [f64; 3] {
    vscale([300.0, 300.0, 300.0], rand * 2.0 - 1.0)
}
/// Blast reschedule delay (scheduled before the count tail runs).
pub const BLAST_DELAY: f64 = 0.2;
/// Blast self-damage once the incremented count passes 72, dealt by
/// worldspawn to the armed eye itself.
pub const BLAST_SELF_DAMAGE: f64 = 500.0;
/// Blast count tail. Returns (new count, self-damage due).
pub fn blast_tail(count: f64) -> (f64, bool) {
    let next = count + 1.0;
    (next, next > 72.0)
}
/// `blast_touch` damage.
pub const BLAST_TOUCH_DAMAGE: f64 = 15.0;
/// `blast_touch` outcomes, in TS branch order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlastTouch {
    /// `sphere` other, its owner, or a trigger solid: passes through.
    PassThrough,
    /// World or `monster_oldone_new` other, or a healthless hit:
    /// removed with no damage.
    RemoveSilent,
    /// Other with `health !== 0`: `BLAST_TOUCH_DAMAGE`, removed.
    DamageAndRemove,
}
/// `blast_touch` decision.
pub fn blast_touch(is_world: bool, is_owner: bool, other_classname: &str, other_solid: &str, other_has_health: bool) -> BlastTouch {
    if is_world {
        BlastTouch::RemoveSilent
    } else if other_classname == "sphere" || is_owner {
        BlastTouch::PassThrough
    } else if other_classname == "monster_oldone_new" {
        BlastTouch::RemoveSilent
    } else if other_solid == "trigger" {
        BlastTouch::PassThrough
    } else if other_has_health {
        BlastTouch::DamageAndRemove
    } else {
        BlastTouch::RemoveSilent
    }
}
/// `spammer_think` yaw for one volley entry: `offset * 6` degrees
/// added to the OWNER's current angles (the spammer copies them).
pub fn spammer_yaw_offset(offset: i64) -> f64 {
    offset as f64 * 6.0
}
/// Spam shot origin: `origin + (0,0,50) + forward * 48`, forward from
/// the yaw-offset basis. Model `progs/rogue/plasma.mdl`, solid
/// `bbox`, movement `toss`, effects 64, `weapons/grenade.wav`.
pub fn spam_origin(origin: [f64; 3], forward: [f64; 3]) -> [f64; 3] {
    vadd(vadd(origin, [0.0, 0.0, 50.0]), vscale(forward, 48.0))
}
/// Spam `oomph`: `max(200, distance-to-target * 0.8)`.
pub fn spam_oomph(target: [f64; 3], origin: [f64; 3]) -> f64 {
    (vlen(vsub(target, origin)) * 0.8).max(200.0)
}
/// Spam velocity: `forward * (oomph + 25 * count)` with z REPLACED
/// by 200 (TS `{ ...velocity, z: 200 }`). Reschedule is 0.1.
pub fn spam_velocity(forward: [f64; 3], oomph: f64, count: f64) -> [f64; 3] {
    let scaled = vscale(forward, oomph + 25.0 * count);
    [scaled[0], scaled[1], 200.0]
}
/// `spam_touch` direct-hit damage.
pub const SPAM_TOUCH_DAMAGE: f64 = 10.0;
/// `spam_touch` outcomes, in TS branch order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpamTouch {
    /// Its owner, or a healthless non-world other: nothing happens
    /// and the touch stays armed.
    Ignore,
    /// World: stop in place as a splash (`maps/bmodel/b_splash.bsp`,
    /// movement/solid `none`, touch cleared) and run `spam1` in 2 s.
    Splash,
    /// Other with `health !== 0`: `SPAM_TOUCH_DAMAGE`, removed.
    DamageAndRemove,
}
/// `spam_touch` decision.
pub fn spam_touch(is_owner: bool, is_world: bool, other_has_health: bool) -> SpamTouch {
    if is_owner {
        SpamTouch::Ignore
    } else if is_world {
        SpamTouch::Splash
    } else if other_has_health {
        SpamTouch::DamageAndRemove
    } else {
        SpamTouch::Ignore
    }
}
/// Splash yaw after a world touch: `random * 360` (pitch/roll zeroed).
pub fn spam_splash_yaw(rand: f64) -> f64 {
    rand * 360.0
}
/// Splash-to-`spam1` delay.
pub const SPAM1_DELAY: f64 = 2.0;
/// `spam1` lightning: style 1, from the splash origin to +500 z,
/// then `spam2` after `SPAM2_DELAY`.
pub const SPAM_LIGHTNING_HEIGHT: f64 = 500.0;
/// `spam1`-to-`spam2` delay.
pub const SPAM2_DELAY: f64 = 0.1;
/// `spam2` radius damage (with the colored explosion, then removal).
pub const SPAM_RADIUS_DAMAGE: f64 = 100.0;
/// `oldnew_swipe` sweep factor: `(count / 50) ** 2`.
pub fn swipe_factor(count: f64) -> f64 {
    let ratio = count / 50.0;
    ratio * ratio
}
/// `oldnew_swipe` yaw offset from the swiper angles: sweeps
/// -60 -> +120 while `aflag === 0`, else +60 -> -120.
pub fn swipe_yaw_offset(aflag: f64, count: f64) -> f64 {
    let factor = swipe_factor(count);
    if aflag == 0.0 { -60.0 + factor * 180.0 } else { 60.0 - factor * 180.0 }
}
/// Swipe trace start: `origin + forward * 130` (also the lightning
/// start); the trace ends at `origin + forward * 1000`.
pub fn swipe_trace_start(origin: [f64; 3], forward: [f64; 3]) -> [f64; 3] {
    vadd(origin, vscale(forward, 130.0))
}
/// Swipe trace end before the host trace clamps it.
pub fn swipe_trace_end(origin: [f64; 3], forward: [f64; 3]) -> [f64; 3] {
    vadd(origin, vscale(forward, 1000.0))
}
/// Swipe damage: 100 against `monster_szombie`, else 25. Only a
/// traced actor with `health !== 0` is damaged.
pub fn swipe_damage(other_classname: &str) -> f64 {
    if other_classname == "monster_szombie" { 100.0 } else { 25.0 }
}
/// Swipe lightning (style 3, start to trace end) on even counts,
/// tested before `count` increments.
pub fn swipe_lightning(count: f64) -> bool {
    count % 2.0 == 0.0
}
/// Swipe `weapons/lhit.wav` throttle: due while `t_width < time`,
/// then restamped via `swipe_next_sound_time`.
pub fn swipe_sound_due(t_width: f64, now: f64) -> bool {
    t_width < now
}
/// Swipe `t_width` after a sound: `time + 0.6`.
pub fn swipe_next_sound_time(now: f64) -> f64 {
    now + 0.6
}
/// Swipe think/remove delay; both branches of the tail use it.
pub const SWIPE_DELAY: f64 = 0.025;
/// Swipe count tail: past 50 the swiper schedules `SUB_Remove`,
/// else it reschedules itself. Returns (new count, finished).
pub fn swipe_tail(count: f64) -> (f64, bool) {
    let next = count + 1.0;
    (next, next > 50.0)
}
/// `cleanupOldnew` child/eye retire delay (`oldnew_cleanup_think`,
/// which deals `CLEANUP_CHILD_DAMAGE` self-damage).
pub const CLEANUP_CHILD_DELAY: f64 = 0.1;
/// `oldnew_cleanup_think` self-damage.
pub const CLEANUP_CHILD_DAMAGE: f64 = 5000.0;
/// Zombie-cleanup timer first delay.
pub const CLEANUP_ZOMBIE_FIRST_DELAY: f64 = 2.0;
/// Damage dealt to one `monster_szombie` per cleanup tick (by
/// worldspawn); the timer keeps ticking via the delay below.
pub const CLEANUP_ZOMBIE_DAMAGE: f64 = 500.0;
/// Cleanup tick delay: `0.2 + random * 0.5` while a szombie remains,
/// else a flat 1.5 idle poll (the timer never removes itself).
pub fn cleanup_zombie_delay(zombie_found: bool, rand: f64) -> f64 {
    if zombie_found { 0.2 + rand * 0.5 } else { 1.5 }
}

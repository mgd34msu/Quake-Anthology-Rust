// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack projectiles. Pure core of
//! `src/content/q2/missionpacks/projectiles/common.ts`, `bolts.ts`,
//! `mines.ts`, and `trap.ts`. Entity wiring and trace stay host-bound.

/// Shared shot trace mask.
pub const SHOT_MASK: i32 = 0x6000003;
/// Bolt lifetime: 8000 / speed.
pub fn bolt_lifetime(speed: f64) -> f64 {
    8000.0 / speed
}
// ---------------------------------------------------------------------------
// Live projectile lifecycle (`bolts.ts` + `common.ts`). Decision kernels the
// host calls around `game.create` / `game.schedule` / `game.damage`; each
// function mirrors one TS touch/think arm and never invents a trace result.
// ---------------------------------------------------------------------------

/// Bolt think callbacks by kind.
pub const BOLT_THINK: &[&str] = &["ionSparks", "heatThink", "heatThinkRerelease", "trackerFly", "trackerPain"];
/// Bolt touch callbacks by kind.
pub const BOLT_TOUCH: &[&str] = &["ionTouch", "plasmaTouch", "flechetteTouch", "greenTouch", "trackerTouch"];
/// Bolt die callbacks.
pub const BOLT_DIE: &[&str] = &["tracker_explosion"];

/// Tracker pain damage rate: `trunc(damage * (0.1 rerelease | frameSeconds)) / 0.5`.
pub fn tracker_pain_damage(damage: f64, frame_seconds: f64, rerelease: bool) -> f64 {
    (damage * if rerelease { 0.1 } else { frame_seconds } / 0.5).trunc()
}

/// Tracker touch: live creature pays 0 direct (pain daemon instead), dead pays
/// `damage * 4`, non-creature pays `damage`; knock radius `damage * 3`.
pub fn tracker_touch_damage(damage: f64, is_creature: bool, alive: bool) -> (f64, bool) {
    if alive {
        (0.0, true)
    } else if is_creature {
        (damage * 4.0, false)
    } else {
        (damage, false)
    }
}

/// Tracker latched: fly while enemy lives, else explode.
pub fn tracker_fly_ok(enemy_alive: bool) -> bool {
    enemy_alive
}

/// Heat rocket homing dot gate (0.3): steer when the target is ahead.
pub fn heat_hot(dot_value: f64) -> bool {
    dot_value > HOMING_DOT
}

/// Heat think steering speed (500).
pub const HEAT_SPEED: f64 = 500.0;
/// Heat beam range (8192).
pub const HEAT_BEAM_RANGE: f64 = 8192.0;
/// Heat beam water mask (56).
pub const WATER_MASK: i32 = 56;

/// Heat beam damage in water (halved).
pub fn heatbeam_water(damage: f64) -> f64 {
    (damage / 2.0).trunc()
}

/// Plasma bolt: radius 120, effects `0x1000000 | 0x2000` (kernel alias).
pub const PHALANX_RADIUS: f64 = 120.0;
/// Phalanx second-shot radius damage (30).
pub const PHALANX_SECOND_DAMAGE: f64 = 30.0;

/// Ion ripper bolt: radius 100, render 8, loop `misc/lasfly.wav`.
pub const ION_RADIUS: f64 = 100.0;
/// Blaster2 bolt: radius 128, lifetime 2s.
pub const BLASTER2_RADIUS: f64 = 128.0;

/// Bolt entity fields the host stamps: (classname, model, motion).
pub fn bolt_model(kind: &str) -> Option<&'static str> {
    match kind {
        "ion" => Some("models/objects/boomrang/tris.md2"),
        "plasma" => Some("sprites/s_photon.sp2"),
        "flechette" => Some("models/proj/flechette/tris.md2"),
        "bolt" => Some("models/proj/laser2/tris.md2"),
        "tracker" => Some("models/proj/disintegrator/tris.md2"),
        _ => None,
    }
}

/// Ion ripper damage radius (100) and render flag (8).
pub const RIPPER_RADIUS: f64 = 100.0;
pub const BOLT_RENDER_FLAGS: i32 = 8;
/// Green blast: damage * (2 rerelease, 3 classic) - 0.5 * distance; MOD 5/1.
pub fn green_points(damage: f64, distance: f64, rerelease: bool) -> f64 {
    damage * if rerelease { 2.0 } else { 3.0 } - 0.5 * distance
}
/// Green blast gate: entity damage >= 5.
pub const GREEN_GATE: f64 = 5.0;
/// Green blast MODs and direct MODs.
pub const GREEN_MOD_RERELEASE: i32 = 5;
pub const GREEN_MOD_CLASSIC: i32 = 1;
/// Homing dot gate (0.3).
pub const HOMING_DOT: f64 = 0.3;
/// Plasma effects mask (0x1000000 | 0x2000).
pub const PLASMA_EFFECTS: i32 = 0x1000000 | 0x2000;
/// Flechette effects (0).
pub const FLECHETTE_EFFECTS: i32 = 0;
/// Blue blaster flash: rerelease 58, classic 1.
pub fn blue_blaster_flash(rerelease: bool) -> i32 {
    if rerelease {
        58
    } else {
        1
    }
}

/// Prox mine damage (90 * multiplier) and kill radius 192.
pub const PROX_DAMAGE: f64 = 90.0;
pub const PROX_RADIUS: f64 = 192.0;
/// Prox knife multiplier (+50 damage, radius 200).
pub const KNIFE_MULTIPLIER: f64 = 50.0;
pub const KNIFE_RADIUS: f64 = 200.0;
/// Knife sound gate (damage > 150).
pub const KNIFE_SOUND: f64 = 150.0;
/// Mine lifetime: damage / 90 (45 for strong mines).
pub fn mine_life(damage: f64, strong: bool) -> f64 {
    if strong {
        45.0
    } else {
        damage / 90.0
    }
}
/// Mine lob: 200 + (2r - 1) * 10 vertical pop.
pub fn mine_pop(random: f64) -> f64 {
    200.0 + (random * 2.0 - 1.0) * 10.0
}
/// Mine sound gate (damage > 90).
pub const MINE_SOUND: f64 = 90.0;
/// Trap damage (100000) and spin rate (150 deg/s).
pub const TRAP_DAMAGE: f64 = 100000.0;
pub const TRAP_SPIN: f64 = 150.0;

// ---------------------------------------------------------------------------
// Executing state machines over host traits (`common.ts` `projectile` /
// `projectileMask` / `explode` + `bolts.ts` ion/plasma/flechette/green/
// tracker/heat loops).
//
// HOST REMAINDER (documented, not faked): `game.create` / `game.move` /
// `game.schedule` / `game.remove` / `game.damage` / `radiusDamage` /
// `trace` / `sight` / `nearby` / sounds / effects stay host-bound. Steps
// below are pure kernels over `BoltHost` (now/frame clock/random) and
// never invent a trace result.
// ---------------------------------------------------------------------------

/// Projectile trace mask by edition (`projectileMask`).
pub fn projectile_mask(rerelease: bool) -> i32 {
    if rerelease { 0x46004003 } else { SHOT_MASK }
}

/// Sight mask (`common.ts` `sight`).
pub const SIGHT_MASK: i32 = 25;

/// Explode effect name (`common.ts` `explode`, default `explosion1`).
pub fn explode_effect(name: Option<&str>) -> String {
    format!("q2:{}", name.unwrap_or("explosion1"))
}

/// Bolt kind (`Q2MissionPackBolts` fire surface).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoltKind {
    Ion,
    Plasma,
    Flechette,
    Blaster2,
    Tracker,
    HeatBeam,
}

impl BoltKind {
    pub fn as_str(self) -> &'static str {
        match self {
            BoltKind::Ion => "ion",
            BoltKind::Plasma => "plasma",
            BoltKind::Flechette => "flechette",
            BoltKind::Blaster2 => "bolt",
            BoltKind::Tracker => "tracker",
            BoltKind::HeatBeam => "heatbeam",
        }
    }
    pub fn parse(value: &str) -> Option<BoltKind> {
        match value {
            "ion" => Some(BoltKind::Ion),
            "plasma" => Some(BoltKind::Plasma),
            "flechette" => Some(BoltKind::Flechette),
            "bolt" | "blaster2" => Some(BoltKind::Blaster2),
            "tracker" => Some(BoltKind::Tracker),
            "heatbeam" => Some(BoltKind::HeatBeam),
            _ => None,
        }
    }
    pub fn model(self) -> Option<&'static str> {
        bolt_model(self.as_str())
    }
}

/// Bolt host seam (`Q2GameServices` subset).
pub trait BoltHost {
    fn now(&self) -> f64;
    fn frame_seconds(&self) -> f64;
    fn random(&mut self) -> f64;
    fn rerelease(&self) -> bool;
}

/// Bolt fire spec (`fire*` post-`projectile` fields).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoltFireSpec {
    pub kind: BoltKind,
    pub model: Option<&'static str>,
    pub lifetime: f64,
    pub render_flags: i32,
    pub damage_radius: f64,
}

/// Bolt fire spec by kind + speed.
pub fn bolt_fire_spec(kind: BoltKind, speed: f64) -> BoltFireSpec {
    let (lifetime, render_flags, damage_radius) = match kind {
        BoltKind::Ion => (3.0, BOLT_RENDER_FLAGS, ION_RADIUS),
        BoltKind::Plasma => (bolt_lifetime(speed), 0, PHALANX_RADIUS),
        BoltKind::Flechette => (bolt_lifetime(speed), BOLT_RENDER_FLAGS, RIPPER_RADIUS),
        BoltKind::Blaster2 => (2.0, 0, BLASTER2_RADIUS),
        BoltKind::Tracker => (10.0, 0, 0.0),
        BoltKind::HeatBeam => (0.0, 0, 0.0),
    };
    BoltFireSpec {
        kind,
        model: bolt_model(kind.as_str()),
        lifetime,
        render_flags,
        damage_radius,
    }
}

/// Ion/plasma/flechette/green touch dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoltTouchAction {
    /// Owner self-touch.
    Ignore,
    /// Sky (nativeFlags bit 4): remove.
    Remove,
    /// Damageable target: direct damage + remove.
    DirectDamage,
    /// Non-damageable: effect only + remove.
    EffectOnly,
    /// Plasma only: radius damage variant.
    RadiusDamage,
}

/// Shared bolt touch dispatch: owner gate, sky gate, damage leg.
pub fn bolt_touch_action(
    is_owner_touch: bool,
    is_sky: bool,
    can_take_damage: bool,
) -> BoltTouchAction {
    if is_owner_touch {
        return BoltTouchAction::Ignore;
    }
    if is_sky {
        return BoltTouchAction::Remove;
    }
    if can_take_damage {
        BoltTouchAction::DirectDamage
    } else {
        BoltTouchAction::EffectOnly
    }
}

/// Plasma follow-up: radius damage at the impact point.
pub fn plasma_radius_action() -> BoltTouchAction {
    BoltTouchAction::RadiusDamage
}

/// Green splash point (`greenTouch`): damage*(2 rerelease|3 classic)
/// minus half the center distance.
pub fn green_splash(damage: f64, distance: f64, rerelease: bool) -> Option<f64> {
    if damage < GREEN_GATE {
        return None;
    }
    let points = green_points(damage, distance, rerelease);
    if points > 0.0 { Some(points) } else { None }
}

/// Green MOD by edition.
pub fn green_mod(rerelease: bool) -> i32 {
    if rerelease { GREEN_MOD_RERELEASE } else { GREEN_MOD_CLASSIC }
}

/// Tracker latched state (`trackerFly` / `trackerPain`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TrackerState {
    pub enemy: Option<i32>,
    pub damage: f64,
    pub speed: f64,
    pub timestamp: f64,
}

/// Tracker fly tick (`trackerFly`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackerFlyAction {
    /// No enemy, dead enemy, or no body: explode.
    Explode,
    /// Home on the destination and reschedule 0.1.
    Home,
}

/// Tracker fly dispatch: latched while the enemy lives.
pub fn tracker_fly_step(
    enemy_present: bool,
    enemy_alive: bool,
    body_present: bool,
) -> TrackerFlyAction {
    if !enemy_present || !body_present || !tracker_fly_ok(enemy_alive) {
        TrackerFlyAction::Explode
    } else {
        TrackerFlyAction::Home
    }
}

/// Tracker destination: player eye (+ view height) vs bounds center.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackerDestination {
    pub point: [f64; 3],
}

/// Tracker destination helper: players at origin+view, others at the
/// bounds center (host supplies `view_height` / `bounds_center`).
pub fn tracker_destination(
    origin: [f64; 3],
    view_height: f64,
    bounds_center: [f64; 3],
    is_player: bool,
) -> [f64; 3] {
    if is_player {
        [origin[0], origin[1], origin[2] + view_height]
    } else {
        bounds_center
    }
}

/// Tracker pain tick (`tracker_pain_daemon_think`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackerPainAction {
    /// Expired (>0.5s), dead, or missing: clear effects + remove.
    Remove,
    /// Damage tick at the pain interval.
    Damage,
}

/// Tracker pain dispatch: `now - timestamp > 0.5` or a dead target
/// ends the daemon.
pub fn tracker_pain_step(now: f64, timestamp: f64, enemy_alive: bool) -> TrackerPainAction {
    if now - timestamp > 0.5 || !enemy_alive {
        TrackerPainAction::Remove
    } else {
        TrackerPainAction::Damage
    }
}

/// Tracker touch knock radius: `damage * 3`.
pub fn tracker_knock_radius(damage: f64) -> f64 {
    damage * 3.0
}

/// Tracker daemon spawn (live creature arm): gib-aware follow-up flag
/// is host-owned; the daemon damage is one pain tick.
pub fn tracker_daemon_damage(damage: f64, frame_seconds: f64, rerelease: bool) -> f64 {
    tracker_pain_damage(damage, frame_seconds, rerelease)
}

/// Heat classic think pick: nearest player within 1024 with
/// dot > 0.3 (host filters by `sight`). Input is (index, distance, dot).
pub fn heat_nearest_pick(candidates: &[(usize, f64, f64)]) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for (index, distance, dot_value) in candidates {
        if !heat_hot(*dot_value) {
            continue;
        }
        if best.is_none_or(|(_, d)| *distance < d) {
            best = Some((*index, *distance));
        }
    }
    best.map(|(index, _)| index)
}

/// Heat classic steer speed (500).
pub fn heat_steer_speed() -> f64 {
    HEAT_SPEED
}

/// Heat rerelease flip gate: alignment in (-0.45, 0.45) reverses the
/// desired vector before the slerp.
pub fn heat_rerelease_flip(alignment: f64) -> bool {
    alignment < 0.45 && alignment > -0.45
}

/// Heat beam end: `start + normalize(direction) * 8192`.
pub fn heatbeam_end(start: [f64; 3], direction: [f64; 3]) -> [f64; 3] {
    let len = (direction[0] * direction[0]
        + direction[1] * direction[1]
        + direction[2] * direction[2])
        .sqrt();
    if len == 0.0 {
        return start;
    }
    [
        start[0] + direction[0] / len * HEAT_BEAM_RANGE,
        start[1] + direction[1] / len * HEAT_BEAM_RANGE,
        start[2] + direction[2] / len * HEAT_BEAM_RANGE,
    ]
}

/// Heat beam damage: water halves the direct leg.
pub fn heatbeam_damage(damage: f64, water: bool) -> f64 {
    if water {
        heatbeam_water(damage)
    } else {
        damage
    }
}

/// Ion sparks think: effect + remove.
pub const ION_SPARKS_SCHEDULE: f64 = 3.0;

/// Tracker daemon interval: 0.1 rerelease, frame seconds classic.
pub fn tracker_pain_interval(rerelease: bool, frame_seconds: f64) -> f64 {
    if rerelease { 0.1 } else { frame_seconds }
}

/// Tracker TODO: fly schedule (0.1).
pub fn tracker_fly_schedule() -> f64 {
    0.1
}

#[cfg(test)]
mod projectile_tests {
    use super::*;

    #[test]
    fn bolts() {
        assert_eq!(SHOT_MASK, 0x6000003);
        assert_eq!(bolt_lifetime(800.0), 10.0);
        assert_eq!(RIPPER_RADIUS, 100.0);
        assert_eq!(BOLT_RENDER_FLAGS, 8);
        assert_eq!(green_points(30.0, 20.0, true), 50.0);
        assert_eq!(green_points(30.0, 20.0, false), 80.0);
        assert_eq!(GREEN_GATE, 5.0);
        assert_eq!(GREEN_MOD_RERELEASE, 5);
        assert_eq!(GREEN_MOD_CLASSIC, 1);
        assert_eq!(HOMING_DOT, 0.3);
        assert_eq!(PLASMA_EFFECTS, 0x1000000 | 0x2000);
        assert_eq!(FLECHETTE_EFFECTS, 0);
        assert_eq!(blue_blaster_flash(true), 58);
        assert_eq!(blue_blaster_flash(false), 1);
    }

    #[test]
    fn mines() {
        assert_eq!(PROX_DAMAGE, 90.0);
        assert_eq!(PROX_RADIUS, 192.0);
        assert_eq!(KNIFE_MULTIPLIER, 50.0);
        assert_eq!(KNIFE_RADIUS, 200.0);
        assert_eq!(KNIFE_SOUND, 150.0);
        assert_eq!(mine_life(180.0, false), 2.0);
        assert_eq!(mine_life(180.0, true), 45.0);
        assert_eq!(mine_pop(0.5), 200.0);
        assert_eq!(mine_pop(1.0), 210.0);
        assert_eq!(MINE_SOUND, 90.0);
        assert_eq!(TRAP_DAMAGE, 100000.0);
        assert_eq!(TRAP_SPIN, 150.0);
    }
}

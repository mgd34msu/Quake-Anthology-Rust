// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rogue monster kernels. Pure core of
//! `src/content/q2/missionpacks/monsters/rogue-common.ts`. Duck/dodge state
//! machines and trace stay host-bound.

/// Rogue duck: hold 1s when free; next-duck delay 0.5s; shave 32 off height.
pub const ROGUE_DUCK_HOLD: f64 = 1.0;
pub const ROGUE_DUCK_DELAY: f64 = 0.5;
pub const ROGUE_DUCK_SHAVE: f64 = 32.0;
/// Rogue dodge eta window (0.1..5) and chance 0.25 * (skill + 1).
pub const ROGUE_DODGE_ETA_LOW: f64 = 0.1;
pub const ROGUE_DODGE_ETA_HIGH: f64 = 5.0;
/// Rogue dodge chance by skill.
pub fn rogue_dodge_chance(skill: i32) -> f64 {
    0.25 * (skill + 1) as f64
}
/// Rogue dodge duck height shave (33).
pub const ROGUE_DODGE_SHAVE: f64 = 33.0;
/// Rogue parasite drain muzzle offset.
pub const ROGUE_DRAIN_OFFSET: [f64; 3] = [24.0, 0.0, 6.0];

// ---------------------------------------------------------------------------
// Full `rogue-common.ts` behavior (pure kernels + host seams).
//
// HOST REMAINDER (documented, not faked): world traces, `game.body` /
// `game.move`, combat `mass` / `setTraits`, `game.host.random`, `attack`
// and `foundTarget` stay host-bound behind the traits below. Every
// function is real TS logic over explicit inputs, so the host can drive
// it without this module inventing a trace or a random roll.
// ---------------------------------------------------------------------------

/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];

fn vec_add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn vec_subtract(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn vec_scale(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn vec_dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn vec_length(a: Vec3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}
fn vec_normalize(a: Vec3) -> Vec3 {
    let len = vec_length(a);
    if len == 0.0 {
        a
    } else {
        vec_scale(a, 1.0 / len)
    }
}

/// Native forward axis (`angleVectorsRule(angles, "native").forward`).
pub fn native_forward(pitch_deg: f64, yaw_deg: f64) -> Vec3 {
    let yaw = yaw_deg * std::f64::consts::PI / 180.0;
    let pitch = pitch_deg * std::f64::consts::PI / 180.0;
    let (sy, cy) = (yaw.sin(), yaw.cos());
    let (sp, cp) = (pitch.sin(), pitch.cos());
    [cp * cy, cp * sy, -sp]
}

/// Native right axis (`angleVectorsRule(angles, "native").right`, roll 0):
/// `[sy, -cy, 0]`.
pub fn native_right(yaw_deg: f64) -> Vec3 {
    let yaw = yaw_deg * std::f64::consts::PI / 180.0;
    [yaw.sin(), -yaw.cos(), 0.0]
}

/// `vectorToAnglesRule(value, "native-ai")` pitch component (negated
/// elevation, `angles.x`).
pub fn native_ai_pitch(value: Vec3) -> f64 {
    let pitch = value[2].atan2(value[0].hypot(value[1])) * 180.0 / std::f64::consts::PI;
    -pitch
}

/// Trace hit kind (`TraceResult.hit` subset used by `sourceTraceWorld`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraceHit {
    None,
    World,
    Actor,
}

/// `sourceTraceWorld`: the trace is clear of actors, or hit the world
/// actor. `hit_actor_is_world` is `trace.hit.actor.equals(worldActor())`
/// (only meaningful for the `Actor` variant).
pub fn source_trace_world(hit: TraceHit, hit_actor_is_world: bool) -> bool {
    match hit {
        TraceHit::None | TraceHit::World => true,
        TraceHit::Actor => hit_actor_is_world,
    }
}

/// `monsterMass` error (TS throws when combat state is missing).
pub const MONSTER_MASS_ERROR: &str = "Source monster has no shared combat state";

/// `monsterMass`: the shared-combat mass, or the source throw when the
/// host reports no combat state (`None`).
pub fn monster_mass(mass: Option<f64>) -> Result<f64, &'static str> {
    mass.ok_or(MONSTER_MASS_ERROR)
}

/// Parasite drain trace mask (`0x6000003`).
pub const ROGUE_DRAIN_MASK: i32 = 0x6000003;
/// Parasite drain reach (`length(direction) > 256` fails).
pub const ROGUE_DRAIN_REACH: f64 = 256.0;
/// Parasite drain pitch window (`|pitch| <= 30`).
pub const ROGUE_DRAIN_PITCH: f64 = 30.0;
/// Parasite drain edge inset (`bounds.max.z - 8`, `bounds.min.z + 8`).
pub const ROGUE_DRAIN_EDGE: f64 = 8.0;
/// Blocked-shot chance shared by the rogue family (`0.25 + 0.05 * skill`).
pub fn rogue_blocked_chance(skill: i32) -> f64 {
    0.25 + 0.05 * skill as f64
}

/// `parasiteDrainReachable` (`base/monsters/parasite.ts`): direction is
/// `start - end`; unreachable beyond 256 or with `|pitch| > 30`.
pub fn parasite_drain_reachable(start: Vec3, end: Vec3) -> bool {
    let direction = vec_subtract(start, end);
    if vec_length(direction) > ROGUE_DRAIN_REACH {
        return false;
    }
    let mut pitch = native_ai_pitch(direction);
    if pitch < -180.0 {
        pitch += 360.0;
    }
    pitch.abs() <= ROGUE_DRAIN_PITCH
}

/// Drain probe origins (`rogueParasiteDrainTrace` checks all three).
pub fn drain_probe_origins(enemy_origin: Vec3, bounds_min: Vec3, bounds_max: Vec3) -> [Vec3; 3] {
    let top = [enemy_origin[0], enemy_origin[1], enemy_origin[2] + bounds_max[2] - ROGUE_DRAIN_EDGE];
    let bottom = [
        enemy_origin[0],
        enemy_origin[1],
        enemy_origin[2] + bounds_min[2] + ROGUE_DRAIN_EDGE,
    ];
    [enemy_origin, top, bottom]
}

/// Whether any probe origin is drain-reachable from `start`.
pub fn drain_reachable_any(start: Vec3, origins: &[Vec3; 3]) -> bool {
    origins.iter().any(|end| parasite_drain_reachable(start, *end))
}

/// `rogueParasiteDrainTrace` gate: `true` means the host traces
/// `start -> enemy.origin` with mask `0x6000003`; `false` means no trace.
pub fn rogue_parasite_drain_should_trace(start: Vec3, enemy_origin: Vec3, bounds_min: Vec3, bounds_max: Vec3) -> bool {
    drain_reachable_any(start, &drain_probe_origins(enemy_origin, bounds_min, bounds_max))
}

// --- `rogueBlockedCheckShot` ---

/// Parasite classname (`entity.classname === "monster_parasite"`).
pub const ROGUE_PARASITE_CLASSNAME: &str = "monster_parasite";
/// Tesla classname by edition
/// (`"tesla_mine"` rerelease, `"tesla"` classic).
pub fn tesla_classname(rerelease: bool) -> &'static str {
    if rerelease { "tesla_mine" } else { "tesla" }
}

/// `rogueBlockedCheckShot` host seam: the world supplies the enemy
/// facts, the random roll, the parasite drain trace and the attack.
/// The driver below mirrors the TS `blocked = true; attack();
/// blocked = false; return true` sequence exactly.
pub trait RogueBlockedHost {
    fn random(&self) -> f64;
    fn enemy_is_player(&self) -> bool;
    fn visible(&self) -> bool;
    fn enemy_classname(&self) -> String;
    fn rerelease(&self) -> bool;
    /// `rogueParasiteDrainTrace` result: `None` = no trace (no enemy
    /// body or unreachable); `Some(true)` = trace hit the enemy.
    fn drain_trace_hits_enemy(&self) -> Option<bool>;
    fn set_blocked(&mut self, blocked: bool);
    fn attack(&mut self);
}

/// `rogueBlockedCheckShot` (`rogue-common.ts`): fires the blocked
/// attack and returns `true` exactly when TS does. `enemy_present` is
/// `entity.enemy !== null`; `is_parasite` is the classname test.
pub fn rogue_blocked_check_shot(
    host: &mut dyn RogueBlockedHost,
    chance: f64,
    enemy_present: bool,
    is_parasite: bool,
) -> bool {
    if !enemy_present || !host.enemy_is_player() || host.random() < chance {
        return false;
    }
    if is_parasite {
        match host.drain_trace_hits_enemy() {
            None => return false,
            Some(true) => {}
            Some(false) => {
                host.set_blocked(true);
                host.attack();
                host.set_blocked(false);
                return true;
            }
        }
    }
    if !host.visible() || host.enemy_classname() != tesla_classname(host.rerelease()) {
        return false;
    }
    host.set_blocked(true);
    host.attack();
    host.set_blocked(false);
    true
}

// --- `rogueDuckDown` / `rogueDuckHold` / `rogueDuckUp` ---

/// Duck state shared by the rogue family (`state.ducked`,
/// `state.canTakeDamage`, `state.duckWait`, `state.nextDuckTime`,
/// `state.normalHeight`, `state.holdFrame`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RogueDuckState {
    pub ducked: bool,
    pub can_take_damage: bool,
    pub duck_wait: f64,
    pub next_duck_time: f64,
    pub normal_height: f64,
    pub hold_frame: bool,
}

impl Default for RogueDuckState {
    fn default() -> Self {
        Self {
            ducked: false,
            can_take_damage: false,
            duck_wait: 0.0,
            next_duck_time: 0.0,
            normal_height: 0.0,
            hold_frame: false,
        }
    }
}

/// `rogueDuckDown` outcome: the bounds top the host stamps
/// (`normalHeight - 32`) and the `canTakeDamage` traits write.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DuckDownOutcome {
    pub bounds_max_z: f64,
    pub can_take_damage: bool,
}

/// `rogueDuckDown`: arms the 1s duck window when it has expired.
pub fn duck_down(state: &mut RogueDuckState, now: f64) -> DuckDownOutcome {
    state.ducked = true;
    state.can_take_damage = true;
    if state.duck_wait < now {
        state.duck_wait = now + ROGUE_DUCK_HOLD;
    }
    DuckDownOutcome {
        bounds_max_z: state.normal_height - ROGUE_DUCK_SHAVE,
        can_take_damage: true,
    }
}

/// `rogueDuckHold`: `holdFrame = now < duckWait`.
pub fn duck_hold(state: &mut RogueDuckState, now: f64) -> bool {
    state.hold_frame = now < state.duck_wait;
    state.hold_frame
}

/// `rogueDuckUp` outcome: bounds top (`normalHeight`) plus the
/// `nextDuckTime = now + 0.5` stamp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DuckUpOutcome {
    pub bounds_max_z: f64,
    pub can_take_damage: bool,
}

/// `rogueDuckUp`: releases the duck and schedules the next duck.
pub fn duck_up(state: &mut RogueDuckState, now: f64) -> DuckUpOutcome {
    state.ducked = false;
    state.can_take_damage = true;
    state.next_duck_time = now + ROGUE_DUCK_DELAY;
    DuckUpOutcome {
        bounds_max_z: state.normal_height,
        can_take_damage: true,
    }
}

/// Duck host seam (`setTraits` + `game.move` bounds write).
pub trait RogueDuckHost {
    fn set_can_take_damage(&mut self, can_take_damage: bool);
    fn move_bounds_max_z(&mut self, bounds_max_z: f64);
}

/// `rogueDuckDown` driver: state update plus the host traits/move.
pub fn rogue_duck_down(host: &mut dyn RogueDuckHost, state: &mut RogueDuckState, now: f64) {
    let outcome = duck_down(state, now);
    host.set_can_take_damage(outcome.can_take_damage);
    host.move_bounds_max_z(outcome.bounds_max_z);
}

/// `rogueDuckUp` driver.
pub fn rogue_duck_up(host: &mut dyn RogueDuckHost, state: &mut RogueDuckState, now: f64) {
    let outcome = duck_up(state, now);
    host.set_can_take_damage(outcome.can_take_damage);
    host.move_bounds_max_z(outcome.bounds_max_z);
}

// --- `rogueMonsterDodge` ---

/// Dodge state (`state.ducked`, `state.dodging`, `state.standGround`,
/// `state.lefty`, `state.nextDuckTime`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RogueDodgeState {
    pub ducked: bool,
    pub dodging: bool,
    pub stand_ground: bool,
    pub lefty: bool,
    pub next_duck_time: f64,
}

impl Default for RogueDodgeState {
    fn default() -> Self {
        Self {
            ducked: false,
            dodging: false,
            stand_ground: false,
            lefty: false,
            next_duck_time: 0.0,
        }
    }
}

/// `rogueMonsterDodge` outcome: which branch fired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DodgeOutcome {
    None,
    FoundTarget,
    Sidestep,
    Duck,
}

/// Dodge host seam: world/traces/traits plus the `duck`/`sidestep`
/// callbacks the caller supplies. `duck_up` mirrors the TS inline
/// `rogueDuckUp(context)` inside the sidestep branch.
pub trait RogueDodgeHost {
    fn random(&self) -> f64;
    fn skill(&self) -> i32;
    fn now(&self) -> f64;
    fn health(&self) -> f64;
    fn body_origin_z(&self) -> f64;
    fn body_bounds_max_z(&self) -> f64;
    /// `dot(angleVectorsRule(body.angles, "native").right,
    /// subtract(trace.end, body.origin))`.
    fn right_dot(&self, trace_end: Vec3) -> f64;
    fn found_target(&mut self);
    fn finish_dodge(&mut self);
    fn duck_up(&mut self);
    fn duck(&mut self, eta: f64);
    fn sidestep(&mut self);
}

/// `rogueMonsterDodge` gate order (`rogue-common.ts`): eta window
/// `(0.1..5)` and `random <= 0.25 * (skill + 1)`.
pub fn dodge_refuse(eta: f64, random: f64, skill: i32) -> bool {
    eta < ROGUE_DODGE_ETA_LOW
        || eta > ROGUE_DODGE_ETA_HIGH
        || random > rogue_dodge_chance(skill)
}

/// Dodge height (`origin.z + bounds.max.z - (duck ? 33 : 0)`).
pub fn dodge_height(origin_z: f64, bounds_max_z: f64, has_duck: bool) -> f64 {
    origin_z + bounds_max_z - if has_duck { ROGUE_DODGE_SHAVE } else { 0.0 }
}

/// Sidestep direction (`right dot >= 0`).
pub fn dodge_lefty(right_dot: f64) -> bool {
    right_dot >= 0.0
}

/// `rogueMonsterDodge` driver: the full state machine. `trace_end` is
/// `trace.end` (`None` = `trace === null`); the random roll is drawn
/// first (as in TS), then the health/refuse gate, then `foundTarget`
/// when `enemy_present` is false, then the eta/random/trace refuse.
#[allow(clippy::too_many_arguments)]
pub fn rogue_monster_dodge(
    host: &mut dyn RogueDodgeHost,
    state: &mut RogueDodgeState,
    enemy_present: bool,
    eta: f64,
    trace_end: Option<Vec3>,
    has_duck: bool,
    has_sidestep: bool,
) -> DodgeOutcome {
    let random = host.random();
    if host.health() < 1.0 || (!has_duck && (!has_sidestep || state.stand_ground)) {
        return DodgeOutcome::None;
    }
    if !enemy_present {
        host.found_target();
    }
    let trace_end = match trace_end {
        Some(end) => end,
        None => return DodgeOutcome::None,
    };
    if dodge_refuse(eta, random, host.skill()) {
        return DodgeOutcome::None;
    }
    let height = dodge_height(host.body_origin_z(), host.body_bounds_max_z(), has_duck);
    let dodger = has_sidestep && !state.stand_ground;
    if has_duck && !dodger && (trace_end[2] <= height || state.ducked) {
        return DodgeOutcome::None;
    }
    if dodger {
        if state.dodging {
            return DodgeOutcome::None;
        }
        if trace_end[2] <= height || state.ducked {
            state.lefty = dodge_lefty(host.right_dot(trace_end));
            if has_duck && state.ducked {
                host.duck_up();
            }
            state.dodging = true;
            host.sidestep();
            return DodgeOutcome::Sidestep;
        }
    }
    if has_duck && state.next_duck_time <= host.now() {
        host.finish_dodge();
        state.ducked = true;
        host.duck(eta);
        return DodgeOutcome::Duck;
    }
    DodgeOutcome::None
}

#[cfg(test)]
mod rogue_tests {
    use super::*;

    #[test]
    fn duck_and_dodge() {
        assert_eq!(ROGUE_DUCK_HOLD, 1.0);
        assert_eq!(ROGUE_DUCK_DELAY, 0.5);
        assert_eq!(ROGUE_DUCK_SHAVE, 32.0);
        assert_eq!(ROGUE_DODGE_ETA_LOW, 0.1);
        assert_eq!(ROGUE_DODGE_ETA_HIGH, 5.0);
        assert_eq!(rogue_dodge_chance(0), 0.25);
        assert_eq!(rogue_dodge_chance(1), 0.5);
        assert_eq!(rogue_dodge_chance(3), 1.0);
        assert_eq!(ROGUE_DODGE_SHAVE, 33.0);
        assert_eq!(ROGUE_DRAIN_OFFSET, [24.0, 0.0, 6.0]);
    }
}

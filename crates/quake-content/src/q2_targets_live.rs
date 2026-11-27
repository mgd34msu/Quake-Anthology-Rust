// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q2_targets_live;` to lib.rs (orchestrator step).
//! Q2 base-entity targets live kernels. Pure core of
//! `src/content/q2/base/entities/targets.ts` (`Q2BaseTargets` and
//! `q2TargetLaserThink`). Host trace/damage/emit wiring stays out; the
//! spawn setup, skin/frame selection, laser mask, lightramp pattern, and
//! crosslevel/earthquake timers below are exact.

/// Laser beam width: flag 64 selects 16, else 4.
pub fn laser_width(spawnflags: i32) -> i32 {
    if (spawnflags & 64) != 0 {
        16
    } else {
        4
    }
}

/// Laser skin by color flag.
pub fn laser_skin(spawnflags: i32) -> i32 {
    if (spawnflags & 2) != 0 {
        0xf2f2f0f0u32 as i32
    } else if (spawnflags & 4) != 0 {
        0xd0d1d2d3u32 as i32
    } else if (spawnflags & 8) != 0 {
        0xf3f3f1f1u32 as i32
    } else if (spawnflags & 16) != 0 {
        0xdcdddedfu32 as i32
    } else if (spawnflags & 32) != 0 {
        0xe0e1e2e3u32 as i32
    } else {
        0
    }
}

/// Laser pierce mask.
pub const LASER_MASK: i64 = 0x6000001;
/// Laser range.
pub const LASER_RANGE: f64 = 2048.0;
/// Laser spark count: tracking beams use 8, static 4.
pub fn laser_spark_count(tracking: bool) -> i32 {
    if tracking {
        8
    } else {
        4
    }
}

/// Laser tracking flag: a changed direction sets the high bit.
pub const LASER_TRACK_FLAG: i32 = 0x80000000u32 as i32;
/// Laser on flag.
pub const LASER_ON_FLAG: i32 = 1;
/// Laser render flags.
pub const LASER_RENDER_FLAGS: i32 = 0xa0;

/// Whether a laser tick still runs (on flag set).
pub fn laser_on(spawnflags: i32) -> bool {
    (spawnflags & LASER_ON_FLAG) != 0
}

/// Laser end point: origin plus movedir * range.
pub fn laser_end(origin: [f64; 3], movedir: [f64; 3]) -> [f64; 3] {
    [
        origin[0] + movedir[0] * LASER_RANGE,
        origin[1] + movedir[1] * LASER_RANGE,
        origin[2] + movedir[2] * LASER_RANGE,
    ]
}

/// Laser damage default.
pub fn laser_damage_default(damage: i32) -> i32 {
    if damage != 0 {
        damage
    } else {
        1
    }
}

/// Laser bounds for movers.
pub const LASER_BOUNDS: [[f64; 3]; 2] = [[-8.0, -8.0, -8.0], [8.0, 8.0, 8.0]];

/// Lightramp message validity: two distinct lowercase letters, named
/// target, and not deathmatch.
pub fn lightramp_valid(message: &str, target: &str, deathmatch: bool) -> bool {
    if deathmatch || target.is_empty() || message.len() != 2 {
        return false;
    }
    let bytes = message.as_bytes();
    bytes[0].is_ascii_lowercase() && bytes[1].is_ascii_lowercase() && bytes[0] != bytes[1]
}

/// Lightramp endpoints from the message (a=0 .. z=25).
pub fn lightramp_endpoints(message: &str) -> Option<(i32, i32)> {
    if message.len() != 2 {
        return None;
    }
    let b = message.as_bytes();
    if !b[0].is_ascii_lowercase() || !b[1].is_ascii_lowercase() {
        return None;
    }
    Some(((b[0] - b'a') as i32, (b[1] - b'a') as i32))
}

/// Lightramp level char: 97 + from + elapsed/speed * (to - from).
pub fn lightramp_level(from: i32, to: i32, elapsed: f64, speed: f64) -> char {
    let level = (97.0 + from as f64 + (elapsed / speed) * (to - from) as f64).trunc() as i32;
    char::from_u32((level & 255) as u32).unwrap_or('a')
}

/// Temp-entity effect name: `q2:temp-<style & 255>`.
pub fn temp_effect(style: i32) -> String {
    format!("q2:temp-{}", style & 255)
}

/// Spawner spawn fields originate from the trigger origin/angles.
pub fn spawner_origin(origin: [f64; 3]) -> [f64; 3] {
    origin
}

/// Blaster effects: classic 8, rerelease flag-gated 0 or 64.
pub fn blaster_effects(classic: bool, spawnflags: i32) -> i32 {
    if classic {
        8
    } else if (spawnflags & 2) != 0 {
        0
    } else if (spawnflags & 1) != 0 {
        64
    } else {
        8
    }
}

/// Blaster defaults: damage 15, speed 1000, sound laser2.
pub const BLASTER_DAMAGE: i32 = 15;
pub const BLASTER_SPEED: f64 = 1000.0;
pub const BLASTER_SOUND: &str = "weapons/laser2.wav";
pub const BLASTER_MEANS: i32 = 33;

/// Crosslevel think: fires when the low byte of server flags covers the spawnflags.
pub fn crosslevel_fires(spawnflags: i32, server_flags: i32) -> bool {
    spawnflags == (server_flags & 255 & spawnflags)
}

/// Crosslevel trigger: ORs spawnflags into server flags.
pub fn crosslevel_or(server_flags: i32, spawnflags: i32) -> i32 {
    server_flags | spawnflags
}

/// Crosslevel target delay default.
pub fn crosslevel_delay(delay: f64) -> f64 {
    if delay != 0.0 {
        delay
    } else {
        1.0
    }
}

/// Earthquake defaults.
pub const QUAKE_COUNT_DEFAULT: i32 = 5;
pub const QUAKE_SPEED_DEFAULT: f64 = 200.0;

/// Earthquake activation sets the end timestamp.
pub fn quake_deadline(now: f64, count: i32) -> f64 {
    now + count as f64
}

/// Earthquake tick reschedules while now is before the deadline.
pub fn quake_alive(now: f64, deadline: f64) -> bool {
    now < deadline
}

/// Earthquake launch z: speed * (100 / mass).
pub fn quake_launch_z(speed: f64, mass: f64) -> f64 {
    speed * (100.0 / mass)
}

// ---------------------------------------------------------------------------
// Live layer (definition/registration + spawn/think/use orchestration).
//
// Port of `src/content/q2/base/entities/targets.ts` (`Q2BaseTargets`
// callbacks/spawn and `q2TargetLaserThink`) onto [`TargetsLiveHost`].
// Pure kernels above stay the decision core; this layer threads the
// host seams exactly as TS defines (trace loop, damage, emit, schedule,
// move/remove/spawn chains). World trace, combat tables, body tables,
// inventory and sound execution stay host-owned behind the trait seam,
// following sibling `q2_dabeam` live style. The aggregator
// `q2_base_entities_live::TargetsLive` spawn already delegates to the
// kernels above; its think/use bodies are stubs and are superseded by
// `TargetsLive` below.
// ---------------------------------------------------------------------------

use crate::q2_dabeam::{
    beam_hit_cleared_spawnflags, beam_hit_continues, beam_hit_spark_needed, dabeam_spark_color,
    dabeam_spark_direction, dabeam_target_center,
};
use crate::q2_missionpack_state::{vec_scale, vec_subtract};
use crate::q2_monster_checkpoint::SavedActorId;
use crate::q2_triggers::movedir;

/// Think callbacks (`Q2BaseTargets.callbacks.think`).
pub const TARGET_LASER_THINK: &str = "target_laser_think";
pub const TARGET_LASER_START: &str = "target_laser_start";
pub const TARGET_LASER_ON: &str = "target_laser_on";
pub const TARGET_LASER_OFF: &str = "target_laser_off";
pub const TARGET_LIGHTRAMP_THINK: &str = "target_lightramp_think";
pub const TARGET_CROSSLEVEL_THINK: &str = "target_crosslevel_target_think";
pub const TARGET_EARTHQUAKE_THINK: &str = "target_earthquake_think";
/// Use callbacks (`Q2BaseTargets.callbacks.use`).
pub const TARGET_LASER_USE: &str = "target_laser_use";
pub const TARGET_LIGHTRAMP_USE: &str = "target_lightramp_use";
pub const TARGET_TENT_USE: &str = "Use_Target_Tent";
pub const TARGET_SPAWNER_USE: &str = "use_target_spawner";
pub const TARGET_BLASTER_USE: &str = "use_target_blaster";
pub const TARGET_CROSSLEVEL_USE: &str = "target_crosslevel_trigger_use";
pub const TARGET_EARTHQUAKE_USE: &str = "target_earthquake_use";
/// Think table (registration source for `Q2LiveCallbacks`).
pub const TARGETS_THINK_CALLBACKS: &[&str] = &[
    TARGET_LASER_THINK,
    TARGET_LASER_START,
    TARGET_LASER_ON,
    TARGET_LASER_OFF,
    TARGET_LIGHTRAMP_THINK,
    TARGET_CROSSLEVEL_THINK,
    TARGET_EARTHQUAKE_THINK,
];
/// Use table.
pub const TARGETS_USE_CALLBACKS: &[&str] = &[
    TARGET_LASER_USE,
    TARGET_LIGHTRAMP_USE,
    TARGET_TENT_USE,
    TARGET_SPAWNER_USE,
    TARGET_BLASTER_USE,
    TARGET_CROSSLEVEL_USE,
    TARGET_EARTHQUAKE_USE,
];
/// Whether a think name is owned by targets.
pub fn is_targets_think(name: &str) -> bool {
    TARGETS_THINK_CALLBACKS.contains(&name)
}
/// Whether a use name is owned by targets.
pub fn is_targets_use(name: &str) -> bool {
    TARGETS_USE_CALLBACKS.contains(&name)
}
/// Spark effect (`q2:laser-sparks`).
pub const LASER_SPARK_EFFECT: &str = "q2:laser-sparks";
/// Laser damage knockback/means/flags (`damage(..., 1, ..., 30, 4)`).
pub const LASER_DAMAGE_KNOCKBACK: i32 = 1;
pub const LASER_DAMAGE_MEANS: i32 = 30;
pub const LASER_DAMAGE_FLAG: i32 = 4;
/// Laser start schedule delay (`game.schedule(entity, 1, laserStart)`).
pub const LASER_START_DELAY: f64 = 1.0;
/// Earthquake sound (`game.sound(self, "world/quake.wav", ...)`).
pub const QUAKE_SOUND: &str = "world/quake.wav";
/// Earthquake sound re-arm seconds (`now + 0.5`).
pub const QUAKE_SOUND_REARM: f64 = 0.5;
/// Earthquake shake amplitude (`(random() * 2 - 1) * 150`).
pub const QUAKE_SHAKE: f64 = 150.0;
/// Earthquake fallback mass (`combat.read(player)?.mass ?? 200`).
pub const QUAKE_FALLBACK_MASS: f64 = 200.0;

/// f64 normalize (zero stays zero). `q1_types::normalize` frounds to
/// f32 and does not match the Q2 TS double normalize, so the minimal
/// piece lives here.
fn vec_normalize(v: [f64; 3]) -> [f64; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len == 0.0 {
        v
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}
/// Laser aim direction: normalize(center - origin).
pub fn laser_direction(center: [f64; 3], origin: [f64; 3]) -> [f64; 3] {
    vec_normalize(vec_subtract(center, origin))
}
/// Whether the recomputed direction retargets the beam.
pub fn laser_direction_changed(new_dir: [f64; 3], old_dir: [f64; 3]) -> bool {
    new_dir[0] != old_dir[0] || new_dir[1] != old_dir[1] || new_dir[2] != old_dir[2]
}
/// Tracking-bit read.
pub fn laser_tracking(spawnflags: i32) -> bool {
    (spawnflags & LASER_TRACK_FLAG) != 0
}
/// Laser damage gate: combat damageable and not laser-immune. The
/// dabeam 4-arg gate adds flags/owner checks the TS laser lacks.
pub fn laser_damage_gate(can_take_damage: bool, laser_immune: bool) -> bool {
    can_take_damage && !laser_immune
}
/// Spark gate: world contact before full range with the track bit set.
pub fn laser_spark_needed(fraction: f64, spawnflags: i32) -> bool {
    fraction < 1.0 && beam_hit_spark_needed(spawnflags)
}
/// Lightramp elapsed gate helpers.
pub fn ramp_elapsed(now: f64, timestamp: f64) -> f64 {
    now - timestamp
}
/// Reschedule while elapsed is before speed.
pub fn ramp_should_schedule(elapsed: f64, speed: f64) -> bool {
    elapsed < speed
}
/// Flag-1 ping-pong swap gate.
pub fn ramp_should_swap(spawnflags: i32) -> bool {
    (spawnflags & 1) != 0
}
/// Swapped endpoints (z preserved).
pub fn ramp_swapped(movedir: [f64; 3]) -> [f64; 3] {
    [movedir[1], movedir[0], movedir[2]]
}
/// Earthquake sound gate.
pub fn quake_sound_due(wait: f64, now: f64) -> bool {
    wait < now
}
/// Next sound deadline.
pub fn quake_next_wait(now: f64) -> f64 {
    now + QUAKE_SOUND_REARM
}
/// Quake shake component (`(random() * 2 - 1) * 150`).
pub fn quake_shake(rand: f64) -> f64 {
    (rand * 2.0 - 1.0) * QUAKE_SHAKE
}
/// Quake launch velocity from body velocity plus two shake draws.
pub fn quake_launch_velocity(
    base: [f64; 3],
    rand_x: f64,
    rand_y: f64,
    speed: f64,
    mass: f64,
) -> [f64; 3] {
    [
        base[0] + quake_shake(rand_x),
        base[1] + quake_shake(rand_y),
        quake_launch_z(speed, mass),
    ]
}
/// Earthquake count default.
pub fn quake_count_default(count: i32) -> i32 {
    if count != 0 {
        count
    } else {
        QUAKE_COUNT_DEFAULT
    }
}

/// Target body view for the laser tracking read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaserTargetBody {
    pub origin: [f64; 3],
    pub min: [f64; 3],
    pub max: [f64; 3],
}
/// One laser trace result (`services.host.trace`).
#[derive(Clone, Debug, PartialEq)]
pub struct LaserTrace {
    pub end: [f64; 3],
    pub hit: Option<SavedActorId>,
    pub fraction: f64,
    pub contact_plane: bool,
    pub contact_normal: [f64; 3],
}

/// Host seam for the targets live layer. Mirrors the `Q2GameServices`
/// calls `targets.ts` makes; all methods default to honest no-ops so
/// in-crate hosts compile. A real host overrides what it executes.
pub trait TargetsLiveHost {
    fn now(&self) -> f64 {
        0.0
    }
    fn frame_seconds(&self) -> f64 {
        0.1
    }
    fn random(&mut self) -> f64 {
        0.5
    }
    fn body_origin(&self, _actor: SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    fn body_angles(&self, _actor: SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    fn target_body(&self, _actor: SavedActorId) -> Option<LaserTargetBody> {
        None
    }
    fn movedir_of(&self, _actor: SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    fn spawnflags_of(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn damage_of(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn frame_of(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn skin_of(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn render_flags_of(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn speed_of(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    fn timestamp_of(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    fn wait_of(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    fn count_of(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn delay_of(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    fn enemy_of(&self, _actor: SavedActorId) -> Option<SavedActorId> {
        None
    }
    fn activator_of(&self, _actor: SavedActorId) -> Option<SavedActorId> {
        None
    }
    fn target_of(&self, _actor: SavedActorId) -> String {
        String::new()
    }
    fn message_of(&self, _actor: SavedActorId) -> String {
        String::new()
    }
    fn spawn_style_of(&self, _actor: SavedActorId) -> i32 {
        0
    }
    fn classname_of(&self, _actor: SavedActorId) -> Option<String> {
        None
    }
    fn motion_of(&self, _actor: SavedActorId) -> String {
        String::new()
    }
    fn has_entity(&self, _actor: SavedActorId) -> bool {
        true
    }
    fn is_monster(&self, _actor: SavedActorId) -> bool {
        false
    }
    fn is_player(&self, _actor: SavedActorId) -> bool {
        false
    }
    fn can_take_damage(&self, _actor: SavedActorId) -> bool {
        false
    }
    fn laser_immune(&self, _actor: SavedActorId) -> bool {
        false
    }
    fn combat_mass(&self, _actor: SavedActorId) -> Option<f64> {
        None
    }
    fn targets(&self, _targetname: &str) -> Vec<SavedActorId> {
        Vec::new()
    }
    fn players(&self) -> Vec<SavedActorId> {
        Vec::new()
    }
    fn player_body_velocity(&self, _player: SavedActorId) -> Option<[f64; 3]> {
        None
    }
    fn player_ground(&self, _player: SavedActorId) -> Option<SavedActorId> {
        None
    }
    fn resolve_owned(&self, _player: SavedActorId) -> Option<SavedActorId> {
        None
    }
    fn edition_classic(&self) -> bool {
        true
    }
    fn deathmatch(&self) -> bool {
        false
    }
    fn server_flags(&self) -> i32 {
        0
    }
    fn trace_laser(
        &self,
        _start: [f64; 3],
        end: [f64; 3],
        _ignore: SavedActorId,
        _exclude: &[SavedActorId],
    ) -> LaserTrace {
        LaserTrace {
            end,
            hit: None,
            fraction: 1.0,
            contact_plane: false,
            contact_normal: [0.0, 0.0, 0.0],
        }
    }
    fn set_movedir(&mut self, _actor: SavedActorId, _movedir: [f64; 3]) {}
    fn set_spawnflags(&mut self, _actor: SavedActorId, _flags: i32) {}
    fn set_visible(&mut self, _actor: SavedActorId, _visible: bool) {}
    fn set_frame(&mut self, _actor: SavedActorId, _frame: i32) {}
    fn set_skin(&mut self, _actor: SavedActorId, _skin: i32) {}
    fn set_render_flags(&mut self, _actor: SavedActorId, _flags: i32) {}
    fn set_damage(&mut self, _actor: SavedActorId, _damage: i32) {}
    fn set_speed(&mut self, _actor: SavedActorId, _speed: f64) {}
    fn set_use(&mut self, _actor: SavedActorId, _use: Option<&str>) {}
    fn set_angles(&mut self, _actor: SavedActorId, _angles: [f64; 3]) {}
    fn set_bounds(&mut self, _actor: SavedActorId, _min: [f64; 3], _max: [f64; 3]) {}
    fn set_enemy(&mut self, _actor: SavedActorId, _enemy: Option<SavedActorId>) {}
    fn set_activator(&mut self, _actor: SavedActorId, _activator: Option<SavedActorId>) {}
    fn set_timestamp(&mut self, _actor: SavedActorId, _ts: f64) {}
    fn set_wait(&mut self, _actor: SavedActorId, _wait: f64) {}
    fn set_count(&mut self, _actor: SavedActorId, _count: i32) {}
    fn set_velocity(&mut self, _actor: SavedActorId, _velocity: [f64; 3]) {}
    fn set_ground(&mut self, _actor: SavedActorId, _ground: Option<SavedActorId>) {}
    fn set_motion(&mut self, _actor: SavedActorId, _kind: &str) {}
    fn set_server_flags(&mut self, _flags: i32) {}
    #[allow(clippy::too_many_arguments)]
    fn deal_damage(
        &mut self,
        _target: SavedActorId,
        _inflictor: SavedActorId,
        _attacker: Option<SavedActorId>,
        _amount: i32,
        _knockback: i32,
        _direction: [f64; 3],
        _point: [f64; 3],
        _normal: [f64; 3],
        _means: i32,
        _flags: i32,
    ) {
    }
    fn emit_laser_beam(
        &mut self,
        _actor: SavedActorId,
        _start: [f64; 3],
        _end: [f64; 3],
        _width: i32,
        _color: i32,
        _visible: bool,
    ) {
    }
    fn emit_laser_sparks(
        &mut self,
        _origin: [f64; 3],
        _direction: [f64; 3],
        _count: i32,
        _color: i32,
    ) {
    }
    fn emit_visibility(&mut self, _actor: SavedActorId, _visible: bool) {}
    fn emit_lightstyle(&mut self, _style: i32, _pattern: char) {}
    fn emit_temp_effect(&mut self, _effect: &str, _origin: [f64; 3]) {}
    fn schedule(&mut self, _actor: SavedActorId, _think: &str, _delay: f64) {}
    fn cancel(&mut self, _actor: SavedActorId) {}
    fn remove(&mut self, _actor: SavedActorId) {}
    fn sound(&mut self, _actor: SavedActorId, _path: &str) {}
    fn diagnostic(&mut self, _msg: String) {}
    fn use_targets(&mut self, _actor: SavedActorId, _activator: SavedActorId) {}
    fn spawn_entity(
        &mut self,
        _classname: &str,
        _origin: &str,
        _angles: &str,
    ) -> Option<SavedActorId> {
        None
    }
    fn is_live(&self, _actor: SavedActorId) -> bool {
        true
    }
    fn unlink(&mut self, _actor: SavedActorId) {}
    fn kill_box(&mut self, _actor: SavedActorId) {}
    fn link(&mut self, _actor: SavedActorId) {}
    #[allow(clippy::too_many_arguments)]
    fn fire_blaster(
        &mut self,
        _actor: SavedActorId,
        _origin: [f64; 3],
        _movedir: [f64; 3],
        _damage: i32,
        _speed: f64,
        _effects: i32,
        _hyper: bool,
        _means: i32,
    ) {
    }
}

/// Targets live dispatch (stateless; the host entity table holds the
/// laser/ramp/quake fields). Bodies mirror `targets.ts` exactly.
#[derive(Clone, Copy, Debug, Default)]
pub struct TargetsLive;

impl TargetsLive {
    /// `target_laser_think` (`q2TargetLaserThink`).
    pub fn laser_think(&mut self, actor: SavedActorId, host: &mut dyn TargetsLiveHost) {
        let origin = host.body_origin(actor);
        let mut spawnflags = host.spawnflags_of(actor);
        let count = laser_spark_count(laser_tracking(spawnflags));
        let mut movedir = host.movedir_of(actor);
        // Tracking read: retarget onto the enemy center and set the bit on change.
        if let Some(enemy) = host.enemy_of(actor) {
            if let Some(body) = host.target_body(enemy) {
                let center = dabeam_target_center(body.origin, body.min, body.max);
                let direction = laser_direction(center, origin);
                if laser_direction_changed(direction, movedir) {
                    spawnflags |= LASER_TRACK_FLAG;
                    host.set_spawnflags(actor, spawnflags);
                }
                movedir = direction;
                host.set_movedir(actor, movedir);
            }
        }
        let end = laser_end(origin, movedir);
        let mut start = origin;
        let mut terminal;
        let mut ignore = actor;
        let mut passed: Vec<SavedActorId> = Vec::new();
        let damage = host.damage_of(actor);
        let skin = host.skin_of(actor);
        let frame = host.frame_of(actor);
        let activator = host.activator_of(actor);
        loop {
            let trace = host.trace_laser(start, end, ignore, &passed);
            terminal = trace.end;
            if let Some(hit) = trace.hit {
                if laser_damage_gate(host.can_take_damage(hit), host.laser_immune(hit)) {
                    host.deal_damage(
                        hit,
                        actor,
                        activator,
                        damage,
                        LASER_DAMAGE_KNOCKBACK,
                        movedir,
                        trace.end,
                        [0.0, 0.0, 0.0],
                        LASER_DAMAGE_MEANS,
                        LASER_DAMAGE_FLAG,
                    );
                }
            }
            match trace.hit {
                Some(hit) if beam_hit_continues(host.is_monster(hit), host.is_player(hit)) => {
                    passed.push(hit);
                    ignore = hit;
                    start = trace.end;
                }
                _ => {
                    if laser_spark_needed(trace.fraction, spawnflags) {
                        spawnflags = beam_hit_cleared_spawnflags(spawnflags);
                        host.set_spawnflags(actor, spawnflags);
                        host.emit_laser_sparks(
                            trace.end,
                            dabeam_spark_direction(trace.contact_plane, trace.contact_normal),
                            count,
                            dabeam_spark_color(skin as u32) as i32,
                        );
                    }
                    break;
                }
            }
        }
        host.emit_laser_beam(actor, origin, terminal, frame, skin, true);
        host.schedule(actor, TARGET_LASER_THINK, host.frame_seconds());
    }
    /// `target_laser_on` (`laserOn`).
    pub fn laser_on(&mut self, actor: SavedActorId, host: &mut dyn TargetsLiveHost) {
        if host.activator_of(actor).is_none() {
            host.set_activator(actor, Some(actor));
        }
        host.set_spawnflags(
            actor,
            host.spawnflags_of(actor) | LASER_TRACK_FLAG | LASER_ON_FLAG,
        );
        host.set_visible(actor, true);
        self.laser_think(actor, host);
    }
    /// `target_laser_off` (`laserOff`).
    pub fn laser_off(&mut self, actor: SavedActorId, host: &mut dyn TargetsLiveHost) {
        host.set_spawnflags(actor, host.spawnflags_of(actor) & !LASER_ON_FLAG);
        host.set_visible(actor, false);
        host.cancel(actor);
        host.emit_visibility(actor, false);
        let origin = host.body_origin(actor);
        host.emit_laser_beam(
            actor,
            origin,
            origin,
            host.frame_of(actor),
            host.skin_of(actor),
            false,
        );
    }
    /// `target_laser_use` (`laserUse`).
    pub fn laser_use(
        &mut self,
        actor: SavedActorId,
        _other: SavedActorId,
        activator: SavedActorId,
        host: &mut dyn TargetsLiveHost,
    ) {
        host.set_activator(actor, Some(activator));
        if laser_on(host.spawnflags_of(actor)) {
            self.laser_off(actor, host);
        } else {
            self.laser_on(actor, host);
        }
    }
    /// `target_laser_start` (`laserStart`).
    pub fn laser_start(&mut self, actor: SavedActorId, host: &mut dyn TargetsLiveHost) {
        let flags = host.spawnflags_of(actor);
        host.set_frame(actor, laser_width(flags));
        host.set_render_flags(actor, host.render_flags_of(actor) | LASER_RENDER_FLAGS);
        host.set_skin(actor, laser_skin(flags));
        if host.enemy_of(actor).is_none() {
            let target = host.target_of(actor);
            if !target.is_empty() {
                let found = host.targets(&target).into_iter().next();
                host.set_enemy(actor, found);
                if found.is_none() {
                    host.diagnostic(format!("target_laser has missing target {target}"));
                }
            } else {
                host.set_movedir(actor, movedir(host.body_angles(actor)));
                host.set_angles(actor, [0.0, 0.0, 0.0]);
            }
        }
        host.set_damage(actor, laser_damage_default(host.damage_of(actor)));
        host.set_bounds(actor, LASER_BOUNDS[0], LASER_BOUNDS[1]);
        host.set_use(actor, Some(TARGET_LASER_USE));
        if laser_on(host.spawnflags_of(actor)) {
            self.laser_on(actor, host);
        } else {
            self.laser_off(actor, host);
        }
    }
    /// `target_lightramp_think` (`rampThink`).
    pub fn ramp_think(&mut self, actor: SavedActorId, host: &mut dyn TargetsLiveHost) {
        let Some(enemy) = host.enemy_of(actor) else {
            return;
        };
        if !host.has_entity(enemy) {
            return;
        }
        let elapsed = ramp_elapsed(host.now(), host.timestamp_of(actor));
        let md = host.movedir_of(actor);
        let from = md[0] as i32;
        let to = md[1] as i32;
        let level = lightramp_level(from, to, elapsed, host.speed_of(actor));
        host.emit_lightstyle(host.spawn_style_of(enemy), level);
        if ramp_should_schedule(elapsed, host.speed_of(actor)) {
            host.schedule(actor, TARGET_LIGHTRAMP_THINK, host.frame_seconds());
        } else if ramp_should_swap(host.spawnflags_of(actor)) {
            host.set_movedir(actor, ramp_swapped(md));
        }
    }
    /// `target_lightramp_use` (`rampUse`).
    pub fn ramp_use(&mut self, actor: SavedActorId, host: &mut dyn TargetsLiveHost) {
        let known = host.enemy_of(actor).filter(|enemy| host.has_entity(*enemy));
        if known.is_none() {
            let target = host.target_of(actor);
            for candidate in host.targets(&target) {
                match host.classname_of(candidate).as_deref() {
                    Some("light") => host.set_enemy(actor, Some(candidate)),
                    other => host.diagnostic(format!(
                        "target_lightramp target {} is not a light",
                        other.unwrap_or_default()
                    )),
                }
            }
            if host.enemy_of(actor).is_none() {
                host.diagnostic(format!("target_lightramp missing target {target}"));
                host.remove(actor);
                return;
            }
        }
        host.set_timestamp(actor, host.now());
        self.ramp_think(actor, host);
    }
    /// `Use_Target_Tent` (`tempUse`).
    pub fn temp_use(&mut self, actor: SavedActorId, host: &mut dyn TargetsLiveHost) {
        let effect = temp_effect(host.spawn_style_of(actor));
        host.emit_temp_effect(&effect, host.body_origin(actor));
    }
    /// `use_target_spawner` (`spawnerUse`).
    pub fn spawner_use(&mut self, actor: SavedActorId, host: &mut dyn TargetsLiveHost) {
        let origin = host.body_origin(actor);
        let angles = host.body_angles(actor);
        let origin_str = format!("{} {} {}", origin[0], origin[1], origin[2]);
        let angles_str = format!("{} {} {}", angles[0], angles[1], angles[2]);
        let target = host.target_of(actor);
        let Some(spawned) = host.spawn_entity(&target, &origin_str, &angles_str) else {
            return;
        };
        if !host.is_live(spawned) {
            return;
        }
        host.unlink(spawned);
        host.kill_box(spawned);
        host.link(spawned);
        if host.speed_of(actor) != 0.0 {
            host.set_velocity(spawned, host.movedir_of(actor));
            let motion = host.motion_of(spawned);
            host.set_motion(spawned, &motion);
        }
    }
    /// `use_target_blaster` (`blasterUse`).
    pub fn blaster_use(&mut self, actor: SavedActorId, host: &mut dyn TargetsLiveHost) {
        let effects = blaster_effects(host.edition_classic(), host.spawnflags_of(actor));
        host.fire_blaster(
            actor,
            host.body_origin(actor),
            host.movedir_of(actor),
            host.damage_of(actor),
            host.speed_of(actor),
            effects,
            false,
            BLASTER_MEANS,
        );
        host.sound(actor, BLASTER_SOUND);
    }
    /// `target_crosslevel_trigger_use` (`crosslevelUse`).
    pub fn crosslevel_use(&mut self, actor: SavedActorId, host: &mut dyn TargetsLiveHost) {
        host.set_server_flags(crosslevel_or(
            host.server_flags(),
            host.spawnflags_of(actor),
        ));
        host.remove(actor);
    }
    /// `target_crosslevel_target_think` (`crosslevelThink`).
    pub fn crosslevel_think(&mut self, actor: SavedActorId, host: &mut dyn TargetsLiveHost) {
        if crosslevel_fires(host.spawnflags_of(actor), host.server_flags()) {
            host.use_targets(actor, actor);
            host.remove(actor);
        }
    }
    /// `target_earthquake_think` (`quakeThink`).
    pub fn quake_think(&mut self, actor: SavedActorId, host: &mut dyn TargetsLiveHost) {
        let now = host.now();
        if quake_sound_due(host.wait_of(actor), now) {
            host.sound(actor, QUAKE_SOUND);
            host.set_wait(actor, quake_next_wait(now));
        }
        for player in host.players() {
            let Some(base) = host.player_body_velocity(player) else {
                continue;
            };
            let Some(owned) = host.resolve_owned(player) else {
                continue;
            };
            if host.player_ground(player).is_none() {
                continue;
            }
            let mass = host.combat_mass(player).unwrap_or(QUAKE_FALLBACK_MASS);
            let rand_x = host.random();
            let rand_y = host.random();
            let velocity = quake_launch_velocity(base, rand_x, rand_y, host.speed_of(actor), mass);
            host.set_ground(owned, None);
            host.set_velocity(owned, velocity);
        }
        if quake_alive(host.now(), host.timestamp_of(actor)) {
            host.schedule(actor, TARGET_EARTHQUAKE_THINK, host.frame_seconds());
        }
    }
    /// `target_earthquake_use` (`quakeUse`).
    pub fn quake_use(
        &mut self,
        actor: SavedActorId,
        _other: SavedActorId,
        activator: SavedActorId,
        host: &mut dyn TargetsLiveHost,
    ) {
        host.set_timestamp(actor, quake_deadline(host.now(), host.count_of(actor)));
        host.set_wait(actor, 0.0);
        host.set_activator(actor, Some(activator));
        host.schedule(actor, TARGET_EARTHQUAKE_THINK, host.frame_seconds());
    }
    /// Spawn dispatch (`Q2BaseTargets::spawn`); `false` = unserved.
    pub fn spawn(
        &mut self,
        actor: SavedActorId,
        classname: &str,
        host: &mut dyn TargetsLiveHost,
    ) -> bool {
        match classname {
            "target_temp_entity" => {
                host.set_use(actor, Some(TARGET_TENT_USE));
                true
            }
            "target_spawner" => {
                host.set_visible(actor, false);
                let speed = host.speed_of(actor);
                if speed != 0.0 {
                    let dir = movedir(host.body_angles(actor));
                    host.set_movedir(actor, vec_scale(dir, speed));
                    host.set_angles(actor, [0.0, 0.0, 0.0]);
                }
                host.set_use(actor, Some(TARGET_SPAWNER_USE));
                true
            }
            "target_blaster" => {
                host.set_visible(actor, false);
                let damage = host.damage_of(actor);
                host.set_damage(actor, if damage != 0 { damage } else { BLASTER_DAMAGE });
                let speed = host.speed_of(actor);
                host.set_speed(actor, if speed != 0.0 { speed } else { BLASTER_SPEED });
                host.set_movedir(actor, movedir(host.body_angles(actor)));
                host.set_angles(actor, [0.0, 0.0, 0.0]);
                host.set_use(actor, Some(TARGET_BLASTER_USE));
                true
            }
            "target_crosslevel_trigger" => {
                host.set_visible(actor, false);
                host.set_use(actor, Some(TARGET_CROSSLEVEL_USE));
                true
            }
            "target_crosslevel_target" => {
                host.set_visible(actor, false);
                host.schedule(
                    actor,
                    TARGET_CROSSLEVEL_THINK,
                    crosslevel_delay(host.delay_of(actor)),
                );
                true
            }
            "target_laser" => {
                host.schedule(actor, TARGET_LASER_START, LASER_START_DELAY);
                true
            }
            "target_lightramp" => {
                let message = host.message_of(actor);
                let target = host.target_of(actor);
                let deathmatch = host.deathmatch();
                if !lightramp_valid(&message, &target, deathmatch) {
                    if !deathmatch {
                        host.diagnostic(format!("Invalid target_lightramp {message}"));
                    }
                    host.remove(actor);
                    return true;
                }
                let (from, to) = lightramp_endpoints(&message).unwrap_or((0, 0));
                host.set_movedir(actor, [from as f64, to as f64, 0.0]);
                host.set_timestamp(actor, 0.0);
                host.set_use(actor, Some(TARGET_LIGHTRAMP_USE));
                true
            }
            "target_earthquake" => {
                host.set_visible(actor, false);
                host.set_count(actor, quake_count_default(host.count_of(actor)));
                let speed = host.speed_of(actor);
                host.set_speed(
                    actor,
                    if speed != 0.0 {
                        speed
                    } else {
                        QUAKE_SPEED_DEFAULT
                    },
                );
                host.set_timestamp(actor, 0.0);
                host.set_wait(actor, 0.0);
                host.set_use(actor, Some(TARGET_EARTHQUAKE_USE));
                true
            }
            _ => false,
        }
    }
}

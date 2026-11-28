// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rogue/missionpack spawn kernels. Pure core of
//! `src/content/q2/missionpacks/monsters/spawn.ts` and `widow/death.ts`.
//! Trace and entity wiring stay host-bound.

/// Rogue spawn ground trace mask extras.
pub const GROUND_MASK: i32 = 56;
/// Rogue ground probe legs (+/-36).
pub const GROUND_PROBE: f64 = 36.0;
/// Rogue ground corner tolerance (18).
pub const GROUND_TOLERANCE: f64 = 18.0;
/// Ground corner probe offset (1 above/below).
pub const GROUND_CORNER: f64 = 1.0;
/// Widow gib lifetimes: fade (sized 20, small 5), unfaded (sized 60, small 25),
/// plus random (sized 15, small 10).
pub fn widow_gib_lifetime(fade: bool, sized: bool, random: f64) -> f64 {
    (if fade {
        if sized {
            20.0
        } else {
            5.0
        }
    } else if sized {
        60.0
    } else {
        25.0
    }) + random * if sized { 15.0 } else { 10.0 }
}
/// Widow sized gib angular velocity caps (400, 400, 200).
pub const SIZED_SPIN: [f64; 3] = [400.0, 400.0, 200.0];
/// Widow unsized gib angular velocity caps (600, 600, 600).
pub const UNSIZED_SPIN: f64 = 600.0;
/// Widow sized gib gravity (0.25) and z floor (350 + 100r).
pub const SIZED_GRAVITY: f64 = 0.25;
pub const SIZED_Z_BASE: f64 = 350.0;
pub const SIZED_Z_SPREAD: f64 = 100.0;
/// Widow sized gib bounds extent: 10 for widow2 gib2, else 5.
pub fn widow_gib_size(widow2_gib2: bool) -> f64 {
    if widow2_gib2 {
        10.0
    } else {
        5.0
    }
}
/// Widow gib center nudge (-1 per axis).
pub const GIB_NUDGE: f64 = -1.0;
/// Widow effect defaults.
pub const WIDOW_EFFECT: &str = "q2:explosion1";

// ---------------------------------------------------------------------------
// Search execution (`missionpacks/monsters/spawn.ts`
// `findRogueSpawnPoint`, `checkRogueSpawnPoint`,
// `checkRogueGroundSpawnPoint`, `rogueSpawnGrow`, `spawnGrowThink`).
// Trace loops run over the existing [`Q2MonsterHost`] seam
// (`trace_ground` / `point_contents` / `spawn_grow`); the seam has no
// bounds or contents slot, so `bounds` is carried for the host trace
// shape exactly as in `q2_monster_director`, and the TS
// `trace.kind === "q1"` / `contents` gates have no seam field and are
// not faked. Entity creation stays in the host's `spawn_grow`.
// ---------------------------------------------------------------------------

use crate::q2_callbacks::CallbackFamily;
use crate::q2_gibs::GIB_TOUCH_CALLBACK;
use crate::q2_live_callbacks::Q2LiveCallbacks;
use crate::q2_monster_ai::monster_solid_mask;
use crate::q2_monster_director::{GroundTrace, Q2MonsterDirector, Q2MonsterHost};
use crate::q2_widow as widow_kernels;

/// Spawn-grow classname (`game.create("spawngro")`).
pub const SPAWNGRO_CLASSNAME: &str = "spawngro";
/// Rogue spawn-grow think callback (`rogueSpawnCallbacks`).
pub const ROGUE_SPAWNGROW_THINK: &str = "q2:rogue/spawngrow_think";
/// Spawn-grow render flags (32768).
pub const SPAWNGROW_RENDER_FLAGS: i32 = 32768;
/// Spawn-grow one-shot effect bit (`0x10000000`, set unless size 2).
pub const SPAWNGROW_EFFECT_BIT: i32 = 0x10000000;
/// Spawn-grow think interval (0.1).
pub const SPAWNGROW_THINK_INTERVAL: f64 = 0.1;
/// Find-spawn first-trace mask extra (`monsterSolidMask | 0x10000`).
pub const FIND_SPAWN_MASK_EXTRA: i32 = 0x10000;

/// `sourceTraceWorld` (`rogue-common.ts`): the trace hit nothing, the
/// world, or the host world actor. Over the seam, `hit_actor: None`
/// covers the none/world hits.
pub fn source_trace_world(host: &dyn Q2MonsterHost, trace: &GroundTrace) -> bool {
    trace.hit_actor.is_none() || trace.hit_actor == Some(host.world_actor())
}

/// `findRogueSpawnPoint`: the start point, or the elevated trace end
/// when the start is solid, all-solid, or non-world.
pub fn find_rogue_spawn_point(
    host: &dyn Q2MonsterHost,
    start: [f64; 3],
    bounds: ([f64; 3], [f64; 3]),
    max_move_up: f64,
    rerelease: bool,
) -> Option<[f64; 3]> {
    let _ = bounds;
    let mask = monster_solid_mask(rerelease);
    let trace = host.trace_ground(start, start, 0, mask | FIND_SPAWN_MASK_EXTRA);
    if trace.start_solid || trace.all_solid || !source_trace_world(host, &trace) {
        let from = [start[0], start[1], start[2] + max_move_up];
        let trace = host.trace_ground(from, start, 0, mask);
        return if trace.start_solid || trace.all_solid {
            None
        } else {
            Some(trace.end)
        };
    }
    Some(start)
}

/// `checkRogueSpawnPoint`: non-zero bounds, not solid, world-only hit.
pub fn check_rogue_spawn_point(
    host: &dyn Q2MonsterHost,
    origin: [f64; 3],
    bounds: ([f64; 3], [f64; 3]),
    rerelease: bool,
) -> bool {
    if (bounds.0[0] == 0.0 && bounds.0[1] == 0.0 && bounds.0[2] == 0.0)
        || (bounds.1[0] == 0.0 && bounds.1[1] == 0.0 && bounds.1[2] == 0.0)
    {
        return false;
    }
    let trace = host.trace_ground(origin, origin, 0, monster_solid_mask(rerelease));
    !trace.start_solid && !trace.all_solid && source_trace_world(host, &trace)
}

/// `checkRogueGroundSpawnPoint`: spawn-point sanity, drop trace, the
/// four-corner support probe, then center and per-corner 36-unit
/// probes within the 18-unit mid tolerance. The corner probes run at
/// the absolute corner `x/y` (`{ ...start, ...corner }` in TS).
pub fn check_rogue_ground_spawn_point(
    host: &dyn Q2MonsterHost,
    origin: [f64; 3],
    bounds: ([f64; 3], [f64; 3]),
    height: f64,
    gravity: f64,
    rerelease: bool,
) -> bool {
    if !check_rogue_spawn_point(host, origin, bounds, rerelease) {
        return false;
    }
    let mask = monster_solid_mask(rerelease);
    let mut stop = [origin[0], origin[1], origin[2] + bounds.0[2] - height];
    let trace = host.trace_ground(origin, stop, 0, mask | GROUND_MASK);
    if trace.fraction >= 1.0 {
        return false;
    }
    let min = [
        trace.end[0] + bounds.0[0],
        trace.end[1] + bounds.0[1],
        trace.end[2] + bounds.0[2],
    ];
    let max = [
        trace.end[0] + bounds.1[0],
        trace.end[1] + bounds.1[1],
        trace.end[2] + bounds.1[2],
    ];
    let corners = [
        [min[0], min[1]],
        [min[0], max[1]],
        [max[0], min[1]],
        [max[0], max[1]],
    ];
    let corner_z = if gravity > 0.0 {
        max[2] + GROUND_CORNER
    } else {
        min[2] - GROUND_CORNER
    };
    if corners
        .iter()
        .all(|corner| host.point_contents([corner[0], corner[1], corner_z]) == 1)
    {
        return true;
    }
    let mut start = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5, min[2]];
    stop = [start[0], start[1], stop[2]];
    let trace = host.trace_ground(start, stop, 0, mask);
    if trace.fraction == 1.0 {
        return false;
    }
    let mid = trace.end[2]
        + if gravity < 0.0 {
            bounds.0[2]
        } else {
            -bounds.1[2]
        };
    start = [
        start[0],
        start[1],
        if gravity < 0.0 { min[2] } else { max[2] },
    ];
    stop = [
        stop[0],
        stop[1],
        start[2]
            + if gravity < 0.0 {
                -GROUND_PROBE
            } else {
                GROUND_PROBE
            },
    ];
    for corner in corners {
        let trace = host.trace_ground(
            [corner[0], corner[1], start[2]],
            [corner[0], corner[1], stop[2]],
            0,
            mask,
        );
        if trace.fraction == 1.0
            || (if gravity > 0.0 {
                trace.end[2] - mid
            } else {
                mid - trace.end[2]
            }) > GROUND_TOLERANCE
        {
            return false;
        }
    }
    true
}

/// `randomAngles`: the TS loop draws twice and keeps the second
/// triple; each axis is `floor(random * 360)`.
pub fn rogue_random_angles(host: &mut dyn Q2MonsterHost) -> [f64; 3] {
    let mut angles = [0.0, 0.0, 0.0];
    for _ in 0..2 {
        angles = [
            (host.random() * 360.0).floor(),
            (host.random() * 360.0).floor(),
            (host.random() * 360.0).floor(),
        ];
    }
    angles
}

/// `rogueSpawnGrow` model by size: `size <= 1` spawngro2, `2`
/// spawngro3, anything else spawngro.
pub fn rogue_spawn_grow_model(size: i32) -> &'static str {
    if size <= 1 {
        "models/items/spawngro2/tris.md2"
    } else if size == 2 {
        "models/items/spawngro3/tris.md2"
    } else {
        "models/items/spawngro/tris.md2"
    }
}

/// `rogueSpawnGrow` spawn fields the host stamps on
/// `game.create("spawngro")` (schedule/link/show after stamping).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RogueSpawnGrowSpec {
    pub classname: &'static str,
    pub model: &'static str,
    pub render_flags: i32,
    /// `entity.wait = now + (size === 2 ? 2 : 0.3)`.
    pub wait: f64,
    /// `size !== 2` ORs [`SPAWNGROW_EFFECT_BIT`] into `effects`.
    pub add_effect_bit: bool,
    pub solid: &'static str,
    pub motion: &'static str,
    pub schedule: f64,
    pub think: &'static str,
}

/// `rogueSpawnGrow` field setup for `size` at `now`.
pub fn rogue_spawn_grow_spec(size: i32, now: f64) -> RogueSpawnGrowSpec {
    RogueSpawnGrowSpec {
        classname: SPAWNGRO_CLASSNAME,
        model: rogue_spawn_grow_model(size),
        render_flags: SPAWNGROW_RENDER_FLAGS,
        wait: now + if size == 2 { 2.0 } else { 0.3 },
        add_effect_bit: size != 2,
        solid: "none",
        motion: "stationary",
        schedule: SPAWNGROW_THINK_INTERVAL,
        think: ROGUE_SPAWNGROW_THINK,
    }
}

/// `rogueSpawnGrow` execution over the host seam: the host creates
/// the `spawngro` per [`rogue_spawn_grow_spec`] and schedules
/// [`rogue_spawn_grow_think`] (`Q2MonsterHost::spawn_grow`).
pub fn rogue_spawn_grow(host: &mut dyn Q2MonsterHost, origin: [f64; 3], size: i32) {
    host.spawn_grow(origin, size);
}

/// Rogue `spawnGrowThink` entity fields read each think (`frame`,
/// `wait`, `effects`, `nextThink`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RogueSpawnGrowState {
    pub frame: i32,
    pub wait: f64,
    pub effects: i32,
    pub next_think: Option<f64>,
}

/// One rogue `spawnGrowThink` outcome. The angles move applies in
/// both arms (TS moves before the remove check); `Continue` also
/// shows the entity and reschedules after `delay`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RogueSpawnGrowThinkStep {
    Remove {
        angles: [f64; 3],
    },
    Continue {
        angles: [f64; 3],
        frame: i32,
        delay: f64,
    },
}

/// `spawnGrowThink`: random re-angle, frame up before `wait`, frame
/// down after it; past `wait` the one-shot effect bit or frame 0
/// removes the growth instead. Reschedule delay is
/// `(nextThink ?? now) + 0.1 - now`.
pub fn rogue_spawn_grow_think(
    host: &mut dyn Q2MonsterHost,
    state: &RogueSpawnGrowState,
) -> RogueSpawnGrowThinkStep {
    let angles = rogue_random_angles(host);
    let now = host.now();
    let mut frame = state.frame;
    if now < state.wait && frame < 2 {
        frame += 1;
    }
    if now >= state.wait {
        if (state.effects & SPAWNGROW_EFFECT_BIT) != 0 || frame == 0 {
            return RogueSpawnGrowThinkStep::Remove { angles };
        }
        frame -= 1;
    }
    let delay = state.next_think.unwrap_or(now) + SPAWNGROW_THINK_INTERVAL - now;
    RogueSpawnGrowThinkStep::Continue {
        angles,
        frame,
        delay,
    }
}

// ---------------------------------------------------------------------------
// Live rogue creation (`missionpacks/monsters/spawn.ts`
// `createRogueMonster`, `createRogueGroundMonster`). The host creates
// the entity through [`Q2MonsterHost::summon_monster`]; the director
// admits it through `spawnSummoned`. Pitch/roll ride the angles in the
// plan; the host places the body from the yaw (existing seam limit,
// documented, not faked). Trace kernels above stay the ground gate.
// ---------------------------------------------------------------------------

/// Rogue monster gravity (`entity.gravityVector = {x:0,y:0,z:-1}`).
pub const ROGUE_MONSTER_GRAVITY: [f64; 3] = [0.0, 0.0, -1.0];
/// Rogue monster render flag OR (`entity.renderFlags |= 32768`).
pub const ROGUE_MONSTER_RENDER_OR: i32 = 32768;

/// `createRogueMonster` plan (host stamps `game.create` / `game.move`).
#[derive(Clone, Debug, PartialEq)]
pub struct RogueMonsterCreate {
    pub classname: String,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub gravity: [f64; 3],
    pub render_or: i32,
    pub summoned: bool,
}

/// `createRogueMonster` field setup.
pub fn rogue_monster_create_spec(
    classname: &str,
    origin: [f64; 3],
    angles: [f64; 3],
) -> RogueMonsterCreate {
    RogueMonsterCreate {
        classname: classname.to_string(),
        origin,
        angles,
        gravity: ROGUE_MONSTER_GRAVITY,
        render_or: ROGUE_MONSTER_RENDER_OR,
        summoned: true,
    }
}

/// `createRogueMonster` execution: host creates the entity at the yaw
/// (`angles[1]`), then the director admits it via `spawnSummoned`.
/// `parent` is the summon parent handed to the host seam (slot
/// accounting stays with the caller, as in `widowSummon`). Returns
/// the child actor, or `None` when the host cannot create it.
pub fn create_rogue_monster(
    director: &mut Q2MonsterDirector,
    host: &mut dyn Q2MonsterHost,
    parent: u32,
    origin: [f64; 3],
    angles: [f64; 3],
    classname: &str,
) -> Option<u32> {
    let child = host.summon_monster(parent, classname, origin, angles[1])?;
    let _ = director.spawn_summoned(host, child, classname, origin, 0);
    Some(child)
}

/// `createRogueGroundMonster` execution: ground-check first
/// (gravity `-1`), then create. Returns `None` on a failed check or
/// a host creation failure.
pub fn create_rogue_ground_monster(
    director: &mut Q2MonsterDirector,
    host: &mut dyn Q2MonsterHost,
    parent: u32,
    origin: [f64; 3],
    angles: [f64; 3],
    bounds: ([f64; 3], [f64; 3]),
    classname: &str,
    height: f64,
    rerelease: bool,
) -> Option<u32> {
    if !check_rogue_ground_spawn_point(host, origin, bounds, height, -1.0, rerelease) {
        return None;
    }
    create_rogue_monster(director, host, parent, origin, angles, classname)
}

/// Register the rogue spawn-grow think (`rogueSpawnCallbacks`). The
/// host scheduler routes the think name; idempotent.
pub fn register_rogue_spawn_live(registry: &mut Q2LiveCallbacks) -> Result<(), String> {
    registry.register_family(
        CallbackFamily::Think,
        &[(ROGUE_SPAWNGROW_THINK, ROGUE_SPAWNGROW_THINK)],
    )
}

// ---------------------------------------------------------------------------
// Live widow debris (`missionpacks/monsters/widow/death.ts`). Pure
// kernels live in `q2_widow`; this layer executes them over
// [`Q2MissionpackSpawnLiveHost`] in TS service order. Removal,
// sounds, effects and schedules stay host-bound behind the trait.
// ---------------------------------------------------------------------------

/// Widow gib classname (`game.create("gib")`).
pub const WIDOW_GIB_CLASSNAME: &str = "gib";
/// Widow legs classname (`game.create("widowlegs")`).
pub const WIDOWLEGS_CLASSNAME: &str = "widowlegs";
/// Widow gib free think (`widowDebrisCallbacks.think`).
pub const WIDOW_GIB_FREE_CALLBACK: &str = "q2:rogue/widow_gib_free";
/// Widow legs think (`widowDebrisCallbacks.think`).
pub const WIDOWLEGS_THINK_CALLBACK: &str = "q2:rogue/widowlegs_think";
/// Widow sized gib touch (`widowDebrisCallbacks.touch`).
pub const WIDOW_GIB_TOUCH_CALLBACK: &str = "q2:rogue/widow_gib_touch";
/// Widow gib die (`widowDebrisCallbacks.die`).
pub const WIDOW_GIB_DIE_CALLBACK: &str = "q2:rogue/widow_gib_die";
/// Widow explosion think (`widow2.ts`: `"q2:rogue/WidowExplode"`).
pub const WIDOW_EXPLODE_THINK_CALLBACK: &str = "q2:rogue/WidowExplode";
/// Widow debris think names (`widowDebrisCallbacks.think` specials).
pub const WIDOW_DEBRIS_THINK_NAMES: &[&str] = &[WIDOW_GIB_FREE_CALLBACK, WIDOWLEGS_THINK_CALLBACK];
/// Widow debris touch names (`widowDebrisCallbacks.touch` specials).
pub const WIDOW_DEBRIS_TOUCH_NAMES: &[&str] = &[WIDOW_GIB_TOUCH_CALLBACK];
/// Widow debris die names (`widowDebrisCallbacks.die` specials).
pub const WIDOW_DEBRIS_DIE_NAMES: &[&str] = &[WIDOW_GIB_DIE_CALLBACK];

/// Register the widow debris callbacks. The `q2GibCallbacks` spread
/// (`gib_free` / `gib_think` / `gib_touch` / `gib_touch_upright` /
/// `gib_die`) is already in the live baseline; this registers the
/// widow specials. Idempotent.
pub fn register_widow_debris_live(registry: &mut Q2LiveCallbacks) -> Result<(), String> {
    for name in WIDOW_DEBRIS_THINK_NAMES {
        registry.register_family(CallbackFamily::Think, &[(*name, *name)])?;
    }
    for name in WIDOW_DEBRIS_TOUCH_NAMES {
        registry.register_family(CallbackFamily::Touch, &[(*name, *name)])?;
    }
    for name in WIDOW_DEBRIS_DIE_NAMES {
        registry.register_family(CallbackFamily::Die, &[(*name, *name)])?;
    }
    Ok(())
}

/// Widow source body snapshot (`game.body(self)` reads).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidowBody {
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub velocity: [f64; 3],
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
}

impl Default for WidowBody {
    fn default() -> Self {
        Self {
            origin: [0.0, 0.0, 0.0],
            angles: [0.0, 0.0, 0.0],
            velocity: [0.0, 0.0, 0.0],
            bounds_min: [0.0, 0.0, 0.0],
            bounds_max: [0.0, 0.0, 0.0],
        }
    }
}

/// `widowProject`: origin plus the native forward/right/up components
/// of `offset`. Native rule in doubles (no float32 rounding), matching
/// `core/math.ts` `angleVectorsRule(angles, "native")`.
pub fn widow_project(origin: [f64; 3], angles: [f64; 3], offset: [f64; 3]) -> [f64; 3] {
    let yaw = angles[1] * std::f64::consts::PI / 180.0;
    let pitch = angles[0] * std::f64::consts::PI / 180.0;
    let roll = angles[2] * std::f64::consts::PI / 180.0;
    let (sy, cy) = (yaw.sin(), yaw.cos());
    let (sp, cp) = (pitch.sin(), pitch.cos());
    let (sr, cr) = (roll.sin(), roll.cos());
    let forward = [cp * cy, cp * sy, -sp];
    let right = [-sr * sp * cy + cr * sy, -sr * sp * sy - cr * cy, -sr * cp];
    let up = [cr * sp * cy + sr * sy, cr * sp * sy - sr * cy, cr * cp];
    [
        origin[0] + forward[0] * offset[0] + right[0] * offset[1] + up[0] * offset[2],
        origin[1] + forward[1] * offset[0] + right[1] * offset[1] + up[1] * offset[2],
        origin[2] + forward[2] * offset[0] + right[2] * offset[1] + up[2] * offset[2],
    ]
}

/// `widowGib` entity-creation plan: every field write and service call
/// of the TS spawn as one pure value (host executes it in TS order).
/// `model` is owned so the `blackwidow/gib{i}` bursts can format it.
#[derive(Clone, Debug, PartialEq)]
pub struct WidowGibCreationPlan {
    pub model: String,
    pub origin: [f64; 3],
    pub velocity: [f64; 3],
    pub angular_velocity: [f64; 3],
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub effects: i32,
    pub flags: i32,
    pub render_flags: i32,
    /// `Some(0.25)` when sized; `None` leaves gravity untouched.
    pub gravity: Option<f64>,
    /// `gib.noise`: `hitSound` when sized, `""` otherwise.
    pub noise: String,
    /// `gib.owner = self.actor.id` when sized, else `None`.
    pub owner: Option<u32>,
    pub solid: &'static str,
    pub motion: &'static str,
    pub touch: Option<&'static str>,
    pub die: &'static str,
    pub think: &'static str,
    pub delay: f64,
}

/// `spawnWidowLegs` entity-creation plan (host stamps create/move).
#[derive(Clone, Debug, PartialEq)]
pub struct WidowLegsCreationPlan {
    pub classname: &'static str,
    pub model: &'static str,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub render_flags: i32,
    pub solid: &'static str,
    pub motion: &'static str,
    pub schedule: f64,
    pub think: &'static str,
}

/// Live seam for the widow debris orchestration (`Q2GameServices`
/// subset). All methods default to honest no-ops so existing hosts
/// keep compiling; a real host overrides what it executes. Combat
/// creation is always the fixed widow record (health 0, armor
/// none/none, mass 0, damageable, mortal, no team).
pub trait Q2MissionpackSpawnLiveHost {
    /// `game.host.random()`.
    fn random(&mut self) -> f64 {
        0.5
    }
    /// `game.host.now()`.
    fn now(&self) -> f64 {
        0.0
    }
    /// `game.options.mode === "coop"`.
    fn coop_mode(&self) -> bool {
        false
    }
    /// `game.body(self)` snapshot for `widowGib` / `widowProject`.
    fn widow_body(&self, _actor: u32) -> WidowBody {
        WidowBody::default()
    }
    /// `game.create(classname)`; returns the new actor id.
    fn spawn_create(&mut self, _classname: &str) -> u32 {
        0
    }
    /// Widow gib plain field writes: model, effects (`= 2`),
    /// flags (`|= 2048`), renderFlags (`|= 32768`),
    /// angularVelocity, gravity, noise, owner, die/touch.
    fn configure_widow_gib(&mut self, _actor: u32, _plan: &WidowGibCreationPlan) {}
    /// `game.move(gib, { origin, velocity, bounds }, false)`.
    fn move_widow_gib(&mut self, _actor: u32, _plan: &WidowGibCreationPlan) {}
    /// `game.host.combat.create(gib.actor, ...)` for the widow record.
    fn create_widow_combat(&mut self, _actor: u32) {}
    /// `game.solid` kind.
    fn spawn_solid(&mut self, _actor: u32, _solid: &str) {}
    /// `game.motion` kind.
    fn spawn_motion(&mut self, _actor: u32, _motion: &str) {}
    /// `game.schedule(actor, delay, think)`.
    fn spawn_schedule(&mut self, _actor: u32, _delay: f64, _think: &str) {}
    /// `game.link(actor)`.
    fn spawn_link(&mut self, _actor: u32) {}
    /// `game.show(actor)`.
    fn spawn_show(&mut self, _actor: u32) {}
    /// `game.remove(actor)`.
    fn spawn_remove(&mut self, _actor: u32) {}
    /// `game.sound(actor, path, channel)` (channel 2 for gib touches).
    fn spawn_sound(&mut self, _actor: u32, _path: &str, _channel: i32) {}
    /// `game.host.emit({ kind: "effect", effect, origin, direction:
    /// zero, count, color: 0 })` (widow directions are always zero).
    fn spawn_emit_effect(&mut self, _effect: &str, _origin: [f64; 3], _count: i32) {}
    /// Widow legs plain field writes: model, renderFlags.
    fn configure_widow_legs(&mut self, _actor: u32, _plan: &WidowLegsCreationPlan) {}
    /// `game.move(legs, { origin, angles }, false)`.
    fn move_widow_legs(&mut self, _actor: u32, _plan: &WidowLegsCreationPlan) {}
    /// Touch angles write (`game.move` angles-only patch).
    fn spawn_set_angles(&mut self, _actor: u32, _angles: [f64; 3]) {}
    /// Touch angular-velocity write (`entity.angularVelocity`).
    fn spawn_set_angular(&mut self, _actor: u32, _angular: [f64; 3]) {}
    /// Touch callback clear (`entity.touch = null`).
    fn spawn_clear_touch(&mut self, _actor: u32) {}
}

/// `widowGib` creation plan (random draws in TS order).
pub fn widow_gib_plan(
    host: &mut dyn Q2MissionpackSpawnLiveHost,
    self_actor: u32,
    source: &WidowBody,
    model: &str,
    damage: f64,
    organic: bool,
    origin: Option<[f64; 3]>,
    sized: bool,
    hit_sound: &str,
    fade: bool,
) -> WidowGibCreationPlan {
    let (center, half) =
        widow_kernels::widow_gib_center(source.origin, source.bounds_min, source.bounds_max);
    let point = match origin {
        Some(point) => point,
        None => {
            let draws = [host.random(), host.random(), host.random()];
            let signed = widow_kernels::widow_gib_signed(draws);
            widow_kernels::widow_gib_point(center, half, signed)
        }
    };
    let delay = widow_kernels::widow_gib_lifetime(fade, sized, host.random());
    let velocity_draws = [host.random(), host.random(), host.random()];
    let velocity_signed = widow_kernels::widow_gib_signed(velocity_draws);
    let base =
        widow_kernels::widow_gib_velocity_base(source.velocity, damage, organic, velocity_signed);
    let (velocity, angular_velocity, gravity, noise, owner, bounds, touch) = if sized {
        let spin_draws = [host.random(), host.random(), host.random()];
        let angular = widow_kernels::widow_gib_angular_sized(spin_draws);
        let velocity = widow_kernels::widow_gib_velocity_sized(base, host.random());
        let size = widow_kernels::widow_gib_size(model);
        let (bounds_min, bounds_max) = widow_kernels::widow_gib_bounds(true, size);
        (
            velocity,
            angular,
            Some(SIZED_GRAVITY),
            hit_sound.to_string(),
            Some(self_actor),
            (bounds_min, bounds_max),
            Some(WIDOW_GIB_TOUCH_CALLBACK),
        )
    } else {
        let spin_draws = [host.random(), host.random(), host.random()];
        let angular = widow_kernels::widow_gib_angular_unsized(spin_draws);
        let velocity = widow_kernels::widow_gib_velocity_unsized(base);
        let (bounds_min, bounds_max) = widow_kernels::widow_gib_bounds(false, 0.0);
        (
            velocity,
            angular,
            None,
            String::new(),
            None,
            (bounds_min, bounds_max),
            if organic {
                Some(GIB_TOUCH_CALLBACK)
            } else {
                None
            },
        )
    };
    WidowGibCreationPlan {
        model: model.to_string(),
        origin: point,
        velocity,
        angular_velocity,
        bounds_min: bounds.0,
        bounds_max: bounds.1,
        effects: widow_kernels::WIDOW_GIB_EFFECTS,
        flags: widow_kernels::WIDOW_GIB_FLAGS,
        render_flags: widow_kernels::WIDOW_GIB_RENDER,
        gravity,
        noise,
        owner,
        solid: if sized { "box" } else { "none" },
        motion: if organic { "toss" } else { "bounce" },
        touch,
        die: WIDOW_GIB_DIE_CALLBACK,
        think: WIDOW_GIB_FREE_CALLBACK,
        delay,
    }
}

/// `widowGib` execution in TS service order. Returns the gib actor.
pub fn widow_gib(
    host: &mut dyn Q2MissionpackSpawnLiveHost,
    self_actor: u32,
    model: &str,
    damage: f64,
    organic: bool,
    origin: Option<[f64; 3]>,
    sized: bool,
    hit_sound: &str,
    fade: bool,
) -> u32 {
    let source = host.widow_body(self_actor);
    let gib = host.spawn_create(WIDOW_GIB_CLASSNAME);
    let plan = widow_gib_plan(
        host, self_actor, &source, model, damage, organic, origin, sized, hit_sound, fade,
    );
    host.configure_widow_gib(gib, &plan);
    host.move_widow_gib(gib, &plan);
    host.create_widow_combat(gib);
    host.spawn_solid(gib, plan.solid);
    host.spawn_motion(gib, plan.motion);
    host.spawn_schedule(gib, plan.delay, plan.think);
    host.spawn_link(gib);
    host.spawn_show(gib);
    gib
}

/// `widowEffect` execution: host emits the effect (zero direction).
pub fn widow_effect(
    host: &mut dyn Q2MissionpackSpawnLiveHost,
    origin: [f64; 3],
    effect: &str,
    count: i32,
) {
    host.spawn_emit_effect(effect, origin, count);
}

/// Default `widowEffect` (`q2:explosion1` x1).
pub fn widow_default_effect(host: &mut dyn Q2MissionpackSpawnLiveHost, origin: [f64; 3]) {
    let plan = widow_kernels::widow_effect(origin);
    widow_effect(host, plan.origin, plan.effect, plan.count);
}

/// `small` burst: 2x meat 300, metal 300, metal 100 at `point`.
pub fn widow_small(host: &mut dyn Q2MissionpackSpawnLiveHost, self_actor: u32, point: [f64; 3]) {
    for gib in widow_kernels::widow_small() {
        widow_gib(
            host,
            self_actor,
            gib.model,
            gib.damage,
            gib.organic,
            Some(point),
            gib.sized,
            gib.hit_sound,
            gib.fade,
        );
    }
}

/// `more` burst: coop reuses `small`; else meat 300, 2x metal 300,
/// 3x metal 100 at `point`.
pub fn widow_more(host: &mut dyn Q2MissionpackSpawnLiveHost, self_actor: u32, point: [f64; 3]) {
    let coop = host.coop_mode();
    for gib in widow_kernels::widow_more(coop) {
        widow_gib(
            host,
            self_actor,
            gib.model,
            gib.damage,
            gib.organic,
            Some(point),
            gib.sized,
            gib.hit_sound,
            gib.fade,
        );
    }
}

/// `spawnWidowLegs` plan from the source body.
pub fn widow_legs_plan(source: &WidowBody) -> WidowLegsCreationPlan {
    let spec = widow_kernels::spawn_widow_legs_spec();
    WidowLegsCreationPlan {
        classname: WIDOWLEGS_CLASSNAME,
        model: spec.model,
        origin: source.origin,
        angles: source.angles,
        render_flags: spec.render_flags,
        solid: spec.solid,
        motion: spec.motion,
        schedule: spec.schedule,
        think: WIDOWLEGS_THINK_CALLBACK,
    }
}

/// `spawnWidowLegs` execution in TS service order. Returns the legs actor.
pub fn spawn_widow_legs(host: &mut dyn Q2MissionpackSpawnLiveHost, self_actor: u32) -> u32 {
    let source = host.widow_body(self_actor);
    let legs = host.spawn_create(WIDOWLEGS_CLASSNAME);
    let plan = widow_legs_plan(&source);
    host.configure_widow_legs(legs, &plan);
    host.move_widow_legs(legs, &plan);
    host.spawn_solid(legs, plan.solid);
    host.spawn_motion(legs, plan.motion);
    host.spawn_schedule(legs, plan.schedule, plan.think);
    host.spawn_link(legs);
    host.spawn_show(legs);
    legs
}

/// `legsThink` execution over the `q2_widow` decision kernel. Frame 17
/// fires its burst and then the `<23` step in the same tick (TS falls
/// through); every other arm schedules 0.1 except the burst remove.
pub fn widow_legs_think(
    host: &mut dyn Q2MissionpackSpawnLiveHost,
    actor: u32,
    state: &mut widow_kernels::WidowLegsState,
) -> widow_kernels::LegsOutcome {
    let now = host.now();
    let outcome = widow_kernels::legs_think_step(state, now);
    match outcome {
        widow_kernels::LegsOutcome::Frame17 => {
            let body = host.widow_body(actor);
            let point = widow_project(body.origin, body.angles, widow_kernels::WIDOW_LEGS_FRAME17);
            widow_default_effect(host, point);
            widow_small(host, actor, point);
            state.frame += 1;
            host.spawn_show(actor);
            host.spawn_schedule(actor, 0.1, WIDOWLEGS_THINK_CALLBACK);
        }
        widow_kernels::LegsOutcome::Step => {
            state.frame += 1;
            host.spawn_show(actor);
            host.spawn_schedule(actor, 0.1, WIDOWLEGS_THINK_CALLBACK);
        }
        widow_kernels::LegsOutcome::BurstAndRemove => {
            for (offset, pieces) in widow_kernels::WIDOW_LEGS_BURSTS {
                let body = host.widow_body(actor);
                let point = widow_project(body.origin, body.angles, offset);
                widow_default_effect(host, point);
                widow_small(host, actor, point);
                for piece in 1..=pieces {
                    let model = widow_kernels::widow_piece_model(piece);
                    let damage = widow_kernels::widow_piece_damage(host.random());
                    widow_gib(
                        host,
                        actor,
                        &model,
                        damage,
                        false,
                        Some(point),
                        true,
                        "",
                        true,
                    );
                }
            }
            host.spawn_remove(actor);
        }
        widow_kernels::LegsOutcome::EarlyEffects => {
            state.count = 1;
            for offset in widow_kernels::WIDOW_LEGS_EARLY {
                let body = host.widow_body(actor);
                widow_default_effect(host, widow_project(body.origin, body.angles, offset));
            }
            host.spawn_schedule(actor, 0.1, WIDOWLEGS_THINK_CALLBACK);
        }
        widow_kernels::LegsOutcome::Wait => {
            host.spawn_schedule(actor, 0.1, WIDOWLEGS_THINK_CALLBACK);
        }
    }
    outcome
}

/// Sized widow gib touch (`gib.touch` when landed): solid off, touch
/// cleared, spin stopped, pitch/roll locked to zero, motion kept, hit
/// sound unless silent. Full angles/motion/noise arrive from the host
/// scheduler reads (documented, not faked here).
pub fn widow_gib_touch(
    host: &mut dyn Q2MissionpackSpawnLiveHost,
    actor: u32,
    current_angles: [f64; 3],
    current_motion: &str,
    noise: &str,
) {
    host.spawn_solid(actor, "none");
    host.spawn_clear_touch(actor);
    host.spawn_set_angular(actor, [0.0, 0.0, 0.0]);
    host.spawn_set_angles(actor, [0.0, current_angles[1], 0.0]);
    host.spawn_motion(actor, current_motion);
    if !noise.is_empty() {
        host.spawn_sound(actor, noise, 2);
    }
}

/// Widow gib free think (`game.remove(entity)`).
pub fn widow_gib_free(host: &mut dyn Q2MissionpackSpawnLiveHost, actor: u32) {
    host.spawn_remove(actor);
}

/// Widow gib die (`game.remove(entity)`).
pub fn widow_gib_die(host: &mut dyn Q2MissionpackSpawnLiveHost, actor: u32) {
    host.spawn_remove(actor);
}

/// `widowExplosion`: effect plus meat 300, metal 100, 2x metal 300
/// at the projected offset.
pub fn widow_explosion(
    host: &mut dyn Q2MissionpackSpawnLiveHost,
    entity_actor: u32,
    offset: [f64; 3],
) {
    let body = host.widow_body(entity_actor);
    let point = widow_project(body.origin, body.angles, offset);
    widow_default_effect(host, point);
    for gib in widow_kernels::widow_explosion_gibs() {
        widow_gib(
            host,
            entity_actor,
            gib.model,
            gib.damage,
            gib.organic,
            Some(point),
            gib.sized,
            gib.hit_sound,
            gib.fade,
        );
    }
}

/// `widowExplosionLeg`: both projected rows (effect per row, sized
/// piece, meat 300, metal 100). `misc/fhit3.wav`, unfaded.
pub fn widow_explosion_leg(host: &mut dyn Q2MissionpackSpawnLiveHost, entity_actor: u32) {
    for row in widow_kernels::WIDOW_EXPLOSION_LEGS {
        let body = host.widow_body(entity_actor);
        let point = widow_project(body.origin, body.angles, row.offset);
        widow_effect(host, point, row.effect, 1);
        let sized = widow_kernels::widow_leg_sized_gib(&row);
        widow_gib(
            host,
            entity_actor,
            sized.model,
            sized.damage,
            sized.organic,
            Some(point),
            sized.sized,
            sized.hit_sound,
            sized.fade,
        );
        widow_gib(
            host,
            entity_actor,
            widow_kernels::WIDOW_MEAT_MODEL,
            300.0,
            true,
            Some(point),
            false,
            "",
            false,
        );
        widow_gib(
            host,
            entity_actor,
            widow_kernels::WIDOW_METAL_MODEL,
            100.0,
            false,
            Some(point),
            false,
            "",
            false,
        );
    }
}

/// `createWidowExplode` live state: the entity count (0..12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WidowExplodeState {
    pub count: i32,
}

/// One `createWidowExplode` think outcome. Non-final steps schedule
/// the next think; the final step hands the host the death move and
/// the sound wipe (director `dead` / `setMove` / `resumeMonster`
/// stay host-bound, documented, not faked).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidowExplodeThinkOutcome {
    Schedule,
    Final {
        dead_move: &'static str,
        clear_sound: bool,
    },
}

fn widow_explode_bit(host: &mut dyn Q2MissionpackSpawnLiveHost) -> i32 {
    (((host.random() * 2147483648.0).floor() as i64) & 0x7fffffff) as i32
}

/// `createWidowExplode` think execution, counts 0..12 in TS order.
pub fn widow_explode_think(
    host: &mut dyn Q2MissionpackSpawnLiveHost,
    entity_actor: u32,
    state: &mut WidowExplodeState,
) -> WidowExplodeThinkOutcome {
    let body = host.widow_body(entity_actor);
    let origin = body.origin;
    let count = state.count;
    let mut point = [
        origin[0],
        origin[1],
        origin[2] + widow_kernels::WIDOW_EXPLODE_LIFT + f64::from(widow_explode_bit(host) & 15),
    ];
    if count < 8 {
        point[2] += widow_kernels::WIDOW_EXPLODE_LIFT + f64::from(widow_explode_bit(host) & 31);
    }
    match count {
        0 => {
            point[0] += widow_kernels::WIDOW_EXPLODE_CORNERS[0][0];
            point[1] += widow_kernels::WIDOW_EXPLODE_CORNERS[0][1];
            point[2] += widow_kernels::WIDOW_EXPLODE_CORNERS[0][2];
        }
        1 => {
            point[0] += widow_kernels::WIDOW_EXPLODE_CORNERS[1][0];
            point[1] += widow_kernels::WIDOW_EXPLODE_CORNERS[1][1];
            point[2] += widow_kernels::WIDOW_EXPLODE_CORNERS[1][2];
            widow_small(host, entity_actor, point);
        }
        2 => {
            point[0] += widow_kernels::WIDOW_EXPLODE_CORNERS[2][0];
            point[1] += widow_kernels::WIDOW_EXPLODE_CORNERS[2][1];
            point[2] += widow_kernels::WIDOW_EXPLODE_CORNERS[2][2];
        }
        3 => {
            point[0] += widow_kernels::WIDOW_EXPLODE_CORNERS[3][0];
            point[1] += widow_kernels::WIDOW_EXPLODE_CORNERS[3][1];
            point[2] += widow_kernels::WIDOW_EXPLODE_CORNERS[3][2];
            widow_more(host, entity_actor, point);
        }
        4 => {
            point[0] += widow_kernels::WIDOW_EXPLODE_CORNERS[4][0];
            point[1] += widow_kernels::WIDOW_EXPLODE_CORNERS[4][1];
            point[2] += widow_kernels::WIDOW_EXPLODE_CORNERS[4][2];
        }
        5 => {
            point[0] += widow_kernels::WIDOW_EXPLODE_CORNERS[5][0];
            point[1] += widow_kernels::WIDOW_EXPLODE_CORNERS[5][1];
            point[2] += widow_kernels::WIDOW_EXPLODE_CORNERS[5][2];
            let arm = widow_project(body.origin, body.angles, widow_kernels::WIDOW_EXPLODE_ARM);
            widow_effect(host, arm, "q2:explosion1_big", 1);
            for _ in 0..2 {
                widow_gib(
                    host,
                    entity_actor,
                    widow_kernels::WIDOW_METAL_MODEL,
                    100.0,
                    false,
                    Some(arm),
                    false,
                    "",
                    false,
                );
            }
        }
        6 => {
            point[0] += widow_kernels::WIDOW_EXPLODE_CORNERS[6][0];
            point[1] += widow_kernels::WIDOW_EXPLODE_CORNERS[6][1];
            point[2] += widow_kernels::WIDOW_EXPLODE_CORNERS[6][2];
            let arm = widow_project(body.origin, body.angles, widow_kernels::WIDOW_EXPLODE_ARM);
            widow_gib(
                host,
                entity_actor,
                "models/monsters/blackwidow2/gib4/tris.md2",
                200.0,
                false,
                Some(arm),
                true,
                "misc/fhit3.wav",
                false,
            );
            widow_gib(
                host,
                entity_actor,
                widow_kernels::WIDOW_MEAT_MODEL,
                300.0,
                true,
                Some(arm),
                false,
                "",
                false,
            );
        }
        7 => {
            point[0] += widow_kernels::WIDOW_EXPLODE_CORNERS[7][0];
            point[1] += widow_kernels::WIDOW_EXPLODE_CORNERS[7][1];
            point[2] += widow_kernels::WIDOW_EXPLODE_CORNERS[7][2];
            widow_small(host, entity_actor, point);
        }
        8..=11 => {
            point = [
                origin[0] + widow_kernels::WIDOW_EXPLODE_CORNERS[count as usize][0],
                origin[1] + widow_kernels::WIDOW_EXPLODE_CORNERS[count as usize][1],
                origin[2] + widow_kernels::WIDOW_EXPLODE_CORNERS[count as usize][2],
            ];
            if count == 8 {
                widow_more(host, entity_actor, point);
            }
        }
        12 => {
            let _ = point;
            widow_gib(
                host,
                entity_actor,
                widow_kernels::WIDOW_MEAT_MODEL,
                400.0,
                true,
                None,
                false,
                "",
                true,
            );
            for _ in 0..2 {
                widow_gib(
                    host,
                    entity_actor,
                    widow_kernels::WIDOW_METAL_MODEL,
                    100.0,
                    false,
                    None,
                    false,
                    "",
                    true,
                );
            }
            for _ in 0..2 {
                widow_gib(
                    host,
                    entity_actor,
                    widow_kernels::WIDOW_METAL_MODEL,
                    400.0,
                    false,
                    None,
                    false,
                    "",
                    true,
                );
            }
            return WidowExplodeThinkOutcome::Final {
                dead_move: widow_kernels::WIDOW_EXPLODE_FINAL_MOVE,
                clear_sound: true,
            };
        }
        _ => {}
    }
    let next = count + 1;
    state.count = next;
    widow_effect(host, point, widow_kernels::widow_explode_effect(next), 1);
    host.spawn_schedule(entity_actor, 0.1, WIDOW_EXPLODE_THINK_CALLBACK);
    WidowExplodeThinkOutcome::Schedule
}

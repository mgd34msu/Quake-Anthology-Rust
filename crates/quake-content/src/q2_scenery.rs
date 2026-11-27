// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 scenery kernels and live layer. Pure core plus the executable
//! spawn/think/use/touch/die bodies of
//! `src/content/q2/foundation/scenery.ts`
//! (`createQ2SceneryModule`, `throwQ2Debris`, `killQ2Box` call sites).
//! `killQ2Box` itself is executable in
//! `q2_base_movers::BaseMoversLive::kill_q2_box`; the live layer here
//! calls it through `SceneryLiveHost::kill_q2_box` and never duplicates
//! the trace loop.

use crate::q2_callbacks::{CallbackFamily, FREE_ENTITY};
use crate::q2_live_callbacks::Q2LiveCallbacks;
use crate::q2_monster_ai::monster_solid_mask;
use crate::q2_monster_checkpoint::SavedActorId;

/// Debris angular speed.
pub const DEBRIS_ANGULAR: f64 = 600.0;
/// Debris lifetime base.
pub const DEBRIS_LIFETIME: f64 = 5.0;
/// Crush trace mask.
pub const CRUSH_MASK: i32 = 0x2010003;
/// Crush damage.
pub const CRUSH_DAMAGE: i32 = 100000;
/// Wall effect bits.
pub const WALL_EFFECTS_8: i32 = 0x1000;
pub const WALL_EFFECTS_16: i32 = 0x2000;

/// Debris z velocity: 100 + 100*(2r-1).
pub fn debris_z(rand: f64) -> f64 {
    100.0 + 100.0 * (rand * 2.0 - 1.0)
}
/// Debris lifetime: 5 + 5r.
pub fn debris_lifetime(rand: f64) -> f64 {
    DEBRIS_LIFETIME + rand * 5.0
}
/// Q2 clock text by style: 0 seconds, 1 minutes:seconds,
/// else hours:minutes:seconds.
pub fn q2_clock_text(seconds: i32, style: i32) -> String {
    let sec = seconds % 60;
    if style == 0 {
        return format!("{seconds:>2}");
    }
    if style == 1 {
        return format!("{:>2}:{sec:02}", seconds / 60);
    }
    let hours = seconds / 3600;
    let minutes = (seconds - hours * 3600) / 60;
    format!("{hours:>2}:{minutes:02}:{sec:02}")
}

/// Teleporter lift z.
pub const TELEPORTER_LIFT_Z: f64 = 10.0;
/// Commander collapse: omnibus at 22, ceiling 24.
pub const COMMANDER_OMNIBUS_FRAME: i32 = 22;
pub const COMMANDER_COLLAPSE_END: i32 = 24;
/// Viper bomb default damage.
pub const VIPER_BOMB_DAMAGE: i32 = 1000;
/// Teleporter effects.
pub const TELEPORTER_EFFECTS: i32 = 0x20000;
/// Blackhole render flags and gib.
pub const BLACKHOLE_FLAGS: i32 = 32;
pub const GIB_EFFECTS: i32 = 2;
/// Viewthing animation range and delay.
pub const VIEWTHING_END: i32 = 7;
pub const VIEWTHING_DELAY: f64 = 0.5;
/// Blackhole animation end.
pub const BLACKHOLE_END: i32 = 19;
/// String frame for one message character.
pub fn string_frame(character: char) -> i32 {
    if character.is_ascii_digit() {
        character.to_digit(10).unwrap() as i32
    } else if character == '-' {
        10
    } else if character == ':' {
        11
    } else {
        12
    }
}
/// Clock reset state: (value, wait) by spawnflags; up counts from 0,
/// down counts from count.
pub fn clock_reset(spawnflags: i32, count: i32) -> (i32, i32) {
    if (spawnflags & 1) != 0 {
        (0, count)
    } else if (spawnflags & 2) != 0 {
        (count, 0)
    } else {
        (0, 0)
    }
}
/// Wall effects from spawnflags.
pub fn wall_effects(spawnflags: i32) -> i32 {
    let mut effects = 0;
    if (spawnflags & 8) != 0 {
        effects |= WALL_EFFECTS_8;
    }
    if (spawnflags & 16) != 0 {
        effects |= WALL_EFFECTS_16;
    }
    effects
}

// ---------------------------------------------------------------------------
// `throwQ2Debris` + `killQ2Box` trace loop + `createQ2SceneryModule` factory
// (`src/content/q2/foundation/scenery.ts`)
// ---------------------------------------------------------------------------

/// `throwQ2Debris` random velocity: `100 * (2r - 1)` in x/y,
/// `100 + 100 * (2r - 1)` in z.
pub fn throw_debris_random_velocity(randoms: [f64; 3]) -> [f64; 3] {
    [
        100.0 * (randoms[0] * 2.0 - 1.0),
        100.0 * (randoms[1] * 2.0 - 1.0),
        100.0 + 100.0 * (randoms[2] * 2.0 - 1.0),
    ]
}

/// `throwQ2Debris` launch velocity: body velocity plus scaled randoms.
pub fn throw_debris_velocity(body_velocity: [f64; 3], randoms: [f64; 3], speed: f64) -> [f64; 3] {
    let random = throw_debris_random_velocity(randoms);
    [
        body_velocity[0] + random[0] * speed,
        body_velocity[1] + random[1] * speed,
        body_velocity[2] + random[2] * speed,
    ]
}

/// `throwQ2Debris` angular velocity: `600 * r` per axis.
pub fn throw_debris_angular(randoms: [f64; 3]) -> [f64; 3] {
    [
        DEBRIS_ANGULAR * randoms[0],
        DEBRIS_ANGULAR * randoms[1],
        DEBRIS_ANGULAR * randoms[2],
    ]
}

/// `killQ2Box` crush trace mask (`0x2010003`) and damage.
pub const KILL_BOX_MASK: i32 = CRUSH_MASK;
/// `killQ2Box` crush damage (`100000` with mod 21, flags 32).
pub const KILL_BOX_DAMAGE: i32 = CRUSH_DAMAGE;
/// `killQ2Box` damage flags (`32`).
pub const KILL_BOX_FLAGS: i32 = 32;
/// `killQ2Box` damage mod (`21`).
pub const KILL_BOX_MOD: i32 = 21;

/// `killQ2Box` loop step: a non-actor hit finishes with
/// `!startSolid && !allSolid`; an actor hit is damaged next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KillBoxStep {
    Finish(bool),
    Damage(u32),
}

/// `killQ2Box` trace step (`hit.kind !== "actor"` finishes).
pub fn kill_box_step(hit_actor: Option<u32>, start_solid: bool, all_solid: bool) -> KillBoxStep {
    match hit_actor {
        None => KillBoxStep::Finish(!start_solid && !all_solid),
        Some(actor) => KillBoxStep::Damage(actor),
    }
}

/// `killQ2Box` post-damage verdict on the victim entity (host-supplied).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KillBoxVerdict {
    Stop(bool),
    Loop,
}

/// `killQ2Box` verdict after `damage`: `live == None` re-traces
/// (`retained == false` means the retrace no longer holds the victim).
pub fn kill_box_after_removed(retained: bool) -> KillBoxVerdict {
    if retained {
        KillBoxVerdict::Loop
    } else {
        KillBoxVerdict::Stop(true)
    }
}

/// `killQ2Box` verdict for a live victim entity: solid `!= "none"` stops.
pub fn kill_box_after_live(solid_is_none: bool) -> KillBoxVerdict {
    if solid_is_none {
        KillBoxVerdict::Loop
    } else {
        KillBoxVerdict::Stop(false)
    }
}

/// `createQ2SceneryModule` spawn route (`foundation/scenery.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScenerySpawn {
    Wall,
    Explosive,
    Explobox,
    Model,
    Banner,
    SatelliteDish,
    DeadSoldier,
    GibHead,
}

/// `createQ2SceneryModule` classname dispatch (`None` = unhandled).
pub fn scenery_spawn_route(classname: &str) -> Option<ScenerySpawn> {
    match classname {
        "func_wall" => Some(ScenerySpawn::Wall),
        "func_explosive" => Some(ScenerySpawn::Explosive),
        "misc_explobox" => Some(ScenerySpawn::Explobox),
        "misc_model" => Some(ScenerySpawn::Model),
        "misc_banner" => Some(ScenerySpawn::Banner),
        "misc_satellite_dish" => Some(ScenerySpawn::SatelliteDish),
        "misc_deadsoldier" => Some(ScenerySpawn::DeadSoldier),
        "misc_gib_head" => Some(ScenerySpawn::GibHead),
        _ => None,
    }
}

/// `sceneryCallbacks` think/use/touch/die registration names.
pub const SCENERY_THINKS: [&str; 4] = [
    "barrel_explode",
    "barrel_drop_to_floor",
    "misc_banner_think",
    "misc_satellite_dish_think",
];
/// `sceneryCallbacks` use names.
pub const SCENERY_USES: [&str; 4] = [
    "func_wall_use",
    "func_explosive_spawn",
    "func_explosive_use",
    "satellite_use",
];
/// `sceneryCallbacks` touch names.
pub const SCENERY_TOUCHES: [&str; 1] = ["barrel_touch"];
/// `sceneryCallbacks` die names.
pub const SCENERY_DIES: [&str; 3] = ["func_explosive_die", "barrel_delay", "misc_deadsoldier_die"];

/// `wall` spawn: brush solid and visible when no `spawnflags & 7` bit set.
pub fn wall_brush(spawnflags: i32) -> bool {
    (spawnflags & 7) == 0
}

/// `wall` spawn: glowing wall sets `spawnflags |= 1` plus the `4 -> 2` bit.
pub fn wall_spawnflags(spawnflags: i32) -> i32 {
    let mut flags = spawnflags;
    if (flags & 7) != 0 {
        flags |= 1;
        if (flags & 4) != 0 {
            flags |= 2;
        }
    }
    flags
}

/// `explosive` spawn: hidden until used when `spawnflags & 1` is set.
pub fn explosive_hidden(spawnflags: i32) -> bool {
    (spawnflags & 1) != 0
}

/// `explosive` spawn: deathmatch removes the entity outright.
pub fn explosive_removed_deathmatch(mode_deathmatch: bool) -> bool {
    mode_deathmatch
}

/// `barrel` spawn health/damage/mass defaults (`maxHealth 10`, `damage 150`, `mass 400`).
pub const BARREL_HEALTH: i32 = 10;
/// `barrel` spawn default damage.
pub const BARREL_DAMAGE: i32 = 150;
/// `barrel` spawn default mass.
pub const BARREL_MASS: f64 = 400.0;

/// `breakApart` debris counts: `min(trunc(mass / 100), 8)` debris-1, then
/// `min(trunc(mass / 25), 16)` debris-2.
pub fn break_apart_debris_counts(mass: f64) -> (usize, usize) {
    let one = ((mass / 100.0).trunc() as i64).clamp(0, 8) as usize;
    let two = ((mass / 25.0).trunc() as i64).clamp(0, 16) as usize;
    (one, two)
}

/// `blast` explosion type: graph explosion `2` when grounded, else `1`.
pub fn blast_explosion_type(grounded: bool) -> i32 {
    if grounded {
        2
    } else {
        1
    }
}

/// `barrelDropToFloor` lift: origin rises one unit before the trace.
pub fn barrel_drop_lift(origin: [f64; 3]) -> [f64; 3] {
    [origin[0], origin[1], origin[2] + 1.0]
}

/// `barrelDropToFloor` trace mask (`0x2020003`) and depth (`-256`).
pub const BARREL_DROP_MASK: i32 = 0x2020003;
/// `barrelDropToFloor` trace depth.
pub const BARREL_DROP_DEPTH: f64 = 256.0;

/// `barrelDropToFloor` commit gate: the trace must have hit.
pub fn barrel_drop_commits(fraction: f64, all_solid: bool) -> bool {
    !all_solid && fraction < 1.0
}

/// `bannerThink` frame: cycles 0..16.
pub fn banner_frame(frame: i32) -> i32 {
    (frame + 1) % 16
}

/// `satelliteThink` end frame: thinks while `frame < 38`.
pub const SATELLITE_END: i32 = 38;
/// `satelliteThink` frame increment.
pub fn satellite_frame(frame: i32) -> i32 {
    frame + 1
}

/// `misc_deadsoldier` spawn frame from `spawnflags` bits `2/4/8/16/32`.
pub fn deadsoldier_frame(spawnflags: i32) -> i32 {
    if (spawnflags & 2) != 0 {
        1
    } else if (spawnflags & 4) != 0 {
        2
    } else if (spawnflags & 8) != 0 {
        3
    } else if (spawnflags & 16) != 0 {
        4
    } else if (spawnflags & 32) != 0 {
        5
    } else {
        0
    }
}

/// `misc_deadsoldier_die` gate: gibs only below `-80` health.
pub fn deadsoldier_die_gate(health: f64) -> bool {
    health <= -80.0
}

// ---------------------------------------------------------------------------
// Live layer of `createQ2SceneryModule` (`foundation/scenery.ts`).
// Pure kernels above stay unchanged; these bodies run over
// `SceneryLiveHost` in TS service order. `killQ2Box` stays owned by
// `q2_base_movers::BaseMoversLive::kill_q2_box` and reaches this layer
// only through `SceneryLiveHost::kill_q2_box`; `throwGib`/`throwHead`
// and `checkEntityBottom` likewise stay host seams (see trait).
// ---------------------------------------------------------------------------

/// `throwQ2Debris` chunk classname (`game.create("debris")`).
pub const DEBRIS_CLASSNAME: &str = "debris";
/// `breakApart` small-debris model.
pub const DEBRIS1_MODEL: &str = "models/objects/debris1/tris.md2";
/// `breakApart` large-debris model.
pub const DEBRIS2_MODEL: &str = "models/objects/debris2/tris.md2";
/// `blast` corner-debris model.
pub const DEBRIS3_MODEL: &str = "models/objects/debris3/tris.md2";
/// `misc_explobox` barrel model.
pub const BARREL_MODEL: &str = "models/objects/barrels/tris.md2";
/// `misc_banner` model.
pub const BANNER_MODEL: &str = "models/objects/banner/tris.md2";
/// `misc_satellite_dish` model.
pub const SATELLITE_MODEL: &str = "models/objects/satellite/tris.md2";
/// `misc_deadsoldier` body model.
pub const DEADSOLDIER_MODEL: &str = "models/deadbods/dude/tris.md2";
/// `misc_gib_head` model.
pub const GIB_HEAD_MODEL: &str = "models/objects/gibs/head/tris.md2";
/// `misc_deadsoldier_die` meat gib model.
pub const DEADSOLDIER_MEAT_MODEL: &str = "models/objects/gibs/sm_meat/tris.md2";
/// `misc_deadsoldier_die` head gib model.
pub const DEADSOLDIER_HEAD_MODEL: &str = "models/objects/gibs/head2/tris.md2";
/// `misc_deadsoldier_die` gib sound (`game.sound(self, path, 4)`).
pub const DEADSOLDIER_GIB_SOUND: &str = "misc/udeath.wav";
/// `misc_deadsoldier_die` gib sound channel.
pub const DEADSOLDIER_SOUND_CHANNEL: i32 = 4;
/// `misc_deadsoldier_die` meat gib count.
pub const DEADSOLDIER_GIB_COUNT: usize = 4;
/// `breakApart` kick speed (`normalize(origin - from) * 150`).
pub const BREAK_APART_KICK: f64 = 150.0;
/// `bannerThink` / `satelliteThink` period (`schedule(..., 0.1, ...)`).
pub const SCENERY_THINK_DELAY: f64 = 0.1;
/// `misc_gib_head` removal delay (`schedule(entity, 30, freeQ2Entity)`).
pub const GIB_HEAD_LIFETIME: f64 = 30.0;
/// `misc_gib_head` angular-velocity scale (`random() * 200` per axis).
pub const GIB_HEAD_ANGULAR: f64 = 200.0;
/// `misc_gib_head` effects bit (`effects |= 2`).
pub const GIB_HEAD_EFFECTS: i32 = 2;
/// `misc_gib_head` server-flags bit (`serverFlags |= 4`).
pub const GIB_HEAD_SERVER_FLAGS: i32 = 4;
/// `misc_deadsoldier` server-flags bits (`serverFlags |= 6`).
pub const DEADSOLDIER_SERVER_FLAGS: i32 = 6;
/// `misc_deadsoldier` combat mass.
pub const DEADSOLDIER_MASS: f64 = 200.0;
/// `misc_explobox` bounds (min/max, `game.move` patch).
pub const BARREL_BOUNDS_MIN: [f64; 3] = [-16.0, -16.0, 0.0];
/// `misc_explobox` bounds (max).
pub const BARREL_BOUNDS_MAX: [f64; 3] = [16.0, 16.0, 40.0];
/// `misc_satellite_dish` bounds (min/max).
pub const SATELLITE_BOUNDS_MIN: [f64; 3] = [-64.0, -64.0, 0.0];
/// `misc_satellite_dish` bounds (max).
pub const SATELLITE_BOUNDS_MAX: [f64; 3] = [64.0, 64.0, 128.0];
/// `misc_deadsoldier` bounds (min/max).
pub const DEADSOLDIER_BOUNDS_MIN: [f64; 3] = [-16.0, -16.0, 0.0];
/// `misc_deadsoldier` bounds (max).
pub const DEADSOLDIER_BOUNDS_MAX: [f64; 3] = [16.0, 16.0, 16.0];
/// `barrel_touch` step height: rise 18 then fall 36 (M_walkmove).
pub const BARREL_TOUCH_RISE: f64 = 18.0;
/// `barrel_touch` fall height.
pub const BARREL_TOUCH_FALL: f64 = 36.0;
/// `explosive` effects bits (`spawnflags & 2 -> 0x1000`, `& 4 -> 0x2000`).
pub const EXPLOSIVE_EFFECTS_BIT_2: i32 = 0x1000;
/// `explosive` second effects bit.
pub const EXPLOSIVE_EFFECTS_BIT_4: i32 = 0x2000;

/// Register the `createQ2SceneryModule` callbacks (`sceneryCallbacks`).
/// `freeQ2Entity` is the `callbacks.ts` baseline, not a scenery name,
/// and is registered there. Idempotent.
pub fn register_scenery_live(registry: &mut Q2LiveCallbacks) -> Result<(), String> {
    for name in SCENERY_THINKS {
        registry.register_family(CallbackFamily::Think, &[(name, name)])?;
    }
    for name in SCENERY_USES {
        registry.register_family(CallbackFamily::Use, &[(name, name)])?;
    }
    for name in SCENERY_TOUCHES {
        registry.register_family(CallbackFamily::Touch, &[(name, name)])?;
    }
    for name in SCENERY_DIES {
        registry.register_family(CallbackFamily::Die, &[(name, name)])?;
    }
    Ok(())
}

/// One host trace result (`host.trace`), f64 array form.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneryTrace {
    /// Actor hit (`trace.hit.kind === "actor"`), if any.
    pub hit_actor: Option<SavedActorId>,
    /// World hit (`trace.hit.kind === "world"`).
    pub hit_world: bool,
    pub fraction: f64,
    pub start_solid: bool,
    pub all_solid: bool,
    pub end: [f64; 3],
}

impl Default for SceneryTrace {
    fn default() -> Self {
        Self {
            hit_actor: None,
            hit_world: false,
            fraction: 1.0,
            start_solid: false,
            all_solid: false,
            end: [0.0, 0.0, 0.0],
        }
    }
}

/// Snapshot of a contact body (`host.bodies.read(contact.other)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneryContactBody {
    pub origin: [f64; 3],
    pub ground: Option<SavedActorId>,
}

fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// `normalize`: a zero vector returns itself (`normalize3DoubleHypot`).
fn normalize3(value: [f64; 3]) -> [f64; 3] {
    let magnitude = (value[0] * value[0] + value[1] * value[1] + value[2] * value[2]).sqrt();
    if magnitude == 0.0 {
        value
    } else {
        [
            value[0] / magnitude,
            value[1] / magnitude,
            value[2] / magnitude,
        ]
    }
}

/// Random debris point around `center`: `(r*2 - 1) * size * scale` per axis
/// (draws run x, y, z, as in TS).
fn random_point(
    host: &mut dyn SceneryLiveHost,
    center: [f64; 3],
    size: [f64; 3],
    scale: f64,
) -> [f64; 3] {
    let x = center[0] + (host.random() * 2.0 - 1.0) * size[0] * scale;
    let y = center[1] + (host.random() * 2.0 - 1.0) * size[1] * scale;
    let z = center[2] + (host.random() * 2.0 - 1.0) * size[2] * scale;
    [x, y, z]
}

/// Director/world seam for the foundation-scenery live layer.
///
/// Mirrors `Q2GameServices` (`create`/`move`/`solid`/`motion`/`show`/
/// `link`/`schedule`/`remove`/`sound`/`radiusDamage`/`useTargets`/
/// `body`/`entity`), `Q2FoundationHost` (`random`/`frameSeconds`/
/// `combat`/`bodies`/`trace`/`emit`/`worldActor`, `options.mode`/
/// `options.edition`) and `numberField`/`integerField` over spawn data.
/// All methods default to honest no-ops so in-crate hosts keep
/// compiling; a real host overrides what it executes. Split setters
/// (`set_origin`/`set_velocity`/`set_bounds`/`set_ground`) compose one
/// TS `game.move(entity, patch, false)`; `create_combat` is always the
/// fixed TS record (armor none/none, damageable, mortal, no team);
/// `emit_effect` carries the `q2:explosion{n}` effect with the TS
/// direction-zero/count-1/color-0 record. Host remainders without a
/// seam here: `kill_q2_box` (delegate to
/// `q2_base_movers::BaseMoversLive::kill_q2_box`),
/// `throw_gib`/`throw_head` (delegate to `q2_gibs::throw_gib`/
/// `throw_head`), and `check_entity_bottom` (delegate to the
/// `checkEntityBottom` executor in `ai.ts`).
pub trait SceneryLiveHost {
    /// Host random (`host.random()`).
    fn random(&mut self) -> f64 {
        0.5
    }
    /// Host frame delta (`host.frameSeconds()`).
    fn frame_seconds(&self) -> f64 {
        0.1
    }
    /// `game.options.edition === "rerelease"`.
    fn edition_rerelease(&self) -> bool {
        false
    }
    /// `game.options.mode === "deathmatch"`.
    fn deathmatch(&self) -> bool {
        false
    }
    /// `game.create(classname)`; `None` is an honest host remainder.
    fn create_entity(&mut self, _classname: &str) -> Option<SavedActorId> {
        None
    }
    /// `game.remove(entity)`.
    fn remove(&mut self, _actor: SavedActorId) {}
    /// `game.show(entity)`.
    fn show(&mut self, _actor: SavedActorId) {}
    /// `game.link(entity)` (banner spawn).
    fn link(&mut self, _actor: SavedActorId) {}
    /// `game.schedule(entity, delay, think)`.
    fn schedule(&mut self, _actor: SavedActorId, _think: &str, _delay: f64) {}
    /// Entity frame.
    fn frame(&self, _actor: SavedActorId) -> i32 {
        0
    }
    /// Entity frame write.
    fn set_frame(&mut self, _actor: SavedActorId, _frame: i32) {}
    /// Entity `spawnflags`.
    fn spawnflags(&self, _actor: SavedActorId) -> i32 {
        0
    }
    /// Entity `spawnflags` write.
    fn set_spawnflags(&mut self, _actor: SavedActorId, _flags: i32) {}
    /// Entity `targetname`.
    fn targetname(&self, _actor: SavedActorId) -> String {
        String::new()
    }
    /// Entity `visible`.
    fn visible(&self, _actor: SavedActorId) -> bool {
        false
    }
    /// Entity `visible` write.
    fn set_visible(&mut self, _actor: SavedActorId, _visible: bool) {}
    /// Whether the solid is `none` (`entity.solid === "none"`).
    fn solid_is_none(&self, _actor: SavedActorId) -> bool {
        false
    }
    /// `game.solid(entity, kind)`.
    fn set_solid(&mut self, _actor: SavedActorId, _kind: &str) {}
    /// `game.motion(entity, kind)`.
    fn set_motion(&mut self, _actor: SavedActorId, _kind: &str) {}
    /// `entity.model = ...`.
    fn set_model(&mut self, _actor: SavedActorId, _path: &str) {}
    /// `entity.effects |= bits`.
    fn or_effects(&mut self, _actor: SavedActorId, _bits: i32) {}
    /// `entity.serverFlags |= bits`.
    fn or_server_flags(&mut self, _actor: SavedActorId, _bits: i32) {}
    /// `entity.angularVelocity = ...`.
    fn set_angular_velocity(&mut self, _actor: SavedActorId, _vel: [f64; 3]) {}
    /// `entity.use = ...`.
    fn set_use(&mut self, _actor: SavedActorId, _use: Option<&str>) {}
    /// `entity.touch = ...`.
    fn set_touch(&mut self, _actor: SavedActorId, _touch: Option<&str>) {}
    /// `entity.die = ...`.
    fn set_die(&mut self, _actor: SavedActorId, _die: Option<&str>) {}
    /// `entity.maxHealth`.
    fn max_health(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    /// `entity.maxHealth` write.
    fn set_max_health(&mut self, _actor: SavedActorId, _health: f64) {}
    /// `entity.damage`.
    fn damage_field(&self, _actor: SavedActorId) -> i32 {
        0
    }
    /// `entity.damage` write.
    fn set_damage(&mut self, _actor: SavedActorId, _damage: i32) {}
    /// `entity.activator`.
    fn activator(&self, _actor: SavedActorId) -> Option<SavedActorId> {
        None
    }
    /// `entity.activator` write.
    fn set_activator(&mut self, _actor: SavedActorId, _activator: Option<SavedActorId>) {}
    /// Body origin (`game.body(entity).origin`).
    fn body_origin(&self, _actor: SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    /// Body velocity.
    fn body_velocity(&self, _actor: SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    /// Body bounds (min/max).
    fn body_bounds(&self, _actor: SavedActorId) -> ([f64; 3], [f64; 3]) {
        ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0])
    }
    /// Body ground link.
    fn body_ground(&self, _actor: SavedActorId) -> Option<SavedActorId> {
        None
    }
    /// Body exists (`host.bodies.read(actor) !== null`).
    fn has_body(&self, _actor: SavedActorId) -> bool {
        true
    }
    /// Body origin write (`game.move` origin patch, link false).
    fn set_origin(&mut self, _actor: SavedActorId, _origin: [f64; 3]) {}
    /// Body velocity write (`game.move` velocity patch).
    fn set_velocity(&mut self, _actor: SavedActorId, _velocity: [f64; 3]) {}
    /// Body bounds write (`game.move` bounds patch).
    fn set_bounds(&mut self, _actor: SavedActorId, _min: [f64; 3], _max: [f64; 3]) {}
    /// Body ground write (`game.move` ground patch).
    fn set_ground(&mut self, _actor: SavedActorId, _ground: Option<SavedActorId>) {}
    /// `host.combat.create(actor, fixed scenery record)`.
    fn create_combat(&mut self, _actor: SavedActorId, _health: f64, _mass: f64) {}
    /// Combat read (`host.combat.read(actor) !== null`).
    fn has_combat(&self, _actor: SavedActorId) -> bool {
        false
    }
    /// Combat health (`host.combat.read(actor)?.health`).
    fn combat_health(&self, _actor: SavedActorId) -> Option<f64> {
        None
    }
    /// Combat mass (`host.combat.read(actor)?.mass`).
    fn combat_mass(&self, _actor: SavedActorId) -> Option<f64> {
        None
    }
    /// `combat.setTraits(actor, { canTakeDamage: false })`.
    fn set_can_take_damage(&mut self, _actor: SavedActorId, _can: bool) {}
    /// `radiusDamage(self, attacker, damage, null, radius, mod)`.
    fn radius_damage(
        &mut self,
        _actor: SavedActorId,
        _attacker: Option<SavedActorId>,
        _damage: i32,
        _radius: i32,
        _means: i32,
    ) {
    }
    /// `game.useTargets(actor, activator)`.
    fn use_targets(&mut self, _actor: SavedActorId, _activator: Option<SavedActorId>) {}
    /// `host.emit({ kind: "effect", effect, origin, direction: zero, count: 1, color: 0 })`.
    fn emit_effect(&mut self, _effect: &str, _origin: [f64; 3]) {}
    /// `game.sound(actor, path, channel)`.
    fn sound(&mut self, _actor: SavedActorId, _path: &str, _channel: i32) {}
    /// `host.worldActor()`.
    fn world_actor(&self) -> Option<SavedActorId> {
        None
    }
    /// `host.trace` over the entity box.
    fn trace(
        &self,
        _ignore: SavedActorId,
        _start: [f64; 3],
        _end: [f64; 3],
        _bounds: ([f64; 3], [f64; 3]),
        _mask: i32,
    ) -> SceneryTrace {
        SceneryTrace::default()
    }
    /// Contact body (`host.bodies.read(contact.other)`).
    fn contact_body(&self, _actor: SavedActorId) -> Option<SceneryContactBody> {
        None
    }
    /// `checkEntityBottom(game, entity, origin)` (host remainder).
    fn check_entity_bottom(&self, _actor: SavedActorId, _origin: [f64; 3]) -> bool {
        false
    }
    /// `killQ2Box(actor)` (host delegates to the movers executor).
    fn kill_q2_box(&mut self, _actor: SavedActorId) -> bool {
        true
    }
    /// `throwGib(self, game, model, damage)` (host delegates to `q2_gibs`).
    fn throw_gib(&mut self, _actor: SavedActorId, _model: &str, _damage: f64) {}
    /// `throwHead(self, game, model, damage)` (host delegates to `q2_gibs`).
    fn throw_head(&mut self, _actor: SavedActorId, _model: &str, _damage: f64) {}
    /// `numberField(entity.spawn, key)`.
    fn spawn_number(&self, _actor: SavedActorId, _key: &str) -> f64 {
        0.0
    }
    /// `integerField(entity.spawn, key)`.
    fn spawn_int(&self, _actor: SavedActorId, _key: &str) -> i32 {
        0
    }
    /// `entity.spawn.values.get(key)` (`None` = absent).
    fn spawn_value(&self, _actor: SavedActorId, _key: &str) -> Option<String> {
        None
    }
    /// Whether LMCTF DM `func_explosive` respawn rules apply (`lmctf60/g_misc.c:736-865`).
    fn lmctf_rules(&self) -> bool {
        false
    }
    /// Entity `speed` spawnfield (LMCTF `func_explosive` DM respawn delay in seconds).
    fn speed(&self, _actor: SavedActorId) -> f64 {
        0.0
    }
    /// Restore combat health on respawn (`func_explosive_respawn`).
    fn set_health(&mut self, _actor: SavedActorId, _health: f64) {}
}

/// Live foundation-scenery bodies (`createQ2SceneryModule`).
///
/// Stateless: every piece of state lives on host entities, so the
/// struct carries no tables and needs no checkpoint.
#[derive(Clone, Copy, Debug, Default)]
pub struct FoundationSceneryLive;

impl FoundationSceneryLive {
    /// Empty live layer.
    pub fn new() -> Self {
        Self
    }

    /// `throwQ2Debris`: spawn one timed bounce chunk. Random draws run
    /// in TS order (velocity x/y/z, angular x/y/z, lifetime).
    pub fn throw_debris(
        &mut self,
        host: &mut dyn SceneryLiveHost,
        self_actor: SavedActorId,
        model: &str,
        speed: f64,
        origin: [f64; 3],
    ) -> Option<SavedActorId> {
        let chunk = host.create_entity(DEBRIS_CLASSNAME)?;
        host.set_model(chunk, model);
        let randoms = [host.random(), host.random(), host.random()];
        let velocity = throw_debris_velocity(host.body_velocity(self_actor), randoms, speed);
        host.set_origin(chunk, origin);
        host.set_velocity(chunk, velocity);
        let angular = [host.random(), host.random(), host.random()];
        host.set_angular_velocity(chunk, throw_debris_angular(angular));
        host.create_combat(chunk, 0.0, 0.0);
        host.set_die(chunk, Some(FREE_ENTITY));
        host.set_motion(chunk, "bounce");
        host.set_solid(chunk, "none");
        host.show(chunk);
        let lifetime = debris_lifetime(host.random());
        host.schedule(chunk, FREE_ENTITY, lifetime);
        Some(chunk)
    }

    /// `explode`: emit `q2:explosion{type}` at the body origin, remove.
    pub fn explode(
        &mut self,
        host: &mut dyn SceneryLiveHost,
        actor: SavedActorId,
        explosion_type: i32,
    ) {
        let effect = format!("q2:explosion{}", explosion_type);
        host.emit_effect(&effect, host.body_origin(actor));
        host.remove(actor);
    }

    /// `wall` spawn (`func_wall`).
    pub fn spawn_wall(&mut self, actor: SavedActorId, host: &mut dyn SceneryLiveHost) {
        host.set_motion(actor, "push");
        let flags = host.spawnflags(actor);
        host.or_effects(actor, wall_effects(flags));
        if wall_brush(flags) {
            host.set_solid(actor, "brush");
            host.show(actor);
            return;
        }
        host.set_spawnflags(actor, wall_spawnflags(flags));
        let visible = (flags & 4) != 0;
        host.set_visible(actor, visible);
        host.set_solid(actor, if visible { "brush" } else { "none" });
        host.show(actor);
        host.set_use(actor, Some("func_wall_use"));
    }

    /// `explosive` spawn (`func_explosive`).
    /// Under LMCTF DM (`lmctf60/g_misc.c:736-746`), keep `func_explosive` whenever `speed > 0`
    /// (removing only when `speed == 0.0`).
    pub fn spawn_explosive(&mut self, actor: SavedActorId, host: &mut dyn SceneryLiveHost) {
        if host.deathmatch() && (!host.lmctf_rules() || host.speed(actor) <= 0.0) {
            host.remove(actor);
            return;
        }
        host.set_motion(actor, "push");
        let flags = host.spawnflags(actor);
        let mut effects = 0;
        if (flags & 2) != 0 {
            effects |= EXPLOSIVE_EFFECTS_BIT_2;
        }
        if (flags & 4) != 0 {
            effects |= EXPLOSIVE_EFFECTS_BIT_4;
        }
        host.or_effects(actor, effects);
        let hidden = explosive_hidden(flags);
        let target_empty = host.targetname(actor).is_empty();
        if hidden {
            host.set_visible(actor, false);
            host.set_use(actor, Some("func_explosive_spawn"));
        } else if !target_empty {
            host.set_use(actor, Some("func_explosive_use"));
        }
        if hidden || target_empty {
            let mut health = host.max_health(actor);
            if health == 0.0 {
                health = 100.0;
            }
            host.set_max_health(actor, health);
            let mut mass = host.spawn_number(actor, "mass");
            if mass == 0.0 {
                mass = 75.0;
            }
            host.create_combat(actor, health, mass);
            host.set_die(actor, Some("func_explosive_die"));
        }
        let visible = host.visible(actor);
        host.set_solid(actor, if visible { "brush" } else { "none" });
        host.show(actor);
    }

    /// `barrel` spawn (`misc_explobox`).
    pub fn spawn_barrel(&mut self, actor: SavedActorId, host: &mut dyn SceneryLiveHost) {
        if host.deathmatch() {
            host.remove(actor);
            return;
        }
        host.set_model(actor, BARREL_MODEL);
        let mut health = host.max_health(actor);
        if health == 0.0 {
            health = BARREL_HEALTH as f64;
        }
        host.set_max_health(actor, health);
        let mut damage = host.damage_field(actor);
        if damage == 0 {
            damage = BARREL_DAMAGE;
        }
        host.set_damage(actor, damage);
        let mut mass = host.spawn_number(actor, "mass");
        if mass == 0.0 {
            mass = BARREL_MASS;
        }
        host.create_combat(actor, health, mass);
        host.set_bounds(actor, BARREL_BOUNDS_MIN, BARREL_BOUNDS_MAX);
        host.set_solid(actor, "box");
        host.set_motion(actor, "step");
        host.show(actor);
        host.set_die(actor, Some("barrel_delay"));
        host.set_touch(actor, Some("barrel_touch"));
        host.schedule(actor, "barrel_drop_to_floor", 2.0 * host.frame_seconds());
    }

    /// `misc_model` spawn (static display model in place).
    pub fn spawn_model(&mut self, actor: SavedActorId, host: &mut dyn SceneryLiveHost) {
        let model = host.spawn_value(actor, "model").unwrap_or_default();
        host.set_model(actor, &model);
        host.show(actor);
    }

    /// `misc_banner` spawn.
    pub fn spawn_banner(&mut self, actor: SavedActorId, host: &mut dyn SceneryLiveHost) {
        host.set_model(actor, BANNER_MODEL);
        let frame = (host.random() * 16.0).floor() as i32;
        host.set_frame(actor, frame);
        host.show(actor);
        host.link(actor);
        host.schedule(actor, "misc_banner_think", SCENERY_THINK_DELAY);
    }

    /// `misc_satellite_dish` spawn (think starts on use, not here).
    pub fn spawn_satellite(&mut self, actor: SavedActorId, host: &mut dyn SceneryLiveHost) {
        host.set_model(actor, SATELLITE_MODEL);
        host.set_bounds(actor, SATELLITE_BOUNDS_MIN, SATELLITE_BOUNDS_MAX);
        host.set_use(actor, Some("satellite_use"));
        host.set_solid(actor, "box");
        host.show(actor);
    }

    /// `misc_deadsoldier` spawn.
    pub fn spawn_deadsoldier(&mut self, actor: SavedActorId, host: &mut dyn SceneryLiveHost) {
        if host.deathmatch() {
            host.remove(actor);
            return;
        }
        host.set_model(actor, DEADSOLDIER_MODEL);
        host.set_frame(actor, deadsoldier_frame(host.spawnflags(actor)));
        host.or_server_flags(actor, DEADSOLDIER_SERVER_FLAGS);
        host.create_combat(
            actor,
            host.spawn_int(actor, "health") as f64,
            DEADSOLDIER_MASS,
        );
        host.set_bounds(actor, DEADSOLDIER_BOUNDS_MIN, DEADSOLDIER_BOUNDS_MAX);
        host.set_die(actor, Some("misc_deadsoldier_die"));
        host.set_solid(actor, "box");
        host.show(actor);
    }

    /// `misc_gib_head` spawn.
    pub fn spawn_gib_head(&mut self, actor: SavedActorId, host: &mut dyn SceneryLiveHost) {
        host.set_model(actor, GIB_HEAD_MODEL);
        host.or_effects(actor, GIB_HEAD_EFFECTS);
        host.or_server_flags(actor, GIB_HEAD_SERVER_FLAGS);
        let randoms = [host.random(), host.random(), host.random()];
        host.set_angular_velocity(
            actor,
            [
                randoms[0] * GIB_HEAD_ANGULAR,
                randoms[1] * GIB_HEAD_ANGULAR,
                randoms[2] * GIB_HEAD_ANGULAR,
            ],
        );
        host.create_combat(actor, 0.0, 0.0);
        host.set_die(actor, Some(FREE_ENTITY));
        host.set_motion(actor, "toss");
        host.set_solid(actor, "none");
        host.show(actor);
        host.schedule(actor, FREE_ENTITY, GIB_HEAD_LIFETIME);
    }

    /// Spawn dispatch (`createQ2SceneryModule` switch; `false` = unserved).
    pub fn spawn(
        &mut self,
        actor: SavedActorId,
        classname: &str,
        host: &mut dyn SceneryLiveHost,
    ) -> bool {
        match scenery_spawn_route(classname) {
            Some(ScenerySpawn::Wall) => self.spawn_wall(actor, host),
            Some(ScenerySpawn::Explosive) => self.spawn_explosive(actor, host),
            Some(ScenerySpawn::Explobox) => self.spawn_barrel(actor, host),
            Some(ScenerySpawn::Model) => self.spawn_model(actor, host),
            Some(ScenerySpawn::Banner) => self.spawn_banner(actor, host),
            Some(ScenerySpawn::SatelliteDish) => self.spawn_satellite(actor, host),
            Some(ScenerySpawn::DeadSoldier) => self.spawn_deadsoldier(actor, host),
            Some(ScenerySpawn::GibHead) => self.spawn_gib_head(actor, host),
            None => return false,
        }
        true
    }

    /// `func_wall_use`: toggle visibility, crush when shown.
    pub fn func_wall_use(&mut self, actor: SavedActorId, host: &mut dyn SceneryLiveHost) {
        let visible = host.solid_is_none(actor);
        host.set_visible(actor, visible);
        host.set_solid(actor, if visible { "brush" } else { "none" });
        if visible {
            host.kill_q2_box(actor);
        }
        host.show(actor);
        if (host.spawnflags(actor) & 2) == 0 {
            host.set_use(actor, None);
        }
    }

    /// `breakApart`: debris burst, targets, explode (`damage != 0`) or remove.
    pub fn break_apart(
        &mut self,
        actor: SavedActorId,
        inflictor: Option<SavedActorId>,
        attacker: Option<SavedActorId>,
        host: &mut dyn SceneryLiveHost,
    ) {
        let origin = host.body_origin(actor);
        let (bounds_min, bounds_max) = host.body_bounds(actor);
        let size = [
            (bounds_max[0] - bounds_min[0]) * 0.5,
            (bounds_max[1] - bounds_min[1]) * 0.5,
            (bounds_max[2] - bounds_min[2]) * 0.5,
        ];
        let center = add3(add3(origin, bounds_min), size);
        host.set_origin(actor, center);
        if host.has_combat(actor) {
            host.set_can_take_damage(actor, false);
        }
        let damage = host.damage_field(actor);
        if damage != 0 {
            host.radius_damage(actor, attacker, damage, damage + 40, 25);
        }
        let from = match inflictor {
            None => center,
            Some(inflictor) => {
                if host.has_body(inflictor) {
                    host.body_origin(inflictor)
                } else {
                    center
                }
            }
        };
        let direction = normalize3(sub3(center, from));
        host.set_velocity(
            actor,
            [
                direction[0] * BREAK_APART_KICK,
                direction[1] * BREAK_APART_KICK,
                direction[2] * BREAK_APART_KICK,
            ],
        );
        let mut mass = host.spawn_number(actor, "mass");
        if mass == 0.0 {
            mass = 75.0;
        }
        let (count_one, count_two) = break_apart_debris_counts(mass);
        for _ in 0..count_one {
            let point = random_point(host, center, size, 0.5);
            self.throw_debris(host, actor, DEBRIS1_MODEL, 1.0, point);
        }
        for _ in 0..count_two {
            let point = random_point(host, center, size, 0.5);
            self.throw_debris(host, actor, DEBRIS2_MODEL, 2.0, point);
        }
        host.use_targets(actor, attacker);
        if host.deathmatch() && host.lmctf_rules() && host.speed(actor) > 0.0 {
            if damage != 0 {
                let origin = host.body_origin(actor);
                host.emit_effect("q2:explosion", origin);
            }
            host.set_visible(actor, false);
            host.set_solid(actor, "none");
            host.set_can_take_damage(actor, false);
            host.show(actor);
            let delay = host.speed(actor);
            host.schedule(actor, "func_explosive_respawn", delay);
        } else if damage != 0 {
            self.explode(host, actor, 1);
        } else {
            host.remove(actor);
        }
    }

    /// LMCTF `func_explosive_respawn` (`lmctf60/g_misc.c:848-865`): plays `"tank/thud.wav"`,
    /// restores `SOLID_BSP` (`"brush"`), `DAMAGE_YES`, health, and runs `KillBox`.
    pub fn func_explosive_respawn(&mut self, actor: SavedActorId, host: &mut dyn SceneryLiveHost) {
        host.sound(actor, "tank/thud.wav", 0);
        host.set_visible(actor, true);
        host.set_solid(actor, "brush");
        host.set_can_take_damage(actor, true);
        let max_hp = host.max_health(actor);
        host.set_health(actor, if max_hp > 0.0 { max_hp } else { 100.0 });
        host.kill_q2_box(actor);
        host.show(actor);
    }

    /// `func_explosive_spawn`: reveal the hidden explosive, crush.
    pub fn func_explosive_spawn_use(
        &mut self,
        actor: SavedActorId,
        host: &mut dyn SceneryLiveHost,
    ) {
        host.set_visible(actor, true);
        host.set_use(actor, None);
        host.set_solid(actor, "brush");
        host.kill_q2_box(actor);
        host.show(actor);
    }

    /// `blast` (`barrel_explode` think).
    pub fn blast(&mut self, actor: SavedActorId, host: &mut dyn SceneryLiveHost) {
        let attacker = host.activator(actor).unwrap_or(actor);
        let damage = host.damage_field(actor);
        host.radius_damage(actor, Some(attacker), damage, damage + 40, 26);
        let origin = host.body_origin(actor);
        let (bounds_min, bounds_max) = host.body_bounds(actor);
        let size = sub3(bounds_max, bounds_min);
        let low = add3(origin, bounds_min);
        let center = add3(low, [size[0] * 0.5, size[1] * 0.5, size[2] * 0.5]);
        for _ in 0..2 {
            let point = random_point(host, center, size, 1.0);
            self.throw_debris(
                host,
                actor,
                DEBRIS1_MODEL,
                (1.5 * damage as f64) / 200.0,
                point,
            );
        }
        let corners = [
            low,
            add3(low, [size[0], 0.0, 0.0]),
            add3(low, [0.0, size[1], 0.0]),
            add3(low, [size[0], size[1], 0.0]),
        ];
        for point in corners {
            self.throw_debris(
                host,
                actor,
                DEBRIS3_MODEL,
                (1.75 * damage as f64) / 200.0,
                point,
            );
        }
        for _ in 0..8 {
            let point = random_point(host, center, size, 1.0);
            self.throw_debris(
                host,
                actor,
                DEBRIS2_MODEL,
                ((2.0 * damage as f64) / 200.0).trunc(),
                point,
            );
        }
        let explosion_type = blast_explosion_type(host.body_ground(actor).is_some());
        self.explode(host, actor, explosion_type);
    }

    /// `barrel_delay` die: disarm, keep the attacker, arm `blast`.
    pub fn barrel_delay(
        &mut self,
        actor: SavedActorId,
        attacker: Option<SavedActorId>,
        host: &mut dyn SceneryLiveHost,
    ) {
        host.set_can_take_damage(actor, false);
        host.set_activator(actor, attacker);
        host.schedule(actor, "barrel_explode", 2.0 * host.frame_seconds());
    }

    /// `barrel_drop_to_floor` think: lift one unit, settle on the trace.
    pub fn barrel_drop_to_floor(&mut self, actor: SavedActorId, host: &mut dyn SceneryLiveHost) {
        let start = barrel_drop_lift(host.body_origin(actor));
        host.set_origin(actor, start);
        let end = [start[0], start[1], start[2] - BARREL_DROP_DEPTH];
        let trace = host.trace(actor, start, end, host.body_bounds(actor), BARREL_DROP_MASK);
        if barrel_drop_commits(trace.fraction, trace.all_solid) {
            host.set_origin(actor, trace.end);
            let ground = match trace.hit_actor {
                Some(victim) => Some(victim),
                None => {
                    if trace.hit_world {
                        host.world_actor()
                    } else {
                        None
                    }
                }
            };
            host.set_ground(actor, ground);
        }
    }

    /// `barrel_touch`: walkmove (rise 18, fall 36) with the ledge check.
    pub fn barrel_touch(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn SceneryLiveHost,
    ) {
        let Some(contact) = host.contact_body(other) else {
            return;
        };
        let Some(other_mass) = host.combat_mass(other) else {
            return;
        };
        if contact.ground.is_none() {
            return;
        }
        if contact.ground == Some(actor) {
            return;
        }
        let origin = host.body_origin(actor);
        let delta = sub3(origin, contact.origin);
        let direction = normalize3([delta[0], delta[1], 0.0]);
        let self_mass = host.combat_mass(actor).unwrap_or(400.0);
        let distance = (20.0 * other_mass / self_mass) * host.frame_seconds();
        let destination = [
            origin[0] + direction[0] * distance,
            origin[1] + direction[1] * distance,
            origin[2] + direction[2] * distance,
        ];
        let mask = monster_solid_mask(host.edition_rerelease());
        let start = [
            destination[0],
            destination[1],
            destination[2] + BARREL_TOUCH_RISE,
        ];
        let end = [start[0], start[1], start[2] - BARREL_TOUCH_FALL];
        let bounds = host.body_bounds(actor);
        let mut trace = host.trace(actor, start, end, bounds, mask);
        if trace.all_solid {
            return;
        }
        if trace.start_solid {
            let start = [start[0], start[1], start[2] - BARREL_TOUCH_RISE];
            trace = host.trace(actor, start, end, bounds, mask);
            if trace.start_solid || trace.all_solid {
                return;
            }
        }
        if trace.fraction == 1.0 {
            return;
        }
        if !host.check_entity_bottom(actor, trace.end) {
            return;
        }
        host.set_origin(actor, trace.end);
    }

    /// `misc_banner_think`: cycle frames 0..16.
    pub fn banner_think(&mut self, actor: SavedActorId, host: &mut dyn SceneryLiveHost) {
        host.set_frame(actor, banner_frame(host.frame(actor)));
        host.show(actor);
        host.schedule(actor, "misc_banner_think", SCENERY_THINK_DELAY);
    }

    /// `misc_satellite_dish_think`: run to frame 38.
    pub fn satellite_think(&mut self, actor: SavedActorId, host: &mut dyn SceneryLiveHost) {
        let frame = satellite_frame(host.frame(actor));
        host.set_frame(actor, frame);
        host.show(actor);
        if frame < SATELLITE_END {
            host.schedule(actor, "misc_satellite_dish_think", SCENERY_THINK_DELAY);
        }
    }

    /// `satellite_use`: rewind and start `satelliteThink`.
    pub fn satellite_use(&mut self, actor: SavedActorId, host: &mut dyn SceneryLiveHost) {
        host.set_frame(actor, 0);
        host.schedule(actor, "misc_satellite_dish_think", SCENERY_THINK_DELAY);
    }

    /// `misc_deadsoldier_die`: gib burst below `-80` health.
    pub fn deadsoldier_die(
        &mut self,
        actor: SavedActorId,
        damage: f64,
        host: &mut dyn SceneryLiveHost,
    ) {
        if !deadsoldier_die_gate(host.combat_health(actor).unwrap_or(0.0)) {
            return;
        }
        host.sound(actor, DEADSOLDIER_GIB_SOUND, DEADSOLDIER_SOUND_CHANNEL);
        for _ in 0..DEADSOLDIER_GIB_COUNT {
            host.throw_gib(actor, DEADSOLDIER_MEAT_MODEL, damage);
        }
        host.throw_head(actor, DEADSOLDIER_HEAD_MODEL, damage);
    }

    /// Think dispatch by registered name; `false` for unknown.
    pub fn dispatch_think(
        &mut self,
        name: &str,
        actor: SavedActorId,
        host: &mut dyn SceneryLiveHost,
    ) -> bool {
        match name {
            "barrel_explode" => self.blast(actor, host),
            "barrel_drop_to_floor" => self.barrel_drop_to_floor(actor, host),
            "misc_banner_think" => self.banner_think(actor, host),
            "misc_satellite_dish_think" => self.satellite_think(actor, host),
            "func_explosive_respawn" => self.func_explosive_respawn(actor, host),
            _ => return false,
        }
        true
    }

    /// Use dispatch by registered name; `false` for unknown.
    pub fn dispatch_use(
        &mut self,
        name: &str,
        actor: SavedActorId,
        other: Option<SavedActorId>,
        _activator: Option<SavedActorId>,
        host: &mut dyn SceneryLiveHost,
    ) -> bool {
        match name {
            "func_wall_use" => self.func_wall_use(actor, host),
            "func_explosive_spawn" => self.func_explosive_spawn_use(actor, host),
            "func_explosive_use" => self.break_apart(actor, Some(actor), other, host),
            "satellite_use" => self.satellite_use(actor, host),
            _ => return false,
        }
        true
    }

    /// Touch dispatch by registered name; `false` for unknown.
    pub fn dispatch_touch(
        &mut self,
        name: &str,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn SceneryLiveHost,
    ) -> bool {
        match name {
            "barrel_touch" => self.barrel_touch(actor, other, host),
            _ => return false,
        }
        true
    }

    /// Die dispatch by registered name; `false` for unknown.
    pub fn dispatch_die(
        &mut self,
        name: &str,
        actor: SavedActorId,
        inflictor: Option<SavedActorId>,
        attacker: Option<SavedActorId>,
        damage: f64,
        host: &mut dyn SceneryLiveHost,
    ) -> bool {
        match name {
            "func_explosive_die" => self.break_apart(actor, inflictor, attacker, host),
            "barrel_delay" => self.barrel_delay(actor, attacker, host),
            "misc_deadsoldier_die" => self.deadsoldier_die(actor, damage, host),
            _ => return false,
        }
        true
    }
}

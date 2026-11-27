// NEEDS-LIB-REGISTRATION
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 port-absence kernels and type shapes.
//! Port of the named gaps in `src/content/q2/base/monsters/common.ts`
//! (`forwardShot`), `src/content/q2/foundation/monsters/ai.ts`
//! (`traceGroundActor`, `checkEntityBottom`), `src/content/q2/foundation/scenery.ts`
//! (`createQ2SceneryModule`, `throwQ2Debris`, `killQ2Box` trace loop),
//! `src/content/q2/foundation/items.ts` (`Q2ItemHooks`, `Q2DropOptions`,
//! `createQ2ItemModule`), `src/content/q2/foundation/monsters/index.ts`
//! (`Q2MonsterHooks`), `src/content/q2/multiplayer/lmctf/spawns.ts`
//! (`selectLmctfSpawn` full fallback chain), and the type shapes in
//! `weapons/types.ts`, `base/player/types.ts`, `lmctf/types.ts`,
//! `lmctf/flags.ts` and `ctf/match.ts` (`Q2CtfMatchActions`).
//! Host entity/combat/trace wiring stays host-bound; this module carries the
//! pure decisions, hook surfaces and factories. Reuses `q2_monster_ai`,
//! `q2_monster_types`, `q2_foundation_gibs`, `q2_foundation_muzzle`,
//! `q2_scenery`, `q2_items`, `q2_weapon_definitions`,
//! `q2_player_rules`, `q2_lmctf_types`, `q2_lmctf_spawns`,
//! `q2_lmctf_flags` and `q2_ctf_checkpoint`.

use crate::q2_ctf_checkpoint::SavedActor;
use crate::q2_foundation_muzzle::muzzle_offset;
use crate::q2_items::Q2ItemModule;
use crate::q2_lmctf_spawns::{
    better_spot, farthest_index, spawn_origin, team_spawn_index, SPAWN_Z,
};
use crate::q2_monster_ai::{monster_solid_mask, TRACE_HIT_ACTOR, TRACE_HIT_WORLD};
use crate::q2_monster_types::PlatformState;
use crate::q2_scenery::{CRUSH_DAMAGE, CRUSH_MASK, DEBRIS_ANGULAR};

// ---------------------------------------------------------------------------
// forwardShot (`base/monsters/common.ts` + `projectFlash` in `ai.ts`)
// ---------------------------------------------------------------------------

/// `projectFlash(context, offset)`: origin plus forward/right offsets scaled
/// by the rerelease size (classic ignores entity scale).
pub fn project_flash(origin: [f64; 3], angles: [f64; 3], offset: [f64; 3], scale: f64) -> [f64; 3] {
    let vectors = quake_core::math::angle_vectors_rule(
        quake_contracts::math::Vec3 {
            x: angles[0] as f32,
            y: angles[1] as f32,
            z: angles[2] as f32,
        },
        quake_core::math::AngleMathRule::Native,
    );
    let size = scale;
    [
        origin[0]
            + (vectors.forward.x as f64) * offset[0] * size
            + (vectors.right.x as f64) * offset[1] * size,
        origin[1]
            + (vectors.forward.y as f64) * offset[0] * size
            + (vectors.right.y as f64) * offset[1] * size,
        origin[2]
            + (vectors.forward.z as f64) * offset[0] * size
            + (vectors.right.z as f64) * offset[1] * size
            + offset[2] * size,
    ]
}

/// `forwardShot(context, flash)`: projectile start plus the body forward.
pub fn forward_shot(
    origin: [f64; 3],
    angles: [f64; 3],
    offset: [f64; 3],
    scale: f64,
) -> ([f64; 3], [f64; 3]) {
    let start = project_flash(origin, angles, offset, scale);
    let forward = quake_core::math::angle_vectors_rule(
        quake_contracts::math::Vec3 {
            x: angles[0] as f32,
            y: angles[1] as f32,
            z: angles[2] as f32,
        },
        quake_core::math::AngleMathRule::Native,
    )
    .forward;
    (
        start,
        [forward.x as f64, forward.y as f64, forward.z as f64],
    )
}

/// `forwardShot` with a muzzle flash id: `muzzleOffset(edition, flash)` feeds
/// `projectFlash`. Flash ids outside the source table return `None`
/// (`recordAt` throws in TS).
pub fn forward_shot_flash(
    origin: [f64; 3],
    angles: [f64; 3],
    rerelease: bool,
    flash: i32,
    scale: f64,
) -> Option<([f64; 3], [f64; 3])> {
    if flash < 0 {
        return None;
    }
    let offset = muzzle_offset(rerelease, flash as usize)?;
    Some(forward_shot(
        origin,
        angles,
        [offset.0, offset.1, offset.2],
        scale,
    ))
}

// ---------------------------------------------------------------------------
// traceGroundActor + checkEntityBottom (`foundation/monsters/ai.ts`)
// ---------------------------------------------------------------------------

/// `traceGroundActor(trace, game)`: actor hit passes through, the world hit
/// resolves to the world actor, anything else grounds on nothing.
pub fn trace_ground_actor(hit_kind: u8, hit_actor: Option<u32>, world_actor: u32) -> Option<u32> {
    if hit_kind == TRACE_HIT_ACTOR {
        hit_actor
    } else if hit_kind == TRACE_HIT_WORLD {
        Some(world_actor)
    } else {
        None
    }
}

/// `checkEntityBottom` support plane: gravity pointing down grounds on the
/// minimum z, a ceiling gravity grounds on the maximum z.
pub fn check_bottom_support(
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    gravity_z: f64,
) -> (f64, i32) {
    let ceiling = gravity_z > 0.0;
    let direction = if ceiling { 1 } else { -1 };
    let support = if ceiling {
        bounds_max[2]
    } else {
        bounds_min[2]
    };
    (support, direction)
}

/// `checkEntityBottom` corner probe points at `support + direction`.
pub fn check_bottom_corners(
    minimum: [f64; 3],
    maximum: [f64; 3],
    support: f64,
    direction: i32,
) -> [[f64; 3]; 4] {
    let z = support + direction as f64;
    [
        [minimum[0], minimum[1], z],
        [minimum[0], maximum[1], z],
        [maximum[0], minimum[1], z],
        [maximum[0], maximum[1], z],
    ]
}

/// `checkEntityBottom` fast path: every corner inside solid contents `1`.
pub fn check_bottom_all_contents_solid(contents: [i32; 4]) -> bool {
    contents.iter().all(|v| *v == 1)
}

/// `checkEntityBottom` middle trace: `fraction == 1` means no floor.
pub fn check_bottom_middle_failed(fraction: f64) -> bool {
    fraction == 1.0
}

/// `checkEntityBottom` rise height for the middle trace.
pub const CHECK_BOTTOM_TRACE_HEIGHT: f64 = 36.0;

/// `checkEntityBottom` floor-height tolerance for corner traces.
pub const CHECK_BOTTOM_HEIGHT_TOLERANCE: f64 = 18.0;

/// Rerelease spawnflag bypass (`& 131072` skips the quadrant traces).
pub const CHECK_BOTTOM_BYPASS_FLAG: i32 = 131072;

/// `checkEntityBottom` rerelease bypass gate.
pub fn check_bottom_bypass(rerelease: bool, spawnflags: i32) -> bool {
    rerelease && (spawnflags & CHECK_BOTTOM_BYPASS_FLAG) != 0
}

/// `checkEntityBottom` middle-trace start: rerelease probes from the feet
/// (zero-z bounds), classic from the bounds center.
pub fn check_bottom_middle_start(
    origin: [f64; 3],
    minimum: [f64; 3],
    maximum: [f64; 3],
    support: f64,
    rerelease: bool,
) -> [f64; 3] {
    if rerelease {
        [origin[0], origin[1], support]
    } else {
        [
            (minimum[0] + maximum[0]) * 0.5,
            (minimum[1] + maximum[1]) * 0.5,
            support,
        ]
    }
}

/// `checkEntityBottom` middle-trace end (`direction * 36` rise).
pub fn check_bottom_middle_end(start: [f64; 3], direction: i32) -> [f64; 3] {
    [
        start[0],
        start[1],
        start[2] + direction as f64 * CHECK_BOTTOM_TRACE_HEIGHT,
    ]
}

/// `checkEntityBottom` corner quadrant half-extent.
pub fn check_bottom_quadrant(minimum: [f64; 3], maximum: [f64; 3]) -> [f64; 3] {
    [
        (maximum[0] - minimum[0]) * 0.25,
        (maximum[1] - minimum[1]) * 0.25,
        0.0,
    ]
}

/// `checkEntityBottom` corner point: rerelease inserts the quadrant probe
/// around the center, classic reuses the bounds corner.
pub fn check_bottom_point(
    corner: [f64; 3],
    center: [f64; 3],
    quadrant: [f64; 3],
    at_minimum: bool,
    rerelease: bool,
    support: f64,
) -> [f64; 3] {
    if !rerelease {
        [corner[0], corner[1], support]
    } else {
        let sign = if at_minimum { -1.0 } else { 1.0 };
        [
            center[0] + sign * quadrant[0],
            center[1] + sign * quadrant[1],
            support,
        ]
    }
}

/// `checkEntityBottom` corner-trace failure: no floor, or a floor 18 units
/// above the middle floor in the gravity direction.
pub fn check_bottom_quadrant_failed(
    fraction: f64,
    end_z: f64,
    middle_end_z: f64,
    direction: i32,
) -> bool {
    fraction == 1.0 || (end_z - middle_end_z) * direction as f64 > CHECK_BOTTOM_HEIGHT_TOLERANCE
}

/// `checkEntityBottom` corner-trace end (`direction * 36` rise).
pub fn check_bottom_corner_end(point: [f64; 3], direction: i32) -> [f64; 3] {
    [
        point[0],
        point[1],
        point[2] + direction as f64 * CHECK_BOTTOM_TRACE_HEIGHT,
    ]
}

/// `checkEntityBottom` middle-trace bounds: rerelease uses zero-height body
/// bounds, classic traces with no bounds.
pub fn check_bottom_middle_bounds(
    rerelease: bool,
    body_min: [f64; 3],
    body_max: [f64; 3],
) -> Option<([f64; 3], [f64; 3])> {
    if rerelease {
        Some((
            [body_min[0], body_min[1], 0.0],
            [body_max[0], body_max[1], 0.0],
        ))
    } else {
        None
    }
}

/// `checkEntityBottom` corner-trace bounds: rerelease uses the quadrant box
/// `(-quadrant, quadrant)`, classic traces with no bounds.
pub fn check_bottom_corner_bounds(
    rerelease: bool,
    quadrant: [f64; 3],
) -> Option<([f64; 3], [f64; 3])> {
    if rerelease {
        Some(([-quadrant[0], -quadrant[1], 0.0], quadrant))
    } else {
        None
    }
}

/// Re-export of the shared mask used by every `checkEntityBottom` trace.
pub fn check_bottom_mask(rerelease: bool) -> i32 {
    monster_solid_mask(rerelease)
}

// ---------------------------------------------------------------------------
// Scenery (`foundation/scenery.ts`): throwQ2Debris + killQ2Box + spawn module
// ---------------------------------------------------------------------------

/// `throwQ2Debris` random velocity: `100 * (2r - 1)` in x/y, `100 + 100 * (2r - 1)` in z.
pub fn throw_q2_debris_random_velocity(randoms: [f64; 3]) -> [f64; 3] {
    [
        100.0 * (randoms[0] * 2.0 - 1.0),
        100.0 * (randoms[1] * 2.0 - 1.0),
        100.0 + 100.0 * (randoms[2] * 2.0 - 1.0),
    ]
}

/// `throwQ2Debris` launch velocity: body velocity plus scaled randoms.
pub fn throw_q2_debris_velocity(
    body_velocity: [f64; 3],
    randoms: [f64; 3],
    speed: f64,
) -> [f64; 3] {
    let random = throw_q2_debris_random_velocity(randoms);
    [
        body_velocity[0] + random[0] * speed,
        body_velocity[1] + random[1] * speed,
        body_velocity[2] + random[2] * speed,
    ]
}

/// `throwQ2Debris` angular velocity: `600 * r` per axis.
pub fn throw_q2_debris_angular(randoms: [f64; 3]) -> [f64; 3] {
    [
        DEBRIS_ANGULAR * randoms[0],
        DEBRIS_ANGULAR * randoms[1],
        DEBRIS_ANGULAR * randoms[2],
    ]
}

/// `throwQ2Debris` lifetime: `5 + 5r`.
pub fn throw_q2_debris_lifetime(random: f64) -> f64 {
    5.0 + random * 5.0
}

/// `killQ2Box` crush trace mask (`0x2010003`) and damage.
pub const KILL_Q2_BOX_MASK: i32 = CRUSH_MASK;
/// `killQ2Box` crush damage (`100000` with mod 21, flags 32).
pub const KILL_Q2_BOX_DAMAGE: i32 = CRUSH_DAMAGE;
/// `killQ2Box` damage flags (`32`).
pub const KILL_Q2_BOX_FLAGS: i32 = 32;
/// `killQ2Box` damage mod (`21`).
pub const KILL_Q2_BOX_MOD: i32 = 21;

/// `killQ2Box` loop step: a non-actor hit finishes with
/// `!startSolid && !allSolid`; an actor hit is damaged next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KillQ2BoxStep {
    Finish(bool),
    Damage(u32),
}

/// `killQ2Box` trace step (`hit.kind !== "actor"` finishes).
pub fn kill_q2_box_step(
    hit_actor: Option<u32>,
    start_solid: bool,
    all_solid: bool,
) -> KillQ2BoxStep {
    match hit_actor {
        None => KillQ2BoxStep::Finish(!start_solid && !all_solid),
        Some(actor) => KillQ2BoxStep::Damage(actor),
    }
}

/// `killQ2Box` post-damage verdict on the victim entity (host-supplied):
/// a removed victim re-traces and stops only when the victim is gone,
/// otherwise the loop continues; a live non-`none` solid stops with `false`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KillQ2BoxVerdict {
    Stop(bool),
    Loop,
}

/// `killQ2Box` verdict after `damage`: `live == None` re-traces
/// (`retained == false` means the retrace no longer holds the victim).
pub fn kill_q2_box_after_removed(retained: bool) -> KillQ2BoxVerdict {
    if retained {
        KillQ2BoxVerdict::Loop
    } else {
        KillQ2BoxVerdict::Stop(true)
    }
}

/// `killQ2Box` verdict for a live victim entity: solid `!= "none"` stops.
pub fn kill_q2_box_after_live(solid_is_none: bool) -> KillQ2BoxVerdict {
    if solid_is_none {
        KillQ2BoxVerdict::Loop
    } else {
        KillQ2BoxVerdict::Stop(false)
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

/// `explosive` spawn: targeted when `targetname` is non-empty and not hidden.
pub fn explosive_targeted(spawnflags: i32, targetname_empty: bool) -> bool {
    !explosive_hidden(spawnflags) && !targetname_empty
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
/// `barrel` bounds (min/max).
pub const BARREL_BOUNDS_MIN: [f64; 3] = [-16.0, -16.0, 0.0];
/// `barrel` bounds (max).
pub const BARREL_BOUNDS_MAX: [f64; 3] = [16.0, 16.0, 40.0];
/// `barrel_delay` think delay (`2 * frameSeconds`).
pub const BARREL_DELAY_FRAMES: f64 = 2.0;

/// `breakApart` debris counts: `min(trunc(mass / 100), 8)` debris-1, then
/// `min(trunc(mass / 25), 16)` debris-2.
pub fn break_apart_debris_counts(mass: f64) -> (usize, usize) {
    let one = ((mass / 100.0).trunc() as i64).clamp(0, 8) as usize;
    let two = ((mass / 25.0).trunc() as i64).clamp(0, 16) as usize;
    (one, two)
}

/// `blast` debris counts: two debris-1 at `1.5 * damage / 200`, four
/// debris-3 at `1.75 * damage / 200`, then eight debris-2 at `trunc(2 * damage / 200)`.
pub fn blast_debris_counts(damage: i32) -> (usize, usize, usize) {
    // Speeds are damage-scaled; counts are fixed by the source loop.
    let _ = damage;
    (2, 4, 8)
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

/// `barrel_touch` step height: rise 18 then fall 36 (M_walkmove).
pub const BARREL_TOUCH_RISE: f64 = 18.0;
/// `barrel_touch` fall height.
pub const BARREL_TOUCH_FALL: f64 = 36.0;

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
// Item hooks + drop options + factory (`foundation/items.ts`)
// ---------------------------------------------------------------------------

/// `Q2ItemHooks` edition tag (rerelease rows differ in a few values).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2ItemEdition {
    Classic,
    Rerelease,
}

/// `Q2ItemHooks` surface: composition-supplied weapon/power wiring. The
/// required hooks must be supplied; the rest default to no-op/`None`.
pub trait Q2ItemHooks {
    fn weapon_picked(&self, player: u32, item: &str, first: bool);
    fn silencer(&self, player: u32, charges: i32);
    fn power_armor(&self, player: u32, kind: &str);
    fn picked_up(&self, player: u32, item: &str, usable: bool) {
        let _ = (player, item, usable);
    }
    fn ammo_pack(&self, player: u32, full: bool) {
        let _ = (player, full);
    }
    fn random_respawn(&self, actor: u32) -> Option<u32> {
        let _ = actor;
        None
    }
    fn weapon_respawn_seconds(&self) -> Option<f64> {
        None
    }
    fn edition(&self) -> Q2ItemEdition {
        Q2ItemEdition::Classic
    }
}

/// `Q2DropOptions`: dropped-pickup tuning. `player_death` selects the
/// death-drop spawnflag; yaw offset rotates the dropped item.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q2DropOptions {
    pub immediate_touch: bool,
    pub player_death: bool,
    pub yaw_offset: Option<f64>,
    pub expires_at: Option<f64>,
}

/// `Q2ItemsCheckpoint`: power-cube count plus per-pickup/per-power state.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ItemsCheckpoint {
    pub power_cube_count: i32,
    pub pickups: Vec<Q2PickupCheckpoint>,
    pub powers: Vec<(SavedActor, crate::q2_items::Q2PowerupsLive)>,
    pub power_armor_bindings: Vec<SavedActor>,
}

/// One captured pickup row (`Q2ItemsCheckpoint.pickups`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PickupCheckpoint {
    pub actor: SavedActor,
    pub classname: String,
    pub targets_used: bool,
    pub retained: bool,
    pub expires_at: Option<f64>,
}

/// `Q2ItemsCheckpoint` validity: power-cube count is never negative.
pub fn items_checkpoint_valid(cp: &Q2ItemsCheckpoint) -> bool {
    cp.power_cube_count >= 0
}

/// `createQ2ItemModule(hooks)`: constructs the `Q2ItemModule`. The hook
/// edition/foreign-item wiring is host-side; the module carries the live
/// powerup/pickup state.
pub fn create_q2_item_module(_hooks: &dyn Q2ItemHooks) -> Q2ItemModule {
    Q2ItemModule::new()
}

/// `Q2ItemModule` kind tag for foreign (composition-supplied) definitions.
pub const Q2_ITEM_FOREIGN_KIND: &str = "custom";
/// `Q2ItemModule` dropped-item spawnflag bits (`0x30000`).
pub const Q2_ITEM_DROPPED_FLAG: i32 = 0x30000;
/// `isDropped(entity)`: dropped items carry `0x30000`.
pub fn item_is_dropped(spawnflags: i32) -> bool {
    (spawnflags & Q2_ITEM_DROPPED_FLAG) != 0
}

// ---------------------------------------------------------------------------
// Monster hooks (`foundation/monsters/index.ts` `Q2MonsterHooks`)
// ---------------------------------------------------------------------------

/// Platform state (`MonsterContext.platformState` outcome).
pub type Q2PlatformState = PlatformState;

/// Monster mission record (authored mission tag; host decodes the string).
pub type Q2MonsterMission = String;

/// `Q2MonsterHooks`: optional mission/platform/drop/coop wiring.
/// All hooks default to no-op so the foundation runs standalone.
pub trait Q2MonsterHooks {
    fn drop_item(&self, actor: u32, classname: &str) {
        let _ = (actor, classname);
    }
    fn platform_state(&self, actor: u32) -> Option<Q2PlatformState> {
        let _ = actor;
        None
    }
    fn mission(&self, actor: u32) -> Option<Q2MonsterMission> {
        let _ = actor;
        None
    }
    fn coop_kill(&self, attacker: u32) {
        let _ = attacker;
    }
}

// ---------------------------------------------------------------------------
// LMCTF spawn selection (`multiplayer/lmctf/spawns.ts` full fallback chain)
// ---------------------------------------------------------------------------

/// `selectLmctfSpawn` outcome route (host resolves the entity at each step).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LmctfSpawnRoute {
    TeamSpawn,
    DeathmatchSpawn,
    FlagRed,
    FlagBlue,
    FallbackSpawn,
}

/// `lmctfTeamSpawn`: the farthest-range team spot wins, else the first spot.
pub fn lmctf_team_spawn(ranges: &[f64], count: usize) -> Option<usize> {
    team_spawn_index(farthest_index(ranges), count)
}

/// `selectLmctfSpawn` full fallback chain (pure routing; the host supplies
/// ranges and the admitted player):
/// 1. `spawnState == 0` tries the team spawn first.
/// 2. Otherwise deathmatch spots beat the team spawn when farther.
/// 3. Flag spots (`info_flag_red`, then `info_flag_blue`) come next.
/// 4. `selectQ2Spawn` is the final fallback.
pub fn select_lmctf_spawn(
    spawn_state: i32,
    team_spawn: Option<usize>,
    has_deathmatch: bool,
    deathmatch_range: f64,
    team_range: f64,
    has_flag_red: bool,
    has_flag_blue: bool,
) -> LmctfSpawnRoute {
    if spawn_state == 0 && team_spawn.is_some() {
        return LmctfSpawnRoute::TeamSpawn;
    }
    if has_deathmatch {
        return match team_spawn {
            None => LmctfSpawnRoute::DeathmatchSpawn,
            Some(_) => {
                if better_spot(deathmatch_range, team_range) {
                    LmctfSpawnRoute::DeathmatchSpawn
                } else {
                    LmctfSpawnRoute::TeamSpawn
                }
            }
        };
    }
    if has_flag_red {
        return LmctfSpawnRoute::FlagRed;
    }
    if has_flag_blue {
        return LmctfSpawnRoute::FlagBlue;
    }
    LmctfSpawnRoute::FallbackSpawn
}

/// `selectLmctfSpawn` spawn origin: spot origin plus `SPAWN_Z` (9).
pub fn select_lmctf_origin(origin: [f64; 3]) -> [f64; 3] {
    spawn_origin(origin)
}

/// `selectLmctfSpawn` spawn z offset (`9`).
pub const LMCTF_SPAWN_Z: f64 = SPAWN_Z;

// ---------------------------------------------------------------------------
// Weapon type shapes (`foundation/weapons/types.ts`)
// ---------------------------------------------------------------------------

/// Canonical base-weapon reference (`Q2BaseWeaponDefinition` over
/// `q2_weapon_definitions::Q2WeaponDefinition`).
pub type Q2BaseWeaponDefinition = crate::q2_weapon_definitions::Q2WeaponDefinition;

/// `Q2BaseWeaponName` union: the eleven base weapon names.
pub const Q2_BASE_WEAPON_NAMES: [&str; 11] = [
    "blaster",
    "shotgun",
    "supershotgun",
    "machinegun",
    "chaingun",
    "grenades",
    "grenadelauncher",
    "rocketlauncher",
    "hyperblaster",
    "railgun",
    "bfg",
];

/// `Q2BaseWeaponName` membership.
pub fn is_base_weapon_name(name: &str) -> bool {
    Q2_BASE_WEAPON_NAMES.contains(&name)
}

/// `Q2BaseWeaponDefinition` lookup by base name.
pub fn base_weapon_definition(name: &str) -> Option<&'static Q2BaseWeaponDefinition> {
    if is_base_weapon_name(name) {
        crate::q2_weapon_definitions::q2_weapon_definition(name)
    } else {
        None
    }
}

/// `Q2WeaponOwner`: actor plus view height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2WeaponOwner {
    pub actor: u32,
    pub view_height: f64,
}

/// `Q2WeaponPhase`: `activating` / `ready` / `firing` / `dropping`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2WeaponPhase {
    Activating,
    Ready,
    Firing,
    Dropping,
}

impl Q2WeaponPhase {
    /// Source phase spelling.
    pub fn as_str(&self) -> &'static str {
        match self {
            Q2WeaponPhase::Activating => "activating",
            Q2WeaponPhase::Ready => "ready",
            Q2WeaponPhase::Firing => "firing",
            Q2WeaponPhase::Dropping => "dropping",
        }
    }
}

/// `Q2WeaponEvent`: session events emitted by the weapon state.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2WeaponEvent {
    Muzzleflash {
        actor: u32,
        flash: i32,
        silenced: bool,
    },
    Beam {
        effect: &'static str,
        actor: Option<u32>,
        start: [f64; 3],
        end: [f64; 3],
        duration: f64,
    },
    ViewWeapon {
        actor: u32,
        weapon: Option<String>,
        model: String,
        player_model: i32,
        frame: i32,
        skin: i32,
        rate: i32,
        kick_origin: [f64; 3],
        kick_angles: [f64; 3],
    },
    PlayerAnimation {
        actor: u32,
        priority: &'static str,
        first: i32,
        last: i32,
        reset_time: bool,
    },
    InvisibilityReveal {
        actor: u32,
        until: f64,
    },
}

/// `Q2WeaponEvent` muzzleflash kind tag.
pub const Q2_WEAPON_EVENT_MUZZLEFLASH: &str = "muzzleflash";
/// `Q2WeaponEvent` beam effect spellings.
pub const Q2_WEAPON_BEAM_EFFECTS: [&str; 8] = [
    "rail",
    "rail-water",
    "bfg-laser",
    "bfg-zap",
    "bubble-trail",
    "bfg-lightning",
    "heatbeam",
    "monster-heatbeam",
];

/// `Q2WeaponEvent` beam effect membership.
pub fn is_weapon_beam_effect(effect: &str) -> bool {
    Q2_WEAPON_BEAM_EFFECTS.contains(&effect)
}

// ---------------------------------------------------------------------------
// Player hooks + context (`base/player/types.ts`)
// ---------------------------------------------------------------------------

/// `Q2PlayerMovementChange` spawn/teleport/freeze/noclip routing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2PlayerMovementChangeKind {
    Spawn,
    Teleport,
    Freeze,
    Noclip,
}

/// `Q2PlayerMovement` (`base/player/types.ts`): view/command angles, water,
/// grounded/ducked and command buttons.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PlayerMovement {
    pub view_angles: [f64; 3],
    pub command_angles: [f64; 3],
    pub water_level: i32,
    pub water_type: i32,
    pub grounded: bool,
    pub ducked: bool,
    pub buttons: i32,
    pub up_move: f64,
    pub standing_bounds: ([f64; 3], [f64; 3]),
    pub animate_q2: bool,
}

/// `Q2PlayerMovementChange` payload (spawn/teleport carry origin/velocity/
/// angles, freeze carries origin/angles, noclip carries `enabled`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PlayerMovementChange {
    pub kind: Q2PlayerMovementChangeKind,
    pub origin: [f64; 3],
    pub velocity: [f64; 3],
    pub angles: [f64; 3],
    pub command_angles: [f64; 3],
    pub hold_milliseconds: f64,
    pub spectator: bool,
    pub enabled: bool,
}

/// `Q2PlayerMovementChange` kind spelling.
pub fn movement_change_kind(change: &str) -> Option<Q2PlayerMovementChangeKind> {
    match change {
        "spawn" => Some(Q2PlayerMovementChangeKind::Spawn),
        "teleport" => Some(Q2PlayerMovementChangeKind::Teleport),
        "freeze" => Some(Q2PlayerMovementChangeKind::Freeze),
        "noclip" => Some(Q2PlayerMovementChangeKind::Noclip),
        _ => None,
    }
}

/// `Q2PlayerHooks`: session/player wiring. Required movement/emit/noise/
/// weapon-input/banned hooks must be supplied; the rest default.
pub trait Q2PlayerHooks {
    fn movement(&self, actor: u32) -> Q2PlayerMovement;
    fn set_movement(&self, actor: u32, change: Q2PlayerMovementChange);
    fn emit(&self, actor: u32, kind: &str, text: &str);
    fn noise(&self, actor: u32, origin: [f64; 3]);
    fn weapon_input(&self, actor: u32) -> Q2WeaponInputShape;
    fn banned(&self, address: &str) -> bool;
    fn quad_fire_drop_until(&self, actor: u32) -> Option<f64> {
        let _ = actor;
        None
    }
    fn grant_selected_arsenal(&self, actor: u32, category: &str) -> bool {
        let _ = (actor, category);
        false
    }
    fn give_selected_item(&self, actor: u32, args: &[&str]) -> bool {
        let _ = (actor, args);
        false
    }
    fn weapon_state(&self, actor: u32) -> Option<Q2CharacterWeaponShape> {
        let _ = actor;
        None
    }
    fn select_empty(&self) -> bool {
        false
    }
    fn player_spawned(&self, actor: u32) {
        let _ = actor;
    }
    fn persistent_inventory_initialized(&self, actor: u32) {
        let _ = actor;
    }
    fn select_spawn(&self, actor: u32) -> Option<([f64; 3], [f64; 3])> {
        let _ = actor;
        None
    }
    fn death(&self, actor: u32) {
        let _ = actor;
    }
    fn drop_inventory(&self, actor: u32) {
        let _ = actor;
    }
    fn before_death_inventory(&self, actor: u32) {
        let _ = actor;
    }
    fn disconnect(&self, actor: u32) {
        let _ = actor;
    }
    fn command(&self, actor: u32, name: &str, args: &[&str]) -> bool {
        let _ = (actor, name, args);
        false
    }
}

/// `Q2WeaponInput` surface (attack/buttons/angles/gravity flags).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2WeaponInputShape {
    pub attack: bool,
    pub latched_attack: bool,
    pub holster: bool,
    pub angles: [f64; 3],
    pub ducked: bool,
    pub spectator: bool,
    pub notarget: bool,
    pub hand: String,
    pub animate_player: bool,
    pub quad_until: f64,
    pub double_until: f64,
    pub quad_fire_until: f64,
    pub haste: bool,
    pub no_stack_double: bool,
    pub instant_switch: bool,
    pub quick_switch: bool,
    pub infinite_ammo: bool,
    pub players_collide: bool,
    pub gravity: f64,
    pub weapon_thunk: bool,
}

impl Default for Q2WeaponInputShape {
    fn default() -> Self {
        Self {
            attack: false,
            latched_attack: false,
            holster: false,
            angles: [0.0, 0.0, 0.0],
            ducked: false,
            spectator: false,
            notarget: false,
            hand: "right".to_string(),
            animate_player: true,
            quad_until: 0.0,
            double_until: 0.0,
            quad_fire_until: 0.0,
            haste: false,
            no_stack_double: false,
            instant_switch: false,
            quick_switch: false,
            infinite_ammo: false,
            players_collide: true,
            gravity: 800.0,
            weapon_thunk: false,
        }
    }
}

/// `Q2CharacterWeapon` (`base/player/types.ts`): view-model kick state.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2CharacterWeaponShape {
    pub q2_name: Option<String>,
    pub ammo: Option<String>,
    pub kick_angles: [f64; 3],
    pub kick_origin: [f64; 3],
    pub loop_sound: String,
}

/// `Q2PlayerContext`: entity actor plus shared rules/state views.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PlayerContext {
    pub actor: u32,
    pub slot: i32,
    pub entered_at: f64,
    pub spectator: bool,
    pub dead: bool,
    pub selected_item: Option<String>,
    pub flood_lock_until: f64,
}

/// `Q2PlayerContext` construction from the shared player state.
pub fn player_context(state: &crate::q2_player_rules::Q2PlayerState) -> Q2PlayerContext {
    Q2PlayerContext {
        actor: 0,
        slot: state.slot,
        entered_at: state.entered_at,
        spectator: state.spectator,
        dead: state.dead,
        selected_item: state.selected_item.clone(),
        flood_lock_until: state.flood_lock_until,
    }
}

/// `Q2PlayerCtfTeam` playing team tag (`ctf/types.ts` team 0/1/2).
pub type Q2CtfTeam = i32;
/// `LmctfTeam` is the same team tag (`lmctf/types.ts`).
pub type LmctfTeam = Q2CtfTeam;

/// `LmctfTeam` validity (unjoined/red/blue).
pub fn lmctf_team_valid(team: i32) -> bool {
    (0..=2).contains(&team)
}

/// `LmctfPlayingTeam` (teamed only: red/blue).
pub type LmctfPlayingTeam = i32;

/// `LmctfPlayingTeam` validity.
pub fn lmctf_playing_team_valid(team: i32) -> bool {
    team == 1 || team == 2
}

// ---------------------------------------------------------------------------
// LMCTF rune + flags checkpoint + CTF match actions
// (`lmctf/types.ts`, `lmctf/flags.ts`, `ctf/match.ts`)
// ---------------------------------------------------------------------------

/// `LmctfRune`: damage / resist / haste / regen / vampire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LmctfRuneKind {
    Damage,
    Resist,
    Haste,
    Regen,
    Vampire,
}

/// `LmctfRune` spelling.
pub fn lmctf_rune_kind(kind: LmctfRuneKind) -> &'static str {
    match kind {
        LmctfRuneKind::Damage => "damage",
        LmctfRuneKind::Resist => "resist",
        LmctfRuneKind::Haste => "haste",
        LmctfRuneKind::Regen => "regen",
        LmctfRuneKind::Vampire => "vampire",
    }
}

/// `LmctfRuneDefinition` (`lmctf/types.ts`): full rune row including the
/// item id (the `LMCTF_RUNES` tuple in `q2_lmctf_types` omits it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LmctfRuneDefinition {
    pub kind: LmctfRuneKind,
    pub bit: i32,
    pub classname: &'static str,
    pub item: &'static str,
    pub model: &'static str,
    pub icon: &'static str,
    pub name: &'static str,
}

/// `LMCTF_RUNES` full definitions (source order).
pub const LMCTF_RUNE_DEFINITIONS: [LmctfRuneDefinition; 5] = [
    LmctfRuneDefinition {
        kind: LmctfRuneKind::Damage,
        bit: 1,
        classname: "damage_rune",
        item: "q2:damage_rune",
        model: "models/ctf/damage/tris.md2",
        icon: "a_strength",
        name: "Damage Artifact",
    },
    LmctfRuneDefinition {
        kind: LmctfRuneKind::Haste,
        bit: 4,
        classname: "haste_rune",
        item: "q2:haste_rune",
        model: "models/ctf/haste/tris.md2",
        icon: "a_haste",
        name: "Haste Artifact",
    },
    LmctfRuneDefinition {
        kind: LmctfRuneKind::Resist,
        bit: 2,
        classname: "resist_rune",
        item: "q2:resist_rune",
        model: "models/ctf/resist/tris.md2",
        icon: "a_resist",
        name: "Resist Artifact",
    },
    LmctfRuneDefinition {
        kind: LmctfRuneKind::Regen,
        bit: 8,
        classname: "regen_rune",
        item: "q2:regen_rune",
        model: "models/ctf/regen/tris.md2",
        icon: "a_regen",
        name: "Regen Artifact",
    },
    LmctfRuneDefinition {
        kind: LmctfRuneKind::Vampire,
        bit: 16,
        classname: "vampire_rune",
        item: "q2:vampire_rune",
        model: "models/ctf/resist/tris.md2",
        icon: "k_redkey",
        name: "Vampire Artifact",
    },
];

/// `RuneDefinition` lookup by classname.
pub fn rune_definition(classname: &str) -> Option<&'static LmctfRuneDefinition> {
    LMCTF_RUNE_DEFINITIONS
        .iter()
        .find(|def| def.classname == classname)
}

/// `RuneDefinition` lookup by kind.
pub fn rune_definition_by_kind(kind: LmctfRuneKind) -> &'static LmctfRuneDefinition {
    LMCTF_RUNE_DEFINITIONS
        .iter()
        .find(|def| def.kind == kind)
        .expect("rune table covers all kinds")
}

/// `LmctfFlagsCheckpoint` (`lmctf/flags.ts`): flag owners plus the
/// `lastTakenSound` throttle stamp.
#[derive(Clone, Debug, PartialEq)]
pub struct LmctfFlagsCheckpoint {
    pub flags: Vec<(LmctfPlayingTeam, SavedActor)>,
    pub last_taken_sound: f64,
}

/// `LmctfFlagsCheckpoint` validity: at most two flags, teams 1/2.
pub fn lmctf_flags_checkpoint_valid(cp: &LmctfFlagsCheckpoint) -> bool {
    cp.flags.len() <= 2
        && cp
            .flags
            .iter()
            .all(|(team, _)| lmctf_playing_team_valid(*team))
}

/// `LmctfFlags.capture` shape: flag entries plus the throttle stamp.
pub fn lmctf_flags_capture(
    flags: Vec<(LmctfPlayingTeam, SavedActor)>,
    last_taken_sound: f64,
) -> LmctfFlagsCheckpoint {
    LmctfFlagsCheckpoint {
        flags,
        last_taken_sound,
    }
}

/// `Q2CtfMatchActions` (`ctf/match.ts`): match-lifecycle player wiring.
/// `reset_players` / `reset_grapple` are fire-and-forget; `join` reports
/// whether the player joined `team` (ghost rejoin passes `ghost = true`).
pub trait Q2CtfMatchActions {
    fn reset_players(&self);
    fn reset_grapple(&self, actor: u32);
    fn join(&self, actor: u32, team: LmctfPlayingTeam, ghost: bool) -> bool;
}

/// `Q2CtfAdminSettings` (`ctf/match.ts`): admin menu values.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2CtfAdminSettings {
    pub match_minutes: f64,
    pub setup_minutes: f64,
    pub start_seconds: f64,
    pub weapons_stay: bool,
    pub instant_items: bool,
    pub quad_drop: bool,
    pub instant_weapons: bool,
    pub match_lock: bool,
}

/// `Q2CtfAdminSettings` duration validity (finite and positive).
pub fn ctf_admin_settings_valid(settings: &Q2CtfAdminSettings) -> bool {
    settings.match_minutes.is_finite()
        && settings.match_minutes > 0.0
        && settings.setup_minutes.is_finite()
        && settings.setup_minutes > 0.0
        && settings.start_seconds.is_finite()
        && settings.start_seconds > 0.0
}

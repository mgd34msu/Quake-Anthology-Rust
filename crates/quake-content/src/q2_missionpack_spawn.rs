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

use crate::q2_monster_ai::monster_solid_mask;
use crate::q2_monster_director::{GroundTrace, Q2MonsterHost};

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
        return if trace.start_solid || trace.all_solid { None } else { Some(trace.end) };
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
    let min = [trace.end[0] + bounds.0[0], trace.end[1] + bounds.0[1], trace.end[2] + bounds.0[2]];
    let max = [trace.end[0] + bounds.1[0], trace.end[1] + bounds.1[1], trace.end[2] + bounds.1[2]];
    let corners = [[min[0], min[1]], [min[0], max[1]], [max[0], min[1]], [max[0], max[1]]];
    let corner_z = if gravity > 0.0 { max[2] + GROUND_CORNER } else { min[2] - GROUND_CORNER };
    if corners.iter().all(|corner| host.point_contents([corner[0], corner[1], corner_z]) == 1) {
        return true;
    }
    let mut start = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5, min[2]];
    stop = [start[0], start[1], stop[2]];
    let trace = host.trace_ground(start, stop, 0, mask);
    if trace.fraction == 1.0 {
        return false;
    }
    let mid = trace.end[2] + if gravity < 0.0 { bounds.0[2] } else { -bounds.1[2] };
    start = [start[0], start[1], if gravity < 0.0 { min[2] } else { max[2] }];
    stop = [stop[0], stop[1], start[2] + if gravity < 0.0 { -GROUND_PROBE } else { GROUND_PROBE }];
    for corner in corners {
        let trace = host.trace_ground(
            [corner[0], corner[1], start[2]],
            [corner[0], corner[1], stop[2]],
            0,
            mask,
        );
        if trace.fraction == 1.0
            || (if gravity > 0.0 { trace.end[2] - mid } else { mid - trace.end[2] }) > GROUND_TOLERANCE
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
    Remove { angles: [f64; 3] },
    Continue { angles: [f64; 3], frame: i32, delay: f64 },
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
    RogueSpawnGrowThinkStep::Continue { angles, frame, delay }
}

#[cfg(test)]
mod spawn_tests {
    use super::*;

    #[test]
    fn ground_and_gibs() {
        assert_eq!(GROUND_MASK, 56);
        assert_eq!(GROUND_PROBE, 36.0);
        assert_eq!(GROUND_TOLERANCE, 18.0);
        assert_eq!(GROUND_CORNER, 1.0);
        assert_eq!(widow_gib_lifetime(true, true, 0.5), 27.5);
        assert_eq!(widow_gib_lifetime(true, false, 0.5), 10.0);
        assert_eq!(widow_gib_lifetime(false, true, 0.5), 67.5);
        assert_eq!(widow_gib_lifetime(false, false, 0.5), 30.0);
        assert_eq!(SIZED_SPIN, [400.0, 400.0, 200.0]);
        assert_eq!(UNSIZED_SPIN, 600.0);
        assert_eq!(SIZED_GRAVITY, 0.25);
        assert_eq!(SIZED_Z_BASE, 350.0);
        assert_eq!(SIZED_Z_SPREAD, 100.0);
        assert_eq!(widow_gib_size(true), 10.0);
        assert_eq!(widow_gib_size(false), 5.0);
        assert_eq!(GIB_NUDGE, -1.0);
        assert_eq!(WIDOW_EFFECT, "q2:explosion1");
    }
}

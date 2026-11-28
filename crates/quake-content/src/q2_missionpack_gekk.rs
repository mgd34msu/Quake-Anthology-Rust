// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack gekk kernels. Pure core of
//! `src/content/q2/missionpacks/monsters/gekk.ts` (`createGekkDefinition`,
//! `fireGekkLoogie`, swim/attack/loogie fire, acid gibs). AI wiring,
//! trace, and weapons stay host-bound; the think/attack/frame-action
//! integration lives in `q2_missionpack_live_ai` over these kernels.

use crate::q2_foundation::Q2MonsterDefinition;

/// Gekk species stats.
pub const GEKK_HEALTH: f64 = 125.0;
pub const GEKK_GIB: f64 = -30.0;
pub const GEKK_MASS: f64 = 300.0;
pub const GEKK_SCALE: f64 = 1.0;
pub const GEKK_MODEL: &str = "models/monsters/gekk/tris.md2";
pub const GEKK_CLASSNAME: &str = "monster_gekk";
pub const GEKK_KIND: &str = "gekk";
pub const GEKK_INITIAL_MOVE: &str = "gekk_move_stand";
/// Gekk swim flags.
pub const FL_SWIM: i32 = 2;
/// Gekk attack ranges: near 440, mid 940.
pub const RANGE_NEAR: f64 = 440.0;
pub const RANGE_MID: f64 = 940.0;
/// Gekk acid impulse: xz 100, z 200 + 100r, scaled 0.7 below 50 damage else 1.2.
pub fn acid_scale(damage: f64) -> f64 {
    if damage < 50.0 {
        0.7
    } else {
        1.2
    }
}
/// Gekk loot velocity scale: head 0.5, else 3.
pub fn loot_scale(head: bool) -> f64 {
    if head {
        0.5
    } else {
        3.0
    }
}
/// Gekk swim exit roll (0.7) and idle-regen roll (0.75).
pub const SWIM_EXIT: f64 = 0.7;
pub const IDLE_REGEN: f64 = 0.75;
/// Gekk regen tick: +10 + 10r, capped at max health.
pub fn regen(health: f64, max: f64, random: f64) -> f64 {
    (health + 10.0 + 10.0 * random).min(max)
}
/// Gekk dodge: disabled via `#if 0` in Q2 Rerelease (`m_xatrix_gekk.cpp:1401-1481`).
pub const DODGE_CHANCE: f64 = 0.0;
/// Gekk death pick: >0.66 death1, >0.33 death3, else death4.
pub fn death_move(random: f64) -> &'static str {
    if random > 0.66 {
        "gekk_move_death1"
    } else if random > 0.33 {
        "gekk_move_death3"
    } else {
        "gekk_move_death4"
    }
}
/// Gekk swim depth probe leg (18 rerelease, 24 classic).
pub fn swim_probe(rerelease: bool) -> f64 {
    if rerelease {
        18.0
    } else {
        24.0
    }
}
/// Gekk jump heights.
pub const JUMP_DOWN: f64 = 256.0;
pub const JUMP_UP: f64 = 68.0;

// ---------------------------------------------------------------------------
// `createGekkDefinition` row (TS `createGekkDefinition`). The hooks
// (swim/attack/pain/die) execute via `q2_missionpack_live_ai`; the moves
// live in `q2_missionpack_frames` (xatrix-gekk) plus the jump specs below.
// ---------------------------------------------------------------------------

/// Gekk definition bounds (`m_xatrix_gekk.cpp:1613-1614`: `{-18,-18,-24}..{18,18,24}`).
pub const GEKK_BOUNDS_MIN: [f64; 3] = [-18.0, -18.0, -24.0];
/// Gekk definition bounds (`m_xatrix_gekk.cpp:1613-1614`: `{-18,-18,-24}..{18,18,24}`).
pub const GEKK_BOUNDS_MAX: [f64; 3] = [18.0, 18.0, 24.0];

/// Assemble the `createGekkDefinition` row (health 125, gib -30, mass 300,
/// scale 1, ±24 bounds, `gekk_move_stand`). Mirrors `soldierh_definition`
/// in `q2_missionpack_soldier`. `has_melee`/`has_ranged` cover the claw
/// swings and the loogie spit; `skin`/`count` seed 0 as in the siblings.
pub fn gekk_definition() -> Q2MonsterDefinition {
    Q2MonsterDefinition {
        classname: GEKK_CLASSNAME,
        kind: GEKK_KIND,
        model: GEKK_MODEL,
        health: GEKK_HEALTH,
        gib_health: GEKK_GIB,
        mass: GEKK_MASS,
        bounds_min: GEKK_BOUNDS_MIN,
        bounds_max: GEKK_BOUNDS_MAX,
        scale: GEKK_SCALE,
        initial_move: GEKK_INITIAL_MOVE,
        has_melee: true,
        has_ranged: true,
        blind_fire: false,
        skin: 0,
        count: 0,
        expansion: Some("missionpack"),
    }
}

/// `lerpFrame: -1` on every rerelease jump frame (`rereleaseJumpFrames`).
pub const JUMP_LERP: i32 = -1;

/// `blocked` jump cooldown stamp (`blockedCheckJump` `startJump` sets
/// `state.jumpTime = now + 3` in rerelease).
pub const JUMP_STAMP: f64 = 3.0;

/// One frame of a rerelease jump move (`rereleaseJumpFrames`): AI takes
/// `ai: "move"` on every frame (distances below), `lerpFrame: -1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GekkJumpFrame {
    /// Frame AI (always `"move"`).
    pub ai: &'static str,
    /// Frame AI distance (2 leading, then 0).
    pub distance: f64,
    /// Frame callback, if any.
    pub action: Option<&'static str>,
    /// Lerp frame (always -1, [`JUMP_LERP`]).
    pub lerp: i32,
}

/// One rerelease jump move (`rereleaseJumpMoves`, TS `createGekkDefinition`
/// `moves: [...gekkMoves, ...rereleaseJumpMoves]`). Neither move exists in
/// the generated xatrix-gekk tables, so the specs live here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GekkJumpMoveSpec {
    pub name: &'static str,
    pub first: i32,
    pub last: i32,
    pub end: &'static str,
    pub sidestep_scale: f64,
    pub frames: [GekkJumpFrame; 8],
}

/// `gekk_move_jump` (frames 74-81, end `gekk_run`): `gekk_jump_down` on
/// frame 0 (distance 0), `gekk_jump_wait_land` on frame 6.
pub const GEKK_JUMP_MOVE: GekkJumpMoveSpec = GekkJumpMoveSpec {
    name: "gekk_move_jump",
    first: 74,
    last: 81,
    end: "gekk_run",
    sidestep_scale: 0.0,
    frames: [
        GekkJumpFrame {
            ai: "move",
            distance: 0.0,
            action: Some("gekk_jump_down"),
            lerp: JUMP_LERP,
        },
        GekkJumpFrame {
            ai: "move",
            distance: 0.0,
            action: None,
            lerp: JUMP_LERP,
        },
        GekkJumpFrame {
            ai: "move",
            distance: 0.0,
            action: None,
            lerp: JUMP_LERP,
        },
        GekkJumpFrame {
            ai: "move",
            distance: 0.0,
            action: None,
            lerp: JUMP_LERP,
        },
        GekkJumpFrame {
            ai: "move",
            distance: 0.0,
            action: None,
            lerp: JUMP_LERP,
        },
        GekkJumpFrame {
            ai: "move",
            distance: 0.0,
            action: None,
            lerp: JUMP_LERP,
        },
        GekkJumpFrame {
            ai: "move",
            distance: 0.0,
            action: Some("gekk_jump_wait_land"),
            lerp: JUMP_LERP,
        },
        GekkJumpFrame {
            ai: "move",
            distance: 0.0,
            action: None,
            lerp: JUMP_LERP,
        },
    ],
};

/// `gekk_move_jump2` (frames 74-81, end `gekk_run`): `gekk_jump_up` on
/// frame 0 (distance -8), `gekk_jump_wait_land` on frame 6.
pub const GEKK_JUMP_MOVE2: GekkJumpMoveSpec = GekkJumpMoveSpec {
    name: "gekk_move_jump2",
    first: 74,
    last: 81,
    end: "gekk_run",
    sidestep_scale: 0.0,
    frames: [
        GekkJumpFrame {
            ai: "move",
            distance: -8.0,
            action: Some("gekk_jump_up"),
            lerp: JUMP_LERP,
        },
        GekkJumpFrame {
            ai: "move",
            distance: -8.0,
            action: None,
            lerp: JUMP_LERP,
        },
        GekkJumpFrame {
            ai: "move",
            distance: 0.0,
            action: None,
            lerp: JUMP_LERP,
        },
        GekkJumpFrame {
            ai: "move",
            distance: 0.0,
            action: None,
            lerp: JUMP_LERP,
        },
        GekkJumpFrame {
            ai: "move",
            distance: 0.0,
            action: None,
            lerp: JUMP_LERP,
        },
        GekkJumpFrame {
            ai: "move",
            distance: 0.0,
            action: None,
            lerp: JUMP_LERP,
        },
        GekkJumpFrame {
            ai: "move",
            distance: 0.0,
            action: Some("gekk_jump_wait_land"),
            lerp: JUMP_LERP,
        },
        GekkJumpFrame {
            ai: "move",
            distance: 0.0,
            action: None,
            lerp: JUMP_LERP,
        },
    ],
};

/// `rereleaseJumpMoves` in TS order (`jump` then `jump2`).
pub const GEKK_JUMP_MOVES: [GekkJumpMoveSpec; 2] = [GEKK_JUMP_MOVE, GEKK_JUMP_MOVE2];

/// Absolute gekk frames the TS named through `gekkFrame` (the table
/// indices the callbacks select).
pub const GEKK_FRAME_IDLE_01: i32 = 203;
/// Leap landing stop (`jumpTouch` ground / `check_landing` in time).
pub const GEKK_FRAME_LEAPATK_11: i32 = 81;
/// Leap landing hold (`check_landing` still airborne past `attackFinished`).
pub const GEKK_FRAME_LEAPATK_12: i32 = 82;
/// Claw refire bands (`gekk_check_refire`).
pub const GEKK_FRAME_CLAWATK3_09: i32 = 53;
/// Claw refire bands (`gekk_check_refire`).
pub const GEKK_FRAME_CLAWATK5_09: i32 = 70;
/// Rerelease water-exit restarts `gekk_move_leapatk` at takeoff frame 75.
pub const GEKK_FRAME_LEAPATK_TAKEOFF: i32 = 75;

// ---------------------------------------------------------------------------
// `fireGekkLoogie` + `loogieTouch` (`loogie` callback).
// ---------------------------------------------------------------------------

/// Loogie projectile model (`fireGekkLoogie`).
pub const LOOGIE_MODEL: &str = "models/objects/loogy/tris.md2";
/// Loogie shot (`loogie` callback: `fireGekkLoogie(..., 5, 550)`).
pub const LOOGIE_DAMAGE: f64 = 5.0;
/// Loogie shot (`loogie` callback: `fireGekkLoogie(..., 5, 550)`).
pub const LOOGIE_SPEED: f64 = 550.0;
/// Loogie free schedule (`game.schedule(projectile, 2, ...)`).
pub const LOOGIE_LIFETIME: f64 = 2.0;
/// Loogie render effect (`projectile.effects |= 8`).
pub const LOOGIE_EFFECTS: i32 = 8;
/// Loogie spawn offset (`loogie` callback `projectFlash`).
pub const LOOGIE_SPAWN: [f64; 3] = [-18.0, -0.8, 24.0];
/// Loogie spawn lift (`loogie` callback adds `up * 2`).
pub const LOOGIE_SPAWN_UP: f64 = 2.0;
/// Loogie touch kick (`loogieTouch` damage call, argument 1).
pub const LOOGIE_TOUCH_KICK: f64 = 1.0;
/// Loogie touch weapon (`loogieTouch` damage call, argument 38).
pub const LOOGIE_TOUCH_MOD: i32 = 38;
/// Loogie touch flags (`loogieTouch` damage call, argument 4).
pub const LOOGIE_TOUCH_FLAGS: i32 = 4;
/// Spike-trace backoff (`fireGekkLoogie` moves the projectile back 10).
pub const LOOGIE_SPIKE_BACKOFF: f64 = 10.0;
/// Projectile clip mask (`MASK_SHOT = 1 | 2 | 8 | 16 | 0x2000000`).
pub const MASK_SHOT: i32 = 1 | 2 | 8 | 16 | 0x2000000;

/// Loogie projectile plan (`fireGekkLoogie` body; the host spawns the
/// entity). `owner` is the gekk actor, `solid` the box, `motion` the
/// fly-missile state — host-bound seams carried as documented shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoogieFire {
    /// Projectile model (`models/objects/loogy/tris.md2`).
    pub model: &'static str,
    /// Effects bits (`effects |= 8`).
    pub effects: i32,
    /// Clip mask (`MASK_SHOT`).
    pub clip_mask: i32,
    /// Projectile damage (`damage` argument).
    pub damage: f64,
    /// Velocity (`normalize(direction) * speed`).
    pub velocity: [f64; 3],
    /// Free schedule in seconds (`schedule(projectile, 2, ...)`).
    pub lifetime: f64,
    /// Render flags (`RF_FULLBRIGHT = 128` per `m_xatrix_gekk.cpp:703`).
    pub render_flags: i32,
}

/// Rerelease loogie render flag (`RF_FULLBRIGHT = 128`).
pub const LOOGIE_RENDER_FLAGS: i32 = 128;
/// Rerelease loogie impact sound (`gek/loogie_hit.wav`).
pub const LOOGIE_HIT_SOUND: &str = "gek/loogie_hit.wav";

/// `fireGekkLoogie` projectile plan: aim normalizes `direction`, the
/// velocity is `aim * speed`. A zero direction stays zero (the trace
/// that feeds it guarantees non-zero aim).
pub fn loogie_fire(direction: [f64; 3], damage: f64, speed: f64) -> LoogieFire {
    let len =
        (direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2])
            .sqrt();
    let aim = if len > 0.0 {
        [direction[0] / len, direction[1] / len, direction[2] / len]
    } else {
        direction
    };
    LoogieFire {
        model: LOOGIE_MODEL,
        effects: LOOGIE_EFFECTS,
        clip_mask: MASK_SHOT,
        damage,
        velocity: [aim[0] * speed, aim[1] * speed, aim[2] * speed],
        lifetime: LOOGIE_LIFETIME,
        render_flags: LOOGIE_RENDER_FLAGS,
    }
}

/// Spike-trace precheck (`fireGekkLoogie` traces from the gekk origin to
/// the start point): a blocked trace backs the projectile off 10 units
/// along its aim, and a ground-actor hit fires `loogieTouch` at once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoogieSpike {
    /// Move the projectile to `start - aim * 10`.
    pub back_off: bool,
    /// `loogieTouch` against the ground actor immediately.
    pub touch: bool,
}

/// `fireGekkLoogie` spike rule: `trace.fraction < 1` backs off; a ground
/// actor then touches at once.
pub fn loogie_spike(fraction: f64, hit_ground_actor: bool) -> LoogieSpike {
    let back_off = fraction < 1.0;
    LoogieSpike {
        back_off,
        touch: back_off && hit_ground_actor,
    }
}

/// `loogieTouch` outcome: the projectile always dies except against its
/// owner, and damages only solid-surface-proof victims that can take
/// damage (surface flag 4 passes through).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoogieTouch {
    /// Remove the projectile.
    pub remove: bool,
    /// Deal `(damage, kick 1, mod 38, flags 4)` first.
    pub damage: bool,
    /// Impact sound (`gek/loogie_hit.wav` per `m_xatrix_gekk.cpp:682`).
    pub sound: Option<&'static str>,
}

/// `loogieTouch` rule over `(other, surface)`.
pub fn loogie_touch(
    other_is_owner: bool,
    surface_flags: i32,
    can_take_damage: bool,
) -> LoogieTouch {
    if other_is_owner {
        return LoogieTouch {
            remove: false,
            damage: false,
            sound: None,
        };
    }
    let solid_surface = (surface_flags & 4) != 0;
    LoogieTouch {
        remove: true,
        damage: !solid_surface && can_take_damage,
        sound: if solid_surface {
            None
        } else {
            Some(LOOGIE_HIT_SOUND)
        },
    }
}

// ---------------------------------------------------------------------------
// Acid gibs (`die` -> `gibfest` -> `acidGib`, `isgibfest`).
// ---------------------------------------------------------------------------

/// Acid-gib touch damage (`acidGib` sets `gib.damage = 2`).
pub const GIB_DAMAGE: f64 = 2.0;
/// `gibfest` part order (pelvis, arm×2, torso, claw, leg×2, then head).
pub const GIB_PARTS: [&str; 7] = ["pelvis", "arm", "arm", "torso", "claw", "leg", "leg"];
/// `isgibfest` gate (`random() > 0.9` gibs mid-death-move).
pub const GIBFEST_CHANCE: f64 = 0.9;
/// Acid-gib impulse shape: xz `100 * crandom`, z `200 + 100 * random`.
pub const GIB_IMPULSE_XZ: f64 = 100.0;
/// Acid-gib impulse shape: xz `100 * crandom`, z `200 + 100 * random`.
pub const GIB_IMPULSE_Z: f64 = 200.0;
/// Acid-gib spin magnitude (`random() * 600` per axis).
pub const GIB_SPIN: f64 = 600.0;
/// `gibfest` sound (`misc/udeath.wav`, channel 2 in TS).
pub const GIBFEST_SOUND: &str = "misc/udeath.wav";
/// Acid-gib flags (`acidGib` sets `flags |= 2048`).
pub const GIB_FLAGS: i32 = 2048;
/// Acid-gib effect bit (`acidGib` always sets `0x200000`).
pub const GIB_FX: i32 = 0x200000;
/// Acid-gib head effect bit (`acidGib` head sets `8`).
pub const GIB_FX_HEAD: i32 = 8;
/// Acid-gib head effect clear (`acidGib` head clears `0x4000`).
pub const GIB_FX_CLEAR: i32 = 0x4000;
/// Acid-gib render bit (non-head gibs set `renderFlags |= 8`).
pub const GIB_RENDER: i32 = 8;
/// Acid-gib head server-flag clear (`acidGib` head clears bit 4).
pub const GIB_SERVER_CLEAR: i32 = 4;

/// Acid-gib flags stamp (`acidGib`: `flags |= 2048`).
pub fn gib_flags(existing: i32) -> i32 {
    existing | GIB_FLAGS
}

/// Acid-gib effects stamp (`acidGib`): head renders
/// `(existing | 0x200000 | 8) & ~0x4000`, non-head `existing | 0x200000`.
pub fn gib_effects(head: bool, existing: i32) -> i32 {
    if head {
        (existing | GIB_FX | GIB_FX_HEAD) & !GIB_FX_CLEAR
    } else {
        existing | GIB_FX
    }
}

/// Acid-gib render-flags stamp (`acidGib`): non-head gibs set bit 8,
/// the head leaves `renderFlags` alone.
pub fn gib_render_flags(head: bool, existing: i32) -> i32 {
    if head {
        existing
    } else {
        existing | GIB_RENDER
    }
}

/// Acid-gib server-flags stamp (`acidGib`): the head clears bit 4
/// (`serverFlags &= ~4`), other gibs leave `serverFlags` alone.
pub fn gib_server_flags(head: bool, existing: i32) -> i32 {
    if head {
        existing & !GIB_SERVER_CLEAR
    } else {
        existing
    }
}

/// Acid-gib model path (`acidGib` template).
pub fn gib_model(part: &str) -> String {
    format!("models/objects/gekkgib/{part}/tris.md2")
}

/// Acid-gib impulse (`acidGib`): `(100*crandom, 100*crandom, 200+100*random)`
/// scaled by [`acid_scale`] (0.7 below 50 damage, else 1.2).
pub fn gib_impulse(crandom_x: f64, crandom_y: f64, random_z: f64, damage: f64) -> [f64; 3] {
    let s = acid_scale(damage);
    [
        GIB_IMPULSE_XZ * crandom_x * s,
        GIB_IMPULSE_XZ * crandom_y * s,
        (GIB_IMPULSE_Z + GIB_IMPULSE_XZ * random_z) * s,
    ]
}

/// Acid-gib velocity (`acidGib`): body momentum plus the impulse scaled by
/// [`loot_scale`] (head 0.5, else 3), clamped to xz ±300, z [200, 500].
pub fn gib_velocity(impulse: [f64; 3], body: [f64; 3], head: bool) -> [f64; 3] {
    let s = loot_scale(head);
    let v = [
        body[0] + impulse[0] * s,
        body[1] + impulse[1] * s,
        body[2] + impulse[2] * s,
    ];
    [
        v[0].clamp(-300.0, 300.0),
        v[1].clamp(-300.0, 300.0),
        v[2].clamp(200.0, 500.0),
    ]
}

/// Acid-gib spin (`acidGib` `angularVelocity`): the head yaw-spins on
/// `crandom`, other gibs tumble on `random` about every axis.
pub fn gib_spin(head: bool, random: f64, crandom: f64) -> [f64; 3] {
    if head {
        [0.0, crandom * GIB_SPIN, 0.0]
    } else {
        [random * GIB_SPIN, random * GIB_SPIN, random * GIB_SPIN]
    }
}

/// Acid-gib free schedule (`acidGib`: `10 + random() * 10`).
pub fn gib_lifetime(random: f64) -> f64 {
    10.0 + random * 10.0
}

/// `die` gib gate: health at or below `GEKK_GIB` (-30) gibs instead of
/// playing a death move.
pub fn gib_due(health: f64) -> bool {
    health <= GEKK_GIB
}

/// `isgibfest` mid-death-move gate (`random() > 0.9`).
pub fn is_gibfest(random: f64) -> bool {
    random > GIBFEST_CHANCE
}

// ---------------------------------------------------------------------------
// Swim state machine (`enterWater` / `waterToLand` / `landToWater`).
// ---------------------------------------------------------------------------

/// Water yaw speed (`landToWater` sets `yawSpeed = 10`).
pub const SWIM_YAW: f64 = 10.0;
/// Water view height (`landToWater` sets `viewHeight = 10`).
pub const SWIM_VIEW: f64 = 10.0;
/// Land yaw speed (`waterToLand` sets `yawSpeed = 20`).
pub const LAND_YAW: f64 = 20.0;
/// Land view height (`waterToLand` sets `viewHeight = 25`).
pub const LAND_VIEW: f64 = 25.0;
/// Swim hull depth (`landToWater` bounds z min).
pub const SWIM_DEPTH: f64 = -24.0;
/// Swim hull height (`landToWater` bounds z max).
pub const SWIM_HEIGHT: f64 = 16.0;

/// Water<->land shape stamp (`enterWater` / `waterToLand` / `landToWater`
/// state writes as pure values; the executor sets `locomotion`,
/// `yaw_speed`, bounds and the move — the view height and `FL_SWIM`
/// flag ride the host, which has no director field for either).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwimTransition {
    /// `Locomotion::Swim` when true, `Locomotion::Walk` when false.
    pub swim: bool,
    /// `state.yawSpeed`.
    pub yaw_speed: f64,
    /// `entity.viewHeight` (host-bound).
    pub view_height: f64,
    /// Hull bounds after the switch.
    pub bounds_min: [f64; 3],
    /// Hull bounds after the switch.
    pub bounds_max: [f64; 3],
    /// `setMove` target.
    pub move_name: &'static str,
}

/// `landToWater`: swim locomotion at yaw 10 / view 10 over the swim hull
/// (half-extent 18 rerelease, 24 classic — [`swim_probe`]).
pub fn land_to_water(rerelease: bool) -> SwimTransition {
    let half = swim_probe(rerelease);
    SwimTransition {
        swim: true,
        yaw_speed: SWIM_YAW,
        view_height: SWIM_VIEW,
        bounds_min: [-half, -half, SWIM_DEPTH],
        bounds_max: [half, half, SWIM_HEIGHT],
        move_name: "gekk_move_swim_start",
    }
}

/// `waterToLand`: walk locomotion at yaw 20 / view 25 over the definition
/// hull, escaping to `gekk_move_leapatk2`.
pub fn water_to_land() -> SwimTransition {
    SwimTransition {
        swim: false,
        yaw_speed: LAND_YAW,
        view_height: LAND_VIEW,
        bounds_min: GEKK_BOUNDS_MIN,
        bounds_max: GEKK_BOUNDS_MAX,
        move_name: "gekk_move_leapatk2",
    }
}

/// `stand` hook (`createGekkDefinition` `stand`): classic stands
/// underwater when wet; rerelease enters the water first. Dry rerelease
/// holds `gekk_move_idle2` (no move change) instead of standing.
/// Returns `(move, enter_water)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StandChoice {
    /// `setMove` target (`None` = hold the current move).
    pub move_name: Option<&'static str>,
    /// Run `enterWater` (rerelease, wet only).
    pub enter_water: bool,
}

pub fn stand_choice(wet: bool, rerelease: bool, current_move: &str) -> StandChoice {
    if !rerelease {
        return StandChoice {
            move_name: Some(if wet {
                "gekk_move_standunderwater"
            } else {
                "gekk_move_stand"
            }),
            enter_water: false,
        };
    }
    if wet {
        return StandChoice {
            move_name: Some("gekk_move_standunderwater"),
            enter_water: true,
        };
    }
    StandChoice {
        move_name: if current_move == "gekk_move_idle2" {
            None
        } else {
            Some("gekk_move_stand")
        },
        enter_water: false,
    }
}

/// `idle` hook: swimming gekks swim, the rest idle.
pub fn idle_move(swims: bool) -> &'static str {
    if swims {
        "gekk_move_swim_start"
    } else {
        "gekk_move_idle"
    }
}

/// `afterSpawn` hook: raged (`spawnflags & 8`) gekks chant.
pub fn after_spawn_move(spawnflags: i32) -> Option<&'static str> {
    if (spawnflags & 8) != 0 {
        Some("gekk_move_chant")
    } else {
        None
    }
}

/// `gekk_swim` swim-loop exit: a dry enemy on a 30% roll escapes to
/// `gekk_move_leapatk2` ([`water_to_land`]); otherwise the swim starts
/// again.
pub fn swim_exit(enemy_wet: bool, random: f64) -> &'static str {
    if !enemy_wet && random > SWIM_EXIT {
        "gekk_move_leapatk2"
    } else {
        "gekk_move_swim_start"
    }
}

/// `gekk_check_underwater`: swimming gekks drop into the water
/// ([`land_to_water`]); the rest stay out.
pub fn underwater_check(swims: bool) -> Option<&'static str> {
    if swims {
        Some("gekk_move_swim_start")
    } else {
        None
    }
}

/// `gekk_swim_loop` swim stamp: keep swimming, loop the swim move.
/// Unlike [`land_to_water`] it touches neither bounds, yaw speed nor
/// view height — the executor only sets `FL_SWIM`/`Swim` and the move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwimLoop {
    /// Always swimming (`flags |= FL_SWIM`, `locomotion = swim`).
    pub swim: bool,
    /// `setMove` target (`gekk_move_swim_loop`).
    pub move_name: &'static str,
}

/// `gekk_swim_loop` callback (end of `gekk_move_swim_loop` /
/// `gekk_move_swim_start`): enter the swim locomotion and loop.
pub fn swim_loop() -> SwimLoop {
    SwimLoop {
        swim: true,
        move_name: "gekk_move_swim_loop",
    }
}

/// `ai_stand2` (rage chant idle): the frame AI lane plus the idle timer
/// stamp. No rage runs `runAi("stand")`; raged gekks run `runAi("move")`
/// and, once past `idleTime`, idle (then `now + 15 + 15r`) or seed the
/// timer (`now + 15r`) when spawning without the `& 1` gate flag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stand2 {
    /// `runAi` lane (`"stand"` or `"move"`).
    pub ai: &'static str,
    /// Call `idle()` this tick.
    pub idle: bool,
    /// `state.idleTime` after this tick.
    pub next_idle_time: f64,
}

pub fn ai_stand2(rage: bool, idle_time: f64, now: f64, random: f64, spawnflags: i32) -> Stand2 {
    let mut out = Stand2 {
        ai: "move",
        idle: false,
        next_idle_time: idle_time,
    };
    if !rage {
        out.ai = "stand";
        return out;
    }
    if (spawnflags & 1) == 0 && now > idle_time {
        if idle_time != 0.0 {
            out.idle = true;
            out.next_idle_time = now + 15.0 + random * 15.0;
        } else {
            out.next_idle_time = now + random * 15.0;
        }
    }
    out
}

/// `blocked` jump move (`blockedCheckJump(256, 68)` result, rerelease
/// only): `"up"` jumps up (`gekk_move_jump2`), `"down"` jumps
/// (`gekk_move_jump`). `"none"` falls through to `blockedCheckPlatform`
/// (host trace, no kernel move); `"turn"` only steers. A gekk with no
/// enemy never jumps.
pub fn blocked_move(result: &str, has_enemy: bool) -> Option<&'static str> {
    if !has_enemy {
        return None;
    }
    match result {
        "up" => Some("gekk_move_jump2"),
        "down" => Some("gekk_move_jump"),
        _ => None,
    }
}

/// `blocked` outcome (`createGekkDefinition` `blocked`, rerelease only).
///
/// `consumed` is the TS return value: `false` only for the classic
/// edition (and the platform check's own result on the `"none"` lane).
/// `jump_move` is the `setMove` target (`None` = no move change);
/// `finish_dodge` runs before the jump; `platform_check` falls through
/// to `blockedCheckPlatform` (host trace, no kernel move); `jump_stamp`
/// is the `state.jumpTime` stamp (`now + 3`, host applies).
/// `"turn"` and an up/down probe with no enemy consume without moving.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GekkBlocked {
    /// TS return value.
    pub consumed: bool,
    /// `setMove` jump target, if any.
    pub jump_move: Option<&'static str>,
    /// `finishDodge` before the jump move.
    pub finish_dodge: bool,
    /// Run `blockedCheckPlatform` (the `"none"` lane).
    pub platform_check: bool,
    /// `state.jumpTime` stamp (`now + 3`), host applies.
    pub jump_stamp: Option<f64>,
}

/// `blocked` executor: classic refuses; `"none"` defers to the platform
/// check; `"up"`/`"down"` jump (`finishDodge` + `now + 3`) when an
/// enemy is present; `"turn"` consumes without moving.
pub fn gekk_blocked(
    rerelease: bool,
    jump_result: &str,
    has_enemy: bool,
    platform: bool,
    now: f64,
) -> GekkBlocked {
    if !rerelease {
        return GekkBlocked {
            consumed: false,
            jump_move: None,
            finish_dodge: false,
            platform_check: false,
            jump_stamp: None,
        };
    }
    if jump_result == "none" {
        return GekkBlocked {
            consumed: platform,
            jump_move: None,
            finish_dodge: false,
            platform_check: true,
            jump_stamp: None,
        };
    }
    if jump_result != "turn" && has_enemy {
        let jump_move = if jump_result == "up" {
            "gekk_move_jump2"
        } else {
            "gekk_move_jump"
        };
        return GekkBlocked {
            consumed: true,
            jump_move: Some(jump_move),
            finish_dodge: true,
            platform_check: false,
            jump_stamp: Some(now + JUMP_STAMP),
        };
    }
    GekkBlocked {
        consumed: true,
        jump_move: None,
        finish_dodge: false,
        platform_check: false,
        jump_stamp: None,
    }
}

// ---------------------------------------------------------------------------
// Leap takeoff / jump touch / landing (`gekk_jump_takeoff(2)`,
// `gekk_jump_touch`, `gekk_check_landing`, `gekk_jump_wait_land`,
// `gekk_stop_skid`).
// ---------------------------------------------------------------------------

/// Leap takeoff sight sound (`takeoff` plays `gek/gk_sght1.wav`).
pub const TAKEOFF_SOUND: &str = "gek/gk_sght1.wav";
/// Leap takeoff hold (`takeoff` stamps `attackFinished = now + 3`).
pub const TAKEOFF_WINDOW: f64 = 3.0;
/// Leap landing thud (`gekk_check_landing` grounded branch).
pub const LANDING_SOUND: &str = "mutant/thud1.wav";
/// Jump-touch melee weapon (`gekk_jump_touch` damage call, argument 38).
pub const JUMP_TOUCH_MOD: i32 = 38;
/// Jump-touch melee gate (`length(velocity) > 200`).
pub const JUMP_TOUCH_SPEED: f64 = 200.0;

/// Leap takeoff impulse (`takeoff`): forward/up by water/land and
/// long/short. Land takeoff also lifts the origin +1 z; water takeoff
/// tracks the enemy depth instead (host-side origin write).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Takeoff {
    /// Forward impulse along the body forward axis.
    pub forward: f64,
    /// Up impulse.
    pub up: f64,
    /// Origin z lift (1.0 on land, 0.0 from water).
    pub lift: f64,
    /// `attackFinished` hold past `now` (3.0).
    pub attack_window: f64,
    /// Taken sight sound.
    pub sound: &'static str,
}

/// `takeoff` impulse table: land long 700/250, land short 250/400,
/// water long 300/250, water short 150/300.
pub fn takeoff(from_water: bool, long: bool) -> Takeoff {
    let (forward, up, lift) = match (from_water, long) {
        (true, true) => (300.0, 250.0, 0.0),
        (true, false) => (150.0, 300.0, 0.0),
        (false, true) => (700.0, 250.0, 1.0),
        (false, false) => (250.0, 400.0, 1.0),
    };
    Takeoff {
        forward,
        up,
        lift,
        attack_window: TAKEOFF_WINDOW,
        sound: TAKEOFF_SOUND,
    }
}

/// `gekk_jump_touch` melee damage: above 200 u/s the leap batters for
/// `trunc(10 + 10r)`; slower touches deal nothing.
pub fn jump_touch_damage(speed: f64, random: f64) -> Option<f64> {
    if speed > JUMP_TOUCH_SPEED {
        Some((10.0 + 10.0 * random).trunc())
    } else {
        None
    }
}

/// `gekk_jump_touch` grounded stop: the leap ends at `leapatk_11` (81).
pub fn jump_touch_landing(grounded: bool) -> Option<i32> {
    if grounded {
        Some(GEKK_FRAME_LEAPATK_11)
    } else {
        None
    }
}

/// `gekk_jump_touch` melee hit: the `trunc(10 + 10r)` batter (weapon 38,
/// [`JUMP_TOUCH_MOD`]) along the velocity, at
/// `origin + normalize(velocity) * bounds.max.x`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JumpTouchHit {
    /// `trunc(10 + 10r)`.
    pub damage: f64,
    /// `normalize(velocity)` (zero stays zero).
    pub normal: [f64; 3],
    /// Damage point (`origin + normal * bounds.max.x`).
    pub origin: [f64; 3],
}

/// `gekk_jump_touch` outcome: the melee batter (hitting a damageable
/// target above [`JUMP_TOUCH_SPEED`]), the `leapatk_11` stop (only when
/// the bottom probe fails and the body grounds), and the touch clear
/// (every path; host applies the writes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JumpTouch {
    /// Melee batter, if any.
    pub hit: Option<JumpTouchHit>,
    /// `nextFrame` for this tick (`None` = keep the leap frame).
    pub next_frame: Option<i32>,
    /// Clear the `gekk_jump_touch` hook (host applies).
    pub clear_touch: bool,
}

/// `gekk_jump_touch` hit payload: damage [`jump_touch_damage`] at the
/// velocity-normal offset `bounds.max.x` ahead of the origin.
pub fn jump_touch_hit(
    origin: [f64; 3],
    velocity: [f64; 3],
    bounds_max_x: f64,
    random: f64,
) -> JumpTouchHit {
    let speed =
        (velocity[0] * velocity[0] + velocity[1] * velocity[1] + velocity[2] * velocity[2]).sqrt();
    let normal = if speed > 0.0 {
        [
            velocity[0] / speed,
            velocity[1] / speed,
            velocity[2] / speed,
        ]
    } else {
        velocity
    };
    JumpTouchHit {
        damage: (10.0 + 10.0 * random).trunc(),
        normal,
        origin: [
            origin[0] + normal[0] * bounds_max_x,
            origin[1] + normal[1] * bounds_max_x,
            origin[2] + normal[2] * bounds_max_x,
        ],
    }
}

/// `gekk_jump_touch` executor: a dead gekk only clears the hook; a live
/// one batters a damageable target above 200 u/s, then stops at
/// `leapatk_11` only when the bottom probe fails and it grounds.
pub fn jump_touch(
    health: f64,
    can_take_damage: bool,
    velocity: [f64; 3],
    origin: [f64; 3],
    bounds_max_x: f64,
    check_bottom: bool,
    grounded: bool,
    random: f64,
) -> JumpTouch {
    if health <= 0.0 {
        return JumpTouch {
            hit: None,
            next_frame: None,
            clear_touch: true,
        };
    }
    let speed =
        (velocity[0] * velocity[0] + velocity[1] * velocity[1] + velocity[2] * velocity[2]).sqrt();
    let hit = if can_take_damage && speed > JUMP_TOUCH_SPEED {
        Some(jump_touch_hit(origin, velocity, bounds_max_x, random))
    } else {
        None
    };
    let next_frame = if !check_bottom && grounded {
        Some(GEKK_FRAME_LEAPATK_11)
    } else {
        None
    };
    JumpTouch {
        hit,
        next_frame,
        clear_touch: true,
    }
}

/// `gekk_check_landing` outcome: grounded thuds, resets the attack hold
/// and zeroes the velocity (host write); airborne picks `leapatk_11`
/// once `attackFinished` lapses, else holds `leapatk_12`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landing {
    /// Play `mutant/thud1.wav`, clear `attackFinished`/`ducked`, zero
    /// the velocity (host applies the writes).
    pub thud_reset: bool,
    /// `nextFrame` for this tick (`None` when grounded).
    pub next_frame: Option<i32>,
}

pub fn check_landing(grounded: bool, now: f64, attack_finished: f64) -> Landing {
    if grounded {
        Landing {
            thud_reset: true,
            next_frame: None,
        }
    } else {
        Landing {
            thud_reset: false,
            next_frame: Some(if now > attack_finished {
                GEKK_FRAME_LEAPATK_11
            } else {
                GEKK_FRAME_LEAPATK_12
            }),
        }
    }
}

/// `gekk_jump_wait_land`: the jump loop advances one frame once the
/// jump finished or the body grounds (`monsterJumpFinished`).
pub fn jump_wait_land_next(frame: i32, finished: bool, grounded: bool) -> i32 {
    frame + if finished || grounded { 1 } else { 0 }
}

/// `gekk_stop_skid`: grounded leaps zero the velocity (host write).
pub fn stop_skid(grounded: bool) -> bool {
    grounded
}

/// `gekk_jump_up` launch (`launch(200, 450)`): forward impulse.
pub const LAUNCH_UP_FORWARD: f64 = 200.0;
/// `gekk_jump_up` launch (`launch(200, 450)`): up impulse.
pub const LAUNCH_UP_UP: f64 = 450.0;
/// `gekk_jump_down` launch (`launch(100, 300)`): forward impulse.
pub const LAUNCH_DOWN_FORWARD: f64 = 100.0;
/// `gekk_jump_down` launch (`launch(100, 300)`): up impulse.
pub const LAUNCH_DOWN_UP: f64 = 300.0;

/// `launch` velocity (`jump_up`/`jump_down` callbacks): body momentum
/// plus the forward/up impulses along `angleVectorsRule(angles, native)`
/// forward/up. The axes ride along (host computes them from the body
/// angles); this adds the impulses.
pub fn launch_velocity(
    body: [f64; 3],
    forward: [f64; 3],
    up: [f64; 3],
    forward_impulse: f64,
    up_impulse: f64,
) -> [f64; 3] {
    [
        body[0] + forward[0] * forward_impulse + up[0] * up_impulse,
        body[1] + forward[1] * forward_impulse + up[1] * up_impulse,
        body[2] + forward[2] * forward_impulse + up[2] * up_impulse,
    ]
}

// ---------------------------------------------------------------------------
// Corpse / shrink / duck / step / idle-loop / skins.
// ---------------------------------------------------------------------------

/// `gekk_shrink` server-flags stamp (`serverFlags |= 2`).
pub const SHRINK_FLAG: i32 = 2;
/// `gekk_shrink` crushed hull height (`bounds.max.z := 0`).
pub const SHRINK_MAX_Z: f64 = 0.0;
/// `gekk_duck_down` hold (`pauseTime = now + 1`).
pub const DUCK_HOLD: f64 = 1.0;
/// `pain` debounce (`painTime = now + 3`).
pub const PAIN_WINDOW: f64 = 3.0;
/// `dodge` extra pause (`pauseTime = now + eta + 0.3`).
pub const DODGE_PAUSE: f64 = 0.3;

/// `gekk_shrink` server-flags stamp (`serverFlags |= 2`).
pub fn shrink_flags(server_flags: i32) -> i32 {
    server_flags | SHRINK_FLAG
}

/// `gekk_shrink` crushed hull (`bounds.max.z := 0`, xy kept).
pub fn shrink_bounds_max(bounds_max: [f64; 3]) -> [f64; 3] {
    [bounds_max[0], bounds_max[1], SHRINK_MAX_Z]
}

/// `gekk_dead`: dry gekks finish the corpse; wet ones stay (`finishCorpse`
/// vs noop).
pub fn corpse_after_death(wet: bool) -> bool {
    !wet
}

/// `gekk_duck_hold` gate (`holdFrame = now < pauseTime`).
pub fn duck_hold(now: f64, pause_time: f64) -> bool {
    now < pause_time
}

/// `gekk_duck_down` pause stamp (`now + 1`).
pub fn duck_pause(now: f64) -> f64 {
    now + DUCK_HOLD
}

/// `gekk_step` footstep: `n = (floor(rand*3) + 1) % 3`, sound
/// `gek/gk_step{n+1}` (a third each of step2/step3/step1).
pub fn step_sound(random: f64) -> &'static str {
    match (random * 3.0).floor() as i32 {
        0 => "gek/gk_step2.wav",
        1 => "gek/gk_step3.wav",
        _ => "gek/gk_step1.wav",
    }
}

/// `gekk_idle_loop`: a hurt gekk on the 25% roll restarts at `idle_01`
/// (203); otherwise the idle just continues (`None`).
pub fn idle_loop_frame(health: f64, max_health: f64, random: f64) -> Option<i32> {
    if random > IDLE_REGEN && health < max_health {
        Some(GEKK_FRAME_IDLE_01)
    } else {
        None
    }
}

/// Damage skin by health fraction (`search`/`pain`): below a quarter
/// takes skin 2, below half skin 1, else skin 0.
pub fn hp_skin(health: f64, max_health: f64) -> i32 {
    if health < max_health / 4.0 {
        2
    } else if health < max_health / 2.0 {
        1
    } else {
        0
    }
}

/// `pain` clock stamp (`now + 3`).
pub fn pain_stamp(now: f64) -> f64 {
    now + PAIN_WINDOW
}

/// `dodge` pause stamp (`now + eta + 0.3`).
pub fn dodge_pause(now: f64, eta: f64) -> f64 {
    now + eta + DODGE_PAUSE
}

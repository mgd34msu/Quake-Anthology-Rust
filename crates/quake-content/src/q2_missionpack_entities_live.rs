// NEEDS-LIB-REGISTRATION
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack entities live dispatch. Port of the live layer of
//! `src/content/q2/missionpacks/entities/index.ts` (`Q2MissionPackEntities`)
//! plus its three sources: `movers.ts` (`Q2RogueMovers`: func_plat2,
//! func_door_secret2, func_force_wall), `rogue.ts` (`Q2RogueEntities`:
//! trigger_teleport, trigger_disguise, target_steam, target_anger,
//! target_killplayers, target_blacklight, target_orb, misc_nuke_core)
//! and `xatrix.ts` (`Q2XatrixEntities`: rotating_light,
//! func_object_repair, misc_viper_missile, misc_amb4, misc_nuke,
//! misc_crashviper, misc_transport, target_mal_laser).
//!
//! Pure kernels stay in `q2_missionpack_entities` (callback tables,
//! plat_speed), `q2_base_movers` (platform/secret geometry),
//! `q2_targets_live` (laser skin/width), `q2_entities` (`movedir`) and
//! `q2_foundation_movers`. This module composes them into the live
//! think/use/touch execution plans the `Q2LiveCallbacks` host runs.
//! Trace, combat, sound, schedule and entity writes stay host-owned;
//! every helper below is a pure decision the host executes.

use crate::q2_callbacks::CallbackFamily;
use crate::q2_entities;
use crate::q2_live_callbacks::Q2LiveCallbacks;
use crate::q2_missionpack_entities as core;
use crate::q2_missionpack_entities::{EntityPack, RogueEntitiesCheckpoint};
use crate::q2_targets_live as tl;

// ---------------------------------------------------------------------------
// Local vector helpers (fields.ts: add/subtract/scale/normalize).
// ---------------------------------------------------------------------------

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
    let l = vlen(a);
    if l == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [a[0] / l, a[1] / l, a[2] / l]
    }
}

// ---------------------------------------------------------------------------
// Live group routing (`Q2MissionPackEntities::spawn` dispatch order).
// ---------------------------------------------------------------------------

/// Which live module owns a classname.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveGroup {
    RogueMovers,
    RogueEntities,
    XatrixEntities,
}

/// Route a classname to its live owner. Order mirrors
/// `Q2MissionPackEntities::spawn`: xatrix source-only, rogue source
/// then movers. Unknown classnames return `None`.
pub fn live_group(classname: &str) -> Option<LiveGroup> {
    if core::XATRIX_ENTITY_CLASSNAMES.contains(&classname) {
        Some(LiveGroup::XatrixEntities)
    } else if core::ROGUE_ENTITY_CLASSNAMES.contains(&classname) {
        Some(LiveGroup::RogueEntities)
    } else if core::MOVER_CLASSNAMES.contains(&classname) {
        Some(LiveGroup::RogueMovers)
    } else {
        None
    }
}

/// Whether the missionpack live module claims the classname at all.
pub fn live_claims(classname: &str) -> bool {
    live_group(classname).is_some()
}

/// Spawn dispatch for a pack (`entity_spawn` clone over the live seam).
/// Rogue claims source + movers, xatrix claims source-only.
pub fn live_spawn_dispatch(classname: &str, pack: EntityPack) -> bool {
    match pack {
        EntityPack::Xatrix => core::XATRIX_ENTITY_CLASSNAMES.contains(&classname),
        EntityPack::Rogue => {
            core::ROGUE_ENTITY_CLASSNAMES.contains(&classname)
                || core::MOVER_CLASSNAMES.contains(&classname)
        }
    }
}

// ---------------------------------------------------------------------------
// Callback registration over the live seam (`Q2LiveCallbacks`).
// ---------------------------------------------------------------------------

/// Register rogue-mover (plat2/secret/force-wall) callbacks.
pub fn register_rogue_movers_live(registry: &mut Q2LiveCallbacks) -> Result<(), String> {
    for name in core::MOVER_THINK {
        registry.register_family(CallbackFamily::Think, &[(*name, *name)])?;
    }
    for name in core::MOVER_USE {
        registry.register_family(CallbackFamily::Use, &[(*name, *name)])?;
    }
    for name in core::MOVER_TOUCH {
        registry.register_family(CallbackFamily::Touch, &[(*name, *name)])?;
    }
    for name in core::MOVER_DIE {
        registry.register_family(CallbackFamily::Die, &[(*name, *name)])?;
    }
    for name in core::MOVER_BLOCKED {
        registry.register_family(CallbackFamily::Blocked, &[(*name, *name)])?;
    }
    Ok(())
}

/// Register rogue-entity (teleport/disguise/steam/anger/...) callbacks.
pub fn register_rogue_entities_live(registry: &mut Q2LiveCallbacks) -> Result<(), String> {
    for name in core::ROGUE_THINK {
        registry.register_family(CallbackFamily::Think, &[(*name, *name)])?;
    }
    for name in core::ROGUE_USE {
        registry.register_family(CallbackFamily::Use, &[(*name, *name)])?;
    }
    for name in core::ROGUE_TOUCH {
        registry.register_family(CallbackFamily::Touch, &[(*name, *name)])?;
    }
    Ok(())
}

/// Register xatrix-entity callbacks.
pub fn register_xatrix_entities_live(registry: &mut Q2LiveCallbacks) -> Result<(), String> {
    for name in core::XATRIX_THINK {
        registry.register_family(CallbackFamily::Think, &[(*name, *name)])?;
    }
    for name in core::XATRIX_USE {
        registry.register_family(CallbackFamily::Use, &[(*name, *name)])?;
    }
    for name in core::XATRIX_DIE {
        registry.register_family(CallbackFamily::Die, &[(*name, *name)])?;
    }
    Ok(())
}

/// Register the merged pack callbacks (source then movers, TS spread
/// order). Mirrors `Q2MissionPackEntities::callbacks`.
pub fn register_missionpack_entities_live(
    registry: &mut Q2LiveCallbacks,
    pack: EntityPack,
) -> Result<(), String> {
    use crate::q2_missionpack_entities::merged_callbacks;
    let cb = merged_callbacks(pack);
    for name in &cb.think {
        registry.register_family(CallbackFamily::Think, &[(*name, *name)])?;
    }
    for name in &cb.use_ {
        registry.register_family(CallbackFamily::Use, &[(*name, *name)])?;
    }
    for name in &cb.touch {
        registry.register_family(CallbackFamily::Touch, &[(*name, *name)])?;
    }
    for name in &cb.die {
        registry.register_family(CallbackFamily::Die, &[(*name, *name)])?;
    }
    for name in &cb.blocked {
        registry.register_family(CallbackFamily::Blocked, &[(*name, *name)])?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Checkpoint (`Q2RogueEntitiesCheckpoint` over the live seam).
// ---------------------------------------------------------------------------

/// Checkpoint version (rogue steam id lives outside the entity table).
pub const Q2_MISSIONPACK_LIVE_CHECKPOINT_VERSION: i32 = 1;

/// Top-level live checkpoint: rogue steam id; xatrix always zero.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2MissionpackLiveCheckpoint {
    pub version: i32,
    pub steam_id: u32,
}

/// Version gate: only 1 restores.
pub fn live_checkpoint_valid(version: i32) -> bool {
    version == Q2_MISSIONPACK_LIVE_CHECKPOINT_VERSION
}

/// Capture shape for a pack (`capture_checkpoint` over the live seam).
pub fn live_checkpoint_for(pack: EntityPack, steam_id: u32) -> Q2MissionpackLiveCheckpoint {
    let cp = core::capture_checkpoint(pack, steam_id);
    Q2MissionpackLiveCheckpoint {
        version: Q2_MISSIONPACK_LIVE_CHECKPOINT_VERSION,
        steam_id: cp.steam_id,
    }
}

/// Restore helper: xatrix restores as no-op (steam id ignored).
pub fn live_checkpoint_restore(
    checkpoint: &Q2MissionpackLiveCheckpoint,
    pack: EntityPack,
) -> RogueEntitiesCheckpoint {
    match pack {
        EntityPack::Rogue => RogueEntitiesCheckpoint {
            steam_id: checkpoint.steam_id,
        },
        EntityPack::Xatrix => RogueEntitiesCheckpoint { steam_id: 0 },
    }
}

/// Empty checkpoint (version 1, steam 0).
pub fn live_checkpoint_empty() -> Q2MissionpackLiveCheckpoint {
    Q2MissionpackLiveCheckpoint {
        version: Q2_MISSIONPACK_LIVE_CHECKPOINT_VERSION,
        steam_id: 0,
    }
}

// ---------------------------------------------------------------------------
// Plat2 (`func_plat2`, `g_func.c`): style state machine + geometry.
// Style: 0 top, 1 bottom, 2 up, 3 down (`platformState`).
// ---------------------------------------------------------------------------

/// Plat2 phase (`platformState` phase string).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plat2Phase {
    Top,
    Bottom,
    Up,
    Down,
}

/// Style -> phase (`platformState`).
pub fn plat2_phase(style: i32) -> Plat2Phase {
    match style {
        0 => Plat2Phase::Top,
        1 => Plat2Phase::Bottom,
        2 => Plat2Phase::Up,
        _ => Plat2Phase::Down,
    }
}

/// Phase -> style.
pub fn plat2_style(phase: Plat2Phase) -> i32 {
    match phase {
        Plat2Phase::Top => 0,
        Plat2Phase::Bottom => 1,
        Plat2Phase::Up => 2,
        Plat2Phase::Down => 3,
    }
}

/// Plat2 platform state (`platformState`): endpoints plus phase.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plat2PlatformState {
    pub top: [f64; 3],
    pub bottom: [f64; 3],
    pub phase: Plat2Phase,
}

/// Platform state lookup: only `func_plat2`, `top = pos1`, `bottom = pos2`.
pub fn plat2_platform_state(
    classname: &str,
    pos1: [f64; 3],
    pos2: [f64; 3],
    style: i32,
) -> Option<Plat2PlatformState> {
    if classname != "func_plat2" {
        None
    } else {
        Some(Plat2PlatformState {
            top: pos1,
            bottom: pos2,
            phase: plat2_phase(style),
        })
    }
}

/// Sound gate: `flags & 1024` mutes (`sound` early return).
pub fn plat2_sound_muted(flags: i32) -> bool {
    (flags & 1024) != 0
}

/// Sound pair for start/stop (`plats/pt1_strt` vs `pt1_end`, loop `pt1_mid`).
pub fn plat2_sound_paths(start: bool) -> (&'static str, &'static str) {
    if start {
        ("plats/pt1_strt.wav", "plats/pt1_mid.wav")
    } else {
        ("plats/pt1_end.wav", "")
    }
}

/// Lip as authored (`numberField(spawn, "lip")` falls back to 0, used raw
/// by `spawnPlatform`/`trigger` in `movers.ts:145,179-182`).
pub fn plat2_lip(lip_field: f64) -> f64 {
    lip_field
}

/// Height: authored `height` wins, otherwise `z-size` (`spawnPlatform`).
pub fn plat2_height(height_field: f64, bounds_max_z: f64, bounds_min_z: f64) -> f64 {
    if height_field != 0.0 {
        height_field
    } else {
        bounds_max_z - bounds_min_z
    }
}

/// Top is the body origin, bottom is origin - height + lip on z.
pub fn plat2_top_bottom(origin: [f64; 3], height: f64, lip_field: f64) -> ([f64; 3], [f64; 3]) {
    let lip = plat2_lip(lip_field);
    (origin, [origin[0], origin[1], origin[2] - height + lip])
}

/// Spawn rates: speed/accel/decel zero -> base (20/5/5), else *0.1,
/// then deathmatch *2 (`spawnPlatform`).
pub fn plat2_spawn_rates(speed: f64, accel: f64, decel: f64, deathmatch: bool) -> (f64, f64, f64) {
    let base = |v: f64, fallback: f64| if v == 0.0 { fallback } else { v * 0.1 };
    let mult = if deathmatch { 2.0 } else { 1.0 };
    (
        base(speed, 20.0) * mult,
        base(accel, 5.0) * mult,
        base(decel, 5.0) * mult,
    )
}

/// Plat speed helper delegates to the core kernel (`plat_speed`).
pub fn plat2_speed(speed: f64, deathmatch: bool) -> f64 {
    core::plat_speed(speed, deathmatch)
}

/// Center-trigger bounds: 25 inset, 8 top offset, flag 1 top thickness,
/// degenerate span -> center + 1 (`trigger`).
pub fn plat2_trigger_bounds(
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    pos1: [f64; 3],
    pos2: [f64; 3],
    lip_field: f64,
    spawnflags: i32,
) -> ([f64; 3], [f64; 3]) {
    let lip = plat2_lip(lip_field);
    let mut min_x = bounds_min[0] + 25.0;
    let mut max_x = bounds_max[0] - 25.0;
    let mut min_y = bounds_min[1] + 25.0;
    let mut max_y = bounds_max[1] - 25.0;
    let mut min_z = bounds_max[2] + 8.0 - ((pos1[2] - pos2[2]) + lip);
    let max_z = if (spawnflags & 1) != 0 {
        min_z + 8.0
    } else {
        bounds_max[2] + 8.0
    };
    if max_x - min_x <= 0.0 {
        min_x = (bounds_min[0] + bounds_max[0]) * 0.5;
        max_x = min_x + 1.0;
    }
    if max_y - min_y <= 0.0 {
        min_y = (bounds_min[1] + bounds_max[1]) * 0.5;
        max_y = min_y + 1.0;
    }
    let _ = &mut min_z;
    (
        [min_x - 10.0, min_y - 10.0, min_z],
        [max_x + 10.0, max_y + 10.0, max_z],
    )
}

/// Hit outcome: style + count + timestamp + return think.
/// Mirrors `hit` (top/bottom shared): `count & 1` sets count 4 and
/// timestamp now - (deathmatch ? 1 : 2), else count 0 / now; return
/// scheduled when `(spawnflags & 2)==0` in the first branch, or
/// `((spawnflags & 4)!=0)!=top && (spawnflags & 2)==0` in the second.
/// Bottom clears `bad_area` owned by the platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plat2Return {
    GoUp,
    GoDown,
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plat2HitOutcome {
    pub style: i32,
    pub count: i32,
    pub timestamp_delta: f64,
    pub schedule_delay: Option<f64>,
    pub return_think: Option<&'static str>,
    pub clears_bad_area: bool,
}

/// Pure hit decision. `now` is `game.host.now()`.
pub fn plat2_hit(
    top: bool,
    count: i32,
    spawnflags: i32,
    now: f64,
    deathmatch: bool,
) -> Plat2HitOutcome {
    let style = if top { 0 } else { 1 };
    let returning: Plat2Return = if top {
        Plat2Return::GoDown
    } else {
        Plat2Return::GoUp
    };
    if (count & 1) != 0 {
        let delta = if deathmatch { 1.0 } else { 2.0 };
        let delay = if (spawnflags & 2) == 0 {
            Some(5.0)
        } else {
            None
        };
        let think = delay.map(|_| {
            if returning == Plat2Return::GoDown {
                "plat2_go_down"
            } else {
                "plat2_go_up"
            }
        });
        Plat2HitOutcome {
            style,
            count: 4,
            timestamp_delta: now - delta,
            schedule_delay: delay,
            return_think: think,
            clears_bad_area: !top,
        }
    } else {
        let schedule = if (((spawnflags & 4) != 0) != top) && ((spawnflags & 2) == 0) {
            Some(2.0)
        } else {
            None
        };
        let think = schedule.map(|_| {
            if returning == Plat2Return::GoDown {
                "plat2_go_down"
            } else {
                "plat2_go_up"
            }
        });
        Plat2HitOutcome {
            style,
            count: 0,
            timestamp_delta: now,
            schedule_delay: schedule,
            return_think: think,
            clears_bad_area: !top,
        }
    }
}

/// Operate gate: `count & 2` or `timestamp + 2 > now` blocks.
pub fn plat2_operate_blocked(count: i32, timestamp: f64, now: f64) -> bool {
    (count & 2) != 0 || timestamp + 2.0 > now
}

/// Operate other_state: style 0 uses `center > origin.z` (flag 32 selects
/// center vs max), else `origin.z > center ? 0 : 1`.
pub fn plat2_other_state(
    style: i32,
    spawnflags: i32,
    center_z: f64,
    max_z: f64,
    origin_z: f64,
) -> i32 {
    if style == 0 {
        let probe = if (spawnflags & 32) != 0 {
            center_z
        } else {
            max_z
        };
        if probe > origin_z {
            1
        } else {
            0
        }
    } else if origin_z > center_z {
        0
    } else {
        1
    }
}

/// Operate pause: deathmatch 0.3 / 0.5, collapsing to 0.1 on mismatch.
pub fn plat2_operate_pause(deathmatch: bool, style: i32, other_state: i32) -> f64 {
    let mut pause = if deathmatch { 0.3 } else { 0.5 };
    if style != other_state {
        pause = 0.1;
    }
    pause
}

/// Operate count: `count = 2`, plus `|= 1` on mismatch.
pub fn plat2_operate_count(style: i32, other_state: i32) -> i32 {
    let mut c = 2;
    if style != other_state {
        c |= 1;
    }
    c
}

/// Operate next think: style 1 -> up, else down.
pub fn plat2_operate_next(style: i32) -> &'static str {
    if style == 1 {
        "plat2_go_up"
    } else {
        "plat2_go_down"
    }
}

/// Plat-use gate: `style > 1` or `timestamp + 2 > now` blocks.
pub fn plat2_use_blocked(style: i32, timestamp: f64, now: f64) -> bool {
    style > 1 || timestamp + 2.0 > now
}

/// Bad-area box for `up`: bounds min to max with z + 64 (`up`).
pub fn plat2_bad_area(bounds_min: [f64; 3], bounds_max: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    (
        bounds_min,
        [bounds_max[0], bounds_max[1], bounds_min[2] + 64.0],
    )
}

/// Blocked outcome (`platBlocked`): non-person -> 100k + explode;
/// person with health < 1 -> bonus 100 + entity damage; reverse move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plat2Blocked {
    Explode,
    Reverse,
    None,
}

/// Blocked disposition given health and phase.
pub fn plat2_blocked_decision(
    is_player: bool,
    is_monster: bool,
    health: f64,
    phase: Plat2Phase,
) -> Plat2Blocked {
    if !is_player && !is_monster {
        return Plat2Blocked::Explode;
    }
    let _ = health;
    match phase {
        Plat2Phase::Up => Plat2Blocked::Reverse,
        Plat2Phase::Down => Plat2Blocked::Reverse,
        _ => Plat2Blocked::None,
    }
}

/// Blocked damage pair: (bonus, entity damage). Bonus 100 when health < 1.
pub fn plat2_blocked_damages(entity_damage: i32, health: f64) -> (i32, i32) {
    (if health < 1.0 { 100 } else { 0 }, entity_damage)
}

/// Spawn-platform `use` arm: named + `!(rerelease && flag8)` -> activate,
/// else platUse + trigger; flag 4 gates bottom start.
pub fn plat2_spawn_uses_activate(has_targetname: bool, rerelease: bool, spawnflags: i32) -> bool {
    has_targetname && !(rerelease && (spawnflags & 8) != 0)
}

/// Damage default (`entity.damage ||= 2`).
pub fn plat2_damage(damage: i32) -> i32 {
    if damage != 0 {
        damage
    } else {
        2
    }
}

// ---------------------------------------------------------------------------
// Secret door (`func_door_secret2`, `g_newfnc.c`): two-axis sliding.
// pos1 = origin + (flag4 ? forward : right), pos2 = pos1 + (flag4 ? right : forward).
// ---------------------------------------------------------------------------

/// Forward/right lengths by yaw (`spawnSecret`).
/// forward = yaw 0/180 ? size.x : size.y, right = yaw 0/180 ? size.y : size.x,
/// scaled by flag64 / flag32 with sign flip.
pub fn secret_forward_length(yaw: f64, size: [f64; 3], spawnflags: i32) -> [f64; 3] {
    let axis_is_x = yaw == 0.0 || yaw == 180.0;
    let extent = if axis_is_x { size[0] } else { size[1] };
    let sign = if (spawnflags & 64) != 0 { 1.0 } else { -1.0 };
    // forward basis for yaw 0/180/90/270 (native forward, z=0)
    // Use angle_vectors_rule directly so the basis matches the host.
    let v = quake_core::math::angle_vectors_rule(
        quake_contracts::math::Vec3 {
            x: 0.0,
            y: yaw as f32,
            z: 0.0,
        },
        quake_core::math::AngleMathRule::Native,
    );
    let forward = [v.forward.x as f64, v.forward.y as f64, v.forward.z as f64];
    vscale(forward, extent * sign)
}

/// Right length by yaw (`spawnSecret` right vector).
pub fn secret_right_length(yaw: f64, size: [f64; 3], spawnflags: i32) -> [f64; 3] {
    let axis_is_x = yaw == 0.0 || yaw == 180.0;
    let extent = if axis_is_x { size[1] } else { size[0] };
    let sign = if (spawnflags & 32) != 0 { 1.0 } else { -1.0 };
    let v = quake_core::math::angle_vectors_rule(
        quake_contracts::math::Vec3 {
            x: 0.0,
            y: yaw as f32,
            z: 0.0,
        },
        quake_core::math::AngleMathRule::Native,
    );
    let right = [v.right.x as f64, v.right.y as f64, v.right.z as f64];
    vscale(right, extent * sign)
}

/// Full secret stops: pos1/pos2 plus home (origin) for `movedir`.
/// Home is always the spawn origin (TS `movedir = body.origin`).
pub fn secret_stops(
    origin: [f64; 3],
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    yaw: f64,
    spawnflags: i32,
) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let size = [
        bounds_max[0] - bounds_min[0],
        bounds_max[1] - bounds_min[1],
        bounds_max[2] - bounds_min[2],
    ];
    let fwd = secret_forward_length(yaw, size, spawnflags);
    let rgt = secret_right_length(yaw, size, spawnflags);
    let (first, second) = if (spawnflags & 4) != 0 {
        (vadd(origin, fwd), vadd(vadd(origin, fwd), rgt))
    } else {
        (vadd(origin, rgt), vadd(vadd(origin, rgt), fwd))
    };
    (first, second, origin)
}

/// Secret valid yaw: 0/90/180/270 only.
pub fn secret_yaw_valid(yaw: f64) -> bool {
    [0.0, 90.0, 180.0, 270.0].contains(&yaw)
}

/// Secret spawn rates (50/50/50).
pub fn secret_rates() -> (f64, f64, f64) {
    (50.0, 50.0, 50.0)
}

/// Secret damage default 2, wait default 5.
pub fn secret_damage(damage: i32) -> i32 {
    if damage != 0 {
        damage
    } else {
        2
    }
}
/// Secret wait default 5.
pub fn secret_wait(wait: f64) -> f64 {
    if wait != 0.0 {
        wait
    } else {
        5.0
    }
}

/// Shootable when anonymous or flag 1 (`spawnSecret` combat gate) — rogue
/// secret uses `targetname === "" || flag1`; flag 16 alternative in TS
/// `spawnSecret` check is `targetname === "" || (spawnflags & 16)!=0`
/// (mirrors the `secretDone` guard).
pub fn secret_shootable(has_targetname: bool, spawnflags: i32) -> bool {
    !has_targetname || (spawnflags & 16) != 0
}

/// Secret move chain (1..6 then done): scheduling handles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretStep {
    Move1,
    Move2,
    Move3,
    Move4,
    Move5,
    Move6,
    Done,
}

/// Next secret think after one fires.
pub fn secret_next(step: SecretStep, spawnflags: i32) -> Option<&'static str> {
    match step {
        SecretStep::Move1 => Some("fd_secret_move2"),
        SecretStep::Move2 => Some("fd_secret_move3"),
        SecretStep::Move3 => {
            if (spawnflags & 1) != 0 {
                None
            } else {
                Some("fd_secret_move4")
            }
        }
        SecretStep::Move4 => Some("fd_secret_move5"),
        SecretStep::Move5 => Some("fd_secret_move6"),
        SecretStep::Move6 => Some("fd_secret_done"),
        SecretStep::Done => None,
    }
}

/// Secret move targets (host executes `linear.moveTo`).
pub fn secret_targets(
    pos1: [f64; 3],
    pos2: [f64; 3],
    home: [f64; 3],
) -> ([f64; 3], [f64; 3], [f64; 3], [f64; 3]) {
    // secret2 -> pos2, secret4 -> pos1, secret6 -> movedir (home)
    (pos2, pos1, home, home)
}

/// Secret touch gate: player + health > 0 + `timestamp <= now`.
pub fn secret_touch_ready(is_player: bool, health: f64, timestamp: f64, now: f64) -> bool {
    is_player && health > 0.0 && timestamp <= now
}

/// Secret touch timestamp after a hit: `now + 2`.
pub fn secret_touch_timestamp(now: f64) -> f64 {
    now + 2.0
}

/// Secret blocked gate: `flags & 1024` mutes damage.
pub fn secret_blocked_muted(flags: i32) -> bool {
    (flags & 1024) != 0
}

// ---------------------------------------------------------------------------
// Force wall (`func_force_wall`): pos1/pos2 endpoints, style color.
// pos1/pos2 span the larger axis (x vs y) at max z, centered on the
// smaller axis. `style ||= 208` (color), `wait` toggles 0/1 (on/off).
// ---------------------------------------------------------------------------

/// Force-wall endpoints from world min/max (origin + bounds).
pub fn force_wall_endpoints(
    origin: [f64; 3],
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
) -> ([f64; 3], [f64; 3]) {
    let min = vadd(origin, bounds_min);
    let max = vadd(origin, bounds_max);
    let middle = vscale(vadd(min, max), 0.5);
    if (max[0] - min[0]) > (max[1] - min[1]) {
        ([min[0], middle[1], max[2]], [max[0], middle[1], max[2]])
    } else {
        ([middle[0], min[1], max[2]], [middle[0], max[1], max[2]])
    }
}

/// Force-wall default color (`style ||= 208`).
pub fn force_wall_color(style: i32) -> i32 {
    if style != 0 {
        style
    } else {
        208
    }
}

/// Force-wall think interval (`schedule 0.1`). Emits only when `wait == 0`.
pub const FORCE_WALL_INTERVAL: f64 = 0.1;

/// Force-wall use toggles `wait` 0<->1 and solid brush/none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForceWallNext {
    TurnOff,
    TurnOn,
}

/// Next force-wall state given current `wait`.
pub fn force_wall_next(wait: f64) -> ForceWallNext {
    if wait == 0.0 {
        ForceWallNext::TurnOff
    } else {
        ForceWallNext::TurnOn
    }
}

/// Force-wall spawn solid: flag 1 starts on (brush), else none.
pub fn force_wall_spawn_on(spawnflags: i32) -> bool {
    (spawnflags & 1) != 0
}

// ---------------------------------------------------------------------------
// Rogue entities (`rogue.ts`): teleport / disguise / steam / anger /
// killplayers / blacklight / orb / nuke-core.
// ---------------------------------------------------------------------------

/// Teleport initial delay (`spawn`): `targetname!="" && flag8==0 ? 1 : 0`.
pub fn teleport_initial_delay(has_targetname: bool, spawnflags: i32) -> i32 {
    if has_targetname && (spawnflags & 8) == 0 {
        1
    } else {
        0
    }
}

/// Teleport use toggles delay 0<->1 (`teleportUse`).
pub fn teleport_delay_toggle(delay: i32) -> i32 {
    if delay == 0 {
        1
    } else {
        0
    }
}

/// Teleport touch gate: player && delay == 0.
pub fn teleport_touch_ready(is_player: bool, delay: i32) -> bool {
    is_player && delay == 0
}

/// Teleport destination origin: destination origin + (0,0,10).
pub fn teleport_destination_origin(destination_origin: [f64; 3]) -> [f64; 3] {
    vadd(destination_origin, [0.0, 0.0, 10.0])
}

/// Disguise flag (`disguiseTouch`): flag 4 clears 0x8000, else sets it.
pub fn disguise_flag(spawnflags: i32, current: i32) -> i32 {
    if (spawnflags & 4) != 0 {
        current & !0x8000
    } else {
        current | 0x8000
    }
}

/// Disguise use toggles solid trigger/none (pure toggle arm).
pub fn disguise_solid(is_none: bool) -> &'static str {
    if is_none {
        "trigger"
    } else {
        "none"
    }
}

/// Nuke-core use toggles visibility.
pub fn nuke_core_visible(visible: bool) -> bool {
    !visible
}

/// Steam spawn: count `(count || 32) & 255`, speed 75, style
/// `(sounds || 8) & 255`, wait milliseconds (`steamStart`).
pub fn steam_count(count: i32) -> i32 {
    let base = if count != 0 { count } else { 32 };
    base & 255
}
/// Steam speed default 75.
pub fn steam_speed(speed: f64) -> f64 {
    if speed == 0.0 {
        75.0
    } else {
        speed
    }
}
/// Steam style from `sounds` field.
pub fn steam_style(sounds: i32) -> i32 {
    if sounds != 0 {
        sounds & 255
    } else {
        8
    }
}
/// Steam wait milliseconds (`wait *= 1000`).
pub fn steam_wait_ms(wait: f64) -> f64 {
    wait * 1000.0
}

/// Steam id wraparound (`steamUse`): if >20000, `% 20000`, then `++`.
pub fn steam_id_next(steam_id: u32) -> u32 {
    let mut id = steam_id;
    if id > 20000 {
        id %= 20000;
    }
    id + 1
}

/// Steam wait resolve (`steamUse`): wait==0 -> other wait *1000 (1000 when
/// no other). No-other default is 1000.
pub fn steam_wait_resolve(wait: f64, other_wait: Option<f64>) -> f64 {
    if wait != 0.0 {
        wait
    } else {
        match other_wait {
            Some(w) => w * 1000.0,
            None => 1000.0,
        }
    }
}

/// Steam emit gate: `wait > 100` emits id/milliseconds, else -1/0.
pub fn steam_emit_id(wait: f64, steam_id: u32) -> Option<u32> {
    if wait > 100.0 {
        Some(steam_id)
    } else {
        None
    }
}
/// Steam milliseconds field for the emit.
pub fn steam_milliseconds(wait: f64) -> f64 {
    if wait > 100.0 {
        wait.trunc()
    } else {
        0.0
    }
}

/// Steam direction: normalize(target_center - steam_origin).
pub fn steam_direction(
    target_origin: [f64; 3],
    target_bounds_min: [f64; 3],
    target_bounds_max: [f64; 3],
    steam_origin: [f64; 3],
) -> [f64; 3] {
    let center = vscale(vadd(target_bounds_min, target_bounds_max), 0.5);
    let to = vadd(target_origin, center);
    vnorm(vsub(to, steam_origin))
}

/// Steam event payload (`Q2MissionPackEntityEvent` steam arm).
#[derive(Clone, Debug, PartialEq)]
pub struct SteamEmit {
    pub id: i32,
    pub origin: [f64; 3],
    pub direction: [f64; 3],
    pub count: i32,
    pub color: i32,
    pub speed: i32,
    pub milliseconds: i32,
}

/// Build a steam emit from live state (host emits through `emit`).
pub fn steam_emit(
    steam_id: u32,
    origin: [f64; 3],
    direction: [f64; 3],
    count: i32,
    color: i32,
    speed: f64,
    wait: f64,
) -> SteamEmit {
    SteamEmit {
        id: steam_emit_id(wait, steam_id)
            .map(|v| v as i32)
            .unwrap_or(-1),
        origin,
        direction,
        count,
        color,
        speed: speed.trunc() as i32,
        milliseconds: steam_milliseconds(wait) as i32,
    }
}

/// Anger target health (`angerUse` sets 300).
pub const ANGER_HEALTH: f64 = 300.0;
/// Anger server-flag OR (`serverFlags |= 4`).
pub fn anger_server_flags(server_flags: i32) -> i32 {
    server_flags | 4
}

/// Killplayers damage (`killPlayers` / `anger` LOS loop).
pub const KILLPLAYERS_DAMAGE: f64 = 100000.0;
/// Killplayers means-of-death (21) and MOD (32) per TS damage call.
pub const KILLPLAYERS_MOD: i32 = 32;
/// Killplayers blast type 0 (direct + 0 radius numbers in TS).
pub const KILLPLAYERS_TYPE: i32 = 0;

/// Anger loop guard (`g_rogue_newtarg.cpp:169`: skip dead monsters `health <= 0`).
pub fn anger_allows(monster_health: f64) -> bool {
    monster_health > 0.0
}

/// Blacklight/orb spawn checks (`g_rogue_newtarg.cpp:273-324`):
/// both use `"models/items/spawngro3/tris.md2"` (blacklight: scale 6, skin 0, frame 0;
/// orb: scale 8, skin 1, frame 2).
pub const BLACKLIGHT_MODEL: &str = "models/items/spawngro3/tris.md2";
/// Orb vs blacklight effects.
pub fn orb_effects(is_orb: bool, effects: i32) -> i32 {
    if is_orb {
        effects | 0x10000000
    } else {
        effects | 0x80000000u32 as i32 | 0x4000000
    }
}
/// Orb vs blacklight frame (`2` orb, `0` blacklight per `g_rogue_newtarg.cpp:281-324`).
pub fn orb_frame(is_orb: bool) -> i32 {
    if is_orb {
        2
    } else {
        0
    }
}
/// Orb vs blacklight scale (`8.0` orb, `6.0` blacklight).
pub fn orb_scale(is_orb: bool) -> f64 {
    if is_orb {
        8.0
    } else {
        6.0
    }
}
/// Orb vs blacklight skin (`1` orb, `0` blacklight).
pub fn orb_skin(is_orb: bool) -> i32 {
    if is_orb {
        1
    } else {
        0
    }
}
/// Blacklight/orb deathmatch removal (`spawn`).
pub fn orb_removed(deathmatch: bool) -> bool {
    deathmatch
}

/// Blacklight/orb think interval (`schedule 0.1`).
pub const ORB_INTERVAL: f64 = 0.1;

/// Incremental angle step (`g_rogue_newtarg.cpp:275-277`: `angles[i] += frandom(10)`).
pub fn orb_step_angles(angles: [f64; 3], r0: f64, r1: f64, r2: f64) -> [f64; 3] {
    [
        angles[0] + r0 * 10.0,
        angles[1] + r1 * 10.0,
        angles[2] + r2 * 10.0,
    ]
}

/// Random angles helper for blacklight/orb (delta `frandom(10)` per axis).
pub fn orb_random_angles(r0: f64, r1: f64, r2: f64) -> [f64; 3] {
    [r0 * 10.0, r1 * 10.0, r2 * 10.0]
}

/// Force-wall emit (`forceThink` event).
#[derive(Clone, Debug, PartialEq)]
pub struct ForceWallEmit {
    pub start: [f64; 3],
    pub end: [f64; 3],
    pub color: i32,
}

/// Build a force-wall emit (`{ kind: "force-wall", start, end, color }`).
pub fn force_wall_emit(start: [f64; 3], end: [f64; 3], color: i32) -> ForceWallEmit {
    ForceWallEmit { start, end, color }
}

// ---------------------------------------------------------------------------
// Xatrix entities (`xatrix.ts`): alarm / repair / ambience / laser / missile.
// ---------------------------------------------------------------------------

/// Welding sparks color (`sparks`: 0xe0 + floor(rand*8)).
pub fn sparks_color(rand: f64) -> i32 {
    0xe0 + (rand * 8.0).floor() as i32
}

/// Sparks counts: light-killed 30, repair 10.
pub const SPARKS_LIGHT_KILLED: i32 = 30;
pub const SPARKS_REPAIR: i32 = 10;

/// Alarm gate: `spawnflags & 1` cancels (`alarm`).
pub fn alarm_cancelled(spawnflags: i32) -> bool {
    (spawnflags & 1) != 0
}

/// Alarm sound (`misc/alarm.wav`, vol 10, channel 1, atten 3) + interval 1.
pub const ALARM_SOUND: &str = "misc/alarm.wav";
pub const ALARM_INTERVAL: f64 = 1.0;
pub const ALARM_VOLUME: f64 = 10.0;

/// Rotating-light effects bit (0x800000).
pub const LIGHT_EFFECT_BIT: i32 = 0x800000;
/// Rotating-light health default 10, speed default 32.
pub const LIGHT_HEALTH_DEFAULT: i32 = 10;
pub const LIGHT_SPEED_DEFAULT: f64 = 32.0;
/// Rotating-light model.
pub const LIGHT_MODEL: &str = "models/objects/light/tris.md2";

/// Light use: flag1 on -> clear flag1 + set effects (schedule alarm 0.1
/// if flag2), else set flag1 + clear effects. Returns next flags/effects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LightUseNext {
    pub spawnflags: i32,
    pub effects: i32,
    pub schedule_alarm: bool,
}

/// Light use state step (`lightUse`).
pub fn light_use_next(spawnflags: i32, effects: i32) -> LightUseNext {
    if (spawnflags & 1) != 0 {
        LightUseNext {
            spawnflags: spawnflags & !1,
            effects: effects | LIGHT_EFFECT_BIT,
            schedule_alarm: (spawnflags & 2) != 0,
        }
    } else {
        LightUseNext {
            spawnflags: spawnflags | 1,
            effects: effects & !LIGHT_EFFECT_BIT,
            schedule_alarm: false,
        }
    }
}

/// Light killed: sparks 30, clear 0x800000, `use` null.
pub fn light_killed_effects(effects: i32) -> i32 {
    effects & !LIGHT_EFFECT_BIT
}

/// Repair object: health cap 100, repair delay default 1, spawns
/// `object_repair_sparks` after 1s (`spawn`).
pub const REPAIR_HEALTH_CAP: f64 = 100.0;
pub const REPAIR_DELAY_DEFAULT: f64 = 1.0;
pub const REPAIR_HEALTH: f64 = 100.0;
/// Repair fx tick: health <=100 -> +1, else sparks. Reschedules `delay`.
pub fn repair_fx_health(health: f64) -> Option<f64> {
    if health <= REPAIR_HEALTH_CAP {
        Some(health + 1.0)
    } else {
        None
    }
}
/// Repair sparks gate (`g_xatrix_func.cpp:148`: stops sparks when `health <= 0`).
pub fn repair_sparks_dead(health: f64) -> bool {
    health <= 0.0
}
/// Repair dead reschedule: `schedule 0.1 -> repairFx` when live.
pub const REPAIR_DEAD_INTERVAL: f64 = 0.1;

/// Ambience (`misc_amb4`, `g_xatrix_misc.cpp:125`): `world/amb4.wav` vol 1 + interval 2.7.
pub const AMBIENCE_SOUND: &str = "world/amb4.wav";
pub const AMBIENCE_INTERVAL: f64 = 2.7;
pub const AMBIENCE_VOLUME: f64 = 1.0;

/// Viper missile (`misc_viper_missile`): damage default 250, model
/// `models/objects/bomb/tris.md2`, bounds -8..8, muzzleflash 57,
/// rocket speed 500, radius damage+20.
pub const MISSILE_DAMAGE_DEFAULT: i32 = 250;
pub const MISSILE_MODEL: &str = "models/objects/bomb/tris.md2";
pub const MISSILE_SPEED: f64 = 500.0;
pub const MISSILE_FLASH: i32 = 57;
/// Missile bounds.
pub const MISSILE_BOUNDS: [[f64; 3]; 2] = [[-8.0, -8.0, -8.0], [8.0, 8.0, 8.0]];
/// Missile damage default (`damage ||= 250`).
pub fn missile_damage(damage: i32) -> i32 {
    if damage != 0 {
        damage
    } else {
        MISSILE_DAMAGE_DEFAULT
    }
}
/// Missile direction: normalize(target - origin).
pub fn missile_direction(origin: [f64; 3], target: [f64; 3]) -> [f64; 3] {
    vnorm(vsub(target, origin))
}

/// Nuke (`misc_nuke`, `g_xatrix_misc.cpp:138-143`): invokes `target_killplayers_use`
/// (`MOD_TELEFRAG = 21` + `DAMAGE_NO_PROTECTION = 32` against all PVS-visible damageable entities).
pub const NUKE_DAMAGE: f64 = 100000.0;
pub const NUKE_MOD: i32 = 21;
pub const NUKE_TYPE: i32 = 0;

/// Transport / crashviper models.
pub const TRANSPORT_MODEL: &str = "models/objects/ship/tris.md2";
pub const CRASHVIPER_MODEL: &str = "models/ships/bigviper/tris.md2";

/// MAL laser (`target_mal_laser`): reuses `target_laser` kernels,
/// damage default 5, delay/wait 0.1, width 16/4, render 0xa0, skin by
/// color flag, `malThink` period `wait + 0.1` and `malOn` period
/// `wait + delay`.
pub const MAL_DAMAGE_DEFAULT: i32 = 5;
pub const MAL_DELAY_DEFAULT: f64 = 0.1;
pub const MAL_WAIT_DEFAULT: f64 = 0.1;
pub const MAL_RENDER_FLAGS: i32 = 0xa0;

/// MAL frame (`laser_width`).
pub fn mal_frame(spawnflags: i32) -> i32 {
    tl::laser_width(spawnflags)
}
/// MAL skin (`laser_skin`).
pub fn mal_skin(spawnflags: i32) -> i32 {
    tl::laser_skin(spawnflags)
}
/// MAL damage default.
pub fn mal_damage(damage: i32) -> i32 {
    if damage != 0 {
        damage
    } else {
        MAL_DAMAGE_DEFAULT
    }
}
/// MAL delay default.
pub fn mal_delay(delay: f64) -> f64 {
    if delay == 0.0 {
        MAL_DELAY_DEFAULT
    } else {
        delay
    }
}
/// MAL wait default.
pub fn mal_wait(wait: f64) -> f64 {
    if wait == 0.0 {
        MAL_WAIT_DEFAULT
    } else {
        wait
    }
}
/// MAL think period (`wait + 0.1`).
pub fn mal_think_period(wait: f64) -> f64 {
    wait + 0.1
}
/// MAL on period (`wait + delay`).
pub fn mal_on_period(wait: f64, delay: f64) -> f64 {
    wait + delay
}
/// MAL on flags (`0x80000001`).
pub fn mal_on_flags(spawnflags: i32) -> i32 {
    spawnflags | 0x80000000u32 as i32 | 1
}
/// MAL off flags (`& ~1`).
pub fn mal_off_flags(spawnflags: i32) -> i32 {
    spawnflags & !1
}
/// MAL track flag (`spawnflags |= 0x80000000` in `malThink`).
pub fn mal_track_flags(spawnflags: i32) -> i32 {
    spawnflags | 0x80000000u32 as i32
}
/// MAL use toggle: flag1 set -> off, else on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MalNext {
    Off,
    On,
}
/// Decision for `malUse`.
pub fn mal_use_next(spawnflags: i32) -> MalNext {
    if (spawnflags & 1) != 0 {
        MalNext::Off
    } else {
        MalNext::On
    }
}
/// MAL bounds (`LASER_BOUNDS`).
pub const MAL_BOUNDS: [[f64; 3]; 2] = [[-8.0, -8.0, -8.0], [8.0, 8.0, 8.0]];
/// MAL laser mask/range (shared with `target_laser`).
pub const MAL_MASK: i64 = tl::LASER_MASK;
pub const MAL_RANGE: f64 = tl::LASER_RANGE;

/// Nuke-core model (`models/objects/core/tris.md2`).
pub const NUKE_CORE_MODEL: &str = "models/objects/core/tris.md2";

/// Xatrix spawn repair: classname rewrite to `object_repair`.
pub const REPAIR_CLASSNAME: &str = "object_repair";

// ---------------------------------------------------------------------------
// Movedir helper (`movedir` reuse for teleport/steam/mal setup).
// ---------------------------------------------------------------------------

/// `movedir` seam: delegate to `q2_entities::movedir` (native forward).
pub fn live_movedir(angles: [f64; 3]) -> [f64; 3] {
    q2_entities::movedir(angles)
}

/// Live-move helper: same as `movedir` but zero when angles are zero
/// (spawn clears angles after capturing movedir).
pub fn live_movedir_zero(angles: [f64; 3]) -> [f64; 3] {
    if angles == [0.0, 0.0, 0.0] {
        [0.0, 0.0, 0.0]
    } else {
        q2_entities::movedir(angles)
    }
}

// ---------------------------------------------------------------------------
// Spawn outcome helpers (`Q2*::spawn` setup arms without host writes).
// Each returns the pure fields the host stamps.
// ---------------------------------------------------------------------------

/// Plat2 spawn setup outcome (`spawnPlatform`).
#[derive(Clone, Debug, PartialEq)]
pub struct Plat2Spawn {
    pub top: [f64; 3],
    pub bottom: [f64; 3],
    pub style: i32,
    pub speed: f64,
    pub accel: f64,
    pub decel: f64,
    pub damage: i32,
    pub uses_activate: bool,
    pub starts_bottom: bool,
}

/// Build a plat2 spawn plan.
pub fn plat2_spawn(
    origin: [f64; 3],
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    lip_field: f64,
    height_field: f64,
    speed: f64,
    accel: f64,
    decel: f64,
    damage: i32,
    has_targetname: bool,
    rerelease: bool,
    spawnflags: i32,
    deathmatch: bool,
) -> Plat2Spawn {
    let height = plat2_height(height_field, bounds_max[2], bounds_min[2]);
    let (top, bottom) = plat2_top_bottom(origin, height, lip_field);
    let (sp, ac, dc) = plat2_spawn_rates(speed, accel, decel, deathmatch);
    let uses_activate = plat2_spawn_uses_activate(has_targetname, rerelease, spawnflags);
    // Anonymous plat starts at bottom unless flag 4 (spawnPlatform tail).
    let starts_bottom = !uses_activate && (spawnflags & 4) == 0;
    let style = if starts_bottom { 1 } else { 0 };
    // Anonymous platforms without activate move to pos2 immediately.
    // Named platforms start at top (style 0, no move).
    let style = if uses_activate { 0 } else { style };
    Plat2Spawn {
        top,
        bottom,
        style,
        speed: sp,
        accel: ac,
        decel: dc,
        damage: plat2_damage(damage),
        uses_activate,
        starts_bottom: style == 1,
    }
}

/// Secret spawn plan (`spawnSecret`).
#[derive(Clone, Debug, PartialEq)]
pub struct SecretSpawn {
    pub pos1: [f64; 3],
    pub pos2: [f64; 3],
    pub home: [f64; 3],
    pub valid_yaw: bool,
    pub shootable: bool,
    pub damage: i32,
    pub wait: f64,
    pub speed: f64,
    pub accel: f64,
    pub decel: f64,
}

/// Build a secret spawn plan.
pub fn secret_spawn(
    origin: [f64; 3],
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    yaw: f64,
    spawnflags: i32,
    damage: i32,
    wait: f64,
    has_targetname: bool,
) -> SecretSpawn {
    let valid = secret_yaw_valid(yaw);
    let (pos1, pos2, home) = secret_stops(origin, bounds_min, bounds_max, yaw, spawnflags);
    let (speed, accel, decel) = secret_rates();
    SecretSpawn {
        pos1,
        pos2,
        home,
        valid_yaw: valid,
        shootable: secret_shootable(has_targetname, spawnflags),
        damage: secret_damage(damage),
        wait: secret_wait(wait),
        speed,
        accel,
        decel,
    }
}

/// Force-wall spawn plan (`spawnForceWall`).
#[derive(Clone, Debug, PartialEq)]
pub struct ForceWallSpawn {
    pub start: [f64; 3],
    pub end: [f64; 3],
    pub color: i32,
    pub on: bool,
}

/// Build a force-wall spawn plan.
pub fn force_wall_spawn(
    origin: [f64; 3],
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    style: i32,
    spawnflags: i32,
) -> ForceWallSpawn {
    let (start, end) = force_wall_endpoints(origin, bounds_min, bounds_max);
    ForceWallSpawn {
        start,
        end,
        color: force_wall_color(style),
        on: force_wall_spawn_on(spawnflags),
    }
}

/// Teleport spawn plan (`trigger_teleport`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TeleportSpawn {
    pub delay: i32,
    pub has_use: bool,
}

/// Build a teleport spawn plan.
pub fn teleport_spawn(has_targetname: bool, spawnflags: i32, wait: f64) -> (TeleportSpawn, f64) {
    let delay = teleport_initial_delay(has_targetname, spawnflags);
    let wait = if wait == 0.0 { 0.2 } else { wait };
    (
        TeleportSpawn {
            delay,
            has_use: has_targetname,
        },
        wait,
    )
}

/// Disguise spawn solid (`trigger_disguise`).
pub fn disguise_spawn_solid(spawnflags: i32) -> &'static str {
    if (spawnflags & 2) != 0 {
        "trigger"
    } else {
        "none"
    }
}

/// Steam spawn plan (`target_steam`).
#[derive(Clone, Debug, PartialEq)]
pub struct SteamSpawn {
    pub count: i32,
    pub speed: f64,
    pub style: i32,
    pub wait_ms: f64,
    pub scheduled: bool,
}

/// Build a steam spawn plan.
pub fn steam_spawn(count: i32, speed: f64, sounds: i32, wait: f64, has_target: bool) -> SteamSpawn {
    let scheduled = has_target;
    SteamSpawn {
        count: steam_count(count),
        speed: steam_speed(speed),
        style: steam_style(sounds),
        wait_ms: steam_wait_ms(wait),
        scheduled,
    }
}

/// Blacklight/orb spawn plan (`target_blacklight` / `target_orb`).
#[derive(Clone, Debug, PartialEq)]
pub struct OrbSpawn {
    pub model: &'static str,
    pub effects: i32,
    pub frame: i32,
    pub scale: f64,
    pub skin: i32,
    pub removed: bool,
}

/// Build an orb/blacklight spawn plan.
pub fn orb_spawn(is_orb: bool, effects: i32, deathmatch: bool) -> OrbSpawn {
    OrbSpawn {
        model: BLACKLIGHT_MODEL,
        effects: orb_effects(is_orb, effects),
        frame: orb_frame(is_orb),
        scale: orb_scale(is_orb),
        skin: orb_skin(is_orb),
        removed: orb_removed(deathmatch),
    }
}

/// Rotating-light spawn plan (`rotating_light`).
#[derive(Clone, Debug, PartialEq)]
pub struct LightSpawn {
    pub health: i32,
    pub speed: f64,
    pub effects: i32,
}

/// Build a rotating-light spawn plan.
pub fn light_spawn(health_field: f64, speed: f64, spawnflags: i32, effects: i32) -> LightSpawn {
    let health = if health_field == 0.0 {
        LIGHT_HEALTH_DEFAULT
    } else {
        health_field as i32
    };
    let speed = if speed == 0.0 {
        LIGHT_SPEED_DEFAULT
    } else {
        speed
    };
    let effects = if (spawnflags & 1) != 0 {
        effects & !LIGHT_EFFECT_BIT
    } else {
        effects | LIGHT_EFFECT_BIT
    };
    LightSpawn {
        health,
        speed,
        effects,
    }
}

/// Repair spawn plan (`func_object_repair` -> `object_repair`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RepairSpawn {
    pub delay: f64,
    pub health: f64,
}

/// Build a repair spawn plan.
pub fn repair_spawn(delay: f64) -> RepairSpawn {
    RepairSpawn {
        delay: if delay == 0.0 {
            REPAIR_DELAY_DEFAULT
        } else {
            delay
        },
        health: REPAIR_HEALTH,
    }
}

/// Missile spawn plan (`misc_viper_missile`).
#[derive(Clone, Debug, PartialEq)]
pub struct MissileSpawn {
    pub damage: i32,
    pub model: &'static str,
    pub bounds: [[f64; 3]; 2],
}

/// Build a missile spawn plan.
pub fn missile_spawn(damage: i32) -> MissileSpawn {
    MissileSpawn {
        damage: missile_damage(damage),
        model: MISSILE_MODEL,
        bounds: MISSILE_BOUNDS,
    }
}

/// MAL spawn plan (`target_mal_laser`).
#[derive(Clone, Debug, PartialEq)]
pub struct MalSpawn {
    pub frame: i32,
    pub skin: i32,
    pub damage: i32,
    pub delay: f64,
    pub wait: f64,
    pub render_flags: i32,
}

/// Build a MAL spawn plan.
pub fn mal_spawn(spawnflags: i32, damage: i32, delay: f64, wait: f64) -> MalSpawn {
    MalSpawn {
        frame: mal_frame(spawnflags),
        skin: mal_skin(spawnflags),
        damage: mal_damage(damage),
        delay: mal_delay(delay),
        wait: mal_wait(wait),
        render_flags: MAL_RENDER_FLAGS,
    }
}

// ---------------------------------------------------------------------------
// Shared live helpers used by hosts.
// ---------------------------------------------------------------------------

/// Whether two vectors are exactly equal (TS uses `direction !== movedir`
/// per-component check in `q2TargetLaserThink`).
pub fn vec_equal(a: [f64; 3], b: [f64; 3]) -> bool {
    a[0] == b[0] && a[1] == b[1] && a[2] == b[2]
}

/// Damageable-or-laser-immune gate (`q2TargetLaserThink` damage arm).
pub fn laser_hits(can_take_damage: bool, immune: bool) -> bool {
    can_take_damage && !immune
}

/// Sight trace expectation (`sight` helper): straight LOS is `fraction == 1`.
pub fn sight_clear(fraction: f64) -> bool {
    fraction == 1.0
}

/// Killbox trace mask (`killQ2Box` 0x2010003).
pub const KILLBOX_MASK: i32 = 0x2010003;

/// Crush obstacle damage type (`platBlocked`/`secretBlocked`): 20.
pub const CRUSH_MOD: i32 = 20;
/// Crush obstacle instant kill damage (100000).
pub const CRUSH_KILL_DAMAGE: f64 = 100000.0;

// ---------------------------------------------------------------------------
// Live execution layer: spawn/think/use/touch/die/blocked orchestration.
// Port of the method bodies of `Q2RogueMovers` (`movers.ts`),
// `Q2RogueEntities` (`rogue.ts`), `Q2XatrixEntities` (`xatrix.ts`)
// and the `Q2MissionPackEntities` composition in `index.ts`, built on
// top of the pure kernels above. Follows the `q2_base_entities_live`
// live pattern: a `MissionPackEntitiesLiveHost` trait seam plus
// per-source live structs and one aggregate `MissionPackEntitiesLive`
// whose dispatch routes by callback name.
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Host seam (`Q2GameServices` + `Q2MissionPackEntityHooks`).
// ---------------------------------------------------------------------------

/// Director/world seam for the missionpack live layer. Mirrors
/// `Q2GameServices` (`move`/`solid`/`motion`/`show`/`schedule`/`cancel`/
/// `remove`/`damage`/`sound`/`emit`/`useTargets`/`targets`/`create`/
/// `link`/`unlink`) and the `Q2MissionPackEntityHooks` (`linear.moveTo`,
/// `weapons.fireRocket`, `projectiles.spawnBadArea`,
/// `movers.spawnTrain`, `teleportPlayer`, `targetAnger`, `emit`).
/// All queries default to inert values and all mutations to no-ops so
/// in-crate hosts compile; a real host overrides what it executes.
///
/// HOST REMAINDER (never faked here): world trace (`sight`, `kill_box`,
/// `laser_think_step`), linear-motion integration behind `move_to`,
/// `bad_area` spawning, train mover logic, monster `targetAnger` AI,
/// rocket projectile creation, and player teleport mechanics. The host
/// passes trace outcomes in as booleans and performs the effect.
pub trait MissionPackEntitiesLiveHost {
    /// Host clock (`host.now()`).
    fn now(&self) -> f64 {
        0.0
    }
    /// Host frame delta (`host.frameSeconds()`, laser reschedule).
    fn frame_seconds(&self) -> f64 {
        0.1
    }
    /// Host random (`host.random()`).
    fn random(&mut self) -> f64 {
        0.5
    }
    /// Entity is player (`host.isPlayer`).
    fn is_player(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> bool {
        false
    }
    /// Entity is monster (`host.isMonster`).
    fn is_monster(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> bool {
        false
    }
    /// Actor still live (`host.actors.isLive`).
    fn is_live(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> bool {
        true
    }
    /// Combat health (`host.combat.read(actor)?.health`).
    fn health(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> f64 {
        0.0
    }
    /// Combat `canTakeDamage` (`host.combat.read(actor)?.canTakeDamage`).
    fn can_take_damage(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> bool {
        false
    }
    /// Entity `maxHealth`.
    fn max_health(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> f64 {
        0.0
    }
    /// Body exists (`host.bodies.read(actor) !== null`).
    fn has_body(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> bool {
        true
    }
    /// Live entity exists (`game.entity(actor) !== null`).
    fn has_entity(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> bool {
        true
    }
    /// Combat entry exists (`host.combat.read(actor) !== null`).
    fn has_combat(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> bool {
        true
    }
    /// Body origin (`game.body(entity).origin`).
    fn body_origin(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    /// Body angles (`game.body(entity).angles`).
    fn body_angles(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    /// Body local bounds (`game.body(entity).bounds` min/max).
    fn body_bounds(
        &self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
    ) -> ([f64; 3], [f64; 3]) {
        ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0])
    }
    /// Entity classname (`entity.classname`).
    fn classname(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> Option<String> {
        None
    }
    /// Entity `spawnflags`.
    fn spawnflags(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> i32 {
        0
    }
    /// Entity `flags`.
    fn flags(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> i32 {
        0
    }
    /// Entity `damage`.
    fn damage_field(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> i32 {
        0
    }
    /// Entity `style`.
    fn style_of(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> i32 {
        0
    }
    /// Entity `count`.
    fn count_of(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> i32 {
        0
    }
    /// Entity `timestamp`.
    fn timestamp_of(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> f64 {
        0.0
    }
    /// Entity `speed`.
    fn speed_of(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> f64 {
        0.0
    }
    /// Entity `accel`.
    fn accel_of(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> f64 {
        0.0
    }
    /// Entity `decel`.
    fn decel_of(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> f64 {
        0.0
    }
    /// Entity `wait`.
    fn wait_of(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> f64 {
        0.0
    }
    /// Entity `delay`.
    fn delay_of(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> f64 {
        0.0
    }
    /// Entity `target` (`entity.target` string).
    fn target_of(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> String {
        String::new()
    }
    /// Entity `targetname` (`entity.targetname` string).
    fn targetname_of(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> String {
        String::new()
    }
    /// Entity `killtarget` (`entity.killtarget` string).
    fn killtarget_of(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> String {
        String::new()
    }
    /// Entity `message` (`entity.message` string).
    fn message_of(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> String {
        String::new()
    }
    /// Entity `movedir`.
    fn movedir_of(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    /// Entity `pos1`.
    fn pos1_of(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    /// Entity `pos2`.
    fn pos2_of(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    /// Entity `enemy` link (`entity.enemy`).
    fn enemy_of(
        &self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
    ) -> Option<crate::q2_monster_checkpoint::SavedActorId> {
        None
    }
    /// Entity `owner` link (`entity.owner`, `bad_area` ownership).
    fn owner_of(
        &self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
    ) -> Option<crate::q2_monster_checkpoint::SavedActorId> {
        None
    }
    /// Entity `teamChain` link (`entity.teamChain`, secret chain).
    fn team_chain_of(
        &self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
    ) -> Option<crate::q2_monster_checkpoint::SavedActorId> {
        None
    }
    /// Entity `teamMaster` link (`entity.teamMaster`, secret master).
    fn team_master_of(
        &self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
    ) -> Option<crate::q2_monster_checkpoint::SavedActorId> {
        None
    }
    /// Solid type is `none` (`entity.solid === "none"`).
    fn solid_is_none(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> bool {
        false
    }
    /// Entity has a `use` callback (`entity.use !== null`, anger loop gate).
    fn has_use(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> bool {
        false
    }
    /// Entity `serverFlags`.
    fn server_flags_of(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> i32 {
        0
    }
    /// Spawn float field (`numberField(entity.spawn, key)`).
    fn spawn_float(&self, _actor: crate::q2_monster_checkpoint::SavedActorId, _key: &str) -> f64 {
        0.0
    }
    /// Spawn integer field (`integerField(entity.spawn, key)`).
    fn spawn_int(&self, _actor: crate::q2_monster_checkpoint::SavedActorId, _key: &str) -> i32 {
        0
    }
    /// Resolved targets (`game.targets(targetname)`; first entry wins).
    fn targets(&self, _targetname: &str) -> Vec<crate::q2_monster_checkpoint::SavedActorId> {
        Vec::new()
    }
    /// All live entity actors (`game.entities.values()` iteration).
    fn all_actors(&self) -> Vec<crate::q2_monster_checkpoint::SavedActorId> {
        Vec::new()
    }
    /// All player actors (`game.host.players()` iteration).
    fn players(&self) -> Vec<crate::q2_monster_checkpoint::SavedActorId> {
        Vec::new()
    }
    /// `plat2_trigger` whose touch is `Touch_Plat_Center2` and enemy is
    /// the platform (`platUse` trigger search).
    fn find_plat_trigger(
        &self,
        _platform: crate::q2_monster_checkpoint::SavedActorId,
    ) -> Option<crate::q2_monster_checkpoint::SavedActorId> {
        None
    }
    /// Options edition is rerelease (`game.options.edition`).
    fn edition_rerelease(&self) -> bool {
        false
    }
    /// Options mode is deathmatch (`game.options.mode`).
    fn deathmatch(&self) -> bool {
        false
    }
    /// LOS check (`sight(game, from, target)`); host runs the trace.
    fn sight(
        &self,
        _from: crate::q2_monster_checkpoint::SavedActorId,
        _target: crate::q2_monster_checkpoint::SavedActorId,
    ) -> bool {
        false
    }
    /// `killQ2Box(entity, game)`; host runs the trace loop.
    fn kill_box(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> bool {
        true
    }
    /// One-shot sound (`game.sound(entity, path, ...)`).
    fn sound(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _path: &str) {}
    /// Entity `sound` field (`entity.sound = loop path`).
    fn set_sound(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _path: &str) {}
    /// Loop-sound event (`host.emit({ kind: "sound", ..., loop })`).
    fn emit_loop_sound(
        &mut self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
        _origin: [f64; 3],
        _path: &str,
        _start: bool,
    ) {
    }
    /// Schedule a think (`game.schedule(entity, delay, think)`).
    fn schedule(
        &mut self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
        _think: &str,
        _delay: f64,
    ) {
    }
    /// Cancel the pending think (`game.cancel(entity)`).
    fn cancel(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId) {}
    /// Linear move (`hooks.movers.linear.moveTo(entity, game, dest, done)`).
    fn move_to(
        &mut self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
        _dest: [f64; 3],
        _done: &str,
    ) {
    }
    /// Fire `use` targets (`game.useTargets(entity, activator)`).
    fn use_targets(
        &mut self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
        _activator: Option<crate::q2_monster_checkpoint::SavedActorId>,
    ) {
    }
    /// Remove an entity (`game.remove(entity)`).
    fn remove(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId) {}
    /// Direct damage (`game.damage(target, inflictor, attacker, amount,
    /// knockback, dir, point, normal, meansOfDeath, flags, weapon)`).
    /// The directional/point/normal/knockback/weapon parts are host-kept;
    /// `means` is `meansOfDeath`. Use `damage_flagged` when TS passes
    /// damage flags.
    fn damage(
        &mut self,
        _target: crate::q2_monster_checkpoint::SavedActorId,
        _inflictor: crate::q2_monster_checkpoint::SavedActorId,
        _attacker: crate::q2_monster_checkpoint::SavedActorId,
        _amount: i32,
        _means: i32,
    ) {
    }
    /// Damage with flags (`game.damage(..., flags)`); defaults to plain.
    fn damage_flagged(
        &mut self,
        target: crate::q2_monster_checkpoint::SavedActorId,
        inflictor: crate::q2_monster_checkpoint::SavedActorId,
        attacker: crate::q2_monster_checkpoint::SavedActorId,
        amount: i32,
        means: i32,
        _flags: i32,
    ) {
        self.damage(target, inflictor, attacker, amount, means);
    }
    /// Create a trigger entity (`game.create(classname)`).
    fn create_trigger(
        &mut self,
        _classname: &str,
    ) -> Option<crate::q2_monster_checkpoint::SavedActorId> {
        None
    }
    /// Solid type (`game.solid(entity, solid)`).
    fn set_solid(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _solid: &str) {}
    /// Motion kind (`game.motion(entity, kind)`).
    fn set_motion(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _kind: &str) {}
    /// Visibility (`entity.visible`).
    fn set_visible(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _visible: bool) {}
    /// Presentation refresh (`game.show(entity)`).
    fn show(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId) {}
    /// Move origin (`game.move(entity, { origin })`).
    fn set_origin(
        &mut self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
        _origin: [f64; 3],
    ) {
    }
    /// Move velocity (`game.move(entity, { velocity })`).
    fn set_velocity(
        &mut self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
        _velocity: [f64; 3],
    ) {
    }
    /// Move angles (`game.move(entity, { angles })`).
    fn set_angles(
        &mut self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
        _angles: [f64; 3],
    ) {
    }
    /// Move bounds (`game.move(entity, { bounds })`).
    fn set_bounds(
        &mut self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
        _min: [f64; 3],
        _max: [f64; 3],
    ) {
    }
    /// Entity `frame`.
    fn set_frame(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _frame: i32) {}
    /// Entity `effects`.
    fn set_effects(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _effects: i32) {}
    /// Entity `renderFlags`.
    fn set_render_flags(
        &mut self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
        _flags: i32,
    ) {
    }
    /// Entity `skin`.
    fn set_skin(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _skin: i32) {}
    /// Entity `model`.
    fn set_model(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _model: &str) {}
    /// Entity `classname` rewrite (`func_object_repair` -> `object_repair`).
    fn set_classname(
        &mut self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
        _classname: &str,
    ) {
    }
    /// Entity `spawnflags`.
    fn set_spawnflags(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _flags: i32) {}
    /// Entity `flags`.
    fn set_flags(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _flags: i32) {}
    /// Entity `style`.
    fn set_style(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _style: i32) {}
    /// Entity `count`.
    fn set_count(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _count: i32) {}
    /// Entity `timestamp`.
    fn set_timestamp(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _ts: f64) {}
    /// Entity `speed`.
    fn set_speed(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _speed: f64) {}
    /// Entity `accel`.
    fn set_accel(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _accel: f64) {}
    /// Entity `decel`.
    fn set_decel(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _decel: f64) {}
    /// Entity `wait`.
    fn set_wait(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _wait: f64) {}
    /// Entity `delay`.
    fn set_delay(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _delay: f64) {}
    /// Entity `damage`.
    fn set_damage(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _damage: i32) {}
    /// Entity `movedir`.
    fn set_movedir(
        &mut self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
        _movedir: [f64; 3],
    ) {
    }
    /// Entity `pos1`.
    fn set_pos1(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _pos: [f64; 3]) {}
    /// Entity `pos2`.
    fn set_pos2(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _pos: [f64; 3]) {}
    /// Entity `enemy` link.
    fn set_enemy(
        &mut self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
        _enemy: Option<crate::q2_monster_checkpoint::SavedActorId>,
    ) {
    }
    /// Entity `activator`.
    fn set_activator(
        &mut self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
        _activator: Option<crate::q2_monster_checkpoint::SavedActorId>,
    ) {
    }
    /// Entity `serverFlags`.
    fn set_server_flags(
        &mut self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
        _flags: i32,
    ) {
    }
    /// Combat health (`host.combat.setHealth`).
    fn set_health(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _health: f64) {}
    /// Combat `canTakeDamage` (`host.combat.setTraits`).
    fn set_can_take_damage(
        &mut self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
        _can: bool,
    ) {
    }
    /// Combat create (`host.combat.create` with plain-none armor).
    fn create_combat(
        &mut self,
        actor: crate::q2_monster_checkpoint::SavedActorId,
        health: f64,
        can_take_damage: bool,
    ) {
        self.set_health(actor, health);
        self.set_can_take_damage(actor, can_take_damage);
    }
    /// Entity `use` callback handle.
    fn set_use(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _use: Option<&str>) {}
    /// Entity `touch` callback handle.
    fn set_touch(
        &mut self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
        _touch: Option<&str>,
    ) {
    }
    /// Entity `die` callback handle.
    fn set_die(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _die: Option<&str>) {}
    /// Entity `blocked` callback handle.
    fn set_blocked(
        &mut self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
        _blocked: Option<&str>,
    ) {
    }
    /// Diagnostic log (`host.diagnostic`).
    fn diagnostic(&mut self, _msg: String) {}
    /// Unlink body (`host.bodies.unlink`).
    fn unlink(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId) {}
    /// Relink body (`game.link`).
    fn link(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId) {}
    /// Spawn a `bad_area` volume (`hooks.projectiles.spawnBadArea`).
    fn spawn_bad_area(
        &mut self,
        _min: [f64; 3],
        _max: [f64; 3],
        _owner: crate::q2_monster_checkpoint::SavedActorId,
    ) {
    }
    /// Remove `bad_area` volumes owned by the platform (`plat2_hit`).
    fn remove_bad_areas(&mut self, _owner: crate::q2_monster_checkpoint::SavedActorId) {}
    /// Train mover body (`hooks.movers.spawnTrain`).
    fn spawn_train(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId) {}
    /// Player teleport hook (`hooks.teleportPlayer`).
    fn teleport_player(
        &mut self,
        _player: crate::q2_monster_checkpoint::SavedActorId,
        _origin: [f64; 3],
        _angles: [f64; 3],
    ) {
    }
    /// Monster anger hook (`hooks.targetAnger`).
    fn target_anger(
        &mut self,
        _monster: crate::q2_monster_checkpoint::SavedActorId,
        _target: crate::q2_monster_checkpoint::SavedActorId,
    ) {
    }
    /// Viper rocket (`hooks.weapons.fireRocket`); `radius` is the
    /// blast radius, `radius_damage` the inner damage.
    fn fire_rocket(
        &mut self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
        _origin: [f64; 3],
        _direction: [f64; 3],
        _damage: i32,
        _speed: f64,
        _radius: f64,
        _radius_damage: f64,
    ) {
    }
    /// `explode` (`effect explosion1` + remove).
    fn explode(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId) {}
    /// Generic effect (`host.emit({ kind: "effect", ... })`).
    fn emit_effect(
        &mut self,
        _effect: &str,
        _origin: [f64; 3],
        _direction: [f64; 3],
        _count: i32,
        _color: i32,
    ) {
    }
    /// Steam event (`hooks.emit({ kind: "steam", ... })`).
    fn emit_steam(&mut self, _event: SteamEmit) {}
    /// Force-wall event (`hooks.emit({ kind: "force-wall", ... })`).
    fn emit_force_wall(&mut self, _event: ForceWallEmit) {}
    /// Beam event (`host.emit({ kind: "beam", ... })`).
    fn emit_beam(
        &mut self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
        _start: [f64; 3],
        _end: [f64; 3],
        _width: i32,
        _color: i32,
        _visible: bool,
    ) {
    }
    /// Centerprint (`host.emit({ kind: "centerprint", ... })`).
    fn emit_centerprint(
        &mut self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
        _text: &str,
    ) {
    }
    /// Entity event (`host.emit({ kind: "entity-event", event })`).
    fn emit_entity_event(
        &mut self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
        _event: i32,
    ) {
    }
    /// Muzzleflash (`host.emit({ kind: "monster-muzzleflash", ... })`).
    fn emit_muzzleflash(
        &mut self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
        _flash: i32,
        _origin: [f64; 3],
        _direction: [f64; 3],
    ) {
    }
    /// `q2TargetLaserThink` step for the MAL laser; host runs the trace
    /// loop over the `q2_targets_live` pure kernels.
    fn laser_think_step(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId) {}
    /// Entity `maxHealth` field (`entity.maxHealth = ...`).
    fn set_max_health(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _health: f64) {
    }
    /// Entity `visible` field (`entity.visible`).
    fn visible_of(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> bool {
        true
    }
    /// Entity `effects` word (`entity.effects`).
    fn effects_of(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> i32 {
        0
    }
    /// Entity `renderFlags` (`entity.renderFlags`).
    fn render_flags_of(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> i32 {
        0
    }
    /// Entity `frame` (`entity.frame`).
    fn frame_of(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> i32 {
        0
    }
    /// Entity `skin` (`entity.skin`).
    fn skin_of(&self, _actor: crate::q2_monster_checkpoint::SavedActorId) -> i32 {
        0
    }
    /// Entity `activator` (`entity.activator`).
    fn activator_of(
        &self,
        _actor: crate::q2_monster_checkpoint::SavedActorId,
    ) -> Option<crate::q2_monster_checkpoint::SavedActorId> {
        None
    }
    /// Set entity scale (`ent->s.scale`).
    fn set_scale(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _scale: f64) {}
    /// Set entity skin (`ent->s.skinnum`).
    fn set_skin_num(&mut self, _actor: crate::q2_monster_checkpoint::SavedActorId, _skin: i32) {}
}

type SavedActorId = crate::q2_monster_checkpoint::SavedActorId;

// ---------------------------------------------------------------------------
// Rogue movers live (`movers.ts`, `Q2RogueMovers`).
// ---------------------------------------------------------------------------

/// Live rogue-mover state. Stateless (all state lives on the entity
/// table via the host); kept as a struct for sibling-style dispatch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RogueMoversLive;

impl RogueMoversLive {
    /// Empty live state.
    pub fn new() -> Self {
        Self
    }

    /// `sound(entity, game, start)`: flag-1024 mutes; one-shot
    /// start/end sound, loop field, and loop event.
    pub fn plat_sound(
        &mut self,
        actor: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
        start: bool,
    ) {
        if plat2_sound_muted(host.flags(actor)) {
            return;
        }
        let (shot, loop_field) = plat2_sound_paths(start);
        host.sound(actor, shot);
        host.set_sound(actor, loop_field);
        // The loop event always carries the mid path (TS `emit` literal).
        host.emit_loop_sound(actor, host.body_origin(actor), "plats/pt1_mid.wav", start);
    }

    /// `platformState(entity)`: `func_plat2` endpoints + phase.
    pub fn platform_state(
        &mut self,
        actor: SavedActorId,
        host: &dyn MissionPackEntitiesLiveHost,
    ) -> Option<Plat2PlatformState> {
        let classname = host.classname(actor)?;
        plat2_platform_state(
            classname.as_str(),
            host.pos1_of(actor),
            host.pos2_of(actor),
            host.style_of(actor),
        )
    }

    /// `hit(entity, game, top)`: stop sound, style, return schedule,
    /// timestamp, bad-area clear (bottom), and use-targets firing.
    pub fn plat_hit(
        &mut self,
        actor: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
        top: bool,
    ) {
        self.plat_sound(actor, host, false);
        let now = host.now();
        let outcome = plat2_hit(
            top,
            host.count_of(actor),
            host.spawnflags(actor),
            now,
            host.deathmatch(),
        );
        host.set_style(actor, outcome.style);
        host.set_count(actor, outcome.count);
        host.set_timestamp(actor, outcome.timestamp_delta);
        if let (Some(delay), Some(think)) = (outcome.schedule_delay, outcome.return_think) {
            host.schedule(actor, think, delay);
        }
        if outcome.clears_bad_area {
            host.remove_bad_areas(actor);
        }
        host.use_targets(actor, Some(actor));
    }

    /// `plat2_go_up`: start sound, style 2, count|=2, bad-area spawn,
    /// linear move to pos1 finishing `plat2_hit_top`.
    pub fn plat_go_up(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        self.plat_sound(actor, host, true);
        host.set_style(actor, 2);
        host.set_count(actor, host.count_of(actor) | 2);
        let (bounds_min, bounds_max) = host.body_bounds(actor);
        let (area_min, area_max) = plat2_bad_area(bounds_min, bounds_max);
        host.spawn_bad_area(area_min, area_max, actor);
        host.move_to(actor, host.pos1_of(actor), "plat2_hit_top");
    }

    /// `plat2_go_down`: start sound, style 3, count|=2, linear move to
    /// pos2 finishing `plat2_hit_bottom`.
    pub fn plat_go_down(
        &mut self,
        actor: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) {
        self.plat_sound(actor, host, true);
        host.set_style(actor, 3);
        host.set_count(actor, host.count_of(actor) | 2);
        host.move_to(actor, host.pos2_of(actor), "plat2_hit_bottom");
    }

    /// `operate(trigger, actor)`: platform behind the trigger is driven
    /// by the contact actor's height.
    pub fn plat_operate(
        &mut self,
        trigger: SavedActorId,
        other: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) {
        let Some(platform) = host.enemy_of(trigger) else {
            return;
        };
        if !host.has_entity(platform) || !host.has_body(other) {
            return;
        }
        if plat2_operate_blocked(
            host.count_of(platform),
            host.timestamp_of(platform),
            host.now(),
        ) {
            return;
        }
        let origin = host.body_origin(trigger);
        let (bounds_min, bounds_max) = host.body_bounds(trigger);
        let world_min = vadd(origin, bounds_min);
        let world_max = vadd(origin, bounds_max);
        let center_z = (world_min[2] + world_max[2]) / 2.0;
        let style = host.style_of(platform);
        let other_state = plat2_other_state(
            style,
            host.spawnflags(platform),
            center_z,
            world_max[2],
            host.body_origin(other)[2],
        );
        let count = plat2_operate_count(style, other_state);
        let pause = plat2_operate_pause(host.deathmatch(), style, other_state);
        host.set_count(platform, count);
        host.set_timestamp(platform, host.now());
        host.schedule(platform, plat2_operate_next(style), pause);
    }

    /// `Touch_Plat_Center2`: living player/monster drives the platform.
    pub fn plat_touch(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) {
        if host.health(other) <= 0.0 || (!host.is_player(other) && !host.is_monster(other)) {
            return;
        }
        self.plat_operate(actor, other, host);
    }

    /// `Use_Plat2`: activator drives the platform via its center trigger.
    pub fn plat_use(
        &mut self,
        actor: SavedActorId,
        activator: Option<SavedActorId>,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) {
        let Some(activator) = activator else {
            return;
        };
        if plat2_use_blocked(host.style_of(actor), host.timestamp_of(actor), host.now()) {
            return;
        }
        if let Some(trigger) = host.find_plat_trigger(actor) {
            self.plat_operate(trigger, activator, host);
        }
    }

    /// `plat2_activate`: hand `use` to `Use_Plat2`, build the center
    /// trigger, and start down.
    pub fn plat_activate(
        &mut self,
        actor: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) {
        host.set_use(actor, Some("Use_Plat2"));
        self.plat_trigger(actor, host);
        self.plat_go_down(actor, host);
    }

    /// `trigger(entity)`: create the invisible `plat2_trigger` volume.
    pub fn plat_trigger(
        &mut self,
        actor: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) {
        let (bounds_min, bounds_max) = host.body_bounds(actor);
        let (trigger_min, trigger_max) = plat2_trigger_bounds(
            bounds_min,
            bounds_max,
            host.pos1_of(actor),
            host.pos2_of(actor),
            host.spawn_float(actor, "lip"),
            host.spawnflags(actor),
        );
        if let Some(trigger) = host.create_trigger("plat2_trigger") {
            host.set_enemy(trigger, Some(actor));
            host.set_touch(trigger, Some("Touch_Plat_Center2"));
            host.set_visible(trigger, false);
            host.set_bounds(trigger, trigger_min, trigger_max);
            host.set_solid(trigger, "trigger");
        }
    }

    /// `plat2_blocked`: crush obstruction; explode the non-person,
    /// otherwise damage and reverse like the base plat crush.
    pub fn plat_blocked(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) {
        if !host.has_body(other) {
            return;
        }
        let is_player = host.is_player(other);
        let is_monster = host.is_monster(other);
        if !is_player && !is_monster {
            host.damage(other, actor, actor, CRUSH_KILL_DAMAGE as i32, CRUSH_MOD);
            if host.has_entity(other) {
                host.explode(other);
            }
            return;
        }
        let health = host.health(other);
        let (bonus, damage) = plat2_blocked_damages(host.damage_field(actor), health);
        if bonus != 0 {
            host.damage(other, actor, actor, bonus, CRUSH_MOD);
        }
        host.damage(other, actor, actor, damage, CRUSH_MOD);
        if plat2_blocked_decision(
            is_player,
            is_monster,
            health,
            plat2_phase(host.style_of(actor)),
        ) == Plat2Blocked::Reverse
        {
            if host.style_of(actor) == 2 {
                self.plat_go_down(actor, host);
            } else if host.style_of(actor) == 3 {
                self.plat_go_up(actor, host);
            }
        }
    }

    /// `spawnPlatform`: plat2 setup plus center trigger / bottom start.
    pub fn plat_spawn(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        host.set_angles(actor, [0.0, 0.0, 0.0]);
        host.set_solid(actor, "brush");
        host.set_motion(actor, "push");
        host.set_blocked(actor, Some("plat2_blocked"));
        let origin = host.body_origin(actor);
        let (bounds_min, bounds_max) = host.body_bounds(actor);
        let plan = plat2_spawn(
            origin,
            bounds_min,
            bounds_max,
            host.spawn_float(actor, "lip"),
            host.spawn_float(actor, "height"),
            host.speed_of(actor),
            host.accel_of(actor),
            host.decel_of(actor),
            host.damage_field(actor),
            !host.targetname_of(actor).is_empty(),
            host.edition_rerelease(),
            host.spawnflags(actor),
            host.deathmatch(),
        );
        host.set_speed(actor, plan.speed);
        host.set_accel(actor, plan.accel);
        host.set_decel(actor, plan.decel);
        host.set_damage(actor, plan.damage);
        host.set_pos1(actor, plan.top);
        host.set_pos2(actor, plan.bottom);
        host.set_style(actor, 0);
        host.set_count(actor, 0);
        if plan.uses_activate {
            host.set_use(actor, Some("plat2_activate"));
        } else {
            host.set_use(actor, Some("Use_Plat2"));
            self.plat_trigger(actor, host);
            if plan.starts_bottom {
                host.set_origin(actor, plan.bottom);
                host.set_style(actor, 1);
            }
        }
        host.show(actor);
    }

    /// `fd_secret_use`: slide every `teamChain` member to `pos1`.
    pub fn secret_use(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        if (host.flags(actor) & 1024) != 0 {
            return;
        }
        let mut member = Some(actor);
        while let Some(cur) = member {
            host.move_to(cur, host.pos1_of(cur), "fd_secret_move1");
            member = match host.team_chain_of(cur) {
                Some(next) if host.has_entity(next) => Some(next),
                _ => None,
            };
        }
    }

    /// `fd_secret_killed`: restore health, make invulnerable, then use
    /// (chasing `teamMaster` while muted and master is shootable).
    pub fn secret_die(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        let mut cur = actor;
        loop {
            host.set_health(cur, host.max_health(cur));
            host.set_can_take_damage(cur, false);
            if (host.flags(cur) & 1024) != 0 {
                if let Some(master) = host.team_master_of(cur) {
                    if host.has_entity(master) && host.can_take_damage(master) {
                        cur = master;
                        continue;
                    }
                }
            }
            self.secret_use(cur, host);
            return;
        }
    }

    /// `fd_secret_move3`: flag-1 doors stop after the first slide.
    pub fn secret_move3(
        &mut self,
        actor: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) {
        if let Some(next) = secret_next(SecretStep::Move3, host.spawnflags(actor)) {
            host.schedule(actor, next, host.wait_of(actor));
        }
    }

    /// `fd_secret_done`: re-arm the shootable die when anonymous or flag 16.
    pub fn secret_done(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        if host.targetname_of(actor).is_empty() || (host.spawnflags(actor) & 16) != 0 {
            host.set_health(actor, 1.0);
            host.set_can_take_damage(actor, true);
            host.set_die(actor, Some("fd_secret_killed"));
        }
    }

    /// `secret_blocked`: crush damage unless muted.
    pub fn secret_blocked(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) {
        if secret_blocked_muted(host.flags(actor)) || !host.has_body(other) {
            return;
        }
        host.damage(other, actor, actor, host.damage_field(actor), CRUSH_MOD);
    }

    /// `secret_touch`: living player gets the centerprint (rate-limited).
    pub fn secret_touch(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) {
        if !secret_touch_ready(
            host.is_player(other),
            host.health(other),
            host.timestamp_of(actor),
            host.now(),
        ) {
            return;
        }
        host.set_timestamp(actor, secret_touch_timestamp(host.now()));
        let message = host.message_of(actor);
        if !message.is_empty() {
            host.emit_centerprint(other, &message);
        }
    }

    /// `spawnSecret`: two-axis secret door with combat + chain wiring.
    pub fn secret_spawn(
        &mut self,
        actor: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) {
        let angles = host.body_angles(actor);
        let yaw = angles[1];
        host.set_angles(actor, [0.0, 0.0, 0.0]);
        host.set_solid(actor, "brush");
        host.set_motion(actor, "push");
        if !secret_yaw_valid(yaw) {
            host.diagnostic("Secret door not at 0,90,180,270!".to_string());
            host.remove(actor);
            return;
        }
        let origin = host.body_origin(actor);
        let (bounds_min, bounds_max) = host.body_bounds(actor);
        let plan = secret_spawn(
            origin,
            bounds_min,
            bounds_max,
            yaw,
            host.spawnflags(actor),
            host.damage_field(actor),
            host.wait_of(actor),
            !host.targetname_of(actor).is_empty(),
        );
        host.set_movedir(actor, plan.home);
        host.set_pos1(actor, plan.pos1);
        host.set_pos2(actor, plan.pos2);
        host.set_damage(actor, plan.damage);
        host.set_wait(actor, plan.wait);
        host.set_speed(actor, plan.speed);
        host.set_accel(actor, plan.accel);
        host.set_decel(actor, plan.decel);
        host.set_touch(actor, Some("secret_touch"));
        host.set_blocked(actor, Some("secret_blocked"));
        host.set_use(actor, Some("fd_secret_use"));
        if plan.shootable {
            host.set_max_health(actor, 1.0);
            host.set_die(actor, Some("fd_secret_killed"));
            host.create_combat(actor, 1.0, true);
        }
        host.show(actor);
    }

    /// `force_wall_think`: emit the wall beam while `wait == 0`.
    pub fn force_think(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        if host.wait_of(actor) == 0.0 {
            let event = force_wall_emit(
                host.pos1_of(actor),
                host.pos2_of(actor),
                host.style_of(actor),
            );
            host.emit_force_wall(event);
        }
        host.schedule(actor, "force_wall_think", FORCE_WALL_INTERVAL);
    }

    /// `force_wall_use`: toggle `wait` 0/1 and brush/none solid.
    pub fn force_use(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        match force_wall_next(host.wait_of(actor)) {
            ForceWallNext::TurnOff => {
                host.set_wait(actor, 1.0);
                host.cancel(actor);
                host.set_solid(actor, "none");
            }
            ForceWallNext::TurnOn => {
                host.set_wait(actor, 0.0);
                host.schedule(actor, "force_wall_think", FORCE_WALL_INTERVAL);
                host.set_solid(actor, "brush");
                host.kill_box(actor);
                host.link(actor);
            }
        }
    }

    /// `spawnForceWall`: endpoints, color, on/off by flag 1.
    pub fn force_spawn(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        host.set_solid(actor, "brush");
        let origin = host.body_origin(actor);
        let (bounds_min, bounds_max) = host.body_bounds(actor);
        let plan = force_wall_spawn(
            origin,
            bounds_min,
            bounds_max,
            host.style_of(actor),
            host.spawnflags(actor),
        );
        host.set_pos1(actor, plan.start);
        host.set_pos2(actor, plan.end);
        host.set_style(actor, plan.color);
        host.set_wait(actor, 1.0);
        host.set_use(actor, Some("force_wall_use"));
        host.set_visible(actor, false);
        host.set_motion(actor, "stationary");
        if plan.on {
            host.schedule(actor, "force_wall_think", FORCE_WALL_INTERVAL);
        } else {
            host.set_solid(actor, "none");
        }
        host.show(actor);
    }

    /// `Q2RogueMovers::spawn` dispatch over the live seam.
    pub fn spawn(
        &mut self,
        actor: SavedActorId,
        classname: &str,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) -> bool {
        match classname {
            "func_plat2" => self.plat_spawn(actor, host),
            "func_door_secret2" => self.secret_spawn(actor, host),
            "func_force_wall" => self.force_spawn(actor, host),
            _ => return false,
        }
        true
    }

    /// Think callback dispatch (`Q2RogueMovers::callbacks.think`).
    pub fn dispatch_think(
        &mut self,
        name: &str,
        actor: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) -> bool {
        match name {
            "plat2_go_up" => self.plat_go_up(actor, host),
            "plat2_go_down" => self.plat_go_down(actor, host),
            "plat2_hit_top" => self.plat_hit(actor, host, true),
            "plat2_hit_bottom" => self.plat_hit(actor, host, false),
            "fd_secret_move1" => host.schedule(actor, "fd_secret_move2", 1.0),
            "fd_secret_move2" => host.move_to(actor, host.pos2_of(actor), "fd_secret_move3"),
            "fd_secret_move3" => self.secret_move3(actor, host),
            "fd_secret_move4" => host.move_to(actor, host.pos1_of(actor), "fd_secret_move5"),
            "fd_secret_move5" => host.schedule(actor, "fd_secret_move6", 1.0),
            "fd_secret_move6" => host.move_to(actor, host.movedir_of(actor), "fd_secret_done"),
            "fd_secret_done" => self.secret_done(actor, host),
            "force_wall_think" => self.force_think(actor, host),
            _ => return false,
        }
        true
    }

    /// Use callback dispatch (`Q2RogueMovers::callbacks.use`).
    pub fn dispatch_use(
        &mut self,
        name: &str,
        actor: SavedActorId,
        activator: Option<SavedActorId>,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) -> bool {
        match name {
            "Use_Plat2" => self.plat_use(actor, activator, host),
            "plat2_activate" => self.plat_activate(actor, host),
            "fd_secret_use" => self.secret_use(actor, host),
            "force_wall_use" => self.force_use(actor, host),
            _ => return false,
        }
        true
    }

    /// Touch callback dispatch (`Q2RogueMovers::callbacks.touch`).
    pub fn dispatch_touch(
        &mut self,
        name: &str,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) -> bool {
        match name {
            "Touch_Plat_Center2" => self.plat_touch(actor, other, host),
            "secret_touch" => self.secret_touch(actor, other, host),
            _ => return false,
        }
        true
    }

    /// Die callback dispatch (`Q2RogueMovers::callbacks.die`).
    pub fn dispatch_die(
        &mut self,
        name: &str,
        actor: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) -> bool {
        match name {
            "fd_secret_killed" => self.secret_die(actor, host),
            _ => return false,
        }
        true
    }

    /// Blocked callback dispatch (`Q2RogueMovers::callbacks.blocked`).
    pub fn dispatch_blocked(
        &mut self,
        name: &str,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) -> bool {
        match name {
            "plat2_blocked" => self.plat_blocked(actor, other, host),
            "secret_blocked" => self.secret_blocked(actor, other, host),
            _ => return false,
        }
        true
    }
}

// ---------------------------------------------------------------------------
// Rogue entities live (`rogue.ts`, `Q2RogueEntities`).
// ---------------------------------------------------------------------------

/// Live rogue-entity state: the per-instance `steamId` counter plus
/// stateless dispatch (also see `capture`/`restore`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RogueEntitiesLive {
    /// `steamId` counter (`Q2RogueEntities::steamId`).
    pub steam_id: u32,
}

impl RogueEntitiesLive {
    /// Empty live state (steam 0).
    pub fn new() -> Self {
        Self::default()
    }

    /// `capture()`: steam id checkpoint.
    pub fn capture(&self) -> Q2MissionpackLiveCheckpoint {
        live_checkpoint_for(EntityPack::Rogue, self.steam_id)
    }

    /// `restore(state)`: write the steam id back.
    pub fn restore(&mut self, checkpoint: &Q2MissionpackLiveCheckpoint) {
        self.steam_id = live_checkpoint_restore(checkpoint, EntityPack::Rogue).steam_id;
    }

    /// `trigger_teleport_use`: toggle the teleport delay 0/1.
    pub fn teleport_use(
        &mut self,
        actor: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) {
        // The delay seam stores a float; the toggle kernel is int.
        let delay = host.delay_of(actor) as i32;
        host.set_delay(actor, teleport_delay_toggle(delay) as f64);
    }

    /// `trigger_teleport_touch`: fling the player to the destination.
    pub fn teleport_touch(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) {
        // The delay seam stores a float; the gate kernel is int.
        if !teleport_touch_ready(host.is_player(other), host.delay_of(actor) as i32) {
            return;
        }
        let Some(&destination) = host.targets(&host.target_of(actor)).first() else {
            host.diagnostic("Teleport Destination not found!".to_string());
            return;
        };
        if !host.has_entity(other) {
            return;
        }
        host.emit_effect(
            "q2:teleport_effect",
            host.body_origin(other),
            [0.0, 0.0, 0.0],
            1,
            0,
        );
        let dest_origin = host.body_origin(destination);
        let dest_angles = host.body_angles(destination);
        let origin = teleport_destination_origin(dest_origin);
        host.unlink(other);
        host.set_origin(other, origin);
        host.set_velocity(other, [0.0, 0.0, 0.0]);
        host.set_angles(other, [0.0, 0.0, 0.0]);
        host.teleport_player(other, origin, dest_angles);
        host.emit_entity_event(other, 6);
        host.kill_box(other);
        host.link(other);
    }

    /// `trigger_disguise_touch`: flag-4 players shed the 0x8000 disguise.
    pub fn disguise_touch(
        &mut self,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) {
        if !host.is_player(other) {
            return;
        }
        if !host.has_entity(other) {
            return;
        }
        host.set_flags(
            other,
            disguise_flag(host.spawnflags(actor), host.flags(other)),
        );
    }

    /// `trigger_disguise_use`: toggle solid trigger/none.
    pub fn disguise_use(
        &mut self,
        actor: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) {
        host.set_solid(actor, disguise_solid(host.solid_is_none(actor)));
    }

    /// `misc_nuke_core_use`: toggle visibility and refresh.
    pub fn core_use(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        host.set_visible(actor, nuke_core_visible(host.visible_of(actor)));
        host.show(actor);
    }

    /// `target_steam_start` (mirrors the `steamStart` think body,
    /// which `spawn` calls directly when anonymous).
    pub fn steam_start(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        host.set_use(actor, Some("use_target_steam"));
        let target = host.target_of(actor);
        if !target.is_empty() {
            let enemy = host.targets(&target).first().copied();
            host.set_enemy(actor, enemy);
            if enemy.is_none() {
                let classname = host.classname(actor).unwrap_or_default();
                host.diagnostic(format!("{}: {} is a bad target", classname, target));
            }
        } else {
            host.set_movedir(actor, live_movedir(host.body_angles(actor)));
            host.set_angles(actor, [0.0, 0.0, 0.0]);
        }
        host.set_count(actor, steam_count(host.count_of(actor)));
        host.set_speed(actor, steam_speed(host.speed_of(actor)));
        host.set_style(actor, steam_style(host.spawn_int(actor, "sounds")));
        host.set_wait(actor, steam_wait_ms(host.wait_of(actor)));
        host.set_visible(actor, false);
        host.show(actor);
    }

    /// `use_target_steam`: steam particle emission with id wraparound.
    pub fn steam_use(
        &mut self,
        actor: SavedActorId,
        other: Option<SavedActorId>,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) {
        self.steam_id = steam_id_next(self.steam_id);
        if host.wait_of(actor) == 0.0 {
            let other_wait = other.map(|o| host.wait_of(o));
            host.set_wait(actor, steam_wait_resolve(0.0, other_wait));
        }
        let wait = host.wait_of(actor);
        let origin = host.body_origin(actor);
        let direction = match host.enemy_of(actor) {
            Some(enemy) if host.has_body(enemy) => {
                let (target_bounds_min, target_bounds_max) = host.body_bounds(enemy);
                let direction = steam_direction(
                    host.body_origin(enemy),
                    target_bounds_min,
                    target_bounds_max,
                    origin,
                );
                host.set_movedir(actor, direction);
                direction
            }
            _ => host.movedir_of(actor),
        };
        let event = steam_emit(
            self.steam_id,
            origin,
            direction,
            host.count_of(actor),
            host.style_of(actor),
            host.speed_of(actor),
            wait,
        );
        host.emit_steam(event);
    }

    /// `target_anger_use`: arm the killtarget and anger the monsters.
    pub fn anger_use(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        let killtarget = host.killtarget_of(actor);
        let Some(&target) = host.targets(&killtarget).first() else {
            return;
        };
        if host.target_of(actor).is_empty() {
            return;
        }
        host.set_server_flags(target, anger_server_flags(host.server_flags_of(target)));
        if !host.has_combat(target) {
            host.create_combat(target, ANGER_HEALTH, false);
        } else {
            host.set_health(target, ANGER_HEALTH);
        }
        let monsters = host.targets(&host.target_of(actor));
        for monster in monsters {
            if monster == actor {
                host.diagnostic("WARNING: entity used itself.".to_string());
            } else if host.has_use(monster) {
                if !anger_allows(host.health(monster)) {
                    return;
                }
                host.target_anger(monster, target);
            }
            if !host.is_live(actor) {
                host.diagnostic("entity was removed while using targets".to_string());
                return;
            }
        }
    }

    /// `target_killplayers_use`: nuke players and any seen damageable.
    pub fn killplayers_use(
        &mut self,
        actor: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) {
        // Damage point (`body(origin)`) is host-kept by the damage seam.
        for player in host.players() {
            // TS: damage(player, self, self, 100000, 0, ..., 21, 32).
            host.damage_flagged(
                player,
                actor,
                actor,
                KILLPLAYERS_DAMAGE as i32,
                21,
                KILLPLAYERS_MOD,
            );
        }
        let actors = host.all_actors();
        for target in actors {
            if !host.has_combat(target) {
                continue;
            }
            if host.health(target) < 1.0 || !host.can_take_damage(target) {
                continue;
            }
            let health = host.health(target);
            for player in host.players() {
                if !host.has_entity(player) {
                    continue;
                }
                if host.sight(player, target) {
                    // TS: damage(target, self, self, health, 0, ..., 21, 32).
                    host.damage_flagged(target, actor, actor, health as i32, 21, KILLPLAYERS_MOD);
                    break;
                }
            }
        }
    }

    /// Shared blacklight/orb incremental-angle step (`angles[i] += frandom(10)`).
    pub fn orb_random_angles(
        &mut self,
        actor: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) {
        let cur = host.body_angles(actor);
        let r0 = host.random();
        let r1 = host.random();
        let r2 = host.random();
        let angles = orb_step_angles(cur, r0, r1, r2);
        host.set_angles(actor, angles);
    }

    /// `blacklight_think`: increment angles every `FRAME_TIME_MS` (`host.frame_seconds()`).
    pub fn blacklight_think(
        &mut self,
        actor: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) {
        self.orb_random_angles(actor, host);
        host.schedule(actor, "blacklight_think", host.frame_seconds());
    }

    /// `orb_think`: increment angles + 0.1s reschedule.
    pub fn orb_think(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        self.orb_random_angles(actor, host);
        host.schedule(actor, "orb_think", ORB_INTERVAL);
    }

    /// `Q2RogueEntities::spawn` dispatch over the live seam.
    pub fn spawn(
        &mut self,
        actor: SavedActorId,
        classname: &str,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) -> bool {
        match classname {
            "info_teleport_destination" => {}
            "trigger_teleport" => {
                let (plan, wait) = teleport_spawn(
                    !host.targetname_of(actor).is_empty(),
                    host.spawnflags(actor),
                    host.wait_of(actor),
                );
                host.set_wait(actor, wait);
                host.set_delay(actor, plan.delay as f64);
                if plan.has_use {
                    host.set_use(actor, Some("trigger_teleport_use"));
                } else {
                    host.set_use(actor, None);
                }
                host.set_touch(actor, Some("trigger_teleport_touch"));
                host.set_movedir(actor, live_movedir(host.body_angles(actor)));
                host.set_angles(actor, [0.0, 0.0, 0.0]);
                host.set_solid(actor, "trigger");
                host.set_motion(actor, "stationary");
            }
            "trigger_disguise" => {
                host.set_touch(actor, Some("trigger_disguise_touch"));
                host.set_use(actor, Some("trigger_disguise_use"));
                host.set_visible(actor, false);
                host.set_solid(actor, disguise_spawn_solid(host.spawnflags(actor)));
                host.set_motion(actor, "stationary");
                host.show(actor);
            }
            "target_steam" => {
                if !host.target_of(actor).is_empty() {
                    host.schedule(actor, "target_steam_start", 1.0);
                } else {
                    self.steam_start(actor, host);
                }
            }
            "target_anger" => {
                if host.target_of(actor).is_empty() || host.killtarget_of(actor).is_empty() {
                    let missing = if host.target_of(actor).is_empty() {
                        "target"
                    } else {
                        "killtarget"
                    };
                    host.diagnostic(format!("target_anger without {}!", missing));
                    host.remove(actor);
                } else {
                    host.set_use(actor, Some("target_anger_use"));
                    host.set_visible(actor, false);
                    host.show(actor);
                }
            }
            "target_killplayers" => {
                host.set_use(actor, Some("target_killplayers_use"));
                host.set_visible(actor, false);
                host.show(actor);
            }
            "target_blacklight" | "target_orb" => {
                let is_orb = classname == "target_orb";
                let plan = orb_spawn(is_orb, host.effects_of(actor), host.deathmatch());
                if plan.removed {
                    host.remove(actor);
                } else {
                    host.set_model(actor, plan.model);
                    host.set_effects(actor, plan.effects);
                    host.set_frame(actor, plan.frame);
                    host.set_scale(actor, plan.scale);
                    host.set_skin_num(actor, plan.skin);
                    host.set_bounds(actor, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
                    host.schedule(
                        actor,
                        if is_orb {
                            "orb_think"
                        } else {
                            "blacklight_think"
                        },
                        if is_orb {
                            ORB_INTERVAL
                        } else {
                            host.frame_seconds()
                        },
                    );
                    host.show(actor);
                }
            }
            "misc_nuke_core" => {
                host.set_model(actor, NUKE_CORE_MODEL);
                host.set_use(actor, Some("misc_nuke_core_use"));
                host.show(actor);
            }
            _ => return false,
        }
        true
    }

    /// Think callback dispatch (`Q2RogueEntities::callbacks.think`).
    pub fn dispatch_think(
        &mut self,
        name: &str,
        actor: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) -> bool {
        match name {
            "target_steam_start" => self.steam_start(actor, host),
            "blacklight_think" => self.blacklight_think(actor, host),
            "orb_think" => self.orb_think(actor, host),
            _ => return false,
        }
        true
    }

    /// Touch callback dispatch (`Q2RogueEntities::callbacks.touch`).
    pub fn dispatch_touch(
        &mut self,
        name: &str,
        actor: SavedActorId,
        other: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) -> bool {
        match name {
            "trigger_teleport_touch" => self.teleport_touch(actor, other, host),
            "trigger_disguise_touch" => self.disguise_touch(actor, other, host),
            _ => return false,
        }
        true
    }

    /// Use callback dispatch (`Q2RogueEntities::callbacks.use`).
    pub fn dispatch_use(
        &mut self,
        name: &str,
        actor: SavedActorId,
        other: Option<SavedActorId>,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) -> bool {
        match name {
            "trigger_teleport_use" => self.teleport_use(actor, host),
            "trigger_disguise_use" => self.disguise_use(actor, host),
            "use_target_steam" => self.steam_use(actor, other, host),
            "target_anger_use" => self.anger_use(actor, host),
            "target_killplayers_use" => self.killplayers_use(actor, host),
            "misc_nuke_core_use" => self.core_use(actor, host),
            _ => return false,
        }
        true
    }
}

// ---------------------------------------------------------------------------
// Xatrix entities live (`xatrix.ts`, `Q2XatrixEntities`).
// ---------------------------------------------------------------------------

/// `func_object_repair` bounds (`-8..8` xy, z 8..8).
pub const REPAIR_BOUNDS_MIN: [f64; 3] = [-8.0, -8.0, 8.0];
/// `func_object_repair` bounds max.
pub const REPAIR_BOUNDS_MAX: [f64; 3] = [8.0, 8.0, 8.0];

/// Live xatrix-entity state. Stateless (all state lives on the entity
/// table via the host); kept as a struct for sibling-style dispatch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct XatrixEntitiesLive;

impl XatrixEntitiesLive {
    /// Empty live state.
    pub fn new() -> Self {
        Self
    }

    /// `sparks(entity, game, count)`: welding-sparks effect.
    pub fn sparks(
        &mut self,
        actor: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
        count: i32,
    ) {
        let origin = host.body_origin(actor);
        let color = sparks_color(host.random());
        host.emit_effect("q2:welding_sparks", origin, [0.0, 0.0, 0.0], count, color);
    }

    /// `rotating_light_alarm`: sound + 1s reschedule, flag-1 cancels.
    pub fn alarm(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        if alarm_cancelled(host.spawnflags(actor)) {
            host.cancel(actor);
            return;
        }
        host.sound(actor, ALARM_SOUND);
        host.schedule(actor, "rotating_light_alarm", ALARM_INTERVAL);
    }

    /// `rotating_light_killed`: sparks, effect bit clear, free.
    pub fn light_killed(
        &mut self,
        actor: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) {
        self.sparks(actor, host, SPARKS_LIGHT_KILLED);
        host.set_effects(actor, light_killed_effects(host.effects_of(actor)));
        host.set_use(actor, None);
        host.show(actor);
        host.schedule(actor, crate::q2_callbacks::G_FREE_EDICT, 0.1);
    }

    /// `rotating_light_use`: toggle the light on/off.
    pub fn light_use(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        let next = light_use_next(host.spawnflags(actor), host.effects_of(actor));
        host.set_spawnflags(actor, next.spawnflags);
        host.set_effects(actor, next.effects);
        if next.schedule_alarm {
            host.schedule(actor, "rotating_light_alarm", 0.1);
        }
        host.show(actor);
    }

    /// `object_repair_fx`: +1 health while <=100, else sparks.
    pub fn repair_fx(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        let health = host.health(actor);
        if let Some(next) = repair_fx_health(health) {
            host.set_health(actor, next);
        } else {
            self.sparks(actor, host, SPARKS_REPAIR);
        }
        host.schedule(actor, "object_repair_fx", host.delay_of(actor));
    }

    /// `object_repair_dead`: fire targets, then continue in fx when live.
    pub fn repair_dead(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        host.use_targets(actor, Some(actor));
        if host.is_live(actor) {
            host.schedule(actor, "object_repair_fx", REPAIR_DEAD_INTERVAL);
        }
    }

    /// `object_repair_sparks`: sparks while alive, dead think below zero.
    pub fn repair_sparks(
        &mut self,
        actor: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) {
        if repair_sparks_dead(host.health(actor)) {
            host.schedule(actor, "object_repair_dead", REPAIR_DEAD_INTERVAL);
            return;
        }
        self.sparks(actor, host, SPARKS_REPAIR);
        host.schedule(actor, "object_repair_sparks", host.delay_of(actor));
    }

    /// `amb4_think`: ambience loop + 2.7s reschedule.
    pub fn ambience(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        host.sound(actor, AMBIENCE_SOUND);
        host.schedule(actor, "amb4_think", AMBIENCE_INTERVAL);
    }

    /// `target_laser_think` step (shared base target laser, host trace).
    pub fn laser_think(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        host.laser_think_step(actor);
        host.schedule(actor, "target_laser_think", host.frame_seconds());
    }

    /// `misc_viper_missile_use`: fire a rocket at the named target.
    pub fn missile_use(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        let target_name = host.target_of(actor);
        let Some(&target) = host.targets(&target_name).first() else {
            host.diagnostic(format!("misc_viper_missile missing target {}", target_name));
            return;
        };
        host.set_enemy(actor, Some(target));
        let origin = host.body_origin(actor);
        let direction = missile_direction(origin, host.body_origin(target));
        let damage = host.damage_field(actor);
        host.fire_rocket(
            actor,
            origin,
            direction,
            damage,
            MISSILE_SPEED,
            (damage + 20) as f64,
            damage as f64,
        );
        host.emit_muzzleflash(actor, MISSILE_FLASH, origin, direction);
        host.schedule(actor, crate::q2_callbacks::G_FREE_EDICT, 0.1);
    }

    /// `use_nuke` (`g_xatrix_misc.cpp:138-143`): invokes `target_killplayers_use`
    /// (`MOD_TELEFRAG` + `DAMAGE_NO_PROTECTION` against all PVS-visible damageable entities).
    pub fn nuke_use(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        let mut rogue = RogueEntitiesLive::new();
        rogue.killplayers_use(actor, host);
        host.set_use(actor, None);
    }

    /// `mal_laser_think` (`g_xatrix_target.cpp:39-45`): visible 100ms firing pulse,
    /// then schedules `mal_laser_think2` to hide for `wait` seconds.
    pub fn mal_think(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        let sf = host.server_flags_of(actor);
        host.set_server_flags(actor, sf & !1);
        host.set_visible(actor, true);
        host.laser_think_step(actor);
        host.schedule(actor, "mal_laser_think2", 0.1);
    }

    /// `mal_laser_think2` (`g_xatrix_target.cpp:31-37`): hidden (`SVF_NOCLIENT`) idle phase
    /// for `wait` seconds, sets `SPAWNFLAG_LASER_ZAP`, then schedules `mal_laser_think`.
    pub fn mal_think2(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        let sf = host.server_flags_of(actor);
        host.set_server_flags(actor, sf | 1);
        host.set_visible(actor, false);
        host.set_spawnflags(actor, mal_track_flags(host.spawnflags(actor)));
        host.schedule(actor, "mal_laser_think", host.wait_of(actor));
    }

    /// `malOn`: activate the MAL laser and start its cycle.
    pub fn mal_on(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        // TS: `entity.activator ??= entity.actor.id`.
        if host.activator_of(actor).is_none() {
            host.set_activator(actor, Some(actor));
        }
        host.set_spawnflags(actor, mal_on_flags(host.spawnflags(actor)));
        host.set_visible(actor, true);
        host.show(actor);
        host.schedule(
            actor,
            "mal_laser_think",
            mal_on_period(host.wait_of(actor), host.delay_of(actor)),
        );
    }

    /// `malOff`: deactivate the MAL laser with a zero-length beam.
    pub fn mal_off(&mut self, actor: SavedActorId, host: &mut dyn MissionPackEntitiesLiveHost) {
        host.set_spawnflags(actor, mal_off_flags(host.spawnflags(actor)));
        host.set_visible(actor, false);
        host.cancel(actor);
        host.show(actor);
        let origin = host.body_origin(actor);
        host.emit_beam(
            actor,
            origin,
            origin,
            host.frame_of(actor),
            host.skin_of(actor),
            false,
        );
    }

    /// `target_mal_laser_use`: toggle the laser by flag 1.
    pub fn mal_use(
        &mut self,
        actor: SavedActorId,
        activator: Option<SavedActorId>,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) {
        host.set_activator(actor, activator);
        match mal_use_next(host.spawnflags(actor)) {
            MalNext::Off => self.mal_off(actor, host),
            MalNext::On => self.mal_on(actor, host),
        }
    }

    /// `Q2XatrixEntities::spawn` dispatch over the live seam.
    pub fn spawn(
        &mut self,
        actor: SavedActorId,
        classname: &str,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) -> bool {
        match classname {
            "rotating_light" => {
                let plan = light_spawn(
                    host.spawn_float(actor, "health"),
                    host.speed_of(actor),
                    host.spawnflags(actor),
                    host.effects_of(actor),
                );
                host.set_model(actor, LIGHT_MODEL);
                host.set_speed(actor, plan.speed);
                host.set_max_health(actor, plan.health as f64);
                host.set_frame(actor, 0);
                host.set_use(actor, Some("rotating_light_use"));
                host.set_die(actor, Some("rotating_light_killed"));
                host.set_effects(actor, plan.effects);
                host.create_combat(actor, plan.health as f64, true);
                host.set_solid(actor, "box");
                host.set_motion(actor, "stop");
                host.show(actor);
            }
            "func_object_repair" => {
                host.set_classname(actor, REPAIR_CLASSNAME);
                let plan = repair_spawn(host.delay_of(actor));
                host.set_delay(actor, plan.delay);
                // TS combat for repair: health 100, canTakeDamage false.
                host.create_combat(actor, REPAIR_HEALTH, false);
                host.set_bounds(actor, REPAIR_BOUNDS_MIN, REPAIR_BOUNDS_MAX);
                host.set_solid(actor, "box");
                host.set_motion(actor, "stationary");
                host.schedule(actor, "object_repair_sparks", 1.0);
            }
            "misc_viper_missile" => {
                let plan = missile_spawn(host.damage_field(actor));
                host.set_damage(actor, plan.damage);
                host.set_model(actor, plan.model);
                host.set_visible(actor, false);
                host.set_use(actor, Some("misc_viper_missile_use"));
                host.set_bounds(actor, plan.bounds[0], plan.bounds[1]);
                host.set_solid(actor, "none");
                host.set_motion(actor, "stationary");
                host.show(actor);
            }
            "misc_amb4" => {
                host.schedule(actor, "amb4_think", 1.0);
            }
            "misc_nuke" => {
                host.set_use(actor, Some("use_nuke"));
            }
            "misc_crashviper" | "misc_transport" => {
                if host.target_of(actor).is_empty() {
                    host.diagnostic(format!("{} without a target", classname));
                    host.remove(actor);
                } else {
                    let transport = classname == "misc_transport";
                    let angles = host.body_angles(actor);
                    host.spawn_train(actor);
                    host.set_blocked(actor, None);
                    host.set_model(
                        actor,
                        if transport {
                            TRANSPORT_MODEL
                        } else {
                            CRASHVIPER_MODEL
                        },
                    );
                    host.set_angles(actor, angles);
                    if transport {
                        host.set_spawnflags(actor, host.spawnflags(actor) | 1);
                    }
                    host.show(actor);
                }
            }
            "target_mal_laser" => {
                let plan = mal_spawn(
                    host.spawnflags(actor),
                    host.damage_field(actor),
                    host.delay_of(actor),
                    host.wait_of(actor),
                );
                host.set_render_flags(actor, host.render_flags_of(actor) | plan.render_flags);
                host.set_frame(actor, plan.frame);
                host.set_skin(actor, plan.skin);
                host.set_movedir(actor, live_movedir(host.body_angles(actor)));
                host.set_delay(actor, plan.delay);
                host.set_wait(actor, plan.wait);
                host.set_damage(actor, plan.damage);
                host.set_use(actor, Some("target_mal_laser_use"));
                host.set_angles(actor, [0.0, 0.0, 0.0]);
                host.set_bounds(actor, MAL_BOUNDS[0], MAL_BOUNDS[1]);
                host.set_solid(actor, "none");
                host.set_motion(actor, "stationary");
                if (host.spawnflags(actor) & 1) != 0 {
                    self.mal_on(actor, host);
                } else {
                    self.mal_off(actor, host);
                }
            }
            _ => return false,
        }
        true
    }

    /// Think callback dispatch (`Q2XatrixEntities::callbacks.think`).
    pub fn dispatch_think(
        &mut self,
        name: &str,
        actor: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) -> bool {
        match name {
            "rotating_light_alarm" => self.alarm(actor, host),
            "object_repair_sparks" => self.repair_sparks(actor, host),
            "object_repair_dead" => self.repair_dead(actor, host),
            "object_repair_fx" => self.repair_fx(actor, host),
            "amb4_think" => self.ambience(actor, host),
            "mal_laser_think" => self.mal_think(actor, host),
            "mal_laser_think2" => self.mal_think2(actor, host),
            "target_laser_think" => self.laser_think(actor, host),
            _ => return false,
        }
        true
    }

    /// Die callback dispatch (`Q2XatrixEntities::callbacks.die`).
    pub fn dispatch_die(
        &mut self,
        name: &str,
        actor: SavedActorId,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) -> bool {
        match name {
            "rotating_light_killed" => self.light_killed(actor, host),
            _ => return false,
        }
        true
    }

    /// Use callback dispatch (`Q2XatrixEntities::callbacks.use`).
    pub fn dispatch_use(
        &mut self,
        name: &str,
        actor: SavedActorId,
        activator: Option<SavedActorId>,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) -> bool {
        match name {
            "rotating_light_use" => self.light_use(actor, host),
            "misc_viper_missile_use" => self.missile_use(actor, host),
            "use_nuke" => self.nuke_use(actor, host),
            "target_mal_laser_use" => self.mal_use(actor, activator, host),
            _ => return false,
        }
        true
    }
}

// ---------------------------------------------------------------------------
// Aggregate live composition (`index.ts`, `Q2MissionPackEntities`).
// ---------------------------------------------------------------------------

/// Aggregate live state: rogue movers + rogue entities + xatrix
/// entities, mirroring the `Q2MissionPackEntities` composition
/// (source then movers; xatrix is source-only).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MissionPackEntitiesLive {
    /// Rogue mover state (`Q2RogueMovers`, rogue pack only).
    pub movers: RogueMoversLive,
    /// Rogue entity state (`Q2RogueEntities`, rogue pack only).
    pub rogue: RogueEntitiesLive,
    /// Xatrix entity state (`Q2XatrixEntities`, xatrix pack only).
    pub xatrix: XatrixEntitiesLive,
}

impl MissionPackEntitiesLive {
    /// Empty aggregate live state.
    pub fn new() -> Self {
        Self::default()
    }

    /// `Q2MissionPackEntities::spawn`: source first, then movers
    /// (rogue only). Mirrors `source.spawn(...) || movers.spawn(...)`.
    pub fn spawn(
        &mut self,
        actor: SavedActorId,
        classname: &str,
        pack: EntityPack,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) -> bool {
        match pack {
            EntityPack::Xatrix => self.xatrix.spawn(actor, classname, host),
            EntityPack::Rogue => {
                if self.rogue.spawn(actor, classname, host) {
                    return true;
                }
                self.movers.spawn(actor, classname, host)
            }
        }
    }

    /// `Q2MissionPackEntities::capture` (xatrix always captures steam 0).
    pub fn capture(&self, pack: EntityPack) -> Q2MissionpackLiveCheckpoint {
        match pack {
            EntityPack::Rogue => self.rogue.capture(),
            EntityPack::Xatrix => live_checkpoint_for(EntityPack::Xatrix, 0),
        }
    }

    /// `Q2MissionPackEntities::restore`.
    pub fn restore(&mut self, checkpoint: &Q2MissionpackLiveCheckpoint, pack: EntityPack) {
        if pack == EntityPack::Rogue {
            self.rogue.restore(checkpoint);
        }
    }

    /// Think callback dispatch over the merged pack callbacks
    /// (source then movers spread order). `G_FreeEdict` (the shared
    /// `freeQ2Entity` remove) is registered by the entity services for
    /// both packs (xatrix schedules it from light-kill/missile-use).
    pub fn dispatch_think(
        &mut self,
        name: &str,
        actor: SavedActorId,
        pack: EntityPack,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) -> bool {
        if name == crate::q2_callbacks::G_FREE_EDICT {
            host.remove(actor);
            return true;
        }
        match pack {
            EntityPack::Xatrix => self.xatrix.dispatch_think(name, actor, host),
            EntityPack::Rogue => {
                if self.rogue.dispatch_think(name, actor, host) {
                    return true;
                }
                self.movers.dispatch_think(name, actor, host)
            }
        }
    }

    /// Use callback dispatch over the merged pack callbacks.
    pub fn dispatch_use(
        &mut self,
        name: &str,
        actor: SavedActorId,
        other: Option<SavedActorId>,
        activator: Option<SavedActorId>,
        pack: EntityPack,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) -> bool {
        match pack {
            EntityPack::Xatrix => self.xatrix.dispatch_use(name, actor, activator, host),
            EntityPack::Rogue => {
                if self.rogue.dispatch_use(name, actor, other, host) {
                    return true;
                }
                self.movers.dispatch_use(name, actor, activator, host)
            }
        }
    }

    /// Touch callback dispatch over the merged pack callbacks.
    pub fn dispatch_touch(
        &mut self,
        name: &str,
        actor: SavedActorId,
        other: SavedActorId,
        pack: EntityPack,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) -> bool {
        match pack {
            EntityPack::Xatrix => false,
            EntityPack::Rogue => {
                if self.rogue.dispatch_touch(name, actor, other, host) {
                    return true;
                }
                self.movers.dispatch_touch(name, actor, other, host)
            }
        }
    }

    /// Die callback dispatch over the merged pack callbacks.
    pub fn dispatch_die(
        &mut self,
        name: &str,
        actor: SavedActorId,
        pack: EntityPack,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) -> bool {
        match pack {
            EntityPack::Xatrix => self.xatrix.dispatch_die(name, actor, host),
            EntityPack::Rogue => self.movers.dispatch_die(name, actor, host),
        }
    }

    /// Blocked callback dispatch (rogue movers only).
    pub fn dispatch_blocked(
        &mut self,
        name: &str,
        actor: SavedActorId,
        other: SavedActorId,
        pack: EntityPack,
        host: &mut dyn MissionPackEntitiesLiveHost,
    ) -> bool {
        match pack {
            EntityPack::Xatrix => false,
            EntityPack::Rogue => self.movers.dispatch_blocked(name, actor, other, host),
        }
    }
}

// ---------------------------------------------------------------------------
// Tests: TS-derived pins for registration, spawn/think/use/touch/die/blocked
// behavior across `index.ts`, `movers.ts`, `rogue.ts` and `xatrix.ts`.
// ---------------------------------------------------------------------------

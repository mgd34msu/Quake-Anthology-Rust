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
pub fn live_checkpoint_restore(checkpoint: &Q2MissionpackLiveCheckpoint, pack: EntityPack) -> RogueEntitiesCheckpoint {
    match pack {
        EntityPack::Rogue => RogueEntitiesCheckpoint { steam_id: checkpoint.steam_id },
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

/// Lip with default 8 (`numberField(spawn, "lip")` falls through to 8).
pub fn plat2_lip(lip_field: f64) -> f64 {
    if lip_field != 0.0 {
        lip_field
    } else {
        core::PLAT_LIP
    }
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
    ([min_x - 10.0, min_y - 10.0, min_z], [max_x + 10.0, max_y + 10.0, max_z])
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
pub fn plat2_hit(top: bool, count: i32, spawnflags: i32, now: f64, deathmatch: bool) -> Plat2HitOutcome {
    let style = if top { 0 } else { 1 };
    let returning: Plat2Return = if top { Plat2Return::GoDown } else { Plat2Return::GoUp };
    if (count & 1) != 0 {
        let delta = if deathmatch { 1.0 } else { 2.0 };
        let delay = if (spawnflags & 2) == 0 { Some(5.0) } else { None };
        let think = delay.map(|_| if (returning == Plat2Return::GoDown) { "plat2_go_down" } else { "plat2_go_up" });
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
        let think = schedule.map(|_| if (returning == Plat2Return::GoDown) { "plat2_go_down" } else { "plat2_go_up" });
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
pub fn plat2_other_state(style: i32, spawnflags: i32, center_z: f64, max_z: f64, origin_z: f64) -> i32 {
    if style == 0 {
        let probe = if (spawnflags & 32) != 0 { center_z } else { max_z };
        if probe > origin_z { 1 } else { 0 }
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
    (bounds_min, [bounds_max[0], bounds_max[1], bounds_min[2] + 64.0])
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
pub fn plat2_blocked_decision(is_player: bool, is_monster: bool, health: f64, phase: Plat2Phase) -> Plat2Blocked {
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
        quake_contracts::math::Vec3 { x: 0.0, y: yaw as f32, z: 0.0 },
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
        quake_contracts::math::Vec3 { x: 0.0, y: yaw as f32, z: 0.0 },
        quake_core::math::AngleMathRule::Native,
    );
    let right = [v.right.x as f64, v.right.y as f64, v.right.z as f64];
    vscale(right, extent * sign)
}

/// Full secret stops: pos1/pos2 plus home (origin) for `movedir`.
/// Home is always the spawn origin (TS `movedir = body.origin`).
pub fn secret_stops(origin: [f64; 3], bounds_min: [f64; 3], bounds_max: [f64; 3], yaw: f64, spawnflags: i32) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let size = [bounds_max[0] - bounds_min[0], bounds_max[1] - bounds_min[1], bounds_max[2] - bounds_min[2]];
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
pub fn secret_targets(pos1: [f64; 3], pos2: [f64; 3], home: [f64; 3]) -> ([f64; 3], [f64; 3], [f64; 3], [f64; 3]) {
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
pub fn force_wall_endpoints(origin: [f64; 3], bounds_min: [f64; 3], bounds_max: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let min = vadd(origin, bounds_min);
    let max = vadd(origin, bounds_max);
    let middle = vscale(vadd(min, max), 0.5);
    if (max[0] - min[0]) > (max[1] - min[1]) {
        (
            [min[0], middle[1], max[2]],
            [max[0], middle[1], max[2]],
        )
    } else {
        (
            [middle[0], min[1], max[2]],
            [middle[0], max[1], max[2]],
        )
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
pub fn steam_direction(target_origin: [f64; 3], target_bounds_min: [f64; 3], target_bounds_max: [f64; 3], steam_origin: [f64; 3]) -> [f64; 3] {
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
        id: steam_emit_id(wait, steam_id).map(|v| v as i32).unwrap_or(-1),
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

/// Anger loop guard: skip when monster health < 0 (`monster.use` gate).
pub fn anger_allows(monster_health: f64) -> bool {
    monster_health >= 0.0
}

/// Blacklight/orb spawn checks: deathmatch removes; else model/effects/frame.
pub const BLACKLIGHT_MODEL: &str = "models/items/spawngro2/tris.md2";
/// Orb vs blacklight effects.
pub fn orb_effects(is_orb: bool, effects: i32) -> i32 {
    if is_orb {
        (effects | 0x10000000) as i32
    } else {
        (effects | 0x80000000u32 as i32 | 0x4000000) as i32
    }
}
/// Orb vs blacklight frame (2 vs 1).
pub fn orb_frame(is_orb: bool) -> i32 {
    if is_orb {
        2
    } else {
        1
    }
}
/// Blacklight/orb deathmatch removal (`spawn`).
pub fn orb_removed(deathmatch: bool) -> bool {
    deathmatch
}

/// Blacklight/orb think interval (`schedule 0.1`).
pub const ORB_INTERVAL: f64 = 0.1;

/// Random angles helper for blacklight/orb (host supplies 3 draws).
pub fn orb_random_angles(r0: f64, r1: f64, r2: f64) -> [f64; 3] {
    [
        (r0 * 360.0).floor(),
        (r1 * 360.0).floor(),
        (r2 * 360.0).floor(),
    ]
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
/// Repair sparks gate: health < 0 -> dead think, else sparks.
pub fn repair_sparks_dead(health: f64) -> bool {
    health < 0.0
}
/// Repair dead reschedule: `schedule 0.1 -> repairFx` when live.
pub const REPAIR_DEAD_INTERVAL: f64 = 0.1;

/// Ambience (`misc_amb4`): `world/amb4.wav` vol 2 + interval 2.7.
pub const AMBIENCE_SOUND: &str = "world/amb4.wav";
pub const AMBIENCE_INTERVAL: f64 = 2.7;
pub const AMBIENCE_VOLUME: f64 = 2.0;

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

/// Nuke (`misc_nuke`): players 100k MOD 39 (normal radius 1), monsters
/// removed.
pub const NUKE_DAMAGE: f64 = 100000.0;
pub const NUKE_MOD: i32 = 39;
pub const NUKE_TYPE: i32 = 1;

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
        TeleportSpawn { delay, has_use: has_targetname },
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
    pub removed: bool,
}

/// Build an orb/blacklight spawn plan.
pub fn orb_spawn(is_orb: bool, effects: i32, deathmatch: bool) -> OrbSpawn {
    OrbSpawn {
        model: BLACKLIGHT_MODEL,
        effects: orb_effects(is_orb, effects),
        frame: orb_frame(is_orb),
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
    let health = if health_field == 0.0 { LIGHT_HEALTH_DEFAULT } else { health_field as i32 };
    let speed = if speed == 0.0 { LIGHT_SPEED_DEFAULT } else { speed };
    let effects = if (spawnflags & 1) != 0 {
        effects & !LIGHT_EFFECT_BIT
    } else {
        effects | LIGHT_EFFECT_BIT
    };
    LightSpawn { health, speed, effects }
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
        delay: if delay == 0.0 { REPAIR_DELAY_DEFAULT } else { delay },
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






// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 mine kernels. Pure core of
//! `src/content/q2/missionpacks/projectiles/mines.ts`: prox/tesla
//! lifetimes, damage, radii, and think gating.

use crate::q2_missionpack_rogue::tesla_classname;
use crate::q2_missionpack_runtime::{CallbackKind, CallbackOutcome};

/// Prox base damage.
pub const PROX_BASE_DAMAGE: i32 = 90;
/// Prox blast radius.
pub const PROX_RADIUS: i32 = 192;
/// Prox open scan radius.
pub const PROX_SCAN_RADIUS: i32 = 202;
/// Prox open frame target.
pub const PROX_OPEN_FRAME: i32 = 9;
/// Prox seek frame cycle.
pub const PROX_SEEK_FRAME: i32 = 13;
/// Prox field bounds half-extent.
pub const PROX_FIELD_BOUNDS: f64 = 96.0;
/// Prox health.
pub const PROX_HEALTH: i32 = 20;
/// Prox warn delay.
pub const PROX_WARN_DELAY: f64 = 0.5;
/// Tesla base damage.
pub const TESLA_BASE_DAMAGE: i32 = 3;
/// Tesla lifetime.
pub const TESLA_LIFETIME: f64 = 30.0;
/// Tesla open schedule delay.
pub const TESLA_OPEN_DELAY: f64 = 3.0;
/// Tesla trigger bounds.
pub const TESLA_BOUNDS: f64 = 128.0;
/// Tesla open frames.
pub const TESLA_OPEN_FRAMES: i32 = 14;
/// Tesla radius damage.
pub const TESLA_RADIUS: i32 = 200;
/// Tesla blow damage multiplier.
pub const TESLA_BLOW_MULTIPLIER: i32 = 50;
/// Tesla active knockback.
pub const TESLA_KNOCKBACK: i32 = 8;

/// Mine lifetime by multiplier: 2->30, 4->15, 8->10, else 45.
pub fn mine_life(multiplier: i32) -> i32 {
    match multiplier {
        2 => 30,
        4 => 15,
        8 => 10,
        _ => 45,
    }
}

/// Strong-mine lifetime.
pub const STRONG_MINE_LIFE: i32 = 45;

/// Prox damage: 90 * multiplier.
pub fn prox_damage(multiplier: i32) -> i32 {
    PROX_BASE_DAMAGE * multiplier
}

/// Tesla damage: 3 * multiplier.
pub fn tesla_damage(multiplier: i32) -> i32 {
    TESLA_BASE_DAMAGE * multiplier
}

/// Vegas blow damage: damage * 50.
pub fn tesla_blow_damage(damage: i32) -> i32 {
    damage * TESLA_BLOW_MULTIPLIER
}

/// Tesla health by mode: deathmatch 20, rerelease 50, else 30.
pub fn tesla_health(deathmatch: bool, rerelease: bool) -> i32 {
    if deathmatch {
        20
    } else if rerelease {
        50
    } else {
        30
    }
}

/// Prox seek frame cycle: ++frame, wrap past 13 to 9.
pub fn prox_seek_frame(frame: i32) -> i32 {
    let next = frame + 1;
    if next > PROX_SEEK_FRAME {
        9
    } else {
        next
    }
}

/// Tesla open frame cycle: ++frame, cap at 14.
pub fn tesla_open_frame(frame: i32) -> i32 {
    let next = frame + 1;
    if next > TESLA_OPEN_FRAMES {
        TESLA_OPEN_FRAMES
    } else {
        next
    }
}

/// Tesla skin by frame: 10->1, 12->2, 14->3.
pub fn tesla_skin(frame: i32) -> i32 {
    match frame {
        10 => 1,
        12 => 2,
        14 => 3,
        _ => 0,
    }
}

/// Tesla lifetime deadline.
pub fn tesla_deadline(now: f64) -> f64 {
    now + TESLA_LIFETIME
}

/// Prox wait deadline after opening.
pub fn prox_wait_deadline(now: f64, strong: bool, multiplier: i32) -> f64 {
    now + if strong {
        STRONG_MINE_LIFE as f64
    } else {
        mine_life(multiplier) as f64
    }
}

/// Tesla active knockback: monsters with no flags get 0, else 8.
pub fn tesla_knockback(is_monster: bool, flags: i32) -> i32 {
    if is_monster && (flags & 3) == 0 {
        0
    } else {
        TESLA_KNOCKBACK
    }
}

// ---------------------------------------------------------------------------
// Live lifecycle (`mines.ts`): prox + tesla think/touch/die dispatch.
// Decision kernels only; the host performs create/schedule/damage.
// ---------------------------------------------------------------------------

/// Prox callbacks: think flight/open/seek/explode, touch land/field, die.
pub const PROX_THINK: &[&str] = &["Prox_Think", "prox_open", "prox_seek", "Prox_Explode"];
/// Tesla callbacks: think open/activate/active, touch lava, die.
pub const TESLA_THINK: &[&str] = &["tesla_think", "tesla_activate", "tesla_think_active"];
pub const PROX_TOUCH: &[&str] = &["prox_land", "Prox_Field_Touch"];
pub const TESLA_TOUCH: &[&str] = &["tesla_lava"];
pub const PROX_DIE: &[&str] = &["prox_die"];
pub const TESLA_DIE: &[&str] = &["tesla_die"];

/// Prox wait deadline after opening (strong 45s, else table by multiplier).
pub fn prox_open_wait(multiplier: i32, strong: bool) -> f64 {
    if strong {
        STRONG_MINE_LIFE as f64
    } else {
        mine_life(multiplier) as f64
    }
}

/// Prox open: frame 9 reached -> scan and wait `safe` seconds.
pub fn prox_open_ready(frame: i32) -> bool {
    frame >= PROX_OPEN_FRAME
}

/// Tesla open schedule: 3s delay, frames 0..14, skin at 10/12/14.
pub const TESLA_OPEN_WAIT: f64 = 3.0;
/// Tesla active lifetime.
pub const TESLA_ACTIVE_LIFE: f64 = 30.0;

/// Tesla open advances to activate past frame 14.
pub fn tesla_open_done(frame: i32) -> bool {
    frame > TESLA_OPEN_FRAMES
}

/// Tesla die with lava/blow: damage * 50, radius 200; sound when > 150.
pub fn tesla_blow(damage: i32) -> (i32, i32, bool) {
    let blown = damage * TESLA_BLOW_MULTIPLIER;
    (blown, TESLA_RADIUS, blown > 150)
}

/// Prox explode sound gate: damage > 90.
pub fn prox_explode_sound(damage: f64) -> bool {
    damage > 90.0
}

/// Prox target eligibility: monster/player/damageable, alive, can take damage.
pub fn prox_target(
    is_monster: bool,
    is_player: bool,
    damageable: bool,
    health: f64,
    sight_clear: bool,
) -> bool {
    (is_monster || is_player || damageable) && health > 0.0 && sight_clear
}

/// Grenade effect origin: origin - velocity * 0.02.
pub fn grenade_effect_origin(origin: [f64; 3], velocity: [f64; 3]) -> [f64; 3] {
    [
        origin[0] - velocity[0] * 0.02,
        origin[1] - velocity[1] * 0.02,
        origin[2] - velocity[2] * 0.02,
    ]
}

// ---------------------------------------------------------------------------
// Executing state machines over host traits (`mines.ts` bad area /
// throwMine / prox flight+open+seek+land+field+explode+die /
// tesla open+activate+active+lava+die).
//
// HOST REMAINDER (documented, not faked): `game.create` / `game.move` /
// `game.schedule` / `game.remove` / `game.damage` / `radiusDamage` /
// `sight` / `nearby` / `trace` / sounds / `publishProjectile` stay
// host-bound. Steps below are pure kernels over `MineHost`
// (now/frame clock/edition/mode) and never invent a trace result.
// ---------------------------------------------------------------------------

/// Bad-area trigger entity (`spawnBadArea` / `badAreaEntity`).
#[derive(Clone, Debug, PartialEq)]
pub struct BadArea {
    pub origin: [f64; 3],
    pub min: [f64; 3],
    pub max: [f64; 3],
    pub lifespan: f64,
    pub owner_present: bool,
}

/// Bad-area center: `scale(add(min, max), 0.5)`.
pub fn bad_area_center(min: [f64; 3], max: [f64; 3]) -> [f64; 3] {
    [
        (min[0] + max[0]) * 0.5,
        (min[1] + max[1]) * 0.5,
        (min[2] + max[2]) * 0.5,
    ]
}

/// Bad-area spawn spec (`spawnBadArea`): trigger, stationary, free at
/// `lifespan` (0 = never; `None` schedule).
pub fn bad_area_spec(min: [f64; 3], max: [f64; 3], lifespan: f64, owner_present: bool) -> BadArea {
    BadArea {
        origin: bad_area_center(min, max),
        min,
        max,
        lifespan,
        owner_present,
    }
}

/// Bad-area overlap (`badAreaEntity` AABB): inclusive bounds check.
pub fn bad_area_overlap(
    min: [f64; 3],
    max: [f64; 3],
    area_min: [f64; 3],
    area_max: [f64; 3],
) -> bool {
    min[0] <= area_max[0]
        && max[0] >= area_min[0]
        && min[1] <= area_max[1]
        && max[1] >= area_min[1]
        && min[2] <= area_max[2]
        && max[2] >= area_min[2]
}

/// Bad-area presence: overlap resolves an area entity.
pub fn bad_area_present(min: [f64; 3], max: [f64; 3], areas: &[BadArea]) -> Option<usize> {
    areas.iter().position(|area| {
        bad_area_overlap(
            min,
            max,
            [
                area.origin[0] + area.min[0],
                area.origin[1] + area.min[1],
                area.origin[2] + area.min[2],
            ],
            [
                area.origin[0] + area.max[0],
                area.origin[1] + area.max[1],
                area.origin[2] + area.max[2],
            ],
        )
    })
}

/// Prox mine state (`proxOpen` / `proxSeek` / `proxFlight` fields).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ProxState {
    pub frame: i32,
    pub wait: f64,
    pub timestamp: f64,
    pub damage: f64,
    pub damage_radius: i32,
}

/// Tesla mine state (`teslaOpen` / `teslaActivate` / `teslaActive`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TeslaState {
    pub frame: i32,
    pub wait: f64,
    pub timestamp: f64,
    pub damage: i32,
    pub damage_radius: i32,
    pub skin: i32,
}

/// Host seam for mine thinks (`Q2GameServices` subset).
pub trait MineHost {
    fn now(&self) -> f64;
    fn frame_seconds(&self) -> f64;
    fn random(&mut self) -> f64;
    fn rerelease(&self) -> bool;
    fn deathmatch(&self) -> bool;
    fn strong_mines(&self) -> bool {
        false
    }
}

/// Throw velocity (`throwMine`): direction*speed plus the lob up-pop
/// (200 + (2r-1)*10, scaled by gravity) plus a lateral jitter.
pub fn throw_mine_velocity(
    direction: [f64; 3],
    speed: f64,
    up: [f64; 3],
    right: [f64; 3],
    random_up: f64,
    random_right: f64,
    gravity: f64,
) -> [f64; 3] {
    let pop = (200.0 + (random_up * 2.0 - 1.0) * 10.0) * gravity;
    let lateral = (random_right * 2.0 - 1.0) * 10.0;
    [
        direction[0] * speed + up[0] * pop + right[0] * lateral,
        direction[1] * speed + up[1] * pop + right[1] * lateral,
        direction[2] * speed + up[2] * pop + right[2] * lateral,
    ]
}

/// Mine lob pop (200 +- 10).
pub fn mine_lob(random: f64) -> f64 {
    200.0 + (random * 2.0 - 1.0) * 10.0
}

/// Mine lateral jitter (+- 10).
pub fn mine_lateral(random: f64) -> f64 {
    (random * 2.0 - 1.0) * 10.0
}

/// Prox die dispatch (`proxDie`): a prox inflictor defers through a
/// frame tick; anything else explodes immediately.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxDieAction {
    /// Schedule `proxExplode` after one frame.
    Deferred,
    /// Explode now.
    Explode,
}

/// Prox die dispatch by the inflictor classname.
pub fn prox_die_action(inflictor_classname: Option<&str>, rerelease: bool) -> ProxDieAction {
    let expected = if rerelease { "prox_mine" } else { "prox" };
    if inflictor_classname == Some(expected) {
        ProxDieAction::Deferred
    } else {
        ProxDieAction::Explode
    }
}

/// Prox explode outcome (`proxExplode`): field removal, owner, radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProxExplode {
    pub damage: f64,
    pub radius: i32,
    pub sound: bool,
}

/// Prox explode spec (host removes the field, damages, effects).
pub fn prox_explode(damage: f64) -> ProxExplode {
    ProxExplode {
        damage,
        radius: PROX_RADIUS,
        sound: prox_explode_sound(damage),
    }
}

/// Prox field warm-up (`Prox_Field_Touch`): schedule the 0.5s fuse.
pub fn prox_field_warm() -> f64 {
    PROX_WARN_DELAY
}

/// Prox field touch dispatch: damageable creatures warm the mine
/// (unless it is the owner, already exploding, or chained elsewhere).
pub fn prox_field_arms(
    is_monster_or_player: bool,
    mine_present: bool,
    is_owner_touch: bool,
    think_is_explode: bool,
    chain_matches: bool,
) -> bool {
    is_monster_or_player && mine_present && !is_owner_touch && !think_is_explode && chain_matches
}

/// Prox open tick (`proxOpen`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxOpenAction {
    /// Frame 0..9 still opening (host shows + reschedules open).
    Opening,
    /// Frame 9 with a living target in sight: explode.
    ScanDetonation,
    /// Frame 9 clear: arm the wait and seek.
    ArmSeek,
}

/// Prox open dispatch (mutates `state.frame` while opening).
pub fn prox_open_step(state: &mut ProxState, scan_hit: bool) -> ProxOpenAction {
    if !prox_open_ready(state.frame) {
        state.frame += 1;
        return ProxOpenAction::Opening;
    }
    if scan_hit {
        ProxOpenAction::ScanDetonation
    } else {
        ProxOpenAction::ArmSeek
    }
}

/// Prox open schedule: 0.1 rerelease, 0.05 classic.
pub fn prox_open_schedule(rerelease: bool) -> f64 {
    if rerelease {
        0.1
    } else {
        0.05
    }
}

/// Prox seek schedule (0.1).
pub fn prox_seek_schedule() -> f64 {
    0.1
}

/// Prox after-open schedule (0.2 to seek).
pub fn prox_after_open_schedule() -> f64 {
    0.2
}

/// Prox seek tick (`proxSeek`): past `wait` it explodes; else the
/// frame cycles 9..13 and reschedules 0.1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxSeekAction {
    /// `now > wait`: explode.
    Explode,
    /// Cycle the frame and reschedule.
    Cycle,
}

/// Prox seek dispatch (mutates `state.frame`).
pub fn prox_seek_step(state: &mut ProxState, now: f64) -> ProxSeekAction {
    if now > state.wait {
        return ProxSeekAction::Explode;
    }
    state.frame = prox_seek_frame(state.frame);
    ProxSeekAction::Cycle
}

/// Prox flight tick (`Prox_Think`, rerelease): past `timestamp` it
/// explodes; else it aligns to the velocity and reschedules 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxFlightAction {
    /// `timestamp <= now`: explode.
    Explode,
    /// Align and tick immediately.
    Align,
}

/// Prox flight dispatch.
pub fn prox_flight_step(timestamp: f64, now: f64) -> ProxFlightAction {
    if timestamp <= now {
        ProxFlightAction::Explode
    } else {
        ProxFlightAction::Align
    }
}

/// Prox land outcome (`proxLand`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProxLandAction {
    /// Sky surface: remove.
    Remove,
    /// Lava contents, a non-owner creature hit, or a missing plane
    /// on the authoritative leg: explode.
    Explode,
    /// Touched by its own owner (`contact.other === teamMaster`):
    /// no state change, the mine keeps flying as-is.
    Ignore,
    /// Reflected out.z > 60 (or flat non-push plane): keep flying.
    KeepFlying,
    /// Land: create the field, zero velocity, arm open.
    Land,
}

/// Prox land dispatch. `surface_sky` is nativeFlags bit 4; `lava_below`
/// is `pointContents(origin - normal*10) & 24`; `creature_hit` covers
/// monster/player/damageable with the owner exemption; `out_z` is the
/// reflected z; `push_motion` + `normal_z` gate the bounce leg.
#[allow(clippy::too_many_arguments)]
pub fn prox_land_action(
    surface_sky: bool,
    lava_below: bool,
    creature_hit: bool,
    is_owner_touch: bool,
    out_z: f64,
    push_motion: bool,
    normal_z: f64,
    lava_at_origin: bool,
) -> ProxLandAction {
    if surface_sky {
        return ProxLandAction::Remove;
    }
    if lava_below {
        return ProxLandAction::Explode;
    }
    if creature_hit {
        // The mine keeps flying untouched on its own owner;
        // any other creature contact explodes it.
        return if is_owner_touch {
            ProxLandAction::Ignore
        } else {
            ProxLandAction::Explode
        };
    }
    if out_z > 60.0 {
        return ProxLandAction::KeepFlying;
    }
    if !push_motion || normal_z <= 0.7 {
        if normal_z > 0.7 {
            return ProxLandAction::Explode;
        }
        return ProxLandAction::KeepFlying;
    }
    if lava_at_origin {
        return ProxLandAction::Explode;
    }
    ProxLandAction::Land
}

/// Prox land schedule: 0 rerelease, 0.05 classic to open.
pub fn prox_land_schedule(rerelease: bool) -> f64 {
    if rerelease {
        0.0
    } else {
        0.05
    }
}

/// Tesla open tick (`teslaOpen`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeslaOpenAction {
    /// Lava at the origin: remove without blow.
    Remove,
    /// Advance the frame (host shows + reschedules open).
    Advance,
    /// Past frame 14: arm activation.
    Activate,
}

/// Tesla open dispatch (mutates `state.frame`/`state.skin`).
pub fn tesla_open_step(state: &mut TeslaState, lava_at_origin: bool) -> TeslaOpenAction {
    if lava_at_origin {
        return TeslaOpenAction::Remove;
    }
    if tesla_open_done(state.frame + 1) {
        state.frame = TESLA_OPEN_FRAMES;
        state.skin = 3;
        return TeslaOpenAction::Activate;
    }
    state.frame += 1;
    state.skin = tesla_skin(state.frame);
    TeslaOpenAction::Advance
}

/// Tesla open schedule (0.1).
pub fn tesla_open_schedule() -> f64 {
    0.1
}

/// Tesla lava touch (`tesla_lava`): lava below removes with blow;
/// otherwise a bounce sound (host picks hgrenb1a/hgrenb2a by random).
pub fn tesla_lava_arms_blow(lava_below: bool) -> bool {
    lava_below
}

/// Tesla activate dispatch (`teslaActivate`): water (56) blows the
/// mine; a deathmatch spawn in sight removes it; else arm the field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeslaActivateAction {
    /// Water contents: remove with blow.
    RemoveBlow,
    /// Deathmatch spawn in sight: remove without blow.
    Remove,
    /// Create the trigger field and arm the active loop.
    ArmActive,
}

/// Tesla activate dispatch.
pub fn tesla_activate_action(
    water_contents: bool,
    deathmatch_spawn_sight: bool,
) -> TeslaActivateAction {
    if water_contents {
        TeslaActivateAction::RemoveBlow
    } else if deathmatch_spawn_sight {
        TeslaActivateAction::Remove
    } else {
        TeslaActivateAction::ArmActive
    }
}

/// Tesla active expiry (`teslaActive`): `now > timestamp` removes.
pub fn tesla_active_expired(now: f64, timestamp: f64) -> bool {
    now > timestamp
}

/// Tesla active schedule: 0.1 rerelease, frame seconds classic.
pub fn tesla_active_schedule(rerelease: bool, frame_seconds: f64) -> f64 {
    if rerelease {
        0.1
    } else {
        frame_seconds
    }
}

/// Tesla field bounds half-extent (128).
pub fn tesla_field_bounds() -> f64 {
    TESLA_BOUNDS
}

/// Tesla record: `timestamp = now + 30` on activation.
pub fn tesla_activate_deadline(now: f64) -> f64 {
    now + TESLA_LIFETIME
}

/// Tesla removal spec (`removeTesla`): blow flag scales damage/radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TeslaRemoval {
    pub damage: i32,
    pub radius: i32,
    pub sound: bool,
}

/// Tesla removal spec by blow flag.
pub fn tesla_removal(damage: i32, blow: bool) -> TeslaRemoval {
    if blow {
        let (blown, radius, sound) = tesla_blow(damage);
        TeslaRemoval {
            damage: blown,
            radius,
            sound,
        }
    } else {
        TeslaRemoval {
            damage,
            radius: 0,
            sound: false,
        }
    }
}

/// Tesla `fire` spawn spec (host performs `throwMine`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TeslaFireSpec {
    pub damage: i32,
    pub health: i32,
    pub open_delay: f64,
    pub bounds: f64,
}

/// Tesla fire spec: damage 3*multiplier, health by mode.
pub fn tesla_fire_spec(multiplier: i32, deathmatch: bool, rerelease: bool) -> TeslaFireSpec {
    TeslaFireSpec {
        damage: tesla_damage(multiplier),
        health: tesla_health(deathmatch, rerelease),
        open_delay: TESLA_OPEN_DELAY,
        bounds: TESLA_BOUNDS,
    }
}

/// Prox `fire` spawn spec.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProxFireSpec {
    pub damage: i32,
    pub health: i32,
    pub life: i32,
}

/// Prox fire spec: damage 90*multiplier, life by multiplier.
pub fn prox_fire_spec(multiplier: i32) -> ProxFireSpec {
    ProxFireSpec {
        damage: prox_damage(multiplier),
        health: PROX_HEALTH,
        life: mine_life(multiplier),
    }
}

// ---------------------------------------------------------------------------
// Live scan gates + registration/fire orchestration (`mines.ts`
// `playerStart`, `proxOpen` scan, `teslaActive` scan, `markTeslaArea`,
// `Q2MissionPackMines` callbacks/fire).
//
// HOST REMAINDER (documented, not faked): `nearby` iteration order,
// `sight`/trace results, `create`/`move`/`schedule`/`remove`, `radiusDamage`
// / direct `damage`, sounds, `publishProjectile`, and the `teamChain`
// linkage stay host-bound. Kernels below take those outcomes as explicit
// facts, mirroring the step dispatchers above.
// ---------------------------------------------------------------------------

/// Touch callback owned by `bad_area` triggers (`badarea_touch`).
pub const BAD_AREA_TOUCH: &[&str] = &["badarea_touch"];

/// Spawn-start gate (`playerStart`): rerelease matches the `info_player_`
/// prefix, `misc_teleporter_dest`, and the `item_flag_` prefix; classic
/// matches the four literal classnames.
pub fn player_start(classname: &str, rerelease: bool) -> bool {
    if rerelease {
        classname.starts_with("info_player_")
            || classname == "misc_teleporter_dest"
            || classname.starts_with("item_flag_")
    } else {
        matches!(
            classname,
            "info_player_deathmatch"
                | "info_player_start"
                | "info_player_coop"
                | "misc_teleporter_dest"
        )
    }
}

/// Prox open scan gate (`proxOpen` `nearby(origin, PROX_SCAN_RADIUS)`
/// loop body): true when the actor earns `proxwarn` plus detonation.
/// `can_target` is `hooks.canTarget(teamMaster, actor)`; the classic
/// edition never consults it. `is_prox_mine` is
/// `target.classname === "prox_mine"`. `deathmatch_player_start` is
/// `deathmatch && target present && player_start(classname, rerelease)`.
/// The host supplies `sight_clear` after the `sight` leg (which also arms
/// the deathmatch player-start fallback).
pub fn prox_open_scan_hit(
    is_self: bool,
    can_target: bool,
    is_monster: bool,
    is_player: bool,
    is_prox_mine: bool,
    health: f64,
    deathmatch: bool,
    deathmatch_player_start: bool,
    sight_clear: bool,
    rerelease: bool,
) -> bool {
    if rerelease && (is_self || !can_target) {
        return false;
    }
    let living = (is_monster
        || ((is_player || (rerelease && is_prox_mine)) && (!rerelease || deathmatch)))
        && health > 0.0;
    if !living && !(deathmatch && deathmatch_player_start) {
        return false;
    }
    sight_clear
}

/// Prox field touch rerelease gate (`Prox_Field_Touch`): blocked when
/// `canTarget(mine.teamMaster, contact.other)` fails, or when a
/// non-deathmatch player touches the field. Combine with
/// [`prox_field_arms`]; the mine/field link checks stay in the host.
/// Classic editions never block.
pub fn prox_field_rerelease_blocked(
    can_target: bool,
    deathmatch: bool,
    is_player: bool,
    rerelease: bool,
) -> bool {
    rerelease && (!can_target || (!deathmatch && is_player))
}

/// Prox land motion after `ProxLandAction::Land`: world contacts stay
/// `stationary`; every other contact reaching the land leg is a push +
/// steep-plane bounce (see `proxLand`).
pub fn prox_land_motion(is_world_contact: bool) -> &'static str {
    if is_world_contact {
        "stationary"
    } else {
        "bounce"
    }
}

/// Tesla active scan gate (`teslaActive` per-observation filters):
/// true when the actor takes the `mod.tesla` hit. The host checks
/// self-liveness between hits (a dead Tesla aborts the whole think) and
/// supplies `in_box` via [`bad_area_overlap`] over absolute bounds
/// (`body.origin + bounds` vs the trigger field box) and
/// `trace_hit_this` as `fraction === 1 || hit.actor === actor`.
/// `health_at_least_1` is `(combat.health ?? 0) >= 1`; `team_master_present`
/// gates the rerelease player `canTarget` leg; `high_flags` is
/// `trunc(target.flags / 2^32) % 2 !== 0` (target present). The hit pays
/// `tesla_knockback` and the `damage > 3` `items/damage3.wav` sound.
pub fn tesla_active_hit(
    is_self: bool,
    body_present: bool,
    health_at_least_1: bool,
    is_player: bool,
    is_monster: bool,
    damageable_target: bool,
    deathmatch: bool,
    rerelease: bool,
    team_master_present: bool,
    can_target: bool,
    high_flags: bool,
    in_box: bool,
    trace_hit_this: bool,
) -> bool {
    if is_self || !body_present || !health_at_least_1 {
        return false;
    }
    if is_player && !deathmatch {
        return false;
    }
    if rerelease {
        if is_player && team_master_present && !can_target {
            return false;
        }
        if !deathmatch && high_flags {
            return false;
        }
    }
    if !is_player && !is_monster && !damageable_target {
        return false;
    }
    if !in_box {
        return false;
    }
    trace_hit_this
}

/// Tesla hit sound gate (`damage > 3` plays `items/damage3.wav`).
pub fn tesla_hit_sound(damage: i32) -> bool {
    damage > 3
}

/// Tesla lava bounce sound (`hgrenb1a` above 0.5, else `hgrenb2a`).
pub fn tesla_lava_sound(random: f64) -> &'static str {
    if random > 0.5 {
        "weapons/hgrenb1a.wav"
    } else {
        "weapons/hgrenb2a.wav"
    }
}

/// Tesla bad-area marking (`markTeslaArea`): chain walk, area bounds,
/// and lifespan. `chain_classnames` are the classnames along
/// `tesla.teamChain` outward; any `bad_area` in the chain suppresses the
/// mark. Without a trigger the bounds default to +/-128 with the Tesla
/// body's z minimum and the lifespan is 30; with a trigger the bounds and
/// origin come from it and the lifespan is `tesla.timestamp` when nonzero
/// else `tesla.nextThink` (classic passes the absolute value straight
/// through). The host checks both actors live, spawns via
/// [`bad_area_spec`] over `origin + bounds`, and links the tail's
/// `teamChain` to the new area.
pub struct TeslaAreaMark {
    pub mark: bool,
    pub origin: [f64; 3],
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub lifespan: f64,
}

/// Tesla bad-area marking kernel. See [`TeslaAreaMark`].
pub fn tesla_area_mark(
    chain_classnames: &[&str],
    trigger_present: bool,
    trigger_origin: [f64; 3],
    trigger_bounds_min: [f64; 3],
    trigger_bounds_max: [f64; 3],
    tesla_bounds_min_z: f64,
    tesla_timestamp: f64,
    tesla_next_think: f64,
) -> TeslaAreaMark {
    let mark = !chain_classnames.contains(&"bad_area");
    let (origin, bounds_min, bounds_max) = if !trigger_present {
        (
            [0.0, 0.0, 0.0],
            [-128.0, -128.0, tesla_bounds_min_z],
            [128.0, 128.0, 128.0],
        )
    } else {
        (trigger_origin, trigger_bounds_min, trigger_bounds_max)
    };
    let lifespan = if !trigger_present {
        30.0
    } else if tesla_timestamp != 0.0 {
        tesla_timestamp
    } else {
        tesla_next_think
    };
    TeslaAreaMark {
        mark,
        origin,
        bounds_min,
        bounds_max,
        lifespan,
    }
}

/// Grenade effect name (`grenadeEffect`): `q2:{rocket|grenade}_explosion`
/// plus `_water` in water, by `ground === null` and contents & 56.
pub fn grenade_effect_name(ground_present: bool, wet: bool) -> String {
    format!(
        "q2:{}{}",
        if ground_present { "grenade" } else { "rocket" },
        if wet {
            "_explosion_water"
        } else {
            "_explosion"
        }
    )
}

/// Prox classname by edition (`fireProx` rerelease rename).
pub fn prox_classname(rerelease: bool) -> &'static str {
    if rerelease {
        "prox_mine"
    } else {
        "prox"
    }
}

/// Shared `throwMine` render flag (`renderFlags = 0x8000`).
pub const THROW_RENDER_FLAGS: i32 = 0x8000;
/// `fireProx`/`fireTesla` clip-mask add (`clipMask |= 24`).
pub const FIRE_CLIP_ADD: i32 = 24;
/// `fireProx`/`fireTesla` flags add (`flags |= 0x2000`).
pub const FIRE_FLAGS_ADD: i32 = 0x2000;
/// `fireProx`/`fireTesla` rerelease flags add (`flags |= 0x20000`).
pub const FIRE_FLAGS_RERELEASE_ADD: i32 = 0x20000;
/// Rerelease fire flags high bit (`+ 2**32`).
pub const FIRE_FLAGS_HIGH: i64 = 1 << 32;
/// `fireTesla` rerelease clip-mask clear (`clipMask &= ~0x4000000`).
pub const TESLA_CLIP_CLEAR: i32 = 0x4000000;
/// Base gravity for the `throwMine` scale.
pub const MINE_BASE_GRAVITY: f64 = 800.0;

/// `throwMine` gravity scale: rerelease non-nuke mines fly `gravity / 800`
/// (the host supplies `hooks.gravity` or the actor input gravity, default
/// [`MINE_BASE_GRAVITY`]); classic and nukes fly at 1.
pub fn mine_gravity_scale(rerelease: bool, is_nuke: bool, gravity: f64) -> f64 {
    if rerelease && !is_nuke {
        gravity / MINE_BASE_GRAVITY
    } else {
        1.0
    }
}

/// `fireProx`/`fireTesla` flags add by edition: `0x2000`, plus rerelease
/// `0x20000` and the `2**32` high bit (the `trunc(flags / 2**32) % 2`
/// rerelease field-touch gate reads that bit).
pub fn fire_flags_add(rerelease: bool) -> i64 {
    let base = FIRE_FLAGS_ADD as i64;
    if rerelease {
        (base | FIRE_FLAGS_RERELEASE_ADD as i64) + FIRE_FLAGS_HIGH
    } else {
        base
    }
}

/// Prox explode owner (`proxExplode`): a live `teamMaster` owns the blast
/// and always earns the impact noise; otherwise the mine itself owns it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProxExplodeOwner {
    pub is_team_master: bool,
    pub noise: bool,
}

/// Prox explode owner kernel. See [`ProxExplodeOwner`].
pub fn prox_explode_owner(team_present: bool, team_live: bool) -> ProxExplodeOwner {
    ProxExplodeOwner {
        is_team_master: team_present && team_live,
        noise: team_present,
    }
}

/// Prox live-fire plan (`fireProx` over `throwMine`): full spawn fields
/// the host stamps (`die_seed` is armed on land by `proxLand`, not at
/// fire). Think/touch/die execution lives in the step kernels above
/// (`prox_open_step`, `prox_seek_step`, `prox_flight_step`,
/// `prox_land_action`, `prox_die_action`, [`prox_explode`]). The
/// `teamMaster`/`damageable` spawn fields and `publishProjectile`
/// (`q2:weapon_proxlauncher`, `grenade`) stay host-side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProxFirePlan {
    pub classname: &'static str,
    pub think_seed: &'static str,
    pub touch_seed: &'static str,
    pub die_seed: &'static str,
    pub damage: i32,
    pub health: i32,
    pub life: i32,
    pub clip_add: i32,
    pub flags_add: i64,
    pub bounds_half: f64,
    pub initial_delay: f64,
    pub weapon: &'static str,
    pub role: &'static str,
}

/// Tesla live-fire plan (`fireTesla` over `throwMine`).
/// Execution delegates to `tesla_open_step` / `tesla_activate_action` /
/// `tesla_active_hit` / [`tesla_lava_arms_blow`] / [`tesla_removal`]. The
/// `teamMaster`/`damageable` spawn fields and `publishProjectile`
/// (`q2:ammo_tesla`, `grenade`) stay host-side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TeslaFirePlan {
    pub classname: &'static str,
    pub think_seed: &'static str,
    pub touch_seed: &'static str,
    pub die_seed: &'static str,
    pub damage: i32,
    pub health: i32,
    pub open_delay: f64,
    pub clip_add: i32,
    pub clip_clear: i32,
    pub flags_add: i64,
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub active_life: f64,
    pub weapon: &'static str,
    pub role: &'static str,
}

/// Assembled mine module (`Q2MissionPackMines` equivalent): registration
/// lists, callback dispatch, and fire plans. Step execution stays in the
/// free kernels above; reason state travels in `ProxState`/`TeslaState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MineModule {
    pub rerelease: bool,
    pub deathmatch: bool,
    pub strong_mines: bool,
}

/// Dispatch a mine callback by name: think/touch/die names from the
/// `callbacks` tables; `pain` (absent in `mines.ts`) is always Unknown.
pub fn dispatch_callback(kind: CallbackKind, name: &str) -> CallbackOutcome {
    let known = match kind {
        CallbackKind::Think => PROX_THINK.contains(&name) || TESLA_THINK.contains(&name),
        CallbackKind::Touch => {
            PROX_TOUCH.contains(&name)
                || TESLA_TOUCH.contains(&name)
                || BAD_AREA_TOUCH.contains(&name)
        }
        CallbackKind::Die => PROX_DIE.contains(&name) || TESLA_DIE.contains(&name),
        CallbackKind::Pain => false,
    };
    if known {
        CallbackOutcome::Handled {
            kind,
            name: name.to_string(),
        }
    } else {
        CallbackOutcome::Unknown {
            kind,
            name: name.to_string(),
        }
    }
}

impl MineModule {
    /// Merged think callback names (`callbacks.think`).
    pub fn think_names(&self) -> Vec<&'static str> {
        let mut names = PROX_THINK.to_vec();
        names.extend(TESLA_THINK.iter().copied());
        names
    }

    /// Merged touch callback names (`callbacks.touch`).
    pub fn touch_names(&self) -> Vec<&'static str> {
        let mut names = PROX_TOUCH.to_vec();
        names.extend(TESLA_TOUCH.iter().copied());
        names.extend(BAD_AREA_TOUCH.iter().copied());
        names
    }

    /// Merged die callback names (`callbacks.die`).
    pub fn die_names(&self) -> Vec<&'static str> {
        let mut names = PROX_DIE.to_vec();
        names.extend(TESLA_DIE.iter().copied());
        names
    }

    /// `fireProx` spawn plan: `prox`/`prox_mine` by edition; rerelease
    /// flies `Prox_Think` off a zero delay with `timestamp = now + life`,
    /// classic schedules `Prox_Explode` after `life` seconds.
    pub fn fire_prox(&self, multiplier: i32) -> ProxFirePlan {
        let life = mine_life(multiplier);
        ProxFirePlan {
            classname: prox_classname(self.rerelease),
            think_seed: if self.rerelease {
                "Prox_Think"
            } else {
                "Prox_Explode"
            },
            touch_seed: "prox_land",
            die_seed: "prox_die",
            damage: prox_damage(multiplier),
            health: PROX_HEALTH,
            life,
            clip_add: FIRE_CLIP_ADD,
            flags_add: fire_flags_add(self.rerelease),
            bounds_half: 6.0,
            initial_delay: if self.rerelease { 0.0 } else { life as f64 },
            weapon: "q2:weapon_proxlauncher",
            role: "grenade",
        }
    }

    /// `fireTesla` spawn plan: `tesla`/`tesla_mine` by edition;
    /// `tesla_think` arms after [`TESLA_OPEN_DELAY`]; the active loop runs
    /// [`TESLA_LIFETIME`] from activation.
    pub fn fire_tesla(&self, multiplier: i32) -> TeslaFirePlan {
        TeslaFirePlan {
            classname: tesla_classname(self.rerelease),
            think_seed: "tesla_think",
            touch_seed: "tesla_lava",
            die_seed: "tesla_die",
            damage: tesla_damage(multiplier),
            health: tesla_health(self.deathmatch, self.rerelease),
            open_delay: TESLA_OPEN_DELAY,
            clip_add: FIRE_CLIP_ADD,
            clip_clear: if self.rerelease { TESLA_CLIP_CLEAR } else { 0 },
            flags_add: fire_flags_add(self.rerelease),
            bounds_min: [-12.0, -12.0, 0.0],
            bounds_max: [12.0, 12.0, 20.0],
            active_life: TESLA_LIFETIME,
            weapon: "q2:ammo_tesla",
            role: "grenade",
        }
    }
}

// ---------------------------------------------------------------------------
// Live-think connective kernels (`mines.ts` fire->open wait binding,
// field/land/activate fields, active-scan geometry, owner gates).
//
// HOST REMAINDER: `game.create` / `game.move` / `game.schedule` /
// `game.remove`, `sight` / `trace` results, sounds, `radiusDamage` /
// `damage`, `publishProjectile`, and the `teamChain` / `teamMaster`
// linkage stay host-bound; the kernels below pin the pure values those
// steps pass to the host.
// ---------------------------------------------------------------------------

/// Tesla active scan height above the mine origin (`+z 16`).
pub const TESLA_SCAN_Z: f64 = 16.0;
/// Tesla active beam effect kind.
pub const TESLA_BEAM_EFFECT: &str = "bfg-lightning";
/// Landed prox velocity (`velocity = zero` in `proxLand`).
pub const PROX_LAND_VELOCITY: [f64; 3] = [0.0, 0.0, 0.0];
/// `throwMine` spawn flag (`damageableTarget = true`).
pub const THROW_DAMAGEABLE_TARGET: bool = true;

/// Fire->open wait binding (`proxOpen`): `wait = now + mineLife(damage / 90)`,
/// or 45 under strong mines. Inverse of [`prox_damage`].
pub fn prox_multiplier_from_damage(damage: f64) -> i32 {
    (damage / PROX_BASE_DAMAGE as f64) as i32
}

/// Prox open wait seconds derived from the fired damage.
pub fn prox_open_wait_seconds(damage: f64, strong: bool) -> f64 {
    if strong {
        STRONG_MINE_LIFE as f64
    } else {
        mine_life(prox_multiplier_from_damage(damage)) as f64
    }
}

/// Prox open frame-0 sound (`weapons/proxopen.wav`).
pub fn prox_open_sound(frame: i32) -> bool {
    frame == 0
}

/// Prox open owner clear (`classic || deathmatch` clears `owner`).
pub fn prox_open_clears_owner(rerelease: bool, deathmatch: bool) -> bool {
    !rerelease || deathmatch
}

/// Prox explode field removal: only when the chained field exists and
/// `field.owner === entity.actor.id`.
pub fn prox_explode_removes_field(field_present: bool, field_owner_is_self: bool) -> bool {
    field_present && field_owner_is_self
}

/// Prox field touch cleanup: the field is removed when the mine is gone
/// or the `teamChain` link no longer points at this field.
pub fn prox_field_removes_field(mine_present: bool, chain_matches: bool) -> bool {
    !mine_present || !chain_matches
}

/// Prox flight pitch alignment (`angles.x = velocityAngles.x - 90`).
pub fn prox_flight_pitch(pitch: f64) -> f64 {
    pitch - 90.0
}

/// Prox land pitch alignment (`angles.x = normalAngles.x + 90`).
pub fn prox_land_pitch(pitch: f64) -> f64 {
    pitch + 90.0
}

/// Prox field trigger bounds (+/-96 in `proxLand`).
pub fn prox_field_bounds() -> ([f64; 3], [f64; 3]) {
    (
        [-PROX_FIELD_BOUNDS, -PROX_FIELD_BOUNDS, -PROX_FIELD_BOUNDS],
        [PROX_FIELD_BOUNDS, PROX_FIELD_BOUNDS, PROX_FIELD_BOUNDS],
    )
}

/// `throwMine` player collision (`playerCollision` except nukes).
pub fn mine_needs_player_collision(classname: &str) -> bool {
    classname != "nuke"
}

/// Authoritative prox land dispatch (`proxLand`): sky removes; lava below
/// (contents at `origin - normal*10`, normal present) explodes; a creature
/// contact explodes unless it is the owner (no-op `Ignore`); non-world
/// contacts then run the reflected-velocity bounce leg (missing plane
/// explodes, `out.z > 60` keeps flying, non-push/flat planes explode when
/// steep else keep flying, push + steep planes continue as a bounce);
/// world contacts skip the bounce leg; a missing plane or lava at the
/// origin explodes; otherwise the mine lands. `out_z` is the reflected
/// velocity z (`v - normal * dot(v, normal) * 1.5`); the landed motion
/// follows [`prox_land_motion`].
#[allow(clippy::too_many_arguments)]
pub fn prox_land_decision(
    surface_sky: bool,
    normal_present: bool,
    lava_below: bool,
    creature_hit: bool,
    is_owner_touch: bool,
    is_world_contact: bool,
    out_z: f64,
    push_motion: bool,
    normal_z: f64,
    lava_at_origin: bool,
) -> ProxLandAction {
    if surface_sky {
        return ProxLandAction::Remove;
    }
    if normal_present && lava_below {
        return ProxLandAction::Explode;
    }
    if creature_hit {
        return if is_owner_touch {
            ProxLandAction::Ignore
        } else {
            ProxLandAction::Explode
        };
    }
    if !is_world_contact {
        if !normal_present {
            return ProxLandAction::Explode;
        }
        if out_z > 60.0 {
            return ProxLandAction::KeepFlying;
        }
        if !push_motion || normal_z <= 0.7 {
            return if normal_z > 0.7 {
                ProxLandAction::Explode
            } else {
                ProxLandAction::KeepFlying
            };
        }
    }
    if !normal_present {
        return ProxLandAction::Explode;
    }
    if lava_at_origin {
        return ProxLandAction::Explode;
    }
    ProxLandAction::Land
}

/// Tesla open frame-0 sound (`weapons/teslaopen.wav`).
pub fn tesla_open_sound(frame: i32) -> bool {
    frame == 0
}

/// Tesla open frame-10 weapon noise (`playerNoiseForActor` weapon).
pub fn tesla_open_noise(frame: i32) -> bool {
    frame == 10
}

/// Tesla activate owner clear (deathmatch clears `owner` and refreshes
/// motion; classic/rerelease keep it until removal).
pub fn tesla_activate_clears_owner(deathmatch: bool) -> bool {
    deathmatch
}

/// Tesla trigger field bounds (`teslaActivate`): +/-128 in x/y, the mine
/// body's lower z, up to 128 in z.
pub fn tesla_trigger_bounds(body_min_z: f64) -> ([f64; 3], [f64; 3]) {
    (
        [-TESLA_BOUNDS, -TESLA_BOUNDS, body_min_z],
        [TESLA_BOUNDS, TESLA_BOUNDS, TESLA_BOUNDS],
    )
}

/// Tesla active scan start (`teslaActive`): origin + (0, 0, 16).
pub fn tesla_scan_start(origin: [f64; 3]) -> [f64; 3] {
    [origin[0], origin[1], origin[2] + TESLA_SCAN_Z]
}

/// Tesla active hit direction (`subtract(body.origin, start)`).
pub fn tesla_hit_direction(start: [f64; 3], target_origin: [f64; 3]) -> [f64; 3] {
    [
        target_origin[0] - start[0],
        target_origin[1] - start[1],
        target_origin[2] - start[2],
    ]
}

/// Tesla active beam (`emit beam bfg-lightning`, one frame duration).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TeslaBeam {
    pub effect: &'static str,
    pub start: [f64; 3],
    pub end: [f64; 3],
    pub duration: f64,
}

/// Tesla active beam spec over a traced hit.
pub fn tesla_beam(start: [f64; 3], end: [f64; 3], frame_seconds: f64) -> TeslaBeam {
    TeslaBeam {
        effect: TESLA_BEAM_EFFECT,
        start,
        end,
        duration: frame_seconds,
    }
}

/// Tesla removal owner (`removeTesla`): `owner = teamMaster` (none when
/// no team master is chained) and `enemy = null`.
pub fn tesla_removal_owner_present(team_master_present: bool) -> bool {
    team_master_present
}

/// Tesla active self-liveness abort (`!isLive(entity.actor.id)`: the whole
/// think returns undefined mid-scan and stops).
pub fn tesla_self_live_aborts(is_live: bool) -> bool {
    !is_live
}

/// Vec3 alias (host live layer).
pub type Vec3 = [f64; 3];

fn vec_add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn vec_scale(a: Vec3, s: f64) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn vec_sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn vec_dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn vector_to_angles_native(v: Vec3) -> Vec3 {
    if v[0] == 0.0 && v[1] == 0.0 {
        return [if v[2] > 0.0 { -90.0 } else { -270.0 }, 0.0, 0.0];
    }
    let mut yaw = v[1].atan2(v[0]) * 180.0 / std::f64::consts::PI;
    if yaw < 0.0 {
        yaw += 360.0;
    }
    let fwd = (v[0] * v[0] + v[1] * v[1]).sqrt();
    let mut pitch = v[2].atan2(fwd) * 180.0 / std::f64::consts::PI;
    if pitch < 0.0 {
        pitch += 360.0;
    }
    [-pitch, yaw, 0.0]
}
fn angle_vectors_native(angles: Vec3) -> (Vec3, Vec3, Vec3) {
    let yaw = angles[1] * std::f64::consts::PI / 180.0;
    let pitch = angles[0] * std::f64::consts::PI / 180.0;
    let roll = angles[2] * std::f64::consts::PI / 180.0;
    let (sy, cy) = (yaw.sin(), yaw.cos());
    let (sp, cp) = (pitch.sin(), pitch.cos());
    let (sr, cr) = (roll.sin(), roll.cos());
    let forward = [cp * cy, cp * sy, -sp];
    let right = [-sr * sp * cy + cr * sy, -sr * sp * sy - cr * cy, -sr * cp];
    let up = [cr * sp * cy + sr * sy, cr * sp * sy - sr * cy, cr * cp];
    (forward, right, up)
}
fn local_projectile_mask(rerelease: bool) -> i32 {
    if rerelease {
        0x46004003
    } else {
        0x6000003
    }
}
/// Tesla bad-area marking with the outer liveness gate (`markTeslaArea`):
/// neither self nor the Tesla live suppresses the mark. Bounds and
/// lifespan delegate to [`tesla_area_mark`].
pub fn tesla_area_mark_live(
    self_live: bool,
    tesla_live: bool,
    chain_classnames: &[&str],
    trigger_present: bool,
    trigger_origin: [f64; 3],
    trigger_bounds_min: [f64; 3],
    trigger_bounds_max: [f64; 3],
    tesla_bounds_min_z: f64,
    tesla_timestamp: f64,
    tesla_next_think: f64,
) -> TeslaAreaMark {
    let mut mark = tesla_area_mark(
        chain_classnames,
        trigger_present,
        trigger_origin,
        trigger_bounds_min,
        trigger_bounds_max,
        tesla_bounds_min_z,
        tesla_timestamp,
        tesla_next_think,
    );
    mark.mark = mark.mark && self_live && tesla_live;
    mark
}

// ---------------------------------------------------------------------------
// Live host/application layer over shared tables.
//
// Port of TS `mines.ts` (`Q2MissionPackMines` over shared tables).
// Pure kernels above stay the decision core; this layer threads the host
// seams exactly as TS defines (`create`/`move`/`schedule`/`remove`/
// `damage`/`radiusDamage`/`sight`/`trace`/`nearby`/`pointContents`/
// `emit`/`combat`/`actors`/`bodies`).
//
// HOST REMAINDER (documented, not faked): world trace, `game.entities`
// iteration, `canTarget`, `playerNoiseForActor`, `publishProjectile`'s
// weapon launch, and the `teamChain`/`teamMaster` linkage stay
// host-bound; the trait defaults are fail-closed (no actor resolves,
// no trace hits, no scan hits), so an unimplemented host can never
// invent a detonation.
//
// Shape mirrors `q2_dabeam::DabeamLive` / `q2_rerelease_beam::BeamLive` /
// `q2_spheres::SphereLiveHost`: a zero-sized `MineLive` singleton plus a
// `MineLiveHost` seam with honest no-op defaults, free `*_live` wrappers,
// and the shared `Q2LiveCallbacks` registration.
// ---------------------------------------------------------------------------

/// Means of death for prox (`mod.prox = 46`).
pub const PROX_MEANS: i32 = 46;
/// Means of death for tesla (`mod.tesla = 45`).
pub const TESLA_MEANS: i32 = 45;
/// Tesla removal fall means (TS `removeTesla` literal `7`).
pub const TESLA_REMOVAL_MEANS: i32 = 7;

/// Raw trace projection (`game.host.trace`): end, fraction, actor hit,
/// plane contact.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MineRawTrace {
    pub end: Vec3,
    pub fraction: f64,
    pub hit_actor: Option<i32>,
    pub contact_is_plane: bool,
    pub normal: Vec3,
}

/// Touch contact (`Q2Touch` projection for `proxLand`/`teslaLava`):
/// the other actor, surface flags (sky = bit 4), optional plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MineContact {
    pub other: i32,
    pub surface_native_flags: i32,
    pub plane_normal: Option<Vec3>,
}

/// Host seam for mine execution mirroring `Q2GameServices` + the
/// `Q2MissionPackMines` hooks (`canTarget`, `playerNoiseForActor`,
/// `gravity`, `strongMines`, `publishProjectile`).
pub trait MineLiveHost {
    /// `game.host.now()`.
    fn now(&self) -> f64 {
        0.0
    }
    /// `game.host.frameSeconds()`.
    fn frame_seconds(&self) -> f64 {
        0.0
    }
    /// `game.host.random()`.
    fn random(&mut self) -> f64 {
        0.0
    }
    /// `game.options.edition === "rerelease"`.
    fn rerelease(&self) -> bool {
        false
    }
    /// `game.options.mode === "deathmatch"`.
    fn deathmatch(&self) -> bool {
        false
    }
    /// `hooks.strongMines === true`.
    fn strong_mines(&self) -> bool {
        false
    }
    /// `hooks.gravity?.() ?? base.inputs.gravity ?? 800` (host supplies
    /// the absolute gravity; live divides by [`MINE_BASE_GRAVITY`]).
    fn gravity_for(&self, _actor: i32) -> f64 {
        MINE_BASE_GRAVITY
    }
    /// `base.inputs.get(actor)?.playersCollide !== false` (rerelease
    /// player-collision clear); `None`/`true` = collides.
    fn players_collide(&self, _actor: i32) -> bool {
        true
    }
    /// `hooks.base.hooks.canTarget(teamMaster, actor)` (rerelease
    /// gates only; classic never checks).
    fn can_target(&self, _from: Option<i32>, _to: i32) -> bool {
        false
    }
    /// `hooks.base.playerNoiseForActor(owner, game, origin, kind)`.
    fn player_noise(&mut self, _actor: Option<i32>, _origin: Vec3, _kind: &str) {}
    /// World actor (`game.host.worldActor()`).
    fn world_actor(&self) -> i32 {
        0
    }
    /// `game.host.actors.isLive(actor)`.
    fn is_live(&self, _actor: i32) -> bool {
        true
    }
    /// `game.host.isPlayer(actor)`.
    fn is_player(&self, _actor: i32) -> bool {
        false
    }
    /// `game.host.isMonster(actor)`.
    fn is_monster(&self, _actor: i32) -> bool {
        false
    }
    /// `game.entity(actor)` presence.
    fn has_entity(&self, _actor: i32) -> bool {
        false
    }
    /// `entity.classname`.
    fn classname_of(&self, _actor: i32) -> Option<String> {
        None
    }
    /// `game.body(actor).origin`.
    fn body_origin(&self, _actor: i32) -> Vec3 {
        [0.0, 0.0, 0.0]
    }
    /// `game.body(actor).velocity`.
    fn body_velocity(&self, _actor: i32) -> Vec3 {
        [0.0, 0.0, 0.0]
    }
    /// `game.body(actor).angles`.
    fn body_angles(&self, _actor: i32) -> Vec3 {
        [0.0, 0.0, 0.0]
    }
    /// `game.body(actor).bounds`.
    fn body_bounds(&self, _actor: i32) -> (Vec3, Vec3) {
        ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0])
    }
    /// `game.body(actor).ground !== null` (grenade effect routing).
    fn ground_present(&self, _actor: i32) -> bool {
        false
    }
    /// `game.host.bodies.read(actor)` origin (for `badAreaEntity`).
    fn read_body_origin(&self, _actor: i32) -> Option<Vec3> {
        None
    }
    /// `game.host.bodies.read(actor)` bounds.
    fn read_body_bounds(&self, _actor: i32) -> Option<(Vec3, Vec3)> {
        None
    }
    /// `game.host.combat.read(actor)?.health`.
    fn combat_health(&self, _actor: i32) -> Option<f64> {
        None
    }
    /// `game.host.pointContents(pos)`.
    fn point_contents(&self, _pos: Vec3) -> i32 {
        0
    }
    /// `game.host.trace({start, end, ignore, mask})`.
    fn trace(&self, _start: Vec3, end: Vec3, _ignore: i32, _mask: i32) -> MineRawTrace {
        MineRawTrace {
            end,
            fraction: 1.0,
            hit_actor: None,
            contact_is_plane: false,
            normal: [0.0, 0.0, 0.0],
        }
    }
    /// `sight(game, from, target)` (mask 25 trace).
    fn sight(&self, _from: i32, _to: i32) -> bool {
        true
    }
    /// `game.host.nearby(origin, radius)`.
    fn nearby(&self, _origin: Vec3, _radius: f64) -> Vec<i32> {
        Vec::new()
    }
    /// `game.host.actors.observations()`.
    fn observations(&self) -> Vec<i32> {
        Vec::new()
    }
    /// `game.entities.values()` actor list.
    fn entity_list(&self) -> Vec<i32> {
        Vec::new()
    }
    /// `entity.owner`.
    fn owner_of(&self, _actor: i32) -> Option<i32> {
        None
    }
    /// `entity.teamMaster`.
    fn team_master_of(&self, _actor: i32) -> Option<i32> {
        None
    }
    /// `entity.teamChain`.
    fn team_chain_of(&self, _actor: i32) -> Option<i32> {
        None
    }
    /// `entity.frame`.
    fn frame_of(&self, _actor: i32) -> i32 {
        0
    }
    /// `entity.damage` (prox `f64`, tesla `i32` share the field).
    fn damage_of(&self, _actor: i32) -> f64 {
        0.0
    }
    /// `entity.damageRadius`.
    fn damage_radius_of(&self, _actor: i32) -> i32 {
        0
    }
    /// `entity.wait`.
    fn wait_of(&self, _actor: i32) -> f64 {
        0.0
    }
    /// `entity.timestamp`.
    fn timestamp_of(&self, _actor: i32) -> f64 {
        0.0
    }
    /// `entity.nextThink ?? 0` (classic bad-area lifespan).
    fn next_think_of(&self, _actor: i32) -> f64 {
        0.0
    }
    /// `entity.flags` (`i64` for the `2**32` rerelease bit).
    fn flags_of(&self, _actor: i32) -> i64 {
        0
    }
    /// `entity.clipMask`.
    fn clip_mask_of(&self, _actor: i32) -> i32 {
        0
    }
    /// `entity.motion` (kind string).
    fn motion_of(&self, _actor: i32) -> String {
        String::new()
    }
    /// `entity.touch === badarea_touch` check (`badAreaEntity` filter).
    fn touch_is_bad_area(&self, _actor: i32) -> bool {
        false
    }
    /// `entity.solid` (kind string; `trigger` for bad areas/fields).
    fn solid_of(&self, _actor: i32) -> String {
        String::new()
    }
    /// `entity.think === proxExplode` (field-touch early-out).
    fn think_is_prox_explode(&self, _actor: i32) -> bool {
        false
    }
    /// `entity.damageableTarget === true`.
    fn damageable_target(&self, _actor: i32) -> bool {
        false
    }
    /// `entity.enemy`.
    fn enemy_of(&self, _actor: i32) -> Option<i32> {
        None
    }
    /// `entity.skin`.
    fn skin_of(&self, _actor: i32) -> i32 {
        0
    }
    /// `entity.projectile` (rerelease land clears it).
    fn projectile_of(&self, _actor: i32) -> bool {
        false
    }
    /// `entity.viewHeight` for `sight`.
    fn view_height_of(&self, _actor: i32) -> Option<f64> {
        None
    }

    /// `game.create(classname)`.
    fn create(&mut self, _classname: &str) -> Option<i32> {
        None
    }
    /// `game.remove(entity)`.
    fn remove(&mut self, _actor: i32) {}
    /// `game.schedule(actor, delay, think)`.
    fn schedule(&mut self, _actor: i32, _delay: f64, _think: &str) {}
    /// `game.move` patch (`None` leaves the channel untouched).
    fn move_entity(
        &mut self,
        _actor: i32,
        _origin: Option<Vec3>,
        _angles: Option<Vec3>,
        _velocity: Option<Vec3>,
        _bounds: Option<(Vec3, Vec3)>,
    ) {
    }
    /// `game.show(actor)`.
    fn show(&mut self, _actor: i32) {}
    /// `game.solid(actor, solid)`.
    fn set_solid(&mut self, _actor: i32, _solid: &str) {}
    /// `game.motion(actor, kind)`.
    fn set_motion(&mut self, _actor: i32, _kind: &str) {}
    /// `entity.touch` write (`None` = `null`).
    fn set_touch(&mut self, _actor: i32, _touch: Option<&str>) {}
    /// `entity.die` write.
    fn set_die(&mut self, _actor: i32, _die: Option<&str>) {}
    /// `entity.owner` write.
    fn set_owner(&mut self, _actor: i32, _owner: Option<i32>) {}
    /// `entity.teamMaster` write.
    fn set_team_master(&mut self, _actor: i32, _master: Option<i32>) {}
    /// `entity.teamChain` write.
    fn set_team_chain(&mut self, _actor: i32, _chain: Option<i32>) {}
    /// `entity.frame` write.
    fn set_frame(&mut self, _actor: i32, _frame: i32) {}
    /// `entity.wait` write.
    fn set_wait(&mut self, _actor: i32, _wait: f64) {}
    /// `entity.timestamp` write (rerelease flight / tesla deadline).
    fn set_timestamp(&mut self, _actor: i32, _ts: f64) {}
    /// `entity.nextThink` write (classic bad-area lifespan path).
    fn set_next_think(&mut self, _actor: i32, _ts: f64) {}
    /// `entity.damage` write (f64 share; tesla casts).
    fn set_damage(&mut self, _actor: i32, _damage: f64) {}
    /// `entity.damageRadius` write.
    fn set_damage_radius(&mut self, _actor: i32, _radius: i32) {}
    /// `entity.clipMask` write.
    fn set_clip_mask(&mut self, _actor: i32, _mask: i32) {}
    /// `entity.flags` write (`i64`).
    fn set_flags(&mut self, _actor: i32, _flags: i64) {}
    /// `entity.renderFlags` write.
    fn set_render_flags(&mut self, _actor: i32, _flags: i32) {}
    /// `entity.classname` write (rerelease renames).
    fn set_classname(&mut self, _actor: i32, _classname: &str) {}
    /// `entity.angularVelocity` write.
    fn set_angular_velocity(&mut self, _actor: i32, _vel: Vec3) {}
    /// `entity.enemy` write.
    fn set_enemy(&mut self, _actor: i32, _enemy: Option<i32>) {}
    /// `entity.skin` write.
    fn set_skin(&mut self, _actor: i32, _skin: i32) {}
    /// `entity.movedir` write (projectile base).
    fn set_movedir(&mut self, _actor: i32, _dir: Vec3) {}
    /// `entity.speed` write (projectile base).
    fn set_speed(&mut self, _actor: i32, _speed: f64) {}
    /// `entity.model` write (projectile base).
    fn set_model(&mut self, _actor: i32, _model: &str) {}
    /// `entity.effects` write (projectile base).
    fn set_effects(&mut self, _actor: i32, _effects: i32) {}
    /// `entity.viewHeight` write.
    fn set_view_height(&mut self, _actor: i32, _height: f64) {}
    /// `entity.damageableTarget` write.
    fn set_damageable_target(&mut self, _actor: i32, _v: bool) {}
    /// `entity.projectile` write.
    fn set_projectile(&mut self, _actor: i32, _v: bool) {}
    /// `game.markDodgeable(entity)` (projectile base).
    fn mark_dodgeable(&mut self, _actor: i32) {}
    /// `game.host.combat.setTraits(actor, {canTakeDamage})`.
    fn combat_set_can_take_damage(&mut self, _actor: i32, _can: bool) {}
    /// `game.host.combat.create(actor, {health, ...})`.
    fn combat_create(&mut self, _actor: i32, _health: f64) {}
    /// `game.sound(actor, path, volume)` (`items/damage3`, prox/tesla
    /// open/warn, hgren bounces).
    fn play_sound(&mut self, _actor: i32, _path: &str, _volume: i32) {}
    /// `game.host.emit({kind:"effect", ...})`.
    fn emit_effect(&mut self, _effect: &str, _origin: Vec3, _dir: Vec3, _count: i32, _color: i32) {}
    /// `hooks.emit({kind:"beam", effect:"bfg-lightning", ...})`.
    fn emit_beam(&mut self, _actor: i32, _start: Vec3, _end: Vec3, _duration: f64) {}
    /// `game.radiusDamage(entity, owner, damage, attacker, radius, means)`.
    fn radius_damage(
        &mut self,
        _entity: i32,
        _owner: i32,
        _damage: f64,
        _attacker: Option<i32>,
        _radius: i32,
        _means: i32,
    ) {
    }
    /// `game.damage(target, inflictor, attacker, damage, knock, dir, point, normal, means)`.
    #[allow(clippy::too_many_arguments)]
    fn deal_damage(
        &mut self,
        _target: i32,
        _inflictor: i32,
        _attacker: Option<i32>,
        _damage: i32,
        _knock: i32,
        _dir: Vec3,
        _point: Vec3,
        _normal: Vec3,
        _means: i32,
    ) {
    }
    /// `publishProjectile(entity, game, "", {weapon, role})`.
    fn publish_projectile(&mut self, _entity: i32, _weapon: &str, _role: &str) {}
    /// `game.sourceCallbacks.register(this.callbacks)`.
    fn register_callbacks(&mut self) {}
}

/// Zero-sized application singleton (`Q2MissionPackMines` equivalent):
/// registration plus the full think/touch/die/fire lifecycle over
/// [`MineLiveHost`]. State travels in [`ProxState`]/[`TeslaState`] via
/// the host entity fields (`frame`/`wait`/`timestamp`/`damage`).
pub struct MineLive;

impl MineLive {
    /// Register the merged mine callbacks (`callbacks` getter).
    pub fn register(host: &mut dyn MineLiveHost) {
        host.register_callbacks();
    }

    /// `spawnBadArea(game, min, max, lifespan, owner)`.
    pub fn spawn_bad_area(
        host: &mut dyn MineLiveHost,
        min: Vec3,
        max: Vec3,
        lifespan: f64,
        owner: Option<i32>,
    ) -> Option<i32> {
        host.register_callbacks();
        let area = host.create("bad_area")?;
        let origin = bad_area_center(min, max);
        host.set_touch(area, Some("badarea_touch"));
        host.set_owner(area, owner);
        let bounds_min = vec_sub(min, origin);
        let bounds_max = vec_sub(max, origin);
        host.move_entity(
            area,
            Some(origin),
            None,
            None,
            Some((bounds_min, bounds_max)),
        );
        host.set_solid(area, "trigger");
        host.set_motion(area, "stationary");
        if lifespan != 0.0 {
            host.schedule(area, lifespan, "freeQ2Entity");
        }
        Some(area)
    }

    /// `badAreaEntity(actor, game, origin?)`.
    pub fn bad_area_entity(
        host: &mut dyn MineLiveHost,
        actor: i32,
        origin: Option<Vec3>,
    ) -> Option<i32> {
        let base = match origin {
            Some(o) => o,
            None => host.read_body_origin(actor)?,
        };
        let (bmin, bmax) = host.read_body_bounds(actor)?;
        let min = vec_add(base, bmin);
        let max = vec_add(base, bmax);
        for area_id in host.entity_list() {
            if !host.touch_is_bad_area(area_id) || host.solid_of(area_id) != "trigger" {
                continue;
            }
            if !host.has_entity(area_id) {
                continue;
            }
            let a_origin = host.read_body_origin(area_id)?;
            let (a_min, a_max) = host.read_body_bounds(area_id)?;
            let area_min = vec_add(a_origin, a_min);
            let area_max = vec_add(a_origin, a_max);
            if bad_area_overlap(min, max, area_min, area_max) {
                return Some(area_id);
            }
        }
        None
    }

    /// `badArea(actor, game)`.
    pub fn bad_area(host: &mut dyn MineLiveHost, actor: i32) -> bool {
        Self::bad_area_entity(host, actor, None).is_some()
    }

    /// `markTeslaArea(self, game, tesla)`.
    pub fn mark_tesla_area(host: &mut dyn MineLiveHost, self_actor: i32, tesla: i32) -> bool {
        if !host.is_live(self_actor) || !host.is_live(tesla) {
            return false;
        }
        let mut chain: Vec<String> = Vec::new();
        let mut tail = tesla;
        let mut next = host.team_chain_of(tesla);
        while let Some(n) = next {
            if host.classname_of(n).as_deref() == Some("bad_area") {
                return false;
            }
            chain.push(host.classname_of(n).unwrap_or_default());
            tail = n;
            next = host.team_chain_of(n);
        }
        let trigger = host.team_chain_of(tesla);
        let (origin, bounds_min, bounds_max) = if let Some(t) = trigger {
            let t_origin = host.body_origin(t);
            let (t_min, t_max) = host.body_bounds(t);
            (t_origin, t_min, t_max)
        } else {
            (
                [0.0, 0.0, 0.0],
                [-128.0, -128.0, host.body_bounds(tesla).0[2]],
                [128.0, 128.0, 128.0],
            )
        };
        let chain_refs: Vec<&str> = chain.iter().map(|s| s.as_str()).collect();
        let m = tesla_area_mark_live(
            true,
            true,
            &chain_refs,
            trigger.is_some(),
            origin,
            bounds_min,
            bounds_max,
            host.body_bounds(tesla).0[2],
            host.timestamp_of(tesla),
            host.next_think_of(tesla),
        );
        if !m.mark {
            return false;
        }
        let lifespan = m.lifespan;
        let area_min = vec_add(m.origin, m.bounds_min);
        let area_max = vec_add(m.origin, m.bounds_max);
        let Some(area) = Self::spawn_bad_area(host, area_min, area_max, lifespan, Some(tesla))
        else {
            return false;
        };
        host.set_team_chain(tail, Some(area));
        true
    }

    /// `throwMine(self, game, classname, start, direction, speed)`.
    pub fn throw_mine(
        host: &mut dyn MineLiveHost,
        self_actor: i32,
        classname: &str,
        start: Vec3,
        direction: Vec3,
        speed: f64,
    ) -> Option<i32> {
        host.register_callbacks();
        // projectile() base: create + owner + projectile/dodgeable + speed/model/effects/clip/motion/movedir/move.
        let mine = host.create(classname)?;
        host.set_owner(mine, Some(self_actor));
        host.set_projectile(mine, true);
        host.mark_dodgeable(mine);
        host.set_speed(mine, speed);
        let model = format!("models/weapons/g_{classname}/tris.md2");
        host.set_model(mine, &model);
        host.set_effects(mine, 32);
        host.set_clip_mask(mine, local_projectile_mask(host.rerelease()));
        host.set_motion(mine, "bounce");
        host.set_movedir(mine, direction);
        let base_angles = vector_to_angles_native(direction);
        host.move_entity(
            mine,
            Some(start),
            Some(base_angles),
            Some(vec_scale(direction, speed)),
            Some(([0.0, 0.0, 0.0], [0.0, 0.0, 0.0])),
        );
        // throwMine lob: angleVectors(direction) up/right + gravity scale.
        let axes_angles = vector_to_angles_native(direction);
        let (_, right, up) = angle_vectors_native(axes_angles);
        let gravity = if host.rerelease() && classname != "nuke" {
            host.gravity_for(self_actor) / MINE_BASE_GRAVITY
        } else {
            1.0
        };
        let r_up = host.random();
        let r_right = host.random();
        let velocity = throw_mine_velocity(direction, speed, up, right, r_up, r_right, gravity);
        host.move_entity(mine, None, None, Some(velocity), None);
        if classname != "nuke"
            && host.rerelease()
            && host.is_player(self_actor)
            && !host.players_collide(self_actor)
        {
            let mut mask = host.clip_mask_of(mine);
            mask &= !0x40000000;
            host.set_clip_mask(mine, mask);
        }
        host.set_render_flags(mine, THROW_RENDER_FLAGS);
        host.set_team_master(mine, Some(self_actor));
        host.set_damageable_target(mine, THROW_DAMAGEABLE_TARGET);
        Some(mine)
    }

    /// `grenadeEffect(entity, game)`.
    pub fn grenade_effect(host: &mut dyn MineLiveHost, entity: i32) {
        let origin = host.body_origin(entity);
        let velocity = host.body_velocity(entity);
        let wet = (host.point_contents(origin) & 56) != 0;
        let name = grenade_effect_name(host.ground_present(entity), wet);
        let o = grenade_effect_origin(origin, velocity);
        host.emit_effect(&name, o, [0.0, 0.0, 0.0], 0, 0);
    }

    /// `proxExplode(entity, game)`.
    pub fn prox_explode(host: &mut dyn MineLiveHost, entity: i32) {
        let field = host.team_chain_of(entity);
        if let Some(f) = field {
            if host.owner_of(f) == Some(entity) {
                host.remove(f);
            }
        }
        let team = host.team_master_of(entity);
        let owner = team.filter(|&t| host.is_live(t)).unwrap_or(entity);
        if team.is_some() {
            let o = host.body_origin(entity);
            host.player_noise(team, o, "impact");
        }
        let damage = host.damage_of(entity);
        if prox_explode_sound(damage) {
            host.play_sound(entity, "items/damage3.wav", 3);
        }
        if host.has_entity(entity) {
            host.combat_set_can_take_damage(entity, false);
        }
        let expr = prox_explode(damage);
        host.radius_damage(
            entity,
            owner,
            expr.damage,
            Some(entity),
            expr.radius,
            PROX_MEANS,
        );
        Self::grenade_effect(host, entity);
        host.remove(entity);
    }

    /// `proxDie(entity, game, reaction)`.
    pub fn prox_die(host: &mut dyn MineLiveHost, entity: i32, inflictor: Option<i32>) {
        host.combat_set_can_take_damage(entity, false);
        let cn = inflictor.and_then(|i| host.classname_of(i));
        match prox_die_action(cn.as_deref(), host.rerelease()) {
            ProxDieAction::Deferred => host.schedule(entity, host.frame_seconds(), "Prox_Explode"),
            ProxDieAction::Explode => Self::prox_explode(host, entity),
        }
    }

    /// `Prox_Field_Touch(field, game, contact)`.
    pub fn prox_field(
        host: &mut dyn MineLiveHost,
        field: i32,
        mine: Option<i32>,
        contact: &MineContact,
    ) {
        if !host.is_monster(contact.other) && !host.is_player(contact.other) {
            return;
        }
        let mine = match mine {
            Some(m) => m,
            None => {
                host.remove(field);
                return;
            }
        };
        let team = host.team_master_of(mine);
        let blocked = prox_field_rerelease_blocked(
            host.can_target(team, contact.other),
            host.deathmatch(),
            host.is_player(contact.other),
            host.rerelease(),
        );
        if blocked {
            return;
        }
        if contact.other == mine || host.think_is_prox_explode(mine) {
            return;
        }
        if host.team_chain_of(mine) != Some(field) {
            host.remove(field);
            return;
        }
        host.play_sound(field, "weapons/proxwarn.wav", 2);
        host.schedule(mine, PROX_WARN_DELAY, "Prox_Explode");
    }

    /// `proxSeek(entity, game)` / Drives [`ProxState`] via host fields.
    pub fn prox_seek(host: &mut dyn MineLiveHost, entity: i32) {
        let mut state = ProxState {
            frame: host.frame_of(entity),
            wait: host.wait_of(entity),
            timestamp: host.timestamp_of(entity),
            damage: host.damage_of(entity),
            damage_radius: host.damage_radius_of(entity),
        };
        match prox_seek_step(&mut state, host.now()) {
            ProxSeekAction::Explode => Self::prox_explode(host, entity),
            ProxSeekAction::Cycle => {
                host.set_frame(entity, state.frame);
                host.show(entity);
                host.schedule(entity, prox_seek_schedule(), "prox_seek");
            }
        }
    }

    /// `proxOpen(entity, game)`.
    pub fn prox_open(host: &mut dyn MineLiveHost, entity: i32) {
        let mut state = ProxState {
            frame: host.frame_of(entity),
            wait: host.wait_of(entity),
            timestamp: host.timestamp_of(entity),
            damage: host.damage_of(entity),
            damage_radius: host.damage_radius_of(entity),
        };
        let rerelease = host.rerelease();
        let deathmatch = host.deathmatch();
        // Opening leg (TS: frame !== 9 -> frame 0 sound, ++frame, show, reschedule).
        if !prox_open_ready(state.frame) {
            let pre = state.frame;
            if prox_open_step(&mut state, false) == ProxOpenAction::Opening {
                if prox_open_sound(pre) {
                    host.play_sound(entity, "weapons/proxopen.wav", 2);
                }
                host.set_frame(entity, state.frame);
                host.show(entity);
                host.schedule(entity, prox_open_schedule(rerelease), "prox_open");
                return;
            }
            // Step may have already advanced frame; keep in sync.
        }
        if prox_open_clears_owner(rerelease, deathmatch) {
            // TS clears owner; the rerelease path may keep it.
            if !rerelease || deathmatch {
                host.set_owner(entity, None);
            }
        }
        let motion = host.motion_of(entity);
        host.set_motion(entity, &motion);
        if let Some(field) = host.team_chain_of(entity) {
            host.set_touch(field, Some("Prox_Field_Touch"));
        }
        // Scan leg: nearby(origin, PROX_SCAN_RADIUS).
        let origin = host.body_origin(entity);
        for actor in host.nearby(origin, PROX_SCAN_RADIUS as f64) {
            let cn = host.classname_of(actor).unwrap_or_default();
            let is_prox = cn == "prox_mine";
            let deathmatch_start = if deathmatch && host.has_entity(actor) {
                player_start(&cn, rerelease)
            } else {
                false
            };
            let hit = prox_open_scan_hit(
                actor == entity,
                host.can_target(host.team_master_of(entity), actor),
                host.is_monster(actor),
                host.is_player(actor),
                is_prox,
                host.combat_health(actor).unwrap_or(0.0),
                deathmatch,
                deathmatch_start,
                host.sight(entity, actor),
                rerelease,
            );
            if hit {
                host.play_sound(entity, "weapons/proxwarn.wav", 2);
                Self::prox_explode(host, entity);
                return;
            }
        }
        let wait = host.now() + prox_open_wait_seconds(host.damage_of(entity), host.strong_mines());
        host.set_wait(entity, wait);
        host.schedule(entity, prox_after_open_schedule(), "prox_seek");
    }

    /// `proxLand(entity, game, contact)`.
    pub fn prox_land(host: &mut dyn MineLiveHost, entity: i32, contact: &MineContact) {
        let surface_sky = (contact.surface_native_flags & 4) != 0;
        let normal_opt = contact.plane_normal;
        let normal_present = normal_opt.is_some();
        let origin = host.body_origin(entity);
        let lava_below = normal_opt
            .map(|n| (host.point_contents(vec_add(origin, vec_scale(n, -10.0))) & 24) != 0)
            .unwrap_or(false);
        let other = contact.other;
        let creature_hit =
            host.is_monster(other) || host.is_player(other) || host.damageable_target(other);
        let is_owner_touch = Some(other) == host.team_master_of(entity);
        let is_world = other == host.world_actor();
        let normal_vec = normal_opt.unwrap_or([0.0, 0.0, 0.0]);
        let vel = host.body_velocity(entity);
        let reflected = if normal_present {
            let dot = vec_dot(vel, normal_vec);
            vec_sub(vel, vec_scale(normal_vec, dot * 1.5))
        } else {
            vel
        };
        let lava_at_origin = (host.point_contents(origin) & 24) != 0;
        let push_motion = host.motion_of(other) == "push";
        let normal_z = if normal_present { normal_vec[2] } else { 0.0 };
        let action = prox_land_decision(
            surface_sky,
            normal_present,
            lava_below,
            creature_hit,
            is_owner_touch,
            is_world,
            reflected[2],
            push_motion,
            normal_z,
            lava_at_origin,
        );
        match action {
            ProxLandAction::Remove | ProxLandAction::Explode => {
                if surface_sky {
                    host.remove(entity);
                } else {
                    Self::prox_explode(host, entity);
                }
                return;
            }
            ProxLandAction::Ignore | ProxLandAction::KeepFlying => return,
            ProxLandAction::Land => {}
        }
        // Land leg.
        let Some(field) = host.create("prox_field") else {
            return;
        };
        host.set_owner(field, Some(entity));
        host.set_team_master(field, Some(entity));
        let (fmin, fmax) = prox_field_bounds();
        host.move_entity(field, Some(origin), None, None, Some((fmin, fmax)));
        host.set_solid(field, "trigger");
        host.set_motion(field, "stationary");
        let angles = vector_to_angles_native(normal_vec);
        host.set_angular_velocity(entity, [0.0, 0.0, 0.0]);
        let land_angles = [prox_land_pitch(angles[0]), angles[1], angles[2]];
        host.move_entity(entity, None, Some(land_angles), Some([0.0, 0.0, 0.0]), None);
        host.set_die(entity, Some("prox_die"));
        host.set_team_chain(entity, Some(field));
        host.set_touch(entity, None);
        host.combat_create(entity, PROX_HEALTH as f64);
        if host.rerelease() {
            host.set_projectile(entity, false);
        }
        let motion_kind = prox_land_motion(is_world);
        host.set_motion(entity, motion_kind);
        host.schedule(entity, prox_land_schedule(host.rerelease()), "prox_open");
    }

    /// `Prox_Think` rerelease flight.
    pub fn prox_flight(host: &mut dyn MineLiveHost, entity: i32) {
        let ts = host.timestamp_of(entity);
        let now = host.now();
        match prox_flight_step(ts, now) {
            ProxFlightAction::Explode => Self::prox_explode(host, entity),
            ProxFlightAction::Align => {
                let vel = host.body_velocity(entity);
                let a = vector_to_angles_native(vel);
                host.move_entity(
                    entity,
                    None,
                    Some([prox_flight_pitch(a[0]), a[1], a[2]]),
                    None,
                    None,
                );
                host.schedule(entity, 0.0, "Prox_Think");
            }
        }
    }

    /// `fireProx(self, game, start, direction, multiplier, speed)`.
    pub fn fire_prox(
        host: &mut dyn MineLiveHost,
        self_actor: i32,
        start: Vec3,
        direction: Vec3,
        multiplier: i32,
        speed: f64,
    ) -> Option<i32> {
        let mine = Self::throw_mine(host, self_actor, "prox", start, direction, speed)?;
        let mut mask = host.clip_mask_of(mine);
        mask |= FIRE_CLIP_ADD;
        host.set_clip_mask(mine, mask);
        let cur_flags = host.flags_of(mine);
        host.set_flags(mine, cur_flags | FIRE_FLAGS_ADD as i64);
        host.set_damage(mine, prox_damage(multiplier) as f64);
        host.set_touch(mine, Some("prox_land"));
        let angles = host.body_angles(mine);
        let (fmin, fmax) = ([-6.0, -6.0, -6.0], [6.0, 6.0, 6.0]);
        host.move_entity(
            mine,
            None,
            Some([angles[0] - 90.0, angles[1], angles[2]]),
            None,
            Some((fmin, fmax)),
        );
        let life = mine_life(multiplier);
        if host.rerelease() {
            host.set_classname(mine, "prox_mine");
            let f = host.flags_of(mine);
            let nf = (f | FIRE_FLAGS_RERELEASE_ADD as i64) + FIRE_FLAGS_HIGH;
            host.set_flags(mine, nf);
            host.set_timestamp(mine, host.now() + life as f64);
            host.schedule(mine, 0.0, "Prox_Think");
        } else {
            host.schedule(mine, life as f64, "Prox_Explode");
        }
        host.publish_projectile(mine, "q2:weapon_proxlauncher", "grenade");
        Some(mine)
    }

    /// `removeTesla(entity, game, blow?)`.
    pub fn remove_tesla(host: &mut dyn MineLiveHost, entity: i32, blow: bool) {
        host.combat_set_can_take_damage(entity, false);
        let mut child = host.team_chain_of(entity);
        while let Some(c) = child {
            let next = host.team_chain_of(c);
            host.remove(c);
            child = next;
        }
        let team = host.team_master_of(entity);
        host.set_owner(entity, team);
        host.set_enemy(entity, None);
        let orig_dmg = host.damage_of(entity) as i32;
        let mut radius = host.damage_radius_of(entity);
        let removal = tesla_removal(orig_dmg, blow);
        if blow {
            host.set_damage(entity, removal.damage as f64);
            host.set_damage_radius(entity, removal.radius);
            radius = removal.radius;
        }
        if radius != 0 && removal.damage > 150 {
            host.play_sound(entity, "items/damage3.wav", 3);
        }
        if let Some(owner) = host.owner_of(entity) {
            let o = host.body_origin(entity);
            host.player_noise(Some(owner), o, "impact");
        }
        host.radius_damage(
            entity,
            host.owner_of(entity).unwrap_or(entity),
            removal.damage as f64,
            None,
            removal.radius,
            TESLA_REMOVAL_MEANS,
        );
        Self::grenade_effect(host, entity);
        host.remove(entity);
    }

    /// `teslaDie(entity, game)`.
    pub fn tesla_die(host: &mut dyn MineLiveHost, entity: i32) {
        Self::remove_tesla(host, entity, false);
    }

    /// `tesla_lava(entity, game, contact)`.
    pub fn tesla_lava(host: &mut dyn MineLiveHost, entity: i32, contact: &MineContact) {
        let origin = host.body_origin(entity);
        let lava_below = contact
            .plane_normal
            .map(|n| (host.point_contents(vec_add(origin, vec_scale(n, -20.0))) & 24) != 0)
            .unwrap_or(false);
        if tesla_lava_arms_blow(lava_below) {
            Self::remove_tesla(host, entity, true);
            return;
        }
        let sound = tesla_lava_sound(host.random());
        host.play_sound(entity, sound, 2);
    }

    /// `teslaOpen(entity, game)`.
    pub fn tesla_open(host: &mut dyn MineLiveHost, entity: i32) {
        let origin = host.body_origin(entity);
        if (host.point_contents(origin) & 24) != 0 {
            Self::remove_tesla(host, entity, false);
            return;
        }
        host.move_entity(entity, None, Some([0.0, 0.0, 0.0]), None, None);
        let mut state = TeslaState {
            frame: host.frame_of(entity),
            wait: host.wait_of(entity),
            timestamp: host.timestamp_of(entity),
            damage: host.damage_of(entity) as i32,
            damage_radius: host.damage_radius_of(entity),
            skin: host.skin_of(entity),
        };
        match tesla_open_step(&mut state, false) {
            TeslaOpenAction::Remove => Self::remove_tesla(host, entity, false),
            TeslaOpenAction::Activate => {
                host.set_frame(entity, TESLA_OPEN_FRAMES);
                host.set_skin(entity, state.skin);
                host.show(entity);
                host.schedule(entity, tesla_open_schedule(), "tesla_activate");
            }
            TeslaOpenAction::Advance => {
                if tesla_open_sound(state.frame) {
                    host.play_sound(entity, "weapons/teslaopen.wav", 2);
                }
                host.set_frame(entity, state.frame);
                if tesla_open_noise(state.frame) {
                    if let Some(owner) = host.owner_of(entity) {
                        let o = host.body_origin(entity);
                        host.player_noise(Some(owner), o, "weapon");
                    }
                    host.set_skin(entity, 1);
                } else if state.frame == 12 {
                    host.set_skin(entity, 2);
                } else if state.frame == 14 {
                    host.set_skin(entity, 3);
                }
                host.show(entity);
                host.schedule(entity, tesla_open_schedule(), "tesla_think");
            }
        }
    }

    /// `teslaActivate(entity, game)`.
    pub fn tesla_activate(host: &mut dyn MineLiveHost, entity: i32) {
        let origin = host.body_origin(entity);
        let water = (host.point_contents(origin) & 56) != 0;
        let mut deathmatch_spawn = false;
        if host.deathmatch() {
            for actor in host.nearby(origin, 192.0) {
                let cn = host.classname_of(actor).unwrap_or_default();
                if player_start(&cn, host.rerelease()) && host.sight(actor, entity) {
                    deathmatch_spawn = true;
                    break;
                }
            }
        }
        match tesla_activate_action(water, deathmatch_spawn) {
            TeslaActivateAction::RemoveBlow => {
                Self::remove_tesla(host, entity, true);
                return;
            }
            TeslaActivateAction::Remove => {
                Self::remove_tesla(host, entity, false);
                return;
            }
            TeslaActivateAction::ArmActive => {}
        }
        let Some(field) = host.create("tesla trigger") else {
            return;
        };
        host.set_owner(field, Some(entity));
        let (bmin, _bmax) = host.body_bounds(entity);
        let (tmin, tmax) = tesla_trigger_bounds(bmin[2]);
        host.move_entity(field, Some(origin), None, None, Some((tmin, tmax)));
        host.set_solid(field, "trigger");
        host.set_motion(field, "stationary");
        host.move_entity(entity, None, Some([0.0, 0.0, 0.0]), None, None);
        if tesla_activate_clears_owner(host.deathmatch()) {
            host.set_owner(entity, None);
            let motion = host.motion_of(entity);
            host.set_motion(entity, &motion);
        }
        host.set_team_chain(entity, Some(field));
        host.set_timestamp(entity, tesla_activate_deadline(host.now()));
        host.schedule(
            entity,
            tesla_active_schedule(host.rerelease(), host.frame_seconds()),
            "tesla_think_active",
        );
    }

    /// `teslaActive(entity, game)`.
    pub fn tesla_active(host: &mut dyn MineLiveHost, entity: i32) {
        let now = host.now();
        let ts = host.timestamp_of(entity);
        if tesla_active_expired(now, ts) {
            Self::remove_tesla(host, entity, false);
            return;
        }
        let Some(field) = host.team_chain_of(entity) else {
            panic!("Active source Tesla has no trigger field");
        };
        let f_origin = host.body_origin(field);
        let (f_min, f_max) = host.body_bounds(field);
        let box_min = vec_add(f_origin, f_min);
        let box_max = vec_add(f_origin, f_max);
        let start = tesla_scan_start(host.body_origin(entity));
        let damage = host.damage_of(entity) as i32;
        let team = host.team_master_of(entity);
        let rerelease = host.rerelease();
        let deathmatch = host.deathmatch();
        let mask = local_projectile_mask(rerelease);
        for actor in host.observations() {
            if tesla_self_live_aborts(host.is_live(entity)) {
                return;
            }
            let body = match host.read_body_origin(actor) {
                Some(o) => o,
                None => continue,
            };
            if body == [0.0, 0.0, 0.0] && !host.has_entity(actor) {
                // body presence is best-effort; skip unreadable
                // (host returns None above for unreadable)
                continue;
            }
            if actor == entity {
                continue;
            }
            let health = host.combat_health(actor).unwrap_or(0.0);
            let health_ok = health >= 1.0;
            if !health_ok {
                continue;
            }
            if host.is_player(actor) && !deathmatch {
                continue;
            }
            if rerelease {
                if host.is_player(actor) && team.is_some() && !host.can_target(team, actor) {
                    continue;
                }
                if !deathmatch {
                    let high = (host.flags_of(actor) / (1i64 << 32)) % 2 != 0;
                    if high {
                        continue;
                    }
                }
            }
            if !host.is_player(actor) && !host.is_monster(actor) && !host.damageable_target(actor) {
                continue;
            }
            // In-box check via absolute bounds.
            let (tmin, tmax) = match host.read_body_bounds(actor) {
                Some(v) => v,
                None => continue,
            };
            let target_min = vec_add(body, tmin);
            let target_max = vec_add(body, tmax);
            if target_max[0] < box_min[0]
                || target_min[0] > box_max[0]
                || target_max[1] < box_min[1]
                || target_min[1] > box_max[1]
                || target_max[2] < box_min[2]
                || target_min[2] > box_max[2]
            {
                continue;
            }
            let raw = host.trace(start, body, entity, mask);
            let hits_this = raw.fraction == 1.0 || raw.hit_actor == Some(actor);
            if !hits_this {
                continue;
            }
            let hit = tesla_active_hit(
                actor == entity,
                true,
                health_ok,
                host.is_player(actor),
                host.is_monster(actor),
                host.damageable_target(actor),
                deathmatch,
                rerelease,
                team.is_some(),
                host.can_target(team, actor),
                (host.flags_of(actor) / (1i64 << 32)) % 2 != 0,
                true,
                hits_this,
            );
            if !hit {
                continue;
            }
            if tesla_hit_sound(damage) {
                host.play_sound(entity, "items/damage3.wav", 3);
            }
            let knock = tesla_knockback(host.is_monster(actor), host.flags_of(actor) as i32);
            let dir = tesla_hit_direction(start, body);
            let normal = if raw.contact_is_plane {
                raw.normal
            } else {
                [0.0, 0.0, 0.0]
            };
            host.deal_damage(
                actor,
                entity,
                team,
                damage,
                knock,
                dir,
                raw.end,
                normal,
                TESLA_MEANS,
            );
            let beam = tesla_beam(start, raw.end, host.frame_seconds());
            host.emit_beam(entity, beam.start, beam.end, beam.duration);
        }
        host.schedule(
            entity,
            tesla_active_schedule(host.rerelease(), host.frame_seconds()),
            "tesla_think_active",
        );
    }

    /// `fireTesla(self, game, start, direction, multiplier, speed)`.
    pub fn fire_tesla(
        host: &mut dyn MineLiveHost,
        self_actor: i32,
        start: Vec3,
        direction: Vec3,
        multiplier: i32,
        speed: f64,
    ) -> Option<i32> {
        let mine = Self::throw_mine(host, self_actor, "tesla", start, direction, speed)?;
        host.set_damage(mine, tesla_damage(multiplier) as f64);
        let mut mask = host.clip_mask_of(mine);
        mask |= FIRE_CLIP_ADD;
        host.set_clip_mask(mine, mask);
        let f = host.flags_of(mine);
        host.set_flags(mine, f | FIRE_FLAGS_ADD as i64);
        host.set_touch(mine, Some("tesla_lava"));
        host.set_die(mine, Some("tesla_die"));
        if host.rerelease() {
            host.set_classname(mine, "tesla_mine");
            let mut cm = host.clip_mask_of(mine);
            cm &= !TESLA_CLIP_CLEAR;
            host.set_clip_mask(mine, cm);
            let fl = host.flags_of(mine);
            host.set_flags(
                mine,
                (fl | FIRE_FLAGS_RERELEASE_ADD as i64) + FIRE_FLAGS_HIGH,
            );
        }
        host.move_entity(
            mine,
            None,
            Some([0.0, 0.0, 0.0]),
            None,
            Some(([-12.0, -12.0, 0.0], [12.0, 12.0, 20.0])),
        );
        let health = tesla_health(host.deathmatch(), host.rerelease()) as f64;
        host.combat_create(mine, health);
        host.set_wait(mine, host.now() + TESLA_LIFETIME);
        host.schedule(mine, TESLA_OPEN_DELAY, "tesla_think");
        host.publish_projectile(mine, "q2:ammo_tesla", "grenade");
        Some(mine)
    }
}

/// Registration (`Q2MissionPackMines` singleton surface parity).
/// Mirrors `q2_dabeam::DabeamLive::register` / `q2_spheres::register_spheres_live`.
pub fn register_mines_live(host: &mut dyn MineLiveHost) {
    MineLive::register(host);
}

/// Whether a callback name belongs to the mine think set.
pub fn is_mine_think(name: &str) -> bool {
    PROX_THINK.contains(&name) || TESLA_THINK.contains(&name)
}

/// Whether a callback name belongs to the mine touch set.
pub fn is_mine_touch(name: &str) -> bool {
    PROX_TOUCH.contains(&name) || TESLA_TOUCH.contains(&name)
}

/// Whether a callback name belongs to the mine die set.
pub fn is_mine_die(name: &str) -> bool {
    PROX_DIE.contains(&name) || TESLA_DIE.contains(&name)
}

/// Think dispatch by callback name (TS `callbacks.think` routing):
/// `prox_open`/`prox_seek`/`Prox_Think`/`Prox_Explode` route to the
/// prox thinks; `tesla_think`/`tesla_activate`/`tesla_think_active`
/// route to the tesla thinks. Used by the host loop to fan out named
/// thinks over [`MineLiveHost`].
pub fn think_dispatch_live(
    host: &mut dyn MineLiveHost,
    entity: i32,
    name: &str,
) -> Option<&'static str> {
    match name {
        "prox_open" => {
            MineLive::prox_open(host, entity);
            Some("prox_open")
        }
        "prox_seek" => {
            MineLive::prox_seek(host, entity);
            Some("prox_seek")
        }
        "Prox_Think" => {
            MineLive::prox_flight(host, entity);
            Some("Prox_Think")
        }
        "Prox_Explode" => {
            MineLive::prox_explode(host, entity);
            Some("Prox_Explode")
        }
        "tesla_think" => {
            MineLive::tesla_open(host, entity);
            Some("tesla_think")
        }
        "tesla_activate" => {
            MineLive::tesla_activate(host, entity);
            Some("tesla_activate")
        }
        "tesla_think_active" => {
            MineLive::tesla_active(host, entity);
            Some("tesla_think_active")
        }
        _ => None,
    }
}

/// Touch dispatch by callback name (TS `callbacks.touch` routing).
pub fn touch_dispatch_live(
    host: &mut dyn MineLiveHost,
    entity: i32,
    name: &str,
    contact: &MineContact,
) -> Option<&'static str> {
    match name {
        "prox_land" => {
            MineLive::prox_land(host, entity, contact);
            Some("prox_land")
        }
        "Prox_Field_Touch" => {
            // Field's owner is the mine.
            let mine_id = host.owner_of(entity);
            MineLive::prox_field(host, entity, mine_id, contact);
            Some("Prox_Field_Touch")
        }
        "tesla_lava" => {
            MineLive::tesla_lava(host, entity, contact);
            Some("tesla_lava")
        }
        "badarea_touch" => None,
        _ => None,
    }
}

/// Die dispatch by callback name (TS `callbacks.die` routing).
pub fn die_dispatch_live(
    host: &mut dyn MineLiveHost,
    entity: i32,
    name: &str,
    inflictor: Option<i32>,
) -> Option<&'static str> {
    match name {
        "prox_die" => {
            MineLive::prox_die(host, entity, inflictor);
            Some("prox_die")
        }
        "tesla_die" => {
            MineLive::tesla_die(host, entity);
            Some("tesla_die")
        }
        _ => None,
    }
}

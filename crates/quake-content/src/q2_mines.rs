// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 mine kernels. Pure core of
//! `src/content/q2/missionpacks/projectiles/mines.ts`: prox/tesla
//! lifetimes, damage, radii, and think gating.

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
pub fn prox_target(is_monster: bool, is_player: bool, damageable: bool, health: f64, sight_clear: bool) -> bool {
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
pub fn bad_area_present(
    min: [f64; 3],
    max: [f64; 3],
    areas: &[BadArea],
) -> Option<usize> {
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
    if rerelease { 0.1 } else { 0.05 }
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
    /// Sky or missing plane: remove.
    Remove,
    /// Lava contents or a creature/owner-deferred hit: explode.
    Explode,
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
    if creature_hit && !is_owner_touch {
        return ProxLandAction::Explode;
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
    if rerelease { 0.0 } else { 0.05 }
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
pub fn tesla_activate_action(water_contents: bool, deathmatch_spawn_sight: bool) -> TeslaActivateAction {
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
    if rerelease { 0.1 } else { frame_seconds }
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

#[cfg(test)]
mod q2_mines_tests {
    use super::*;

    #[test]
    fn lifetimes() {
        assert_eq!(mine_life(1), 45);
        assert_eq!(mine_life(2), 30);
        assert_eq!(mine_life(4), 15);
        assert_eq!(mine_life(8), 10);
        assert_eq!(prox_damage(2), 180);
        assert_eq!(tesla_damage(4), 12);
        assert_eq!(tesla_blow_damage(12), 600);
        assert_eq!(tesla_health(true, false), 20);
        assert_eq!(tesla_health(false, true), 50);
        assert_eq!(tesla_health(false, false), 30);
        assert_eq!(PROX_RADIUS, 192);
        assert_eq!(PROX_SCAN_RADIUS, 202);
    }

    #[test]
    fn frames() {
        assert_eq!(prox_seek_frame(13), 9);
        assert_eq!(prox_seek_frame(0), 1);
        assert_eq!(tesla_open_frame(14), 14);
        assert_eq!(tesla_skin(10), 1);
        assert_eq!(tesla_skin(12), 2);
        assert_eq!(tesla_skin(14), 3);
        assert_eq!(tesla_skin(5), 0);
        assert_eq!(tesla_deadline(100.0), 130.0);
        assert_eq!(prox_wait_deadline(0.0, false, 4), 15.0);
        assert_eq!(prox_wait_deadline(0.0, true, 1), 45.0);
        assert_eq!(tesla_knockback(true, 0), 0);
        assert_eq!(tesla_knockback(true, 1), 8);
        assert_eq!(tesla_knockback(false, 0), 8);
        assert_eq!(
            grenade_effect_origin([10.0, 10.0, 10.0], [100.0, 0.0, 0.0]),
            [8.0, 10.0, 10.0]
        );
    }
}

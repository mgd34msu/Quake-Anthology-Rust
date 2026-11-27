// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 nuke projectile kernels. Pure core of
//! `src/content/q2/missionpacks/projectiles/nuke.ts`.

use crate::q2_missionpack_runtime::{CallbackKind, CallbackOutcome};

/// Nuke fuse seconds.
pub const FUSE: f64 = 10.0;
/// Nuke base damage.
pub const NUKE_DAMAGE: i32 = 400;
/// Nuke base radius.
pub const NUKE_RADIUS: i32 = 512;
/// Nuke radius step per multiplier.
pub const NUKE_RADIUS_STEP: i32 = 128;
/// Nuke health.
pub const NUKE_HEALTH: i32 = 10000;
/// Nuke blast max.
pub const BLAST_MAX: f64 = 10000.0;
/// Nuke blast blind (direct).
pub const BLIND_DIRECT: f64 = 2.0;
/// Nuke blind mid-range.
pub const BLIND_MID: f64 = 1.5;
/// Nuke blind mid distance.
pub const BLIND_MID_DISTANCE: f64 = 2048.0;
/// Nuke blind far.
pub const BLIND_FAR: f64 = 1.0;
/// Nuke quake seconds.
pub const QUAKE_SECONDS: f64 = 3.0;
/// Nuke quake speed.
pub const QUAKE_SPEED: f64 = 100.0;
/// Nuke rumble volume.
pub const RUMBLE_VOLUME: f64 = 0.75;
/// Nuke rumble interval.
pub const RUMBLE_INTERVAL: f64 = 0.5;
/// Nuke quake push.
pub const QUAKE_PUSH: f64 = 150.0;
/// Nuke warn attenuation base.
pub const WARN_ATTN_BASE: f64 = 1.8;
/// Nuke warn interval near.
pub const WARN_NEAR: f64 = 0.3;
/// Nuke warn interval far.
pub const WARN_FAR: f64 = 1.0;
/// Nuke warn interval mid.
pub const WARN_MID: f64 = 0.5;
/// Nuke blast player flag.
pub const BLAST_FLAG: i32 = 0x10000;
/// Nuke warn sound threshold.
pub const WARN_THRESHOLD: f64 = 6.0;
/// Nuke blast damage sound threshold.
pub const BLAST_SOUND_MIN: i32 = 400;

/// Bomb damage for a multiplier.
pub fn nuke_damage(multiplier: i32) -> i32 {
    NUKE_DAMAGE * multiplier
}

/// Blast radius for a multiplier.
pub fn nuke_radius(multiplier: i32) -> i32 {
    if multiplier == 1 {
        NUKE_RADIUS
    } else {
        NUKE_RADIUS + NUKE_RADIUS_STEP * multiplier
    }
}

/// Blast points: full inside the radius, linear falloff to twice it.
pub fn blast_points(distance: f64, damage: f64, radius: f64) -> f64 {
    if distance <= radius {
        BLAST_MAX
    } else {
        (damage / radius) * (2.0 * radius - distance)
    }
}

/// Blast applies when points are positive.
pub fn blast_hit(points: f64) -> bool {
    points > 0.0
}

/// Blind duration: direct 2s, trace-miss 1.5s within 2048, else 1s.
pub fn blind_duration(direct: bool, distance: f64) -> f64 {
    if direct {
        BLIND_DIRECT
    } else if distance < BLIND_MID_DISTANCE {
        BLIND_MID
    } else {
        BLIND_FAR
    }
}

/// Damage sound threshold.
pub fn blast_sound(damage: i32) -> bool {
    damage > BLAST_SOUND_MIN
}

/// Upward quake velocity: speed * 100 / mass.
pub fn quake_velocity(speed: f64, mass: f64) -> f64 {
    (speed * 100.0) / mass
}

/// Warn divisor by multiplier.
pub fn warn_divisor(multiplier: i32) -> f64 {
    match multiplier {
        1 => 1.4,
        2 => 2.0,
        4 => 3.0,
        8 => 5.0,
        _ => 1.0,
    }
}

/// Warn attenuation.
pub fn warn_attenuation(divisor: f64) -> f64 {
    WARN_ATTN_BASE / divisor
}

/// Muzzle flash by multiplier.
pub fn muzzle_flash(multiplier: i32) -> i32 {
    match multiplier {
        2 => 37,
        4 => 38,
        8 => 39,
        _ => 36,
    }
}

/// Warn interval: 0.3 within 3s of the fuse, else 0.5 (mid) / 1 (far).
pub fn warn_interval(wait: f64, now: f64) -> f64 {
    let remaining = wait - now;
    if remaining <= 3.0 {
        WARN_NEAR
    } else if remaining <= 6.0 {
        WARN_MID
    } else {
        WARN_FAR
    }
}

// ---------------------------------------------------------------------------
// Live lifecycle (`nuke.ts`): think/touch/die dispatch.
// ---------------------------------------------------------------------------

/// Nuke think: `Nuke_Think` (warn/flash) then `Nuke_Quake` (rumble/push).
pub const NUKE_THINK_NAMES: &[&str] = &["Nuke_Think", "Nuke_Quake"];
/// Nuke touch/die.
pub const NUKE_TOUCH_NAMES: &[&str] = &["nuke_bounce"];
pub const NUKE_DIE_NAMES: &[&str] = &["nuke_die"];

/// Nuke wait deadline.
pub fn nuke_deadline(now: f64) -> f64 {
    now + FUSE
}

/// Warn interval: 0.3 within 3s of the fuse, else 0.5 (mid) / 1 (far).
pub fn nuke_warn_interval(wait: f64, now: f64) -> f64 {
    let remaining = wait - now;
    if remaining <= 3.0 {
        WARN_NEAR
    } else if remaining <= 6.0 {
        WARN_MID
    } else {
        WARN_FAR
    }
}

/// Blast applies to a target inside twice the radius.
pub fn nuke_nearby(distance: f64, radius: f64) -> bool {
    distance <= radius * NEARBY_FACTOR
}

/// Blast player flag.
pub const BLIND_TARGET_FLAG: i32 = 0x10000;
/// Blast radius multiplier for nearby scan.
pub const NEARBY_FACTOR: f64 = 2.0;

// ---------------------------------------------------------------------------
// Executing state machines over host traits (`nuke.ts` `fireNuke` /
// `Nuke_Think` / `nukeExplode` / `Nuke_Quake` / `nukeBounce` / `nukeDie`).
//
// HOST REMAINDER (documented, not faked): `game.create` / `game.move` /
// `game.schedule` / `game.remove` / `game.damage` / `nearby` / `trace` /
// sounds / effects / `playerEffect` stay host-bound. Steps below are
// pure kernels over `NukeHost` (now/frame clock/random) and never
// invent a trace result.
// ---------------------------------------------------------------------------

/// Live nuke state (`Nuke_Think` + `nukeExplode` + `Nuke_Quake` fields).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NukeState {
    pub damage: i32,
    pub damage_radius: i32,
    pub wait: f64,
    pub timestamp: f64,
    pub delay: f64,
    pub frame: i32,
    pub speed: f64,
}

/// Nuke host seam (`Q2GameServices` subset).
pub trait NukeHost {
    fn now(&self) -> f64;
    fn frame_seconds(&self) -> f64;
    fn random(&mut self) -> f64;
}

/// Nuke die dispatch (`nukeDie`): a nuke attacker removes silently;
/// anything else detonates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NukeDieAction {
    /// Attacker is a nuke: remove.
    Remove,
    /// Other attacker: detonate.
    Detonate,
}

/// Nuke die dispatch by attacker classname.
pub fn nuke_die_action(attacker_classname: Option<&str>) -> NukeDieAction {
    if attacker_classname == Some("nuke") {
        NukeDieAction::Remove
    } else {
        NukeDieAction::Detonate
    }
}

/// Blast hit (`nukeExplode` per-target): points + truncated damage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NukeBlastHit {
    pub points: f64,
    pub damage: i32,
    pub sets_blind_flag: bool,
    pub blind_duration: f64,
}

/// Blast hit for a target at `distance` from the center. `is_player`
/// and direct inside-radius set the 0x10000 flag; blind is always 2s
/// for direct blast players, else a trace-blind channel length is
/// reported by the host (see [`nuke_trace_blind`]).
pub fn nuke_blast_hit(
    distance: f64,
    damage: i32,
    radius: i32,
    is_player: bool,
) -> Option<NukeBlastHit> {
    let points = blast_points(distance, damage as f64, radius as f64);
    if !blast_hit(points) {
        return None;
    }
    let direct = distance <= radius as f64;
    Some(NukeBlastHit {
        points,
        damage: points.trunc() as i32,
        sets_blind_flag: is_player && direct,
        blind_duration: if is_player { BLIND_DIRECT } else { 0.0 },
    })
}

/// Indirect trace blind (`nukeExplode` second pass): a clear trace
/// (`fraction == 1`) blinds 2s; a blocked trace blinds 1.5s within
/// 2048, else 1s.
pub fn nuke_trace_blind(trace_fraction: f64, distance: f64) -> f64 {
    if trace_fraction == 1.0 {
        BLIND_DIRECT
    } else {
        blind_duration(false, distance)
    }
}

/// Detonation environment follow-up: quake speed/timestamp/delay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NukeDetonation {
    pub speed: f64,
    pub quake_until: f64,
    pub delay_reset: f64,
}

/// Detonation follow-up (`nukeExplode` tail): speed 100, quake 3s,
/// rumble delay reset.
pub fn nuke_detonation(now: f64) -> NukeDetonation {
    NukeDetonation {
        speed: QUAKE_SPEED,
        quake_until: now + QUAKE_SECONDS,
        delay_reset: 0.0,
    }
}

/// Quake tick (`Nuke_Quake`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NukeQuakeAction {
    /// Before `timestamp`: rumble (when due) + push, then reschedule.
    Push,
    /// At/past `timestamp`: remove.
    Remove,
}

/// Quake dispatch.
pub fn nuke_quake_step(state: &NukeState, now: f64) -> NukeQuakeAction {
    if now < state.timestamp {
        NukeQuakeAction::Push
    } else {
        NukeQuakeAction::Remove
    }
}

/// Whether the rumble fires this quake tick.
pub fn nuke_rumble_due(delay: f64, now: f64) -> bool {
    delay < now
}

/// Next rumble delay: `now + 0.5`.
pub fn nuke_rumble_next(now: f64) -> f64 {
    now + RUMBLE_INTERVAL
}

/// Quake push for a grounded player: random +-150 xy, z `speed*100/mass`.
/// Returns the full velocity delta head (xy handled by the host).
pub fn nuke_quake_push(speed: f64, mass: f64, random_x: f64, random_y: f64) -> [f64; 3] {
    [
        (random_x * 2.0 - 1.0) * QUAKE_PUSH,
        (random_y * 2.0 - 1.0) * QUAKE_PUSH,
        quake_velocity(speed, mass),
    ]
}

/// Warn think tick (`Nuke_Think`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NukeThinkAction {
    /// `wait < now` (or lava in the warn window): detonate.
    Detonate,
    /// Warn window (within 6s): flash cycle + warn sound.
    WarnNear,
    /// Early fuse: warn sound on a 1s cadence.
    WarnFar,
}

/// Warn dispatch: the lava leg is the same Detonate as the fuse
/// expiry; the host supplies `lava` for the warn window only.
pub fn nuke_think_step(state: &NukeState, now: f64, lava_in_warn: bool) -> NukeThinkAction {
    if state.wait < now {
        return NukeThinkAction::Detonate;
    }
    if now >= state.wait - WARN_THRESHOLD {
        if lava_in_warn {
            return NukeThinkAction::Detonate;
        }
        return NukeThinkAction::WarnNear;
    }
    NukeThinkAction::WarnFar
}

/// Warn frame cycle: ++frame, wrap past 11 to 6.
pub fn nuke_warn_frame(frame: i32) -> i32 {
    let next = frame + 1;
    if next > 11 {
        6
    } else {
        next
    }
}

/// Warn cadence: near (<=3s left) 0.3, mid (<=6s) 0.5, else 1.0.
pub fn nuke_warn_cadence(wait: f64, now: f64) -> f64 {
    nuke_warn_interval(wait, now)
}

/// Warn due: `timestamp <= now`.
pub fn nuke_warn_due(timestamp: f64, now: f64) -> bool {
    timestamp <= now
}

/// `fireNuke` spawn spec (host performs `throwMine`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NukeFireSpec {
    pub damage: i32,
    pub radius: i32,
    pub wait_offset: f64,
    pub health: i32,
}

/// Nuke fire spec: damage 400*multiplier, radius 512 / +128*multiplier.
pub fn nuke_fire_spec(multiplier: i32) -> NukeFireSpec {
    NukeFireSpec {
        damage: nuke_damage(multiplier),
        radius: nuke_radius(multiplier),
        wait_offset: FUSE,
        health: NUKE_HEALTH,
    }
}

// ---------------------------------------------------------------------------
// Live execution + registration/fire orchestration (`nuke.ts` `fireNuke`,
// `Nuke_Think`, `nukeExplode`, `Nuke_Quake`, `nukeDie`).
//
// Already-owned behavior is reused, not redefined: the bounce sound is
// [`crate::q2_mines::tesla_lava_sound`] (`hgrenb1a` above a 0.5 tick at
// volume 2), the explode impact-noise gate is `impact_noise_audible` in
// [`crate::q2_ballistics`] (owner-present, kind `"impact"`), the nuke MOD
// 47 is the `("nuke", 47)` entry of
// [`crate::q2_missionpack_damage::MISSION_DAMAGE`], the `throwMine`
// render flag is [`crate::q2_mines::THROW_RENDER_FLAGS`], and the
// sim-classname registration row is in [`crate::q2_missionpack_ai`]'s
// `live_projectile_registrations()`.
//
// HOST REMAINDER (documented, not faked): `throwMine` spawn
// (`game.create`, velocity lob with gravity 1 for nukes,
// `models/weapons/g_nuke/tris.md2`, `teamMaster`, `damageableTarget`),
// `game.move` bounds/velocity writes, `game.schedule`/`game.remove`,
// `game.damage`, `nearby` iteration order, `trace`, `pointContents(origin)
// & 24` lava probes, combat `create`/`setHealth`/`setTraits`, sounds
// (volumes/pitch/attenuation), `q2:` effects, `playerEffect` blinds, the
// `muzzleflash` emit, and `publishProjectile` stay host-bound. Kernels
// below take those outcomes as explicit facts and never invent a trace
// result.
// ---------------------------------------------------------------------------

/// Combat health the warn window pins the bomb to (`setHealth(actor, 1)`).
pub const NUKE_WARN_HEALTH: i32 = 1;
/// Warn sound (`weapons/nukewarn2.wav`, volume 10, pitch 1; attenuation
/// is [`warn_attenuation`]).
pub const NUKE_WARN_SOUND: &str = "weapons/nukewarn2.wav";
/// Blast sound (`weapons/grenlx1a.wav`, volume 10, pitch 1).
pub const NUKE_BLAST_SOUND: &str = "weapons/grenlx1a.wav";
/// Quake rumble sound (`world/rumble.wav`, volume 0, pitch 0.75).
pub const NUKE_RUMBLE_SOUND: &str = "world/rumble.wav";
/// Blast effects in emission order (`explosion1_big`, then `nukeblast`).
pub const NUKE_BLAST_EFFECTS: &[&str] = &["q2:explosion1_big", "q2:nukeblast"];
/// Indirect-blind trace mask (TS `mask: 3`).
pub const NUKE_TRACE_MASK: i32 = 3;
/// Quake mass default when combat has no read (`combat.read?.mass ?? 200`).
pub const NUKE_QUAKE_DEFAULT_MASS: f64 = 200.0;
/// Damage sound on detonation (`items/damage3.wav`; gate is [`blast_sound`]).
pub const NUKE_DAMAGE_SOUND: &str = "items/damage3.wav";
/// Lava contents mask (`pointContents(origin) & 24` in `Nuke_Think`).
pub const NUKE_LAVA_MASK: i32 = 24;

/// Lava hit in the warn window (`(contents & 24) != 0` in `Nuke_Think`).
pub fn nuke_lava_hit(contents: i32) -> bool {
    (contents & NUKE_LAVA_MASK) != 0
}

/// Damage-to-multiplier derivation (`entity.damage / 400` in
/// `Nuke_Think`). Canonical fire damages are exact multiples, so the
/// integer quotient feeds [`warn_divisor`] and [`muzzle_flash`]
/// unchanged.
pub fn nuke_multiplier_from_damage(damage: i32) -> i32 {
    damage / NUKE_DAMAGE
}

/// Warn-think schedule: 0.1 inside the warn window (flash ticks), else
/// `frame_seconds` (TS `schedule(entity, 0.1, nukeThink)` vs
/// `schedule(entity, game.host.frameSeconds(), nukeThink)`).
pub fn nuke_think_schedule(near: bool, frame_seconds: f64) -> f64 {
    if near {
        0.1
    } else {
        frame_seconds
    }
}

/// Blast target gate (`nukeExplode` first pass): the bomb itself, dead
/// actors, damage-immune actors, and actors without a body are skipped;
/// otherwise monsters, players, and `damageableTarget` actors take the
/// [`nuke_blast_hit`] points. The host supplies `is_live`,
/// `can_take_damage`, and `body_present`; the
/// `nearby(origin, radius * 2)` scan order stays host-bound.
pub fn nuke_blast_target(
    is_self: bool,
    is_live: bool,
    can_take_damage: bool,
    body_present: bool,
    is_player: bool,
    is_monster: bool,
    damageable_target: bool,
) -> bool {
    if is_self || !is_live || !can_take_damage || !body_present {
        return false;
    }
    is_player || is_monster || damageable_target
}

/// Blast distance (`nukeExplode`): the Euclidean distance from the blast
/// origin to the target's bounds center (`body.origin +
/// (bounds.min + bounds.max) * 0.5`; the center idiom matches
/// `dabeam_target_center` / `anchor_center`).
pub fn nuke_blast_distance(
    origin: [f64; 3],
    body_origin: [f64; 3],
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
) -> f64 {
    let dx = (body_origin[0] + (bounds_min[0] + bounds_max[0]) * 0.5) - origin[0];
    let dy = (body_origin[1] + (bounds_min[1] + bounds_max[1]) * 0.5) - origin[1];
    let dz = (body_origin[2] + (bounds_min[2] + bounds_max[2]) * 0.5) - origin[2];
    dx.hypot(dy).hypot(dz)
}

/// Blast `game.damage` parameters (`nukeExplode`): direct and knockback
/// both pay the truncated points, impulse is 1, and the weapon item is
/// `"q2:ammo_nuke"`. The means-of-death (nuke MOD 47, see above) and the
/// point/normal (`body.origin - origin` at `origin`) stay host-bound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NukeBlastDamage {
    pub direct: i32,
    pub knockback: i32,
    pub impulse: i32,
    pub weapon: &'static str,
}

/// Blast damage from the truncated direct hit.
pub fn nuke_blast_damage(damage: i32) -> NukeBlastDamage {
    NukeBlastDamage {
        direct: damage,
        knockback: damage,
        impulse: 1,
        weapon: "q2:ammo_nuke",
    }
}

/// Quake target gate (`Nuke_Quake`): players with no ground are skipped
/// (`body.ground === null`); the host merges the [`nuke_quake_push`]
/// delta into the body velocity with `mass` defaulting to
/// [`NUKE_QUAKE_DEFAULT_MASS`].
pub fn nuke_quake_target(ground_present: bool) -> bool {
    ground_present
}

/// `fireNuke` spawn plan over `throwMine`: classname, callback seeds,
/// bomb fields, collision box, and the `publishProjectile` behavior.
/// The `die`/`touch` assignments, the combat create (health
/// [`NUKE_HEALTH`], armor none/none, mass 0, damageable, not
/// invulnerable), the first think after `frameSeconds()`, and the
/// `throwMine` remainder (model, velocity lob, `teamMaster`,
/// `damageableTarget`, render flag) stay host-bound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NukeFirePlan {
    pub classname: &'static str,
    pub think_seed: &'static str,
    pub touch_seed: &'static str,
    pub die_seed: &'static str,
    pub damage: i32,
    pub radius: i32,
    pub fuse: f64,
    pub health: i32,
    pub mass: f64,
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub weapon: &'static str,
    pub role: &'static str,
}

/// Assembled nuke module (`Q2MissionPackNuke` equivalent): registration
/// lists, callback dispatch, and the fire plan. Step execution stays in
/// the free kernels above; reason state travels in [`NukeState`]. The
/// `nukeDie` immunity write, the warn-window `setHealth(1)` /
/// `owner = null` writes, `motion`/`show`, the muzzleflash emit
/// (`silenced: false`, flash from [`muzzle_flash`]), the `nuke-blind`
/// player effects, and the detonation `visible = false` / `show` writes
/// stay host-bound behind the plans below.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NukeModule;

/// Dispatch a nuke callback by name: think/touch/die names from the
/// `callbacks` tables; `pain` (absent in `nuke.ts`) is always Unknown.
pub fn dispatch_callback(kind: CallbackKind, name: &str) -> CallbackOutcome {
    let known = match kind {
        CallbackKind::Think => NUKE_THINK_NAMES.contains(&name),
        CallbackKind::Touch => NUKE_TOUCH_NAMES.contains(&name),
        CallbackKind::Die => NUKE_DIE_NAMES.contains(&name),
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

impl NukeModule {
    /// Nuke think callback names (`callbacks.think` additions).
    pub fn think_names(&self) -> Vec<&'static str> {
        NUKE_THINK_NAMES.to_vec()
    }

    /// Nuke touch callback names (`callbacks.touch` additions).
    pub fn touch_names(&self) -> Vec<&'static str> {
        NUKE_TOUCH_NAMES.to_vec()
    }

    /// Nuke die callback names (`callbacks.die` additions).
    pub fn die_names(&self) -> Vec<&'static str> {
        NUKE_DIE_NAMES.to_vec()
    }

    /// `fireNuke` spawn plan: `nuke` off `Nuke_Think` after a frame
    /// tick; `wait = now + ` [`FUSE`].
    pub fn fire_nuke(&self, multiplier: i32) -> NukeFirePlan {
        let spec = nuke_fire_spec(multiplier);
        NukeFirePlan {
            classname: "nuke",
            think_seed: "Nuke_Think",
            touch_seed: "nuke_bounce",
            die_seed: "nuke_die",
            damage: spec.damage,
            radius: spec.radius,
            fuse: FUSE,
            health: spec.health,
            mass: 0.0,
            bounds_min: [-8.0, -8.0, 0.0],
            bounds_max: [8.0, 8.0, 16.0],
            weapon: "q2:ammo_nuke",
            role: "grenade",
        }
    }
}

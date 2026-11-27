// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 ballistics kernels + live fire execution. Port of
//! `src/content/q2/foundation/weapons/ballistics.ts` (Q2Ballistics class,
//! adapted from id Software g_weapon.c / g_weapon.cpp). The pure spread,
//! noise, dodge, projectile and explosion kernels are exact, and
//! `Q2BallisticsLive` executes the class body (hitscan/rail/melee,
//! projectile spawns, touches and thinks) over `Q2BallisticsHost`.

use crate::q2_weapons::{q2_actor_shot_mask, PLAYER_CONTENTS, WATER_MASK};

/// Native `vectorToAngles` (`vectorToAnglesRule("native")`).
fn vector_to_angles_native(value: [f64; 3]) -> [f64; 3] {
    if value[0] == 0.0 && value[1] == 0.0 {
        return [if value[2] > 0.0 { -90.0 } else { -270.0 }, 0.0, 0.0];
    }
    let mut yaw = value[1].atan2(value[0]) * 180.0 / std::f64::consts::PI;
    if yaw < 0.0 {
        yaw += 360.0;
    }
    let forward = (value[0] * value[0] + value[1] * value[1]).sqrt();
    let mut pitch = value[2].atan2(forward) * 180.0 / std::f64::consts::PI;
    if pitch < 0.0 {
        pitch += 360.0;
    }
    [-pitch, yaw, 0.0]
}

/// Native `angleVectors` (`angleVectorsRule("native")`): forward/right/up.
fn angle_vectors_native(angles: [f64; 3]) -> ([f64; 3], [f64; 3], [f64; 3]) {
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

fn normalize3(v: [f64; 3]) -> [f64; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len == 0.0 {
        v
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}

/// `contents(trace)`: Q1 traces carry no Q2 contents word.
fn trace_contents(trace: &BallisticsTraceResult) -> i32 {
    if trace.is_q1 {
        0
    } else {
        trace.contents
    }
}

/// `normal(trace)`: only a plane contact has a normal, else zero.
fn trace_normal(trace: &BallisticsTraceResult) -> [f64; 3] {
    if trace.is_plane {
        trace.normal
    } else {
        [0.0, 0.0, 0.0]
    }
}

/// Touch sky test: `(contact.surface?.nativeFlags ?? 0) & 4`, with the
/// host-precomputed `is_sky` as the same signal when flags are unset.
fn contact_sky(contact: &Q2ProjectileContact) -> bool {
    (contact.surface_native_flags & 4) != 0 || contact.is_sky
}

/// `centroid(game, actor)`: body origin plus half the bounds span.
fn centroid(host: &dyn Q2BallisticsHost, actor: u32) -> Option<[f64; 3]> {
    if !host.has_body(actor) {
        return None;
    }
    let origin = host.body_origin(actor);
    let (min, max) = host.body_bounds(actor);
    Some([
        origin[0] + (min[0] + max[0]) * 0.5,
        origin[1] + (min[1] + max[1]) * 0.5,
        origin[2] + (min[2] + max[2]) * 0.5,
    ])
}

/// `lerpAngleRule(from, to, fraction, "delta")` (`core/math.ts`).
fn lerp_angle_delta(from: f64, to: f64, fraction: f64) -> f64 {
    let delta = to - from;
    let wrapped = if delta > 180.0 {
        delta - 360.0
    } else if delta < -180.0 {
        delta + 360.0
    } else {
        delta
    };
    from + wrapped * fraction
}

fn spread_endpoint_from(
    host: &mut dyn Q2BallisticsHost,
    origin: [f64; 3],
    dir_vec: [f64; 3],
    factor: f64,
    h_spread: f64,
    v_spread: f64,
) -> [f64; 3] {
    let angles = vector_to_angles_native(dir_vec);
    let (fwd, right, up) = angle_vectors_native(angles);
    let r = (host.random() * 2.0 - 1.0) * h_spread * factor;
    let u = (host.random() * 2.0 - 1.0) * v_spread * factor;
    [
        origin[0] + fwd[0] * TRACE_RANGE + right[0] * r + up[0] * u,
        origin[1] + fwd[1] * TRACE_RANGE + right[1] * r + up[1] * u,
        origin[2] + fwd[2] * TRACE_RANGE + right[2] * r + up[2] * u,
    ]
}

/// `Q2HandGrenadeLaunch` (`weapons/ballistics.ts`): hand grenade throw spec.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2HandGrenadeLaunch {
    pub start: [f64; 3],
    pub direction: [f64; 3],
    pub damage: f64,
    pub speed: f64,
    pub timer: f64,
    pub radius: i32,
    pub held: bool,
    pub gravity: f64,
    pub players_collide: bool,
}

/// `Q2GrenadeAdjustment` (`weapons/types.ts`): launcher/grenade up/right bias.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2GrenadeAdjustment {
    pub right: f64,
    pub up: f64,
    pub gravity: f64,
}

/// `Q2ProjectileContact` = `TouchContact` (`weapons/ballistics.ts` + `contracts/world.ts`).
/// Minimal director/world contact view for projectile touch arms.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ProjectileContact {
    pub self_actor: u32,
    pub other: u32,
    pub plane_normal: Option<[f64; 3]>,
    pub surface_name: Option<String>,
    pub surface_native_flags: i32,
    pub is_sky: bool,
}

/// Trace outcome over the director/world seams (simplified `TraceResult`).
#[derive(Clone, Debug, PartialEq)]
pub struct BallisticsTraceResult {
    pub fraction: f64,
    pub end: [f64; 3],
    pub start: [f64; 3],
    pub contents: i32,
    pub hit_actor: Option<u32>,
    pub normal: [f64; 3],
    pub is_plane: bool,
    pub is_sky: bool,
    pub start_solid: bool,
    pub surface_name: String,
    pub surface_flags: i32,
    pub is_q1: bool,
}

impl BallisticsTraceResult {
    pub fn open(start: [f64; 3], end: [f64; 3]) -> Self {
        Self {
            fraction: 1.0,
            end,
            start,
            contents: 0,
            hit_actor: None,
            normal: [0.0, 0.0, 1.0],
            is_plane: false,
            is_sky: false,
            start_solid: false,
            surface_name: String::new(),
            surface_flags: 0,
            is_q1: false,
        }
    }
}

/// `Q2WeaponTarget` view (`foundation/host.ts`): solid/laser/damageable
/// flags the rail and BFG pierce/acquire gates read.
#[derive(Clone, Debug, PartialEq)]
pub struct BallisticsWeaponTarget {
    pub solid: String,
    pub laser_immune: bool,
    pub damageable_target: bool,
    pub bfg_explobox: bool,
}

/// `WeaponTrajectoryUpdate` (`contracts/weapon-behavior.ts`): replacement
/// body a weapon-behavior launch hands back for a fresh projectile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BallisticsTrajectoryUpdate {
    pub origin: [f64; 3],
    pub velocity: [f64; 3],
    pub angles: [f64; 3],
}

/// Director/world seam for Q2 ballistics live fire execution.
/// Covers `Q2GameServices` entity lifecycle (`create`/`move`/`schedule`/
/// `remove`/`solid`/`motion`/`show`) and `Q2FoundationHost` world
/// queries (`trace`/`pointContents`/`random`/`now`/`isPlayer`/
/// `isMonster`/`combat`/`inventory` reads) plus damage authority.
/// All methods default to no-ops so existing hosts keep compiling.
pub trait Q2BallisticsHost {
    fn now(&self) -> f64 {
        0.0
    }
    fn frame_seconds(&self) -> f64 {
        0.1
    }
    fn random(&mut self) -> f64 {
        0.5
    }
    fn edition_rerelease(&self) -> bool {
        false
    }
    fn deathmatch(&self) -> bool {
        false
    }
    fn skill(&self) -> i32 {
        0
    }
    fn point_contents(&self, _point: [f64; 3]) -> i32 {
        0
    }
    fn body_origin(&self, _actor: u32) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    fn body_bounds(&self, _actor: u32) -> ([f64; 3], [f64; 3]) {
        ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0])
    }
    fn body_velocity(&self, _actor: u32) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    fn body_angles(&self, _actor: u32) -> [f64; 3] {
        [0.0, 0.0, 0.0]
    }
    fn is_live(&self, _actor: u32) -> bool {
        false
    }
    fn is_player(&self, _actor: u32) -> bool {
        false
    }
    fn is_monster(&self, _actor: u32) -> bool {
        false
    }
    fn can_take_damage(&self, _actor: u32) -> bool {
        false
    }
    fn health(&self, _actor: u32) -> f64 {
        0.0
    }
    fn trace(
        &mut self,
        start: [f64; 3],
        end: [f64; 3],
        _ignore: Option<u32>,
        _mask: i32,
        _exclude: &[u32],
    ) -> BallisticsTraceResult {
        BallisticsTraceResult::open(start, end)
    }
    fn trace_ballistics(
        &mut self,
        start: [f64; 3],
        end: [f64; 3],
        ignore: Option<u32>,
        mask: i32,
        exclude: &[u32],
    ) -> BallisticsTraceResult {
        self.trace(start, end, ignore, mask, exclude)
    }
    fn create(&mut self, classname: &str) -> u32 {
        let _ = classname;
        0
    }
    fn create_projectile(
        &mut self,
        classname: &str,
        owner: u32,
        start: [f64; 3],
        direction: [f64; 3],
        speed: f64,
        model: &str,
        effects: i32,
        clip_mask: i32,
    ) -> u32 {
        let _ = (
            classname, owner, start, direction, speed, model, effects, clip_mask,
        );
        0
    }
    fn move_entity(
        &mut self,
        _actor: u32,
        _origin: [f64; 3],
        _velocity: [f64; 3],
        _angles: [f64; 3],
    ) {
    }
    fn schedule(&mut self, _actor: u32, _delay: f64, _kind: &str) {}
    fn remove(&mut self, _actor: u32) {}
    fn solid(&mut self, _actor: u32, _kind: &str) {}
    fn motion(&mut self, _actor: u32, _kind: &str) {}
    fn show(&mut self, _actor: u32) {}
    fn emit_effect(
        &mut self,
        _name: &str,
        _origin: [f64; 3],
        _dir: [f64; 3],
        _count: i32,
        _color: i32,
    ) {
    }
    fn emit_beam(
        &mut self,
        _effect: &str,
        _actor: Option<u32>,
        _start: [f64; 3],
        _end: [f64; 3],
        _duration: f64,
    ) {
    }
    fn emit_sound(&mut self, _actor: u32, _origin: [f64; 3], _path: &str, _loop_action: &str) {}
    fn sound(&mut self, _actor: u32, _path: &str) {}
    fn deal_damage(
        &mut self,
        _target: u32,
        _attacker: u32,
        _inflictor: u32,
        _amount: f64,
        _kick: f64,
        _direction: [f64; 3],
        _point: [f64; 3],
        _normal: [f64; 3],
        _means: i32,
        _flags: i32,
        _weapon: Option<&str>,
    ) {
    }
    fn deal_radius_damage(
        &mut self,
        _inflictor: u32,
        _attacker: Option<u32>,
        _damage: f64,
        _ignore: Option<u32>,
        _radius: f64,
        _means: i32,
        _flags: i32,
        _weapon: Option<&str>,
    ) {
    }
    fn can_damage(&self, _target: u32, _inflictor: u32) -> bool {
        true
    }
    fn noise(&mut self, _actor: u32, _origin: [f64; 3], _secondary: bool) {}
    fn dodge(&mut self, _monster: u32, _attacker: u32, _eta: f64, _trace: &BallisticsTraceResult) {}
    fn mark_dodgeable(&mut self, _actor: u32) {}
    fn nearby(&self, _origin: [f64; 3], _radius: f64) -> Vec<u32> {
        Vec::new()
    }
    fn players_collide(&self, _actor: u32) -> bool {
        true
    }
    fn gravity(&self, _actor: u32) -> f64 {
        800.0
    }
    fn entity_flags(&self, _actor: u32) -> i32 {
        0
    }
    fn monster_notarget(&self, _actor: u32) -> bool {
        false
    }
    /// `inputs[owner].notarget` (`playerNoiseForActor` first gate), distinct
    /// from the monster-target observation above.
    fn input_notarget(&self, _actor: u32) -> bool {
        false
    }
    /// `options.mode === "singleplayer"` (rocket debris gate).
    fn singleplayer(&self) -> bool {
        !self.deathmatch()
    }
    /// `bodies.read(actor) !== null`: a shared body exists for the actor.
    fn has_body(&self, _actor: u32) -> bool {
        true
    }
    /// `body.ground !== null` (grenade explosion effect choice).
    fn has_ground(&self, _actor: u32) -> bool {
        true
    }
    /// `entity.skin` (BFG laser-sparks color).
    fn projectile_skin(&self, _actor: u32) -> i32 {
        0
    }
    /// `game.weaponTarget(actor)` (`Q2WeaponTarget` view, or `None`).
    fn weapon_target(&self, _actor: u32) -> Option<BallisticsWeaponTarget> {
        None
    }
    /// `hooks.canTarget(attacker, target)` (CTF BFG acquisition gate).
    fn can_target(&self, _attacker: Option<u32>, _target: u32) -> bool {
        true
    }
    /// `hooks.emit({kind: "invisibility-reveal", actor, until})`.
    fn reveal_invisibility(&mut self, _actor: u32, _until: f64) {}
    /// `game.disguiseViolation = {actor, until}` (disguised weapon shot).
    fn disguise_violation(&mut self, _actor: u32, _until: f64) {}
    /// `entity.angularVelocity = ...` (grenade tumble, debris spin).
    fn set_angular_velocity(&mut self, _actor: u32, _velocity: [f64; 3]) {}
    /// `entity.model = ...` after spawn (BFG blast sprite swap).
    fn set_model(&mut self, _actor: u32, _model: &str) {}
    /// `entity.effects &= ~mask` (BFG blast clears the glow bit).
    fn clear_effects(&mut self, _actor: u32, _mask: i32) {}
    /// `entity.renderFlags |= flag` (rerelease launcher grenade lock-on).
    fn set_render_flag(&mut self, _actor: u32, _flag: i32) {}
    /// `entity.dodgeable = false` after spawn (BFG blast).
    fn set_dodgeable(&mut self, _actor: u32, _dodgeable: bool) {}
    /// `entity.touch = null` (spent BFG blast stops touching).
    fn clear_touch(&mut self, _actor: u32) {}
    /// `combat.create(...)` with `canTakeDamage` (rocket debris gib piece).
    fn make_damageable(&mut self, _actor: u32) {}
    /// `bodies.write(owned, {...body, velocity, ground})` (`fireHit` kick).
    /// The default preserves origin/angles through `move_entity`.
    fn write_velocity(&mut self, actor: u32, velocity: [f64; 3], _clear_ground: bool) {
        let origin = self.body_origin(actor);
        let angles = self.body_angles(actor);
        self.move_entity(actor, origin, velocity, angles);
    }
    /// `host.weaponBehavior.launch(...)` + `projectTrajectory`: returns the
    /// replacement body for a player projectile, or `None` to keep the
    /// ballistic spawn body untouched.
    fn launch_behavior(
        &mut self,
        _projectile: u32,
        _shooter: u32,
        _weapon: &str,
        _role: &str,
        _origin: [f64; 3],
        _velocity: [f64; 3],
        _angles: [f64; 3],
    ) -> Option<BallisticsTrajectoryUpdate> {
        None
    }
}

/// Silencer reveal: a silenced shot reveals for 0.4 s, a loud shot 2 s.
pub const SILENCER_REVEAL_QUIET: f64 = 0.4;
pub const SILENCER_REVEAL_LOUD: f64 = 2.0;
/// Disguised shooter stays the target for 0.5 s after a weapon shot.
pub const DISGUISE_TARGET_WINDOW: f64 = 0.5;
/// FL_DISGUISED flag.
pub const FL_DISGUISED: i32 = 0x8000;
/// Classic dodge gate: skill-0 monsters keep 25% of player shots.
pub const DODGE_SKILL0_KEEP: f64 = 0.25;
/// Facing dot for a dodge: the target must face the shot.
pub const DODGE_FACING_DOT: f64 = 0.3;
/// Facing dot for the rerelease checkDodge scan.
pub const CHECK_DODGE_DOT: f64 = 0.35;
/// Projectile despawn for rockets: 8000 / speed.
pub const ROCKET_LIFETIME: f64 = 8000.0;
/// Bolt despawn.
pub const BLASTER_LIFETIME: f64 = 2.0;
/// Debris lifetime: 5 + rand*5.
pub const DEBRIS_BASE: f64 = 5.0;
pub const DEBRIS_SPREAD: f64 = 5.0;
/// BFG think cadence.
pub const BFG_TICK: f64 = 0.1;
/// BFG laser range.
pub const BFG_SCAN_RANGE: f64 = 2048.0;
/// BFG ambient arc range.
pub const BFG_AMBIENT_RANGE: f64 = 256.0;
/// BFG proximity scan radius.
pub const BFG_NEARBY: f64 = 256.0;
/// Beam duration for lightning.
pub const BFG_LIGHTNING_DURATION: f64 = 0.3;
/// BFG touch blast: 200 direct + 200 radius within 100.
pub const BFG_TOUCH_DAMAGE: f64 = 200.0;
pub const BFG_TOUCH_RADIUS: f64 = 100.0;
/// Grenade gravity base: rerelease scales the owner's gravity by /800.
pub const GRENADE_GRAVITY_BASE: f64 = 800.0;
/// Rerelease grenade model effect bit for monster grenades.
pub const GRENADE_MONSTER_EFFECT: i64 = 1 << 37;
/// Blaster bolt model/effects: classic laser model, server flag 2.
pub const BLASTER_MODEL: &str = "models/objects/laser/tris.md2";
pub const BLASTER_SERVER_FLAG: i32 = 2;
pub const BLASTER_LOOP: &str = "misc/lasfly.wav";
/// Rocket model/effects/loop.
pub const ROCKET_MODEL: &str = "models/objects/rocket/tris.md2";
pub const ROCKET_EFFECTS: i32 = 16;
pub const ROCKET_LOOP: &str = "weapons/rockfly.wav";
/// BFG model/effects/loop.
pub const BFG_MODEL: &str = "sprites/s_bfg1.sp2";
pub const BFG_EFFECTS: i32 = 128 | 8192;
pub const BFG_LOOP: &str = "weapons/bfg__l1a.wav";
pub const BFG_SOUND: &str = "weapons/bfg__x1b.wav";
pub const BFG_BLAST_MODEL: &str = "sprites/s_bfg3.sp2";
/// Grenade model bases and loop.
pub const GRENADE_MODEL: &str = "models/objects/grenade/tris.md2";
pub const GRENADE2_MODEL: &str = "models/objects/grenade2/tris.md2";
pub const GRENADE3_MODEL: &str = "models/objects/grenade3/tris.md2";
pub const GRENADE4_MODEL: &str = "models/objects/grenade4/tris.md2";
pub const HAND_LOOP: &str = "weapons/hgrenc1b.wav";
pub const HAND_THROW_SOUND: &str = "weapons/hgrent1a.wav";
/// Debris model.
pub const DEBRIS_MODEL: &str = "models/objects/debris2/tris.md2";
/// Trace range for all hitscan.
pub const TRACE_RANGE: f64 = 8192.0;
/// Close-range forward aim distance.
pub const CLOSE_AIM: f64 = 128.0;
/// Rerelease pierce table cap.
pub const PIERCE_CAP: usize = 16;
/// BFG target mask: world + contents + players (rerelease adds player bits).
pub const BFG_LASER_MASK: i64 = 1 | 0x2000000 | 0x4000000;

/// Means-of-death -> weapon item (`weaponForMod`).
pub fn weapon_for_mod(mod_value: i32) -> Option<&'static str> {
    match mod_value {
        1 => Some("q2:weapon_blaster"),
        2 => Some("q2:weapon_shotgun"),
        3 => Some("q2:weapon_supershotgun"),
        4 => Some("q2:weapon_machinegun"),
        5 => Some("q2:weapon_chaingun"),
        10 => Some("q2:weapon_hyperblaster"),
        _ => None,
    }
}

/// Silencer reveal time for one shot.
pub fn silencer_reveal(silenced: bool) -> f64 {
    if silenced {
        SILENCER_REVEAL_QUIET
    } else {
        SILENCER_REVEAL_LOUD
    }
}

/// `playerNoise` gate: deathmatch (and notarget) never alert monsters.
pub fn noise_alerts(deathmatch: bool, notarget: bool) -> bool {
    !deathmatch && !notarget
}

/// `playerNoise` disguised gate: only weapon shots alert, and only for 0.5 s.
pub fn disguise_alerts(disguised: bool, kind_weapon: bool) -> bool {
    !disguised || kind_weapon
}

/// Disguised violation deadline.
pub fn disguise_deadline(now: f64) -> f64 {
    now + DISGUISE_TARGET_WINDOW
}

/// `checkDodge` gate (classic only, skill-0 kept shots face the shot).
pub fn dodge_gate(
    classic: bool,
    is_player: bool,
    skill: i32,
    random: f64,
    facing_dot: f64,
) -> bool {
    classic
        && is_player
        && (skill != 0 || random <= DODGE_SKILL0_KEEP)
        && facing_dot > DODGE_FACING_DOT
}

/// `checkDodge` ETA to a monster: remaining trace length minus half-width.
pub fn dodge_eta(trace_length: f64, half_width: f64, speed: f64) -> f64 {
    (trace_length - half_width) / speed
}

/// `fireLead` spread endpoint: fwd*8192 + right*r + up*u, r/u random spreads.
pub fn spread_endpoint(
    origin: [f64; 3],
    forward: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    h_spread: f64,
    v_spread: f64,
    factor: f64,
    rand_r: f64,
    rand_u: f64,
) -> [f64; 3] {
    let r = (rand_r * 2.0 - 1.0) * h_spread * factor;
    let u = (rand_u * 2.0 - 1.0) * v_spread * factor;
    [
        origin[0] + forward[0] * TRACE_RANGE + right[0] * r + up[0] * u,
        origin[1] + forward[1] * TRACE_RANGE + right[1] * r + up[1] * u,
        origin[2] + forward[2] * TRACE_RANGE + right[2] * r + up[2] * u,
    ]
}

/// Splash color for a water hit: brown water classifies 3 vs 2, blue 4, else 5.
pub fn water_color(contents: i64, brown_name: bool, _brown: bool) -> i32 {
    if contents & 32 != 0 {
        if brown_name {
            3
        } else {
            2
        }
    } else if contents & 16 != 0 {
        4
    } else {
        5
    }
}

/// `fireLead` sky gate: non-sky hits hurt in classic, sky never hurts in
/// rerelease either.
pub fn sky_blocks_damage(sky: bool, rerelease: bool) -> bool {
    sky && !rerelease
}

/// Rerelease pierce: contents monsters beyond the first stay in the table.
pub fn pierce_continue(is_monster: bool, already_excluded: bool) -> bool {
    is_monster && !already_excluded
}

/// `fireRail` pierce: monsters/players/box always pierce; rerelease also
/// pierces damageable/empty/dead targets.
pub fn rail_pierces(
    is_monster: bool,
    is_player: bool,
    solid_box: bool,
    rerelease: bool,
    damageable: bool,
    solid_none: bool,
    solid_trigger: bool,
    dead: bool,
) -> bool {
    is_monster
        || is_player
        || solid_box
        || (rerelease && (damageable || solid_none || solid_trigger || dead))
}

/// `fireHit` side clamp: inside the target's x-extent keeps the aim side,
/// outside clamps to the near face in the rerelease sense.
pub fn hit_side(side: f64, bounds_min_x: f64, bounds_max_x: f64, rerelease: bool) -> f64 {
    if side > bounds_min_x && side < bounds_max_x {
        side
    } else if rerelease {
        side.min(bounds_max_x).max(bounds_min_x)
    } else if side < 0.0 {
        bounds_min_x
    } else {
        bounds_max_x
    }
}

/// `fireHit` classic range trim: the shared base trims the target half-width.
pub fn hit_range(base: f64, inside: bool, half_width: f64, rerelease: bool) -> f64 {
    if rerelease {
        base
    } else if inside {
        base - half_width
    } else {
        base
    }
}

/// `fireHit` contact velocity: inherit the target's velocity plus a center
/// kick along the impact direction.
pub fn hit_kick(velocity: [f64; 3], center_offset: [f64; 3], kick: f64) -> [f64; 3] {
    let len = (center_offset[0] * center_offset[0]
        + center_offset[1] * center_offset[1]
        + center_offset[2] * center_offset[2])
        .sqrt();
    if len == 0.0 {
        return velocity;
    }
    [
        velocity[0] + center_offset[0] / len * kick,
        velocity[1] + center_offset[1] / len * kick,
        velocity[2] + center_offset[2] / len * kick,
    ]
}

/// `fireBlaster` direction: classic normalizes, rerelease keeps the input.
pub fn blaster_direction(direction: [f64; 3], classic: bool) -> [f64; 3] {
    if classic {
        let len = (direction[0] * direction[0]
            + direction[1] * direction[1]
            + direction[2] * direction[2])
            .sqrt();
        if len == 0.0 {
            direction
        } else {
            [direction[0] / len, direction[1] / len, direction[2] / len]
        }
    } else {
        direction
    }
}

/// Bolt despawn schedule.
pub fn blaster_lifetime() -> f64 {
    BLASTER_LIFETIME
}

/// Rocket despawn schedule.
pub fn rocket_lifetime(speed: f64) -> f64 {
    ROCKET_LIFETIME / speed
}

/// Debris lifetime for one random draw.
pub fn debris_lifetime(random: f64) -> f64 {
    DEBRIS_BASE + random * DEBRIS_SPREAD
}

/// Grenade model by edition/hand/monster.
pub fn grenade_model(rerelease: bool, hand: bool, monster: bool) -> &'static str {
    if hand {
        if rerelease {
            GRENADE3_MODEL
        } else {
            GRENADE2_MODEL
        }
    } else if rerelease && !monster {
        GRENADE4_MODEL
    } else {
        GRENADE_MODEL
    }
}

/// Grenade classname by edition/hand.
pub fn grenade_classname(rerelease: bool, hand: bool) -> &'static str {
    if hand {
        if rerelease {
            "hand_grenade"
        } else {
            "hgrenade"
        }
    } else {
        "grenade"
    }
}

/// Grenade timer effect bit (monster grenades only).
pub fn grenade_effects(rerelease: bool, monster: bool, hand: bool) -> i64 {
    if rerelease && monster && !hand {
        32 | GRENADE_MONSTER_EFFECT
    } else {
        32
    }
}

/// Grenade spawnflags: hand = 1 (held 3), launcher = 0.
pub fn grenade_spawnflags(hand: bool, held: bool) -> i32 {
    if hand {
        if held {
            3
        } else {
            1
        }
    } else {
        0
    }
}

/// Grenade gravity scale: rerelease divides the owner gravity by 800.
pub fn grenade_gravity(rerelease: bool, owner_gravity: f64) -> f64 {
    if rerelease {
        owner_gravity / GRENADE_GRAVITY_BASE
    } else {
        1.0
    }
}

/// Grenade `spawnflags & 1` / `& 2` decodes.
pub fn grenade_hand(spawnflags: i32) -> bool {
    (spawnflags & 1) != 0
}
pub fn grenade_held(spawnflags: i32) -> bool {
    (spawnflags & 2) != 0
}

/// `grenadeExplode` direct points: damage minus half the center distance.
pub fn grenade_direct_points(damage: f64, distance: f64) -> i32 {
    (damage - 0.5 * distance).trunc() as i32
}

/// `radiusDamage` points: damage minus half the center distance.
pub fn radius_points(damage: f64, distance: f64, self_damage: bool) -> i32 {
    let mut points = damage - 0.5 * distance;
    if self_damage {
        points *= 0.5;
    }
    points.trunc() as i32
}

/// `bfgExplode` falloff: damage * (1 - sqrt(distance / radius)).
pub fn bfg_points(damage: f64, distance: f64, radius: f64) -> i32 {
    (damage * (1.0 - (distance / radius).sqrt())).trunc() as i32
}

/// BFG laser damage by mode.
pub fn bfg_laser_damage(deathmatch: bool) -> i32 {
    if deathmatch {
        5
    } else {
        10
    }
}

/// BFG laser mask with player contents in rerelease.
pub fn bfg_laser_mask(rerelease: bool) -> i64 {
    if rerelease {
        BFG_LASER_MASK | PLAYER_CONTENTS
    } else {
        BFG_LASER_MASK
    }
}

/// Water contents gate for bubble trails and explosion effects.
pub fn in_water(contents: i64) -> bool {
    (contents & WATER_MASK) != 0
}

/// `fireLead` water mask tracking: the initial mask gains water bits until a
/// water hit strips them.
pub fn lead_mask(shot_mask: i64, wet_start: bool) -> i64 {
    if wet_start {
        shot_mask
    } else {
        shot_mask | WATER_MASK
    }
}

// ---------------------------------------------------------------------------
// Q2Ballistics live dispatch (`Q2Ballistics` in `weapons/ballistics.ts`).
// ---------------------------------------------------------------------------

use std::collections::HashMap;

/// Fire dispatch outcome for one shot: the host executes trace/damage.
#[derive(Clone, Debug, PartialEq)]
pub enum BallisticsFire {
    Lead {
        damage: f64,
        kick: f64,
        h_spread: f64,
        v_spread: f64,
        mod_: i32,
    },
    Shotgun {
        damage: f64,
        kick: f64,
        h_spread: f64,
        v_spread: f64,
        count: i32,
        mod_: i32,
    },
    Rail {
        damage: f64,
        kick: f64,
    },
    Blaster {
        damage: f64,
        speed: f64,
        effects: i32,
        hyper: bool,
    },
    Grenade {
        damage: f64,
        speed: f64,
        fuse: f64,
        radius: i32,
    },
    Rocket {
        damage: f64,
        speed: f64,
        radius: i32,
    },
    Bfg {
        damage: f64,
    },
}

/// Per-projectile private fields TS keeps on the `Q2Entity` (`owner`/
/// `damage`/`damageRadius`/`radiusDamage`/`speed`/`spawnflags`/`enemy`/
/// `timestamp`/`frame`/`touch`). Read by the touch/think arms below.
#[derive(Clone, Debug)]
struct ProjectileState {
    owner: Option<u32>,
    damage: f64,
    damage_radius: f64,
    radius_damage: f64,
    speed: f64,
    spawnflags: i32,
    enemy: Option<u32>,
    timestamp: f64,
    frame: i32,
    touch_enabled: bool,
}

impl Default for ProjectileState {
    fn default() -> Self {
        Self {
            owner: None,
            damage: 0.0,
            damage_radius: 0.0,
            radius_damage: 0.0,
            speed: 0.0,
            spawnflags: 0,
            enemy: None,
            timestamp: 0.0,
            frame: 0,
            touch_enabled: true,
        }
    }
}

/// Live ballistics state: silencer charges + blaster causes.
#[derive(Clone, Debug, Default)]
pub struct Q2BallisticsLive {
    silencer: HashMap<u32, i32>,
    blaster_causes: HashMap<u32, i32>,
    projectiles: HashMap<u32, ProjectileState>,
}

impl Q2BallisticsLive {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn grant_silencer(&mut self, actor: u32, charges: i32) {
        if charges < 0 {
            return;
        }
        *self.silencer.entry(actor).or_insert(0) += charges;
    }

    pub fn silencer_shots(&self, actor: u32) -> i32 {
        *self.silencer.get(&actor).unwrap_or(&0)
    }

    /// `resetSilencer`.
    pub fn reset_silencer(&mut self, actor: u32) {
        self.silencer.remove(&actor);
    }

    /// Actor-release cleanup (`trackActors` `onRelease` leg for the tables
    /// this live owns; weapon states/inputs live in `q2_weapons`).
    pub fn release_actor(&mut self, actor: u32) {
        self.silencer.remove(&actor);
        self.blaster_causes.remove(&actor);
        self.projectiles.remove(&actor);
    }

    /// `captureProjectiles` (caller remaps actor ids into save ids).
    pub fn capture_blaster_causes(&self) -> Vec<(u32, i32)> {
        self.blaster_causes
            .iter()
            .map(|(actor, means)| (*actor, *means))
            .collect()
    }

    /// `restoreProjectiles` table leg (caller remaps save ids back first).
    pub fn restore_blaster_causes(&mut self, saved: Vec<(u32, i32)>) {
        self.blaster_causes.clear();
        for (actor, means) in saved {
            self.blaster_causes.insert(actor, means);
        }
    }

    /// Silencer table for the weapons checkpoint (caller remaps ids).
    pub fn capture_silencer(&self) -> Vec<(u32, i32)> {
        self.silencer
            .iter()
            .map(|(actor, charges)| (*actor, *charges))
            .collect()
    }

    /// Restore the silencer table (caller remaps save ids back first).
    pub fn restore_silencer(&mut self, saved: Vec<(u32, i32)>) {
        self.silencer.clear();
        for (actor, charges) in saved {
            self.silencer.insert(actor, charges);
        }
    }

    /// `playerNoise` gate plus silencer debit.
    pub fn noise_plan(
        &mut self,
        actor: u32,
        deathmatch: bool,
        notarget: bool,
        kind: &str,
        disguised: bool,
    ) -> Option<f64> {
        if deathmatch || notarget {
            return None;
        }
        if disguised && kind != "weapon" {
            return None;
        }
        if kind == "weapon" && self.silencer_shots(actor) > 0 {
            *self.silencer.get_mut(&actor).unwrap() -= 1;
            return Some(0.4);
        }
        Some(2.0)
    }

    /// `fireBullet` / `fireShotgun` dispatch over the pure spread kernels.
    pub fn dispatch(
        &self,
        weapon: &str,
        rerelease: bool,
        deathmatch: bool,
    ) -> Option<BallisticsFire> {
        crate::q2_weapons::weapon_fire(weapon, rerelease, deathmatch, 0.0, 0, false).map(
            |f| match f.kind {
                crate::q2_weapons::WeaponFireKind::Bullet => BallisticsFire::Lead {
                    damage: f.damage as f64,
                    kick: f.knockback as f64,
                    h_spread: f.direction_spread[0],
                    v_spread: f.direction_spread[1],
                    mod_: f.means,
                },
                crate::q2_weapons::WeaponFireKind::Shotgun => BallisticsFire::Shotgun {
                    damage: f.damage as f64,
                    kick: f.knockback as f64,
                    h_spread: f.direction_spread[0],
                    v_spread: f.direction_spread[1],
                    count: f.pellets,
                    mod_: f.means,
                },
                crate::q2_weapons::WeaponFireKind::Rail => BallisticsFire::Rail {
                    damage: f.damage as f64,
                    kick: f.knockback as f64,
                },
                crate::q2_weapons::WeaponFireKind::Blaster => BallisticsFire::Blaster {
                    damage: f.damage as f64,
                    speed: f.speed,
                    effects: f.effects,
                    hyper: weapon == "hyperblaster",
                },
                crate::q2_weapons::WeaponFireKind::Grenade => BallisticsFire::Grenade {
                    damage: f.damage as f64,
                    speed: f.speed,
                    fuse: f.fuse,
                    radius: f.radius,
                },
                crate::q2_weapons::WeaponFireKind::Rocket => BallisticsFire::Rocket {
                    damage: f.damage as f64,
                    speed: f.speed,
                    radius: f.radius,
                },
                crate::q2_weapons::WeaponFireKind::Bfg => BallisticsFire::Bfg {
                    damage: f.damage as f64,
                },
                crate::q2_weapons::WeaponFireKind::HandGrenade => BallisticsFire::Grenade {
                    damage: 0.0,
                    speed: 0.0,
                    fuse: 0.0,
                    radius: 0,
                },
            },
        )
    }

    /// Shot mask over the director/world seam (`shotMask` + `playersCollide`).
    pub fn shot_mask_dyn(&self, host: &dyn Q2BallisticsHost, owner: u32) -> i32 {
        q2_actor_shot_mask(host.edition_rerelease(), host.players_collide(owner)) as i32
    }

    /// `playerNoiseForActor` live execution over the host noise seam:
    /// rerelease weapon shots reveal (0.4 s silenced, 2 s loud) and debit
    /// the silencer before the deathmatch/notarget gates; a disguised
    /// weapon shot records the violation, then still makes noise.
    pub fn player_noise(
        &mut self,
        host: &mut dyn Q2BallisticsHost,
        owner: u32,
        origin: [f64; 3],
        kind: &str,
    ) {
        if !host.is_live(owner) || !host.is_player(owner) {
            return;
        }
        let charges = self.silencer_shots(owner);
        if kind == "weapon" {
            if host.edition_rerelease() {
                let until = host.now()
                    + if charges > 0 {
                        SILENCER_REVEAL_QUIET
                    } else {
                        SILENCER_REVEAL_LOUD
                    };
                host.reveal_invisibility(owner, until);
            }
            if charges > 0 {
                if let Some(v) = self.silencer.get_mut(&owner) {
                    *v -= 1;
                }
                return;
            }
        }
        if host.deathmatch() || host.input_notarget(owner) {
            return;
        }
        let disguised = (host.entity_flags(owner) & FL_DISGUISED) != 0;
        if disguised {
            if kind != "weapon" {
                return;
            }
            host.disguise_violation(owner, host.now() + DISGUISE_TARGET_WINDOW);
        } else if host.monster_notarget(owner) {
            return;
        }
        host.noise(owner, origin, kind == "impact");
    }

    /// `impactNoise`: an ownerless projectile is silent.
    fn impact_noise_for(&mut self, host: &mut dyn Q2BallisticsHost, projectile: u32) {
        let Some(owner) = self
            .projectiles
            .get(&projectile)
            .and_then(|state| state.owner)
        else {
            return;
        };
        let origin = host.body_origin(projectile);
        self.player_noise(host, owner, origin, "impact");
    }

    /// `checkDodge` live execution: classic-only, facing dot, trace miss distance.
    pub fn check_dodge(
        &self,
        host: &mut dyn Q2BallisticsHost,
        owner: u32,
        start: [f64; 3],
        direction: [f64; 3],
        speed: f64,
    ) {
        if host.edition_rerelease() || !host.is_player(owner) {
            return;
        }
        if host.skill() == 0 && host.random() > DODGE_SKILL0_KEEP {
            return;
        }
        let mask = self.shot_mask_dyn(host, owner);
        let end = [
            start[0] + direction[0] * TRACE_RANGE,
            start[1] + direction[1] * TRACE_RANGE,
            start[2] + direction[2] * TRACE_RANGE,
        ];
        let trace = host.trace(start, end, Some(owner), mask, &[]);
        let Some(target) = trace.hit_actor else {
            return;
        };
        if !host.is_monster(target) || host.health(target) <= 0.0 || !host.has_body(target) {
            return;
        }
        let body_origin = host.body_origin(owner);
        let target_origin = host.body_origin(target);
        let delta = [
            body_origin[0] - target_origin[0],
            body_origin[1] - target_origin[1],
            body_origin[2] - target_origin[2],
        ];
        let len = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
        if len == 0.0 {
            return;
        }
        let ndelta = [delta[0] / len, delta[1] / len, delta[2] / len];
        let (forward, _, _) = angle_vectors_native(host.body_angles(target));
        let dot = ndelta[0] * forward[0] + ndelta[1] * forward[1] + ndelta[2] * forward[2];
        if dot <= DODGE_FACING_DOT {
            return;
        }
        let traced = ((trace.end[0] - start[0]).powi(2)
            + (trace.end[1] - start[1]).powi(2)
            + (trace.end[2] - start[2]).powi(2))
        .sqrt();
        let (_, max) = host.body_bounds(target);
        let eta = check_dodge_eta(traced, max[0], speed);
        host.dodge(target, owner, eta, &trace);
    }

    /// `fireLead` core: traces with water/splash, pierce, damage/effect, bubble trail.
    fn fire_lead(
        &mut self,
        host: &mut dyn Q2BallisticsHost,
        owner: u32,
        start: [f64; 3],
        direction: [f64; 3],
        damage: f64,
        kick: f64,
        h_spread: f64,
        v_spread: f64,
        modu: i32,
        impact: &'static str,
    ) {
        let rerelease = host.edition_rerelease();
        let shot_mask = self.shot_mask_dyn(host, owner);
        let mut water_start: Option<[f64; 3]> =
            if (host.point_contents(start) & WATER_MASK as i32) != 0 {
                Some(start)
            } else {
                None
            };
        let mut mask: i32 = shot_mask
            | if water_start.is_none() {
                WATER_MASK as i32
            } else {
                0
            };
        let mut from = host.body_origin(owner);
        let mut end = start;
        let mut excluded: Vec<u32> = Vec::new();
        let mut initial = true;
        let mut trace;
        loop {
            let cur_mask = if initial && !rerelease {
                shot_mask
            } else {
                mask
            };
            trace = host.trace(from, end, Some(owner), cur_mask, &excluded);
            if trace.fraction == 1.0 && initial {
                initial = false;
                excluded.clear();
                from = start;
                end = spread_endpoint_from(host, start, direction, 1.0, h_spread, v_spread);
                continue;
            }
            if trace.fraction == 1.0 {
                break;
            }
            if ((trace_contents(&trace) & WATER_MASK as i32) != 0)
                && ((mask & WATER_MASK as i32) != 0)
            {
                water_start = Some(trace.end);
                let dist = ((start[0] - trace.end[0]).powi(2)
                    + (start[1] - trace.end[1]).powi(2)
                    + (start[2] - trace.end[2]).powi(2))
                .sqrt();
                if dist != 0.0 {
                    let c = trace_contents(&trace);
                    let brown_name = if rerelease {
                        trace.surface_name == "brwater"
                    } else {
                        trace.surface_name == "*brwater"
                    };
                    let color = water_color(c as i64, brown_name, true);
                    host.emit_effect("splash", trace.end, trace_normal(&trace), 8, color);
                    let dir_vec = [end[0] - start[0], end[1] - start[1], end[2] - start[2]];
                    end = spread_endpoint_from(host, trace.end, dir_vec, 2.0, h_spread, v_spread);
                }
                mask &= !(WATER_MASK as i32);
                if !rerelease {
                    from = trace.end;
                }
                continue;
            }
            let actor = trace.hit_actor;
            let sky_hit = trace.is_sky;
            let can_hurt = actor.map(|a| host.can_take_damage(a)).unwrap_or(false);
            if (rerelease || !sky_hit) && can_hurt {
                let target = actor.unwrap();
                let weapon = weapon_for_mod(modu);
                host.deal_damage(
                    target,
                    owner,
                    owner,
                    damage,
                    kick,
                    direction,
                    trace.end,
                    trace_normal(&trace),
                    modu,
                    16,
                    weapon,
                );
                if rerelease
                    && ((trace_contents(&trace) & 0x4000000) != 0
                        || (host.is_monster(target) && host.health(target) <= 0.0))
                    && !excluded.contains(&target)
                {
                    if excluded.len() >= PIERCE_CAP {
                        break;
                    }
                    excluded.push(target);
                    continue;
                }
            } else if !sky_hit {
                host.emit_effect(impact, trace.end, trace_normal(&trace), 0, 0);
                self.player_noise(host, owner, trace.end, "impact");
            }
            break;
        }
        if let Some(ws) = water_start {
            let delta = [
                trace.end[0] - ws[0],
                trace.end[1] - ws[1],
                trace.end[2] - ws[2],
            ];
            let len = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
            let pos = if len == 0.0 {
                trace.end
            } else {
                [
                    trace.end[0] - (delta[0] / len) * 2.0,
                    trace.end[1] - (delta[1] / len) * 2.0,
                    trace.end[2] - (delta[2] / len) * 2.0,
                ]
            };
            let water_end = if (host.point_contents(pos) & WATER_MASK as i32) != 0 {
                pos
            } else {
                host.trace(pos, ws, trace.hit_actor, WATER_MASK as i32, &[])
                    .end
            };
            host.emit_beam("bubble-trail", Some(owner), ws, water_end, 0.0);
        }
    }

    /// `fireBullet` -> `fireLead("gunshot")`.
    pub fn fire_bullet(
        &mut self,
        host: &mut dyn Q2BallisticsHost,
        owner: u32,
        start: [f64; 3],
        direction: [f64; 3],
        damage: f64,
        kick: f64,
        h_spread: f64,
        v_spread: f64,
        modu: i32,
    ) {
        self.fire_lead(
            host, owner, start, direction, damage, kick, h_spread, v_spread, modu, "gunshot",
        );
    }

    /// `fireShotgun`: N pellets of `fireLead("shotgun")`.
    pub fn fire_shotgun(
        &mut self,
        host: &mut dyn Q2BallisticsHost,
        owner: u32,
        start: [f64; 3],
        direction: [f64; 3],
        damage: f64,
        kick: f64,
        h_spread: f64,
        v_spread: f64,
        count: i32,
        modu: i32,
    ) {
        for _ in 0..count {
            self.fire_lead(
                host, owner, start, direction, damage, kick, h_spread, v_spread, modu, "shotgun",
            );
        }
    }

    /// `fireRail`: pierced railgun beam with water strip and beam emit.
    pub fn fire_rail(
        &mut self,
        host: &mut dyn Q2BallisticsHost,
        owner: u32,
        start: [f64; 3],
        direction: [f64; 3],
        damage: f64,
        kick: f64,
    ) {
        let end = [
            start[0] + direction[0] * TRACE_RANGE,
            start[1] + direction[1] * TRACE_RANGE,
            start[2] + direction[2] * TRACE_RANGE,
        ];
        let mut excluded: Vec<u32> = Vec::new();
        let mut from = start;
        let mut ignore: Option<u32> = Some(owner);
        let mut water = false;
        let mut mask: i32 = self.shot_mask_dyn(host, owner) | 8 | 16;
        let mut trace;
        loop {
            trace = host.trace(from, end, ignore, mask, &excluded);
            if trace.fraction == 1.0 {
                break;
            }
            if (trace_contents(&trace) & mask & (8 | 16)) != 0 {
                mask &= !(8 | 16);
                water = true;
            } else {
                let Some(actor) = trace.hit_actor else { break };
                if actor != owner && host.can_take_damage(actor) {
                    host.deal_damage(
                        actor,
                        owner,
                        owner,
                        damage,
                        kick,
                        direction,
                        trace.end,
                        trace_normal(&trace),
                        crate::q2_weapons::mod_value("railgun").unwrap_or(11),
                        0,
                        Some("q2:weapon_railgun"),
                    );
                }
                let target_view = host.weapon_target(actor);
                let pierce = rail_pierces(
                    host.is_monster(actor),
                    host.is_player(actor),
                    target_view
                        .as_ref()
                        .map(|view| view.solid == "box")
                        .unwrap_or(false),
                    host.edition_rerelease(),
                    target_view
                        .as_ref()
                        .map(|view| view.damageable_target)
                        .unwrap_or(false),
                    target_view
                        .as_ref()
                        .map(|view| view.solid == "none")
                        .unwrap_or(false),
                    target_view
                        .as_ref()
                        .map(|view| view.solid == "trigger")
                        .unwrap_or(false),
                    !host.is_live(actor),
                );
                if !pierce || excluded.contains(&actor) {
                    break;
                }
                if host.edition_rerelease() && excluded.len() >= PIERCE_CAP {
                    break;
                }
                excluded.push(actor);
                if !host.edition_rerelease() {
                    ignore = Some(actor);
                }
            }
            if !host.edition_rerelease() {
                from = trace.end;
            }
        }
        host.emit_beam("rail", Some(owner), start, trace.end, 0.0);
        if water && !host.edition_rerelease() {
            host.emit_beam("rail-water", Some(owner), start, trace.end, 0.0);
        }
        self.player_noise(host, owner, trace.end, "impact");
    }

    /// `fireHit`: monster melee/hit. Returns true when a hurt target was hit.
    pub fn fire_hit(
        &self,
        host: &mut dyn Q2BallisticsHost,
        self_actor: u32,
        enemy: Option<u32>,
        aim: [f64; 3],
        damage: f64,
        kick: f64,
    ) -> bool {
        let Some(enemy) = enemy else {
            panic!("Q2 fireHit requires an enemy");
        };
        if !host.has_body(enemy) {
            return false;
        }
        let target_body = host.body_origin(enemy);
        let body_origin = host.body_origin(self_actor);
        let (bmin, bmax) = host.body_bounds(enemy);
        let delta = [
            target_body[0] - body_origin[0],
            target_body[1] - body_origin[1],
            target_body[2] - body_origin[2],
        ];
        let mut range = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
        let mut side = aim[1];
        let rerelease = host.edition_rerelease();
        let min = [
            target_body[0] + bmin[0],
            target_body[1] + bmin[1],
            target_body[2] + bmin[2],
        ];
        let max = [
            target_body[0] + bmax[0],
            target_body[1] + bmax[1],
            target_body[2] + bmax[2],
        ];
        if rerelease {
            let (self_min, self_max) = host.body_bounds(self_actor);
            let self_min_abs = [
                body_origin[0] + self_min[0],
                body_origin[1] + self_min[1],
                body_origin[2] + self_min[2],
            ];
            let self_max_abs = [
                body_origin[0] + self_max[0],
                body_origin[1] + self_max[1],
                body_origin[2] + self_max[2],
            ];
            let dx = (min[0] - self_max_abs[0])
                .max(0.0)
                .max(self_min_abs[0] - max[0]);
            let dy = (min[1] - self_max_abs[1])
                .max(0.0)
                .max(self_min_abs[1] - max[1]);
            let dz = (min[2] - self_max_abs[2])
                .max(0.0)
                .max(self_min_abs[2] - max[2]);
            range = (dx * dx + dy * dy + dz * dz).sqrt();
        }
        if range > aim[0] {
            return false;
        }
        // TS tests the aim side against the attacker's own x-extent, then
        // clamps/trims against the target's extent.
        let (self_bounds_min, self_bounds_max) = host.body_bounds(self_actor);
        if side > self_bounds_min[0] && side < self_bounds_max[0] {
            if !rerelease {
                range -= bmax[0];
            }
        } else if side < 0.0 {
            side = bmin[0];
        } else {
            side = bmax[0];
        }
        let point = if rerelease {
            [
                min[0].max(max[0].min(body_origin[0])),
                min[1].max(max[1].min(body_origin[1])),
                min[2].max(max[2].min(body_origin[2])),
            ]
        } else {
            // TS: `add(body.origin, scale(delta, range))` with the raw
            // (unnormalized) origin delta.
            [
                body_origin[0] + delta[0] * range,
                body_origin[1] + delta[1] * range,
                body_origin[2] + delta[2] * range,
            ]
        };
        let mut target = enemy;
        let mask = self.shot_mask_dyn(host, self_actor);
        // leg 1
        let trace1 = host.trace(body_origin, point, Some(self_actor), mask, &[]);
        let mut traces = vec![trace1];
        if rerelease {
            let trace2 = host.trace(point, target_body, Some(self_actor), mask, &[]);
            traces.push(trace2);
        }
        for trace in &traces {
            if trace.fraction < 1.0 {
                let Some(hit) = trace.hit_actor else {
                    return false;
                };
                if !host.can_take_damage(hit) {
                    return false;
                }
                target = if host.is_monster(hit) || host.is_player(hit) {
                    enemy
                } else {
                    hit
                };
            }
        }
        let (fwd, right, up) = angle_vectors_native(host.body_angles(self_actor));
        let impact = [
            body_origin[0] + fwd[0] * range + right[0] * side + up[0] * aim[2],
            body_origin[1] + fwd[1] * range + right[1] * side + up[1] * aim[2],
            body_origin[2] + fwd[2] * range + right[2] * side + up[2] * aim[2],
        ];
        let dir_impact = [
            impact[0] - target_body[0],
            impact[1] - target_body[1],
            impact[2] - target_body[2],
        ];
        host.deal_damage(
            target,
            self_actor,
            self_actor,
            damage,
            (kick / 2.0).trunc(),
            dir_impact,
            impact,
            [0.0, 0.0, 0.0],
            crate::q2_weapons::mod_value("hit").unwrap_or(32),
            8,
            None,
        );
        if !host.is_monster(target) && !host.is_player(target) {
            return false;
        }
        // Push the enemy away from the impact around its current centroid.
        if let Some(center) = centroid(host, enemy) {
            let kicked = hit_kick(
                host.body_velocity(enemy),
                [
                    center[0] - impact[0],
                    center[1] - impact[1],
                    center[2] - impact[2],
                ],
                kick,
            );
            host.write_velocity(enemy, kicked, kicked[2] > 0.0);
        }
        true
    }

    fn projectile_for_actor(
        &mut self,
        host: &mut dyn Q2BallisticsHost,
        owner: u32,
        classname: &str,
        start: [f64; 3],
        direction: [f64; 3],
        speed: f64,
        model: &str,
        effects: i32,
        clip_mask: i32,
    ) -> u32 {
        let actor = host.create_projectile(
            classname, owner, start, direction, speed, model, effects, clip_mask,
        );
        self.projectiles.insert(
            actor,
            ProjectileState {
                owner: Some(owner),
                speed,
                ..ProjectileState::default()
            },
        );
        if host.edition_rerelease() {
            host.mark_dodgeable(actor);
        }
        let angles = vector_to_angles_native(direction);
        host.move_entity(
            actor,
            start,
            [
                direction[0] * speed,
                direction[1] * speed,
                direction[2] * speed,
            ],
            angles,
        );
        actor
    }

    fn loop_sound(
        &self,
        host: &mut dyn Q2BallisticsHost,
        projectile: u32,
        path: &str,
        start: bool,
    ) {
        let origin = host.body_origin(projectile);
        host.emit_sound(
            projectile,
            origin,
            path,
            if start { "start" } else { "stop" },
        );
    }

    /// `game.move(entity, changes)`: apply only the given body fields,
    /// preserving the rest through the host body reads.
    fn move_partial(
        &self,
        host: &mut dyn Q2BallisticsHost,
        actor: u32,
        origin: Option<[f64; 3]>,
        velocity: Option<[f64; 3]>,
        angles: Option<[f64; 3]>,
    ) {
        let origin = origin.unwrap_or_else(|| host.body_origin(actor));
        let velocity = velocity.unwrap_or_else(|| host.body_velocity(actor));
        let angles = angles.unwrap_or_else(|| host.body_angles(actor));
        host.move_entity(actor, origin, velocity, angles);
    }

    /// `launchBehavior`: player projectiles may be re-aimed by the host
    /// weapon-behavior port; a returned body replaces the spawn body.
    fn launch_behavior(
        &self,
        host: &mut dyn Q2BallisticsHost,
        projectile: u32,
        weapon: &str,
        role: &str,
    ) -> Option<BallisticsTrajectoryUpdate> {
        let owner = self
            .projectiles
            .get(&projectile)
            .and_then(|state| state.owner)?;
        if !host.is_player(owner) {
            return None;
        }
        let origin = host.body_origin(projectile);
        let velocity = host.body_velocity(projectile);
        let angles = host.body_angles(projectile);
        let update =
            host.launch_behavior(projectile, owner, weapon, role, origin, velocity, angles)?;
        host.move_entity(projectile, update.origin, update.velocity, update.angles);
        Some(update)
    }

    /// `bfgTarget`: monsters/players always; exploboxes always; plain
    /// damageable targets only in the rerelease.
    fn bfg_target(&self, host: &dyn Q2BallisticsHost, actor: u32) -> bool {
        if host.is_monster(actor) || host.is_player(actor) {
            return true;
        }
        let Some(view) = host.weapon_target(actor) else {
            return false;
        };
        view.bfg_explobox || (host.edition_rerelease() && view.damageable_target)
    }

    /// `bfgAmbient`: a random short lightning arc off the blast (rerelease).
    fn bfg_ambient(&self, host: &mut dyn Q2BallisticsHost, actor: u32) {
        let theta = host.random() * 2.0 * std::f64::consts::PI;
        let phi = (host.random() * 2.0 - 1.0).acos();
        let direction = [phi.sin() * theta.cos(), phi.sin() * theta.sin(), phi.cos()];
        let start = host.body_origin(actor);
        let end = [
            start[0] + direction[0] * BFG_AMBIENT_RANGE,
            start[1] + direction[1] * BFG_AMBIENT_RANGE,
            start[2] + direction[2] * BFG_AMBIENT_RANGE,
        ];
        let trace = host.trace(start, end, Some(actor), 1 | 16 | 8, &[]);
        if trace.fraction < 1.0 {
            host.emit_beam(
                "bfg-lightning",
                Some(actor),
                start,
                trace.end,
                BFG_LIGHTNING_DURATION,
            );
        }
    }

    /// `fireBlaster` live execution.
    pub fn fire_blaster(
        &mut self,
        host: &mut dyn Q2BallisticsHost,
        owner: u32,
        start: [f64; 3],
        direction: [f64; 3],
        damage: f64,
        speed: f64,
        effects: i32,
        hyper: bool,
        means: i32,
    ) -> u32 {
        let dir = if !host.edition_rerelease() {
            normalize3(direction)
        } else {
            direction
        };
        let clip = self.shot_mask_dyn(host, owner);
        let bolt = self.projectile_for_actor(
            host,
            owner,
            "bolt",
            start,
            dir,
            speed,
            BLASTER_MODEL,
            effects,
            clip,
        );
        if let Some(state) = self.projectiles.get_mut(&bolt) {
            state.damage = damage;
        }
        self.blaster_causes.insert(bolt, means);
        host.schedule(bolt, BLASTER_LIFETIME, "free");
        host.solid(bolt, "box");
        host.motion(bolt, "fly-missile");
        let trajectory = self.launch_behavior(
            host,
            bolt,
            if hyper {
                "q2:weapon_hyperblaster"
            } else {
                "q2:weapon_blaster"
            },
            "bolt",
        );
        let launch_origin = host.body_origin(bolt);
        let launch_direction = trajectory
            .map(|update| normalize3(update.velocity))
            .unwrap_or(dir);
        host.show(bolt);
        self.loop_sound(host, bolt, BLASTER_LOOP, true);
        self.check_dodge(host, owner, start, dir, speed);
        let owner_origin = host.body_origin(owner);
        let trace = host.trace(owner_origin, launch_origin, Some(bolt), clip, &[]);
        let rerelease = host.edition_rerelease();
        if trace.fraction < 1.0 {
            let push = bolt_pushback(
                !rerelease,
                launch_origin,
                launch_direction,
                trace.end,
                trace_normal(&trace),
            );
            self.move_partial(host, bolt, Some(push), None, None);
            let plane = if !rerelease {
                [0.0, 0.0, 0.0]
            } else {
                trace_normal(&trace)
            };
            let hit_actor = trace.hit_actor;
            let sky = rerelease && trace.is_sky;
            self.blaster_impact(host, bolt, hit_actor, plane, sky);
        }
        bolt
    }

    /// `fireGrenade` live execution.
    pub fn fire_grenade(
        &mut self,
        host: &mut dyn Q2BallisticsHost,
        owner: u32,
        start: [f64; 3],
        direction: [f64; 3],
        damage: f64,
        speed: f64,
        timer: f64,
        radius: i32,
        hand: bool,
        held: bool,
        monster: bool,
        adjustment: Option<Q2GrenadeAdjustment>,
    ) -> u32 {
        let owner_gravity = adjustment
            .map(|a| a.gravity)
            .unwrap_or_else(|| host.gravity(owner));
        let clip = self.shot_mask_dyn(host, owner);
        self.launch_grenade(
            host,
            owner,
            start,
            direction,
            damage,
            speed,
            timer,
            radius,
            hand,
            held,
            monster,
            owner_gravity,
            clip,
            adjustment,
        )
    }

    /// `fireHandGrenade` over `Q2HandGrenadeLaunch`.
    pub fn fire_hand_grenade(
        &mut self,
        host: &mut dyn Q2BallisticsHost,
        owner: u32,
        spec: &Q2HandGrenadeLaunch,
    ) -> u32 {
        let clip = q2_actor_shot_mask(host.edition_rerelease(), spec.players_collide) as i32;
        self.launch_grenade(
            host,
            owner,
            spec.start,
            spec.direction,
            spec.damage,
            spec.speed,
            spec.timer,
            spec.radius,
            true,
            spec.held,
            false,
            spec.gravity,
            clip,
            None,
        )
    }

    fn launch_grenade(
        &mut self,
        host: &mut dyn Q2BallisticsHost,
        owner: u32,
        start: [f64; 3],
        direction: [f64; 3],
        damage: f64,
        speed: f64,
        timer: f64,
        radius: i32,
        hand: bool,
        held: bool,
        monster: bool,
        owner_gravity: f64,
        clip_mask: i32,
        adjustment: Option<Q2GrenadeAdjustment>,
    ) -> u32 {
        let rerelease = host.edition_rerelease();
        let model = grenade_model(rerelease, hand, monster);
        let classname = grenade_classname(rerelease, hand);
        let effects = grenade_effects(rerelease, monster, hand) as i32;
        let grenade = self.projectile_for_actor(
            host, owner, classname, start, direction, speed, model, effects, clip_mask,
        );
        if let Some(state) = self.projectiles.get_mut(&grenade) {
            state.damage = damage;
            state.damage_radius = radius as f64;
            state.spawnflags = grenade_spawnflags(hand, held);
        }
        // velocity bias
        let angles = vector_to_angles_native(direction);
        let (_fwd, right, up) = angle_vectors_native(angles);
        let gravity_scale = grenade_gravity(rerelease, owner_gravity);
        let up_bias = adjustment
            .map(|a| a.up)
            .unwrap_or_else(|| 200.0 + (host.random() * 2.0 - 1.0) * 10.0)
            * gravity_scale;
        let right_bias = adjustment
            .map(|a| a.right)
            .unwrap_or((host.random() * 2.0 - 1.0) * 10.0);
        let vel = [
            direction[0] * speed + up[0] * up_bias + right[0] * right_bias,
            direction[1] * speed + up[1] * up_bias + right[1] * right_bias,
            direction[2] * speed + up[2] * up_bias + right[2] * right_bias,
        ];
        self.move_partial(host, grenade, None, Some(vel), None);
        let angular = if rerelease {
            if hand || monster {
                [
                    (host.random() * 2.0 - 1.0) * 360.0,
                    (host.random() * 2.0 - 1.0) * 360.0,
                    (host.random() * 2.0 - 1.0) * 360.0,
                ]
            } else {
                [0.0, 0.0, 0.0]
            }
        } else {
            [300.0, 300.0, 300.0]
        };
        host.set_angular_velocity(grenade, angular);
        if rerelease && !hand && !monster {
            if let Some(state) = self.projectiles.get_mut(&grenade) {
                state.timestamp = host.now() + timer;
            }
            host.set_render_flag(grenade, 1);
            let velocity_angles = vector_to_angles_native(host.body_velocity(grenade));
            self.move_partial(host, grenade, None, None, Some(velocity_angles));
            host.schedule(grenade, host.frame_seconds(), "grenade_update");
        } else {
            host.schedule(grenade, timer.max(0.0), "grenade_explode");
        }
        if hand {
            self.loop_sound(host, grenade, HAND_LOOP, true);
            if timer <= 0.0 {
                self.grenade_explode(host, grenade, owner);
                return grenade;
            }
            let origin = host.body_origin(owner);
            host.emit_sound(owner, origin, HAND_THROW_SOUND, "once");
        }
        host.solid(grenade, "box");
        host.motion(grenade, "bounce");
        let _ = self.launch_behavior(
            host,
            grenade,
            if hand {
                "q2:ammo_grenades"
            } else {
                "q2:weapon_grenadelauncher"
            },
            "grenade",
        );
        host.show(grenade);
        grenade
    }

    /// `fireRocket` live execution.
    pub fn fire_rocket(
        &mut self,
        host: &mut dyn Q2BallisticsHost,
        owner: u32,
        start: [f64; 3],
        direction: [f64; 3],
        damage: f64,
        speed: f64,
        radius: i32,
        radius_damage: f64,
    ) -> u32 {
        let clip = self.shot_mask_dyn(host, owner);
        let rocket = self.projectile_for_actor(
            host,
            owner,
            "rocket",
            start,
            direction,
            speed,
            ROCKET_MODEL,
            ROCKET_EFFECTS,
            clip,
        );
        if let Some(state) = self.projectiles.get_mut(&rocket) {
            state.damage = damage;
            state.damage_radius = radius as f64;
            state.radius_damage = radius_damage;
        }
        host.schedule(rocket, ROCKET_LIFETIME / speed, "free");
        host.solid(rocket, "box");
        host.motion(rocket, "fly-missile");
        let _ = self.launch_behavior(host, rocket, "q2:weapon_rocketlauncher", "rocket");
        host.show(rocket);
        self.loop_sound(host, rocket, ROCKET_LOOP, true);
        self.check_dodge(host, owner, start, direction, speed);
        rocket
    }

    /// `fireBfg` live execution.
    pub fn fire_bfg(
        &mut self,
        host: &mut dyn Q2BallisticsHost,
        owner: u32,
        start: [f64; 3],
        direction: [f64; 3],
        damage: f64,
        speed: f64,
        radius: i32,
    ) -> u32 {
        let clip = self.shot_mask_dyn(host, owner);
        let bfg = self.projectile_for_actor(
            host,
            owner,
            "bfg blast",
            start,
            direction,
            speed,
            BFG_MODEL,
            BFG_EFFECTS,
            clip,
        );
        host.set_dodgeable(bfg, false);
        if let Some(state) = self.projectiles.get_mut(&bfg) {
            state.damage = damage;
            state.damage_radius = radius as f64;
        }
        self.check_dodge(host, owner, start, direction, speed);
        host.schedule(bfg, host.frame_seconds(), "bfg_think");
        host.solid(bfg, "box");
        host.motion(bfg, "fly-missile");
        let _ = self.launch_behavior(host, bfg, "q2:weapon_bfg", "energy");
        host.show(bfg);
        self.loop_sound(host, bfg, BFG_LOOP, true);
        bfg
    }

    /// `debris`: one timed gib piece burst from a rocket wall hit.
    fn debris(&self, host: &mut dyn Q2BallisticsHost, source: u32) {
        let piece = host.create("debris");
        host.set_model(piece, DEBRIS_MODEL);
        let origin = host.body_origin(source);
        let source_velocity = host.body_velocity(source);
        let rx = host.random() * 2.0 - 1.0;
        let ry = host.random() * 2.0 - 1.0;
        let rz = host.random() * 2.0 - 1.0;
        let velocity = debris_kick(source_velocity, rx, ry, rz);
        host.move_entity(piece, origin, velocity, [0.0, 0.0, 0.0]);
        let angular = [
            host.random() * 600.0,
            host.random() * 600.0,
            host.random() * 600.0,
        ];
        host.set_angular_velocity(piece, angular);
        host.make_damageable(piece);
        host.motion(piece, "bounce");
        host.solid(piece, "none");
        host.show(piece);
        let lifetime = debris_lifetime(host.random());
        host.schedule(piece, lifetime, "free");
    }

    /// `Grenade_Explode` think. The `owner` argument is a fallback for
    /// host-spawned grenades; state from `fire_grenade` wins when present.
    pub fn grenade_explode(
        &mut self,
        host: &mut dyn Q2BallisticsHost,
        projectile: u32,
        owner: u32,
    ) {
        let state = self
            .projectiles
            .get(&projectile)
            .cloned()
            .unwrap_or_default();
        let hand = grenade_hand(state.spawnflags);
        let held = grenade_held(state.spawnflags);
        let attacker = state.owner.or(Some(owner));
        self.impact_noise_for(host, projectile);
        let origin = host.body_origin(projectile);
        let velocity = host.body_velocity(projectile);
        let weapon = if hand {
            "q2:ammo_grenades"
        } else {
            "q2:weapon_grenadelauncher"
        };
        if let Some(direct) = state.enemy {
            if let Some(center) = centroid(host, direct) {
                let target_origin = host.body_origin(direct);
                let distance = ((origin[0] - center[0]).powi(2)
                    + (origin[1] - center[1]).powi(2)
                    + (origin[2] - center[2]).powi(2))
                .sqrt();
                let points = grenade_direct_points(state.damage, distance) as f64;
                let direction = [
                    target_origin[0] - origin[0],
                    target_origin[1] - origin[1],
                    target_origin[2] - origin[2],
                ];
                let direct_mod = if hand {
                    crate::q2_weapons::mod_value("handGrenade").unwrap_or(15)
                } else {
                    crate::q2_weapons::mod_value("grenade").unwrap_or(6)
                };
                host.deal_damage(
                    direct,
                    attacker.unwrap_or(projectile),
                    projectile,
                    points,
                    points,
                    direction,
                    origin,
                    [0.0, 0.0, 0.0],
                    direct_mod,
                    1,
                    Some(weapon),
                );
            }
        }
        host.deal_radius_damage(
            projectile,
            attacker,
            state.damage,
            state.enemy,
            state.damage_radius,
            grenade_explode_mod(hand, held),
            0,
            Some(weapon),
        );
        let wet = (host.point_contents(origin) & WATER_MASK as i32) != 0;
        let base = if host.has_ground(projectile) {
            "grenade"
        } else {
            "rocket"
        };
        let effect_name = format!("{base}-explosion{}", if wet { "-water" } else { "" });
        let effect_origin = [
            origin[0] + velocity[0] * -0.02,
            origin[1] + velocity[1] * -0.02,
            origin[2] + velocity[2] * -0.02,
        ];
        host.emit_effect(&effect_name, effect_origin, [0.0, 0.0, 0.0], 0, 0);
        host.remove(projectile);
        self.projectiles.remove(&projectile);
    }

    /// `blasterImpact` / `blaster_touch`.
    pub fn blaster_impact(
        &mut self,
        host: &mut dyn Q2BallisticsHost,
        projectile: u32,
        other: Option<u32>,
        plane: [f64; 3],
        sky_hit: bool,
    ) {
        let Some(means) = self.blaster_causes.get(&projectile).copied() else {
            panic!("Q2 blaster projectile lost its source cause");
        };
        let state = self
            .projectiles
            .get(&projectile)
            .cloned()
            .unwrap_or_default();
        if other.is_some() && other == state.owner {
            return;
        }
        if sky_hit {
            host.remove(projectile);
            self.blaster_causes.remove(&projectile);
            self.projectiles.remove(&projectile);
            return;
        }
        self.impact_noise_for(host, projectile);
        let hurt = other.filter(|other_id| host.can_take_damage(*other_id));
        if let Some(other_id) = hurt {
            let velocity = host.body_velocity(projectile);
            let origin = host.body_origin(projectile);
            let weapon = if means == crate::q2_weapons::mod_value("hyperblaster").unwrap_or(10) {
                Some("q2:weapon_hyperblaster")
            } else if means == crate::q2_weapons::mod_value("blaster").unwrap_or(1) {
                Some("q2:weapon_blaster")
            } else {
                None
            };
            host.deal_damage(
                other_id,
                state.owner.unwrap_or(projectile),
                projectile,
                state.damage,
                1.0,
                velocity,
                origin,
                plane,
                means,
                4,
                weapon,
            );
        } else {
            host.emit_effect("blaster", host.body_origin(projectile), plane, 0, 0);
        }
        host.remove(projectile);
        self.blaster_causes.remove(&projectile);
        self.projectiles.remove(&projectile);
    }

    pub fn blaster_touch(
        &mut self,
        host: &mut dyn Q2BallisticsHost,
        contact: &Q2ProjectileContact,
    ) {
        self.blaster_impact(
            host,
            contact.self_actor,
            Some(contact.other),
            contact.plane_normal.unwrap_or([0.0, 0.0, 0.0]),
            contact_sky(contact),
        );
    }

    /// `Grenade_Touch`: owner passes through, sky deletes, hard surfaces
    /// bounce (hand grenades pick a bounce sound at random), hurt targets
    /// become the direct-hit enemy and detonate the grenade.
    pub fn grenade_touch(
        &mut self,
        host: &mut dyn Q2BallisticsHost,
        contact: &Q2ProjectileContact,
    ) {
        let state = self
            .projectiles
            .get(&contact.self_actor)
            .cloned()
            .unwrap_or_default();
        if Some(contact.other) == state.owner {
            return;
        }
        if contact_sky(contact) {
            host.remove(contact.self_actor);
            self.projectiles.remove(&contact.self_actor);
            return;
        }
        if !host.can_take_damage(contact.other) {
            let hand = grenade_hand(state.spawnflags);
            if hand {
                let path = if host.random() > 0.5 {
                    "weapons/hgrenb1a.wav"
                } else {
                    "weapons/hgrenb2a.wav"
                };
                host.sound(contact.self_actor, path);
            } else {
                host.sound(contact.self_actor, "weapons/grenlb1b.wav");
            }
            return;
        }
        if let Some(entry) = self.projectiles.get_mut(&contact.self_actor) {
            entry.enemy = Some(contact.other);
        }
        self.grenade_explode(
            host,
            contact.self_actor,
            state.owner.unwrap_or(contact.self_actor),
        );
    }

    /// `rocket_touch`: direct damage, single-player wall debris, splash.
    pub fn rocket_touch(&mut self, host: &mut dyn Q2BallisticsHost, contact: &Q2ProjectileContact) {
        let state = self
            .projectiles
            .get(&contact.self_actor)
            .cloned()
            .unwrap_or_default();
        if Some(contact.other) == state.owner {
            return;
        }
        if contact_sky(contact) {
            host.remove(contact.self_actor);
            self.projectiles.remove(&contact.self_actor);
            return;
        }
        self.impact_noise_for(host, contact.self_actor);
        let origin = host.body_origin(contact.self_actor);
        let velocity = host.body_velocity(contact.self_actor);
        let plane = contact.plane_normal.unwrap_or([0.0, 0.0, 0.0]);
        if host.can_take_damage(contact.other) {
            host.deal_damage(
                contact.other,
                state.owner.unwrap_or(contact.self_actor),
                contact.self_actor,
                state.damage,
                0.0,
                velocity,
                origin,
                plane,
                crate::q2_weapons::mod_value("rocket").unwrap_or(8),
                0,
                Some("q2:weapon_rocketlauncher"),
            );
        } else if host.singleplayer()
            && contact.surface_name.is_some()
            && (contact.surface_native_flags & (8 | 16 | 32 | 64)) == 0
        {
            let count = (host.random() * 5.0).floor() as i32;
            for _ in 0..count {
                self.debris(host, contact.self_actor);
            }
        }
        host.deal_radius_damage(
            contact.self_actor,
            state.owner,
            state.radius_damage,
            Some(contact.other),
            state.damage_radius,
            crate::q2_weapons::mod_value("rocketSplash").unwrap_or(9),
            0,
            Some("q2:weapon_rocketlauncher"),
        );
        let wet = (host.point_contents(origin) & WATER_MASK as i32) != 0;
        let effect_origin = if !host.edition_rerelease() {
            [
                origin[0] + velocity[0] * -0.02,
                origin[1] + velocity[1] * -0.02,
                origin[2] + velocity[2] * -0.02,
            ]
        } else {
            [
                origin[0] + plane[0],
                origin[1] + plane[1],
                origin[2] + plane[2],
            ]
        };
        host.emit_effect(
            if wet {
                "rocket-explosion-water"
            } else {
                "rocket-explosion"
            },
            effect_origin,
            [0.0, 0.0, 0.0],
            0,
            0,
        );
        host.remove(contact.self_actor);
        self.projectiles.remove(&contact.self_actor);
    }

    /// `bfg_touch`: blast damage, then the projectile parks as the
    /// stationary big-explosion that `bfg_explode` pulses.
    pub fn bfg_touch(&mut self, host: &mut dyn Q2BallisticsHost, contact: &Q2ProjectileContact) {
        let state = self
            .projectiles
            .entry(contact.self_actor)
            .or_default()
            .clone();
        if !state.touch_enabled {
            return;
        }
        if Some(contact.other) == state.owner {
            return;
        }
        if contact_sky(contact) {
            host.remove(contact.self_actor);
            self.projectiles.remove(&contact.self_actor);
            return;
        }
        self.impact_noise_for(host, contact.self_actor);
        let origin = host.body_origin(contact.self_actor);
        let velocity = host.body_velocity(contact.self_actor);
        let energy = if host.edition_rerelease() { 4 } else { 0 };
        if host.can_take_damage(contact.other) {
            host.deal_damage(
                contact.other,
                state.owner.unwrap_or(contact.self_actor),
                contact.self_actor,
                BFG_TOUCH_DAMAGE,
                0.0,
                velocity,
                origin,
                contact.plane_normal.unwrap_or([0.0, 0.0, 0.0]),
                crate::q2_weapons::mod_value("bfgBlast").unwrap_or(13),
                energy,
                Some("q2:weapon_bfg"),
            );
        }
        host.deal_radius_damage(
            contact.self_actor,
            state.owner,
            BFG_TOUCH_DAMAGE,
            Some(contact.other),
            BFG_TOUCH_RADIUS,
            crate::q2_weapons::mod_value("bfgBlast").unwrap_or(13),
            energy,
            Some("q2:weapon_bfg"),
        );
        host.sound(contact.self_actor, BFG_SOUND);
        self.loop_sound(host, contact.self_actor, BFG_LOOP, false);
        if let Some(entry) = self.projectiles.get_mut(&contact.self_actor) {
            entry.touch_enabled = false;
            entry.enemy = Some(contact.other);
            entry.frame = 0;
        }
        host.clear_touch(contact.self_actor);
        host.set_model(contact.self_actor, BFG_BLAST_MODEL);
        host.clear_effects(contact.self_actor, 8192);
        let frame_seconds = host.frame_seconds();
        let parked = [
            origin[0] + velocity[0] * -frame_seconds,
            origin[1] + velocity[1] * -frame_seconds,
            origin[2] + velocity[2] * -frame_seconds,
        ];
        self.move_partial(
            host,
            contact.self_actor,
            Some(parked),
            Some([0.0, 0.0, 0.0]),
            None,
        );
        host.solid(contact.self_actor, "none");
        host.motion(contact.self_actor, "stationary");
        host.show(contact.self_actor);
        host.emit_effect(
            "bfg-bigexplosion",
            host.body_origin(contact.self_actor),
            [0.0, 0.0, 0.0],
            0,
            0,
        );
        host.schedule(contact.self_actor, BFG_TICK, "bfg_explode");
    }

    /// `grenade_think` (`grenadeUpdate`): rerelease launcher grenades fly
    /// nose-first with roll until the fuse timestamp, then explode.
    pub fn grenade_update(&mut self, host: &mut dyn Q2BallisticsHost, actor: u32) {
        let state = self.projectiles.get(&actor).cloned().unwrap_or_default();
        if host.now() >= state.timestamp {
            self.grenade_explode(host, actor, state.owner.unwrap_or(actor));
            return;
        }
        let velocity = host.body_velocity(actor);
        let velocity_squared =
            velocity[0] * velocity[0] + velocity[1] * velocity[1] + velocity[2] * velocity[2];
        if velocity_squared != 0.0 {
            let fraction = (velocity_squared / (state.speed * state.speed)).min(1.0);
            let target = vector_to_angles_native(velocity);
            let angles = host.body_angles(actor);
            let next = [
                lerp_angle_delta(angles[0], target[0], fraction),
                target[1],
                angles[2] + host.frame_seconds() * 360.0 * fraction,
            ];
            self.move_partial(host, actor, None, None, Some(next));
        }
        host.schedule(actor, host.frame_seconds(), "grenade_update");
    }

    /// `bfg_think`: proximity laser scan, one piercing beam per acquired
    /// target within 256 units, every 0.1 s.
    pub fn bfg_think(&mut self, host: &mut dyn Q2BallisticsHost, actor: u32) {
        let state = self.projectiles.get(&actor).cloned().unwrap_or_default();
        let rerelease = host.edition_rerelease();
        if rerelease {
            self.bfg_ambient(host, actor);
        }
        let origin = host.body_origin(actor);
        for target in host.nearby(origin, BFG_NEARBY) {
            if target == actor
                || Some(target) == state.owner
                || !host.can_take_damage(target)
                || !self.bfg_target(host, target)
            {
                continue;
            }
            if !host.can_target(state.owner, target) {
                continue;
            }
            let Some(center) = centroid(host, target) else {
                continue;
            };
            if rerelease && host.trace(origin, center, None, 3, &[]).fraction < 1.0 {
                continue;
            }
            let direction = normalize3([
                center[0] - origin[0],
                center[1] - origin[1],
                center[2] - origin[2],
            ]);
            let end = [
                origin[0] + direction[0] * BFG_SCAN_RANGE,
                origin[1] + direction[1] * BFG_SCAN_RANGE,
                origin[2] + direction[2] * BFG_SCAN_RANGE,
            ];
            let mut excluded: Vec<u32> = Vec::new();
            let mut from = origin;
            let mut ignore: Option<u32> = Some(actor);
            let mask = bfg_laser_mask(rerelease) as i32;
            let mut trace: BallisticsTraceResult;
            loop {
                trace = host.trace(from, end, ignore, mask, &excluded);
                if trace.fraction == 1.0 {
                    break;
                }
                let hit = trace.hit_actor;
                if let Some(hit_id) = hit {
                    if Some(hit_id) != state.owner && host.can_take_damage(hit_id) {
                        let laser_immune = host
                            .weapon_target(hit_id)
                            .map(|view| view.laser_immune)
                            .unwrap_or(false);
                        if !laser_immune {
                            host.deal_damage(
                                hit_id,
                                state.owner.unwrap_or(actor),
                                actor,
                                bfg_laser_damage(host.deathmatch()) as f64,
                                1.0,
                                direction,
                                trace.end,
                                [0.0, 0.0, 0.0],
                                crate::q2_weapons::mod_value("bfgLaser").unwrap_or(12),
                                4,
                                Some("q2:weapon_bfg"),
                            );
                        }
                    }
                }
                let pierces = match hit {
                    Some(hit_id) => {
                        host.is_monster(hit_id)
                            || host.is_player(hit_id)
                            || (rerelease
                                && host
                                    .weapon_target(hit_id)
                                    .map(|view| view.damageable_target)
                                    .unwrap_or(false))
                    }
                    None => false,
                };
                if !pierces {
                    host.emit_effect(
                        "laser-sparks",
                        trace.end,
                        trace_normal(&trace),
                        4,
                        host.projectile_skin(actor),
                    );
                    break;
                }
                let hit_id = hit.unwrap();
                if excluded.contains(&hit_id) || bfg_pierce_capped(excluded.len(), rerelease) {
                    break;
                }
                excluded.push(hit_id);
                if !rerelease {
                    from = trace.end;
                    ignore = Some(hit_id);
                }
            }
            host.emit_beam(
                "bfg-laser",
                Some(actor),
                origin,
                if rerelease { center } else { trace.end },
                0.0,
            );
        }
        host.schedule(actor, BFG_TICK, "bfg_think");
    }

    /// `bfg_explode`: frame-0 falloff zap over the blast radius, then four
    /// inert pulses before the free.
    pub fn bfg_explode(&mut self, host: &mut dyn Q2BallisticsHost, actor: u32) {
        let state = self.projectiles.entry(actor).or_default().clone();
        let rerelease = host.edition_rerelease();
        if rerelease {
            self.bfg_ambient(host, actor);
        }
        if state.frame == 0 {
            let origin = host.body_origin(actor);
            let velocity = host.body_velocity(actor);
            for target in host.nearby(origin, state.damage_radius) {
                if Some(target) == state.owner
                    || !host.can_take_damage(target)
                    || !host.can_damage(target, actor)
                {
                    continue;
                }
                if let Some(owner) = state.owner {
                    if host.has_body(owner) && !host.can_damage(target, owner) {
                        continue;
                    }
                }
                if rerelease
                    && (!self.bfg_target(host, target) || !host.can_target(state.owner, target))
                {
                    continue;
                }
                let Some(center) = centroid(host, target) else {
                    continue;
                };
                let target_origin = host.body_origin(target);
                let distance = ((origin[0] - center[0]).powi(2)
                    + (origin[1] - center[1]).powi(2)
                    + (origin[2] - center[2]).powi(2))
                .sqrt();
                let points = bfg_points(state.damage, distance, state.damage_radius) as f64;
                if !rerelease {
                    host.emit_effect("bfg-explosion", target_origin, [0.0, 0.0, 0.0], 0, 0);
                }
                host.deal_damage(
                    target,
                    state.owner.unwrap_or(actor),
                    actor,
                    points,
                    0.0,
                    velocity,
                    if rerelease { center } else { target_origin },
                    [0.0, 0.0, 0.0],
                    crate::q2_weapons::mod_value("bfgEffect").unwrap_or(14),
                    4,
                    Some("q2:weapon_bfg"),
                );
                if rerelease {
                    host.emit_beam("bfg-zap", Some(actor), origin, center, 0.0);
                }
            }
        }
        let next_frame = state.frame + 1;
        if let Some(entry) = self.projectiles.get_mut(&actor) {
            entry.frame = next_frame;
        }
        host.show(actor);
        if next_frame == 5 {
            host.schedule(actor, BFG_TICK, "free");
            self.projectiles.remove(&actor);
        } else {
            host.schedule(actor, BFG_TICK, "bfg_explode");
        }
    }
}

// ---------------------------------------------------------------------------
// Q2Ballistics fire/silencer/checkDodge orchestration
// (`foundation/weapons/ballistics.ts`).
// ---------------------------------------------------------------------------

/// `playerNoise` outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum PlayerNoiseOutcome {
    SilencedDebited,
    Suppressed,
    DisguisedViolationUntil,
    Emit,
}

/// `playerNoiseForActor` orchestration: live/player gates, silencer debit
/// (rerelease reveals 0.4 s, loud 2 s), deathmatch/notarget suppression,
/// FL_DISGUISED (only weapon shots alert 0.5 s), and monster-target notarget.
pub fn player_noise_plan(
    live: bool,
    is_player: bool,
    kind: &str,
    silencer_charges: i32,
    deathmatch: bool,
    notarget: bool,
    disguised: bool,
    monster_notarget: bool,
    rerelease: bool,
    now: f64,
) -> PlayerNoiseOutcome {
    if !live || !is_player {
        return PlayerNoiseOutcome::Suppressed;
    }
    if kind == "weapon" && silencer_charges > 0 {
        return PlayerNoiseOutcome::SilencedDebited;
    }
    if deathmatch || notarget {
        return PlayerNoiseOutcome::Suppressed;
    }
    if disguised {
        if kind != "weapon" {
            return PlayerNoiseOutcome::Suppressed;
        }
        let _ = (rerelease, now);
        return PlayerNoiseOutcome::DisguisedViolationUntil;
    }
    if monster_notarget {
        return PlayerNoiseOutcome::Suppressed;
    }
    PlayerNoiseOutcome::Emit
}

/// Silencer reveal for the debited shot.
pub fn player_noise_reveal(kind: &str, silencer_charges: i32, rerelease: bool) -> f64 {
    if kind == "weapon" && silencer_charges > 0 {
        let _ = rerelease;
        SILENCER_REVEAL_QUIET
    } else {
        SILENCER_REVEAL_LOUD
    }
}

/// `checkDodge` ETA to the target: traversed length minus the target half-width.
pub fn check_dodge_eta(traversed: f64, half_width: f64, speed: f64) -> f64 {
    if speed == 0.0 {
        return f64::INFINITY;
    }
    (traversed - half_width) / speed
}

/// `fireLead` initial trace mask: classic opens on the shot mask, rerelease
/// opens on the water-inclusive mask (water strips it on the first wet hit).
pub fn fire_lead_initial_mask(rerelease: bool, shot_mask: i64, wet_start: bool) -> i64 {
    if rerelease {
        lead_mask(shot_mask, wet_start)
    } else {
        shot_mask
    }
}

/// `fireRail` water strip decision.
pub fn fire_rail_strips_water(contents: i64, mask: i64) -> bool {
    (contents & mask & (8 | 16)) != 0
}

/// `fireRail` rerelease pierce table cap.
pub fn fire_rail_pierce_capped(excluded: usize, rerelease: bool) -> bool {
    rerelease && excluded >= PIERCE_CAP
}

/// `fireBlaster` pushback: classic pulls the origin back along the bolt,
/// rerelease nudges past the surface along the normal.
pub fn bolt_pushback(
    classic: bool,
    origin: [f64; 3],
    direction: [f64; 3],
    trace_end: [f64; 3],
    normal: [f64; 3],
) -> [f64; 3] {
    if classic {
        [
            origin[0] - direction[0] * 10.0,
            origin[1] - direction[1] * 10.0,
            origin[2] - direction[2] * 10.0,
        ]
    } else {
        [
            trace_end[0] + normal[0],
            trace_end[1] + normal[1],
            trace_end[2] + normal[2],
        ]
    }
}

/// Projectile dodgeable flag: rerelease marks every player projectile.
pub fn projectile_dodgeable(rerelease: bool) -> bool {
    rerelease
}

/// `fireGrenade` schedule: rerelease launcher grenades think until the fuse,
/// everything else explodes on the fuse directly.
pub fn grenade_schedule(rerelease: bool, hand: bool, monster: bool) -> &'static str {
    if rerelease && !hand && !monster {
        "think"
    } else {
        "explode"
    }
}

/// `grenadeExplode` direct + radius damage gate.
pub fn grenade_explode_mod(hand: bool, held: bool) -> i32 {
    if held {
        24
    } else if hand {
        16
    } else {
        7
    }
}

/// `bfg` per-think damage scan order: proximity radius then laser pierce.
pub fn bfg_scan_radius() -> f64 {
    BFG_NEARBY
}

/// `bfg` laser pierce cap (rerelease excluded table).
pub fn bfg_pierce_capped(excluded: usize, rerelease: bool) -> bool {
    rerelease && excluded >= PIERCE_CAP
}

/// `debris` kick velocity: source velocity plus a random up/out burst.
pub fn debris_kick(velocity: [f64; 3], rx: f64, ry: f64, rz: f64) -> [f64; 3] {
    [
        velocity[0] + 100.0 * rx * 2.0,
        velocity[1] + 100.0 * ry * 2.0,
        velocity[2] + (100.0 + 100.0 * rz) * 2.0,
    ]
}

/// `impactNoise` owner leg: ownerless projectiles are silent.
pub fn impact_noise_audible(owner: Option<u32>) -> bool {
    owner.is_some()
}

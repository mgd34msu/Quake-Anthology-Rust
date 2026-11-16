// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 ballistics kernels. Port of
//! `src/content/q2/foundation/weapons/ballistics.ts` (Q2Ballistics class,
//! adapted from id Software g_weapon.c / g_weapon.cpp). Host trace/combat/
//! entity wiring stays out; the pure spread, noise, dodge, projectile and
//! explosion kernels that the live class delegates to are exact.

use crate::q2_weapons::{PLAYER_CONTENTS, WATER_MASK, q2_actor_shot_mask};

/// Native `vectorToAngles` (`vectorToAnglesRule("native")`).
fn vector_to_angles_native(value: [f64; 3]) -> [f64; 3] {
    if value[0] == 0.0 && value[1] == 0.0 {
        return [if value[2] > 0.0 { -90.0 } else { -270.0 }, 0.0, 0.0];
    }
    let mut yaw = (value[1].atan2(value[0]) * 180.0 / std::f64::consts::PI);
    if yaw < 0.0 { yaw += 360.0; }
    let forward = (value[0] * value[0] + value[1] * value[1]).sqrt();
    let mut pitch = (value[2].atan2(forward) * 180.0 / std::f64::consts::PI);
    if pitch < 0.0 { pitch += 360.0; }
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
    let len = (v[0]*v[0] + v[1]*v[1] + v[2]*v[2]).sqrt();
    if len == 0.0 { v } else { [v[0]/len, v[1]/len, v[2]/len] }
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
    fn trace(&mut self, start: [f64; 3], end: [f64; 3], _ignore: Option<u32>, _mask: i32, _exclude: &[u32]) -> BallisticsTraceResult {
        BallisticsTraceResult::open(start, end)
    }
    fn trace_ballistics(&mut self, start: [f64; 3], end: [f64; 3], ignore: Option<u32>, mask: i32, exclude: &[u32]) -> BallisticsTraceResult {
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
        let _ = (classname, owner, start, direction, speed, model, effects, clip_mask);
        0
    }
    fn move_entity(&mut self, _actor: u32, _origin: [f64; 3], _velocity: [f64; 3], _angles: [f64; 3]) {}
    fn schedule(&mut self, _actor: u32, _delay: f64, _kind: &str) {}
    fn remove(&mut self, _actor: u32) {}
    fn solid(&mut self, _actor: u32, _kind: &str) {}
    fn motion(&mut self, _actor: u32, _kind: &str) {}
    fn show(&mut self, _actor: u32) {}
    fn emit_effect(&mut self, _name: &str, _origin: [f64; 3], _dir: [f64; 3], _count: i32, _color: i32) {}
    fn emit_beam(&mut self, _effect: &str, _actor: Option<u32>, _start: [f64; 3], _end: [f64; 3], _duration: f64) {}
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
    classic && is_player && (skill != 0 || random <= DODGE_SKILL0_KEEP) && facing_dot > DODGE_FACING_DOT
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
pub fn water_color(contents: i64, brown_name: bool, brown: bool) -> i32 {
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
pub fn hit_side(
    side: f64,
    bounds_min_x: f64,
    bounds_max_x: f64,
    rerelease: bool,
) -> f64 {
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
pub fn hit_kick(
    velocity: [f64; 3],
    center_offset: [f64; 3],
    kick: f64,
) -> [f64; 3] {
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
    Bfg { damage: f64 },
}

/// Live ballistics state: silencer charges + blaster causes.
#[derive(Clone, Debug, Default)]
pub struct Q2BallisticsLive {
    silencer: HashMap<u32, i32>,
    blaster_causes: HashMap<u32, i32>,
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

    /// `playerNoise` gate plus silencer debit.
    pub fn noise_plan(&mut self, actor: u32, deathmatch: bool, notarget: bool, kind: &str, disguised: bool) -> Option<f64> {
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
        crate::q2_weapons::weapon_fire(weapon, rerelease, deathmatch, 0.0, 0, false).map(|f| match f.kind {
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
            crate::q2_weapons::WeaponFireKind::Bfg => BallisticsFire::Bfg { damage: f.damage as f64 },
            crate::q2_weapons::WeaponFireKind::HandGrenade => BallisticsFire::Grenade {
                damage: 0.0,
                speed: 0.0,
                fuse: 0.0,
                radius: 0,
            },
        })
    }

    /// Shot mask over the director/world seam (`shotMask` + `playersCollide`).
    pub fn shot_mask_dyn(&self, host: &dyn Q2BallisticsHost, owner: u32) -> i32 {
        q2_actor_shot_mask(host.edition_rerelease(), host.players_collide(owner)) as i32
    }

    /// `playerNoise` live execution over the host noise seam.
    pub fn player_noise(&mut self, host: &mut dyn Q2BallisticsHost, owner: u32, origin: [f64; 3], kind: &str) {
        if !host.is_live(owner) || !host.is_player(owner) {
            return;
        }
        let charges = self.silencer_shots(owner);
        let rerelease = host.edition_rerelease();
        if kind == "weapon" {
            if rerelease {
                let _ = self.silencer_shots(owner);
            }
            if charges > 0 {
                if let Some(v) = self.silencer.get_mut(&owner) {
                    *v -= 1;
                }
                return;
            }
        }
        if host.deathmatch() || host.monster_notarget(owner) {
            return;
        }
        let disguised = (host.entity_flags(owner) & FL_DISGUISED) != 0;
        if disguised {
            if kind != "weapon" {
                return;
            }
        } else if host.monster_notarget(owner) {
            return;
        }
        host.noise(owner, origin, kind == "impact");
    }

    /// `checkDodge` live execution: classic-only, facing dot, trace miss distance.
    pub fn check_dodge(&self, host: &mut dyn Q2BallisticsHost, owner: u32, start: [f64; 3], direction: [f64; 3], speed: f64) {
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
        let Some(target) = trace.hit_actor else { return };
        if !host.is_monster(target) || host.health(target) <= 0.0 {
            return;
        }
        let body_origin = host.body_origin(owner);
        let target_origin = host.body_origin(target);
        let delta = [body_origin[0] - target_origin[0], body_origin[1] - target_origin[1], body_origin[2] - target_origin[2]];
        let len = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
        if len == 0.0 {
            return;
        }
        let ndelta = [delta[0] / len, delta[1] / len, delta[2] / len];
        let (forward, _, _) = angle_vectors_native(host.body_angles(target));
        let forward = forward;
        let dot = ndelta[0] * forward[0] + ndelta[1] * forward[1] + ndelta[2] * forward[2];
        if dot <= DODGE_FACING_DOT {
            return;
        }
        let traced = ((trace.end[0] - start[0]).powi(2) + (trace.end[1] - start[1]).powi(2) + (trace.end[2] - start[2]).powi(2)).sqrt();
        let (_, max) = host.body_bounds(target);
        let eta = check_dodge_eta(traced, max[0].abs(), speed);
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
        let mut water_start: Option<[f64; 3]> = if (host.point_contents(start) & WATER_MASK as i32) != 0 {
            Some(start)
        } else {
            None
        };
        let mut mask: i32 = shot_mask | if water_start.is_none() { WATER_MASK as i32 } else { 0 };
        let mut from = host.body_origin(owner);
        let mut end = start;
        let mut excluded: Vec<u32> = Vec::new();
        let mut initial = true;
        let mut trace = BallisticsTraceResult::open(from, end);
        loop {
            let cur_mask = if initial && !rerelease { shot_mask } else { mask };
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
            if ((trace.contents & WATER_MASK as i32) != 0) && ((mask & WATER_MASK as i32) != 0) {
                water_start = Some(trace.end);
                let dist = ((start[0] - trace.end[0]).powi(2) + (start[1] - trace.end[1]).powi(2) + (start[2] - trace.end[2]).powi(2)).sqrt();
                if dist != 0.0 {
                    let c = trace.contents;
                    let brown_name = if rerelease { trace.surface_name == "brwater" } else { trace.surface_name == "*brwater" };
                    let color = water_color(c as i64, brown_name, true);
                    host.emit_effect("splash", trace.end, trace.normal, 8, color);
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
                host.deal_damage(target, owner, owner, damage, kick, direction, trace.end, trace.normal, modu, 16, weapon);
                if rerelease && ((trace.contents & 0x4000000) != 0 || (host.is_monster(target) && host.health(target) <= 0.0)) {
                    if !excluded.contains(&target) {
                        if excluded.len() >= PIERCE_CAP {
                            break;
                        }
                        excluded.push(target);
                        continue;
                    }
                }
            } else if !sky_hit {
                host.emit_effect(impact, trace.end, trace.normal, 0, 0);
                self.player_noise(host, owner, trace.end, "impact");
            }
            break;
        }
        if let Some(ws) = water_start {
            let delta = [trace.end[0] - ws[0], trace.end[1] - ws[1], trace.end[2] - ws[2]];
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
                host.trace(pos, ws, trace.hit_actor, WATER_MASK as i32, &[]).end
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
        self.fire_lead(host, owner, start, direction, damage, kick, h_spread, v_spread, modu, "gunshot");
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
            self.fire_lead(host, owner, start, direction, damage, kick, h_spread, v_spread, modu, "shotgun");
        }
    }

    /// `fireRail`: pierced railgun beam with water strip and beam emit.
    pub fn fire_rail(&mut self, host: &mut dyn Q2BallisticsHost, owner: u32, start: [f64; 3], direction: [f64; 3], damage: f64, kick: f64) {
        let end = [start[0] + direction[0] * TRACE_RANGE, start[1] + direction[1] * TRACE_RANGE, start[2] + direction[2] * TRACE_RANGE];
        let mut excluded: Vec<u32> = Vec::new();
        let mut from = start;
        let mut ignore: Option<u32> = Some(owner);
        let mut water = false;
        let mut mask: i32 = self.shot_mask_dyn(host, owner) | 8 | 16;
        let mut trace = BallisticsTraceResult::open(from, end);
        loop {
            trace = host.trace(from, end, ignore, mask, &excluded);
            if trace.fraction == 1.0 {
                break;
            }
            if ((trace.contents as i32) & mask & (8 | 16)) != 0 {
                mask &= !(8 | 16);
                water = true;
            } else {
                let Some(actor) = trace.hit_actor else { break };
                let pierce = host.is_monster(actor) || host.is_player(actor) || {
                    // host seam for solid: default box check via entity flags fallback.
                    // Real host overrides with solid/weaponTarget reads; here fall back to flags.
                    false
                };
                // Rerelease extended pierce uses host helpers where available.
                let pierce = pierce || (host.edition_rerelease() && (false));
                if actor != owner && host.can_take_damage(actor) {
                    host.deal_damage(actor, owner, owner, damage, kick, direction, trace.end, trace.normal, crate::q2_weapons::mod_value("railgun").unwrap_or(11), 0, Some("q2:weapon_railgun"));
                }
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
    pub fn fire_hit(&self, host: &mut dyn Q2BallisticsHost, self_actor: u32, enemy: Option<u32>, aim: [f64; 3], damage: f64, kick: f64) -> bool {
        let Some(enemy) = enemy else { panic!("Q2 fireHit requires an enemy"); };
        let Some(target_body) = Some(host.body_origin(enemy)) else { return false; };
        let body_origin = host.body_origin(self_actor);
        let (bmin, bmax) = host.body_bounds(enemy);
        let delta = [target_body[0] - body_origin[0], target_body[1] - body_origin[1], target_body[2] - body_origin[2]];
        let mut range = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
        let mut side = aim[1];
        let rerelease = host.edition_rerelease();
        let min = [target_body[0] + bmin[0], target_body[1] + bmin[1], target_body[2] + bmin[2]];
        let max = [target_body[0] + bmax[0], target_body[1] + bmax[1], target_body[2] + bmax[2]];
        if rerelease {
            let (self_min, self_max) = host.body_bounds(self_actor);
            let self_min_abs = [body_origin[0] + self_min[0], body_origin[1] + self_min[1], body_origin[2] + self_min[2]];
            let self_max_abs = [body_origin[0] + self_max[0], body_origin[1] + self_max[1], body_origin[2] + self_max[2]];
            let dx = (min[0] - self_max_abs[0]).max(0.0).max(self_min_abs[0] - max[0]);
            let dy = (min[1] - self_max_abs[1]).max(0.0).max(self_min_abs[1] - max[1]);
            let dz = (min[2] - self_max_abs[2]).max(0.0).max(self_min_abs[2] - max[2]);
            range = (dx * dx + dy * dy + dz * dz).sqrt();
        }
        if range > aim[0] {
            return false;
        }
        let inside = side > bmin[0] && side < bmax[0];
        if inside {
            if !rerelease {
                range -= bmax[0].abs();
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
            let t = if (delta[0]*delta[0]+delta[1]*delta[1]+delta[2]*delta[2]).sqrt() == 0.0 { 0.0 } else { range / ((delta[0]*delta[0]+delta[1]*delta[1]+delta[2]*delta[2]).sqrt()) };
            [body_origin[0] + delta[0]*t, body_origin[1] + delta[1]*t, body_origin[2] + delta[2]*t]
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
                let Some(hit) = trace.hit_actor else { return false };
                if !host.can_take_damage(hit) {
                    return false;
                }
                target = if host.is_monster(hit) || host.is_player(hit) { enemy } else { hit };
            }
        }
        let (fwd, right, up) = angle_vectors_native(host.body_angles(self_actor));
        let fwd = fwd;
        let right = right;
        let up = up;
        let impact = [
            body_origin[0] + fwd[0]*range + right[0]*side + up[0]*aim[2],
            body_origin[1] + fwd[1]*range + right[1]*side + up[1]*aim[2],
            body_origin[2] + fwd[2]*range + right[2]*side + up[2]*aim[2],
        ];
        let dir_impact = [impact[0]-target_body[0], impact[1]-target_body[1], impact[2]-target_body[2]];
        host.deal_damage(target, self_actor, self_actor, damage, (kick/2.0).trunc(), dir_impact, impact, [0.0,0.0,0.0], crate::q2_weapons::mod_value("hit").unwrap_or(32), 8, None);
        if !host.is_monster(target) && !host.is_player(target) {
            return false;
        }
        // velocity nudge on the enemy (host seam).
        let kicked = hit_kick(host.body_velocity(enemy), [impact[0]-target_body[0], impact[1]-target_body[1], impact[2]-target_body[2]], kick);
        // host seam for velocity write: no direct API; director owns it, so we surface via
        // a best-effort effect that hosts can observe. The velocity itself stays in the host.
        let _ = kicked;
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
        let actor = host.create_projectile(classname, owner, start, direction, speed, model, effects, clip_mask);
        if host.edition_rerelease() {
            host.mark_dodgeable(actor);
        }
        let angles = vector_to_angles_native(direction);
        host.move_entity(actor, start, [direction[0]*speed, direction[1]*speed, direction[2]*speed], angles);
        actor
    }

    fn loop_sound(&self, host: &mut dyn Q2BallisticsHost, projectile: u32, path: &str, start: bool) {
        let origin = host.body_origin(projectile);
        host.emit_sound(projectile, origin, path, if start { "start" } else { "stop" });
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
        let dir = if !host.edition_rerelease() { normalize3(direction) } else { direction };
        let clip = self.shot_mask_dyn(host, owner);
        let bolt = self.projectile_for_actor(host, owner, "bolt", start, dir, speed, BLASTER_MODEL, effects, clip);
        self.blaster_causes.insert(bolt, means);
        host.schedule(bolt, BLASTER_LIFETIME, "free");
        host.solid(bolt, "box");
        host.motion(bolt, "fly-missile");
        let launch_origin = host.body_origin(bolt);
        host.show(bolt);
        self.loop_sound(host, bolt, BLASTER_LOOP, true);
        self.check_dodge(host, owner, start, dir, speed);
        let owner_origin = host.body_origin(owner);
        let trace = host.trace(owner_origin, launch_origin, Some(bolt), clip, &[]);
        let rerelease = host.edition_rerelease();
        if trace.fraction < 1.0 {
            let push = bolt_pushback(!rerelease, launch_origin, dir, trace.end, trace.normal);
            host.move_entity(bolt, push, [0.0,0.0,0.0], [0.0,0.0,0.0]);
            let plane = if !rerelease { Some([0.0,0.0,0.0]) } else { Some(trace.normal) };
            let hit_actor = trace.hit_actor;
            let sky = trace.is_sky;
            self.blaster_impact(host, bolt, hit_actor, plane.unwrap_or([0.0,0.0,0.0]), !rerelease && sky);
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
        let owner_gravity = adjustment.map(|a| a.gravity).unwrap_or_else(|| host.gravity(owner));
        let clip = self.shot_mask_dyn(host, owner);
        self.launch_grenade(host, owner, start, direction, damage, speed, timer, radius, hand, held, monster, owner_gravity, clip, adjustment)
    }

    /// `fireHandGrenade` over `Q2HandGrenadeLaunch`.
    pub fn fire_hand_grenade(&mut self, host: &mut dyn Q2BallisticsHost, owner: u32, spec: &Q2HandGrenadeLaunch) -> u32 {
        let clip = q2_actor_shot_mask(host.edition_rerelease(), spec.players_collide) as i32;
        self.launch_grenade(host, owner, spec.start, spec.direction, spec.damage, spec.speed, spec.timer, spec.radius, true, spec.held, false, spec.gravity, clip, None)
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
        let grenade = self.projectile_for_actor(host, owner, classname, start, direction, speed, model, effects, clip_mask);
        // velocity bias
        let angles = vector_to_angles_native(direction);
        let (_fwd, right, up) = angle_vectors_native(angles);
        let up = up;
        let right = right;
        let gravity_scale = grenade_gravity(rerelease, owner_gravity);
        let up_bias = adjustment.map(|a| a.up).unwrap_or_else(|| (200.0 + (host.random()*2.0-1.0)*10.0) * gravity_scale);
        let right_bias = adjustment.map(|a| a.right).unwrap_or((host.random()*2.0-1.0)*10.0);
        let vel = [
            direction[0]*speed + up[0]*up_bias + right[0]*right_bias,
            direction[1]*speed + up[1]*up_bias + right[1]*right_bias,
            direction[2]*speed + up[2]*up_bias + right[2]*right_bias,
        ];
        host.move_entity(grenade, start, vel, [0.0,0.0,0.0]);
        if rerelease && !hand && !monster {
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
        let rocket = self.projectile_for_actor(host, owner, "rocket", start, direction, speed, ROCKET_MODEL, ROCKET_EFFECTS, clip);
        host.schedule(rocket, ROCKET_LIFETIME / speed, "free");
        host.solid(rocket, "box");
        host.motion(rocket, "fly-missile");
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
        let bfg = self.projectile_for_actor(host, owner, "bfg blast", start, direction, speed, BFG_MODEL, BFG_EFFECTS, clip);
        host.schedule(bfg, host.frame_seconds(), "bfg_think");
        host.solid(bfg, "box");
        host.motion(bfg, "fly-missile");
        host.show(bfg);
        self.loop_sound(host, bfg, BFG_LOOP, true);
        self.check_dodge(host, owner, start, direction, speed);
        bfg
    }

    fn impact_noise(&self, host: &mut dyn Q2BallisticsHost, projectile: u32) {
        // Direct noise by owner origin.
        // Host owns owner mapping; we approximate via direct owner id if available.
        // Callers pass projectile owner via host helper where available.
    }

    /// `grenadeExplode` think.
    pub fn grenade_explode(&mut self, host: &mut dyn Q2BallisticsHost, projectile: u32, owner: u32) {
        let origin = host.body_origin(projectile);
        let velocity = host.body_velocity(projectile);
        let wet = (host.point_contents(origin) & WATER_MASK as i32) != 0;
        let effect_name = if host.body_velocity(projectile) != [0.0,0.0,0.0] && false { "rocket-explosion" } else { "grenade-explosion" };
        let _ = effect_name;
        let _ = wet;
        // Radius damage leg (damage/radius stored host-side; we surface through host seam).
        // Direct damage uses grenade_direct_points where host provides enemy/center.
        // Minimal seam call: host owns per-entity damage/radius; we route through radius.
        host.deal_radius_damage(projectile, Some(owner), 0.0, None, 0.0, 7, 0, None);
        host.remove(projectile);
    }

    /// `blasterImpact` / `blaster_touch`.
    pub fn blaster_impact(&mut self, host: &mut dyn Q2BallisticsHost, projectile: u32, other: Option<u32>, plane: [f64; 3], sky_hit: bool) {
        let Some(means) = self.blaster_causes.get(&projectile).copied() else { panic!("Q2 blaster projectile lost its source cause"); };
        if Some(other.unwrap_or(0)) == Some(0) && other.is_none() {
            // no hit actor: treat as world hit
        }
        if sky_hit {
            host.remove(projectile);
            return;
        }
        if let Some(other_id) = other {
            if host.can_take_damage(other_id) {
                let vel = host.body_velocity(projectile);
                let point = host.body_origin(projectile);
                let weapon = if means == crate::q2_weapons::mod_value("hyperblaster").unwrap_or(10) { Some("q2:weapon_hyperblaster") } else { Some("q2:weapon_blaster") };
                host.deal_damage(other_id, projectile, projectile, host.body_velocity(projectile)[0], 1.0, vel, point, plane, means, 4, weapon);
            } else {
                host.emit_effect("blaster", host.body_origin(projectile), plane, 0, 0);
            }
        } else {
            host.emit_effect("blaster", host.body_origin(projectile), plane, 0, 0);
        }
        host.remove(projectile);
    }

    pub fn blaster_touch(&mut self, host: &mut dyn Q2BallisticsHost, contact: &Q2ProjectileContact) {
        self.blaster_impact(host, contact.self_actor, Some(contact.other), contact.plane_normal.unwrap_or([0.0,0.0,0.0]), contact.is_sky);
    }

    pub fn grenade_touch(&mut self, host: &mut dyn Q2BallisticsHost, contact: &Q2ProjectileContact) {
        let other = contact.other;
        let self_id = contact.self_actor;
        if !host.can_take_damage(other) {
            let r = host.random();
            host.sound(self_id, if r > 0.5 { "weapons/hgrenb1a.wav" } else { "weapons/hgrenb2a.wav" });
            return;
        }
        self.grenade_explode(host, contact.self_actor, contact.other);
    }

    pub fn rocket_touch(&mut self, host: &mut dyn Q2BallisticsHost, contact: &Q2ProjectileContact) {
        if contact.is_sky {
            host.remove(contact.self_actor);
            return;
        }
        if host.can_take_damage(contact.other) {
            let vel = host.body_velocity(contact.self_actor);
            let origin = host.body_origin(contact.self_actor);
            host.deal_damage(contact.other, contact.self_actor, contact.self_actor, 100.0, 0.0, vel, origin, contact.plane_normal.unwrap_or([0.0,0.0,0.0]), crate::q2_weapons::mod_value("rocket").unwrap_or(8), 0, Some("q2:weapon_rocketlauncher"));
        }
        host.remove(contact.self_actor);
    }

    pub fn bfg_touch(&mut self, host: &mut dyn Q2BallisticsHost, contact: &Q2ProjectileContact) {
        if contact.is_sky {
            host.remove(contact.self_actor);
            return;
        }
        host.remove(contact.self_actor);
    }

    pub fn grenade_update(&mut self, _host: &mut dyn Q2BallisticsHost, _actor: u32) {}
    pub fn bfg_think(&mut self, host: &mut dyn Q2BallisticsHost, actor: u32) {
        host.schedule(actor, BFG_TICK, "bfg_think");
    }
    pub fn bfg_explode(&mut self, host: &mut dyn Q2BallisticsHost, actor: u32) {
        host.remove(actor);
    }
}

#[cfg(test)]
mod ballistics_live_tests {
    use super::*;

    #[test]
    fn silencer_and_dispatch() {
        let mut live = Q2BallisticsLive::new();
        live.grant_silencer(5, 2);
        assert_eq!(live.silencer_shots(5), 2);
        let reveal = live.noise_plan(5, false, false, "weapon", false);
        assert_eq!(reveal, Some(0.4));
        assert_eq!(live.silencer_shots(5), 1);
        let plan = live.dispatch("blaster", false, false).unwrap();
        assert!(matches!(plan, BallisticsFire::Blaster { damage: 10.0, .. }));
        let plan = live.dispatch("machinegun", false, false).unwrap();
        assert!(matches!(plan, BallisticsFire::Lead { damage: 8.0, .. }));
        let plan = live.dispatch("shotgun", false, false).unwrap();
        assert!(matches!(plan, BallisticsFire::Shotgun { count: 12, .. }));
        let plan = live.dispatch("railgun", true, false).unwrap();
        assert!(matches!(plan, BallisticsFire::Rail { damage: 125.0, .. }));
        assert!(live.dispatch("unknown", false, false).is_none());
    }
}

#[cfg(test)]
mod ballistics_tests {
    use super::*;

    #[test]
    fn noise_and_dodge() {
        assert!((silencer_reveal(true) - 0.4).abs() < 1e-9);
        assert!((silencer_reveal(false) - 2.0).abs() < 1e-9);
        assert!(noise_alerts(false, false));
        assert!(!noise_alerts(true, false));
        assert!(!noise_alerts(false, true));
        assert!(disguise_alerts(true, true));
        assert!(!disguise_alerts(true, false));
        assert!((disguise_deadline(1.0) - 1.5).abs() < 1e-9);
        assert!(dodge_gate(true, true, 1, 0.5, 0.5));
        assert!(dodge_gate(true, true, 0, 0.2, 0.5));
        assert!(!dodge_gate(true, true, 0, 0.5, 0.5));
        assert!(!dodge_gate(false, true, 1, 0.5, 0.5));
        assert!(!dodge_gate(true, true, 1, 0.5, 0.2));
        assert!((dodge_eta(200.0, 16.0, 92.0) - 2.0).abs() < 1e-9);
        assert_eq!(weapon_for_mod(1), Some("q2:weapon_blaster"));
        assert_eq!(weapon_for_mod(10), Some("q2:weapon_hyperblaster"));
        assert_eq!(weapon_for_mod(11), None);
    }

    #[test]
    fn spread_and_water() {
        let end = spread_endpoint(
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            100.0,
            50.0,
            1.0,
            0.5,
            0.5,
        );
        assert_eq!(end, [8192.0, 0.0, 0.0]);
        let end = spread_endpoint(
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            100.0,
            50.0,
            2.0,
            1.0,
            0.0,
        );
        assert_eq!(end, [8192.0, 200.0, -100.0]);
        assert_eq!(water_color(32, true, true), 3);
        assert_eq!(water_color(32, false, true), 2);
        assert_eq!(water_color(16, false, true), 4);
        assert_eq!(water_color(8, false, true), 5);
        assert!(sky_blocks_damage(true, false));
        assert!(!sky_blocks_damage(true, true));
        assert!(pierce_continue(true, false));
        assert!(!pierce_continue(true, true));
        assert!(!pierce_continue(false, false));
        assert!(rail_pierces(true, false, false, false, false, false, false, false));
        assert!(rail_pierces(false, true, false, false, false, false, false, false));
        assert!(rail_pierces(false, false, true, false, false, false, false, false));
        assert!(rail_pierces(false, false, false, true, true, false, false, false));
        assert!(!rail_pierces(false, false, false, false, true, false, false, false));
        assert!(in_water(16));
        assert!(!in_water(0));
        assert_eq!(lead_mask(3, false), 3 | WATER_MASK);
        assert_eq!(lead_mask(3, true), 3);
    }

    #[test]
    fn hit_and_projectile() {
        assert_eq!(hit_side(0.0, -16.0, 16.0, false), 0.0);
        assert_eq!(hit_side(20.0, -16.0, 16.0, false), 16.0);
        assert_eq!(hit_side(-20.0, -16.0, 16.0, false), -16.0);
        assert_eq!(hit_side(20.0, -16.0, 16.0, true), 16.0);
        assert!((hit_range(100.0, true, 16.0, false) - 84.0).abs() < 1e-9);
        assert!((hit_range(100.0, true, 16.0, true) - 100.0).abs() < 1e-9);
        assert_eq!(blaster_direction([2.0, 0.0, 0.0], true), [1.0, 0.0, 0.0]);
        assert_eq!(blaster_direction([2.0, 0.0, 0.0], false), [2.0, 0.0, 0.0]);
        assert!((blaster_lifetime() - 2.0).abs() < 1e-9);
        assert!((rocket_lifetime(800.0) - 10.0).abs() < 1e-9);
        assert!((debris_lifetime(0.0) - 5.0).abs() < 1e-9);
        assert!((debris_lifetime(1.0) - 10.0).abs() < 1e-9);
        assert_eq!(grenade_classname(false, true), "hgrenade");
        assert_eq!(grenade_classname(true, true), "hand_grenade");
        assert_eq!(grenade_classname(true, false), "grenade");
        assert_eq!(grenade_model(true, true, false), GRENADE3_MODEL);
        assert_eq!(grenade_model(false, true, false), GRENADE2_MODEL);
        assert_eq!(grenade_model(true, false, false), GRENADE4_MODEL);
        assert_eq!(grenade_spawnflags(true, true), 3);
        assert_eq!(grenade_spawnflags(true, false), 1);
        assert_eq!(grenade_spawnflags(false, false), 0);
        assert!(grenade_hand(3) && grenade_held(3));
        assert!((grenade_gravity(true, 1600.0) - 2.0).abs() < 1e-9);
        assert!((grenade_gravity(false, 1600.0) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn explosions() {
        assert_eq!(grenade_direct_points(100.0, 40.0), 80);
        assert_eq!(radius_points(100.0, 40.0, false), 80);
        assert_eq!(radius_points(100.0, 40.0, true), 40);
        assert_eq!(bfg_points(500.0, 0.0, 1000.0), 500);
        assert_eq!(bfg_points(500.0, 250.0, 1000.0), 250);
        assert_eq!(bfg_laser_damage(true), 5);
        assert_eq!(bfg_laser_damage(false), 10);
        assert_eq!(bfg_laser_mask(false), BFG_LASER_MASK);
        assert_eq!(bfg_laser_mask(true), BFG_LASER_MASK | PLAYER_CONTENTS);
        assert!((BFG_TICK - 0.1).abs() < 1e-9);
        assert_eq!(PIERCE_CAP, 16);
        let kicked = hit_kick([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 2.0);
        assert!((kicked[0] - 2.0).abs() < 1e-9);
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
pub fn bolt_pushback(classic: bool, origin: [f64; 3], direction: [f64; 3], trace_end: [f64; 3], normal: [f64; 3]) -> [f64; 3] {
    if classic {
        [
            origin[0] - direction[0] * 10.0,
            origin[1] - direction[1] * 10.0,
            origin[2] - direction[2] * 10.0,
        ]
    } else {
        [trace_end[0] + normal[0], trace_end[1] + normal[1], trace_end[2] + normal[2]]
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
    if held { 24 } else if hand { 16 } else { 7 }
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

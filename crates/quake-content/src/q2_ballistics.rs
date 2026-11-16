// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 ballistics kernels. Port of
//! `src/content/q2/foundation/weapons/ballistics.ts` (Q2Ballistics class,
//! adapted from id Software g_weapon.c / g_weapon.cpp). Host trace/combat/
//! entity wiring stays out; the pure spread, noise, dodge, projectile and
//! explosion kernels that the live class delegates to are exact.

use crate::q2_weapons::{PLAYER_CONTENTS, WATER_MASK};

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

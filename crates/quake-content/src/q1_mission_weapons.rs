// SPDX-License-Identifier: GPL-2.0-or-later
//! Mission-pack weapons.
//! Pure core of `src/content/q1/missionpacks/types.ts`
//! (`missionWeapons`, `velocityAngles`): Hipnotic/Rogue weapon
//! definitions and binary32 velocity angles.

/// Mission weapon definition.
#[derive(Clone, Debug, PartialEq)]
pub struct MissionWeaponDef {
    pub id: &'static str,
    pub model: &'static str,
    pub pickup: Option<&'static str>,
    pub world_model: &'static str,
    pub ammo: Option<&'static str>,
    pub pickup_ammo: i64,
    pub rank: i64,
}

/// Hipnotic laser projectile profile.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct HipnoticLaserProfile {
    pub weapon: &'static str,
    pub damage: i32,
    pub light_damage: i32,
}

/// Default hipnotic laser profile.
pub const HIPNOTIC_LASER: HipnoticLaserProfile = HipnoticLaserProfile {
    weapon: "hipnotic:laser",
    damage: 18,
    light_damage: 25,
};
/// Laser projectile speed and spin.
pub const LASER_SPEED: f64 = 1000.0;
/// Laser angular velocity (z).
pub const LASER_ANGULAR: i32 = 400;
/// Laser lifetime in seconds.
pub const LASER_LIFE: f64 = 5.0;

/// Proximity grenade profile.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ProximityProfile {
    pub angular: [i32; 3],
    pub health: i32,
    pub bound: f64,
    pub watch_delay: f64,
    pub ammo_cost: i32,
}

/// Default proximity grenade profile.
pub const PROXIMITY: ProximityProfile = ProximityProfile {
    angular: [100, 600, 100],
    health: 5,
    bound: 1.0,
    watch_delay: 2.0,
    ammo_cost: 1,
};

/// Proximity arm time: 15 + 10 * random.
pub fn proximity_arm_time(rand: f64) -> f64 {
    15.0 + 10.0 * rand
}

/// Mjolnir (hammer) profile.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct MjolnirProfile {
    pub strike_delay: f64,
    pub attack_finish: f64,
    pub attack_finish_hit: f64,
    pub forward_range: f64,
    pub drop_range: f64,
    pub cells_cost: i32,
    pub animation_low: i32,
    pub animation_high: i32,
    pub animation_threshold: i32,
    pub melee_zombie: i32,
    pub melee_other: i32,
}

/// Default mjolnir profile.
pub const MJOLNIR: MjolnirProfile = MjolnirProfile {
    strike_delay: 0.3,
    attack_finish: 0.4,
    attack_finish_hit: 1.5,
    forward_range: 32.0,
    drop_range: 50.0,
    cells_cost: 15,
    animation_low: 32,
    animation_high: 38,
    animation_threshold: 30,
    melee_zombie: 70,
    melee_other: 50,
};

pub fn mjolnir_animation(profile: &MjolnirProfile, cells: i32) -> i32 {
    if cells < profile.animation_threshold {
        profile.animation_low
    } else {
        profile.animation_high
    }
}

pub fn mjolnir_melee(profile: &MjolnirProfile, zombie: bool) -> i32 {
    if zombie {
        profile.melee_zombie
    } else {
        profile.melee_other
    }
}

pub fn laser_damage(profile: &HipnoticLaserProfile, light: bool) -> i32 {
    if light {
        profile.light_damage
    } else {
        profile.damage
    }
}

/// Mission-pack animate frame: step from 0.1s ticks, mjolnir capped at 4.
/// Hipnotic weapon rank (`hipnoticWeaponRank` in `items.ts`).
pub fn hipnotic_weapon_rank(weapon: &str) -> usize {
    match weapon {
        "lightning" => 1,
        "rocketlauncher" => 2,
        "hipnotic:laser" => 3,
        "supernailgun" => 4,
        "hipnotic:proximity" => 5,
        "grenadelauncher" => 6,
        "supershotgun" => 7,
        "nailgun" => 8,
        "hipnotic:mjolnir" => 9,
        _ => 10,
    }
}

pub fn missionpack_animate_frame(weapon: &str, seconds: f64, weapon_animation_at: f64) -> Option<i32> {
    if weapon_animation_at < 0.0 {
        return None;
    }
    let step = ((seconds - weapon_animation_at) / 0.1).floor() as i32;
    if step >= 6 {
        return Some(0);
    }
    if weapon == "hipnotic:mjolnir" {
        Some((step + 1).min(4))
    } else {
        Some(step + 1)
    }
}

/// Mission-pack weapons in definition order.
pub const MISSION_WEAPONS: &[MissionWeaponDef] = &[
    MissionWeaponDef {
        id: "hipnotic:laser",
        model: "progs/v_laserg.mdl",
        pickup: Some("weapon_laser_gun"),
        world_model: "progs/g_laserg.mdl",
        ammo: Some("q1:ammo/cells"),
        pickup_ammo: 30,
        rank: 3,
    },
    MissionWeaponDef {
        id: "hipnotic:mjolnir",
        model: "progs/v_hammer.mdl",
        pickup: Some("weapon_mjolnir"),
        world_model: "progs/g_hammer.mdl",
        ammo: None,
        pickup_ammo: 30,
        rank: 9,
    },
    MissionWeaponDef {
        id: "hipnotic:proximity",
        model: "progs/v_prox.mdl",
        pickup: Some("weapon_proximity_gun"),
        world_model: "progs/g_prox.mdl",
        ammo: Some("q1:ammo/rockets"),
        pickup_ammo: 6,
        rank: 5,
    },
    MissionWeaponDef {
        id: "rogue:lava-nailgun",
        model: "progs/v_lava.mdl",
        pickup: None,
        world_model: "progs/g_nail.mdl",
        ammo: Some("rogue:ammo/lava-nails"),
        pickup_ammo: 0,
        rank: 4,
    },
    MissionWeaponDef {
        id: "rogue:lava-supernailgun",
        model: "progs/v_lava2.mdl",
        pickup: None,
        world_model: "progs/g_nail2.mdl",
        ammo: Some("rogue:ammo/lava-nails"),
        pickup_ammo: 0,
        rank: 2,
    },
    MissionWeaponDef {
        id: "rogue:multi-grenade",
        model: "progs/v_multi.mdl",
        pickup: None,
        world_model: "progs/g_rock.mdl",
        ammo: Some("rogue:ammo/multi-rockets"),
        pickup_ammo: 0,
        rank: 6,
    },
    MissionWeaponDef {
        id: "rogue:multi-rocket",
        model: "progs/v_multi2.mdl",
        pickup: None,
        world_model: "progs/g_rock2.mdl",
        ammo: Some("rogue:ammo/multi-rockets"),
        pickup_ammo: 0,
        rank: 1,
    },
    MissionWeaponDef {
        id: "rogue:plasma",
        model: "progs/v_plasma.mdl",
        pickup: None,
        world_model: "progs/g_light.mdl",
        ammo: Some("rogue:ammo/plasma"),
        pickup_ammo: 0,
        rank: 0,
    },
];

fn f32_rounded(value: f64) -> f64 {
    value as f32 as f64
}

/// `velocityAngles`: yaw/pitch degrees, each normalized to [0, 360).
pub fn velocity_angles(velocity: (f64, f64, f64)) -> (f64, f64, f64) {
    let (x, y, z) = velocity;
    let yaw = if x == 0.0 && y == 0.0 {
        0.0
    } else {
        (y.atan2(x) * 180.0) / std::f64::consts::PI
    };
    let pitch = if x == 0.0 && y == 0.0 {
        if z > 0.0 {
            90.0
        } else {
            270.0
        }
    } else {
        (z.atan2(x.hypot(y)) * 180.0) / std::f64::consts::PI
    };
    (
        f32_rounded(if pitch < 0.0 { pitch + 360.0 } else { pitch }),
        f32_rounded(if yaw < 0.0 { yaw + 360.0 } else { yaw }),
        0.0,
    )
}

// --- Live layer (missionpacks/arsenal.ts over Q1EntityServices) ---
// `registerWeaponDefinitions` + weapon order + `MissionPackArsenal.impulse`.

use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};
use std::sync::Arc;

fn emit_mw(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at: token.and_then(|t| game.entity(t)).map(|e| e.origin).unwrap_or([0.0; 3]),
    });
}

/// Registered `bestAvailable` gate for `rogue:lava-supernailgun`.
pub fn best_available_lava_super(game: &Q1EntityServices, player: u64) -> bool {
    crate::q1_spawns2::inv_count(game, player, "rogue:ammo/lava-nails") >= 2
}

/// `registerWeaponOrder` for `q1:{pack}` (arsenal.ts).
pub fn weapon_order(pack: &str) -> Vec<&'static str> {
    if pack == "hipnotic" {
        vec!["lightning", "hipnotic:laser", "supernailgun", "supershotgun", "nailgun", "shotgun", "hipnotic:mjolnir", "axe"]
    } else {
        vec!["lightning", "rogue:lava-supernailgun", "supernailgun", "rogue:lava-nailgun", "nailgun", "supershotgun", "shotgun", "axe"]
    }
}

/// `registerWeaponDefinitions`: per-pack fire/animate registrations,
/// precached view models, and the weapon order on the world actor.
pub fn register_weapon_definitions(game: &mut Q1EntityServices, pack: &str) -> Result<(), String> {
    let prefix = format!("q1:{pack}");
    for weapon in MISSION_WEAPONS.iter().filter(|w| w.id.starts_with(&format!("{pack}:"))) {
        let id = weapon.id.to_string();
        let model = weapon.model.to_string();
        let fire_name = format!("mission:weapon:fire:{id}");
        if !game.named.contains(&fire_name) {
            let id_owned = id.clone();
            let mut h = Q1CallbackHandlers::none();
            h.action = Some(Arc::new(move |game, token| {
                let player = game.entity(token).map(|e| e.text("weapon")).unwrap_or_else(|| id_owned.clone());
                emit_mw(game, "weapon-fire", &player, Some(token));
                Ok(())
            }));
            game.named.register(&fire_name, h)?;
        }
        let anim_name = format!("mission:weapon:animate:{id}");
        if !game.named.contains(&anim_name) {
            let prefix_move = prefix.clone();
            let mut h = Q1CallbackHandlers::none();
            h.action = Some(Arc::new(move |game, token| {
                emit_mw(game, "weapon-animate", &prefix_move, Some(token));
                Ok(())
            }));
            game.named.register(&anim_name, h)?;
        }
        let _ = game.precaches.model_checked(model.as_str());
        let _ = game.precaches.model_checked(weapon.world_model);
    }
    if let Some(world) = game.world_token {
        if let Some(a) = game.entity_mut(world) {
            a.fields.insert(format!("weapon_order:{pack}"), weapon_order(pack).join(" "));
        }
        emit_mw(game, "register-weapon-order", &prefix, Some(world));
    }
    Ok(())
}

/// Is a weapon registered (base + mission table).
pub fn weapon_registered_live(weapon: &str) -> bool {
    crate::q1_weapons::q1_weapon_model(weapon).is_some()
        || MISSION_WEAPONS.iter().any(|d| d.id == weapon)
        || weapon == "rogue:grapple"
}

/// `MissionPackArsenal` impulse (arsenal.ts): rogue toss 20/21 first,
/// then combos + weapon impulse.
pub fn arsenal_impulse_live(game: &mut Q1EntityServices, player: u64, pack: &str, impulse: i32) -> bool {
    if pack == "rogue" && (impulse == 20 || impulse == 21) {
        if impulse == 20 {
            crate::q1_backpack::toss_rogue_backpack(game, player);
        } else {
            crate::q1_backpack::toss_rogue_weapon(game, player);
        }
        return true;
    }
    crate::q1_backpack::enable_combos_live(game, player);
    crate::q1_selection::mission_weapon_impulse_live(game, player, pack, impulse)
}

#[cfg(test)]
mod q1_mission_weapons_tests {
    use super::*;

    #[test]
    fn table() {
        assert_eq!(MISSION_WEAPONS.len(), 8);
        assert_eq!(MISSION_WEAPONS[0].id, "hipnotic:laser");
        assert_eq!(MISSION_WEAPONS[0].pickup_ammo, 30);
        assert_eq!(MISSION_WEAPONS[7].id, "rogue:plasma");
        assert_eq!(MISSION_WEAPONS[7].ammo, Some("rogue:ammo/plasma"));
    }

    #[test]
    fn laser_profile() {
        assert_eq!(HIPNOTIC_LASER.weapon, "hipnotic:laser");
        assert_eq!(laser_damage(&HIPNOTIC_LASER, false), 18);
        assert_eq!(laser_damage(&HIPNOTIC_LASER, true), 25);
        assert_eq!(LASER_SPEED, 1000.0);
        assert_eq!(LASER_ANGULAR, 400);
        assert_eq!(LASER_LIFE, 5.0);
        assert_eq!(PROXIMITY.angular, [100, 600, 100]);
        assert_eq!(PROXIMITY.health, 5);
        assert_eq!(PROXIMITY.bound, 1.0);
        assert_eq!(PROXIMITY.watch_delay, 2.0);
        assert_eq!(PROXIMITY.ammo_cost, 1);
        assert_eq!(proximity_arm_time(0.0), 15.0);
        assert_eq!(proximity_arm_time(1.0), 25.0);
        assert_eq!(MJOLNIR.strike_delay, 0.3);
        assert_eq!(MJOLNIR.cells_cost, 15);
        assert_eq!(mjolnir_animation(&MJOLNIR, 29), 32);
        assert_eq!(mjolnir_animation(&MJOLNIR, 30), 38);
        assert_eq!(mjolnir_melee(&MJOLNIR, true), 70);
        assert_eq!(mjolnir_melee(&MJOLNIR, false), 50);
    }

    #[test]
    fn hipnotic_rank() {
        assert_eq!(hipnotic_weapon_rank("lightning"), 1);
        assert_eq!(hipnotic_weapon_rank("rocketlauncher"), 2);
        assert_eq!(hipnotic_weapon_rank("hipnotic:laser"), 3);
        assert_eq!(hipnotic_weapon_rank("supernailgun"), 4);
        assert_eq!(hipnotic_weapon_rank("hipnotic:proximity"), 5);
        assert_eq!(hipnotic_weapon_rank("grenadelauncher"), 6);
        assert_eq!(hipnotic_weapon_rank("supershotgun"), 7);
        assert_eq!(hipnotic_weapon_rank("nailgun"), 8);
        assert_eq!(hipnotic_weapon_rank("hipnotic:mjolnir"), 9);
        assert_eq!(hipnotic_weapon_rank("axe"), 10);
    }

    #[test]
    fn angles() {
        let (pitch, yaw, roll) = velocity_angles((0.0, 0.0, 1.0));
        assert_eq!((pitch, yaw, roll), (90.0, 0.0, 0.0));
        let (pitch, yaw, _) = velocity_angles((1.0, 0.0, 0.0));
        assert_eq!((pitch, yaw), (0.0, 0.0));
        let (_, yaw, _) = velocity_angles((0.0, -1.0, 0.0));
        assert_eq!(yaw, 270.0);
    }
}

#[cfg(test)]
mod q1_mission_weapons_live_tests {
    use super::*;
    use crate::q1_entity_services::Q1FoundationHost;
    use std::sync::Arc;

    struct Host;
    impl Q1FoundationHost for Host {}

    #[test]
    fn order_and_register() {
        assert_eq!(weapon_order("hipnotic")[1], "hipnotic:laser");
        assert_eq!(weapon_order("rogue")[1], "rogue:lava-supernailgun");
        assert!(!best_available_lava_super(&Q1EntityServices::default(), 0));
        assert!(weapon_registered_live("rogue:plasma"));
        assert!(weapon_registered_live("lightning"));
        assert!(!weapon_registered_live("nope"));
        let mut game = Q1EntityServices::default();
        game.host = Arc::new(Host);
        let world = game.create("worldspawn", None, None);
        game.world_token = Some(world);
        register_weapon_definitions(&mut game, "rogue").unwrap();
        assert!(game.named.contains("mission:weapon:fire:rogue:plasma"));
        assert!(game.named.contains("mission:weapon:animate:rogue:plasma"));
        assert!(game.entity(world).unwrap().text("weapon_order:rogue").contains("rogue:lava-supernailgun"));
        assert!(game.precaches.snapshot().models.len() > 1);
    }
}

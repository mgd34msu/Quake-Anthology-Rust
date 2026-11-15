// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 arsenal kernels. Pure core of `src/content/q3/foundation/arsenal.ts`:
//! the weapon item table and request state transitions.

use quake_contracts::gameplay::InventoryEntry;
use quake_contracts::movement::{ArsenalState, WeaponState};

/// Weapon numbers (WP_*).
pub const WP_GAUNTLET: i32 = 1;
pub const WP_MACHINEGUN: i32 = 2;
pub const WP_SHOTGUN: i32 = 3;
pub const WP_GRENADE_LAUNCHER: i32 = 4;
pub const WP_ROCKET_LAUNCHER: i32 = 5;
pub const WP_LIGHTNING: i32 = 6;
pub const WP_RAILGUN: i32 = 7;
pub const WP_PLASMAGUN: i32 = 8;
pub const WP_BFG: i32 = 9;
pub const WP_GRAPPLING_HOOK: i32 = 10;
pub const WP_NAILGUN: i32 = 11;
pub const WP_PROX_LAUNCHER: i32 = 12;
pub const WP_CHAINGUN: i32 = 13;

/// Weapon item: (weapon, item, ammo).
pub const WEAPON_ITEMS: [(i32, &str, Option<&str>); 13] = [
    (WP_GAUNTLET, "q3:weapon/gauntlet", None),
    (
        WP_MACHINEGUN,
        "q3:weapon/machinegun",
        Some("q3:ammo/machinegun"),
    ),
    (WP_SHOTGUN, "q3:weapon/shotgun", Some("q3:ammo/shotgun")),
    (
        WP_GRENADE_LAUNCHER,
        "q3:weapon/grenadelauncher",
        Some("q3:ammo/grenadelauncher"),
    ),
    (
        WP_ROCKET_LAUNCHER,
        "q3:weapon/rocketlauncher",
        Some("q3:ammo/rocketlauncher"),
    ),
    (
        WP_LIGHTNING,
        "q3:weapon/lightning",
        Some("q3:ammo/lightning"),
    ),
    (WP_RAILGUN, "q3:weapon/railgun", Some("q3:ammo/railgun")),
    (
        WP_PLASMAGUN,
        "q3:weapon/plasmagun",
        Some("q3:ammo/plasmagun"),
    ),
    (WP_BFG, "q3:weapon/bfg", Some("q3:ammo/bfg")),
    (WP_GRAPPLING_HOOK, "q3:weapon/grapple", None),
    (WP_NAILGUN, "q3:weapon/nailgun", Some("q3:ammo/nailgun")),
    (
        WP_PROX_LAUNCHER,
        "q3:weapon/proxlauncher",
        Some("q3:ammo/proxlauncher"),
    ),
    (WP_CHAINGUN, "q3:weapon/chaingun", Some("q3:ammo/chaingun")),
];

/// Weapon item lookup.
pub fn weapon_item(weapon: i32) -> Option<(&'static str, Option<&'static str>)> {
    WEAPON_ITEMS
        .iter()
        .find(|(number, _, _)| *number == weapon)
        .map(|(_, item, ammo)| (*item, *ammo))
}

/// Projectile role for a weapon code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectileRole {
    Grenade,
    Rocket,
    Plasma,
    Energy,
    Grapple,
    Nail,
}

/// `q3ProjectileBehavior`: item and role for a weapon code.
pub fn projectile_behavior(weapon: i32) -> Result<(&'static str, ProjectileRole), String> {
    let (item, _) = weapon_item(weapon)
        .ok_or_else(|| format!("Unknown Q3 projectile weapon {weapon}"))?;
    let role = match weapon {
        WP_GRENADE_LAUNCHER | WP_PROX_LAUNCHER => ProjectileRole::Grenade,
        WP_ROCKET_LAUNCHER => ProjectileRole::Rocket,
        WP_PLASMAGUN => ProjectileRole::Plasma,
        WP_BFG => ProjectileRole::Energy,
        WP_GRAPPLING_HOOK => ProjectileRole::Grapple,
        WP_NAILGUN => ProjectileRole::Nail,
        _ => return Err(format!("Q3 weapon {weapon} does not launch a projectile")),
    };
    Ok((item, role))
}

/// Weapon belongs to the product: missionpack has all 13, baseq3 <= 10.
pub fn weapon_in_product(weapon: i32, missionpack: bool) -> bool {
    WEAPON_ITEMS.iter().any(|(number, _, _)| *number == weapon)
        && (missionpack || weapon <= WP_GRAPPLING_HOOK)
}

/// External weapon slot states.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ExternalSlot {
    Idle,
    Active,
    HolsterRequested,
    Holstered,
    ResumeRequested,
}

/// Holster request transition.
pub fn holster_request(slot: ExternalSlot) -> ExternalSlot {
    match slot {
        ExternalSlot::ResumeRequested => ExternalSlot::Holstered,
        ExternalSlot::Active => ExternalSlot::HolsterRequested,
        other => other,
    }
}

/// Resume request transition; holstered -> resume-requested only.
pub fn resume_request(slot: ExternalSlot) -> Option<ExternalSlot> {
    match slot {
        ExternalSlot::Active | ExternalSlot::ResumeRequested => Some(slot),
        ExternalSlot::Holstered => Some(ExternalSlot::ResumeRequested),
        _ => None,
    }
}

/// `Q3ArsenalRuntimeState` in `src/content/q3/foundation/arsenal.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ArsenalRuntimeState {
    pub missionpack: bool,
    pub max_health: i32,
    pub spectator: bool,
    pub persistent_powerup_tag: i32,
    pub holdable_item: i32,
    pub holdable_tag: i32,
    pub respawned: bool,
    pub use_item_held: bool,
    pub event_sequence: i64,
    pub fractional_milliseconds: f64,
    pub external_slot: ExternalSlot,
    pub requested_weapon: Option<i32>,
}

/// `q3RequestWeapon`: set the requested weapon when it belongs to the
/// product (missionpack has all 13, baseq3 <= 10).
pub fn q3_request_weapon(runtime: &mut Q3ArsenalRuntimeState, weapon: i32) -> Result<(), String> {
    if !weapon_in_product(weapon, runtime.missionpack) {
        return Err("Requested weapon does not belong to the Q3 product".to_string());
    }
    runtime.requested_weapon = Some(weapon);
    Ok(())
}

/// Spawn arsenal max health default.
pub const SPAWN_MAX_HEALTH: i32 = 100;

/// `WeaponState.WEAPON_READY`.
pub const WEAPON_STATE_READY: i32 = 0;

/// `q3SpawnLoadout` in `content/q3/foundation/arsenal.ts`: spawn arsenal
/// for the product (`baseq3` skips nailgun and later), with machinegun
/// ammo reduced under team deathmatch.
pub fn q3_spawn_loadout(provider: String, missionpack: bool, team_deathmatch: bool) -> ArsenalState {
    let mut ammo = Vec::new();
    for (weapon, item, item_ammo) in WEAPON_ITEMS {
        if !missionpack && weapon >= WP_NAILGUN {
            continue;
        }
        let owned = weapon == WP_GAUNTLET || weapon == WP_MACHINEGUN;
        ammo.push(InventoryEntry {
            item: item.to_string(),
            count: if owned { 1 } else { 0 },
            capacity: 1,
            count_policy: None,
        });
        if let Some(ammo_item) = item_ammo {
            let ammo_count = if weapon == WP_MACHINEGUN {
                if team_deathmatch { 50 } else { 100 }
            } else {
                0
            };
            ammo.push(InventoryEntry {
                item: ammo_item.to_string(),
                count: ammo_count,
                capacity: 200,
                count_policy: None,
            });
        }
    }
    ArsenalState {
        provider,
        active_weapon: Some("q3:weapon/machinegun".to_string()),
        state: WeaponState::Q3 {
            source_weapon: WP_MACHINEGUN,
            state: WEAPON_STATE_READY,
            time_milliseconds: 0,
        },
        ammo,
    }
}

#[cfg(test)]
mod q3_arsenal_tests {
    use super::*;

    #[test]
    fn items() {
        assert_eq!(WEAPON_ITEMS.len(), 13);
        assert_eq!(weapon_item(WP_GAUNTLET), Some(("q3:weapon/gauntlet", None)));
        assert_eq!(
            weapon_item(WP_BFG),
            Some(("q3:weapon/bfg", Some("q3:ammo/bfg")))
        );
        assert_eq!(
            weapon_item(WP_CHAINGUN),
            Some(("q3:weapon/chaingun", Some("q3:ammo/chaingun")))
        );
        assert_eq!(weapon_item(0), None);
        assert_eq!(weapon_item(99), None);
        assert!(weapon_in_product(WP_NAILGUN, true));
        assert!(!weapon_in_product(WP_NAILGUN, false));
        assert!(weapon_in_product(WP_GRAPPLING_HOOK, false));
        assert!(!weapon_in_product(0, true));
    }

    #[test]
    fn slots() {
        assert_eq!(
            holster_request(ExternalSlot::Active),
            ExternalSlot::HolsterRequested
        );
        assert_eq!(
            holster_request(ExternalSlot::ResumeRequested),
            ExternalSlot::Holstered
        );
        assert_eq!(holster_request(ExternalSlot::Idle), ExternalSlot::Idle);
        assert_eq!(
            resume_request(ExternalSlot::Holstered),
            Some(ExternalSlot::ResumeRequested)
        );
        assert_eq!(
            resume_request(ExternalSlot::Active),
            Some(ExternalSlot::Active)
        );
        assert_eq!(resume_request(ExternalSlot::Idle), None);
        assert_eq!(SPAWN_MAX_HEALTH, 100);
    }

    #[test]
    fn projectile_behaviors() {
        assert_eq!(
            projectile_behavior(WP_GRENADE_LAUNCHER),
            Ok(("q3:weapon/grenadelauncher", ProjectileRole::Grenade))
        );
        assert_eq!(
            projectile_behavior(WP_PROX_LAUNCHER),
            Ok(("q3:weapon/proxlauncher", ProjectileRole::Grenade))
        );
        assert_eq!(
            projectile_behavior(WP_ROCKET_LAUNCHER),
            Ok(("q3:weapon/rocketlauncher", ProjectileRole::Rocket))
        );
        assert_eq!(
            projectile_behavior(WP_PLASMAGUN),
            Ok(("q3:weapon/plasmagun", ProjectileRole::Plasma))
        );
        assert_eq!(
            projectile_behavior(WP_BFG),
            Ok(("q3:weapon/bfg", ProjectileRole::Energy))
        );
        assert_eq!(
            projectile_behavior(WP_GRAPPLING_HOOK),
            Ok(("q3:weapon/grapple", ProjectileRole::Grapple))
        );
        assert_eq!(
            projectile_behavior(WP_NAILGUN),
            Ok(("q3:weapon/nailgun", ProjectileRole::Nail))
        );
        assert!(projectile_behavior(WP_GAUNTLET).is_err());
        assert!(projectile_behavior(99).is_err());
    }

    #[test]
    fn spawn_loadouts() {
        let base = q3_spawn_loadout("p".to_string(), false, false);
        assert_eq!(base.active_weapon.as_deref(), Some("q3:weapon/machinegun"));
        let WeaponState::Q3 { source_weapon, .. } = base.state else { panic!() };
        assert_eq!(source_weapon, WP_MACHINEGUN);
        assert!(!base.ammo.iter().any(|entry| entry.item == "q3:weapon/nailgun"));
        let machinegun_ammo = base
            .ammo
            .iter()
            .find(|entry| entry.item == "q3:ammo/machinegun")
            .unwrap();
        assert_eq!(machinegun_ammo.count, 100);
        let team = q3_spawn_loadout("p".to_string(), false, true);
        let team_ammo = team
            .ammo
            .iter()
            .find(|entry| entry.item == "q3:ammo/machinegun")
            .unwrap();
        assert_eq!(team_ammo.count, 50);
        let pack = q3_spawn_loadout("p".to_string(), true, false);
        assert!(pack.ammo.iter().any(|entry| entry.item == "q3:weapon/nailgun"));
    }

    #[test]
    fn request_weapon() {
        let mut runtime = Q3ArsenalRuntimeState {
            missionpack: false,
            max_health: 100,
            spectator: false,
            persistent_powerup_tag: 0,
            holdable_item: 0,
            holdable_tag: 0,
            respawned: false,
            use_item_held: false,
            event_sequence: 0,
            fractional_milliseconds: 0.0,
            external_slot: ExternalSlot::Idle,
            requested_weapon: None,
        };
        assert!(q3_request_weapon(&mut runtime, WP_RAILGUN).is_ok());
        assert_eq!(runtime.requested_weapon, Some(WP_RAILGUN));
        assert!(q3_request_weapon(&mut runtime, WP_NAILGUN).is_err());
        runtime.missionpack = true;
        assert!(q3_request_weapon(&mut runtime, WP_NAILGUN).is_ok());
    }
}

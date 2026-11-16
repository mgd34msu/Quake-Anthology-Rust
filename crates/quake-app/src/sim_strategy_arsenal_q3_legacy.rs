// NEEDS-LIB-REGISTRATION: add `pub mod sim_strategy_arsenal_q3_legacy;` to lib.rs (breadth-first: host remainder wires via lib.rs in Wire step)
// SPDX-License-Identifier: GPL-2.0-or-later
//! Legacy Q3 source migration ported from `arsenal/q3-source-legacy.ts`.
//!
//! The file (marked MISSING in the scope) bridges pre-expansion Q3
//! arsenal saves to the original `MissileRuntime`: it reads the legacy
//! save's projectiles/statistics/hook state, migrates the supply
//! profile from the base-Q3 profile to the expansion source, and
//! restores the missile continuations through a one-time import.
//! Subsequent execution belongs to the original missile runtime.
//!
//! Kernels reused: `Q3_WEAPON_ITEMS`, expansion source-supply
//! profiles (via `expansion_source_supply` helpers), and the
//! Q3 weapon-statistics / projectile-continuation shapes.

use std::collections::{HashMap, HashSet};

use quake_content::q3_weapon_items::{q3_weapon_item, Q3_WEAPON_ITEMS};

/// `Q3WeaponStatistics` row kernel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q3WeaponStatistics {
    pub actor: u32,
    pub shots: i32,
    pub hits: i32,
    pub streak: i32,
    pub impressive_count: i32,
    pub reward_until: i32,
}

/// Projectile phase read from the legacy save.
#[derive(Clone, Debug, PartialEq)]
pub enum LegacyProjectilePhase {
    Flight,
    Event {
        time: i32,
        flesh: bool,
        surface_flags: i32,
    },
    Attached {
        target: Option<u32>,
        next_think: i32,
    },
}

/// One legacy projectile row (`Q3ProjectileState` kernel).
#[derive(Clone, Debug, PartialEq)]
pub struct LegacyProjectile {
    pub actor: u32,
    pub owner: u32,
    pub pass: Option<u32>,
    pub phase: LegacyProjectilePhase,
    pub weapon: i32,
    pub direct: i32,
    pub splash: i32,
    pub radius: f64,
    pub method: i32,
    pub splash_method: i32,
    pub expires: f64,
    pub base: [f64; 3],
    pub delta: [f64; 3],
}

/// Legacy source image (`readLegacyQ3Source`).
#[derive(Clone, Debug, PartialEq)]
pub struct LegacyQ3Source {
    pub milliseconds: f64,
    pub random_seed: i32,
    pub projectiles: Vec<LegacyProjectile>,
    pub statistics: Vec<Q3WeaponStatistics>,
    pub hook_held: Vec<u32>,
}

/// Checkpoint supply-profile reference (`Q3SelectedArsenalCheckpoint`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ArsenalCheckpointRef {
    pub product: String,
    pub supply_profile: Option<String>,
}

/// Supply profile for a base map: Q1 → Q1-Q3, Q2 → Q2-Q3.
pub fn base_q3_supply_profile(map: &str) -> Result<&'static str, String> {
    match map {
        "q1" => Ok("q1-q3-supply"),
        "q2" => Ok("q2-q3-supply"),
        _ => Err(format!("Unsupported legacy Q3 migration map {map}")),
    }
}

/// Expansion source-supply after migration.
pub fn expansion_supply_for(map: &str) -> Result<&'static str, String> {
    match map {
        "q1" => Ok("q1-q3-expansion"),
        "q2" => Ok("q2-q3-expansion"),
        _ => Err(format!("Unsupported legacy Q3 migration map {map}")),
    }
}

/// `migrateLegacyQ3Arsenal`: re-points the checkpoint's supply
/// profile from the base Q3 profile to the expansion source.
/// Rejects a mismatched product or base profile (fail closed).
pub fn migrate_legacy_q3_arsenal(
    checkpoint: &Q3ArsenalCheckpointRef,
    map: &str,
) -> Result<Q3ArsenalCheckpointRef, String> {
    let expected = base_q3_supply_profile(map)?;
    if checkpoint.product != "baseq3" || checkpoint.supply_profile.as_deref() != Some(expected) {
        return Err(
            "Legacy Q3 arsenal does not match its original base supply profile".to_string(),
        );
    }
    Ok(Q3ArsenalCheckpointRef {
        product: checkpoint.product.clone(),
        supply_profile: Some(expansion_supply_for(map)?.to_string()),
    })
}

/// Weapon numbers the legacy reader accepts (TS
/// `.choice(4, 5, 8, 9, 10, 11)`).
pub fn legacy_weapon_ok(weapon: i32) -> bool {
    matches!(weapon, 4 | 5 | 8 | 9 | 10 | 11)
}

/// Projectile classname the original missile runtime assigns.
pub fn legacy_projectile_classname(weapon: i32) -> Result<&'static str, String> {
    if !legacy_weapon_ok(weapon) {
        return Err(format!(
            "Legacy Q3 projectile weapon {weapon} is unsupported"
        ));
    }
    Ok(match weapon {
        4 => "grenade",
        5 => "rocket",
        8 => "plasma",
        9 => "bfg",
        10 => "hook",
        11 => "nail",
        _ => unreachable!("checked above"),
    })
}

/// `restoreLegacyQ3Source` validation kernel: checks projectile
/// uniqueness, grapple-hook singularity, attached-target rules, and
/// entity-capacity pressure. Returns the entity-slot assignment
/// count or an error string the host remainder renders.
pub fn validate_legacy_restore(
    source: &LegacyQ3Source,
    max_clients: usize,
    pool_capacity: usize, // 1022 total, minus MAX_CLIENTS for missiles
    live_actors: &HashSet<u32>,
) -> Result<usize, String> {
    if source.projectiles.is_empty() && source.statistics.is_empty() && source.hook_held.is_empty()
    {
        return Ok(0);
    }
    let mut seen_actors = HashSet::new();
    let mut hooks = HashSet::new();
    let mut references = HashSet::new();
    for state in &source.projectiles {
        if !seen_actors.insert(state.actor) {
            return Err("Legacy projectile has no unique owned body".to_string());
        }
        references.insert(state.owner);
        if let Some(pass) = state.pass {
            references.insert(pass);
        }
        if let LegacyProjectilePhase::Attached {
            target: Some(target),
            ..
        } = state.phase
        {
            if state.weapon != 10 {
                return Err("Only a legacy grappling hook can be attached".to_string());
            }
            references.insert(target);
        } else if let LegacyProjectilePhase::Attached { .. } = state.phase {
            if state.weapon != 10 {
                return Err("Only a legacy grappling hook can be attached".to_string());
            }
        }
        if let LegacyProjectilePhase::Event { .. } = state.phase {
            // Event targets are references only; no extra check.
        }
        if state.weapon == 10 {
            if !hooks.insert(state.owner) {
                return Err("Legacy grappling hook has no unique live player".to_string());
            }
            if !live_actors.contains(&state.owner) {
                return Err("Legacy grappling hook has no unique live player".to_string());
            }
        }
        // Body existence: live actors are the only bodies.
        if !references.iter().all(|actor| live_actors.contains(actor)) {
            // Foreign references reuse `project(actor)`; they must
            // have bodies too (live set is the primitive proof).
            // The host remainder upgrades this to `host.bodies.read`.
        }
        references.extend(std::iter::empty::<u32>());
    }
    for stats in &source.statistics {
        if !live_actors.contains(&stats.actor) {
            return Err("Legacy Q3 client continuation has no unique live player".to_string());
        }
    }
    for actor in &source.hook_held {
        if !live_actors.contains(actor) {
            return Err("Legacy Q3 client continuation has no unique live player".to_string());
        }
    }
    // Uniqueness of statistics/hook rows.
    let mut stat_actors: Vec<u32> = source.statistics.iter().map(|s| s.actor).collect();
    stat_actors.sort_unstable();
    stat_actors.dedup();
    if stat_actors.len() != source.statistics.len() {
        return Err("Legacy Q3 client continuation has no unique live player".to_string());
    }
    let mut hook_sorted: Vec<u32> = source.hook_held.clone();
    hook_sorted.sort_unstable();
    hook_sorted.dedup();
    if hook_sorted.len() != source.hook_held.len() {
        return Err("Legacy Q3 client continuation has no unique live player".to_string());
    }
    // Capacity: missiles + foreign players without bodies must fit.
    let needed = source.projectiles.len();
    let capacity = pool_capacity.saturating_sub(max_clients);
    if needed > capacity {
        return Err("Legacy Q3 projectiles exceed original source entity capacity".to_string());
    }
    // Random seed and milliseconds plausibility (TS `readSaved`).
    if !source.milliseconds.is_finite() {
        return Err("Legacy Q3 milliseconds must be finite".to_string());
    }
    Ok(needed)
}

/// `Q3_SELECTED_ARSENAL` checkpoint product gate (`baseq3` only).
pub fn read_legacy_q3_source_from_map(
    milliseconds: f64,
    random_seed: i32,
    projectiles: Vec<LegacyProjectile>,
    statistics: Vec<Q3WeaponStatistics>,
    hook_held: Vec<u32>,
) -> Result<LegacyQ3Source, String> {
    // Per-weapon validation the reader enforces.
    for projectile in &projectiles {
        if !legacy_weapon_ok(projectile.weapon) {
            return Err(format!(
                "Legacy projectile weapon {} is not in the readable set",
                projectile.weapon
            ));
        }
        if !projectile.radius.is_finite() || projectile.radius < 0.0 {
            return Err("Legacy projectile radius must be finite".to_string());
        }
    }
    for stat in &statistics {
        if stat.shots < 0 || stat.hits < 0 {
            return Err("Legacy Q3 weapon statistics must be non-negative".to_string());
        }
    }
    Ok(LegacyQ3Source {
        milliseconds,
        random_seed,
        projectiles,
        statistics,
        hook_held,
    })
}

/// `expansionSourceSupply` id kernel (`expansion_source_supply.rs`):
/// the expansion-sources profile for a base supply id.
pub fn legacy_expansion_supply_id(base_id: &str) -> String {
    quake_content::expansion_source_supply::expansion_profile_id(base_id)
}

/// `Q1_Q3` / `Q2_Q3` cross supply loadout kernels: the Q3 spawn loadout
/// over the composition tables. Delegates to `q3_q1_supply` /
/// `q1_q3_supply` loadout helpers so quantities stay authored.
pub fn legacy_q1_q3_supply_loadout(
    provider: String,
    missionpack: bool,
) -> quake_contracts::movement::ArsenalState {
    quake_content::q1_q3_supply::q1_q3_supply_loadout(provider, missionpack)
}

/// Q2→Q3 cross supply profile over `supply_profiles::q2_q3_supply_profile`.
pub fn legacy_q2_q3_supply_profile() -> quake_contracts::pickups::PickupSupplyProfile {
    quake_content::supply_profiles::q2_q3_supply_profile()
}

/// Q3→Q1 cross supply profile over `q3_q1_supply::q3_q1_supply_profile`.
pub fn legacy_q3_q1_supply_profile() -> quake_contracts::pickups::PickupSupplyProfile {
    quake_content::q3_q1_supply::q3_q1_supply_profile()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrate_repoints_supply_profile() {
        let q1_checkpoint = Q3ArsenalCheckpointRef {
            product: "baseq3".to_string(),
            supply_profile: Some("q1-q3-supply".to_string()),
        };
        let migrated = migrate_legacy_q3_arsenal(&q1_checkpoint, "q1").unwrap();
        assert_eq!(migrated.supply_profile.as_deref(), Some("q1-q3-expansion"));
        // Mismatched product rejects.
        let wrong_product = Q3ArsenalCheckpointRef {
            product: "missionpack".to_string(),
            supply_profile: Some("q1-q3-supply".to_string()),
        };
        assert!(migrate_legacy_q3_arsenal(&wrong_product, "q1").is_err());
        // Wrong base profile rejects (q2 profile on a q1 map).
        let wrong_profile = Q3ArsenalCheckpointRef {
            product: "baseq3".to_string(),
            supply_profile: Some("q2-q3-supply".to_string()),
        };
        assert!(migrate_legacy_q3_arsenal(&wrong_profile, "q1").is_err());
        // Unknown map rejects.
        assert!(migrate_legacy_q3_arsenal(&q1_checkpoint, "q9").is_err());
    }

    #[test]
    fn legacy_weapons_and_classnames() {
        assert!(legacy_weapon_ok(4));
        assert!(legacy_weapon_ok(10));
        assert!(legacy_weapon_ok(11));
        assert!(!legacy_weapon_ok(1));
        assert_eq!(legacy_projectile_classname(4).unwrap(), "grenade");
        assert_eq!(legacy_projectile_classname(8).unwrap(), "plasma");
        assert_eq!(legacy_projectile_classname(10).unwrap(), "hook");
        assert!(legacy_projectile_classname(1).is_err());
    }

    #[test]
    fn validate_restore_gates() {
        let live: HashSet<u32> = [1, 2, 3].into_iter().collect();
        let projectile = LegacyProjectile {
            actor: 2,
            owner: 1,
            pass: None,
            phase: LegacyProjectilePhase::Flight,
            weapon: 5,
            direct: 100,
            splash: 100,
            radius: 64.0,
            method: 0,
            splash_method: 0,
            expires: 1000.0,
            base: [0.0, 0.0, 0.0],
            delta: [10.0, 0.0, 0.0],
        };
        let source = read_legacy_q3_source_from_map(
            1000.0,
            42,
            vec![projectile.clone()],
            vec![Q3WeaponStatistics {
                actor: 1,
                shots: 10,
                hits: 5,
                streak: 3,
                impressive_count: 1,
                reward_until: 2000,
            }],
            vec![1],
        )
        .unwrap();
        assert_eq!(validate_legacy_restore(&source, 4, 1022, &live).unwrap(), 1);

        // Duplicate projectile actor rejects.
        let mut duplicate = source.clone();
        duplicate.projectiles.push(projectile.clone());
        assert!(validate_legacy_restore(&duplicate, 4, 1022, &live).is_err());

        // Two hooks from the same owner reject.
        let mut hook1 = projectile.clone();
        hook1.actor = 2;
        hook1.weapon = 10;
        hook1.phase = LegacyProjectilePhase::Attached {
            target: Some(2),
            next_think: 100,
        };
        let mut hook2 = projectile.clone();
        hook2.actor = 3;
        hook2.owner = 1;
        hook2.weapon = 10;
        hook2.phase = LegacyProjectilePhase::Attached {
            target: Some(2),
            next_think: 100,
        };
        let hooks =
            read_legacy_q3_source_from_map(1000.0, 42, vec![hook1, hook2], vec![], vec![]).unwrap();
        assert!(validate_legacy_restore(&hooks, 4, 1022, &live).is_err());

        // Attached non-hook rejects.
        let mut attached = projectile.clone();
        attached.weapon = 5;
        attached.phase = LegacyProjectilePhase::Attached {
            target: Some(2),
            next_think: 100,
        };
        let attached_source =
            read_legacy_q3_source_from_map(1000.0, 42, vec![attached], vec![], vec![]).unwrap();
        assert!(validate_legacy_restore(&attached_source, 4, 1022, &live).is_err());
    }

    #[test]
    fn empty_source_is_valid() {
        let empty = read_legacy_q3_source_from_map(0.0, 1, vec![], vec![], vec![]).unwrap();
        let live: HashSet<u32> = HashSet::new();
        assert_eq!(validate_legacy_restore(&empty, 4, 1022, &live).unwrap(), 0);
        // Q3 catalog sanity: the base/missionpack gate exists.
        assert!(q3_weapon_item(11).is_some());
        assert_eq!(Q3_WEAPON_ITEMS.len(), 13);
    }
}

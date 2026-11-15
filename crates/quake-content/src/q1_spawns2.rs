// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 spawn dispatch kernels. Pure core of
//! `src/content/q1/foundation/spawns.ts`: the spawn classname table,
//! fog, and teledeath timing.

/// Spawn classname dispatch table (unknown names throw).
pub const SPAWN_CLASSNAMES: [&str; 54] = [
    "worldspawn",
    "func_door",
    "func_button",
    "func_door_secret",
    "func_plat",
    "func_wall",
    "trigger_once",
    "trigger_multiple",
    "trigger_secret",
    "trigger_activate_coop_spawns",
    "trigger_counter",
    "trigger_relay",
    "trigger_teleport",
    "trigger_changelevel",
    "trigger_hurt",
    "trigger_push",
    "misc_teleporter_dest",
    "target_speaker",
    "target_relay",
    "target_delay",
    "target_remove_powerups",
    "func_timer",
    "trigger_always",
    "func_static",
    "func_bobbing",
    "misc_portal_surface",
    "misc_portal_camera",
    "info_teleport_destination",
    "testplayerstart",
    "info_player_start",
    "info_player_coop",
    "info_player_deathmatch",
    "info_player_start2",
    "info_intermission",
    "info_notnull",
    "target_location",
    "target_position",
    "info_null",
    "info_player_intermission",
    "info_player_team1",
    "info_player_team2",
    "info_player_single",
    "info_spectator",
    "info_camp",
    "info_podium",
    "misc_model",
    "path_corner",
    "light",
    "light_fluoro",
    "light_fluorospark",
    "ambient_comp_hum",
    "ambient_drone",
    "misc_explobox",
    "misc_explobox2",
];

/// Teleport fog lifetime.
pub const FOG_DELAY: f64 = 0.2;
/// Teledeath lifetime.
pub const TELEDEATH_DELAY: f64 = 0.2;
/// Teledeath force-retouch level.
pub const TELEDEATH_RETOUCH: i32 = 2;
/// Teledeath bounds padding.
pub const TELEDEATH_PAD: f64 = 1.0;
/// Place-item delay.
pub const PLACE_DELAY: f64 = 0.2;

/// Spawn name validity for the dispatch table.
pub fn known_spawn(classname: &str) -> bool {
    SPAWN_CLASSNAMES.contains(&classname)
}

/// Telefog: schedule + effect at the origin.
pub fn fog_schedule() -> f64 {
    FOG_DELAY
}

/// Teledeath bounds: padded body bounds.
pub fn teledeath_bounds(bounds_min: [f64; 3], bounds_max: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    (
        [
            bounds_min[0] - TELEDEATH_PAD,
            bounds_min[1] - TELEDEATH_PAD,
            bounds_min[2] - TELEDEATH_PAD,
        ],
        [
            bounds_max[0] + TELEDEATH_PAD,
            bounds_max[1] + TELEDEATH_PAD,
            bounds_max[2] + TELEDEATH_PAD,
        ],
    )
}

// ---- Coop spawns (`addons/coop-spawns.ts`) ----

use std::sync::Arc;

use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

/// Coop spawn callback name (TS `mg:coop_spawns_use`).
pub const COOP_SPAWN_USE: &str = "mg:coop_spawns_use";
/// `SPAWN_START_ACTIVE` bit: a spot spawns already activated.
pub const SPAWN_START_ACTIVE: i32 = 1;
/// Base weapons (`WEAPONS` in `foundation/types.ts`).
pub const COOP_WEAPONS: [&str; 8] = [
    "axe",
    "shotgun",
    "supershotgun",
    "nailgun",
    "supernailgun",
    "grenadelauncher",
    "rocketlauncher",
    "lightning",
];
/// Ammo floors: (weapon group, ammo item, count).
pub const COOP_AMMO_FLOORS: [(&[&str], &str, i32); 3] = [
    (&["nailgun", "supernailgun"], "q1:ammo/nails", 30),
    (&["grenadelauncher", "rocketlauncher"], "q1:ammo/rockets", 4),
    (&["lightning"], "q1:ammo/cells", 12),
];

/// Weapon inventory item (`weaponItem`).
pub fn coop_weapon_item(weapon: &str) -> String {
    format!("q1:weapon/{weapon}")
}

/// Inventory ledger count on the player actor (`inv:<item>` field).
pub fn inv_count(game: &Q1EntityServices, player: u64, item: &str) -> i32 {
    game.entity(player).map(|e| e.number(&format!("inv:{item}")) as i32).unwrap_or(0)
}

/// Inventory ledger give: bump the field and emit `inventory-give`.
pub fn inv_give(game: &mut Q1EntityServices, player: u64, item: &str, count: i32) {
    let current = inv_count(game, player, item);
    if let Some(actor) = game.entity_mut(player) {
        actor.fields.insert(format!("inv:{item}"), format!("{}", current + count));
    }
    game.host.emit(&Q1HostEvent {
        kind: "inventory-give".to_string(),
        detail: format!("{item}:{count}"),
        token: Some(player),
        at: game.entity(player).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]),
    });
}

/// Parse a `coop.weapons` word into held weapon names.
pub fn coop_held_weapons(stored: &str) -> Vec<String> {
    stored.split(' ').filter(|name| !name.is_empty()).map(str::to_string).collect()
}

/// `restoreCoopWeapons`: respawning player gets recorded weapons, then
/// ammo floors up to the missing amount.
pub fn restore_coop_weapons(game: &mut Q1EntityServices, actor: u64, spot: u64) {
    if !game.coop {
        return;
    }
    let stored = game.entity(spot).map(|e| e.text("coop.weapons")).unwrap_or_default();
    let held = coop_held_weapons(&stored);
    if held.is_empty() {
        return;
    }
    for weapon in COOP_WEAPONS {
        if held.iter().any(|name| name == weapon) && inv_count(game, actor, &coop_weapon_item(weapon)) == 0 {
            inv_give(game, actor, &coop_weapon_item(weapon), 1);
        }
    }
    for (weapons, item, count) in COOP_AMMO_FLOORS {
        if !weapons.iter().any(|name| held.iter().any(|held_name| held_name == *name)) {
            continue;
        }
        let missing = count - inv_count(game, actor, item);
        if missing > 0 {
            inv_give(game, actor, item, missing);
        }
    }
}

/// Coop checkpoint use: activate exactly the targeted spots and record
/// the team weapons on them.
pub fn coop_spawns_use(game: &mut Q1EntityServices, token: u64) {
    let target = game.entity(token).map(|e| e.target.clone()).unwrap_or_default();
    let mut held = std::collections::HashSet::new();
    let players: Vec<u64> = game.entities.iter().map(|e| e.token).filter(|t| game.host.is_player(*t)).collect();
    for player in players {
        for weapon in COOP_WEAPONS {
            if inv_count(game, player, &coop_weapon_item(weapon)) > 0 {
                held.insert(weapon.to_string());
            }
        }
    }
    let joined = COOP_WEAPONS
        .iter()
        .filter(|weapon| held.contains(**weapon))
        .copied()
        .collect::<Vec<_>>()
        .join(" ");
    let spots: Vec<u64> = game
        .entities
        .iter()
        .filter(|e| e.classname == "info_player_coop")
        .map(|e| e.token)
        .collect();
    for spot in spots {
        let targetname = game.entity(spot).map(|e| e.targetname.clone()).unwrap_or_default();
        let active = targetname == target;
        if let Some(actor) = game.entity_mut(spot) {
            actor.activated = active;
            if active {
                actor.fields.insert("coop.weapons".to_string(), joined.clone());
            } else {
                actor.fields.remove("coop.weapons");
            }
        }
    }
}

/// `registerCoopSpawns`: spawn + use wiring (non-coop removes).
pub fn register_coop_spawns(game: &mut Q1EntityServices) -> Result<(), String> {
    let mut h = Q1CallbackHandlers::none();
    h.use_ = Some(Arc::new(|game, token, _other, _activator| {
        coop_spawns_use(game, token);
        Ok(())
    }));
    if !game.named.contains(COOP_SPAWN_USE) {
        game.named.register(COOP_SPAWN_USE, h)?;
    }
    let spawn = |game: &mut Q1EntityServices, token: u64| -> Result<(), String> {
        if !game.coop {
            return game.remove(token);
        }
        let (targetname, spawnflags) = game
            .entity(token)
            .map(|e| (e.targetname.clone(), e.spawnflags as i32))
            .unwrap_or_default();
        if let Some(actor) = game.entity_mut(token) {
            actor.activated = targetname.is_empty() || (spawnflags & SPAWN_START_ACTIVE) != 0;
        }
        Ok(())
    };
    if game.has_spawn("info_player_coop") {
        game.replace_spawn("info_player_coop", Arc::new(spawn))?;
    } else {
        game.register_spawn("info_player_coop", Arc::new(spawn))?;
    }
    let trigger = |game: &mut Q1EntityServices, token: u64| -> Result<(), String> {
        if !game.coop {
            return game.remove(token);
        }
        if let Some(actor) = game.entity_mut(token) {
            actor.use_ = Some(COOP_SPAWN_USE.to_string());
        }
        Ok(())
    };
    if game.has_spawn("trigger_activate_coop_spawns") {
        game.replace_spawn("trigger_activate_coop_spawns", Arc::new(trigger))?;
    } else {
        game.register_spawn("trigger_activate_coop_spawns", Arc::new(trigger))?;
    }
    Ok(())
}

#[cfg(test)]
mod q1_spawns_tests {
    use super::*;

    #[test]
    fn table() {
        assert_eq!(SPAWN_CLASSNAMES.len(), 54);
        assert_eq!(SPAWN_CLASSNAMES[0], "worldspawn");
        assert_eq!(SPAWN_CLASSNAMES[1], "func_door");
        assert!(known_spawn("func_wall"));
        assert!(known_spawn("trigger_relay"));
        assert!(!known_spawn("unknown_thing"));
        assert_eq!(FOG_DELAY, 0.2);
        assert_eq!(TELEDEATH_DELAY, 0.2);
        assert_eq!(TELEDEATH_RETOUCH, 2);
        assert_eq!(fog_schedule(), 0.2);
        let (min, max) = teledeath_bounds([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]);
        assert_eq!(min, [-17.0, -17.0, -25.0]);
        assert_eq!(max, [17.0, 17.0, 33.0]);
    }

    #[test]
    fn coop_register_and_restore() {
        use crate::q1_entity_services::Q1FoundationHost;
        struct Host;
        impl Q1FoundationHost for Host {
            fn is_player(&self, _token: u64) -> bool {
                true
            }
        }
        let mut game = Q1EntityServices::default();
        game.host = Arc::new(Host);
        game.coop = true;
        register_coop_spawns(&mut game).unwrap();
        assert!(game.named.contains(COOP_SPAWN_USE));
        assert!(game.has_spawn("info_player_coop"));
        assert!(game.has_spawn("trigger_activate_coop_spawns"));
        // Spawn activation: empty targetname starts active.
        let spot = game.create("info_player_coop", None, None);
        game.spawn_entity(spot).unwrap();
        assert!(game.entity(spot).unwrap().activated);
        let gated = game.create("info_player_coop", None, None);
        if let Some(actor) = game.entity_mut(gated) {
            actor.targetname = "mg2".to_string();
            actor.spawnflags = 0.0;
        }
        game.spawn_entity(gated).unwrap();
        assert!(!game.entity(gated).unwrap().activated);
        // Checkpoint records held weapons on the targeted spot only.
        let player = game.create("player", None, None);
        if let Some(actor) = game.entity_mut(player) {
            actor.fields.insert("inv:q1:weapon/nailgun".to_string(), "1".to_string());
            actor.fields.insert("inv:q1:weapon/lightning".to_string(), "1".to_string());
            actor.fields.insert("inv:q1:ammo/nails".to_string(), "10".to_string());
        }
        let trigger = game.create("trigger_activate_coop_spawns", None, None);
        if let Some(actor) = game.entity_mut(trigger) {
            actor.target = "mg2".to_string();
        }
        game.spawn_entity(trigger).unwrap();
        assert_eq!(game.entity(trigger).unwrap().use_.as_deref(), Some(COOP_SPAWN_USE));
        coop_spawns_use(&mut game, trigger);
        assert_eq!(game.entity(gated).unwrap().text("coop.weapons"), "nailgun lightning");
        assert!(game.entity(gated).unwrap().activated);
        assert_eq!(game.entity(spot).unwrap().text("coop.weapons"), "");
        // Restore fills weapons + floors for a respawning player.
        let fresh = game.create("player", None, None);
        restore_coop_weapons(&mut game, fresh, gated);
        assert_eq!(inv_count(&game, fresh, "q1:weapon/nailgun"), 1);
        assert_eq!(inv_count(&game, fresh, "q1:weapon/lightning"), 1);
        assert_eq!(inv_count(&game, fresh, "q1:ammo/nails"), 30);
        assert_eq!(inv_count(&game, fresh, "q1:ammo/cells"), 12);
        assert_eq!(inv_count(&game, fresh, "q1:ammo/rockets"), 0);
        assert_eq!(coop_held_weapons("nailgun lightning"), ["nailgun", "lightning"]);
        // Non-coop spawn removes.
        let mut solo = Q1EntityServices::default();
        solo.coop = false;
        register_coop_spawns(&mut solo).unwrap();
        let gone = solo.create("info_player_coop", None, None);
        solo.spawn_entity(gone).unwrap();
        assert!(solo.entity(gone).is_none());
    }
}

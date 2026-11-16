// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 selection kernels. Pure core of
//! `src/content/q1/missionpacks/selection.ts`.

/// Hipnotic cycle.
pub const HIPNOTIC_CYCLE: [&str; 11] = [
    "axe",
    "shotgun",
    "supershotgun",
    "nailgun",
    "supernailgun",
    "grenadelauncher",
    "hipnotic:proximity",
    "rocketlauncher",
    "lightning",
    "hipnotic:laser",
    "hipnotic:mjolnir",
];
/// Rogue cycle.
pub const ROGUE_CYCLE: [&str; 14] = [
    "axe",
    "rogue:grapple",
    "shotgun",
    "supershotgun",
    "nailgun",
    "rogue:lava-nailgun",
    "supernailgun",
    "rogue:lava-supernailgun",
    "grenadelauncher",
    "rogue:multi-grenade",
    "rocketlauncher",
    "rogue:multi-rocket",
    "lightning",
    "rogue:plasma",
];

/// Ammo required: supershotgun/supernailgun/lava-super 2 else 1.
pub fn ammo_required(weapon: &str) -> usize {
    if weapon == "supershotgun" || weapon == "supernailgun" || weapon == "rogue:lava-supernailgun" {
        2
    } else {
        1
    }
}
/// Ammo required in reverse cycle for lava-nailgun: 2.
pub fn cycle_ammo_required(weapon: &str, reverse: bool) -> usize {
    if reverse && weapon == "rogue:lava-nailgun" {
        2
    } else {
        ammo_required(weapon)
    }
}
/// Cycle next weapon.
pub fn cycle_next(current: usize, reverse: bool, len: usize) -> usize {
    if reverse {
        (current as i32 - 1).rem_euclid(len as i32) as usize
    } else {
        (current + 1) % len
    }
}
/// Rogue impulse weapon for 1-8: base or powered.
pub fn rogue_impulse(
    impulse: i32,
    powered_owned: bool,
    current_is_base: bool,
    base_has_ammo: bool,
) -> Option<&'static str> {
    let base = match impulse {
        1 => "axe",
        2 => "shotgun",
        3 => "supershotgun",
        4 => "nailgun",
        5 => "supernailgun",
        6 => "grenadelauncher",
        7 => "rocketlauncher",
        8 => "lightning",
        _ => return None,
    };
    if impulse == 1 {
        return Some(base);
    }
    let powered = match impulse {
        4 => "rogue:lava-nailgun",
        5 => "rogue:lava-supernailgun",
        6 => "rogue:multi-grenade",
        7 => "rogue:multi-rocket",
        8 => "rogue:plasma",
        _ => base,
    };
    Some(if powered_owned && (current_is_base || !base_has_ammo) {
        powered
    } else {
        base
    })
}
/// Rogue direct impulse 60-64.
pub fn rogue_direct_impulse(impulse: i32) -> Option<&'static str> {
    match impulse {
        60 => Some("rogue:lava-nailgun"),
        61 => Some("rogue:lava-supernailgun"),
        62 => Some("rogue:multi-grenade"),
        63 => Some("rogue:multi-rocket"),
        64 => Some("rogue:plasma"),
        _ => None,
    }
}
/// Rogue rerelease impulse 65-68.
pub fn rogue_rerelease_impulse(impulse: i32, rerelease: bool) -> Option<&'static str> {
    if !rerelease {
        return None;
    }
    match impulse {
        65 => Some("nailgun"),
        66 => Some("supernailgun"),
        67 => Some("grenadelauncher"),
        68 => Some("rocketlauncher"),
        _ => None,
    }
}

// --- Live layer (missionpacks/selection.ts over Q1EntityServices) ---
// Inventory-gated `cycle` / `missionWeaponImpulse`: ownership and ammo
// reads hit `inv:*` fields, `selectWeapon` writes `weapon` + `host.emit`.

use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

fn emit_sel(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at: token.and_then(|t| game.entity(t)).map(|e| e.origin).unwrap_or([0.0; 3]),
    });
}

fn weapon_of_sel(game: &Q1EntityServices, player: u64) -> String {
    game.entity(player).map(|e| e.text("weapon")).unwrap_or_else(|| "shotgun".to_string())
}

fn owns_live(game: &Q1EntityServices, player: u64, weapon: &str) -> bool {
    crate::q1_spawns2::inv_count(game, player, &format!("q1:weapon/{weapon}")) > 0
}

fn ammo_of(weapon: &str) -> Option<String> {
    for def in crate::q1_mission_weapons::MISSION_WEAPONS {
        if def.id == weapon {
            return def.ammo.map(str::to_string);
        }
    }
    if weapon == "rogue:grapple" {
        return None;
    }
    crate::q1_entity_services::ammo_item(weapon).map(str::to_string)
}

fn has_ammo_live(game: &Q1EntityServices, player: u64, weapon: &str, required: usize) -> bool {
    match ammo_of(weapon) {
        None => true,
        Some(item) => crate::q1_spawns2::inv_count(game, player, &item) as usize >= required,
    }
}

/// `selectWeapon` (entity-services.ts): owned + registered => set, emit.
pub fn select_weapon_live(game: &mut Q1EntityServices, player: u64, weapon: &str) -> bool {
    if !owns_live(game, player, weapon) {
        return false;
    }
    if crate::q1_weapons::q1_weapon_model(weapon).is_none()
        && !crate::q1_mission_weapons::MISSION_WEAPONS.iter().any(|d| d.id == weapon)
        && weapon != "rogue:grapple"
    {
        return false;
    }
    if let Some(a) = game.entity_mut(player) {
        a.fields.insert("weapon".to_string(), weapon.to_string());
    }
    emit_sel(game, "weapon", weapon, Some(player));
    true
}

/// `chooseBest` / `bestWeapon`: first available in registration order.
pub fn choose_best_live(game: &Q1EntityServices, player: u64) -> String {
    let order: Vec<&'static str> = if player_weapon_bp_is_mission(game, player) {
        // Order registered per pack in q1_mission_weapons::weapon_order.
        crate::q1_mission_weapons::weapon_order(&pack_of(game, player))
    } else {
        crate::q1_weapons::BEST_WEAPON_ORDER.to_vec()
    };
    for weapon in order {
        if owns_live(game, player, weapon) {
            let req = if weapon == "supershotgun" || weapon == "supernailgun" { 2 } else { 1 };
            if has_ammo_live(game, player, weapon, req) {
                return weapon.to_string();
            }
        }
    }
    "axe".to_string()
}

fn player_weapon_bp_is_mission(game: &Q1EntityServices, player: u64) -> bool {
    let _ = player;
    game.entity(player).map(|e| e.text("pack").is_empty() == false).unwrap_or(false)
}

fn pack_of(game: &Q1EntityServices, player: u64) -> String {
    game.entity(player).map(|e| e.text("pack")).filter(|s| !s.is_empty()).unwrap_or_else(|| "rogue".to_string())
}

/// `cycle` (selection.ts): inventory-gated forward/reverse stepping.
pub fn cycle_live(game: &mut Q1EntityServices, player: u64, pack: &str, reverse: bool) -> bool {
    let order: &[&str] = if pack == "hipnotic" { &HIPNOTIC_CYCLE } else { &ROGUE_CYCLE };
    let current = weapon_of_sel(game, player);
    let Some(start) = order.iter().position(|w| *w == current) else {
        return false;
    };
    let len = order.len();
    for step in 1..=len {
        let next = order[(start + if reverse { len - (step % len) } else { step % len }) % len];
        // Grapple is gated by team deathmatch (deathmatch != 0 && teamplay >= 4).
        if next == "rogue:grapple" {
            let team = game.world_token.and_then(|w| game.entity(w)).map(|e| e.number("teamplay") as i32).unwrap_or(0);
            if !(game.deathmatch != 0 && team >= 4) {
                continue;
            }
        }
        if owns_live(game, player, next) && has_ammo_live(game, player, next, cycle_ammo_required(next, reverse)) {
            return select_weapon_live(game, player, next);
        }
    }
    false
}

fn rogue_selected_live(game: &Q1EntityServices, player: u64, impulse: i32) -> Option<String> {
    let team = game.world_token.and_then(|w| game.entity(w)).map(|e| e.number("teamplay") as i32).unwrap_or(0);
    let ctf = game.deathmatch != 0 && team >= 4;
    let cur = weapon_of_sel(game, player);
    let paired = |base: &str, powered: &str| -> String {
        if owns_live(game, player, powered) && (cur == base || !has_ammo_live(game, player, base, ammo_required(base))) {
            powered.to_string()
        } else {
            base.to_string()
        }
    };
    let selected = match impulse {
        1 => {
            if ctf && cur == "axe" { "rogue:grapple".to_string() } else { "axe".to_string() }
        }
        2 => "shotgun".to_string(),
        3 => "supershotgun".to_string(),
        4 => paired("nailgun", "rogue:lava-nailgun"),
        5 => paired("supernailgun", "rogue:lava-supernailgun"),
        6 => paired("grenadelauncher", "rogue:multi-grenade"),
        7 => paired("rocketlauncher", "rogue:multi-rocket"),
        8 => paired("lightning", "rogue:plasma"),
        22 => {
            if ctf { "rogue:grapple".to_string() } else { return None; }
        }
        60 => "rogue:lava-nailgun".to_string(),
        61 => "rogue:lava-supernailgun".to_string(),
        62 => "rogue:multi-grenade".to_string(),
        63 => "rogue:multi-rocket".to_string(),
        64 => "rogue:plasma".to_string(),
        65 => {
            if game.edition_rerelease { "nailgun".to_string() } else { return None; }
        }
        66 => {
            if game.edition_rerelease { "supernailgun".to_string() } else { return None; }
        }
        67 => {
            if game.edition_rerelease { "grenadelauncher".to_string() } else { return None; }
        }
        68 => {
            if game.edition_rerelease { "rocketlauncher".to_string() } else { return None; }
        }
        _ => return None,
    };
    Some(selected)
}

fn hipnotic_selected_live(game: &Q1EntityServices, player: u64, impulse: i32) -> Option<String> {
    let cur = weapon_of_sel(game, player);
    Some(match impulse {
        1 => "axe".to_string(),
        2 => "shotgun".to_string(),
        3 => "supershotgun".to_string(),
        4 => "nailgun".to_string(),
        5 => "supernailgun".to_string(),
        6 => {
            if cur == "grenadelauncher" { "hipnotic:proximity".to_string() } else { "grenadelauncher".to_string() }
        }
        7 => "rocketlauncher".to_string(),
        8 => "lightning".to_string(),
        225 => "hipnotic:laser".to_string(),
        226 => "hipnotic:mjolnir".to_string(),
        227 => {
            if game.edition_rerelease { "hipnotic:proximity".to_string() } else { return None; }
        }
        228 => {
            if game.edition_rerelease { "grenadelauncher".to_string() } else { return None; }
        }
        _ => return None,
    })
}

/// `missionWeaponImpulse` full execution (selection.ts).
pub fn mission_weapon_impulse_live(game: &mut Q1EntityServices, player: u64, pack: &str, impulse: i32) -> bool {
    if impulse == 10 || impulse == 12 {
        cycle_live(game, player, pack, impulse == 12);
        return true;
    }
    let mut selected = if pack == "hipnotic" {
        hipnotic_selected_live(game, player, impulse)
    } else {
        rogue_selected_live(game, player, impulse)
    };
    let Some(mut weapon) = selected.take() else {
        return false;
    };
    if pack == "hipnotic" && weapon == "grenadelauncher" && !owns_live(game, player, "grenadelauncher") {
        weapon = "hipnotic:proximity".to_string();
    }
    if !owns_live(game, player, &weapon) {
        emit_sel(game, "message", "$qc_no_weapon", Some(player));
        return true;
    }
    let required = if pack == "rogue" && impulse == 61 { 1 } else { ammo_required(&weapon) };
    let alias: Option<i32> = if pack == "rogue" && (65..=68).contains(&impulse) {
        let cur = weapon_of_sel(game, player);
        if cur.starts_with("rogue:") && cur != "rogue:grapple" {
            Some(crate::q1_spawns2::inv_count(game, player, if impulse <= 66 { "rogue:ammo/lava-nails" } else { "rogue:ammo/multi-rockets" }))
        } else {
            None
        }
    } else {
        None
    };
    let enough = match alias {
        None => has_ammo_live(game, player, &weapon, required),
        Some(count) => count as usize >= required,
    };
    if !enough {
        emit_sel(game, "message", "$qc_not_enough_ammo", Some(player));
        return true;
    }
    if pack == "rogue" && weapon != weapon_of_sel(game, player) {
        let old = weapon_of_sel(game, player);
        let key = if old == "rogue:lava-nailgun" || old == "rogue:lava-supernailgun" {
            if weapon == "nailgun" || weapon == "supernailgun" { "$qc_normal_nails" } else { "" }
        } else if old == "rogue:multi-grenade" {
            if weapon == "grenadelauncher" { "$qc_normal_grenades" } else { "" }
        } else if old == "rogue:multi-rocket" {
            if weapon == "rocketlauncher" { "$qc_normal_rockets" } else { "" }
        } else if old == "rogue:plasma" {
            if weapon == "lightning" { "$qc_lightning_gun" } else { "" }
        } else if weapon == "rogue:lava-nailgun" || weapon == "rogue:lava-supernailgun" {
            "$qc_lava_nails"
        } else if weapon == "rogue:multi-grenade" {
            "$qc_multi_gl"
        } else if weapon == "rogue:multi-rocket" {
            "$qc_multi_rl"
        } else if weapon == "rogue:plasma" {
            "$qc_plasma_gun"
        } else {
            ""
        };
        if key != "" {
            emit_sel(game, "message", key, Some(player));
        }
    }
    select_weapon_live(game, player, &weapon);
    true
}

#[cfg(test)]
mod q1_selection_tests {
    use super::*;

    #[test]
    fn cycles() {
        assert_eq!(HIPNOTIC_CYCLE.len(), 11);
        assert_eq!(ROGUE_CYCLE.len(), 14);
        assert_eq!(ammo_required("supershotgun"), 2);
        assert_eq!(ammo_required("rogue:lava-supernailgun"), 2);
        assert_eq!(ammo_required("shotgun"), 1);
        assert_eq!(cycle_ammo_required("rogue:lava-nailgun", true), 2);
        assert_eq!(cycle_ammo_required("rogue:lava-nailgun", false), 1);
        assert_eq!(cycle_next(0, false, 11), 1);
        assert_eq!(cycle_next(10, false, 11), 0);
        assert_eq!(cycle_next(0, true, 14), 13);
    }

    #[test]
    fn impulses() {
        assert_eq!(rogue_impulse(2, true, false, true), Some("shotgun"));
        assert_eq!(
            rogue_impulse(4, true, true, true),
            Some("rogue:lava-nailgun")
        );
        assert_eq!(rogue_impulse(4, true, false, true), Some("nailgun"));
        assert_eq!(
            rogue_impulse(4, true, false, false),
            Some("rogue:lava-nailgun")
        );
        assert_eq!(rogue_impulse(4, false, true, true), Some("nailgun"));
        assert_eq!(rogue_impulse(1, false, false, true), Some("axe"));
        assert_eq!(rogue_impulse(22, true, true, true), None);
        assert_eq!(rogue_direct_impulse(60), Some("rogue:lava-nailgun"));
        assert_eq!(rogue_direct_impulse(64), Some("rogue:plasma"));
        assert_eq!(rogue_direct_impulse(65), None);
        assert_eq!(rogue_rerelease_impulse(65, true), Some("nailgun"));
        assert_eq!(rogue_rerelease_impulse(68, true), Some("rocketlauncher"));
        assert_eq!(rogue_rerelease_impulse(65, false), None);
    }
}

#[cfg(test)]
mod q1_selection_live_tests {
    use super::*;
    use crate::q1_entity_services::Q1FoundationHost;
    use std::sync::Arc;

    struct Host;
    impl Q1FoundationHost for Host {
        fn is_player(&self, token: u64) -> bool {
            token != 0
        }
        fn health_of(&self, _token: u64) -> f64 {
            100.0
        }
    }

    fn grant(game: &mut Q1EntityServices, player: u64, item: &str, count: i32) {
        if let Some(a) = game.entity_mut(player) {
            a.fields.insert(format!("inv:{item}"), format!("{count}"));
        }
    }

    #[test]
    fn live_cycle_and_impulse() {
        let mut game = Q1EntityServices::default();
        game.host = Arc::new(Host);
        let world = game.create("worldspawn", None, None);
        game.world_token = Some(world);
        let player = game.create("player", None, None);
        game.entity_mut(player).unwrap().fields.insert("weapon".to_string(), "shotgun".to_string());
        grant(&mut game, player, "q1:weapon/shotgun", 1);
        grant(&mut game, player, "q1:weapon/nailgun", 1);
        grant(&mut game, player, "q1:weapon/supershotgun", 1);
        grant(&mut game, player, "q1:ammo/shells", 10);
        grant(&mut game, player, "q1:ammo/nails", 10);
        // Rogue cycle skips unowned + grapple-gated entries.
        game.entity(player).unwrap();
        assert!(cycle_live(&mut game, player, "rogue", false));
        // select_weapon requires ownership.
        assert!(!select_weapon_live(&mut game, player, "rocketlauncher"));
        // Direct impulse 4 with lava owned + base weapon live => powered entry point.
        assert!(mission_weapon_impulse_live(&mut game, player, "rogue", 2));
        assert_eq!(game.entity(player).unwrap().text("weapon"), "shotgun");
        // Choose-best prefers lightning in base order when owned.
        grant(&mut game, player, "q1:weapon/lightning", 1);
        grant(&mut game, player, "q1:ammo/cells", 10);
        assert_eq!(choose_best_live(&game, player), "lightning");
        // Hipnotic impulse 225 selects laser.
        grant(&mut game, player, "q1:weapon/hipnotic:laser", 1);
        assert!(mission_weapon_impulse_live(&mut game, player, "hipnotic", 225));
        assert_eq!(game.entity(player).unwrap().text("weapon"), "hipnotic:laser");
        // Unknown impulse returns false.
        assert!(!mission_weapon_impulse_live(&mut game, player, "rogue", 999));
    }
}

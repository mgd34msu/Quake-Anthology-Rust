// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_addon_item_commands;` to lib.rs (orchestrator step).
//! MG3 item impulse commands (`src/content/q1/addons/items/commands.ts`
//! `handleMg3ItemImpulse` over `addons/context.ts` `Q1AddonContext`).
//!
//! The TS handler reads/writes the shared addon context: weapon/ammo
//! inventory (`game.host.inventory`), `game.player`, `game.weaponAmmo`,
//! `game.selectWeapon`, `game.message`, `game.options`, `game.host.combat`,
//! `context.services.{cvar, cheatArsenal}` and the MG3 upgrade helpers.
//! This crate has no inventory/combat host, so the pure impulse decisions
//! (routing, cycle order, restock tables) are ported exactly as free
//! functions, and the stateful handler runs against the [`Mg3ItemHost`]
//! trait seam. The orchestrator supplies the host; a `NullMg3ItemHost`
//! records events for tests.

use std::collections::HashMap;

use crate::q1_addon_context::Q1AddonContext;
use crate::q1_entity::f;

/// Binary32 grounding for capacity writes.
fn c32(x: f64) -> f64 {
    f(x)
}

/// MG3 weapon cycle order (melee first; TS `cycle` order).
pub const MG3_CYCLE_ORDER: [&str; 9] = [
    "melee",
    "shotgun",
    "supershotgun",
    "nailgun",
    "supernailgun",
    "grenadelauncher",
    "rocketlauncher",
    "lightning",
    "mg3:laser",
];

/// Restock ammo: `(item, count, capacity)`.
/// Mirrors `restock` (`count` helper): shells/nails/rockets/cells.
pub const RESTOCK_AMMO: [(&str, usize, usize); 4] = [
    ("q1:ammo/shells", 100, 100),
    ("q1:ammo/nails", 200, 200),
    ("q1:ammo/rockets", 100, 100),
    ("q1:ammo/cells", 200, 100),
];

/// Defaults reset (`impulse 100`): `(item, capacity)`.
pub const DEFAULTS_AMMO: [(&str, usize); 4] = [
    ("q1:ammo/shells", 100),
    ("q1:ammo/nails", 200),
    ("q1:ammo/rockets", 100),
    ("q1:ammo/cells", 100),
];

/// Base weapons granted by the `9`/`99` cheat branch (TS `WEAPONS` + laser).
pub const CHEAT_WEAPONS: [&str; 9] = [
    "axe",
    "shotgun",
    "supershotgun",
    "nailgun",
    "supernailgun",
    "grenadelauncher",
    "rocketlauncher",
    "lightning",
    "mg3:laser",
];

/// MG3 upgrade impulses 111-115.
pub const UPGRADE_IMPULSES: [(&str); 5] = ["health", "shells", "nails", "rockets", "cells"];

/// Bloody flags (`parm15` bits).
pub const MG3_BLOODY_SHOTGUN: i64 = 1;
pub const MG3_BLOODY_SUPER_SHOTGUN: i64 = 2;

/// Impulse handled by `handleMg3ItemImpulse` (for `mg3` only).
pub fn impulse_routed(impulse: i32) -> bool {
    impulse == 1
        || impulse == 225
        || impulse == 10
        || impulse == 12
        || impulse == 9
        || impulse == 99
        || impulse == 100
        || (111..=115).contains(&impulse)
        || impulse == 118
        || impulse == 122
        || impulse == 227
        || impulse == 228
}

/// Impulse category (for host dispatch).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImpulseKind {
    Select,
    Cycle,
    Cheat,
    Defaults,
    Upgrade,
    Mjolnir,
    InfiniteAmmo,
    Bloody,
    Other,
}

/// Classify an impulse.
pub fn impulse_kind(impulse: i32) -> ImpulseKind {
    match impulse {
        1 | 225 => ImpulseKind::Select,
        10 | 12 => ImpulseKind::Cycle,
        9 | 99 => ImpulseKind::Cheat,
        100 => ImpulseKind::Defaults,
        111..=115 => ImpulseKind::Upgrade,
        118 => ImpulseKind::Mjolnir,
        122 => ImpulseKind::InfiniteAmmo,
        227 | 228 => ImpulseKind::Bloody,
        _ => ImpulseKind::Other,
    }
}

/// Melee selection: Mjolnir when owned, else axe.
pub fn melee_weapon(owns_mjolnir: bool) -> &'static str {
    if owns_mjolnir {
        "mg3:mjolnir"
    } else {
        "axe"
    }
}

/// Ammo minimum for a weapon (0 = melee, else 1; supers 2).
pub fn ammo_minimum(weapon: &str) -> i32 {
    if weapon == "axe" || weapon == "mg3:mjolnir" {
        0
    } else if weapon == "supershotgun" || weapon == "supernailgun" {
        2
    } else {
        1
    }
}

/// Enough ammo for a weapon (melee always true; missing ammo item true).
pub fn enough_ammo(weapon: &str, ammo_item: Option<&str>, ammo_count: usize) -> bool {
    if weapon == "axe" || weapon == "mg3:mjolnir" {
        return true;
    }
    match ammo_item {
        None => true,
        Some(_) => (ammo_count as i32) >= ammo_minimum(weapon),
    }
}

/// Next weapon in the cycle (wrapping). `reverse` steps backwards.
/// Returns `None` for an unrecognized current weapon (TS native limit).
pub fn cycle_next(current: &str, reverse: bool, melee: &str) -> Option<&'static str> {
    let order: [&'static str; 9] = [
        match melee {
            "mg3:mjolnir" => "mg3:mjolnir",
            _ => "axe",
        },
        "shotgun",
        "supershotgun",
        "nailgun",
        "supernailgun",
        "grenadelauncher",
        "rocketlauncher",
        "lightning",
        "mg3:laser",
    ];
    let start = if current == "axe" || current == "mg3:mjolnir" {
        0
    } else {
        order
            .iter()
            .position(|&w| w == current)
            .unwrap_or(usize::MAX)
    };
    if start == usize::MAX {
        return None;
    }
    let step = if reverse { order.len() - 1 } else { 1 };
    Some(order[(start + step) % order.len()])
}

/// Upgrade type for an impulse in 111-115.
pub fn upgrade_for_impulse(impulse: i32) -> Option<&'static str> {
    UPGRADE_IMPULSES.get((impulse - 111) as usize).copied()
}

/// Bloody flag for an impulse (227 shotgun, 228 super).
pub fn bloody_flag(impulse: i32) -> Option<i64> {
    match impulse {
        227 => Some(MG3_BLOODY_SHOTGUN),
        228 => Some(MG3_BLOODY_SUPER_SHOTGUN),
        _ => None,
    }
}

/// Bloody weapon name for an impulse.
pub fn bloody_name(impulse: i32) -> Option<&'static str> {
    match impulse {
        227 => Some("shotgun"),
        228 => Some("Super Shotgun"),
        _ => None,
    }
}

// ---- Stateful handler over a host seam ----

/// Host seam for the MG3 item impulse handler (TS `Q1AddonContext` fields
/// without a token home). The orchestrator wires the real inventory,
/// player, weapon, options and services.
pub trait Mg3ItemHost {
    /// Current weapon of the player.
    fn current_weapon(&self) -> String;
    /// Whether the player owns a weapon item.
    fn owns_weapon(&self, weapon: &str) -> bool;
    /// Ammo item for a weapon (`game.weaponAmmo`).
    fn weapon_ammo(&self, weapon: &str) -> Option<String>;
    /// Ammo count for an item.
    fn ammo_count(&self, item: &str) -> usize;
    /// Set an inventory count/capacity (`host.inventory.configure`).
    fn configure(&mut self, item: &str, count: usize, capacity: Option<usize>);
    /// Select a weapon (`game.selectWeapon`); true on success.
    fn select(&mut self, weapon: &str) -> bool;
    /// Player message (`game.message`).
    fn message(&mut self, text: &str, center: bool);
    /// Deathmatch / coop options.
    fn deathmatch(&self) -> i32;
    fn coop(&self) -> bool;
    /// Cvar read (`context.services.cvar`).
    fn cvar(&self, name: &str) -> f64;
    /// Cheat arsenal grant; true when the host already handled it.
    fn cheat_arsenal(&mut self, grant: &str) -> bool;
    /// Set health (`host.combat.setHealth`).
    fn set_health(&mut self, health: f64);
    /// Inventory capacity (`setMg3InventoryCapacity`).
    fn set_capacity(&mut self, item: &str, capacity: usize);
    /// Upgrade grant (`giveNextMg3Upgrade`); unknown types are ignored.
    fn give_upgrade(&mut self, upgrade: &str);
    /// Developer message (`ImpulseCommands` dev text).
    fn developer_message(&mut self, text: &str);
    /// Player word read (`playerNumber`).
    fn player_number(&self, name: &str) -> f64;
    /// Player word write (`setPlayerNumber`).
    fn set_player_number(&mut self, name: &str, value: f64);
}

/// Handle one MG3 impulse. Returns whether the source command was handled.
/// Mirrors `handleMg3ItemImpulse`; `program` must be `"mg3"`.
pub fn handle_mg3_item_impulse<H: Mg3ItemHost>(
    ctx: &mut Q1AddonContext,
    host: &mut H,
    _actor: u64,
    impulse: i32,
    developer_message: &mut dyn FnMut(&str),
) -> bool {
    if ctx.program != "mg3" {
        return false;
    }
    match impulse_kind(impulse) {
        ImpulseKind::Select => {
            let weapon = if impulse == 1 {
                melee_weapon(host.owns_weapon("mg3:mjolnir"))
            } else {
                "mg3:laser"
            };
            if !host.owns_weapon(weapon) {
                host.message("$qc_no_weapon", false);
            } else {
                let ammo = host.weapon_ammo(weapon);
                let count = ammo.as_ref().map(|item| host.ammo_count(item)).unwrap_or(0);
                if !enough_ammo(weapon, ammo.as_deref(), count) {
                    host.message("$qc_not_enough_ammo", false);
                } else {
                    host.select(weapon);
                }
            }
            true
        }
        ImpulseKind::Cycle => {
            let reverse = impulse == 12;
            let melee = melee_weapon(host.owns_weapon("mg3:mjolnir"));
            let current = host.current_weapon();
            // TS walks up to ten attempts in the ten-entry order.
            let mut now = current.clone();
            for _ in 0..10 {
                let Some(next) = cycle_next(&now, reverse, melee) else {
                    break;
                };
                let ammo = host.weapon_ammo(next);
                let count = ammo.as_ref().map(|item| host.ammo_count(item)).unwrap_or(0);
                if enough_ammo(next, ammo.as_deref(), count) && host.select(next) {
                    break;
                }
                now = next.to_string();
            }
            true
        }
        ImpulseKind::Cheat => {
            if (host.deathmatch() != 0 || host.coop()) && host.cvar("sv_cheats") == 0.0 {
                return true;
            }
            restock(host);
            let selected = host.cheat_arsenal("weapons");
            if !selected {
                for weapon in CHEAT_WEAPONS {
                    let item = crate::q1_types::weapon_item(weapon);
                    host.configure(&item, 1, Some(1));
                }
            }
            if impulse != 99 {
                host.configure("q1:key/silver", 1, Some(1));
                host.configure("q1:key/gold", 1, Some(1));
            }
            if !selected {
                host.select("rocketlauncher");
            }
            true
        }
        ImpulseKind::Defaults => {
            developer_message("Resetting to defaults\n");
            host.set_health(100.0);
            for (item, capacity) in DEFAULTS_AMMO {
                host.set_capacity(item, capacity);
                let count = host.ammo_count(item);
                host.configure(item, count, Some(capacity));
            }
            true
        }
        ImpulseKind::Upgrade => {
            if let Some(upgrade) = upgrade_for_impulse(impulse) {
                host.give_upgrade(upgrade);
            }
            true
        }
        ImpulseKind::Mjolnir => {
            let item = crate::q1_types::weapon_item("mg3:mjolnir");
            host.configure(&item, 1, Some(1));
            true
        }
        ImpulseKind::InfiniteAmmo => {
            developer_message("$m_inf_ammo");
            let enabled = host.player_number("infiniteammo") == 0.0;
            host.set_player_number("infiniteammo", if enabled { 1.0 } else { 0.0 });
            if enabled {
                restock(host);
            }
            true
        }
        ImpulseKind::Bloody => {
            let flag = bloody_flag(impulse).unwrap_or(0);
            let flags = host.player_number("parm15") as i64;
            let enabled = (flags & flag) == 0;
            host.set_player_number("parm15", (flags ^ flag) as f64);
            if let Some(name) = bloody_name(impulse) {
                developer_message(&format!(
                    "{} 'bloody {}' upgrade\n",
                    if enabled { "activated" } else { "deactivated" },
                    name
                ));
            }
            true
        }
        ImpulseKind::Other => false,
    }
}

fn restock<H: Mg3ItemHost>(host: &mut H) {
    if host.cheat_arsenal("ammo") {
        return;
    }
    for (item, count, capacity) in RESTOCK_AMMO {
        host.configure(item, count, Some(capacity));
    }
}

/// Null host for tests: records inventory/configure/select/message events.
#[derive(Clone, Debug, Default)]
pub struct NullMg3ItemHost {
    pub inventory: HashMap<String, (usize, usize)>,
    pub weapons: Vec<String>,
    pub messages: Vec<(String, bool)>,
    pub developer: Vec<String>,
    pub health: f64,
    pub capacities: HashMap<String, usize>,
    pub upgrades: Vec<String>,
    pub words: HashMap<String, f64>,
    pub current: String,
    pub owned: Vec<String>,
    pub ammo_counts: HashMap<String, usize>,
    pub deathmatch: i32,
    pub coop: bool,
    pub cvars: HashMap<String, f64>,
}

impl Mg3ItemHost for NullMg3ItemHost {
    fn current_weapon(&self) -> String {
        self.current.clone()
    }
    fn owns_weapon(&self, weapon: &str) -> bool {
        self.owned.iter().any(|w| w == weapon)
    }
    fn weapon_ammo(&self, weapon: &str) -> Option<String> {
        crate::q1_entity_services::ammo_item(weapon).map(str::to_string)
    }
    fn ammo_count(&self, item: &str) -> usize {
        self.ammo_counts.get(item).copied().unwrap_or(0)
    }
    fn configure(&mut self, item: &str, count: usize, capacity: Option<usize>) {
        let cap = capacity.unwrap_or(usize::MAX);
        self.inventory
            .insert(item.to_string(), (c32(count as f64) as usize, cap));
        self.ammo_counts.insert(item.to_string(), count);
    }
    fn select(&mut self, weapon: &str) -> bool {
        self.current = weapon.to_string();
        self.weapons.push(weapon.to_string());
        true
    }
    fn message(&mut self, text: &str, center: bool) {
        self.messages.push((text.to_string(), center));
    }
    fn deathmatch(&self) -> i32 {
        self.deathmatch
    }
    fn coop(&self) -> bool {
        self.coop
    }
    fn cvar(&self, name: &str) -> f64 {
        self.cvars.get(name).copied().unwrap_or(0.0)
    }
    fn cheat_arsenal(&mut self, _grant: &str) -> bool {
        false
    }
    fn set_health(&mut self, health: f64) {
        self.health = health;
    }
    fn set_capacity(&mut self, item: &str, capacity: usize) {
        self.capacities.insert(item.to_string(), capacity);
    }
    fn give_upgrade(&mut self, upgrade: &str) {
        self.upgrades.push(upgrade.to_string());
    }
    fn developer_message(&mut self, text: &str) {
        self.developer.push(text.to_string());
    }
    fn player_number(&self, name: &str) -> f64 {
        self.words.get(name).copied().unwrap_or(0.0)
    }
    fn set_player_number(&mut self, name: &str, value: f64) {
        self.words.insert(name.to_string(), c32(value));
    }
}

// --- Live layer (addons/items/commands.ts over Q1EntityServices) ---
// `Mg3ItemHost` over actor fields + `host.emit`; trait decisions stay in
// `handle_mg3_item_impulse`, this wires it to real actors.

use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

pub struct LiveMg3ItemHost<'a> {
    pub game: &'a mut Q1EntityServices,
    pub player: u64,
    pub cvars: std::collections::HashMap<String, f64>,
}

impl<'a> LiveMg3ItemHost<'a> {
    pub fn new(game: &'a mut Q1EntityServices, player: u64) -> Self {
        Self { game, player, cvars: std::collections::HashMap::new() }
    }
    fn emit(&self, kind: &str, detail: &str) {
        self.game.host.emit(&Q1HostEvent {
            kind: kind.to_string(),
            detail: detail.to_string(),
            token: Some(self.player),
            at: self.game.entity(self.player).map(|e| e.origin).unwrap_or([0.0; 3]),
        });
    }
}

impl<'a> Mg3ItemHost for LiveMg3ItemHost<'a> {
    fn current_weapon(&self) -> String {
        self.game.entity(self.player).map(|e| e.text("weapon")).unwrap_or_else(|| "shotgun".to_string())
    }
    fn owns_weapon(&self, weapon: &str) -> bool {
        crate::q1_spawns2::inv_count(self.game, self.player, &crate::q1_types::weapon_item(weapon)) > 0
    }
    fn weapon_ammo(&self, weapon: &str) -> Option<String> {
        for def in crate::q1_mission_weapons::MISSION_WEAPONS {
            if def.id == weapon {
                return def.ammo.map(str::to_string);
            }
        }
        if weapon == "mg3:laser" || weapon == "mg3:mjolnir" {
            return Some("q1:ammo/cells".to_string());
        }
        crate::q1_entity_services::ammo_item(weapon).map(str::to_string)
    }
    fn ammo_count(&self, item: &str) -> usize {
        crate::q1_spawns2::inv_count(self.game, self.player, item) as usize
    }
    fn configure(&mut self, item: &str, count: usize, capacity: Option<usize>) {
        let cap = capacity.unwrap_or(100);
        if let Some(a) = self.game.entity_mut(self.player) {
            a.fields.insert(format!("inv:{item}"), format!("{count}"));
            a.fields.insert(format!("cap:{item}"), format!("{cap}"));
        }
        self.emit("inventory-configure", &format!("{item}:{count}:{cap}"));
    }
    fn select(&mut self, weapon: &str) -> bool {
        crate::q1_selection::select_weapon_live(self.game, self.player, weapon)
    }
    fn message(&mut self, text: &str, center: bool) {
        self.emit(if center { "message-center" } else { "message" }, text);
    }
    fn deathmatch(&self) -> i32 {
        self.game.deathmatch
    }
    fn coop(&self) -> bool {
        self.game.coop
    }
    fn cvar(&self, name: &str) -> f64 {
        self.cvars.get(name).copied().unwrap_or(0.0)
    }
    fn cheat_arsenal(&mut self, _grant: &str) -> bool {
        false
    }
    fn set_health(&mut self, health: f64) {
        self.emit("combat-set-health", &format!("{health}"));
    }
    fn set_capacity(&mut self, item: &str, capacity: usize) {
        if let Some(a) = self.game.entity_mut(self.player) {
            a.fields.insert(format!("cap:{item}"), format!("{capacity}"));
        }
        self.emit("inventory-capacity", &format!("{item}:{capacity}"));
    }
    fn give_upgrade(&mut self, upgrade: &str) {
        self.emit("mg3-upgrade", upgrade);
    }
    fn developer_message(&mut self, text: &str) {
        self.emit("developer-message", text);
    }
    fn player_number(&self, name: &str) -> f64 {
        self.game.entity(self.player).map(|e| e.number(name)).unwrap_or(0.0)
    }
    fn set_player_number(&mut self, name: &str, value: f64) {
        if let Some(a) = self.game.entity_mut(self.player) {
            a.fields.insert(name.to_string(), format!("{}", c32(value)));
        }
    }
}

/// Live `handleMg3ItemImpulse` over actors.
pub fn handle_mg3_impulse_live(game: &mut Q1EntityServices, ctx: &mut Q1AddonContext, player: u64, impulse: i32) -> bool {
    let mut buf: Vec<String> = Vec::new();
    let handled = {
        let mut host = LiveMg3ItemHost::new(game, player);
        let mut dev = |text: &str| buf.push(text.to_string());
        handle_mg3_item_impulse(ctx, &mut host, player, impulse, &mut dev)
    };
    for text in buf {
        game.host.emit(&Q1HostEvent { kind: "developer-message".to_string(), detail: text, token: Some(player), at: [0.0; 3] });
    }
    handled
}

#[cfg(test)]
mod q1_addon_item_commands_tests {
    use super::*;

    #[test]
    fn impulses() {
        assert!(impulse_routed(1));
        assert!(impulse_routed(225));
        assert!(impulse_routed(10));
        assert!(impulse_routed(12));
        assert!(impulse_routed(9));
        assert!(impulse_routed(99));
        assert!(impulse_routed(100));
        assert!(impulse_routed(111));
        assert!(impulse_routed(115));
        assert!(impulse_routed(118));
        assert!(impulse_routed(122));
        assert!(impulse_routed(227));
        assert!(!impulse_routed(116));
        assert!(!impulse_routed(0));
        assert_eq!(impulse_kind(225), ImpulseKind::Select);
        assert_eq!(impulse_kind(12), ImpulseKind::Cycle);
        assert_eq!(impulse_kind(100), ImpulseKind::Defaults);
        assert_eq!(impulse_kind(111), ImpulseKind::Upgrade);
        assert_eq!(impulse_kind(999), ImpulseKind::Other);
        assert_eq!(melee_weapon(true), "mg3:mjolnir");
        assert_eq!(melee_weapon(false), "axe");
        assert_eq!(ammo_minimum("supershotgun"), 2);
        assert_eq!(ammo_minimum("shotgun"), 1);
        assert_eq!(ammo_minimum("axe"), 0);
        assert!(enough_ammo("axe", None, 0));
        assert!(enough_ammo("shotgun", None, 0));
        assert!(!enough_ammo("shotgun", Some("q1:ammo/shells"), 0));
        assert!(enough_ammo("shotgun", Some("q1:ammo/shells"), 1));
        assert_eq!(cycle_next("axe", false, "axe"), Some("shotgun"));
        assert_eq!(cycle_next("axe", true, "axe"), Some("mg3:laser"));
        assert_eq!(cycle_next("bogus", false, "axe"), None);
        assert_eq!(upgrade_for_impulse(111), Some("health"));
        assert_eq!(upgrade_for_impulse(115), Some("cells"));
        assert_eq!(upgrade_for_impulse(116), None);
        assert_eq!(bloody_flag(227), Some(1));
        assert_eq!(bloody_flag(228), Some(2));
        assert_eq!(RESTOCK_AMMO.len(), 4);
        assert_eq!(DEFAULTS_AMMO.len(), 4);
        assert_eq!(MG3_CYCLE_ORDER.len(), 9);
    }

    #[test]
    fn defaults_branch() {
        let mut ctx = Q1AddonContext::new("mg3").unwrap();
        let mut host = NullMg3ItemHost {
            current: "shotgun".to_string(),
            owned: vec!["shotgun".to_string()],
            ..Default::default()
        };
        let mut dev = Vec::new();
        let handled = handle_mg3_item_impulse(&mut ctx, &mut host, 1, 100, &mut |t| {
            dev.push(t.to_string())
        });
        assert!(handled);
        assert_eq!(host.health, 100.0);
        assert_eq!(dev, vec!["Resetting to defaults\n"]);
        assert_eq!(host.capacities.get("q1:ammo/shells"), Some(&100));
    }

    #[test]
    fn bloody_toggle() {
        let mut ctx = Q1AddonContext::new("mg3").unwrap();
        let mut host = NullMg3ItemHost::default();
        let mut dev = Vec::new();
        assert!(handle_mg3_item_impulse(
            &mut ctx,
            &mut host,
            1,
            227,
            &mut |t| dev.push(t.to_string())
        ));
        assert_eq!(host.words.get("parm15"), Some(&1.0));
        assert!(handle_mg3_item_impulse(
            &mut ctx,
            &mut host,
            1,
            227,
            &mut |t| dev.push(t.to_string())
        ));
        assert_eq!(host.words.get("parm15"), Some(&0.0));
    }

    #[test]
    fn program_gate() {
        let mut ctx = Q1AddonContext::new("mg1").unwrap();
        let mut host = NullMg3ItemHost::default();
        let mut dev = Vec::new();
        assert!(!handle_mg3_item_impulse(
            &mut ctx,
            &mut host,
            1,
            100,
            &mut |t| dev.push(t.to_string())
        ));
    }
}

#[cfg(test)]
mod q1_addon_item_live_tests {
    use super::*;
    use crate::q1_entity_services::Q1FoundationHost;
    use std::sync::Arc;

    struct Host;
    impl Q1FoundationHost for Host {
        fn is_player(&self, _token: u64) -> bool {
            true
        }
    }

    #[test]
    fn live_mg3_defaults_over_actors() {
        let mut game = Q1EntityServices::default();
        game.host = Arc::new(Host);
        let player = game.create("player", None, None);
        game.entity_mut(player).unwrap().fields.insert("weapon".to_string(), "shotgun".to_string());
        game.entity_mut(player).unwrap().fields.insert("inv:q1:weapon/shotgun".to_string(), "1".to_string());
        let mut ctx = Q1AddonContext::new("mg3").unwrap();
        assert!(handle_mg3_impulse_live(&mut game, &mut ctx, player, 100));
        assert_eq!(game.entity(player).unwrap().text("cap:q1:ammo/shells"), "100");
    }
}

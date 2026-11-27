// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 travel construction.
//! Pure core of `newQ1Travel` in
//! `src/content/q1/base/travel.ts` (`client.qc`
//! `SetNewParms`/`SetChangeParms`/`DecodeLevelParms`): the starting
//! inventory and health. Capture/decode/admit need entity services
//! and stay host-side.

/// Q1 base weapons in progression order.
pub const WEAPONS: &[&str] = &[
    "axe",
    "shotgun",
    "supershotgun",
    "nailgun",
    "supernailgun",
    "grenadelauncher",
    "rocketlauncher",
    "lightning",
];

/// Starting inventory entry: (item, count, capacity).
#[derive(Clone, Debug, PartialEq)]
pub struct TravelEntry {
    pub item: String,
    pub count: i64,
    pub capacity: i64,
}

/// Travel state (`Q1TravelState` without extensions).
#[derive(Clone, Debug, PartialEq)]
pub struct TravelState {
    pub health: f64,
    pub max_health: f64,
    pub inventory: Vec<TravelEntry>,
    pub weapon: &'static str,
}

/// Temporaries cleared on every travel.
pub const TEMPORARY_ITEMS: &[&str] = &[
    "q1:key/silver",
    "q1:key/gold",
    "q1:powerup/quad",
    "q1:powerup/invulnerability",
    "q1:powerup/invisibility",
    "q1:powerup/suit",
];

/// `captureQ1Travel` inventory mapping: temporaries reset, shells floor 25.
pub fn capture_inventory(inventory: &[TravelEntry]) -> Vec<TravelEntry> {
    inventory
        .iter()
        .map(|entry| {
            if TEMPORARY_ITEMS.contains(&entry.item.as_str()) {
                TravelEntry {
                    count: 0,
                    ..entry.clone()
                }
            } else if entry.item == "q1:ammo/shells" {
                TravelEntry {
                    count: entry.count.max(25),
                    ..entry.clone()
                }
            } else {
                entry.clone()
            }
        })
        .collect()
}

/// `captureQ1Travel` health: half of max clamped under max.
pub fn travel_health(health: f64, max_health: f64) -> f64 {
    (max_health / 2.0).max(health.min(max_health))
}

/// Mission pack weapons inventory for `packInventory` (hipnotic/rogue):
/// mission weapon slots plus rogue ammo/artifact and the grapple.
pub fn pack_inventory(pack: &str, deathmatch: i64, teamplay: i64) -> Vec<TravelEntry> {
    let mut inventory: Vec<TravelEntry> = crate::q1_mission_weapons::MISSION_WEAPONS
        .iter()
        .filter(|weapon| weapon.id.starts_with(&format!("{pack}:")))
        .map(|weapon| TravelEntry {
            item: format!("q1:weapon/{}", weapon.id),
            count: 0,
            capacity: 1,
        })
        .collect();
    if pack == "rogue" {
        inventory.extend([
            TravelEntry {
                item: "rogue:ammo/lava-nails".into(),
                count: 0,
                capacity: 200,
            },
            TravelEntry {
                item: "rogue:ammo/multi-rockets".into(),
                count: 0,
                capacity: 100,
            },
            TravelEntry {
                item: "rogue:ammo/plasma".into(),
                count: 0,
                capacity: 100,
            },
            TravelEntry {
                item: "rogue:artifact/vengeance".into(),
                count: 0,
                capacity: 1,
            },
            TravelEntry {
                item: "q1:weapon/grapple".into(),
                count: if deathmatch != 0 && teamplay >= 4 {
                    1
                } else {
                    0
                },
                capacity: 1,
            },
        ]);
    }
    inventory
}

/// `newMissionPackTravel`: base travel plus pack inventory; rogue team deathmatch
/// starts with green armor (50, 0.3). Armor is modeled as a flag here.
pub fn new_mission_pack_travel(
    edition: &str,
    skill: i64,
    deathmatch: i64,
    pack: &str,
    teamplay: i64,
) -> (TravelState, bool) {
    let mut state = new_q1_travel(edition, skill, deathmatch);
    let rogue_armor = pack == "rogue" && deathmatch != 0 && teamplay >= 4;
    state
        .inventory
        .extend(pack_inventory(pack, deathmatch, teamplay));
    (state, rogue_armor)
}

/// `decodeMissionPackTravel` result: `None` keeps state; `Some(true)` resets;
/// `Some(false)` downgrades a rogue grapple weapon to axe.
pub fn decode_mission_pack_reset(
    pack: &str,
    map_name: &str,
    server_flags: i64,
    deathmatch: i64,
) -> bool {
    (pack == "hipnotic" && ["start", "hip1m1", "hip2m1", "hip3m1"].contains(&map_name))
        || (pack == "rogue"
            && ((server_flags != 0 && map_name == "start")
                || (deathmatch == 0 && map_name == "r2m1")))
}

/// Rogue grapple downgrade (team < 4): weapon becomes axe.
pub fn decode_mission_pack_grapple_downgrade(pack: &str, weapon: &str, teamplay: i64) -> bool {
    pack == "rogue" && weapon == "rogue:grapple" && teamplay < 4
}

/// `newQ1AddonTravel` (mg3, non-deathmatch): health 50 and reduced ammo caps.
pub fn new_q1_addon_travel(state: TravelState) -> TravelState {
    TravelState {
        health: 50.0,
        max_health: 50.0,
        inventory: state
            .inventory
            .iter()
            .map(|entry| {
                let capacity = match entry.item.as_str() {
                    "q1:ammo/shells" => 50,
                    "q1:ammo/nails" => 100,
                    "q1:ammo/rockets" => 20,
                    _ => entry.capacity,
                };
                TravelEntry {
                    capacity,
                    ..entry.clone()
                }
            })
            .collect(),
        ..state
    }
}

/// `decodeQ1AddonTravel` reset gate (mg3 boss2 nightmare aside).
pub fn decode_q1_addon_reset(map_name: &str, world_type: i64, program: &str, horde: i64) -> bool {
    map_name == "start" || world_type == 3 || (program != "mg3" && horde != 0)
}

/// `decodeQ1Travel`: episode rune (server flags) returning to start resets.
pub fn decode_reset(server_flags: i64, map_name: &str) -> bool {
    server_flags != 0 && map_name == "start"
}

/// `captureQ1Travel` reset gate: dead actors, or any deathmatch departure
/// when the policy resets (the default).
pub fn capture_reset_gate(health: f64, deathmatch: i64, reset_in_deathmatch: bool) -> bool {
    health <= 0.0 || (deathmatch != 0 && reset_in_deathmatch)
}

/// `captureQ1Travel` weapon fallback: the player's current weapon or shotgun.
pub fn capture_weapon_default(player_weapon: Option<&'static str>) -> &'static str {
    player_weapon.unwrap_or("shotgun")
}

/// `captureQ1Travel` max-health fallback: the player's value or 100.
pub fn capture_max_health_default(player_max_health: Option<f64>) -> f64 {
    player_max_health.unwrap_or(100.0)
}

/// `captureQ1Travel` pure state transform: a reset gate returns the fresh
/// travel state, otherwise health is half-clamped and the inventory is
/// filtered (temporaries cleared, shells floored at 25).
pub fn capture_travel(
    edition: &str,
    skill: i64,
    deathmatch: i64,
    health: f64,
    max_health: f64,
    inventory: &[TravelEntry],
    weapon: &'static str,
    reset_in_deathmatch: bool,
) -> TravelState {
    if capture_reset_gate(health, deathmatch, reset_in_deathmatch) {
        return new_q1_travel(edition, skill, deathmatch);
    }
    TravelState {
        health: travel_health(health, max_health),
        max_health,
        inventory: capture_inventory(inventory),
        weapon,
    }
}

/// `decodeQ1Travel` pure state transform: an episode-rune return to start
/// hands back the fresh travel state, otherwise the state is kept.
pub fn decode_travel(
    state: TravelState,
    server_flags: i64,
    map_name: &str,
    edition: &str,
    skill: i64,
    deathmatch: i64,
) -> TravelState {
    if decode_reset(server_flags, map_name) {
        new_q1_travel(edition, skill, deathmatch)
    } else {
        state
    }
}

/// `admitQ1Travel` admitted rotation: powerups cleared, rotation reset.
pub const ADMIT_MEGA_ROT_AT: i64 = -1;

/// `admitQ1Travel` inventory merge: a fresh actor takes the travel inventory
/// whole; an existing one is reconfigured entry by entry (replace or add).
pub fn admit_inventory(existing: &[TravelEntry], incoming: &[TravelEntry]) -> Vec<TravelEntry> {
    if existing.is_empty() {
        return incoming.to_vec();
    }
    let mut merged = existing.to_vec();
    for entry in incoming {
        if let Some(slot) = merged.iter_mut().find(|e| e.item == entry.item) {
            slot.count = entry.count;
            slot.capacity = entry.capacity;
        } else {
            merged.push(entry.clone());
        }
    }
    merged
}

/// `newQ1Travel`: axe+shotgun owned, shells 25, health 50 on
/// rerelease nightmare non-deathmatch, else 100.
pub fn new_q1_travel(edition: &str, skill: i64, deathmatch: i64) -> TravelState {
    let mut inventory: Vec<TravelEntry> = WEAPONS
        .iter()
        .map(|weapon| TravelEntry {
            item: format!("q1:weapon/{weapon}"),
            count: if *weapon == "axe" || *weapon == "shotgun" {
                1
            } else {
                0
            },
            capacity: 1,
        })
        .collect();
    inventory.extend([
        TravelEntry {
            item: "q1:ammo/shells".to_string(),
            count: 25,
            capacity: 100,
        },
        TravelEntry {
            item: "q1:ammo/nails".to_string(),
            count: 0,
            capacity: 200,
        },
        TravelEntry {
            item: "q1:ammo/rockets".to_string(),
            count: 0,
            capacity: 100,
        },
        TravelEntry {
            item: "q1:ammo/cells".to_string(),
            count: 0,
            capacity: 100,
        },
        TravelEntry {
            item: "q1:key/silver".to_string(),
            count: 0,
            capacity: 1,
        },
        TravelEntry {
            item: "q1:key/gold".to_string(),
            count: 0,
            capacity: 1,
        },
    ]);
    let health = if edition == "rerelease" && skill == 3 && deathmatch == 0 {
        50.0
    } else {
        100.0
    };
    TravelState {
        health,
        max_health: health,
        inventory,
        weapon: "shotgun",
    }
}

// --- Live layer (base/travel.ts + missionpacks/travel.ts) ---
// `Q1TravelState` extensions + `ArmorState` byte capture/restore and the
// live actor `admitQ1Travel`: health/armor/inventory/powerups/weapon are
// stored in actor `fields` + `host.emit`, extensions as byte blobs.

use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

fn emit_tv(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at: token
            .and_then(|t| game.entity(t))
            .map(|e| e.origin)
            .unwrap_or([0.0; 3]),
    });
}

/// One armor slot (`ArmorState` leg).
#[derive(Clone, Debug, PartialEq)]
pub struct ArmorSlot {
    pub kind: String,
    pub points: f64,
    pub absorption: f64,
    pub item: String,
}

/// Full armor state (regular + powered).
#[derive(Clone, Debug, PartialEq)]
pub struct ArmorState {
    pub regular: ArmorSlot,
    pub powered: ArmorSlot,
}

impl ArmorState {
    pub fn none() -> Self {
        Self {
            regular: ArmorSlot {
                kind: "none".to_string(),
                points: 0.0,
                absorption: 0.0,
                item: String::new(),
            },
            powered: ArmorSlot {
                kind: "none".to_string(),
                points: 0.0,
                absorption: 0.0,
                item: String::new(),
            },
        }
    }
    /// Rogue team-deathmatch green armor (50, 0.3).
    pub fn rogue_green() -> Self {
        Self {
            regular: ArmorSlot {
                kind: "q1".to_string(),
                points: 50.0,
                absorption: 0.3,
                item: "q1:armor/green".to_string(),
            },
            powered: ArmorSlot {
                kind: "none".to_string(),
                points: 0.0,
                absorption: 0.0,
                item: String::new(),
            },
        }
    }
    /// Byte capture: 4 lines per slot (kind, points, absorption, item).
    pub fn encode(&self) -> Vec<u8> {
        let slot =
            |s: &ArmorSlot| format!("{}|{:?}|{:?}|{}\n", s.kind, s.points, s.absorption, s.item);
        let text = format!("{}{}", slot(&self.regular), slot(&self.powered));
        text.into_bytes()
    }
    /// Byte restore (inverse of `encode`).
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let text =
            std::str::from_utf8(bytes).map_err(|_| "Invalid armor travel bytes".to_string())?;
        let mut lines = text.lines();
        let mut slots: Vec<ArmorSlot> = Vec::new();
        for _ in 0..2 {
            let Some(line) = lines.next() else {
                return Err("Invalid armor travel bytes".to_string());
            };
            let parts: Vec<&str> = line.split('|').collect();
            if parts.len() != 4 {
                return Err("Invalid armor travel bytes".to_string());
            }
            slots.push(ArmorSlot {
                kind: parts[0].to_string(),
                points: parts[1]
                    .parse()
                    .map_err(|_| "Invalid armor travel bytes".to_string())?,
                absorption: parts[2]
                    .parse()
                    .map_err(|_| "Invalid armor travel bytes".to_string())?,
                item: parts[3].to_string(),
            });
        }
        Ok(Self {
            regular: slots.remove(0),
            powered: slots.remove(0),
        })
    }
}

pub fn armor_from_actor(game: &Q1EntityServices, actor: u64) -> ArmorState {
    let e = game.entity(actor);
    let slot = |prefix: &str| ArmorSlot {
        kind: e
            .map(|a| a.text(&format!("armor:{prefix}:kind")))
            .unwrap_or_default()
            .if_empty_none(),
        points: e
            .map(|a| a.number(&format!("armor:{prefix}:points")))
            .unwrap_or(0.0),
        absorption: e
            .map(|a| a.number(&format!("armor:{prefix}:absorption")))
            .unwrap_or(0.0),
        item: e
            .map(|a| a.text(&format!("armor:{prefix}:item")))
            .unwrap_or_default(),
    };
    ArmorState {
        regular: slot("regular"),
        powered: slot("powered"),
    }
}

trait IfEmptyNone {
    fn if_empty_none(&self) -> String;
}
impl IfEmptyNone for String {
    fn if_empty_none(&self) -> String {
        if self.is_empty() {
            "none".to_string()
        } else {
            self.clone()
        }
    }
}

pub fn armor_to_actor(game: &mut Q1EntityServices, actor: u64, armor: &ArmorState) {
    if let Some(a) = game.entity_mut(actor) {
        for (prefix, s) in [("regular", &armor.regular), ("powered", &armor.powered)] {
            a.fields
                .insert(format!("armor:{prefix}:kind"), s.kind.clone());
            a.fields
                .insert(format!("armor:{prefix}:points"), format!("{}", s.points));
            a.fields.insert(
                format!("armor:{prefix}:absorption"),
                format!("{}", s.absorption),
            );
            a.fields
                .insert(format!("armor:{prefix}:item"), s.item.clone());
        }
    }
    emit_tv(
        game,
        "combat-set-armor",
        &format!("{}:{}", armor.regular.points, armor.powered.points),
        Some(actor),
    );
}

/// Live travel state: `Q1TravelState` with armor + extension blobs.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveTravelState {
    pub health: f64,
    pub max_health: f64,
    pub armor: ArmorState,
    pub inventory: Vec<TravelEntry>,
    pub weapon: String,
    pub extensions: Vec<(String, Vec<u8>)>,
}

/// `captureQ1TravelExtensions` live: per-extension byte capture from
/// actor fields. Extensions without a live owner yield no bytes.
pub fn capture_extensions_live(game: &Q1EntityServices, actor: u64) -> Vec<(String, Vec<u8>)> {
    let _ = game;
    let mut out = Vec::new();
    if let Some(e) = game.entity(actor) {
        for (k, v) in &e.fields {
            if let Some(id) = k.strip_prefix("travel:") {
                out.push((id.to_string(), v.as_bytes().to_vec()));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// `captureQ1Travel` live (base/travel.ts): dead/deathmatch resets.
pub fn capture_q1_travel_live(
    game: &Q1EntityServices,
    actor: u64,
    weapon: Option<String>,
    max_health: Option<f64>,
    reset_in_deathmatch: bool,
) -> LiveTravelState {
    let extensions = capture_extensions_live(game, actor);
    let health = game.host.health_of(actor);
    if health <= 0.0 || (game.deathmatch != 0 && reset_in_deathmatch) {
        let fresh = new_q1_travel(
            if game.edition_rerelease {
                "rerelease"
            } else {
                "classic"
            },
            game.skill as i64,
            game.deathmatch as i64,
        );
        return LiveTravelState {
            health: fresh.health,
            max_health: fresh.max_health,
            armor: ArmorState::none(),
            inventory: fresh.inventory,
            weapon: fresh.weapon.to_string(),
            extensions,
        };
    }
    let weapon = weapon
        .or_else(|| game.entity(actor).map(|e| e.text("weapon")))
        .filter(|w| !w.is_empty())
        .unwrap_or_else(|| "shotgun".to_string());
    let max_health = max_health
        .or_else(|| {
            game.entity(actor)
                .map(|e| e.number("maxHealth"))
                .filter(|v| *v > 0.0)
        })
        .unwrap_or(100.0);
    let mut inventory: Vec<TravelEntry> = Vec::new();
    for e in game.entities.iter() {
        let _ = e;
    }
    // Inventory lives in `inv:*` fields on the player actor.
    if let Some(p) = game.entity(actor) {
        for (k, v) in &p.fields {
            if let Some(item) = k.strip_prefix("inv:") {
                let count: i64 = v.parse().unwrap_or(0);
                inventory.push(TravelEntry {
                    item: item.to_string(),
                    count,
                    capacity: 100,
                });
            }
        }
    }
    inventory = capture_inventory(&inventory);
    LiveTravelState {
        health: travel_health(health, max_health),
        max_health,
        armor: armor_from_actor(game, actor),
        inventory,
        weapon,
        extensions,
    }
}

/// `decodeQ1Travel` live: episode-rune return to start resets.
pub fn decode_q1_travel_live(
    game: &Q1EntityServices,
    state: LiveTravelState,
    server_flags: i64,
) -> LiveTravelState {
    if decode_reset(server_flags, &game.map_name) {
        let fresh = new_q1_travel(
            if game.edition_rerelease {
                "rerelease"
            } else {
                "classic"
            },
            game.skill as i64,
            game.deathmatch as i64,
        );
        LiveTravelState {
            health: fresh.health,
            max_health: fresh.max_health,
            armor: ArmorState::none(),
            inventory: fresh.inventory,
            weapon: fresh.weapon.to_string(),
            extensions: state.extensions,
        }
    } else {
        state
    }
}

/// `admitQ1Travel` live: applies an existing actor (no alloc/reselect of
/// movement): health, armor, inventory reconfigure, powerup clear,
/// `megaRotAt`, weapon select, extension restore.
pub fn admit_q1_travel_live(
    game: &mut Q1EntityServices,
    actor: u64,
    state: &LiveTravelState,
) -> Result<(), String> {
    emit_tv(
        game,
        "combat-set-health",
        &format!("{}", state.health),
        Some(actor),
    );
    armor_to_actor(game, actor, &state.armor);
    if let Some(p) = game.entity_mut(actor) {
        p.fields
            .insert("maxHealth".to_string(), format!("{}", state.max_health));
        for entry in &state.inventory {
            p.fields
                .insert(format!("inv:{}", entry.item), format!("{}", entry.count));
        }
        for k in p
            .fields
            .keys()
            .filter(|k| k.starts_with("powerup:"))
            .cloned()
            .collect::<Vec<_>>()
        {
            p.fields.remove(&k);
        }
        p.fields
            .insert("powerups:clear".to_string(), "1".to_string());
    }
    if let Some(p) = game.entity_mut(actor) {
        p.fields
            .insert("megaRotAt".to_string(), ADMIT_MEGA_ROT_AT.to_string());
    }
    crate::q1_selection::select_weapon_live(game, actor, &state.weapon);
    for (id, bytes) in &state.extensions {
        if let Some(p) = game.entity_mut(actor) {
            p.fields.insert(
                format!("travel:{id}"),
                String::from_utf8_lossy(bytes).to_string(),
            );
        }
        emit_tv(game, "travel-restore", id, Some(actor));
    }
    Ok(())
}

/// `newMissionPackTravel` live: base + pack inventory (+ rogue green armor).
pub fn new_mission_pack_travel_live(game: &Q1EntityServices, pack: &str) -> LiveTravelState {
    let team = game
        .world_token
        .and_then(|w| game.entity(w))
        .map(|e| e.number("teamplay") as i32)
        .unwrap_or(0);
    let (base, rogue_armor) = new_mission_pack_travel(
        if game.edition_rerelease {
            "rerelease"
        } else {
            "classic"
        },
        game.skill as i64,
        game.deathmatch as i64,
        pack,
        team as i64,
    );
    LiveTravelState {
        health: base.health,
        max_health: base.max_health,
        armor: if rogue_armor {
            ArmorState::rogue_green()
        } else {
            ArmorState::none()
        },
        inventory: base.inventory,
        weapon: base.weapon.to_string(),
        extensions: Vec::new(),
    }
}

/// `captureMissionPackTravel` live (missionpacks/travel.ts).
pub fn capture_mission_pack_travel_live(
    game: &Q1EntityServices,
    actor: u64,
    pack: &str,
) -> LiveTravelState {
    if game.host.health_of(actor) <= 0.0
        || (game.edition_rerelease && game.deathmatch != 0)
        || (pack == "rogue"
            && game
                .world_token
                .and_then(|w| game.entity(w))
                .map(|e| e.number("teamplay") as i32)
                .unwrap_or(0)
                >= 4)
    {
        let mut fresh = new_mission_pack_travel_live(game, pack);
        fresh.extensions = capture_extensions_live(game, actor);
        return fresh;
    }
    let weapon = game
        .entity(actor)
        .map(|e| e.text("weapon"))
        .filter(|w| !w.is_empty());
    let max_health = game
        .entity(actor)
        .map(|e| e.number("maxHealth"))
        .filter(|v| *v > 0.0);
    // TS: classic pins maxHealth 100 and never resets in deathmatch;
    // rerelease keeps the player's max and resets in deathmatch.
    if game.edition_rerelease {
        capture_q1_travel_live(game, actor, weapon, max_health, true)
    } else {
        capture_q1_travel_live(game, actor, weapon, Some(100.0), false)
    }
}

/// `decodeMissionPackTravel` live.
pub fn decode_mission_pack_travel_live(
    game: &Q1EntityServices,
    state: LiveTravelState,
    server_flags: i64,
    pack: &str,
) -> LiveTravelState {
    if decode_mission_pack_reset(pack, &game.map_name, server_flags, game.deathmatch as i64) {
        return new_mission_pack_travel_live(game, pack);
    }
    let team = game
        .world_token
        .and_then(|w| game.entity(w))
        .map(|e| e.number("teamplay") as i32)
        .unwrap_or(0);
    if decode_mission_pack_grapple_downgrade(pack, &state.weapon, team as i64) {
        let mut state = state;
        state.weapon = "axe".to_string();
        state
    } else {
        state
    }
}

/// `admitMissionPackTravel` live: pack inventory merge + `admitQ1Travel` + gravity.
pub fn admit_mission_pack_travel_live(
    game: &mut Q1EntityServices,
    actor: u64,
    state: &LiveTravelState,
    pack: &str,
) -> Result<(), String> {
    let team = game
        .world_token
        .and_then(|w| game.entity(w))
        .map(|e| e.number("teamplay") as i32)
        .unwrap_or(0);
    let pack_inv = pack_inventory(pack, game.deathmatch as i64, team as i64);
    let supplied: std::collections::HashSet<String> =
        state.inventory.iter().map(|e| e.item.clone()).collect();
    let mut merged: Vec<TravelEntry> = pack_inv
        .into_iter()
        .filter(|e| !supplied.contains(&e.item))
        .collect();
    merged.extend(state.inventory.clone());
    let mut merged_state = state.clone();
    merged_state.inventory = merged;
    admit_q1_travel_live(game, actor, &merged_state)?;
    emit_tv(game, "gravity", "1", Some(actor));
    Ok(())
}

// ---- Addon travel (`addons/travel.ts`: captureQ1AddonTravel / decode / admit) ----
//
// Ports `newQ1AddonTravel` / `captureQ1AddonTravel` / `decodeQ1AddonTravel` /
// `admitQ1AddonTravel` including the Bloody Nightmare unlock (campaign flag
// writes on `boss2` + skill 3 for mg3). Pure transforms reuse
// `new_q1_addon_travel` / `decode_q1_addon_reset`; the live wrappers read the
// deathmatch/worldType/horde cvar from `Q1EntityServices` and persist
// `campaign_flags` on the worldspawn actor.

use crate::q1_addon_commands::{BLOODY_ACTIVE, BLOODY_DISCOVERED};

fn addon_campaign_flags(game: &Q1EntityServices) -> i32 {
    game.world_token
        .and_then(|w| game.entity(w))
        .map(|e| e.number("campaign_flags") as i32)
        .unwrap_or(0)
}

fn addon_set_campaign_flags(game: &mut Q1EntityServices, flags: i32) {
    if let Some(world) = game.world_token {
        if let Some(actor) = game.entity_mut(world) {
            actor
                .fields
                .insert("campaign_flags".to_string(), format!("{}", flags as f64));
        }
    }
}

fn addon_world_type(game: &Q1EntityServices) -> i64 {
    game.world_token
        .and_then(|w| game.entity(w))
        .map(|e| e.number("worldtype") as i64)
        .unwrap_or(0)
}

fn addon_horde_cvar(game: &Q1EntityServices) -> i64 {
    game.world_token
        .and_then(|w| game.entity(w))
        .map(|e| e.number("horde") as i64)
        .unwrap_or(0)
}

/// `newQ1AddonTravel` live (pure mg3 discount + caps).
pub fn new_q1_addon_travel_live(game: &Q1EntityServices) -> LiveTravelState {
    let base = new_q1_travel(
        if game.edition_rerelease {
            "rerelease"
        } else {
            "classic"
        },
        game.skill as i64,
        game.deathmatch as i64,
    );
    if game.deathmatch != 0 {
        let mut inventory = base.inventory;
        for entry in &mut inventory {
            if entry.item == "q1:ammo/cells" {
                entry.capacity = 200;
            }
        }
        return LiveTravelState {
            health: base.health,
            max_health: base.max_health,
            armor: ArmorState::none(),
            inventory,
            weapon: base.weapon.to_string(),
            extensions: Vec::new(),
        };
    }
    // mg3 discount: health 50 + reduced caps (pure helper).
    let discounted = new_q1_addon_travel(crate::q1_travel::TravelState {
        health: base.health,
        max_health: base.max_health,
        inventory: base.inventory,
        weapon: "shotgun",
    });
    LiveTravelState {
        health: discounted.health,
        max_health: discounted.max_health,
        armor: ArmorState::none(),
        inventory: discounted.inventory,
        weapon: discounted.weapon.to_string(),
        extensions: Vec::new(),
    }
}

/// `captureQ1AddonTravel` live (`addons/travel.ts`).
pub fn capture_q1_addon_travel_live(
    game: &Q1EntityServices,
    actor: u64,
    program: &str,
) -> LiveTravelState {
    let mut state = capture_q1_travel_live(game, actor, None, None, true);
    let final_travel = game
        .world_token
        .and_then(|w| game.entity(w))
        .map(|e| e.number("mg3.finalNewGameTravel") as i32)
        .unwrap_or(0);
    if program == "mg3" && final_travel == 1 {
        state.health = 50.0;
        state.max_health = 50.0;
        return state;
    }
    let dead = game.host.health_of(actor) <= 0.0;
    let world_type = addon_world_type(game);
    if dead || game.deathmatch != 0 || world_type == 3 {
        let mut fresh = new_q1_addon_travel_live(game);
        fresh.extensions = state.extensions;
        return fresh;
    }
    if program == "mg3" {
        let raw_health = game.host.health_of(actor);
        let max_health = state.max_health;
        let half = (max_health * 0.5).floor();
        state.health = raw_health.min(max_health).max(half);
    }
    state
}

/// `decodeQ1AddonTravel` live: Bloody Nightmare unlock on `boss2` + skill 3,
/// clear when `skill != 3`, strip weapons when `skill == 3` retaining
/// Axe, Shotgun, Mjolnir (if owned), and Super Shotgun (if `BLOODY_SSG`),
/// then the reset gate.
pub fn decode_q1_addon_travel_live(
    game: &mut Q1EntityServices,
    program: &str,
    mut state: LiveTravelState,
) -> LiveTravelState {
    if program == "mg3" && game.map_name == "boss2" && game.skill == 3 {
        let prev = addon_campaign_flags(game);
        addon_set_campaign_flags(game, prev | BLOODY_ACTIVE | BLOODY_DISCOVERED);
    }
    let world_type = addon_world_type(game);
    let horde = addon_horde_cvar(game);
    if decode_q1_addon_reset(&game.map_name, world_type, program, horde) {
        let mut fresh = new_q1_addon_travel_live(game);
        fresh.extensions = state.extensions;
        state = fresh;
    }
    if program == "mg3" {
        let flags = addon_campaign_flags(game);
        if (flags & BLOODY_ACTIVE) != 0 {
            if game.skill != 3 {
                addon_set_campaign_flags(game, flags & !BLOODY_ACTIVE);
            } else {
                let bloody_ssg = state.extensions.iter().any(|(k, v)| {
                    if k == "parm15" {
                        std::str::from_utf8(v)
                            .ok()
                            .and_then(|s| s.trim().parse::<f64>().ok())
                            .map(|n| (n as i32 & crate::q1_weapons2::BLOODY_SSG_BIT) != 0)
                            .unwrap_or(false)
                    } else {
                        false
                    }
                }) || game.entities.iter().any(|e| {
                    game.host.is_player(e.token)
                        && ((e.number("parm15") as i32) & crate::q1_weapons2::BLOODY_SSG_BIT) != 0
                });
                let had_mjolnir = state.inventory.iter().any(|e| {
                    (e.item == "q1:weapon/mg3:mjolnir" || e.item == "mg3:mjolnir") && e.count > 0
                });
                for entry in &mut state.inventory {
                    if let Some(weapon_name) = entry.item.strip_prefix("q1:weapon/") {
                        let keep = match weapon_name {
                            "axe" | "shotgun" => true,
                            "mg3:mjolnir" => had_mjolnir,
                            "supershotgun" => bloody_ssg,
                            _ => false,
                        };
                        entry.count = if keep { 1 } else { 0 };
                    }
                }
                if bloody_ssg
                    && !state
                        .inventory
                        .iter()
                        .any(|e| e.item == "q1:weapon/supershotgun")
                {
                    state.inventory.push(TravelEntry {
                        item: "q1:weapon/supershotgun".to_string(),
                        count: 1,
                        capacity: 1,
                    });
                }
                if !matches!(state.weapon.as_str(), "axe" | "mg3:mjolnir" | "shotgun") {
                    state.weapon = "shotgun".to_string();
                }
            }
        }
    }
    state
}

/// `admitQ1AddonTravel` live: decode then admit through the shared inventory
/// path (TS `admitQ1Travel(game, actor, decode(...))`).
pub fn admit_q1_addon_travel_live(
    game: &mut Q1EntityServices,
    actor: u64,
    program: &str,
    state: LiveTravelState,
) -> Result<(), String> {
    let decoded = decode_q1_addon_travel_live(game, program, state);
    admit_q1_travel_live(game, actor, &decoded)
}

#[cfg(test)]
mod parity_tests {
    use super::*;

    #[test]
    fn mg3_bloody_nightmare_decode_strips_weapons_or_clears_when_skill_changes() {
        let mut game = Q1EntityServices::default();
        let world = game.create("worldspawn", None, None);
        game.world_token = Some(world);
        addon_set_campaign_flags(&mut game, BLOODY_ACTIVE | BLOODY_DISCOVERED);
        game.map_name = "map2".to_string();
        game.skill = 3;

        let state = LiveTravelState {
            health: 50.0,
            max_health: 50.0,
            armor: ArmorState::none(),
            inventory: vec![
                TravelEntry {
                    item: "q1:weapon/axe".into(),
                    count: 1,
                    capacity: 1,
                },
                TravelEntry {
                    item: "q1:weapon/shotgun".into(),
                    count: 1,
                    capacity: 1,
                },
                TravelEntry {
                    item: "q1:weapon/rocketlauncher".into(),
                    count: 1,
                    capacity: 1,
                },
                TravelEntry {
                    item: "q1:weapon/mg3:mjolnir".into(),
                    count: 1,
                    capacity: 1,
                },
            ],
            weapon: "rocketlauncher".to_string(),
            extensions: vec![("parm15".to_string(), b"2".to_vec())],
        };
        let decoded = decode_q1_addon_travel_live(&mut game, "mg3", state.clone());
        assert_eq!(decoded.weapon, "shotgun");
        assert!(decoded
            .inventory
            .iter()
            .any(|e| e.item == "q1:weapon/rocketlauncher" && e.count == 0));
        assert!(decoded
            .inventory
            .iter()
            .any(|e| e.item == "q1:weapon/mg3:mjolnir" && e.count == 1));
        assert!(decoded
            .inventory
            .iter()
            .any(|e| e.item == "q1:weapon/supershotgun" && e.count == 1));

        // Lowering skill clears BLOODY_ACTIVE.
        game.skill = 2;
        let _ = decode_q1_addon_travel_live(&mut game, "mg3", state);
        assert_eq!(addon_campaign_flags(&game) & BLOODY_ACTIVE, 0);

        // Deathmatch sets cells cap to 200.
        game.deathmatch = 1;
        let dm = new_q1_addon_travel_live(&game);
        assert!(dm
            .inventory
            .iter()
            .any(|e| e.item == "q1:ammo/cells" && e.capacity == 200));
    }
}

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
                TravelEntry { count: 0, ..entry.clone() }
            } else if entry.item == "q1:ammo/shells" {
                TravelEntry { count: entry.count.max(25), ..entry.clone() }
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
            TravelEntry { item: "rogue:ammo/lava-nails".into(), count: 0, capacity: 200 },
            TravelEntry { item: "rogue:ammo/multi-rockets".into(), count: 0, capacity: 100 },
            TravelEntry { item: "rogue:ammo/plasma".into(), count: 0, capacity: 100 },
            TravelEntry { item: "rogue:artifact/vengeance".into(), count: 0, capacity: 1 },
            TravelEntry {
                item: "q1:weapon/grapple".into(),
                count: if deathmatch != 0 && teamplay >= 4 { 1 } else { 0 },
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
    state.inventory.extend(pack_inventory(pack, deathmatch, teamplay));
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
                TravelEntry { capacity, ..entry.clone() }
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
            count: if *weapon == "axe" || *weapon == "shotgun" { 1 } else { 0 },
            capacity: 1,
        })
        .collect();
    inventory.extend([
        TravelEntry { item: "q1:ammo/shells".to_string(), count: 25, capacity: 100 },
        TravelEntry { item: "q1:ammo/nails".to_string(), count: 0, capacity: 200 },
        TravelEntry { item: "q1:ammo/rockets".to_string(), count: 0, capacity: 100 },
        TravelEntry { item: "q1:ammo/cells".to_string(), count: 0, capacity: 100 },
        TravelEntry { item: "q1:key/silver".to_string(), count: 0, capacity: 1 },
        TravelEntry { item: "q1:key/gold".to_string(), count: 0, capacity: 1 },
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

#[cfg(test)]
mod q1_travel_tests {
    use super::*;

    #[test]
    fn capture_rules() {
        let inventory = vec![
            TravelEntry { item: "q1:key/silver".to_string(), count: 1, capacity: 1 },
            TravelEntry { item: "q1:ammo/shells".to_string(), count: 10, capacity: 100 },
            TravelEntry { item: "q1:ammo/cells".to_string(), count: 30, capacity: 100 },
        ];
        let captured = capture_inventory(&inventory);
        assert_eq!(captured[0].count, 0);
        assert_eq!(captured[1].count, 25);
        assert_eq!(captured[2].count, 30);
        assert_eq!(travel_health(90.0, 100.0), 90.0);
        assert_eq!(travel_health(30.0, 100.0), 50.0);
        assert_eq!(travel_health(150.0, 100.0), 100.0);
        assert!(decode_reset(1, "start"));
        assert!(!decode_reset(0, "start"));
        assert!(!decode_reset(1, "e1m1"));
    }

    #[test]
    fn starting_loadout() {
        let state = new_q1_travel("classic", 2, 0);
        assert_eq!(state.health, 100.0);
        assert_eq!(state.weapon, "shotgun");
        assert_eq!(state.inventory.len(), 14);
        assert_eq!(state.inventory[0].count, 1);
        assert_eq!(state.inventory[2].count, 0);
        assert_eq!(state.inventory[8].count, 25);
        assert_eq!(state.inventory[9].capacity, 200);
    }

    #[test]
    fn mission_pack_travel() {
        let (hip, hip_armor) = new_mission_pack_travel("classic", 2, 0, "hipnotic", 0);
        assert!(!hip_armor);
        assert!(hip.inventory.iter().any(|e| e.item == "q1:weapon/hipnotic:laser"));
        let (rogue, rogue_armor) = new_mission_pack_travel("classic", 2, 1, "rogue", 4);
        assert!(rogue_armor);
        assert!(rogue.inventory.iter().any(|e| e.item == "q1:weapon/grapple" && e.count == 1));
        assert!(rogue.inventory.iter().any(|e| e.item == "rogue:ammo/plasma"));
        assert!(decode_mission_pack_reset("hipnotic", "hip2m1", 0, 0));
        assert!(decode_mission_pack_reset("rogue", "r2m1", 0, 0));
        assert!(!decode_mission_pack_reset("rogue", "r2m1", 0, 1));
        assert!(decode_mission_pack_grapple_downgrade("rogue", "rogue:grapple", 3));
        assert!(!decode_mission_pack_grapple_downgrade("rogue", "rogue:grapple", 4));
    }

    #[test]
    fn addon_travel() {
        let base = new_q1_travel("classic", 2, 0);
        let mg3 = new_q1_addon_travel(base);
        assert_eq!(mg3.health, 50.0);
        assert_eq!(mg3.max_health, 50.0);
        let shells = mg3.inventory.iter().find(|e| e.item == "q1:ammo/shells").unwrap();
        assert_eq!(shells.capacity, 50);
        let rockets = mg3.inventory.iter().find(|e| e.item == "q1:ammo/rockets").unwrap();
        assert_eq!(rockets.capacity, 20);
        let cells = mg3.inventory.iter().find(|e| e.item == "q1:ammo/cells").unwrap();
        assert_eq!(cells.capacity, 100);
        assert!(decode_q1_addon_reset("start", 0, "mg3", 0));
        assert!(decode_q1_addon_reset("e1m1", 3, "mg1", 0));
        assert!(decode_q1_addon_reset("e1m1", 0, "mg1", 1));
        assert!(!decode_q1_addon_reset("e1m1", 0, "mg3", 1));
    }

    #[test]
    fn nightmare_health() {
        assert_eq!(new_q1_travel("rerelease", 3, 0).health, 50.0);
        assert_eq!(new_q1_travel("rerelease", 3, 1).health, 100.0);
        assert_eq!(new_q1_travel("classic", 3, 0).health, 100.0);
    }

    #[test]
    fn capture_transform() {
        assert!(capture_reset_gate(0.0, 0, true));
        assert!(capture_reset_gate(-5.0, 0, true));
        assert!(capture_reset_gate(100.0, 1, true));
        assert!(!capture_reset_gate(100.0, 1, false));
        assert!(!capture_reset_gate(100.0, 0, true));
        assert_eq!(capture_weapon_default(None), "shotgun");
        assert_eq!(capture_weapon_default(Some("rocketlauncher")), "rocketlauncher");
        assert_eq!(capture_max_health_default(None), 100.0);
        assert_eq!(capture_max_health_default(Some(200.0)), 200.0);
        let inventory = vec![
            TravelEntry { item: "q1:key/gold".to_string(), count: 1, capacity: 1 },
            TravelEntry { item: "q1:ammo/shells".to_string(), count: 3, capacity: 100 },
        ];
        let kept = capture_travel("classic", 2, 0, 30.0, 100.0, &inventory, "nailgun", true);
        assert_eq!(kept.health, 50.0);
        assert_eq!(kept.max_health, 100.0);
        assert_eq!(kept.weapon, "nailgun");
        assert_eq!(kept.inventory[0].count, 0);
        assert_eq!(kept.inventory[1].count, 25);
        let fresh = capture_travel("classic", 2, 1, 100.0, 100.0, &inventory, "nailgun", true);
        assert_eq!(fresh.weapon, "shotgun");
        assert_eq!(fresh.inventory.len(), 14);
        let kept_dm = capture_travel("classic", 2, 1, 100.0, 100.0, &inventory, "nailgun", false);
        assert_eq!(kept_dm.weapon, "nailgun");
        let dead = capture_travel("classic", 2, 0, 0.0, 100.0, &inventory, "nailgun", true);
        assert_eq!(dead.health, 100.0);
    }

    #[test]
    fn decode_and_admit() {
        let state = new_q1_travel("classic", 2, 0);
        let kept = decode_travel(state.clone(), 0, "start", "classic", 2, 0);
        assert_eq!(kept, state);
        let reset = decode_travel(state.clone(), 1, "start", "classic", 2, 0);
        assert_eq!(reset, new_q1_travel("classic", 2, 0));
        let elsewhere = decode_travel(state.clone(), 1, "e2m1", "classic", 2, 0);
        assert_eq!(elsewhere, state);
        assert_eq!(ADMIT_MEGA_ROT_AT, -1);
        let existing = vec![
            TravelEntry { item: "q1:ammo/shells".to_string(), count: 50, capacity: 100 },
            TravelEntry { item: "q1:ammo/cells".to_string(), count: 5, capacity: 100 },
        ];
        let incoming = vec![
            TravelEntry { item: "q1:ammo/shells".to_string(), count: 25, capacity: 50 },
            TravelEntry { item: "q1:ammo/rockets".to_string(), count: 10, capacity: 100 },
        ];
        let merged = admit_inventory(&existing, &incoming);
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[0], TravelEntry { item: "q1:ammo/shells".to_string(), count: 25, capacity: 50 });
        assert_eq!(merged[1], existing[1]);
        assert_eq!(merged[2], incoming[1]);
        assert_eq!(admit_inventory(&[], &incoming), incoming);
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 player index kernels and lifecycle execution. Port of
//! `src/content/q2/base/player/index.ts`: userinfo parsing, admission
//! types, and the `Q2Players` admission/connection/intermission
//! execution (`Q2PlayersIndex`) over the `Q2PlayersDirector` seams in
//! `q2_player`. Host entity/combat/inventory writes are returned as
//! execution records; the director state table is mutated directly.

/// Parse Quake userinfo into key/value pairs (first occurrence wins).
pub fn q2_userinfo(source: &str) -> Vec<(String, String)> {
    let stripped = source.strip_prefix('\\').unwrap_or(source);
    let tokens: Vec<&str> = stripped.split('\\').collect();
    let mut result: Vec<(String, String)> = Vec::new();
    let mut index = 0;
    while index + 1 < tokens.len() {
        let key = tokens[index];
        let value = tokens[index + 1];
        if !result.iter().any(|(k, _)| k == key) {
            result.push((key.to_string(), value.to_string()));
        }
        index += 2;
    }
    result
}

/// Userinfo integer read (parseInt base 10, NaN -> 0; `12x` reads 12).
pub fn info_number(value: Option<&str>) -> i32 {
    crate::q2_player::info_number(value)
}

/// Connection admission result.
#[derive(Debug, Clone, PartialEq)]
pub enum Connection {
    Allowed { userinfo: String },
    Refused { userinfo: String, reason: String },
}

/// Player admission request.
#[derive(Debug, Clone, PartialEq)]
pub struct Admission {
    pub slot: usize,
    pub userinfo: String,
    pub initialize_inventory: bool,
    pub use_q2_weapons: bool,
    pub use_q2_inventory: bool,
}

/// Intermission state.
#[derive(Debug, Clone, PartialEq)]
pub enum Intermission {
    Playing,
    Intermission {
        map: String,
        started: f64,
        exit: bool,
    },
}

// ---------------------------------------------------------------------------
// Lifecycle execution kernels (`Q2Players` / `Q2RereleasePlayers`
// admission/connection/intermission). The director in `q2_player` owns
// the live state table; these pure helpers carry the exact branch math
// (rerelease connect bypass, rerelease userinfo caps, intermission exit,
// deathmatch rotation) so both the director and other hosts share one
// implementation.
// ---------------------------------------------------------------------------

use crate::q2_player::userinfo_get;

/// Rerelease userinfo execution (`Q2RereleasePlayers.userinfoChanged`).
#[derive(Debug, Clone, PartialEq)]
pub struct RereleaseUserinfoState {
    pub userinfo: String,
    pub name: String,
    pub skin: String,
    pub requested_spectator: bool,
    pub fov: i32,
    pub hand: String,
    pub bob_skip: bool,
    pub auto_switch: i32,
    pub auto_shield: i32,
    pub dogtag: String,
    pub display_name: String,
}

/// Rerelease connect (`Q2RereleasePlayers.connect`): no ban check,
/// password bypassed for bots (`(spectator || !isBot)` gate).
/// `spectator_count` is the live requested-spectator count.
pub fn connect_rerelease(
    mode: &str,
    userinfo: &str,
    password: &str,
    spectator_password: &str,
    max_spectators: i32,
    is_bot: bool,
    spectator_count: i32,
) -> Connection {
    let info = q2_userinfo(userinfo);
    let spectator = mode == "deathmatch"
        && userinfo_get(&info, "spectator").is_some_and(|v| !v.is_empty() && v != "0");
    let want = if spectator {
        spectator_password
    } else {
        password
    };
    let got = userinfo_get(&info, if spectator { "spectator" } else { "password" });
    let mut reason = String::new();
    if (spectator || !is_bot) && !want.is_empty() && want != "none" && got != Some(want) {
        reason = if spectator {
            "Spectator password required or incorrect.".to_string()
        } else {
            "Password required or incorrect.".to_string()
        };
    } else if spectator && spectator_count >= max_spectators {
        reason = "Server spectator limit is full.".to_string();
    }
    if reason.is_empty() {
        Connection::Allowed {
            userinfo: userinfo.to_string(),
        }
    } else {
        let mut pairs: Vec<(String, String)> = info
            .into_iter()
            .filter(|(k, _)| k != "rejmsg")
            .collect();
        pairs.push(("rejmsg".to_string(), reason.clone()));
        let joined = pairs
            .iter()
            .map(|(k, v)| format!("\\{}\\{}", k, v))
            .collect::<Vec<_>>()
            .join("");
        Connection::Refused {
            userinfo: joined,
            reason,
        }
    }
}

/// Rerelease userinfo (`Q2RereleasePlayers.userinfoChanged`): 2047 cap,
/// name 31 (default `badinfo`), skin default `male/grunt`, fov clamp
/// 1..160 (`max(1, min(160, ...))`), hand clamp 0..2, extras
/// `bobskip`/`autoswitch`/`autoshield`/`dogtag`, display name `##Pslot`
/// unless server-flagged (flag 16).
pub fn userinfo_changed_rerelease(
    source: &str,
    mode: &str,
    slot: i32,
    server_flagged: bool,
) -> RereleaseUserinfoState {
    let userinfo: String = source.chars().take(2047).collect();
    let info = q2_userinfo(&userinfo);
    let raw_name = userinfo_get(&info, "name").unwrap_or("badinfo");
    let name: String = raw_name.chars().take(31).collect();
    let name = if name.is_empty() {
        "badinfo".to_string()
    } else {
        name
    };
    let skin = userinfo_get(&info, "skin").unwrap_or("male/grunt").to_string();
    let requested_spectator = mode == "deathmatch"
        && userinfo_get(&info, "spectator").is_some_and(|v| !v.is_empty() && v != "0");
    let fov_raw = info_number(userinfo_get(&info, "fov"));
    let fov = fov_raw.clamp(1, 160);
    let hand_raw = info_number(userinfo_get(&info, "hand")).clamp(0, 2);
    let hand = match hand_raw {
        1 => "left".to_string(),
        2 => "center".to_string(),
        _ => "right".to_string(),
    };
    let bob_skip = userinfo_get(&info, "bobskip").is_some_and(|v| v.starts_with('1'));
    let auto_switch = match info_number(userinfo_get(&info, "autoswitch")).clamp(0, 3) {
        1 => 1,
        2 => 2,
        3 => 3,
        _ => 0,
    };
    let auto_shield = if info.iter().any(|(k, _)| k == "autoshield") {
        info_number(userinfo_get(&info, "autoshield"))
    } else {
        -1
    };
    let dogtag = userinfo_get(&info, "dogtag").unwrap_or("").to_string();
    let display_name = if server_flagged {
        name.clone()
    } else {
        format!("##P{slot}")
    };
    RereleaseUserinfoState {
        userinfo,
        name,
        skin,
        requested_spectator,
        fov,
        hand,
        bob_skip,
        auto_switch,
        auto_shield,
        dogtag,
        display_name,
    }
}

/// `needPassword` bitmask (classic hook).
pub fn need_password(password: &str, spectator_password: &str) -> i32 {
    let mut need = 0;
    if !password.is_empty() && password.to_ascii_lowercase() != "none" {
        need |= 1;
    }
    if !spectator_password.is_empty() && spectator_password.to_ascii_lowercase() != "none" {
        need |= 2;
    }
    need
}

/// Intermission exit flag (`beginIntermission`): `!endUnit && mode !=
/// deathmatch` where `endUnit` is `map.contains('*')`.
pub fn intermission_exit(map: &str, mode: &str) -> bool {
    let end_unit = map.contains('*');
    !end_unit && mode != "deathmatch"
}

/// Intermission camera index (`beginIntermission` authored spot pick):
/// `(floor(random * 4) & 3) % len`; None when no spots.
pub fn intermission_camera_index(count: usize, random: f64) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let pick = (random * 4.0).floor() as i64 & 3;
    Some((pick as usize) % count)
}

/// Whether the intermission exit must still run `endFrame` sweeps
/// before the level transition (`checkRules` intermission leg).
/// Live `landmark` gates the first sweep; both sweeps run before
/// `prepareLevelChange`.
pub fn intermission_exit_sweeps(hit_landmark: bool) -> (bool, bool) {
    // (first_sweep_without_landmark, second_sweep_after_clear). The
    // source runs the sweep first when `landmark !== null`, clears the
    // intermission, then runs it again when `landmark === null`.
    (hit_landmark, !hit_landmark)
}

/// `endDeathmatchLevel` next-map step with the rerelease shuffle tail
/// swap (first/last swap when the shuffled first equals current).
/// `shuffled` is the Fisher-Yates order (host random).
pub fn deathmatch_shuffle_next(
    current: &str,
    map_list: &[String],
    shuffle: bool,
    shuffled: Option<Vec<String>>,
) -> (Vec<String>, String) {
    if !shuffle {
        return (map_list.to_vec(), current.to_string());
    }
    if let Some(mut order) = shuffled {
        if !order.is_empty() && order[0] == current {
            if order.len() > 1 {
                let last = order.pop().unwrap();
                order.insert(0, last);
            }
        }
        let next = order.first().cloned().unwrap_or_else(|| current.to_string());
        (order, next)
    } else {
        (map_list.to_vec(), current.to_string())
    }
}

/// `scoreboard` row sort + top-12 slice over a snapshot table.
/// `rows` is `(slot, name, score, ping, entered_at, spectator, connected)`.
pub fn scoreboard_snapshot(
    rows: &[(i32, &str, i32, i32, f64, bool, bool)],
    now: f64,
    limit: usize,
) -> Vec<(i32, String, i32, i32, i32, bool)> {
    let mut table: Vec<(i32, String, i32, i32, i32, bool)> = rows
        .iter()
        .filter(|(_, _, _, _, _, spectator, connected)| *connected && !*spectator)
        .map(|(slot, name, score, ping, entered_at, spectator, _)| {
            (
                *slot,
                (*name).to_string(),
                *score,
                (*ping).min(999),
                ((now - entered_at) / 60.0).trunc() as i32,
                *spectator,
            )
        })
        .collect();
    table.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    table.truncate(limit.max(0));
    table
}

#[cfg(test)]
mod player_index_tests {
    use super::*;

    #[test]
    fn userinfo() {
        let pairs = q2_userinfo("\\name\\Foo\\dm\\1\\skin\\male");
        assert_eq!(
            pairs,
            vec![
                ("name".to_string(), "Foo".to_string()),
                ("dm".to_string(), "1".to_string()),
                ("skin".to_string(), "male".to_string()),
            ]
        );
        // First occurrence wins.
        let pairs = q2_userinfo("\\name\\A\\name\\B");
        assert_eq!(pairs, vec![("name".to_string(), "A".to_string())]);
        // No leading backslash also parses.
        let pairs = q2_userinfo("name\\Foo");
        assert_eq!(pairs, vec![("name".to_string(), "Foo".to_string())]);
        assert!(q2_userinfo("").is_empty());
        assert_eq!(info_number(Some("42")), 42);
        assert_eq!(info_number(Some("abc")), 0);
        assert_eq!(info_number(None), 0);
        assert_eq!(info_number(Some("0")), 0);
    }

    #[test]
    fn admission() {
        let admitted = Admission {
            slot: 3,
            userinfo: "\\name\\X".to_string(),
            initialize_inventory: true,
            use_q2_weapons: true,
            use_q2_inventory: false,
        };
        assert_eq!(admitted.slot, 3);
        let connection = Connection::Allowed {
            userinfo: "\\name\\X".to_string(),
        };
        assert!(matches!(connection, Connection::Allowed { .. }));
        let refused = Connection::Refused {
            userinfo: String::new(),
            reason: "full".to_string(),
        };
        assert!(matches!(refused, Connection::Refused { ref reason, .. } if reason == "full"));
        let game = Intermission::Playing;
        assert!(matches!(game, Intermission::Playing));
        let over = Intermission::Intermission {
            map: "q2dm1".to_string(),
            started: 5.0,
            exit: true,
        };
        assert!(matches!(over, Intermission::Intermission { map, .. } if map == "q2dm1"));
    }
}

// ---------------------------------------------------------------------------
// `Q2Players` lifecycle execution (`index.ts`): admission (`attach`,
// `userinfoChanged`, carry save/restore, `putInServer`, `respawn`),
// connection (`connect`, `spectatorRespawn`, `disconnect`) and
// intermission (`beginIntermission`, the `afterClientThink`
// intermission leg, `checkRules`, `endDeathmatchLevel`) executed over
// `Q2PlayersDirector`. The director state has no `spawnInventory`,
// `coopRespawn` or intermission-landmark fields, so this layer owns
// those maps and the authoritative intermission window (mirrored into
// the director on begin/exit). Entity/combat/inventory/movement host
// writes are returned as records in TS order.
// ---------------------------------------------------------------------------

use std::collections::HashMap;

use crate::q2_checkpoint::{SavedArmor, SavedInventoryEntry, SavedPlayerCarry};
use crate::q2_player::{Q2PlayersDirector, Q2PlayersLiveHost, ScoreRow};

/// Lifecycle event emit (`Q2PlayerEvent` subset this layer produces).
#[derive(Clone, Debug, PartialEq)]
pub enum IndexEvent {
    Print {
        target: Option<u32>,
        level: &'static str,
        text: String,
    },
    Userinfo {
        actor: u32,
        slot: i32,
        name: String,
        skin: String,
    },
    StuffText {
        actor: u32,
        text: String,
    },
    LoadMenu {
        actor: u32,
    },
}

/// Movement change (`Q2PlayerMovementChange` spawn/freeze legs).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MovementChange {
    Spawn {
        origin: [f64; 3],
        velocity: [f64; 3],
        angles: [f64; 3],
        command_angles: [f64; 3],
        hold_milliseconds: i32,
        spectator: bool,
    },
    Freeze {
        origin: [f64; 3],
        angles: [f64; 3],
    },
}

/// `setInventory`: zero every current entry (capacity refreshed from
/// the item catalog), then configure the given entries over them.
pub fn set_inventory(
    current: &[SavedInventoryEntry],
    entries: &[SavedInventoryEntry],
    catalog: &[(String, f64)],
) -> Vec<SavedInventoryEntry> {
    let mut result: Vec<SavedInventoryEntry> = current
        .iter()
        .map(|entry| SavedInventoryEntry {
            item: entry.item.clone(),
            count: 0.0,
            capacity: catalog
                .iter()
                .find(|(id, _)| *id == entry.item)
                .map(|(_, capacity)| *capacity)
                .unwrap_or(entry.capacity),
        })
        .collect();
    for entry in entries {
        if let Some(slot) = result.iter_mut().find(|row| row.item == entry.item) {
            *slot = entry.clone();
        } else {
            result.push(entry.clone());
        }
    }
    result
}

/// Coop key refresh shared by `consumedKey` (missing key zeroed) and
/// `recordDeath` (missing key kept): `q2:key_*` carry entries are
/// replaced by their live counterparts.
pub fn refresh_carry_keys(
    inventory: &[SavedInventoryEntry],
    current: &[SavedInventoryEntry],
    zero_missing: bool,
) -> Vec<SavedInventoryEntry> {
    inventory
        .iter()
        .map(|entry| {
            if entry.item.starts_with("q2:key_") {
                match current.iter().find(|row| row.item == entry.item) {
                    Some(live) => live.clone(),
                    None if zero_missing => SavedInventoryEntry {
                        count: 0.0,
                        ..entry.clone()
                    },
                    None => entry.clone(),
                }
            } else {
                entry.clone()
            }
        })
        .collect()
}

/// `restoreCarry` host writes (combat health/armor, entity fields,
/// weapon state). State fields are applied by the caller layer.
#[derive(Clone, Debug, PartialEq)]
pub struct RestoreCarryRun {
    pub health: f64,
    pub armor: SavedArmor,
    pub inventory: Vec<SavedInventoryEntry>,
    pub maximum_health: f64,
    pub flags_or: i32,
    pub power_cubes: i32,
    pub invulnerable: bool,
    pub weapon: Option<String>,
    pub clear_pending: bool,
}

/// `Q2PlayerAdmission` execution request. `slot` keeps the TS number
/// shape so the `Number.isInteger` range check stays observable.
#[derive(Clone, Debug, PartialEq)]
pub struct AttachRequest {
    pub slot: f64,
    pub userinfo: String,
    pub initialize_inventory: bool,
    pub use_q2_weapons: Option<bool>,
    pub use_q2_inventory: Option<bool>,
    pub carry: Option<SavedPlayerCarry>,
}

/// Host snapshot read by `attach` after the inventory/combat/weapon
/// bindings (TS reads live host state at each step).
#[derive(Clone, Debug, PartialEq)]
pub struct AttachEnv {
    pub inventory_provider: String,
    pub instagib: bool,
    pub has_inventory: bool,
    pub has_combat: bool,
    pub has_weapon_state: bool,
    pub max_health: f64,
    pub view_height: f64,
    pub flags: i32,
    pub power_cubes: i32,
    pub health: f64,
    pub armor: SavedArmor,
    pub current_inventory: Vec<SavedInventoryEntry>,
    pub catalog: Vec<(String, f64)>,
    pub weapon: Option<String>,
}

/// `attach` execution record (host bindings in TS order).
#[derive(Clone, Debug, PartialEq)]
pub struct AttachExecution {
    pub slot: i32,
    pub create_inventory: bool,
    pub create_combat: bool,
    pub configure_player: bool,
    pub bind_weapons: bool,
    pub max_health: f64,
    pub view_height: f64,
    pub restored: Option<RestoreCarryRun>,
    pub spawn_inventory: Vec<SavedInventoryEntry>,
    pub coop_carry: SavedPlayerCarry,
    pub events: Vec<IndexEvent>,
}

/// `Q2Players` index execution over the director.
#[derive(Clone, Debug)]
pub struct Q2PlayersIndex {
    director: Q2PlayersDirector,
    spawn_inventories: HashMap<u32, Vec<SavedInventoryEntry>>,
    coop_carries: HashMap<u32, Option<SavedPlayerCarry>>,
    intermission: Intermission,
    intermission_landmark_player: Option<u32>,
}

impl Default for Q2PlayersIndex {
    fn default() -> Self {
        Self {
            director: Q2PlayersDirector::default(),
            spawn_inventories: HashMap::new(),
            coop_carries: HashMap::new(),
            intermission: Intermission::Playing,
            intermission_landmark_player: None,
        }
    }
}

impl Q2PlayersIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_director(director: Q2PlayersDirector) -> Self {
        Self {
            director,
            ..Self::default()
        }
    }

    pub fn director(&self) -> &Q2PlayersDirector {
        &self.director
    }

    pub fn director_mut(&mut self) -> &mut Q2PlayersDirector {
        &mut self.director
    }

    pub fn intermission(&self) -> &Intermission {
        &self.intermission
    }

    pub fn intermission_landmark_player(&self) -> Option<u32> {
        self.intermission_landmark_player
    }

    pub fn spawn_inventory(&self, actor: u32) -> Option<&[SavedInventoryEntry]> {
        self.spawn_inventories.get(&actor).map(|v| v.as_slice())
    }

    pub fn coop_carry(&self, actor: u32) -> Option<&SavedPlayerCarry> {
        self.coop_carries.get(&actor).and_then(|carry| carry.as_ref())
    }

    /// `needPassword` over the director rules.
    pub fn need_password(&self) -> i32 {
        self.director.need_password()
    }

    /// `scoreboard` rows over the director table.
    pub fn scoreboard(&self, now: f64) -> Vec<ScoreRow> {
        self.director.scoreboard_rows(now)
    }

    /// `Q2Players.connect`: ban on the userinfo `ip` field, then the
    /// (spectator) password, then the live spectator limit. Refusals
    /// rebuild the userinfo with `rejmsg` appended.
    pub fn connect<F: Fn(&str) -> bool>(&self, mode: &str, userinfo: &str, banned: F) -> Connection {
        let info = q2_userinfo(userinfo);
        let spectator = mode == "deathmatch"
            && userinfo_get(&info, "spectator").is_some_and(|v| !v.is_empty() && v != "0");
        let rules = self.director.rules();
        let pass = if spectator {
            rules.spectator_password.as_str()
        } else {
            rules.password.as_str()
        };
        let supplied = userinfo_get(&info, if spectator { "spectator" } else { "password" });
        let mut reason = String::new();
        if banned(userinfo_get(&info, "ip").unwrap_or("")) {
            reason = "Banned.".to_string();
        } else if !pass.is_empty() && pass != "none" && supplied != Some(pass) {
            reason = if spectator {
                "Spectator password required or incorrect.".to_string()
            } else {
                "Password required or incorrect.".to_string()
            };
        } else if spectator && self.director.spectator_count() as i32 >= rules.max_spectators {
            reason = "Server spectator limit is full.".to_string();
        }
        if reason.is_empty() {
            Connection::Allowed {
                userinfo: userinfo.to_string(),
            }
        } else {
            let mut pairs: Vec<(String, String)> =
                info.into_iter().filter(|(k, _)| k != "rejmsg").collect();
            pairs.push(("rejmsg".to_string(), reason.clone()));
            let joined = pairs
                .iter()
                .map(|(k, v)| format!("\\{}\\{}", k, v))
                .collect::<Vec<_>>()
                .join("");
            Connection::Refused {
                userinfo: joined,
                reason,
            }
        }
    }

    /// `connect` over the live host (mode + ban check from the host).
    pub fn connect_host(&self, host: &dyn Q2PlayersLiveHost, userinfo: &str) -> Connection {
        let mode = host.mode().to_string();
        self.connect(&mode, userinfo, |ip| host.banned(ip))
    }

    /// `Q2Players.attach` execution. Error order matches TS: the
    /// lifecycle-binding error precedes the slot `RangeError`.
    pub fn attach(
        &mut self,
        host: &dyn Q2PlayersLiveHost,
        actor: u32,
        request: &AttachRequest,
        env: &AttachEnv,
    ) -> Result<AttachExecution, String> {
        if self.director.state(actor).is_some() {
            return Err("Q2 player lifecycle already bound".to_string());
        }
        if request.slot.fract() != 0.0
            || request.slot < 0.0
            || request.slot >= host.max_clients() as f64
        {
            return Err("Q2 player slot is outside maxclients".to_string());
        }
        let slot = request.slot as i32;
        let use_weapons = request.use_q2_weapons.unwrap_or(true);
        let use_inventory = request
            .use_q2_inventory
            .unwrap_or_else(|| env.inventory_provider.starts_with("q2:"));
        self.director.attach(
            host,
            actor,
            slot,
            &request.userinfo,
            Some(use_weapons),
            Some(use_inventory),
        )?;
        let (name, skin) = self
            .director
            .state(actor)
            .map(|s| (s.name.clone(), s.skin.clone()))
            .unwrap_or_default();
        let events = vec![IndexEvent::Userinfo {
            actor,
            slot,
            name,
            skin,
        }];
        if request.initialize_inventory && env.instagib {
            if let Some(state) = self.director.state_mut(actor) {
                state.selected_item = Some("q2:weapon_railgun".to_string());
            }
        }
        let mut max_health = if env.max_health == 0.0 {
            100.0
        } else {
            env.max_health
        };
        let view_height = if env.view_height == 0.0 {
            22.0
        } else {
            env.view_height
        };
        let restored = match &request.carry {
            Some(carry) => {
                let run = self.restore_carry(
                    actor,
                    carry,
                    &env.current_inventory,
                    &env.catalog,
                    env.has_weapon_state,
                )?;
                max_health = carry.maximum_health;
                Some(run)
            }
            None => None,
        };
        let spawn_inventory = match &restored {
            Some(run) => run.inventory.clone(),
            None => env.current_inventory.clone(),
        };
        let (health, armor, weapon, power_cubes, flags) = match &request.carry {
            Some(carry) => (
                carry.health,
                carry.armor.clone(),
                carry.weapon.clone(),
                carry.power_cubes,
                env.flags | carry.flags,
            ),
            None => (
                env.health,
                env.armor.clone(),
                env.weapon.clone(),
                env.power_cubes,
                env.flags,
            ),
        };
        let coop_carry = self.save_carry(
            actor,
            health,
            max_health,
            armor,
            spawn_inventory.clone(),
            weapon,
            flags,
            power_cubes,
        )?;
        self.spawn_inventories.insert(actor, spawn_inventory.clone());
        self.coop_carries.insert(actor, Some(coop_carry.clone()));
        Ok(AttachExecution {
            slot,
            create_inventory: !env.has_inventory,
            create_combat: !env.has_combat,
            configure_player: request.initialize_inventory,
            bind_weapons: use_weapons && !env.has_weapon_state,
            max_health,
            view_height,
            restored,
            spawn_inventory,
            coop_carry,
            events,
        })
    }

    /// `userinfoChanged` execution; returns the userinfo emit.
    pub fn userinfo_changed(
        &mut self,
        host: &dyn Q2PlayersLiveHost,
        actor: u32,
        source: &str,
    ) -> Result<IndexEvent, String> {
        let info = self.director.userinfo_changed(host, actor, source)?;
        let slot = self.director.state(actor).map(|s| s.slot).unwrap_or(0);
        Ok(IndexEvent::Userinfo {
            actor,
            slot,
            name: info.name,
            skin: info.skin,
        })
    }

    /// `saveCarry`: snapshot combat/inventory/weapon with the carry
    /// flag mask (`16 | 32 | 4096`).
    #[allow(clippy::too_many_arguments)]
    pub fn save_carry(
        &self,
        actor: u32,
        health: f64,
        maximum_health: f64,
        armor: SavedArmor,
        inventory: Vec<SavedInventoryEntry>,
        weapon: Option<String>,
        flags: i32,
        power_cubes: i32,
    ) -> Result<SavedPlayerCarry, String> {
        let state = self
            .director
            .state(actor)
            .ok_or_else(|| "Q2 player has not been admitted".to_string())?;
        Ok(SavedPlayerCarry {
            health,
            maximum_health,
            armor,
            inventory,
            weapon,
            selected_item: state.selected_item.clone(),
            score: state.score,
            flags: flags & crate::q2_player::CARRY_FLAGS,
            power_cubes,
        })
    }

    /// `restoreCarry`: applies the state legs (god/notarget from the
    /// carry flags, score, selected item) and returns the host writes.
    pub fn restore_carry(
        &mut self,
        actor: u32,
        carry: &SavedPlayerCarry,
        current_inventory: &[SavedInventoryEntry],
        catalog: &[(String, f64)],
        has_weapon_state: bool,
    ) -> Result<RestoreCarryRun, String> {
        let inventory = set_inventory(current_inventory, &carry.inventory, catalog);
        let state = self
            .director
            .state_mut(actor)
            .ok_or_else(|| "Q2 player has not been admitted".to_string())?;
        state.god = (carry.flags & 16) != 0;
        state.notarget = (carry.flags & 32) != 0;
        state.score = carry.score;
        state.selected_item = carry.selected_item.clone();
        Ok(RestoreCarryRun {
            health: carry.health,
            armor: carry.armor.clone(),
            inventory,
            maximum_health: carry.maximum_health,
            flags_or: carry.flags,
            power_cubes: carry.power_cubes,
            invulnerable: (carry.flags & 16) != 0,
            weapon: carry.weapon.clone(),
            clear_pending: has_weapon_state,
        })
    }

    /// `consumedKey`: refresh the coop carry keys from live inventory
    /// (missing keys zeroed) and re-read power cubes.
    pub fn consumed_key(
        &mut self,
        actor: u32,
        current_inventory: &[SavedInventoryEntry],
        power_cubes: i32,
    ) -> Result<bool, String> {
        if self.director.state(actor).is_none() {
            return Err("Q2 player has not been admitted".to_string());
        }
        match self.coop_carries.get_mut(&actor).and_then(|c| c.as_mut()) {
            Some(carry) => {
                carry.power_cubes = power_cubes;
                carry.inventory = refresh_carry_keys(&carry.inventory, current_inventory, true);
                Ok(true)
            }
            None => Ok(false),
        }
    }
}

/// Which `putInServer` loadout branch ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PutInServerBranch {
    CoopRestore,
    Reset,
    Keep,
}

/// Host snapshot for `putInServer`/`respawn`. Placement geometry
/// (origin/angles/velocity) comes from `spawnPlacement` upstream.
#[derive(Clone, Debug, PartialEq)]
pub struct PutInServerEnv {
    pub mode: String,
    pub now: f64,
    pub health: f64,
    pub instagib: bool,
    pub rerelease: bool,
    pub restore_loadout: bool,
    pub from_landmark: bool,
    pub animate_q2: bool,
    pub current_weapon: Option<String>,
    pub has_weapon_state: bool,
    pub current_inventory: Vec<SavedInventoryEntry>,
    pub catalog: Vec<(String, f64)>,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub velocity: [f64; 3],
    pub view_angles: [f64; 3],
    pub command_angles: [f64; 3],
}

/// `putInServer` execution record (entity/combat/weapon host writes).
#[derive(Clone, Debug, PartialEq)]
pub struct PutInServerRun {
    pub branch: PutInServerBranch,
    pub restored: Option<RestoreCarryRun>,
    pub inventory: Option<Vec<SavedInventoryEntry>>,
    pub configure_player: bool,
    pub persistent_inventory_initialized: bool,
    pub reset_health: Option<f64>,
    pub reset_armor_none: bool,
    pub maximum_health: Option<f64>,
    pub selected_item: Option<String>,
    pub spectator: bool,
    pub view_height: f64,
    pub clear_server_flags_mask: i32,
    pub clear_flags_mask: i32,
    pub zero_angular_velocity: bool,
    pub frame: i32,
    pub old_frame: i32,
    pub effects: i32,
    pub render_flags: i32,
    pub visible: bool,
    pub model: Option<String>,
    pub can_take_damage: bool,
    pub invulnerable: bool,
    pub solid: &'static str,
    pub motion: &'static str,
    pub movement: MovementChange,
    pub kill_box: bool,
    pub weapon_reset: Option<String>,
    pub reset_silencer: bool,
    pub show: bool,
    pub link: bool,
    pub player_spawned: bool,
}

/// `respawn` execution record.
#[derive(Clone, Debug, PartialEq)]
pub struct RespawnRun {
    pub corpse_index: Option<i32>,
    pub put_in_server: Option<PutInServerRun>,
    pub movement: Option<MovementChange>,
    pub events: Vec<IndexEvent>,
}

/// `spectatorRespawn` execution record.
#[derive(Clone, Debug, PartialEq)]
pub struct SpectatorRespawnRun {
    pub allowed: bool,
    pub put_in_server: Option<PutInServerRun>,
    pub events: Vec<IndexEvent>,
}

/// `disconnect` execution record.
#[derive(Clone, Debug, PartialEq)]
pub struct DisconnectRun {
    pub name: String,
    pub logout_effect: bool,
    pub events: Vec<IndexEvent>,
}

impl Q2PlayersIndex {
    /// `putInServer` execution: loadout branch, director state
    /// resets, then the entity/weapon host writes as a record.
    pub fn put_in_server(
        &mut self,
        actor: u32,
        env: &PutInServerEnv,
    ) -> Result<PutInServerRun, String> {
        let (requested, use_inventory, use_weapons, score) = self
            .director
            .state(actor)
            .map(|s| {
                (
                    s.requested_spectator,
                    s.use_q2_inventory,
                    s.use_q2_weapons,
                    s.score,
                )
            })
            .ok_or_else(|| "Q2 player has not been admitted".to_string())?;
        let coop_carry = self.coop_carry(actor).cloned();
        let mut run = PutInServerRun {
            branch: PutInServerBranch::Keep,
            restored: None,
            inventory: None,
            configure_player: false,
            persistent_inventory_initialized: false,
            reset_health: None,
            reset_armor_none: false,
            maximum_health: None,
            selected_item: None,
            spectator: requested,
            view_height: 22.0,
            clear_server_flags_mask: 1 | 2,
            clear_flags_mask: 1024 | 0x20000,
            zero_angular_velocity: true,
            frame: 0,
            old_frame: -1,
            effects: 0,
            render_flags: if env.rerelease { 32768 } else { 0 },
            visible: !requested,
            model: None,
            can_take_damage: !requested,
            invulnerable: false,
            solid: if requested { "none" } else { "box" },
            motion: "stationary",
            movement: MovementChange::Spawn {
                origin: env.origin,
                velocity: env.velocity,
                angles: env.angles,
                command_angles: env.command_angles,
                hold_milliseconds: 0,
                spectator: requested,
            },
            kill_box: !requested,
            weapon_reset: None,
            reset_silencer: false,
            show: env.animate_q2,
            link: true,
            player_spawned: true,
        };
        if env.restore_loadout {
            if env.mode == "coop" {
                if let Some(carry) = &coop_carry {
                    let raised = SavedPlayerCarry {
                        score: score.max(carry.score),
                        ..carry.clone()
                    };
                    run.restored = Some(self.restore_carry(
                        actor,
                        &raised,
                        &env.current_inventory,
                        &env.catalog,
                        env.has_weapon_state,
                    )?);
                    run.branch = PutInServerBranch::CoopRestore;
                }
            }
            if run.branch == PutInServerBranch::Keep
                && (env.mode == "deathmatch" || env.health <= 0.0)
            {
                let source: Vec<SavedInventoryEntry> = if use_inventory {
                    Vec::new()
                } else {
                    self.spawn_inventories
                        .get(&actor)
                        .cloned()
                        .unwrap_or_default()
                };
                run.inventory = Some(set_inventory(
                    &env.current_inventory,
                    &source,
                    &env.catalog,
                ));
                run.configure_player = use_inventory;
                run.reset_health = Some(100.0);
                run.reset_armor_none = true;
                run.maximum_health = Some(100.0);
                run.selected_item = Some(
                    if env.instagib {
                        "q2:weapon_railgun"
                    } else {
                        "q2:weapon_blaster"
                    }
                    .to_string(),
                );
                run.persistent_inventory_initialized = use_inventory;
                run.branch = PutInServerBranch::Reset;
                if let Some(state) = self.director.state_mut(actor) {
                    state.selected_item = run.selected_item.clone();
                }
            }
        }
        self.director
            .put_in_server(actor, env.now, requested, env.from_landmark)?;
        let (god, skin) = self
            .director
            .state(actor)
            .map(|s| (s.god, s.skin.clone()))
            .unwrap_or_default();
        // `clearPowerups` leaves invulnerability at the god flag.
        run.invulnerable = god;
        if env.animate_q2 {
            let family = skin.split('/').next().unwrap_or("");
            run.model = Some(format!(
                "players/{}/tris.md2",
                if family.is_empty() { "male" } else { family }
            ));
        }
        if use_weapons && env.has_weapon_state {
            run.weapon_reset = Some(if env.mode == "deathmatch" {
                "blaster".to_string()
            } else {
                coop_carry
                    .as_ref()
                    .and_then(|carry| carry.weapon.clone())
                    .or_else(|| env.current_weapon.clone())
                    .unwrap_or_else(|| "blaster".to_string())
            });
            run.reset_silencer = true;
        }
        Ok(run)
    }

    /// `respawn` execution: singleplayer opens the load menu;
    /// otherwise corpse copy (unless noclip), `putInServer`, the
    /// 112 ms spawn hold, respawn stamp and teleport event.
    pub fn respawn(&mut self, actor: u32, env: &PutInServerEnv) -> Result<RespawnRun, String> {
        if self.director.state(actor).is_none() {
            return Err("Q2 player has not been admitted".to_string());
        }
        if env.mode == "singleplayer" {
            return Ok(RespawnRun {
                corpse_index: None,
                put_in_server: None,
                movement: None,
                events: vec![IndexEvent::LoadMenu { actor }],
            });
        }
        let noclip = self.director.state(actor).map(|s| s.noclip).unwrap_or(false);
        let corpse_index = if noclip {
            None
        } else {
            Some(self.director.next_corpse())
        };
        let put = self.put_in_server(actor, env)?;
        let spectator = self.director.state(actor).map(|s| s.spectator).unwrap_or(false);
        if let Some(state) = self.director.state_mut(actor) {
            state.respawn_time = env.now;
            state.event = "q2:player-teleport".to_string();
        }
        Ok(RespawnRun {
            corpse_index,
            put_in_server: Some(put),
            movement: Some(MovementChange::Spawn {
                origin: env.origin,
                velocity: env.velocity,
                angles: env.view_angles,
                command_angles: env.command_angles,
                hold_milliseconds: 112,
                spectator,
            }),
            events: Vec::new(),
        })
    }

    /// `spectatorRespawn` execution: re-`connect` with the stored
    /// userinfo. Refusal reverts `requestedSpectator` and stuffs the
    /// client spectator cvar back; admission zeroes the score, runs
    /// `putInServer` and broadcasts the sideline/join print.
    pub fn spectator_respawn<F: Fn(&str) -> bool>(
        &mut self,
        actor: u32,
        mode: &str,
        banned: F,
        env: &PutInServerEnv,
    ) -> Result<SpectatorRespawnRun, String> {
        let (userinfo, spectator) = self
            .director
            .state(actor)
            .map(|s| (s.userinfo.clone(), s.spectator))
            .ok_or_else(|| "Q2 player has not been admitted".to_string())?;
        match self.connect(mode, &userinfo, banned) {
            Connection::Refused { reason, .. } => {
                if let Some(state) = self.director.state_mut(actor) {
                    state.requested_spectator = spectator;
                }
                Ok(SpectatorRespawnRun {
                    allowed: false,
                    put_in_server: None,
                    events: vec![
                        IndexEvent::Print {
                            target: Some(actor),
                            level: "high",
                            text: format!("{reason}\n"),
                        },
                        IndexEvent::StuffText {
                            actor,
                            text: format!("spectator {}\n", spectator as i32),
                        },
                    ],
                })
            }
            Connection::Allowed { .. } => {
                if let Some(state) = self.director.state_mut(actor) {
                    state.score = 0;
                }
                let put = self.put_in_server(actor, env)?;
                let (name, now_spectator) = self
                    .director
                    .state(actor)
                    .map(|s| (s.name.clone(), s.spectator))
                    .unwrap_or_default();
                if let Some(state) = self.director.state_mut(actor) {
                    state.respawn_time = env.now;
                    if !now_spectator {
                        state.event = "q2:player-teleport".to_string();
                    }
                }
                Ok(SpectatorRespawnRun {
                    allowed: true,
                    put_in_server: Some(put),
                    events: vec![IndexEvent::Print {
                        target: None,
                        level: "high",
                        text: format!(
                            "{name} {}\n",
                            if now_spectator {
                                "has moved to the sidelines"
                            } else {
                                "joined the game"
                            }
                        ),
                    }],
                })
            }
        }
    }

    /// `disconnect` execution: broadcast print, logout effect,
    /// blank userinfo emit, then table removal.
    pub fn disconnect(&mut self, actor: u32) -> Result<DisconnectRun, String> {
        let (name, slot) = self
            .director
            .state(actor)
            .map(|s| (s.name.clone(), s.slot))
            .ok_or_else(|| "Q2 player has not been admitted".to_string())?;
        let events = vec![
            IndexEvent::Print {
                target: None,
                level: "high",
                text: format!("{name} disconnected\n"),
            },
            IndexEvent::Userinfo {
                actor,
                slot,
                name: String::new(),
                skin: String::new(),
            },
        ];
        self.director.disconnect(actor)?;
        self.spawn_inventories.remove(&actor);
        self.coop_carries.remove(&actor);
        Ok(DisconnectRun {
            name,
            logout_effect: true,
            events,
        })
    }
}

/// Intermission camera spots (`info_player_intermission` authored
/// spots, then the first start/deathmatch spot) as origin/angles.
#[derive(Clone, Debug, PartialEq)]
pub struct IntermissionSpots {
    pub authored: Vec<([f64; 3], [f64; 3])>,
    pub start: Option<([f64; 3], [f64; 3])>,
    pub deathmatch: Option<([f64; 3], [f64; 3])>,
}

/// Host snapshot for `beginIntermission`. `actors` is the admitted
/// roster in table order; `healths`/`inventories` are live reads.
#[derive(Clone, Debug, PartialEq)]
pub struct BeginIntermissionEnv {
    pub actors: Vec<u32>,
    pub healths: HashMap<u32, f64>,
    pub inventories: HashMap<u32, Vec<SavedInventoryEntry>>,
    pub spots: IntermissionSpots,
    pub random: f64,
}

/// `beginIntermission` execution record.
#[derive(Clone, Debug, PartialEq)]
pub struct BeginIntermissionRun {
    pub already: bool,
    pub revive: Vec<u32>,
    pub cleared_keys: Vec<(u32, Vec<SavedInventoryEntry>)>,
    pub exit: bool,
    pub camera: Option<([f64; 3], [f64; 3])>,
    pub camera_index: Option<usize>,
    pub freezes: Vec<(u32, MovementChange)>,
    pub scoreboards: Vec<(u32, Vec<ScoreRow>)>,
}

/// One ordered `checkRules` host step.
#[derive(Clone, Debug, PartialEq)]
pub enum CheckRulesStep {
    /// `endFrame` sweep over every admitted player.
    EndFrameSweep,
    BeforeExitLevel { map: String },
    ClampHealth { actor: u32, to: f64 },
    PrepareLevelChange {
        map: String,
        has_landmark: bool,
        server_flags: i32,
    },
    Print { text: String },
}

/// Campaign transition (`checkRules` exit leg).
#[derive(Clone, Debug, PartialEq)]
pub struct TransitionTarget {
    pub campaign: String,
    pub map: String,
    pub spawn_point: String,
}

/// Host snapshot for `checkRules`. `healths` maps actor to
/// (health, max health) for the exit clamp.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckRulesEnv {
    pub campaign: String,
    pub server_flags: i32,
    pub healths: HashMap<u32, (f64, f64)>,
    pub dm_flags: i32,
    pub rerelease: bool,
    pub current_map: String,
    pub target_changelevel_map: Option<String>,
    pub begin: BeginIntermissionEnv,
}

/// `checkRules` execution record.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckRulesRun {
    pub steps: Vec<CheckRulesStep>,
    pub transition: Option<TransitionTarget>,
    pub end_deathmatch: Option<BeginIntermissionRun>,
}

/// Parse a transition map: strip a leading `*`, split on `$` into
/// destination and spawn point. Empty destination throws in TS.
pub fn parse_transition_map(map: &str) -> Result<(String, String), String> {
    let unit = map.strip_prefix('*').unwrap_or(map);
    let mut parts = unit.split('$');
    let destination = parts.next().unwrap_or("");
    if destination.is_empty() {
        return Err("Q2 transition has no map destination".to_string());
    }
    Ok((
        destination.to_string(),
        parts.next().unwrap_or("").to_string(),
    ))
}

impl Q2PlayersIndex {
    /// `beginIntermission` execution: revive the dead (state-reset
    /// leg; the host completes each revived actor with
    /// `put_in_server`), clear coop keys at unit end, record the
    /// window, then freeze every player at the camera unless the
    /// exit leg applies. A missing camera errors after the window
    /// is recorded, matching TS.
    pub fn begin_intermission(
        &mut self,
        host: &dyn Q2PlayersLiveHost,
        mode: &str,
        map: &str,
        landmark_player: Option<u32>,
        env: &BeginIntermissionEnv,
    ) -> Result<BeginIntermissionRun, String> {
        let mut run = BeginIntermissionRun {
            already: !matches!(self.intermission, Intermission::Playing),
            revive: Vec::new(),
            cleared_keys: Vec::new(),
            exit: false,
            camera: None,
            camera_index: None,
            freezes: Vec::new(),
            scoreboards: Vec::new(),
        };
        if run.already {
            return Ok(run);
        }
        let now = host.now();
        for &actor in &env.actors {
            let health = env.healths.get(&actor).copied().unwrap_or(0.0);
            if self.director.state(actor).is_some() && health <= 0.0 {
                let requested = self
                    .director
                    .state(actor)
                    .map(|s| s.requested_spectator)
                    .unwrap_or(false);
                self.director.put_in_server(actor, now, requested, false)?;
                run.revive.push(actor);
            }
        }
        let end_unit = map.contains('*');
        if end_unit && mode == "coop" {
            for &actor in &env.actors {
                if let Some(entries) = env.inventories.get(&actor) {
                    let cleared: Vec<SavedInventoryEntry> = entries
                        .iter()
                        .filter(|entry| entry.item.starts_with("q2:key_"))
                        .map(|entry| SavedInventoryEntry {
                            count: 0.0,
                            ..entry.clone()
                        })
                        .collect();
                    if !cleared.is_empty() {
                        run.cleared_keys.push((actor, cleared));
                    }
                }
            }
        }
        run.exit = intermission_exit(map, mode);
        self.intermission = Intermission::Intermission {
            map: map.to_string(),
            started: now,
            exit: run.exit,
        };
        self.intermission_landmark_player = landmark_player;
        self.director.begin_intermission(host, map, mode);
        if run.exit {
            return Ok(run);
        }
        let (camera, index) = if !env.spots.authored.is_empty() {
            let pick = intermission_camera_index(env.spots.authored.len(), env.random)
                .unwrap_or(0);
            (env.spots.authored.get(pick).copied(), Some(pick))
        } else {
            (env.spots.start.or(env.spots.deathmatch), None)
        };
        let camera = camera.ok_or_else(|| {
            "Q2 intermission has no authored camera or player spawn".to_string()
        })?;
        run.camera = Some(camera);
        run.camera_index = index;
        let show_scores = mode != "singleplayer";
        let rows = if show_scores {
            self.director.scoreboard_rows(now)
        } else {
            Vec::new()
        };
        for &actor in &env.actors {
            let Some(state) = self.director.state_mut(actor) else {
                continue;
            };
            state.show_scores = show_scores;
            state.loop_sound = String::new();
            run.freezes.push((
                actor,
                MovementChange::Freeze {
                    origin: camera.0,
                    angles: camera.1,
                },
            ));
            if show_scores {
                run.scoreboards.push((actor, rows.clone()));
            }
        }
        Ok(run)
    }

    /// `afterClientThink` intermission leg: any button press more
    /// than five seconds in arms the exit. Returns whether the
    /// intermission short-circuits the rest of the frame.
    pub fn intermission_button(&mut self, actor: u32, now: f64) -> bool {
        let buttons = self.director.state(actor).map(|s| s.buttons).unwrap_or(0);
        match &mut self.intermission {
            Intermission::Intermission { started, exit, .. } => {
                if now > *started + 5.0 && buttons != 0 {
                    *exit = true;
                }
                true
            }
            Intermission::Playing => false,
        }
    }

    /// `endDeathmatchLevel` execution: map rotation (dm flag 32
    /// holds the map; rerelease shuffle only wraps at the last
    /// entry; a single rerelease map stays), then
    /// `beginIntermission`. `next_int` is the rerelease integer
    /// source (`integer(i + 1)`); `None` falls back to
    /// `floor(next_float() * (i + 1))` per draw.
    #[allow(clippy::too_many_arguments)]
    pub fn end_deathmatch_level(
        &mut self,
        host: &dyn Q2PlayersLiveHost,
        current_map: &str,
        dm_flags: i32,
        rerelease: bool,
        target_changelevel_map: Option<&str>,
        next_int: &mut dyn FnMut(i32) -> Option<i32>,
        next_float: &mut dyn FnMut() -> f64,
        begin_env: &BeginIntermissionEnv,
    ) -> Result<BeginIntermissionRun, String> {
        let mut next = current_map.to_string();
        if dm_flags & 32 == 0 {
            let maps = self.director.rules().map_list.clone();
            let found = maps
                .iter()
                .position(|map| map.to_lowercase() == current_map.to_lowercase());
            match found {
                Some(index) => {
                    let shuffle = self.director.rules().map_list_shuffle;
                    if rerelease && shuffle && maps.len() > 1 && index == maps.len() - 1 {
                        let mut shuffled = maps.clone();
                        for i in (1..shuffled.len()).rev() {
                            let bound = (i + 1) as i32;
                            let j = next_int(bound)
                                .unwrap_or_else(|| (next_float() * bound as f64).floor() as i32);
                            if j < 0 || j as usize > i {
                                return Err(
                                    "Q2 map shuffle index outside rotation".to_string()
                                );
                            }
                            shuffled.swap(i, j as usize);
                        }
                        if shuffled.first().map(|m| m.as_str()) == Some(current_map)
                            && shuffled.len() > 1
                        {
                            let last = shuffled.len() - 1;
                            shuffled.swap(0, last);
                        }
                        next = shuffled.first().cloned().unwrap_or(next);
                        self.director.rules_mut().map_list = shuffled;
                    } else if !rerelease || maps.len() != 1 {
                        next = maps[(index + 1) % maps.len()].clone();
                    }
                }
                None => {
                    let configured = self.director.rules().next_map.clone();
                    if !configured.is_empty() {
                        next = configured;
                    } else if let Some(target) = target_changelevel_map {
                        if !target.is_empty() {
                            next = target.to_string();
                        }
                    }
                }
            }
        }
        self.begin_intermission(host, "deathmatch", &next, None, begin_env)
    }

    /// `checkRules` execution: the intermission exit leg sweeps
    /// `endFrame` before clearing the window with a landmark and
    /// after without one, clamps overheal, then transitions; the
    /// deathmatch leg prints the limit and ends the level.
    pub fn check_rules(
        &mut self,
        host: &dyn Q2PlayersLiveHost,
        env: &CheckRulesEnv,
        next_int: &mut dyn FnMut(i32) -> Option<i32>,
        next_float: &mut dyn FnMut() -> f64,
    ) -> Result<CheckRulesRun, String> {
        let mut run = CheckRulesRun {
            steps: Vec::new(),
            transition: None,
            end_deathmatch: None,
        };
        if let Intermission::Intermission { map, exit, .. } = self.intermission.clone() {
            if !exit {
                return Ok(run);
            }
            let has_landmark = self.intermission_landmark_player.is_some();
            if has_landmark {
                run.steps.push(CheckRulesStep::EndFrameSweep);
            }
            self.intermission = Intermission::Playing;
            self.intermission_landmark_player = None;
            self.director.exit_intermission();
            if !has_landmark {
                run.steps.push(CheckRulesStep::EndFrameSweep);
            }
            run.steps.push(CheckRulesStep::BeforeExitLevel {
                map: map.clone(),
            });
            let mut actors: Vec<u32> = env.healths.keys().copied().collect();
            actors.sort_unstable();
            for actor in actors {
                let (health, maximum) = env.healths[&actor];
                if health > maximum {
                    run.steps.push(CheckRulesStep::ClampHealth {
                        actor,
                        to: maximum,
                    });
                }
            }
            run.steps.push(CheckRulesStep::PrepareLevelChange {
                map: map.clone(),
                has_landmark,
                server_flags: env.server_flags,
            });
            let (destination, spawn_point) = parse_transition_map(&map)?;
            run.transition = Some(TransitionTarget {
                campaign: env.campaign.clone(),
                map: format!("q2:{destination}"),
                spawn_point,
            });
            return Ok(run);
        }
        let plan = self.director.check_rules_plan(host);
        if plan.end_deathmatch {
            run.steps.push(CheckRulesStep::Print {
                text: plan.limit_message,
            });
            run.end_deathmatch = Some(self.end_deathmatch_level(
                host,
                &env.current_map,
                env.dm_flags,
                env.rerelease,
                env.target_changelevel_map.as_deref(),
                next_int,
                next_float,
                &env.begin,
            )?);
        }
        Ok(run)
    }
}

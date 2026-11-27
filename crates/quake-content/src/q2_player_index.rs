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
    let skin = userinfo_get(&info, "skin")
        .unwrap_or("male/grunt")
        .to_string();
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
    if !password.is_empty() && !password.eq_ignore_ascii_case("none") {
        need |= 1;
    }
    if !spectator_password.is_empty() && !spectator_password.eq_ignore_ascii_case("none") {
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
        if !order.is_empty() && order[0] == current && order.len() > 1 {
            let last = order.pop().unwrap();
            order.insert(0, last);
        }
        let next = order
            .first()
            .cloned()
            .unwrap_or_else(|| current.to_string());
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
    table.truncate(limit);
    table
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
    chase_targets: HashMap<u32, Option<u32>>,
}

impl Default for Q2PlayersIndex {
    fn default() -> Self {
        Self {
            director: Q2PlayersDirector::default(),
            spawn_inventories: HashMap::new(),
            coop_carries: HashMap::new(),
            intermission: Intermission::Playing,
            intermission_landmark_player: None,
            chase_targets: HashMap::new(),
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

    /// Current chase target (`Q2PlayerState.chaseTarget`), owned here
    /// because the director state has no chase-target field.
    pub fn chase_target(&self, actor: u32) -> Option<u32> {
        self.chase_targets.get(&actor).copied().flatten()
    }

    pub fn spawn_inventory(&self, actor: u32) -> Option<&[SavedInventoryEntry]> {
        self.spawn_inventories.get(&actor).map(|v| v.as_slice())
    }

    pub fn coop_carry(&self, actor: u32) -> Option<&SavedPlayerCarry> {
        self.coop_carries
            .get(&actor)
            .and_then(|carry| carry.as_ref())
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
    pub fn connect<F: Fn(&str) -> bool>(
        &self,
        mode: &str,
        userinfo: &str,
        banned: F,
    ) -> Connection {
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
        self.spawn_inventories
            .insert(actor, spawn_inventory.clone());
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
                run.inventory = Some(set_inventory(&env.current_inventory, &source, &env.catalog));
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
        let noclip = self
            .director
            .state(actor)
            .map(|s| s.noclip)
            .unwrap_or(false);
        let corpse_index = if noclip {
            None
        } else {
            Some(self.director.next_corpse())
        };
        let put = self.put_in_server(actor, env)?;
        let spectator = self
            .director
            .state(actor)
            .map(|s| s.spectator)
            .unwrap_or(false);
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
    BeforeExitLevel {
        map: String,
    },
    ClampHealth {
        actor: u32,
        to: f64,
    },
    PrepareLevelChange {
        map: String,
        has_landmark: bool,
        server_flags: i32,
    },
    Print {
        text: String,
    },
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
            let pick = intermission_camera_index(env.spots.authored.len(), env.random).unwrap_or(0);
            (env.spots.authored.get(pick).copied(), Some(pick))
        } else {
            (env.spots.start.or(env.spots.deathmatch), None)
        };
        let camera = camera
            .ok_or_else(|| "Q2 intermission has no authored camera or player spawn".to_string())?;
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
                                return Err("Q2 map shuffle index outside rotation".to_string());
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
            run.steps
                .push(CheckRulesStep::BeforeExitLevel { map: map.clone() });
            let mut actors: Vec<u32> = env.healths.keys().copied().collect();
            actors.sort_unstable();
            for actor in actors {
                let (health, maximum) = env.healths[&actor];
                if health > maximum {
                    run.steps
                        .push(CheckRulesStep::ClampHealth { actor, to: maximum });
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

// ---------------------------------------------------------------------------
// Spawn/callbacks/pain/die live orchestration (`Q2Players.spawn`,
// `Q2Players.callbacks`, `playerPain`/`playerDie`/`bodyDie`, `death`/
// `recordDeath`/`tossWeapon` sequencing). Spawn dispatch reuses
// `q2_spawns::execute_player_spawn`; pain is the source no-op
// (`Q2CharacterActor::pain` in `q2_character` carries the same
// semantics); death/body sequencing reuses `q2_character`
// lifecycle plans (`die_body_pose`, `gib_head_body`,
// `body_die_plan`, `combat_traits_after_die`). Host combat/
// inventory/entity writes stay as returned plans (documented
// remainder); no function fakes a trace, drop, or sound.
// ---------------------------------------------------------------------------

/// Live spawn dispatch for the `Q2Players` aggregation
/// (`Q2Players.spawn` delegating to `q2PlayerSpawns.spawn`).
/// Delegates to `q2_spawns::execute_player_spawn` so there is one
/// routing table.
pub fn player_spawn_execution(
    classname: &str,
    mode: &str,
    map_name: &str,
) -> crate::q2_spawns::SpawnExecution {
    crate::q2_spawns::execute_player_spawn(classname, mode, map_name)
}

/// Register the `Q2Players` live callbacks into the live registry
/// (`Q2Players.callbacks` merged table: spawn thinks plus
/// `pain: { player_pain }` and `die: { player_die, body_die }`).
/// Duplicate names fail closed via `SourceCallbacks`.
pub fn register_players_live(
    registry: &mut crate::q2_live_callbacks::Q2LiveCallbacks,
) -> Result<(), String> {
    crate::q2_spawns::register_player_spawns(registry)?;
    use crate::q2_callbacks::CallbackFamily;
    registry.register_family(
        CallbackFamily::Pain,
        &[(
            crate::q2_player::PLAYER_PAIN_CALLBACK,
            crate::q2_player::PLAYER_PAIN_CALLBACK,
        )],
    )?;
    registry.register_family(
        CallbackFamily::Die,
        &[
            (
                crate::q2_player::PLAYER_DIE_CALLBACK,
                crate::q2_player::PLAYER_DIE_CALLBACK,
            ),
            (
                crate::q2_player::BODY_DIE_CALLBACK,
                crate::q2_player::BODY_DIE_CALLBACK,
            ),
        ],
    )?;
    Ok(())
}

/// `playerPain` no-op (`Q2Players.playerPain`). Semantics match
/// `Q2CharacterActor::pain` in `q2_character`; this wrapper exists
/// so the host can route the registered `player_pain` name without
/// inventing a second body.
pub fn player_pain() {}

/// `throwClientHead` head impulse magnitude factor
/// (`damage < 50 ? 0.7 : 1.2`).
pub fn client_head_factor(damage: f64) -> f64 {
    if damage < 50.0 {
        0.7
    } else {
        1.2
    }
}

/// `throwClientHead` impulse from three `random()` draws in source
/// order. `randoms` holds `[rx, ry, rz]` (`host.random()` each).
pub fn client_head_impulse(damage: f64, randoms: [f64; 3]) -> [f64; 3] {
    let m = client_head_factor(damage);
    [
        (randoms[0] * 2.0 - 1.0) * 100.0 * m,
        (randoms[1] * 2.0 - 1.0) * 100.0 * m,
        (200.0 + randoms[2] * 100.0) * m,
    ]
}

/// One `throwClientHead` host write (head model/skin/frame/effects
/// plus origin lift and bounce motion). The head pick
/// (`random < 0.5`) is host-supplied as `head`.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientHeadRun {
    pub head: bool,
    pub model: &'static str,
    pub skin: i32,
    pub frame: i32,
    pub effects: i32,
    pub head_body: crate::q2_character::GibHeadBody,
}

/// `throwClientHead` execution (head pick + impulse + head body).
/// Reuses `q2_character::gib_head_body` for the body write;
/// skin (`1`/`0`) and effects (`2`) are the source values.
pub fn throw_client_head(
    body_origin: [f64; 3],
    body_velocity: [f64; 3],
    damage: f64,
    head: bool,
    randoms: [f64; 3],
) -> ClientHeadRun {
    let impulse = client_head_impulse(damage, randoms);
    let model = if head {
        crate::q2_character::GIB_HEAD_MODEL
    } else {
        crate::q2_character::GIB_SKULL_MODEL
    };
    ClientHeadRun {
        head,
        model,
        skin: if head { 1 } else { 0 },
        frame: 0,
        effects: 2,
        head_body: crate::q2_character::gib_head_body(body_origin, body_velocity, impulse),
    }
}

/// `bodyDie` fallback body execution (`bodyDie` when health < -40):
/// gib sound, four `throwGib` spawns, 48-unit drop, head throw and
/// `canTakeDamage: false`. The 48-unit drop and field copies are
/// host writes; the gib spawns are host remainder plans.
#[derive(Clone, Debug, PartialEq)]
pub struct BodyDieRun {
    pub plan: Option<crate::q2_character::BodyDiePlan>,
    pub gib_count: i32,
    pub gib_model: &'static str,
    pub drop_z: f64,
    pub head: Option<ClientHeadRun>,
    pub can_take_damage: bool,
}

/// `bodyDie` execution over the shared body snapshot. Returns `None`
/// plan when health is at or above the gib threshold; otherwise the
/// gib/drop/head host writes in source order.
pub fn body_die_run(
    health: f64,
    damage: f64,
    body_origin: [f64; 3],
    body_velocity: [f64; 3],
    head: bool,
    randoms: [f64; 3],
) -> BodyDieRun {
    match crate::q2_character::body_die_plan(health) {
        None => BodyDieRun {
            plan: None,
            gib_count: 0,
            gib_model: crate::q2_character::GIB_MEAT_MODEL,
            drop_z: 0.0,
            head: None,
            can_take_damage: true,
        },
        Some(plan) => BodyDieRun {
            gib_count: plan.gib_count,
            gib_model: plan.gib_model,
            drop_z: plan.drop_z,
            head: Some(throw_client_head(
                body_origin,
                body_velocity,
                damage,
                head,
                randoms,
            )),
            plan: Some(plan),
            can_take_damage: false,
        },
    }
}

/// `tossWeapon` drop decision (`tossWeapon` death drop).
/// Host snapshots: `weapon` is the carried Q2 weapon name, `closed_blaster`
/// is `definition.name == "blaster"`, `has_ammo` is the ammo count test
/// (`ammo == null || count != 0`), `quad_until`/`quad_fire_until` are the
/// powerup timestamps, `dm_flags` carries the quad-drop bit (16384),
/// `now` is `host.now()`, `rerelease` selects the quad `immediateTouch`.
#[derive(Clone, Debug, PartialEq)]
pub struct TossWeaponEnv {
    pub mode: String,
    pub use_q2_weapons: bool,
    pub weapon: Option<String>,
    pub closed_blaster: bool,
    pub has_ammo: bool,
    pub quad_until: f64,
    pub quad_fire_until: f64,
    pub dm_flags: i32,
    pub now: f64,
    pub rerelease: bool,
}

/// `tossWeapon` execution record (host remainder: item drops).
#[derive(Clone, Debug, PartialEq)]
pub struct TossWeaponRun {
    pub weapon_item: Option<String>,
    pub weapon_yaw: f64,
    pub drop_quad: bool,
    pub quad_yaw: f64,
    pub quad_expires_at: Option<f64>,
    pub quad_immediate_touch: bool,
    pub drop_quad_fire: bool,
    pub quad_fire_expires_at: Option<f64>,
}

/// `tossWeapon` decision over `toss_spread`/`toss_eligible` kernels.
/// Returns the item drop (with `-spread` yaw) and the quad/quadfire
/// drops (with `+spread` yaw) in source order; the host performs the
/// `items.drop` writes.
pub fn toss_weapon_run(env: &TossWeaponEnv) -> TossWeaponRun {
    let eligible = crate::q2_player::toss_eligible(
        &env.mode,
        env.use_q2_weapons,
        env.closed_blaster,
        env.has_ammo,
    );
    let weapon_item = if eligible {
        env.weapon
            .clone()
            .filter(|w| !crate::q2_player::weapon_toss_excluded(w))
    } else {
        None
    };
    let drop_quad = (env.dm_flags & 16384) != 0 && env.quad_until > env.now + 1.0;
    let drop_quad_fire = env.quad_fire_until > env.now + 1.0;
    let spread = if weapon_item.is_none() {
        0.0
    } else {
        crate::q2_player::toss_spread(drop_quad, drop_quad_fire)
    };
    TossWeaponRun {
        weapon_item: weapon_item.clone(),
        weapon_yaw: if weapon_item.is_some() { -spread } else { 0.0 },
        drop_quad,
        quad_yaw: spread,
        quad_expires_at: if drop_quad {
            Some(env.quad_until)
        } else {
            None
        },
        quad_immediate_touch: drop_quad && env.rerelease,
        drop_quad_fire,
        quad_fire_expires_at: if drop_quad_fire {
            Some(env.quad_fire_until)
        } else {
            None
        },
    }
}

/// Host snapshot for `recordDeath` (`recordDeath` first-death bookkeeping
/// plus the always-run tails). `killer_origin` is the resolved killer
/// body origin (`None` falls back to `fallback_yaw`); `coop` plus
/// `coop_carry` drive the key refresh; `powered_armor` mirrors
/// `armor.powered.kind != "none"`; `pain_daemons` counts live
/// `pain daemon` trackers keyed on the victim (host remainder).
#[derive(Clone, Debug, PartialEq)]
pub struct RecordDeathEnv {
    pub now: f64,
    pub mode: String,
    pub victim_origin: [f64; 3],
    pub killer_origin: Option<[f64; 3]>,
    pub fallback_yaw: f64,
    pub powered_armor: bool,
    pub coop: bool,
    pub coop_carry: Option<crate::q2_checkpoint::SavedPlayerCarry>,
    pub current_inventory: Vec<crate::q2_checkpoint::SavedInventoryEntry>,
    pub catalog: Vec<(String, f64)>,
    pub pain_daemons: Vec<u32>,
}

/// `recordDeath` execution record (host remainder: obituary print,
/// toss drops, inventory clear, scoreboard emit, powerup clear,
/// pain-daemon removal, death hook).
#[derive(Clone, Debug, PartialEq)]
pub struct RecordDeathRun {
    pub first: bool,
    pub respawn_time: f64,
    pub clear_flags_mask: i32,
    pub clear_powered_armor: bool,
    pub killer_yaw: f64,
    pub obituary: bool,
    pub toss: Option<TossWeaponRun>,
    pub coop_keys: Option<Vec<crate::q2_checkpoint::SavedInventoryEntry>>,
    pub clear_inventory: Vec<crate::q2_checkpoint::SavedInventoryEntry>,
    pub show_scores: bool,
    pub scoreboard: bool,
    pub clear_powerups: bool,
    pub invulnerable: bool,
    pub pain_daemons: Vec<u32>,
    pub death_hook: bool,
}

/// `clearDeathInventory` (`setInventory([],)`): zero every current
/// entry. `catalog` refreshes capacities exactly as `setInventory`.
pub fn clear_death_inventory(
    current: &[crate::q2_checkpoint::SavedInventoryEntry],
    catalog: &[(String, f64)],
) -> Vec<crate::q2_checkpoint::SavedInventoryEntry> {
    set_inventory(current, &[], catalog)
}

/// `clearPowerups` invulnerability leg (`invulnerable = god`).
/// The item clear itself is host remainder (`items.clearPowerups`).
pub fn clear_powerups_invulnerable(god: bool) -> bool {
    god
}

/// Host snapshot for `death` (`death` pose/gib/death-anim sequencing).
/// `animate_q2` gates the pose/motion/gib legs; `ducked` selects the
/// death frame pair; `flags` carries `0x10000` (gib sound gate);
/// `god` drives the final invulnerability.
#[derive(Clone, Debug, PartialEq)]
pub struct DeathEnv {
    pub now: f64,
    pub health: f64,
    pub damage: f64,
    pub animate_q2: bool,
    pub ducked: bool,
    pub flags: i32,
    pub god: bool,
    pub body_origin: [f64; 3],
    pub body_angles: [f64; 3],
    pub body_bounds_min: [f64; 3],
    pub body_bounds_max: [f64; 3],
    pub body_velocity: [f64; 3],
    pub record: RecordDeathEnv,
    pub toss: TossWeaponEnv,
    pub gib_head: bool,
    pub gib_randoms: [f64; 3],
    pub death_sound_random: f64,
}

/// `death` execution record (host remainder: pose write, toss motion,
/// gib spawns, head throw, sounds, link/show).
#[derive(Clone, Debug, PartialEq)]
pub struct DeathRun {
    pub record: RecordDeathRun,
    pub pose: Option<crate::q2_character::DieBodyPose>,
    pub gib: bool,
    pub gib_head: Option<ClientHeadRun>,
    pub gib_sound: bool,
    pub death_frames: Option<(i32, i32)>,
    pub death_sound: Option<String>,
    pub server_flags_or: i32,
    pub can_take_damage: bool,
    pub invulnerable: bool,
    pub link: bool,
    pub show: bool,
}

impl Q2PlayersIndex {
    /// `recordDeath` execution over the director table. First-death
    /// bookkeeping (respawn stamp, killer yaw, obituary/toss flags,
    /// coop key refresh, inventory clear, scoreboard) runs only on
    /// the first death; `dead`, powerup clear, pain-daemon removal
    /// and the death hook run on every call. Returns `Err` when the
    /// actor is not admitted, mirroring `context()`'s throw.
    pub fn record_death(
        &mut self,
        actor: u32,
        env: &RecordDeathEnv,
    ) -> Result<RecordDeathRun, String> {
        if self.director.state(actor).is_none() {
            return Err("Q2 player has not been admitted".to_string());
        }
        let first = self.director.state(actor).map(|s| !s.dead).unwrap_or(true);
        let killer_yaw = match env.killer_origin {
            None => env.fallback_yaw,
            Some(killer) => {
                crate::q2_player::killer_yaw(env.victim_origin, killer, env.fallback_yaw)
            }
        };
        let god = self.director.state(actor).map(|s| s.god).unwrap_or(false);
        let mut coop_keys: Option<Vec<crate::q2_checkpoint::SavedInventoryEntry>> = None;
        if first && env.coop {
            if let Some(carry) = env.coop_carry.clone() {
                let refreshed = refresh_carry_keys(&carry.inventory, &env.current_inventory, false);
                if let Some(stored) = self.coop_carries.get_mut(&actor).and_then(|c| c.as_mut()) {
                    stored.inventory = refreshed.clone();
                }
                coop_keys = Some(refreshed);
            }
        }
        let show_scores = env.mode == "deathmatch" && first;
        if first {
            if let Some(state) = self.director.state_mut(actor) {
                state.respawn_time = crate::q2_player::death_respawn_time(env.now);
                state.killer_yaw = killer_yaw;
                state.show_scores = show_scores;
            }
        }
        if let Some(state) = self.director.state_mut(actor) {
            state.dead = true;
        }
        // `tossWeapon` runs inside `recordDeath` in TS; the real
        // drop env (`DeathEnv::toss`) is attached by `death` below.
        // Standalone callers attach it via `toss_weapon_run`.
        Ok(RecordDeathRun {
            first,
            respawn_time: crate::q2_player::death_respawn_time(env.now),
            clear_flags_mask: 4096,
            clear_powered_armor: first && env.powered_armor,
            killer_yaw,
            obituary: first,
            toss: None,
            coop_keys,
            clear_inventory: if first {
                clear_death_inventory(&env.current_inventory, &env.catalog)
            } else {
                Vec::new()
            },
            show_scores,
            scoreboard: show_scores,
            clear_powerups: true,
            invulnerable: god,
            pain_daemons: env.pain_daemons.clone(),
            death_hook: true,
        })
    }

    /// `death` execution (`player_die` target). When `animate_q2`
    /// is false the pose/motion/gib legs are skipped and only
    /// `recordDeath` runs; otherwise the pose write, toss motion and
    /// `canTakeDamage` precede `recordDeath`, then the gib storm
    /// (`health < -40 && !gibbed` with the `0x10000` sound gate) or
    /// the first-death animation (`death_animation` + 1 mod 3) runs.
    /// Returns `Err` when not admitted.
    pub fn death(&mut self, actor: u32, env: &DeathEnv) -> Result<DeathRun, String> {
        if self.director.state(actor).is_none() {
            return Err("Q2 player has not been admitted".to_string());
        }
        if !env.animate_q2 {
            let record = self.record_death(actor, &env.record)?;
            let toss = toss_weapon_run(&env.toss);
            let record = RecordDeathRun {
                toss: Some(toss),
                ..record
            };
            return Ok(DeathRun {
                record,
                pose: None,
                gib: false,
                gib_head: None,
                gib_sound: false,
                death_frames: None,
                death_sound: None,
                server_flags_or: 0,
                can_take_damage: true,
                invulnerable: env.god,
                link: false,
                show: false,
            });
        }
        let pose = crate::q2_character::die_body_pose(
            env.body_angles,
            env.body_bounds_min,
            env.body_bounds_max,
        );
        let gibbed = self
            .director
            .state(actor)
            .map(|s| s.gibbed)
            .unwrap_or(false);
        let record = self.record_death(actor, &env.record)?;
        let toss = toss_weapon_run(&env.toss);
        let gib_gate = env.health < crate::q2_character::GIB_HEALTH && !gibbed;
        if gib_gate {
            let gib_sound = (env.flags & 0x10000) == 0;
            let head = throw_client_head(
                env.body_origin,
                env.body_velocity,
                env.damage,
                env.gib_head,
                env.gib_randoms,
            );
            if let Some(state) = self.director.state_mut(actor) {
                state.gibbed = true;
            }
            let record = RecordDeathRun {
                toss: Some(toss),
                ..record
            };
            Ok(DeathRun {
                record,
                pose: Some(pose),
                gib: true,
                gib_head: Some(head),
                gib_sound,
                death_frames: None,
                death_sound: None,
                server_flags_or: 2,
                can_take_damage: false,
                invulnerable: true,
                link: true,
                show: true,
            })
        } else if record.first {
            let index = self.director.advance_death_animation();
            let frames = crate::q2_player::death_animation_frame(env.ducked, index);
            if let Some(state) = self.director.state_mut(actor) {
                state.animation_priority = 5;
                state.animation_end = frames.1;
            }
            let sound = crate::q2_character::death_sound_path(env.death_sound_random);
            let record = RecordDeathRun {
                toss: Some(toss),
                ..record
            };
            Ok(DeathRun {
                record,
                pose: Some(pose),
                gib: false,
                gib_head: None,
                gib_sound: false,
                death_frames: Some(frames),
                death_sound: Some(sound),
                server_flags_or: 2,
                can_take_damage: true,
                invulnerable: env.god,
                link: true,
                show: true,
            })
        } else {
            let record = RecordDeathRun {
                toss: Some(toss),
                ..record
            };
            Ok(DeathRun {
                record,
                pose: Some(pose),
                gib: false,
                gib_head: None,
                gib_sound: false,
                death_frames: None,
                death_sound: None,
                server_flags_or: 2,
                can_take_damage: true,
                invulnerable: env.god,
                link: true,
                show: true,
            })
        }
    }

    /// `playerDie` callback body (delegates to `death`, TS
    /// `playerDie = (entity, game, reaction) => this.death(...)`).
    pub fn player_die(&mut self, actor: u32, env: &DeathEnv) -> Result<DeathRun, String> {
        self.death(actor, env)
    }

    /// `bodyDie` execution (`bodyDie` over the corpse body).
    /// Returns the gib/drop/head host writes when health is below
    /// the gib threshold; `Err` when not admitted is not
    /// applicable (foreign corpses are host-routed), so admission
    /// is not checked here — the host routes foreign actors.
    pub fn body_die(
        &self,
        health: f64,
        damage: f64,
        body_origin: [f64; 3],
        body_velocity: [f64; 3],
        head: bool,
        randoms: [f64; 3],
    ) -> BodyDieRun {
        body_die_run(health, damage, body_origin, body_velocity, head, randoms)
    }
}

// ---------------------------------------------------------------------------
// Per-frame / damage / chase orchestration (`afterClientThink`,
// `beginFrame`/`deadFrame`, `endFrame`, `recordDamage`, `weaponEvent`,
// `teleportPlayer`, `chase`/`updateChase`). Host entity/combat writes
// stay as returned records; sibling legs (build view / damage feedback
// in `q2_view`, world/falling in `q2_environment`, weapon turn in
// `q2_weapon_turn`, chat/commands in `q2_commands`, obituary text in
// `q2_obituary`) are reused, not duplicated. The director state has no
// `chaseTarget` field, so chase targets live in a map owned here,
// mirroring `spawn_inventories`/`coop_carries`.
// ---------------------------------------------------------------------------

use crate::q2_weapon_turn::{
    begin_q2_weapon_turn, early_q2_weapon_turn, latch_q2_weapon_buttons, Q2WeaponTurnState,
};

/// `recordDamage` host snapshot. `reaction` is `"death"` for the death
/// reaction (feedback skipped, `lastAttack` still stored);
/// `feedback` carries the Q2 feedback split (`blood`/`armor`/
/// `power_armor`/`knockback` when present).
#[derive(Clone, Debug, PartialEq)]
pub struct RecordDamageEnv {
    pub now: f64,
    pub is_death: bool,
    pub applied_damage: f64,
    pub knockback: f64,
    pub point: [f64; 3],
    pub feedback: Option<(f64, f64, f64, f64)>,
}

/// `recordDamage` execution record.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordDamageRun {
    pub stored_attack: bool,
    pub damage_blood: f64,
    pub damage_armor: f64,
    pub damage_power_armor: f64,
    pub power_armor_time: Option<f64>,
    pub damage_knockback: f64,
    pub damage_from: [f64; 3],
}

/// `weaponEvent` execution record (player-animation leg).
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponEventRun {
    pub handled: bool,
    pub frame: Option<i32>,
}

/// `teleportPlayer` execution record.
#[derive(Clone, Debug, PartialEq)]
pub struct TeleportRun {
    pub event: String,
    pub movement: MovementChange,
}

impl Q2PlayersIndex {
    fn weapon_turn_state(&self, actor: u32) -> Result<Q2WeaponTurnState, String> {
        let state = self
            .director
            .state(actor)
            .ok_or_else(|| "Q2 player has not been admitted".to_string())?;
        Ok(Q2WeaponTurnState {
            buttons: state.buttons as i64,
            latched_buttons: state.latched_buttons as i64,
            weapon_thunk: state.weapon_thunk,
        })
    }

    fn write_weapon_turn(&mut self, actor: u32, turn: &Q2WeaponTurnState) {
        if let Some(state) = self.director.state_mut(actor) {
            state.buttons = turn.buttons as i32;
            state.latched_buttons = turn.latched_buttons as i32;
            state.weapon_thunk = turn.weapon_thunk;
        }
    }

    /// `recordDamage` execution: stores `lastAttack` (host remainder),
    /// then accumulates blood/armor/power-armor/knockback feedback and
    /// the damage source point. Unadmitted actors are a no-op (TS
    /// early return); death reactions skip the accumulators.
    pub fn record_damage(&mut self, actor: u32, env: &RecordDamageEnv) -> RecordDamageRun {
        let admitted = self.director.state(actor).is_some();
        let (blood, armor, power_armor, knockback) = match env.feedback {
            Some((blood, armor, power_armor, knockback)) => (blood, armor, power_armor, knockback),
            None => (env.applied_damage, 0.0, 0.0, env.knockback),
        };
        if !admitted || env.is_death {
            return RecordDamageRun {
                stored_attack: admitted,
                damage_blood: 0.0,
                damage_armor: 0.0,
                damage_power_armor: 0.0,
                power_armor_time: None,
                damage_knockback: 0.0,
                damage_from: [0.0, 0.0, 0.0],
            };
        }
        let power_armor_time = if power_armor > 0.0 {
            Some(env.now + 0.2)
        } else {
            None
        };
        if let Some(state) = self.director.state_mut(actor) {
            state.damage_blood += blood;
            state.damage_armor += armor;
            state.damage_power_armor += power_armor;
            if let Some(until) = power_armor_time {
                state.power_armor_time = until;
            }
            state.damage_knockback += knockback;
            state.damage_from = env.point;
        }
        RecordDamageRun {
            stored_attack: true,
            damage_blood: blood,
            damage_armor: armor,
            damage_power_armor: power_armor,
            power_armor_time,
            damage_knockback: knockback,
            damage_from: env.point,
        }
    }

    /// `weaponEvent` execution (player-animation leg): attack priority
    /// 4, pain 3, anything else 6; the entity frame write is host
    /// remainder. Returns `Err` when not admitted.
    pub fn weapon_event(
        &mut self,
        actor: u32,
        priority: &str,
        first: i32,
        last: i32,
    ) -> Result<WeaponEventRun, String> {
        if self.director.state(actor).is_none() {
            return Err("Q2 player has not been admitted".to_string());
        }
        let animation_priority = match priority {
            "attack" => 4,
            "pain" => 3,
            _ => 6,
        };
        if let Some(state) = self.director.state_mut(actor) {
            state.animation_priority = animation_priority;
            state.animation_end = last;
        }
        Ok(WeaponEventRun {
            handled: true,
            frame: Some(first),
        })
    }

    /// `teleportPlayer` execution: teleport event stamp plus the
    /// 160 ms teleport movement hold.
    pub fn teleport_player(
        &mut self,
        actor: u32,
        origin: [f64; 3],
        angles: [f64; 3],
        command_angles: [f64; 3],
    ) -> Result<TeleportRun, String> {
        if self.director.state(actor).is_none() {
            return Err("Q2 player has not been admitted".to_string());
        }
        let spectator = self
            .director
            .state(actor)
            .map(|s| s.spectator)
            .unwrap_or(false);
        if let Some(state) = self.director.state_mut(actor) {
            state.event = "q2:player-teleport".to_string();
        }
        Ok(TeleportRun {
            event: "q2:player-teleport".to_string(),
            movement: MovementChange::Spawn {
                origin,
                velocity: [0.0, 0.0, 0.0],
                angles,
                command_angles,
                hold_milliseconds: 160,
                spectator,
            },
        })
    }
}

/// Host snapshot for `beginFrame`. `latched_buttons` is read before
/// the weapon turn; `spectator` is the live flag.
#[derive(Clone, Debug, PartialEq)]
pub struct BeginFrameEnv {
    pub mode: String,
    pub now: f64,
    pub deathmatch_flags: i32,
    pub latched_buttons: i32,
    pub dead: bool,
}

/// `beginFrame` execution record.
#[derive(Clone, Debug, PartialEq)]
pub struct BeginFrameRun {
    pub intermission: bool,
    pub spectator_respawn: bool,
    pub weapon_tick: Option<bool>,
    pub dead_respawn: bool,
    pub trail: bool,
    pub clear_latch: bool,
}

impl Q2PlayersIndex {
    /// `beginFrame` execution over the `begin_frame_plan` routing and
    /// the shared weapon-turn kernel. Intermission, spectator-respawn
    /// and dead legs short-circuit in TS order; the trail emit is
    /// host remainder (flag here); the button latch is cleared when
    /// `clear_latch` is set.
    pub fn begin_frame(
        &mut self,
        actor: u32,
        env: &BeginFrameEnv,
    ) -> Result<BeginFrameRun, String> {
        let (requested, spectator, respawn_time, use_weapons) = self
            .director
            .state(actor)
            .ok_or_else(|| "Q2 player has not been admitted".to_string())
            .map(|s| {
                (
                    s.requested_spectator,
                    s.spectator,
                    s.respawn_time,
                    s.use_q2_weapons,
                )
            })?;
        let intermission = !matches!(self.intermission, Intermission::Playing);
        let plan = crate::q2_player::begin_frame_plan(
            &env.mode,
            intermission,
            requested,
            spectator,
            env.now,
            respawn_time,
            env.dead,
            use_weapons,
            env.deathmatch_flags,
            env.latched_buttons,
        );
        let weapon_tick = if plan.weapon_tick {
            let mut turn = self.weapon_turn_state(actor)?;
            let mut ticks: Vec<bool> = Vec::new();
            {
                let mut tick = |latched: bool| ticks.push(latched);
                begin_q2_weapon_turn(&mut turn, use_weapons && !spectator, &mut tick);
            }
            self.write_weapon_turn(actor, &turn);
            ticks.into_iter().next()
        } else {
            None
        };
        if plan.clear_latch {
            if let Some(state) = self.director.state_mut(actor) {
                state.latched_buttons = 0;
            }
        }
        Ok(BeginFrameRun {
            intermission: plan.intermission,
            spectator_respawn: plan.spectator_respawn,
            weapon_tick,
            dead_respawn: plan.dead_respawn,
            trail: plan.trail,
            clear_latch: plan.clear_latch,
        })
    }

    /// `deadFrame` execution: respawn readiness past `respawnTime`
    /// with the deathmatch button mask (or the dm-flag 1024 auto-
    /// respawn). Clears the latch on respawn.
    pub fn dead_frame(
        &mut self,
        actor: u32,
        mode: &str,
        now: f64,
        deathmatch_flags: i32,
    ) -> Result<bool, String> {
        let (respawn_time, latched) = self
            .director
            .state(actor)
            .ok_or_else(|| "Q2 player has not been admitted".to_string())
            .map(|s| (s.respawn_time, s.latched_buttons))?;
        let ready = now > respawn_time
            && crate::q2_character::respawn_ready(mode == "deathmatch", deathmatch_flags, latched);
        if ready {
            if let Some(state) = self.director.state_mut(actor) {
                state.latched_buttons = 0;
            }
        }
        Ok(ready)
    }
}

/// Host snapshot for `afterClientThink`.
#[derive(Clone, Debug, PartialEq)]
pub struct AfterClientThinkEnv {
    pub buttons: i32,
    pub up_move: i32,
    pub now: f64,
    pub use_q2_weapons: bool,
    pub watchers: Vec<(u32, Option<u32>)>,
}

/// `afterClientThink` execution record.
#[derive(Clone, Debug, PartialEq)]
pub struct AfterClientThinkRun {
    pub intermission: bool,
    pub chase_toggle: bool,
    pub chase_step: bool,
    pub weapon_tick: Option<bool>,
    pub watcher_updates: Vec<u32>,
}

impl Q2PlayersIndex {
    /// `afterClientThink` execution: button latch, intermission
    /// short-circuit, spectator chase legs (attack toggle clears the
    /// attack latch; up-move jump edge steps), early weapon turn for
    /// armed non-spectators, and the watcher chase-refresh list.
    /// Chase geometry itself runs in `update_chase`; weapon ticks
    /// and chase moves are host remainder.
    pub fn after_client_think(
        &mut self,
        actor: u32,
        env: &AfterClientThinkEnv,
    ) -> Result<AfterClientThinkRun, String> {
        if self.director.state(actor).is_none() {
            return Err("Q2 player has not been admitted".to_string());
        }
        let mut run = AfterClientThinkRun {
            intermission: false,
            chase_toggle: false,
            chase_step: false,
            weapon_tick: None,
            watcher_updates: Vec::new(),
        };
        let mut turn = self.weapon_turn_state(actor)?;
        latch_q2_weapon_buttons(&mut turn, env.buttons as i64);
        self.write_weapon_turn(actor, &turn);
        if self.intermission_button(actor, env.now) {
            run.intermission = true;
            return Ok(run);
        }
        let spectator = self
            .director
            .state(actor)
            .map(|s| s.spectator)
            .unwrap_or(false);
        if spectator {
            let latched = self
                .director
                .state(actor)
                .map(|s| s.latched_buttons)
                .unwrap_or(0);
            if latched & 1 != 0 {
                if let Some(state) = self.director.state_mut(actor) {
                    state.latched_buttons &= !1;
                }
                run.chase_toggle = true;
            }
            if env.up_move >= 10 {
                let held = self
                    .director
                    .state(actor)
                    .map(|s| s.jump_held)
                    .unwrap_or(false);
                if !held {
                    if let Some(state) = self.director.state_mut(actor) {
                        state.jump_held = true;
                    }
                    run.chase_step = true;
                }
            } else if let Some(state) = self.director.state_mut(actor) {
                state.jump_held = false;
            }
        } else if env.use_q2_weapons {
            let mut turn = self.weapon_turn_state(actor)?;
            let mut ticks: Vec<bool> = Vec::new();
            {
                let mut tick = |latched: bool| ticks.push(latched);
                early_q2_weapon_turn(&mut turn, &mut tick);
            }
            self.write_weapon_turn(actor, &turn);
            run.weapon_tick = ticks.into_iter().next();
        }
        for (watcher, target) in &env.watchers {
            if *target == Some(actor) {
                run.watcher_updates.push(*watcher);
            }
        }
        Ok(run)
    }
}

/// `endFrame` view roll (`roll` from the right-vector speed, clamped
/// to `rollAngle`).
pub fn view_roll(side: f64, roll_speed: f64, roll_angle: f64) -> f64 {
    (if side < 0.0 { -1.0 } else { 1.0 }) * (side.abs() * roll_angle / roll_speed).min(roll_angle)
}

/// `updateBob` step: speed below 5 zeroes bob; grounded bob rates
/// follow the 210/100 speed bands; time always advances.
pub fn update_bob(speed: f64, grounded: bool, bob_time: f64, bob_move: f64) -> (f64, f64) {
    let (time, mov) = if speed < 5.0 {
        (0.0, 0.0)
    } else if grounded {
        let mov = if speed > 210.0 {
            0.25
        } else if speed > 100.0 {
            0.125
        } else {
            0.0625
        };
        (bob_time + mov, mov)
    } else {
        (bob_time + bob_move, bob_move)
    };
    (time, mov)
}

/// Footstep edge (`state.event == ""`, grounded, speed > 225 and the
/// bob-time trunc crossed).
pub fn footstep_edge(
    event_empty: bool,
    grounded: bool,
    speed: f64,
    bob_time: f64,
    bob_move: f64,
    ducked: bool,
) -> bool {
    if !event_empty || !grounded || speed <= 225.0 {
        return false;
    }
    let cycle = (if ducked { bob_time * 4.0 } else { bob_time }).trunc();
    (bob_time + bob_move).trunc() != cycle
}

/// `endFrame` entity-event code for a state event; `None` emits an
/// effect instead.
pub fn event_code(event: &str) -> Option<i32> {
    match event {
        "q2:footstep" => Some(2),
        "q2:fall-short" => Some(3),
        "q2:fall" => Some(4),
        "q2:fall-far" => Some(5),
        "q2:player-teleport" => Some(6),
        _ => None,
    }
}

/// Scoreboard blink (`showScores && (round(now*10) & 31) == 0`).
pub fn scoreboard_blink(show_scores: bool, now: f64) -> bool {
    show_scores && (now * 10.0).round() as i64 & 31 == 0
}

/// Host snapshot for `endFrame` (pose/view legs stay host-driven;
/// roll/bob/footstep/event/blink are computed here).
#[derive(Clone, Debug, PartialEq)]
pub struct EndFrameEnv {
    pub now: f64,
    pub velocity: [f64; 3],
    pub right_dot: f64,
    pub roll_speed: f64,
    pub roll_angle: f64,
    pub grounded: bool,
    pub ducked: bool,
    pub animate_q2: bool,
    pub invulnerability_until: f64,
    pub body_origin: [f64; 3],
}

/// `endFrame` execution record.
#[derive(Clone, Debug, PartialEq)]
pub struct EndFrameRun {
    pub intermission_view: bool,
    pub invulnerable: bool,
    pub roll: f64,
    pub pose_roll: f64,
    pub bob_time: f64,
    pub bob_move: f64,
    pub footstep: bool,
    pub event_code: Option<i32>,
    pub clear_event: bool,
    pub scoreboard: bool,
    pub old_velocity: [f64; 3],
}

impl Q2PlayersIndex {
    /// `endFrame` execution: intermission view-only leg, god/
    /// invulnerability trait, view roll, bob advance, footstep edge
    /// and event-code mapping, scoreboard blink. World/falling,
    /// damage-feedback, view, effect and animation legs are sibling
    /// legs (`q2_environment`/`q2_view`) the host runs around this
    /// record.
    pub fn end_frame(&mut self, actor: u32, env: &EndFrameEnv) -> Result<EndFrameRun, String> {
        let (god, show_scores, bob_time, bob_move, event) = self
            .director
            .state(actor)
            .ok_or_else(|| "Q2 player has not been admitted".to_string())
            .map(|s| {
                (
                    s.god,
                    s.show_scores,
                    s.bob_time,
                    s.bob_move,
                    s.event.clone(),
                )
            })?;
        let intermission = !matches!(self.intermission, Intermission::Playing);
        let speed = (env.velocity[0] * env.velocity[0] + env.velocity[1] * env.velocity[1]).sqrt();
        let roll = view_roll(env.right_dot, env.roll_speed, env.roll_angle);
        let (next_time, next_move) = update_bob(speed, env.grounded, bob_time, bob_move);
        if let Some(state) = self.director.state_mut(actor) {
            state.bob_time = next_time;
            state.bob_move = next_move;
        }
        let footstep = footstep_edge(
            event.is_empty(),
            env.grounded,
            speed,
            next_time,
            next_move,
            env.ducked,
        );
        let resolved = if footstep { "q2:footstep" } else { &event };
        let code = if resolved.is_empty() {
            None
        } else {
            event_code(resolved)
        };
        let clear_event = !resolved.is_empty() || footstep;
        if clear_event {
            if let Some(state) = self.director.state_mut(actor) {
                state.event = String::new();
            }
        }
        Ok(EndFrameRun {
            intermission_view: intermission,
            invulnerable: god || env.invulnerability_until > env.now,
            roll,
            pose_roll: if env.animate_q2 { roll * 4.0 } else { 0.0 },
            bob_time: next_time,
            bob_move: next_move,
            footstep,
            event_code: code,
            clear_event,
            scoreboard: scoreboard_blink(show_scores, env.now),
            old_velocity: env.velocity,
        })
    }
}

/// `chase` execution record (emit + movement remainder).
#[derive(Clone, Debug, PartialEq)]
pub struct ChaseRun {
    pub target: Option<u32>,
    pub show_empty: bool,
    pub noclip: bool,
}

/// Chase desired point: 30 units behind the target eye, floored one
/// unit above the body and 16 units up when airborne. Traces and the
/// ceiling/floor adjustments are host remainder (`*clamped` applies
/// their fraction results).
pub fn chase_desired(
    target_origin: [f64; 3],
    view_height: f64,
    forward: [f64; 3],
    grounded: bool,
) -> [f64; 3] {
    let eye = [
        target_origin[0],
        target_origin[1],
        target_origin[2] + view_height,
    ];
    let behind = [
        eye[0] - forward[0] * 30.0,
        eye[1] - forward[1] * 30.0,
        eye[2] - forward[2] * 30.0,
    ];
    [
        behind[0],
        behind[1],
        behind[2].max(target_origin[2] + 20.0) + if grounded { 0.0 } else { 16.0 },
    ]
}

/// Apply ceiling/floor trace outcomes (`fraction < 1` shifts by the
/// 6-unit leg).
pub fn chase_clamped(
    desired: [f64; 3],
    forward: [f64; 3],
    ceiling: Option<([f64; 3], f64)>,
    floor: Option<([f64; 3], f64)>,
) -> [f64; 3] {
    let mut goal = desired;
    if let Some((end, fraction)) = ceiling {
        if fraction < 1.0 {
            goal = [
                end[0] + forward[0] * 2.0,
                end[1] + forward[1] * 2.0,
                end[2] - 6.0,
            ];
        }
    }
    if let Some((end, fraction)) = floor {
        if fraction < 1.0 {
            goal = [end[0], end[1], end[2] + 6.0];
        }
    }
    goal
}

/// `updateChase` execution record. A missing/disconnected/spectator
/// target re-runs `chase` from the old target; otherwise the
/// freeze-at-goal movement is host remainder.
#[derive(Clone, Debug, PartialEq)]
pub struct UpdateChaseRun {
    pub rechase: Option<u32>,
    pub goal: Option<[f64; 3]>,
    pub angles: Option<[f64; 3]>,
    pub view_height_zero: bool,
}

impl Q2PlayersIndex {
    /// `chase` execution over the director table; stores the target
    /// in the index-owned map and emits the noclip remainder flag.
    pub fn chase(&mut self, actor: u32, direction: i32, toggle: bool) -> Result<ChaseRun, String> {
        let from = self.chase_target(actor);
        if toggle && from.is_some() {
            self.chase_targets.insert(actor, None);
            return Ok(ChaseRun {
                target: None,
                show_empty: false,
                noclip: true,
            });
        }
        let result = self.director.chase(actor, direction, toggle, from)?;
        self.chase_targets.insert(actor, result.target);
        Ok(ChaseRun {
            target: result.target,
            show_empty: result.show_empty,
            noclip: result.target.is_none(),
        })
    }

    /// `updateChase` execution: validates the stored target against
    /// the live table, then returns the freeze goal/angles.
    pub fn update_chase(
        &mut self,
        actor: u32,
        target_origin: [f64; 3],
        target_view_height: f64,
        forward: [f64; 3],
        grounded: bool,
        dead: bool,
        killer_yaw: f64,
        view_angles: [f64; 3],
    ) -> Result<UpdateChaseRun, String> {
        let target = self.chase_target(actor);
        let valid = target
            .and_then(|t| self.director.state(t))
            .map(|s| s.connected && !s.spectator)
            .unwrap_or(false);
        if !valid {
            if target.is_some() {
                self.chase_targets.insert(actor, None);
                return Ok(UpdateChaseRun {
                    rechase: target,
                    goal: None,
                    angles: None,
                    view_height_zero: false,
                });
            }
            return Ok(UpdateChaseRun {
                rechase: None,
                goal: None,
                angles: None,
                view_height_zero: false,
            });
        }
        let desired = chase_desired(target_origin, target_view_height, forward, grounded);
        let angles = if dead {
            [-15.0, killer_yaw, 40.0]
        } else {
            view_angles
        };
        Ok(UpdateChaseRun {
            rechase: None,
            goal: Some(desired),
            angles: Some(angles),
            view_height_zero: true,
        })
    }
}

/// `applyScore` routing decision: without a score hook the change is
/// applied directly; with one the scorer is the victim itself for
/// self-scores, else the attacker (missing scorer errors in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScoreRoute {
    Direct,
    HookSelf,
    HookAttacker,
}

pub fn score_route(has_hook: bool, scorer_is_self: bool) -> ScoreRoute {
    if !has_hook {
        ScoreRoute::Direct
    } else if scorer_is_self {
        ScoreRoute::HookSelf
    } else {
        ScoreRoute::HookAttacker
    }
}

/// `selectTeleportSpawn` wrapper over the `spawn_placement` kernel
/// (no landmark, no override).
pub fn select_teleport_spawn(
    spot_origin: [f64; 3],
    spot_angles: [f64; 3],
) -> crate::q2_player::SpawnPlacement {
    crate::q2_player::spawn_placement(None, spot_origin, spot_angles, None)
}

/// `copyToBodyQueue` corpse-slot wrapper (advances the index).
pub fn next_body_corpse(
    index: &mut Q2PlayersIndex,
    _actor: u32,
) -> crate::q2_player::CopyToBodyPlan {
    crate::q2_player::copy_to_body_plan(index.director.next_corpse())
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! LMCTF console cvar definitions and rule binding.
//! Port of `src/settings/server/lmctf-cvars.ts`. The Q2 operator
//! console is ported at the bottom (`src/app/bootstrap/q2-console.ts`).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use quake_content::q2_lmctf_types::LmctfRules;
use quake_content::q2_player::q2_userinfo;
use quake_core::command_buffer::{CommandBuffer, CommandHandler, CommandInvocation};
use quake_core::cvars::{CvarFlag, CvarRegistry};

use crate::scores::q2_operator_player_name;

/// LMCTF `ctfflags` bit constants (`lmctf60/q_shared.h:1055-1070`).
pub const CTF_TEAM_RESET: i32 = 4;
pub const CTF_TEAM_ARMOR_PROTECT: i32 = 1024;
pub const CTF_DM_POWER_ARMOR_STRENGTH: i32 = 2048;
pub const CTF_RANDOM_MAPS: i32 = 4096;

/// LMCTF `disabled_weps` bitmask constants (`lmctf60/g_local.h:136-138`, `g_items.c:1267-1321`).
pub const DIS_BFG: i32 = 1;
pub const DIS_HYPERBLASTER: i32 = 2;
pub const DIS_RAILGUN: i32 = 4;
pub const DIS_ROCKETLAUNCHER: i32 = 8;
pub const DIS_GRENADELAUNCHER: i32 = 16;
pub const DIS_CHAINGUN: i32 = 32;
pub const DIS_MACHINEGUN: i32 = 64;
pub const DIS_SUPERSHOTGUN: i32 = 128;
pub const DIS_SHOTGUN: i32 = 256;
pub const DIS_PLASMA: i32 = 512;

/// Whether a weapon classname should be freed on spawn under LMCTF `disabled_weps`
/// (`lmctf60/g_items.c:1267-1321`).
pub fn lmctf_weapon_disabled(disabled_weapons: i32, classname: &str) -> bool {
    if disabled_weapons == 0 {
        return false;
    }
    let bit = match classname {
        "weapon_bfg" => DIS_BFG,
        "weapon_hyperblaster" => DIS_HYPERBLASTER,
        "weapon_railgun" => DIS_RAILGUN,
        "weapon_rocketlauncher" => DIS_ROCKETLAUNCHER,
        "weapon_grenadelauncher" => DIS_GRENADELAUNCHER,
        "weapon_chaingun" => DIS_CHAINGUN,
        "weapon_machinegun" => DIS_MACHINEGUN,
        "weapon_supershotgun" => DIS_SUPERSHOTGUN,
        "weapon_shotgun" => DIS_SHOTGUN,
        "weapon_plasma" => DIS_PLASMA,
        _ => return false,
    };
    (disabled_weapons & bit) != 0
}

/// Whether `CTF_TEAM_RESET (4)` clears non-observer player teams on level transition
/// (`lmctf60/p_client.c:1164-1172`).
pub fn should_reset_teams_on_map_change(ctf_flags: i32) -> bool {
    (ctf_flags & CTF_TEAM_RESET) != 0
}

/// Apply `CTF_TEAM_RESET (4)` on a level transition: resets red (1) / blue (2)
/// players to undefined (0) while leaving observers untouched.
pub fn reset_team_on_map_change(ctf_flags: i32, team: i32) -> i32 {
    if should_reset_teams_on_map_change(ctf_flags) && (team == 1 || team == 2) {
        0
    } else {
        team
    }
}

/// One parsed LMCTF `maplist.txt` row (`MapInfo` in `lmctf60/g_save.c:285-303`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LmctfMapEntry {
    pub map_name: String,
    pub min_players: i32,
    pub max_players: i32,
}

/// Parse `maplist.txt` preserving optional `minplayers` and `maxplayers` bounds
/// (default `0..=99`, matching `lmctf60/g_save.c:285-303`).
pub fn parse_maplist_entries(bytes: &[u8]) -> Vec<LmctfMapEntry> {
    String::from_utf8_lossy(bytes)
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let map_name = parts.next()?.to_lowercase();
            let min_players = parts
                .next()
                .and_then(|s| s.parse::<i32>().ok())
                .unwrap_or(0);
            let max_players = parts
                .next()
                .and_then(|s| s.parse::<i32>().ok())
                .unwrap_or(99);
            Some(LmctfMapEntry {
                map_name,
                min_players,
                max_players,
            })
        })
        .collect()
}

/// Select the next LMCTF map: when `CTF_RANDOM_MAPS (4096)` is set, filters
/// `entries` by `min_players <= player_count <= max_players` and selects from
/// eligible candidates (`getRandomMapByPlayerCount` in `lmctf60/g_main.c:290-323`);
/// otherwise steps sequentially by `current_index`.
pub fn select_next_map(
    entries: &[LmctfMapEntry],
    current_index: usize,
    ctf_flags: i32,
    player_count: i32,
    rand_index: usize,
) -> Option<String> {
    if entries.is_empty() {
        return None;
    }
    if (ctf_flags & CTF_RANDOM_MAPS) != 0 {
        let eligible: Vec<&LmctfMapEntry> = entries
            .iter()
            .filter(|e| e.min_players <= player_count && player_count <= e.max_players)
            .collect();
        if !eligible.is_empty() {
            return Some(eligible[rand_index % eligible.len()].map_name.clone());
        }
    }
    Some(entries[current_index % entries.len()].map_name.clone())
}

/// Parsed LMCTF `skins.txt` team skin allowlist (`lmctf60/g_skins.c:27-257`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LmctfSkinAllowlist {
    pub in_use: bool,
    pub red: Vec<(String, String)>,
    pub blue: Vec<(String, String)>,
}

impl LmctfSkinAllowlist {
    /// Parse `[red]` / `[blue]` sections of `model/skin` pairs, ignoring lines
    /// starting with `#`, `/`, or `;` (`SkinsReadFile` in `lmctf60/g_skins.c:88-140`).
    pub fn parse(bytes: &[u8]) -> Self {
        let text = String::from_utf8_lossy(bytes);
        if text.is_empty() {
            return Self::default();
        }
        let mut out = Self {
            in_use: true,
            red: Vec::new(),
            blue: Vec::new(),
        };
        let mut is_red = true;
        for raw_line in text.lines() {
            let line = raw_line.trim_end_matches('\r');
            if line.is_empty()
                || line.starts_with('#')
                || line.starts_with('/')
                || line.starts_with(';')
            {
                continue;
            }
            if line == "[red]" {
                is_red = true;
                continue;
            }
            if line == "[blue]" {
                is_red = false;
                continue;
            }
            if let Some((model, skin_rest)) = line.split_once('/') {
                if let Some(skin) = skin_rest.split_whitespace().next() {
                    if !model.is_empty() && !skin.is_empty() {
                        let pair = (model.to_string(), skin.to_string());
                        if is_red {
                            out.red.push(pair);
                        } else {
                            out.blue.push(pair);
                        }
                    }
                }
            }
        }
        out
    }

    /// `SkinValid` (`lmctf60/g_skins.c:169-203`): checks whether `model/skin`
    /// is listed for the player's team (`1` = red, else blue).
    pub fn is_allowed(&self, team: i32, model_skin: &str) -> bool {
        if !self.in_use {
            return true;
        }
        let Some((model, skin_rest)) = model_skin.split_once('/') else {
            return false;
        };
        let Some(skin) = skin_rest.split_whitespace().next() else {
            return false;
        };
        let list = if team == 1 { &self.red } else { &self.blue };
        list.iter().any(|(m, s)| m == model && s == skin)
    }

    /// `SkinRandom` (`lmctf60/g_skins.c:210-232`): pick a fallback `model/skin`
    /// for the team.
    pub fn random_skin(&self, team: i32, rand_index: usize) -> Option<String> {
        let list = if team == 1 { &self.red } else { &self.blue };
        if list.is_empty() {
            return None;
        }
        let (model, skin) = &list[rand_index % list.len()];
        Some(format!("{model}/{skin}"))
    }
}

/// `(cvar name, default, flags)` numeric rule.
pub const NUMERIC_RULES: [(&str, &str, u32); 8] = [
    ("ctfflags", "0", CvarFlag::ServerInfo as u32),
    ("refset", "0", CvarFlag::ServerInfo as u32),
    ("runes", "15", CvarFlag::ServerInfo as u32),
    ("skinset", "0", CvarFlag::ServerInfo as u32),
    ("disabled_weps", "0", 0),
    ("timelimit", "0", CvarFlag::ServerInfo as u32),
    ("fraglimit", "0", CvarFlag::ServerInfo as u32),
    ("countdown_time", "15", 0),
];

/// `(cvar name, default)` boolean rule.
pub const BOOLEAN_RULES: [(&str, &str); 3] =
    [("flag_init", "0"), ("fastswitch", "0"), ("autolock", "0")];

/// `(cvar name, default)` string rule.
pub const STRING_RULES: [(&str, &str); 2] = [("refpassword", ""), ("rcon_password", "")];

/// `LMCTF_CONSOLE_NAMES`.
pub fn lmctf_console_names() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = NUMERIC_RULES.iter().map(|(name, _, _)| *name).collect();
    names.extend(BOOLEAN_RULES.iter().map(|(name, _)| *name));
    names.extend(STRING_RULES.iter().map(|(name, _)| *name));
    names.push("maplist_file");
    names.push("skin_file");
    names.push("skin_debug");
    names
}

fn register_value(
    registry: &mut CvarRegistry,
    name: &str,
    default: &str,
    flags: u32,
    initial: &str,
) {
    let present = registry.get(name).is_some();
    registry.register(name, default, flags);
    if !present && initial != default {
        registry.set(name, initial);
    }
}

/// `bindLmctfConsoleRules`: register the rule cvars and apply the
/// source initial values (JS live getters become one-shot copies;
/// `LmctfRules` stays the source-owned copy).
pub fn bind_lmctf_console_rules(registry: &mut CvarRegistry, rules: &LmctfRules) {
    let numeric = [
        (
            "ctfflags",
            "0",
            CvarFlag::ServerInfo as u32,
            rules.ctf_flags.to_string(),
        ),
        (
            "refset",
            "0",
            CvarFlag::ServerInfo as u32,
            rules.ref_flags.to_string(),
        ),
        (
            "runes",
            "15",
            CvarFlag::ServerInfo as u32,
            rules.runes.to_string(),
        ),
        (
            "skinset",
            "0",
            CvarFlag::ServerInfo as u32,
            rules.skin_set.to_string(),
        ),
        ("disabled_weps", "0", 0, rules.disabled_weapons.to_string()),
        (
            "timelimit",
            "0",
            CvarFlag::ServerInfo as u32,
            rules.time_limit_minutes.to_string(),
        ),
        (
            "fraglimit",
            "0",
            CvarFlag::ServerInfo as u32,
            rules.frag_limit.to_string(),
        ),
        (
            "countdown_time",
            "15",
            0,
            rules.countdown_seconds.to_string(),
        ),
    ];
    for (name, default, flags, initial) in numeric {
        register_value(registry, name, default, flags, &initial);
    }
    let boolean = [
        ("flag_init", rules.flag_init),
        ("fastswitch", rules.fast_switch),
        ("autolock", rules.auto_lock),
    ];
    for (name, value) in boolean {
        register_value(registry, name, "0", 0, if value { "1" } else { "0" });
    }
    register_value(registry, "refpassword", "", 0, &rules.ref_password);
    register_value(registry, "rcon_password", "", 0, &rules.rcon_password);
    registry.register("maplist_file", "maplist.txt", 0);
    registry.register("skin_file", "skins.txt", 0);
    registry.register("skin_debug", "0", 0);
}

// ---------------------------------------------------------------------------
// Q2 operator console. Port of `src/app/bootstrap/q2-console.ts`
// (`ApplicationQ2Console`, `ApplicationQ2ConsoleOptions`). The
// `q2OperatorPlayerName` helper lives in [`crate::scores`]; the
// console reads the `name` entry through that port. The Rust
// `CommandBuffer` subset carries no invocation `CommandContext`,
// so `execute` receives the command name and its args only.

/// One player row the operator console prints (`Q2PlayerState`
/// fields used by `status` and `dumpuser`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2ConsolePlayer {
    pub slot: i32,
    pub score: i32,
    pub ping: i32,
    pub userinfo: String,
    pub name: String,
    pub connected: bool,
}

/// One selection-consumption row (`SelectionConsumptionEntry` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2ConsoleSelection {
    pub axis: String,
    pub outcome: String,
    pub requested: String,
    pub detail: String,
}

/// Q2 source snapshot the console reads (`q2Source()` and
/// `selectionConsumption()` in TS). The registry and rules are
/// shared handles, so each provider call hands out the same live
/// objects the TS `SharedSimulation` owns. The `rules` handle is
/// present exactly when the match source is the LMCTF module.
#[derive(Clone)]
pub struct Q2ConsoleSource {
    pub map_name: String,
    pub players: Vec<Q2ConsolePlayer>,
    pub selection: Vec<Q2ConsoleSelection>,
    pub cvars: Option<Rc<RefCell<CvarRegistry>>>,
    pub rules: Option<Rc<RefCell<LmctfRules>>>,
}

impl std::fmt::Debug for Q2ConsoleSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Q2ConsoleSource")
            .field("map_name", &self.map_name)
            .field("players", &self.players)
            .field("selection", &self.selection)
            .field("cvars", &self.cvars.is_some())
            .field("rules", &self.rules.is_some())
            .finish()
    }
}

/// Content seam (`LoadedApplicationContent` surface): the host
/// resolves `recipe.match.content` inside the provider, so `open`
/// is `forContent(...).open`, synchronous in Rust.
pub struct Q2ConsoleContent {
    pub open: Arc<dyn Fn(&str) -> Option<Vec<u8>>>,
}

/// `ApplicationQ2ConsoleOptions` in TS. Providers run on every
/// use, so live simulation/content state wins, mirroring the TS
/// closures. `execute` carries the command name and its args.
pub struct ApplicationQ2ConsoleOptions {
    pub simulation: Arc<dyn Fn() -> Option<Q2ConsoleSource>>,
    pub content: Arc<dyn Fn() -> Q2ConsoleContent>,
    pub print: Arc<dyn Fn(&str)>,
    pub execute: Arc<dyn Fn(&str, &[String])>,
}

/// Release handle from [`ApplicationQ2Console::bind`]: the names
/// the console won at bind time (the TS `handlers` map).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2ConsoleBinding {
    names: Vec<String>,
}

impl Q2ConsoleBinding {
    /// Names this binding won.
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// Unregisters the won names (the closure `bind` returns in TS).
    /// The Rust `unregister` has no handler-identity check, so the
    /// removal is by name over exactly the won set.
    pub fn unbind(&self, commands: &mut CommandBuffer) {
        for name in &self.names {
            commands.unregister(name);
        }
    }
}

/// Registers only when the name is still free, keeping the TS
/// `commands.register(...)` gate over the Rust subset.
fn try_register(commands: &mut CommandBuffer, name: &str, handler: CommandHandler) -> bool {
    if commands.exists(name) {
        return false;
    }
    commands.register(name, handler);
    true
}

/// `invocation => options.execute(name, invocation.args, ...)` in TS.
fn forward_handler(execute: Arc<dyn Fn(&str, &[String])>, command: String) -> CommandHandler {
    Box::new(move |invocation: &CommandInvocation| {
        let start = 1.min(invocation.argv.len());
        execute(&command, &invocation.argv[start..]);
        Ok(())
    })
}

/// The `status` output for one source snapshot.
fn status_lines(source: &Q2ConsoleSource) -> Vec<String> {
    let mut lines = vec![format!(
        "map              : {}\nnum score ping name\n",
        source.map_name
    )];
    for player in source.players.iter().filter(|player| player.connected) {
        lines.push(format!(
            "{} {} {} {}\n",
            player.slot,
            player.score,
            player.ping,
            q2_operator_player_name(&player.userinfo, &player.name),
        ));
    }
    for entry in &source.selection {
        lines.push(format!(
            "selection {}: {} ({}) {}\n",
            entry.axis, entry.outcome, entry.requested, entry.detail,
        ));
    }
    lines
}

/// `dumpuser` lookup: an all-digits target matches the player's
/// slot, anything else matches the operator name. The first
/// connected match in snapshot order wins (TS Map insertion order).
fn dumpuser_find<'a>(players: &'a [Q2ConsolePlayer], target: &str) -> Option<&'a Q2ConsolePlayer> {
    let digits = !target.is_empty() && target.bytes().all(|byte| byte.is_ascii_digit());
    players
        .iter()
        .filter(|player| player.connected)
        .find(|player| {
            if digits {
                target.parse::<i32>().ok() == Some(player.slot)
            } else {
                q2_operator_player_name(&player.userinfo, &player.name) == target
            }
        })
}

/// Maplist parse (`bindCurrent` in TS): first whitespace-separated
/// token per line, lowercased, blank lines dropped.
pub fn parse_maplist(bytes: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(bytes)
        .lines()
        .filter_map(|line| {
            line.split_whitespace()
                .next()
                .map(|name| name.to_lowercase())
        })
        .collect()
}

/// `ApplicationQ2Console` in TS.
pub struct ApplicationQ2Console {
    options: ApplicationQ2ConsoleOptions,
}

impl ApplicationQ2Console {
    /// The constructor raises unless a Q2 source is present.
    pub fn new(options: ApplicationQ2ConsoleOptions) -> Result<Self, String> {
        if (options.simulation)().is_none() {
            return Err("Q2 console requires a Q2 source runtime".to_string());
        }
        Ok(Self { options })
    }

    /// `get cvars()` in TS: the simulation's source registry.
    pub fn cvars(&self) -> Result<Rc<RefCell<CvarRegistry>>, String> {
        (self.options.simulation)()
            .and_then(|source| source.cvars)
            .ok_or_else(|| "Q2 console requires the simulation's source registry".to_string())
    }

    /// `bind(commands)` in TS: registers the five operator
    /// commands, keeping only the names that were free. `quit`,
    /// `map` and `say` forward to `execute`.
    pub fn bind(&self, commands: &mut CommandBuffer) -> Q2ConsoleBinding {
        let mut names: Vec<String> = Vec::new();
        for name in ["quit", "map", "say"] {
            let execute = Arc::clone(&self.options.execute);
            let command = name.to_string();
            if try_register(commands, name, forward_handler(execute, command)) {
                names.push(name.to_string());
            }
        }
        if try_register(commands, "status", self.status_handler()) {
            names.push("status".to_string());
        }
        if try_register(commands, "dumpuser", self.dumpuser_handler()) {
            names.push("dumpuser".to_string());
        }
        Q2ConsoleBinding { names }
    }

    fn status_handler(&self) -> CommandHandler {
        let simulation = Arc::clone(&self.options.simulation);
        let print = Arc::clone(&self.options.print);
        Box::new(move |_: &CommandInvocation| {
            match (simulation)() {
                None => (print)("No server running.\n"),
                Some(source) => {
                    for line in status_lines(&source) {
                        (print)(&line);
                    }
                }
            }
            Ok(())
        })
    }

    fn dumpuser_handler(&self) -> CommandHandler {
        let simulation = Arc::clone(&self.options.simulation);
        let print = Arc::clone(&self.options.print);
        Box::new(move |invocation: &CommandInvocation| {
            let start = 1.min(invocation.argv.len());
            let args = &invocation.argv[start..];
            if args.len() != 1 {
                (print)("Usage: dumpuser <player name|slot>\n");
                return Ok(());
            }
            let target = &args[0];
            let source = (simulation)();
            let player = source
                .as_ref()
                .and_then(|source| dumpuser_find(&source.players, target))
                .cloned();
            match player {
                None => (print)(&format!("Player {target} is not on the server\n")),
                Some(player) => {
                    (print)("userinfo\n--------\n");
                    for (key, value) in q2_userinfo(&player.userinfo) {
                        (print)(&format!("{key:<20}{value}\n"));
                    }
                }
            }
            Ok(())
        })
    }

    /// `get sharedNames()` in TS.
    pub fn shared_names(&self) -> Vec<String> {
        let mut names = vec![
            "dmflags".to_string(),
            "timelimit".to_string(),
            "fraglimit".to_string(),
        ];
        if (self.options.simulation)()
            .map(|source| source.rules.is_some())
            .unwrap_or(false)
        {
            names.extend(lmctf_console_names().into_iter().map(str::to_string));
        }
        names
    }

    /// `initialize()` in TS: delegates to `bindCurrent`, synchronous
    /// here (the content `open` seam is synchronous in Rust).
    pub fn initialize(&self) -> Result<(), String> {
        self.bind_current()
    }

    /// `bindCurrent()` in TS: binds the LMCTF rules and loads the
    /// maplist, unless the match source is not LMCTF.
    pub fn bind_current(&self) -> Result<(), String> {
        let Some(source) = (self.options.simulation)() else {
            return Ok(());
        };
        let Some(rules) = &source.rules else {
            return Ok(());
        };
        let cvars = self.cvars()?;
        bind_lmctf_console_rules(&mut cvars.borrow_mut(), &rules.borrow());
        let content = (self.options.content)();
        let wanted = cvars.borrow().variable_string("maplist_file");
        let file = (content.open)(&wanted).or_else(|| (content.open)("maplist.txt"));
        if let Some(bytes) = file {
            rules.borrow_mut().map_list = parse_maplist(&bytes);
        }
        Ok(())
    }
}

#[cfg(test)]
mod parity_tests {
    use super::*;

    #[test]
    fn lmctf_maplist_random_maps_team_reset_skins_and_disabled_weapons() {
        let entries = parse_maplist_entries(b"q2ctf1 0 6\nq2ctf2 4 12\nq2ctf3\n");
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].min_players, 0);
        assert_eq!(entries[0].max_players, 6);
        assert_eq!(entries[2].min_players, 0);
        assert_eq!(entries[2].max_players, 99);

        // With CTF_RANDOM_MAPS and 10 players, only q2ctf2 and q2ctf3 qualify (q2ctf1 max=6 excluded).
        assert_eq!(
            select_next_map(&entries, 0, CTF_RANDOM_MAPS, 10, 0).as_deref(),
            Some("q2ctf2")
        );
        assert_eq!(
            select_next_map(&entries, 0, CTF_RANDOM_MAPS, 10, 1).as_deref(),
            Some("q2ctf3")
        );

        // CTF_TEAM_RESET clears red/blue (1/2) to 0 while keeping observer (3).
        assert_eq!(reset_team_on_map_change(CTF_TEAM_RESET, 1), 0);
        assert_eq!(reset_team_on_map_change(CTF_TEAM_RESET, 2), 0);
        assert_eq!(reset_team_on_map_change(CTF_TEAM_RESET, 3), 3);
        assert_eq!(reset_team_on_map_change(0, 1), 1);

        // skins.txt [red]/[blue] allowlist parsing & enforcement.
        let skins =
            LmctfSkinAllowlist::parse(b"# comment\n[red]\nmale/ctf_r\n[blue]\nfemale/ctf_b\n");
        assert!(skins.in_use);
        assert!(skins.is_allowed(1, "male/ctf_r"));
        assert!(!skins.is_allowed(1, "female/ctf_b"));
        assert!(skins.is_allowed(2, "female/ctf_b"));
        assert_eq!(skins.random_skin(1, 0).as_deref(), Some("male/ctf_r"));

        // disabled_weps bitmask matches all 10 weapon classnames.
        let mask = DIS_BFG | DIS_RAILGUN | DIS_PLASMA;
        assert!(lmctf_weapon_disabled(mask, "weapon_bfg"));
        assert!(lmctf_weapon_disabled(mask, "weapon_railgun"));
        assert!(lmctf_weapon_disabled(mask, "weapon_plasma"));
        assert!(!lmctf_weapon_disabled(mask, "weapon_rocketlauncher"));

        // lmctf60 Boss2 machinegun muzzle offsets use -32 X (#450).
        assert_eq!(
            crate::scores::muzzle_offset_lmctf(73),
            Some((-32.0, -40.0, 70.0))
        );
        assert_eq!(
            crate::scores::muzzle_offset_lmctf(133),
            Some((-32.0, 40.0, 70.0))
        );
        assert_eq!(
            crate::scores::muzzle_offset(false, 73),
            Some((32.0, -40.0, 70.0))
        );
    }
}

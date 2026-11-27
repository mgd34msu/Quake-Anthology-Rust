// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 commands kernels. Pure core of
//! `src/content/q3/team-arena/commands.ts` (g_cmds.c): vote/order/gametype
//! tables, chat sanitizers, and scoreboard math.

pub const EF_VOTED: i32 = 0x4000;
pub const EF_TEAMVOTED: i32 = 0x80000;
pub const MAX_VOTE_COUNT: i32 = 3;
pub const MAX_STRING_CHARS: usize = 1024;
pub const MAX_SAY_TEXT: usize = 150;
pub const MAX_NAME_CHARS: usize = 36;
pub const MOD_GAUNTLET: i32 = 2;
pub const MOD_SUICIDE: i32 = 20;
pub const PING_CAP: i32 = 999;

/// Bot order phrases.
pub const ORDERS: &[&str] = &[
    "hold your position",
    "hold this position",
    "come here",
    "cover me",
    "guard location",
    "search and destroy",
    "report",
];
/// Gametype display names (GT_FFA through GT_HARVESTER).
pub const GAME_NAMES: &[&str] = &[
    "Free For All",
    "Tournament",
    "Single Player",
    "Team Deathmatch",
    "Capture the Flag",
    "One Flag CTF",
    "Overload",
    "Harvester",
];

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Bounded byte-string copy: cut at NUL, cap at capacity-1.
fn bounded(text: &str, capacity: usize) -> String {
    let nul = text.find('\0').unwrap_or(text.len());
    text[..nul].chars().take(capacity - 1).collect()
}

/// SanitizeString: ESC pairs skip one char, keep printable ASCII
/// lowercased.
pub fn sanitize(text: &str) -> String {
    let input = bounded(text, MAX_STRING_CHARS);
    let chars: Vec<char> = input.chars().collect();
    let mut result = String::new();
    let mut index = 0usize;
    while index < chars.len() {
        let code = chars[index] as u32;
        if code == 27 {
            if index + 1 == chars.len() {
                break;
            }
            index += 1;
        } else if (32..128).contains(&code) {
            result.push(chars[index].to_ascii_lowercase());
        }
        index += 1;
    }
    result
}

/// CleanName: caret escapes, printable range, lowercased, 35-char cap.
pub fn clean_name(text: &str) -> String {
    let input = bounded(text, MAX_NAME_CHARS);
    let chars: Vec<char> = input.chars().collect();
    let mut result = String::new();
    let mut index = 0usize;
    while index < chars.len() {
        let code = chars[index] as u32;
        let is_caret = chars[index] == '^' && index + 1 < chars.len() && chars[index + 1] != '^';
        if is_caret {
            index += 1;
        } else if (32..=126).contains(&code) {
            result.push(chars[index]);
        }
        index += 1;
    }
    result.to_ascii_lowercase()
}

/// Scoreboard accuracy percent: hits * 100 / shots (truncated, 0 if none).
pub fn accuracy_percent(hits: i32, shots: i32) -> i32 {
    if shots == 0 {
        0
    } else {
        hits.wrapping_mul(100) / shots
    }
}

/// Scoreboard ping: capped at 999.
pub fn scoreboard_ping(ping: i32) -> i32 {
    ping.min(PING_CAP)
}

/// Scoreboard play time in whole minutes.
pub fn play_minutes(time: i32, enter_time: i32) -> i32 {
    time.wrapping_sub(enter_time) / 60000
}

/// Concat args from a start index with single-space separators, capped
/// at 1023 chars.
pub fn concat_args(args: &[String], start: usize) -> String {
    let mut result = String::new();
    for (offset, arg) in args.iter().skip(start).enumerate() {
        if result.len() + arg.len() >= MAX_STRING_CHARS - 1 {
            break;
        }
        result.push_str(arg);
        if start + offset != args.len() - 1 {
            result.push(' ');
        }
    }
    result
}

// --- Live layer: GameCommandRuntime decisions ---
// Port of the pure command decisions in
// `src/content/q3/team-arena/commands.ts` (`GameCommandRuntime`) over
// the sanitizer/scoreboard kernels above. Entity-pool effects stay
// host-bound; this layer emits the `scores` payload and gates.

/// `scoreboard` entry formatting (`gameFormat " %i..."`).
pub fn scoreboard_entry(
    slot: i32,
    score: i32,
    ping: i32,
    minutes: i32,
    powerups: i32,
    accuracy: i32,
    impressive: i32,
    excellent: i32,
    gauntlet: i32,
    defend: i32,
    assist: i32,
    perfect: i32,
    captures: i32,
) -> String {
    format!(" {slot} {score} {ping} {minutes} {powerups} 0 {accuracy} {impressive} {excellent} {gauntlet} {defend} {assist} {perfect} {captures}")
}

/// `scores <count> <red> <blue><entries>` payload.
pub fn scores_payload(count: i32, red: i32, blue: i32, entries: &str) -> String {
    format!("scores {count} {red} {blue}{entries}")
}

/// `cheatsOk` gate.
pub fn cheats_allowed(enabled: bool, health: i32) -> Result<(), String> {
    if !enabled {
        return Err("Cheats are not enabled on this server.".to_string());
    }
    if health <= 0 {
        return Err("You must be alive to use this command.".to_string());
    }
    Ok(())
}

/// `clientNumberFromString` numeric arm guard.
pub fn client_slot_from_string(text: &str, max_clients: usize) -> Option<Result<usize, String>> {
    let first = text.chars().next().unwrap_or(' ');
    if first.is_ascii_digit() {
        let slot: i64 = text.parse().unwrap_or(0);
        if slot < 0 || slot >= max_clients as i64 {
            return Some(Err(format!("Bad client slot: {slot}")));
        }
        Some(Ok(slot as usize))
    } else {
        None
    }
}

/// `give` award index for medal awards.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GiveAward {
    Excellent,
    Impressive,
    Gauntlet,
    Defend,
    Assist,
}

pub fn give_award_key(key: &str) -> Option<GiveAward> {
    match key {
        "excellent" => Some(GiveAward::Excellent),
        "impressive" => Some(GiveAward::Impressive),
        "gauntletaward" => Some(GiveAward::Gauntlet),
        "defend" => Some(GiveAward::Defend),
        "assist" => Some(GiveAward::Assist),
        _ => None,
    }
}

/// `teamCommand` switch throttle: 5 seconds.
pub const SWITCH_TEAM_COOLDOWN: i32 = 5000;

/// `setTeam` balance check: diff greater than one rejects.
pub fn team_balance_rejects(team_red: bool, red_count: i32, blue_count: i32) -> bool {
    if team_red {
        red_count - blue_count > 1
    } else {
        blue_count - red_count > 1
    }
}

// --- Live layer: GameCommandRuntime (team-arena `g_cmds.c`) ---
// Port of `src/content/q3/team-arena/commands.ts` (`GameCommandRuntime`,
// `GameCommandHost`, `CommandSettings`, `SayMode`) over the sanitizer
// and scoreboard kernels above. Entity-pool reads are exposed through
// the host as value snapshots; entity-pool writes (health, flags,
// spawn/death/team application) are host callbacks. Vote counters,
// team scores, per-slot vote flags and switch-team cooldowns are real
// runtime state. All decision/state logic below mirrors the TS bodies.

/// Team ordinals (`definitions.ts` `Team`).
pub const TEAM_FREE: i32 = 0;
pub const TEAM_RED: i32 = 1;
pub const TEAM_BLUE: i32 = 2;
pub const TEAM_SPECTATOR: i32 = 3;

/// Gametype ordinals (`definitions.ts` `GameType`).
pub const GT_FFA: i32 = 0;
pub const GT_TOURNAMENT: i32 = 1;
pub const GT_SINGLE_PLAYER: i32 = 2;
pub const GT_TEAM: i32 = 3;
pub const GT_MAX_GAME_TYPE: i32 = 8;

/// `SpectatorState` ordinals.
pub const SPEC_NOT: i32 = 0;
pub const SPEC_FREE: i32 = 1;
pub const SPEC_FOLLOW: i32 = 2;
pub const SPEC_SCOREBOARD: i32 = 3;
/// `ConnectionState::CONNECTED`.
pub const CONNECTED: i32 = 2;
/// `GameFlags` (`state.ts`).
pub const FLAG_GODMODE: i32 = 0x10;
pub const FLAG_NOTARGET: i32 = 0x20;
/// `ServerEntityFlags::BOT`.
pub const SV_BOT: i32 = 8;
/// `MoveFlags::FOLLOW`.
pub const PM_FOLLOW: i32 = 4096;

/// Max accepted vote commands (`commands.ts` allow-list: nine keys;
/// `nextgame` is not a valid vote command in the source).
pub const VOTE_COMMANDS: [&str; 9] = [
    "map_restart",
    "nextmap",
    "map",
    "g_gametype",
    "kick",
    "clientkick",
    "g_dowarmup",
    "timelimit",
    "fraglimit",
];

/// `CommandSettings` in `commands.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GameCommandSettings {
    pub game_type: i32,
    pub cheats: bool,
    pub team_force_balance: bool,
    pub max_game_clients: i32,
    pub dedicated: bool,
    pub allow_vote: bool,
}

/// `SayMode` in `commands.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SayMode {
    All,
    Team,
    Tell,
}

/// Snapshot of one client row as the runtime reads it
/// (`GameEntity` + `GameClient` + `sess`/`pers` shared fields).
#[derive(Clone, Debug, PartialEq)]
pub struct ClientSnapshot {
    pub slot: usize,
    pub inuse: bool,
    pub has_client: bool,
    pub connected: i32,
    pub netname: String,
    pub team: i32,
    pub spectator_state: i32,
    pub spectator_client: i32,
    pub health: i32,
    pub vote_count: i32,
    pub team_vote_count: i32,
    pub eflags: i32,
    pub switch_team_time: i32,
    pub last_killed_client: i32,
    pub last_hurt_mod: i32,
    pub reward_time: i32,
    pub bot: bool,
    pub losses: i32,
    /// Current `god`/`notarget`/`noclip` on-state (`toggle` reads these;
    /// previously the bot flag was misread as the toggle state).
    pub godmode: bool,
    pub notarget: bool,
    pub noclip: bool,
    /// Nonzero when this client is its team's leader (`setTeam` scans it).
    pub team_leader: i32,
    /// `entity.enemy` for `voiceTaunt` (`death_insult`): slot or -1,
    /// whether that enemy carries a client, what it last killed, and
    /// whether it is a bot (suppressed from voice delivery).
    pub enemy_slot: i32,
    pub enemy_has_client: bool,
    pub enemy_last_killed: i32,
    pub enemy_bot: bool,
    /// `ps.product` (`give` needs it for the weapon mask and `findItem`)
    /// and full health (`give health` restores to the maximum).
    pub product: String,
    pub max_health: i32,
}

/// `GameCommandHost` seam: pool snapshots on demand, engine imports
/// and game-module delegates as callbacks.
pub trait GameCommandHost {
    fn settings(&self) -> GameCommandSettings;
    fn max_clients(&self) -> usize;
    fn client(&self, slot: usize) -> ClientSnapshot;
    fn time(&self) -> i32;
    fn send_server_command(&mut self, client: i32, text: &str);
    fn set_configstring(&mut self, index: i32, text: &str);
    fn append_console_command(&mut self, text: &str);
    fn get_cvar(&self, name: &str) -> String;
    fn get_userinfo(&self, slot: usize) -> String;
    fn set_userinfo(&mut self, slot: usize, text: &str);
    fn log(&mut self, text: &str);
    fn print_to(&mut self, slot: usize, text: &str);
    fn location_message(&self, slot: usize) -> Option<String>;
    fn team_counts(&self, exclude_slot: usize) -> (i32, i32);
    fn num_non_spectator(&self) -> (i32, i32, i32);
    fn player_die(&mut self, victim: usize, killer: usize, mod_: i32);
    fn copy_to_body_queue(&mut self, slot: usize);
    fn set_leader(&mut self, team: i32, slot: usize);
    fn check_team_leader(&mut self, team: i32);
    fn begin_intermission(&mut self);
    fn apply_team(&mut self, slot: usize, team: i32, spectator_state: i32, spectator_client: i32);
    fn kill_entity(&mut self, slot: usize);
    fn set_health(&mut self, slot: usize, health: i32);
    fn set_godmode(&mut self, slot: usize, on: bool);
    fn set_notarget(&mut self, slot: usize, on: bool);
    fn set_noclip(&mut self, slot: usize, on: bool);
    fn clear_follow(&mut self, slot: usize);
    fn set_vote(&mut self, slot: usize, voted: bool, team_voted: bool);
    fn set_losses(&mut self, slot: usize, losses: i32);
    fn set_switch_team_time(&mut self, slot: usize, time: i32);
    fn set_spectator_time(&mut self, slot: usize, time: i32);
    fn read_vtos(&self, slot: usize) -> String;
    fn teleport(&mut self, slot: usize, origin: (f64, f64, f64), angles: (f64, f64, f64));
    // `voiceTaunt` / `setTeam` / `teamTask` / `give` effects. Defaulted
    // so existing host implementations keep compiling; composition
    // layers override them to wire the enemy field, last-killed
    // marker, admission hooks and player stats.
    /// Clear `entity.enemy` after a `death_insult` taunt.
    fn clear_enemy(&mut self, _slot: usize) {}
    /// Reset `lastKilledClient` after a kill taunt.
    fn set_last_killed(&mut self, _slot: usize, _value: i32) {}
    /// `admission.userinfoChanged` after `setTeam` / `teamTask`.
    fn userinfo_changed(&mut self, _slot: usize) {}
    /// `admission.begin` after a team switch.
    fn begin_client(&mut self, _slot: usize) {}
    /// `give weapons` mask write (`ps.stats[weapons]`).
    fn set_weapons(&mut self, _slot: usize, _mask: i32) {}
    /// `give ammo`: all 16 ammo slots set to the value.
    fn set_ammo(&mut self, _slot: usize, _value: i32) {}
    /// `give armor` write (`ps.stats[armor]`).
    fn set_armor(&mut self, _slot: usize, _value: i32) {}
    /// `give` medal increment (`ps.persistant[award] += 1`).
    fn bump_award(&mut self, _slot: usize, _award: GiveAward) {}
    /// `grantSelectedArsenal` hook: true when the selection was granted.
    fn grant_arsenal(&mut self, _slot: usize, _category: &str) -> bool {
        false
    }
    /// `give <item>`: spawn and touch the item entity for the class.
    fn give_item(&mut self, _slot: usize, _classname: &str) {}
    /// `giveSelectedItem` hook for names `findItem` does not know.
    fn give_selected_item(&mut self, _slot: usize, _args: &[String]) {}
}

/// `VoteState` (` MatchState.vote`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VoteState {
    pub time: i32,
    pub yes: i32,
    pub no: i32,
    pub string: String,
    pub display_string: String,
    pub execute_time: i32,
    pub vote_count: i32,
}

/// `TeamVoteState` slot (`MatchState.teamVotes[2]`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TeamVoteState {
    pub time: i32,
    pub yes: i32,
    pub no: i32,
    pub string: String,
}

/// `GameCommandRuntime` — stateful `g_cmds.c` command surface.
pub struct GameCommandRuntime {
    pub team_scores: Vec<i32>,
    pub vote: VoteState,
    pub team_votes: [TeamVoteState; 2],
}

impl GameCommandRuntime {
    /// Requires the shared four-slot team score table (`TEAM_FREE..3`).
    pub fn new(team_scores: Vec<i32>) -> Result<Self, String> {
        if team_scores.len() != 4 {
            return Err("Commands require the shared four-slot team score table".to_string());
        }
        Ok(Self {
            team_scores,
            vote: VoteState::default(),
            team_votes: [TeamVoteState::default(), TeamVoteState::default()],
        })
    }

    pub fn print<H: GameCommandHost>(&self, host: &mut H, slot: usize, text: &str) {
        host.print_to(slot, text);
    }

    /// Public `scoreboard` over host-supplied rows.
    pub fn scoreboard<H: GameCommandHost>(
        &self,
        host: &mut H,
        slot: usize,
        rows: &[ScoreboardRow],
    ) -> String {
        let mut text = String::new();
        let count = rows.len().min(64) as i32;
        for row in rows.iter().take(count as usize) {
            let entry = scoreboard_entry(
                row.slot,
                row.score,
                row.ping,
                row.minutes,
                row.powerups,
                row.accuracy,
                row.impressive,
                row.excellent,
                row.gauntlet,
                row.defend,
                row.assist,
                row.perfect,
                row.captures,
            );
            if text.len() + entry.len() > 1024 {
                break;
            }
            text.push_str(&entry);
        }
        let red = *self.team_scores.get(TEAM_RED as usize).unwrap_or(&0);
        let blue = *self.team_scores.get(TEAM_BLUE as usize).unwrap_or(&0);
        let payload = scores_payload(count, red, blue, &text);
        host.send_server_command(slot as i32, &payload);
        payload
    }

    /// `cheatsOk` — gates cheats and liveness, printing the reason.
    pub fn cheats_ok<H: GameCommandHost>(&self, host: &mut H, slot: usize) -> bool {
        let settings = host.settings();
        if !settings.cheats {
            self.print(host, slot, "Cheats are not enabled on this server.\n");
            return false;
        }
        if host.client(slot).health <= 0 {
            self.print(host, slot, "You must be alive to use this command.\n");
            return false;
        }
        true
    }

    /// `clientNumberFromString` — numeric slot, else sanitized name.
    pub fn client_number_from_string<H: GameCommandHost>(
        &self,
        host: &mut H,
        slot: usize,
        text: &str,
    ) -> Option<usize> {
        let input = bounded(text, MAX_STRING_CHARS);
        if input.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            let found = crate::q3_config::game_atoi(&input);
            if found < 0 || found >= host.max_clients() as i32 {
                self.print(host, slot, &format!("Bad client slot: {found}\n"));
                return None;
            }
            if host.client(found as usize).connected != CONNECTED {
                self.print(host, slot, &format!("Client {found} is not active\n"));
                return None;
            }
            return Some(found as usize);
        }
        let name = sanitize(&input);
        for candidate in 0..host.max_clients() {
            let client = host.client(candidate);
            if client.connected == CONNECTED && sanitize(&client.netname) == name {
                return Some(candidate);
            }
        }
        self.print(host, slot, &format!("User {input} is not on the server\n"));
        None
    }

    /// `give` medal awards (`excellent` / `impressive` /
    /// `gauntletaward` / `defend` / `assist`).
    pub fn give_award_key_for(key: &str) -> Option<GiveAward> {
        give_award_key(key)
    }

    /// `give <what>` — cheats gate, then the health / weapons /
    /// ammo / armor bundle for `all`, the single branch, a medal
    /// increment, or the item spawn (with selection fallback).
    pub fn give<H: GameCommandHost>(&self, host: &mut H, slot: usize, argv: &[String]) -> bool {
        if !self.cheats_ok(host, slot) {
            return false;
        }
        let name = concat_args(argv, 1);
        let key = name.to_ascii_lowercase();
        let all = key == "all";
        let client = host.client(slot);
        let product = client.product.clone();
        if all || key == "health" {
            host.set_health(slot, client.max_health);
            if !all {
                return true;
            }
        }
        if all || key == "weapons" {
            if !host.grant_arsenal(slot, "weapons") {
                let count = crate::q3_definitions::weapon_count(&product);
                let mask = (1i32 << count)
                    - 1
                    - (1i32 << crate::q3_arsenal::WP_GRAPPLING_HOOK)
                    - (1i32 << crate::q3_weapon::WP_NONE);
                host.set_weapons(slot, mask);
            }
            if !all {
                return true;
            }
        }
        if all || key == "ammo" {
            if !host.grant_arsenal(slot, "ammo") {
                host.set_ammo(slot, 999);
            }
            if !all {
                return true;
            }
        }
        if all || key == "armor" {
            host.set_armor(slot, 200);
            if !all {
                return true;
            }
        }
        if let Some(award) = give_award_key(&key) {
            host.bump_award(slot, award);
            return true;
        }
        if all {
            return true;
        }
        match crate::find_item(&product, &name) {
            None => {
                let rest: Vec<String> = argv.iter().skip(1).cloned().collect();
                host.give_selected_item(slot, &rest);
            }
            Some(item) => host.give_item(slot, item.class_name.unwrap_or("")),
        }
        true
    }

    /// `toggle` (`god` / `notarget` / `noclip`) — returns the label.
    pub fn toggle<H: GameCommandHost>(
        &self,
        host: &mut H,
        slot: usize,
        command: &str,
    ) -> Option<String> {
        if !self.cheats_ok(host, slot) {
            return None;
        }
        let enabled = match command {
            "noclip" => {
                let on = !host.client(slot).noclip;
                host.set_noclip(slot, on);
                on
            }
            "god" => {
                let on = !host.client(slot).godmode;
                host.set_godmode(slot, on);
                on
            }
            _ => {
                let on = !host.client(slot).notarget;
                host.set_notarget(slot, on);
                on
            }
        };
        let label = if command == "god" { "godmode" } else { command };
        let line = format!("{label} {}\n", if enabled { "ON" } else { "OFF" });
        self.print(host, slot, &line);
        Some(line)
    }

    /// `kill` — spectator/dead gate, then host kills the entity.
    pub fn kill<H: GameCommandHost>(&self, host: &mut H, slot: usize) -> bool {
        let client = host.client(slot);
        if client.team == TEAM_SPECTATOR || client.health <= 0 {
            return false;
        }
        host.player_die(slot, slot, MOD_SUICIDE);
        host.kill_entity(slot);
        true
    }

    /// `levelshot` gate — FFA only, then intermission + server command.
    pub fn levelshot<H: GameCommandHost>(&mut self, host: &mut H, slot: usize) -> bool {
        if !self.cheats_ok(host, slot) {
            return false;
        }
        if host.settings().game_type != GT_FFA {
            self.print(host, slot, "Must be in g_gametype 0 for levelshot\n");
            return false;
        }
        host.begin_intermission();
        host.send_server_command(slot as i32, "clientLevelShot");
        true
    }

    /// `teamTask` — encodes `teamtask=<order>` into userinfo.
    pub fn team_task<H: GameCommandHost>(
        &self,
        host: &mut H,
        slot: usize,
        argv: &[String],
    ) -> bool {
        if argv.len() != 2 {
            return false;
        }
        let userinfo = bounded(&host.get_userinfo(slot), MAX_STRING_CHARS);
        let encoded = set_info_value(
            &userinfo,
            "teamtask",
            &format!("{}", crate::q3_config::game_atoi(argv[1].as_str())),
        );
        host.set_userinfo(slot, &encoded);
        host.userinfo_changed(slot);
        true
    }

    /// `broadcastTeamChange` — returns the `cp` line, if any.
    pub fn broadcast_team_change<H: GameCommandHost>(
        &self,
        host: &mut H,
        client_num: usize,
        old_team: i32,
    ) -> Option<String> {
        let client = host.client(client_num);
        let announcement = match client.team {
            TEAM_RED => "joined the red team.",
            TEAM_BLUE => "joined the blue team.",
            TEAM_SPECTATOR if old_team != TEAM_SPECTATOR => "joined the spectators.",
            TEAM_FREE => "joined the battle.",
            _ => return None,
        };
        let line = format!("cp \"{}^7 {}\n\"", client.netname, announcement);
        host.send_server_command(-1, &line);
        Some(line)
    }

    /// `setTeam` request parsing: key -> (team, spectator state, client).
    /// Returns the resolved triple or `None` when the balance gate
    /// rejects (host must send the cp message first).
    pub fn resolve_team<H: GameCommandHost>(
        &self,
        host: &mut H,
        slot: usize,
        request: &str,
    ) -> Option<(i32, i32, i32)> {
        let key = bounded(request, MAX_STRING_CHARS).to_ascii_lowercase();
        let settings = host.settings();
        let (team, spectator_state, spectator_client) = if key == "scoreboard" || key == "score" {
            (TEAM_SPECTATOR, SPEC_SCOREBOARD, 0)
        } else if key == "follow1" || key == "follow2" {
            (
                TEAM_SPECTATOR,
                SPEC_FOLLOW,
                if key == "follow1" { -1 } else { -2 },
            )
        } else if key == "spectator" || key == "s" {
            (TEAM_SPECTATOR, SPEC_FREE, 0)
        } else if settings.game_type >= GT_TEAM {
            let team = if key == "red" || key == "r" {
                TEAM_RED
            } else if key == "blue" || key == "b" {
                TEAM_BLUE
            } else {
                pick_team_key(host, slot)
            };
            if settings.team_force_balance {
                let (red, blue) = host.team_counts(slot);
                if team_balance_rejects(team == TEAM_RED, red, blue) {
                    let msg = if team == TEAM_RED {
                        "cp \"Red team has too many players.\n\""
                    } else {
                        "cp \"Blue team has too many players.\n\""
                    };
                    host.send_server_command(slot as i32, msg);
                    return None;
                }
            }
            (team, SPEC_NOT, 0)
        } else {
            (TEAM_FREE, SPEC_NOT, 0)
        };
        let (num_non_spec, _, _) = host.num_non_spectator();
        let mut team = team;
        if (settings.game_type == GT_TOURNAMENT && num_non_spec >= 2)
            || (settings.max_game_clients > 0 && num_non_spec >= settings.max_game_clients)
        {
            team = TEAM_SPECTATOR;
        }
        Some((team, spectator_state, spectator_client))
    }

    /// `stopFollowing` — spectator-without-follow reset. The host
    /// clears the persistent team, session team/state, follow flag
    /// and bot flag, and re-homes the client number.
    pub fn stop_following<H: GameCommandHost>(&self, host: &mut H, slot: usize) {
        host.clear_follow(slot);
    }

    /// `setTeam` — full team application shared by `teamCommand`,
    /// `follow` and `followCycle`: body queue, death, spectator
    /// stamp, team set, leader handoff, broadcast and admission
    /// notification. A balance rejection stops here (the `cp`
    /// message is already sent by `resolve_team`).
    pub fn set_team<H: GameCommandHost>(&mut self, host: &mut H, slot: usize, request: &str) {
        let Some((team, spec_state, spec_client)) = self.resolve_team(host, slot, request) else {
            return;
        };
        let before = host.client(slot);
        let old_team = before.team;
        if team == old_team && team != TEAM_SPECTATOR {
            return;
        }
        if before.health <= 0 {
            host.copy_to_body_queue(slot);
        }
        if old_team != TEAM_SPECTATOR {
            host.player_die(slot, slot, MOD_SUICIDE);
            host.set_health(slot, 0);
        }
        if team == TEAM_SPECTATOR {
            host.set_spectator_time(slot, host.time());
        }
        host.apply_team(slot, team, spec_state, spec_client);
        if team == TEAM_RED || team == TEAM_BLUE {
            let me = host.client(slot);
            let mut leader_bot: Option<bool> = None;
            for candidate in 0..host.max_clients() {
                let c = host.client(candidate);
                if c.connected != 0 && c.team == team && c.team_leader != 0 {
                    leader_bot = Some(c.bot);
                    break;
                }
            }
            if leader_bot.is_none() || (!me.bot && leader_bot.unwrap_or(false)) {
                host.set_leader(team, slot);
            }
        }
        if old_team == TEAM_RED || old_team == TEAM_BLUE {
            host.check_team_leader(old_team);
        }
        self.broadcast_team_change(host, slot, old_team);
        host.userinfo_changed(slot);
        host.begin_client(slot);
    }

    /// `teamCommand` (`team [request]`) — prints the current team or
    /// applies the 5-second switch cooldown, then `setTeam`.
    pub fn team_command<H: GameCommandHost>(
        &mut self,
        host: &mut H,
        slot: usize,
        argv: &[String],
    ) -> Option<String> {
        let client = host.client(slot);
        if argv.len() != 2 {
            let label = match client.team {
                TEAM_RED => "Red",
                TEAM_BLUE => "Blue",
                TEAM_FREE => "Free",
                _ => "Spectator",
            };
            let line = format!("{label} team\n");
            self.print(host, slot, &line);
            return None;
        }
        if client.switch_team_time > host.time() {
            self.print(
                host,
                slot,
                "May not switch teams more than once per 5 seconds.\n",
            );
            return None;
        }
        if host.settings().game_type == GT_TOURNAMENT && client.team == TEAM_FREE {
            host.set_losses(slot, client.losses + 1);
        }
        self.set_team(host, slot, &argv[1].clone());
        let until = host.time().wrapping_add(SWITCH_TEAM_COOLDOWN);
        host.set_switch_team_time(slot, until);
        None
    }

    /// `followCycle` target scan — returns the slot to follow.
    pub fn follow_cycle_target<H: GameCommandHost>(
        &self,
        host: &H,
        original: i32,
        direction: i32,
    ) -> Option<i32> {
        let max = host.max_clients() as i32;
        let mut slot = original;
        for _ in 0..max {
            slot += direction;
            if slot >= max {
                slot = 0;
            }
            if slot < 0 {
                slot = max - 1;
            }
            let target = host.client(slot as usize);
            if target.connected == CONNECTED && target.team != TEAM_SPECTATOR {
                return Some(slot);
            }
            if slot == original {
                return None;
            }
        }
        None
    }

    /// `followCycle` — tournament loss charge, spectator promotion
    /// via `setTeam`, then the wrapped target scan. No target means
    /// no change (the source loop has no target in that case).
    pub fn follow_cycle<H: GameCommandHost>(&mut self, host: &mut H, slot: usize, direction: i32) {
        let client = host.client(slot);
        if host.settings().game_type == GT_TOURNAMENT && client.team == TEAM_FREE {
            host.set_losses(slot, client.losses + 1);
        }
        if client.spectator_state == SPEC_NOT {
            self.set_team(host, slot, "spectator");
        }
        let original = host.client(slot).spectator_client;
        let Some(target) = self.follow_cycle_target(host, original, direction) else {
            return;
        };
        host.apply_team(slot, TEAM_SPECTATOR, SPEC_FOLLOW, target);
    }

    /// `sayTo` target filter — whether the line reaches the target.
    pub fn say_to_allowed<H: GameCommandHost>(
        &self,
        host: &H,
        from: usize,
        target: usize,
        mode: SayMode,
    ) -> bool {
        let target_client = host.client(target);
        if !target_client.inuse || !target_client.has_client || target_client.connected != CONNECTED
        {
            return false;
        }
        if mode == SayMode::Team {
            let from_client = host.client(from);
            if !same_team(host, from_client.team, target_client.team) {
                return false;
            }
        }
        if host.settings().game_type == GT_TOURNAMENT {
            let from_client = host.client(from);
            if target_client.team == TEAM_FREE && from_client.team != TEAM_FREE {
                return false;
            }
        }
        true
    }

    /// `say` — resolves mode, builds the display name and text, then
    /// fans out via the host. Returns whether a say happened.
    pub fn say<H: GameCommandHost>(
        &self,
        host: &mut H,
        slot: usize,
        target: Option<usize>,
        mode: SayMode,
        chat_text: &str,
    ) -> bool {
        let mut mode = mode;
        let settings = host.settings();
        if settings.game_type < GT_TEAM && mode == SayMode::Team {
            mode = SayMode::All;
        }
        let client = host.client(slot);
        let name = match mode {
            SayMode::All => {
                host.log(&format!("say: {}: {chat_text}\n", client.netname));
                format!("{}^7\x19: ", truncate(&client.netname, 64))
            }
            SayMode::Team => {
                host.log(&format!("sayteam: {}: {chat_text}\n", client.netname));
                match host.location_message(slot) {
                    None => format!("\x19({}^7\x19)\x19: ", truncate(&client.netname, 64)),
                    Some(loc) => format!(
                        "\x19({}^7\x19) ({loc})\x19: ",
                        truncate(&client.netname, 64)
                    ),
                }
            }
            SayMode::Tell => {
                let loc = target.and_then(|t| {
                    let tc = host.client(t);
                    if settings.game_type >= GT_TEAM && tc.team == client.team {
                        host.location_message(slot)
                    } else {
                        None
                    }
                });
                match loc {
                    None => format!("\x19[{}^7\x19]\x19: ", truncate(&client.netname, 64)),
                    Some(loc) => format!(
                        "\x19[{}^7\x19] ({loc})\x19: ",
                        truncate(&client.netname, 64)
                    ),
                }
            }
        };
        let color = match mode {
            SayMode::All => 50,
            SayMode::Team => 53,
            SayMode::Tell => 54,
        };
        let text = bounded(chat_text, MAX_SAY_TEXT);
        let Some(target_slot) = target else {
            if settings.dedicated {
                host.print_to(slot, &format!("{name}{text}\n"));
            }
            for candidate in 0..host.max_clients() {
                let line = format!(
                    "{} \"{}{}{}{}\"",
                    match mode {
                        SayMode::Team => "tchat",
                        _ => "chat",
                    },
                    name,
                    94 as char,
                    char::from(color as u8),
                    text
                );
                if self.say_to_allowed(host, slot, candidate, mode) {
                    host.send_server_command(candidate as i32, &line);
                }
            }
            return true;
        };
        let line = format!(
            "{} \"{}{}{}{}\"",
            match mode {
                SayMode::Team => "tchat",
                _ => "chat",
            },
            name,
            94 as char,
            char::from(color as u8),
            text
        );
        if self.say_to_allowed(host, slot, target_slot, mode) {
            host.send_server_command(target_slot as i32, &line);
        }
        true
    }

    /// `say` command gate (`say` / `say_team`).
    pub fn say_command<H: GameCommandHost>(
        &self,
        host: &mut H,
        slot: usize,
        argv: &[String],
        mode: SayMode,
        arg0: bool,
    ) -> bool {
        if argv.len() < 2 && !arg0 {
            return false;
        }
        self.say(
            host,
            slot,
            None,
            mode,
            &concat_args(argv, if arg0 { 0 } else { 1 }),
        )
    }

    /// `tell <slot> <text>` — target must be a live client.
    pub fn tell<H: GameCommandHost>(&self, host: &mut H, slot: usize, argv: &[String]) -> bool {
        if argv.len() < 2 {
            return false;
        }
        let target = crate::q3_config::game_atoi(&argv[1]);
        if target < 0 || target >= host.max_clients() as i32 {
            return false;
        }
        let target_client = host.client(target as usize);
        if !target_client.inuse || !target_client.has_client {
            return false;
        }
        let text = concat_args(argv, 2);
        host.log(&format!(
            "tell: {} to {}: {text}\n",
            host.client(slot).netname,
            target_client.netname
        ));
        self.say(host, slot, Some(target as usize), SayMode::Tell, &text);
        if (target as usize) != slot && !host.client(slot).bot {
            self.say(host, slot, Some(slot), SayMode::Tell, &text);
        }
        true
    }

    /// `voice` routing decision (`vchat` / `vtchat` / `vtell`).
    pub fn voice<H: GameCommandHost>(
        &self,
        host: &mut H,
        slot: usize,
        target: Option<usize>,
        mode: SayMode,
        id: &str,
        voice_only: bool,
    ) -> bool {
        let mut mode = mode;
        if host.settings().game_type < GT_TEAM && mode == SayMode::Team {
            mode = SayMode::All;
        }
        let command = match mode {
            SayMode::Team => "vtchat",
            SayMode::Tell => "vtell",
            SayMode::All => "vchat",
        };
        let color = match mode {
            SayMode::Team => 53,
            SayMode::Tell => 54,
            SayMode::All => 50,
        };
        let line = format!(
            "{command} {} {slot} {color} {id}",
            if voice_only { 1 } else { 0 }
        );
        let Some(target_slot) = target else {
            if host.settings().dedicated {
                host.print_to(
                    slot,
                    &format!("voice: {} {id}\n", host.client(slot).netname),
                );
            }
            for candidate in 0..host.max_clients() {
                if self.voice_to_allowed(host, slot, candidate, mode) {
                    host.send_server_command(candidate as i32, &line);
                }
            }
            return true;
        };
        if self.voice_to_allowed(host, slot, target_slot, mode) {
            host.send_server_command(target_slot as i32, &line);
        }
        true
    }

    /// `voiceTo` target filter (tournament mutes voice).
    pub fn voice_to_allowed<H: GameCommandHost>(
        &self,
        host: &H,
        from: usize,
        target: usize,
        mode: SayMode,
    ) -> bool {
        let target_client = host.client(target);
        if !target_client.inuse || !target_client.has_client {
            return false;
        }
        if mode == SayMode::Team && !same_team(host, host.client(from).team, target_client.team) {
            return false;
        }
        if host.settings().game_type == GT_TOURNAMENT {
            return false;
        }
        true
    }

    /// `vtaunt` id decision — returns the voice id to play.
    pub fn voice_taunt_id<H: GameCommandHost>(&self, host: &H, slot: usize) -> String {
        let client = host.client(slot);
        if client.last_killed_client >= 0
            && client.last_killed_client != slot as i32
            && client.last_killed_client < host.max_clients() as i32
        {
            let target = host.client(client.last_killed_client as usize);
            if target.has_client {
                return if target.last_hurt_mod == MOD_GAUNTLET {
                    "kill_gauntlet".to_string()
                } else {
                    "kill_insult".to_string()
                };
            }
        }
        if host.settings().game_type >= GT_TEAM {
            for candidate in 0..host.max_clients() {
                if candidate == slot {
                    continue;
                }
                let target = host.client(candidate);
                if target.has_client
                    && target.team == client.team
                    && target.reward_time > host.time()
                {
                    return "praise".to_string();
                }
            }
        }
        "taunt".to_string()
    }

    /// `vtaunt` — enemy `death_insult`, kill `gauntlet`/`insult` or
    /// `praise` tell pair (bots skipped, markers cleared), else the
    /// `taunt` broadcast. Tournament voice is muted by `voiceTo`.
    pub fn voice_taunt<H: GameCommandHost>(&self, host: &mut H, slot: usize) {
        let client = host.client(slot);
        let pair = |host: &mut H, target: usize, target_bot: bool, id: &str| {
            if !target_bot {
                self.voice(host, slot, Some(target), SayMode::Tell, id, false);
            }
            if !client.bot {
                self.voice(host, slot, Some(slot), SayMode::Tell, id, false);
            }
        };
        if client.enemy_slot >= 0
            && client.enemy_has_client
            && client.enemy_last_killed == slot as i32
        {
            let target = client.enemy_slot as usize;
            let target_bot = client.enemy_bot;
            pair(host, target, target_bot, "death_insult");
            host.clear_enemy(slot);
            return;
        }
        if client.last_killed_client >= 0
            && client.last_killed_client != slot as i32
            && client.last_killed_client < host.max_clients() as i32
        {
            let target_slot = client.last_killed_client as usize;
            let target = host.client(target_slot);
            if target.has_client {
                let id = if target.last_hurt_mod == MOD_GAUNTLET {
                    "kill_gauntlet"
                } else {
                    "kill_insult"
                };
                let target_bot = target.bot;
                pair(host, target_slot, target_bot, id);
                host.set_last_killed(slot, -1);
                return;
            }
        }
        if host.settings().game_type >= GT_TEAM {
            for candidate in 0..64 {
                if candidate == slot {
                    continue;
                }
                let target = host.client(candidate);
                if target.has_client
                    && target.team == client.team
                    && target.reward_time > host.time()
                {
                    let target_bot = target.bot;
                    pair(host, candidate, target_bot, "praise");
                    return;
                }
            }
        }
        self.voice(host, slot, None, SayMode::All, "taunt", false);
    }

    /// `gc <slot> <order>` — bot order tell.
    pub fn game_command<H: GameCommandHost>(&self, host: &mut H, slot: usize, argv: &[String]) {
        let target = crate::q3_config::game_atoi(argv.get(1).map(String::as_str).unwrap_or(""));
        let order = crate::q3_config::game_atoi(argv.get(2).map(String::as_str).unwrap_or(""));
        if !(0..64).contains(&target) || order < 0 || order >= ORDERS.len() as i32 {
            return;
        }
        let text = ORDERS[order as usize];
        self.say(host, slot, Some(target as usize), SayMode::Tell, text);
        self.say(host, slot, Some(slot), SayMode::Tell, text);
    }

    /// `callvote` — opens (or replaces) the shared vote.
    pub fn call_vote<H: GameCommandHost>(&mut self, host: &mut H, slot: usize, argv: &[String]) {
        let settings = host.settings();
        if !settings.allow_vote {
            self.print(host, slot, "Voting not allowed here.\n");
            return;
        }
        if self.vote.time != 0 {
            self.print(host, slot, "A vote is already in progress.\n");
            return;
        }
        let client = host.client(slot);
        if client.vote_count >= MAX_VOTE_COUNT {
            self.print(host, slot, "You have called the maximum number of votes.\n");
            return;
        }
        if client.team == TEAM_SPECTATOR {
            self.print(host, slot, "Not allowed to call a vote as spectator.\n");
            return;
        }
        let command = argv.get(1).cloned().unwrap_or_default();
        let parameter = argv.get(2).cloned().unwrap_or_default();
        let key = command.to_ascii_lowercase();
        if command.contains([';', '\r', '\n', '"']) || parameter.contains([';', '\r', '\n', '"']) {
            self.print(host, slot, "Invalid vote string.\n");
            return;
        }
        if !VOTE_COMMANDS.contains(&key.as_str()) {
            self.print(host, slot, "Invalid vote string.\n");
            self.print(
                host,
                slot,
                "Vote commands are: map_restart, nextmap, map <mapname>, g_gametype <n>, kick <player>, clientkick <clientnum>, g_doWarmup, timelimit <time>, fraglimit <frags>.\n",
            );
            return;
        }
        if self.vote.execute_time != 0 {
            let queued = std::mem::take(&mut self.vote.string);
            self.vote.execute_time = 0;
            host.append_console_command(&format!("{queued}\n"));
        }
        if key == "g_gametype" {
            let vote_type = crate::q3_config::game_atoi(&parameter);
            if vote_type == GT_SINGLE_PLAYER || !(GT_FFA..GT_MAX_GAME_TYPE).contains(&vote_type) {
                self.print(host, slot, "Invalid gametype.\n");
                return;
            }
            let name = GAME_NAMES.get(vote_type as usize).copied().unwrap_or("");
            self.vote.string = format!("{command} {vote_type}");
            self.vote.display_string = format!("{command} {name}");
        } else if key == "map" {
            let nextmap = bounded(&host.get_cvar("nextmap"), MAX_STRING_CHARS);
            if !nextmap.is_empty() {
                self.vote.string = format!("{command} {parameter}; set nextmap \"{nextmap}\"");
            } else {
                self.vote.string = format!("{command} {parameter}");
            }
            self.vote.display_string = self.vote.string.clone();
        } else if key == "nextmap" {
            if bounded(&host.get_cvar("nextmap"), MAX_STRING_CHARS).is_empty() {
                self.print(host, slot, "nextmap not set.\n");
                return;
            }
            self.vote.string = "vstr nextmap".to_string();
            self.vote.display_string = self.vote.string.clone();
        } else {
            self.vote.string = format!("{command} \"{parameter}\"");
            self.vote.display_string = self.vote.string.clone();
        }
        host.send_server_command(
            -1,
            &format!("print \"{} called a vote.\n\"", client.netname),
        );
        self.vote.time = host.time();
        self.vote.yes = 1;
        self.vote.no = 0;
        for candidate in 0..host.max_clients() {
            let c = host.client(candidate);
            host.set_vote(candidate, false, c.eflags & EF_TEAMVOTED != 0);
        }
        host.set_vote(slot, true, client.eflags & EF_TEAMVOTED != 0);
        host.set_configstring(8, &format!("{}", self.vote.time));
        host.set_configstring(9, &self.vote.display_string);
        host.set_configstring(10, &format!("{}", self.vote.yes));
        host.set_configstring(11, &format!("{}", self.vote.no));
    }

    /// `vote` — casts one shared vote.
    pub fn vote<H: GameCommandHost>(&mut self, host: &mut H, slot: usize, argv: &[String]) {
        if self.vote.time == 0 {
            self.print(host, slot, "No vote in progress.\n");
            return;
        }
        let client = host.client(slot);
        if client.eflags & EF_VOTED != 0 {
            self.print(host, slot, "Vote already cast.\n");
            return;
        }
        if client.team == TEAM_SPECTATOR {
            self.print(host, slot, "Not allowed to vote as spectator.\n");
            return;
        }
        self.print(host, slot, "Vote cast.\n");
        host.set_vote(slot, true, client.eflags & EF_TEAMVOTED != 0);
        let text = argv.get(1).cloned().unwrap_or_default();
        let first = text.chars().next().unwrap_or(' ');
        let second = text.chars().nth(1).unwrap_or('\0');
        if first == 'y' || second == 'Y' || second == '1' {
            self.vote.yes = self.vote.yes.wrapping_add(1);
            host.set_configstring(10, &format!("{}", self.vote.yes));
        } else {
            self.vote.no = self.vote.no.wrapping_add(1);
            host.set_configstring(11, &format!("{}", self.vote.no));
        }
    }

    /// `callteamvote` — opens a per-team `leader` vote.
    pub fn call_team_vote<H: GameCommandHost>(
        &mut self,
        host: &mut H,
        slot: usize,
        argv: &[String],
    ) -> Result<(), String> {
        let client = host.client(slot);
        let team = client.team;
        let offset = if team == TEAM_RED {
            0
        } else if team == TEAM_BLUE {
            1
        } else {
            return Ok(());
        };
        if !host.settings().allow_vote {
            self.print(host, slot, "Voting not allowed here.\n");
            return Ok(());
        }
        if self.team_votes[offset].time != 0 {
            self.print(host, slot, "A team vote is already in progress.\n");
            return Ok(());
        }
        if client.team_vote_count >= MAX_VOTE_COUNT {
            self.print(
                host,
                slot,
                "You have called the maximum number of team votes.\n",
            );
            return Ok(());
        }
        let command = argv.get(1).cloned().unwrap_or_default();
        let mut parameter = String::new();
        for (index, arg) in argv.iter().enumerate().skip(2) {
            if index > 2 {
                parameter.push(' ');
            }
            if parameter.len() >= MAX_STRING_CHARS {
                return Err("Team vote arguments overflow the source string buffer".to_string());
            }
            parameter.push_str(&bounded(arg, MAX_STRING_CHARS - parameter.len()));
        }
        if command.contains(';') || parameter.contains(';') {
            self.print(host, slot, "Invalid vote string.\n");
            return Ok(());
        }
        if !command.eq_ignore_ascii_case("leader") {
            self.print(host, slot, "Invalid vote string.\n");
            self.print(host, slot, "Team vote commands are: leader <player>.\n");
            return Ok(());
        }
        let mut target = slot as i32;
        if !parameter.is_empty() {
            let mut digits = 0usize;
            for ch in parameter.chars() {
                if digits < 3 && ch.is_ascii_digit() {
                    digits += 1;
                } else {
                    break;
                }
            }
            if digits >= 3 || parameter.chars().nth(digits).is_none() {
                target = crate::q3_config::game_atoi(&parameter);
                if target < 0 || target >= host.max_clients() as i32 {
                    self.print(host, slot, &format!("Bad client slot: {target}\n"));
                    return Ok(());
                }
                if !host.client(target as usize).inuse {
                    self.print(host, slot, &format!("Client {target} is not active\n"));
                    return Ok(());
                }
            } else {
                let name = clean_name(&parameter);
                let mut found = -1i32;
                for candidate in 0..host.max_clients() {
                    let c = host.client(candidate);
                    if c.connected != 0 && c.team == team && clean_name(&c.netname) == name {
                        found = candidate as i32;
                        break;
                    }
                }
                if found < 0 {
                    self.print(
                        host,
                        slot,
                        &format!("{parameter} is not a valid player on your team.\n"),
                    );
                    return Ok(());
                }
                target = found;
            }
        }
        self.team_votes[offset].string = format!("{command} {target}");
        for candidate in 0..host.max_clients() {
            let c = host.client(candidate);
            if c.connected != 0 && c.team == team {
                host.send_server_command(
                    candidate as i32,
                    &format!("print \"{} called a team vote.\n\"", client.netname),
                );
            }
        }
        self.team_votes[offset].time = host.time();
        self.team_votes[offset].yes = 1;
        self.team_votes[offset].no = 0;
        for candidate in 0..host.max_clients() {
            let c = host.client(candidate);
            if c.team == team {
                host.set_vote(candidate, c.eflags & EF_VOTED != 0, false);
            }
        }
        host.set_vote(slot, client.eflags & EF_VOTED != 0, true);
        host.set_configstring(
            12 + offset as i32,
            &format!("{}", self.team_votes[offset].time),
        );
        host.set_configstring(14 + offset as i32, &self.team_votes[offset].string.clone());
        host.set_configstring(
            16 + offset as i32,
            &format!("{}", self.team_votes[offset].yes),
        );
        host.set_configstring(
            18 + offset as i32,
            &format!("{}", self.team_votes[offset].no),
        );
        Ok(())
    }

    /// `teamvote` — casts one team vote.
    pub fn team_vote<H: GameCommandHost>(&mut self, host: &mut H, slot: usize, argv: &[String]) {
        let client = host.client(slot);
        let team = client.team;
        let offset = if team == TEAM_RED {
            0
        } else if team == TEAM_BLUE {
            1
        } else {
            return;
        };
        if self.team_votes[offset].time == 0 {
            self.print(host, slot, "No team vote in progress.\n");
            return;
        }
        if client.eflags & EF_TEAMVOTED != 0 {
            self.print(host, slot, "Team vote already cast.\n");
            return;
        }
        self.print(host, slot, "Team vote cast.\n");
        host.set_vote(slot, client.eflags & EF_VOTED != 0, true);
        let text = argv.get(1).cloned().unwrap_or_default();
        let first = text.chars().next().unwrap_or(' ');
        let second = text.chars().nth(1).unwrap_or('\0');
        if first == 'y' || second == 'Y' || second == '1' {
            self.team_votes[offset].yes = self.team_votes[offset].yes.wrapping_add(1);
            host.set_configstring(
                16 + offset as i32,
                &format!("{}", self.team_votes[offset].yes),
            );
        } else {
            self.team_votes[offset].no = self.team_votes[offset].no.wrapping_add(1);
            host.set_configstring(
                18 + offset as i32,
                &format!("{}", self.team_votes[offset].no),
            );
        }
    }

    /// `setviewpos` — cheats gate, arity gate, host teleport.
    pub fn set_view_position<H: GameCommandHost>(
        &self,
        host: &mut H,
        slot: usize,
        argv: &[String],
    ) {
        if !host.settings().cheats {
            self.print(host, slot, "Cheats are not enabled on this server.\n");
            return;
        }
        if argv.len() != 5 {
            self.print(host, slot, "usage: setviewpos x y z yaw\n");
            return;
        }
        let num = |s: &str| -> f64 { quake_core::game_numeric::game_atof(s) };
        host.teleport(
            slot,
            (num(&argv[1]), num(&argv[2]), num(&argv[3])),
            (0.0, num(&argv[4]), 0.0),
        );
    }

    /// `follow <slot>` — resolves and validates the follow target,
    /// promotes to spectator through `setTeam`, then follows.
    pub fn follow<H: GameCommandHost>(
        &mut self,
        host: &mut H,
        slot: usize,
        argv: &[String],
    ) -> bool {
        let client = host.client(slot);
        if argv.len() != 2 {
            if client.spectator_state == SPEC_FOLLOW {
                self.stop_following(host, slot);
            }
            return false;
        }
        let Some(target) = self.client_number_from_string(host, slot, &argv[1]) else {
            return false;
        };
        if target == slot || host.client(target).team == TEAM_SPECTATOR {
            return false;
        }
        if host.settings().game_type == GT_TOURNAMENT && client.team == TEAM_FREE {
            host.set_losses(slot, client.losses + 1);
        }
        if client.team != TEAM_SPECTATOR {
            self.set_team(host, slot, "spectator");
        }
        host.apply_team(slot, TEAM_SPECTATOR, SPEC_FOLLOW, target as i32);
        true
    }

    /// Top-level `dispatch` routing (`dispatchCommand` switch).
    /// Returns the routed command name for host fallthrough.
    pub fn dispatch<H: GameCommandHost>(
        &mut self,
        host: &mut H,
        slot: usize,
        argv: &[String],
    ) -> Option<GameCommandRoute> {
        if !(0..host.max_clients()).contains(&slot) || !host.client(slot).has_client {
            return None;
        }
        // `Arguments` validation (`dispatch` prints `GameCommandError`
        // messages): token cap, byte-string check, per-arg truncation.
        if argv.len() > 1024 {
            self.print(host, slot, "Command exceeds MAX_STRING_TOKENS\n");
            return None;
        }
        let mut bounded_argv = Vec::with_capacity(argv.len());
        for value in argv {
            match bounded_checked(value, MAX_STRING_CHARS) {
                Ok(truncated) => bounded_argv.push(truncated),
                Err(error) => {
                    self.print(host, slot, &format!("{}\n", error.message()));
                    return None;
                }
            }
        }
        let argv = bounded_argv.as_slice();
        let command = argv.first().cloned().unwrap_or_default();
        let key = command.to_ascii_lowercase();
        match key.as_str() {
            "say" => {
                self.say_command(host, slot, argv, SayMode::All, false);
                return Some(GameCommandRoute::Say);
            }
            "say_team" => {
                self.say_command(host, slot, argv, SayMode::Team, false);
                return Some(GameCommandRoute::SayTeam);
            }
            "tell" => {
                self.tell(host, slot, argv);
                return Some(GameCommandRoute::Tell);
            }
            "vsay" => {
                if argv.len() >= 2 {
                    self.voice(host, slot, None, SayMode::All, &concat_args(argv, 1), false);
                }
                return Some(GameCommandRoute::VoiceSay);
            }
            "vsay_team" => {
                if argv.len() >= 2 {
                    self.voice(
                        host,
                        slot,
                        None,
                        SayMode::Team,
                        &concat_args(argv, 1),
                        false,
                    );
                }
                return Some(GameCommandRoute::VoiceSayTeam);
            }
            "vtell" => {
                self.voice_tell(host, slot, argv, false);
                return Some(GameCommandRoute::VoiceTell);
            }
            "vosay" => {
                if argv.len() >= 2 {
                    self.voice(host, slot, None, SayMode::All, &concat_args(argv, 1), true);
                }
                return Some(GameCommandRoute::VoiceOnlySay);
            }
            "vosay_team" => {
                if argv.len() >= 2 {
                    self.voice(host, slot, None, SayMode::Team, &concat_args(argv, 1), true);
                }
                return Some(GameCommandRoute::VoiceOnlySayTeam);
            }
            "votell" => {
                self.voice_tell(host, slot, argv, true);
                return Some(GameCommandRoute::VoiceOnlyTell);
            }
            "vtaunt" => {
                self.voice_taunt(host, slot);
                return Some(GameCommandRoute::VoiceTaunt);
            }
            "score" => {
                return Some(GameCommandRoute::Score);
            }
            _ => {}
        }
        if host_intermission(host) {
            self.say_command(host, slot, argv, SayMode::All, true);
            return Some(GameCommandRoute::Say);
        }
        match key.as_str() {
            "give" => {
                self.give(host, slot, argv);
                Some(GameCommandRoute::Give)
            }
            "god" => {
                self.toggle(host, slot, "god");
                Some(GameCommandRoute::Toggle)
            }
            "notarget" => {
                self.toggle(host, slot, "notarget");
                Some(GameCommandRoute::Toggle)
            }
            "noclip" => {
                self.toggle(host, slot, "noclip");
                Some(GameCommandRoute::Toggle)
            }
            "kill" => {
                self.kill(host, slot);
                Some(GameCommandRoute::Kill)
            }
            "teamtask" => {
                self.team_task(host, slot, argv);
                Some(GameCommandRoute::TeamTask)
            }
            "levelshot" => {
                self.levelshot(host, slot);
                Some(GameCommandRoute::Levelshot)
            }
            "follow" => {
                self.follow(host, slot, argv);
                Some(GameCommandRoute::Follow)
            }
            "follownext" => {
                self.follow_cycle(host, slot, 1);
                Some(GameCommandRoute::FollowCycle(1))
            }
            "followprev" => {
                self.follow_cycle(host, slot, -1);
                Some(GameCommandRoute::FollowCycle(-1))
            }
            "team" => {
                self.team_command(host, slot, argv);
                Some(GameCommandRoute::Team)
            }
            "where" => {
                let line = host.read_vtos(slot);
                self.print(host, slot, &format!("{line}\n"));
                Some(GameCommandRoute::Where)
            }
            "callvote" => {
                self.call_vote(host, slot, argv);
                Some(GameCommandRoute::CallVote)
            }
            "vote" => {
                self.vote(host, slot, argv);
                Some(GameCommandRoute::Vote)
            }
            "callteamvote" => {
                if let Err(message) = self.call_team_vote(host, slot, argv) {
                    self.print(host, slot, &format!("{message}\n"));
                }
                Some(GameCommandRoute::CallTeamVote)
            }
            "teamvote" => {
                self.team_vote(host, slot, argv);
                Some(GameCommandRoute::TeamVote)
            }
            "gc" => {
                self.game_command(host, slot, argv);
                Some(GameCommandRoute::GameCommand)
            }
            "setviewpos" => {
                self.set_view_position(host, slot, argv);
                Some(GameCommandRoute::SetViewPosition)
            }
            "stats" => Some(GameCommandRoute::Stats),
            _ => {
                self.print(host, slot, &format!("unknown cmd {command}\n"));
                Some(GameCommandRoute::Unknown)
            }
        }
    }

    /// `voiceTell <slot> <id>` (`vtell` / `votell`).
    pub fn voice_tell<H: GameCommandHost>(
        &self,
        host: &mut H,
        slot: usize,
        argv: &[String],
        voice_only: bool,
    ) -> bool {
        if argv.len() < 2 {
            return false;
        }
        let target = crate::q3_config::game_atoi(&argv[1]);
        if target < 0 || target >= host.max_clients() as i32 {
            return false;
        }
        let target_client = host.client(target as usize);
        if !target_client.inuse || !target_client.has_client {
            return false;
        }
        let id = concat_args(argv, 2);
        host.log(&format!(
            "vtell: {} to {}: {id}\n",
            host.client(slot).netname,
            target_client.netname
        ));
        self.voice(
            host,
            slot,
            Some(target as usize),
            SayMode::Tell,
            &id,
            voice_only,
        );
        if (target as usize) != slot && !host.client(slot).bot {
            self.voice(host, slot, Some(slot), SayMode::Tell, &id, voice_only);
        }
        true
    }
}

/// `dispatch` routing result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameCommandRoute {
    Say,
    SayTeam,
    Tell,
    VoiceSay,
    VoiceSayTeam,
    VoiceTell,
    VoiceOnlySay,
    VoiceOnlySayTeam,
    VoiceOnlyTell,
    VoiceTaunt,
    Score,
    Give,
    Toggle,
    Kill,
    TeamTask,
    Levelshot,
    Follow,
    FollowCycle(i32),
    Team,
    Where,
    CallVote,
    Vote,
    CallTeamVote,
    TeamVote,
    GameCommand,
    SetViewPosition,
    Stats,
    Unknown,
}

/// Scoreboard row (`g_cmds.c` `Cmd_Score_f` entry).
#[derive(Clone, Debug, PartialEq)]
pub struct ScoreboardRow {
    pub slot: i32,
    pub score: i32,
    pub ping: i32,
    pub minutes: i32,
    pub powerups: i32,
    pub accuracy: i32,
    pub impressive: i32,
    pub excellent: i32,
    pub gauntlet: i32,
    pub defend: i32,
    pub assist: i32,
    pub perfect: i32,
    pub captures: i32,
}

/// `set_info_value` for `teamtask` (`core/cvars/info.ts` minimal
/// support): replaces or appends `key\value`, capped at 1023 chars.
pub fn set_info_value(userinfo: &str, key: &str, value: &str) -> String {
    let pair = format!("{key}\\{value}");
    let (mut out, found) = rewrite_info_pair(userinfo, key, value);
    if !found {
        out.push_str(&pair);
    }
    out.chars().take(1023).collect()
}

fn rewrite_info_pair(userinfo: &str, key: &str, value: &str) -> (String, bool) {
    let tokens: Vec<&str> = userinfo.split('\\').collect();
    let mut out = String::new();
    let mut found = false;
    let mut index = 0usize;
    while index < tokens.len() {
        if index + 1 < tokens.len() && tokens[index] == key {
            out.push_str(key);
            out.push('\\');
            out.push_str(value);
            out.push('\\');
            found = true;
            index += 2;
        } else {
            if index > 0 {
                out.push('\\');
            }
            out.push_str(tokens[index]);
            index += 1;
        }
    }
    let trimmed = out.trim_start_matches('\\').to_string();
    (trimmed, found)
}

fn truncate(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

fn same_team<H: GameCommandHost>(host: &H, first: i32, second: i32) -> bool {
    // `team.ts onSameTeam`: team games only, plain session-team
    // equality. Equal FREE/SPECTATOR pairs count (the old extra
    // exclusions and the `true` low-gametype arm diverged); team
    // chat in sub-team gametypes is already downgraded to `all`.
    host.settings().game_type >= GT_TEAM && first == second
}

fn pick_team_key<H: GameCommandHost>(host: &H, slot: usize) -> i32 {
    let mut red = 0i32;
    let mut blue = 0i32;
    for candidate in 0..host.max_clients() {
        if candidate == slot {
            continue;
        }
        match host.client(candidate).team {
            TEAM_RED => red += 1,
            TEAM_BLUE => blue += 1,
            _ => {}
        }
    }
    if red <= blue {
        TEAM_RED
    } else {
        TEAM_BLUE
    }
}

/// Intermission gate placeholder: host intermission time is exposed
/// via `num_non_spectator`'s third component (0 == playing).
fn host_intermission<H: GameCommandHost>(host: &H) -> bool {
    host.num_non_spectator().2 != 0
}

// --- Gap ports: GameCommandError / GameCommandImports / concatCommandArgs ---
// `CommandSettings` is already ported as `GameCommandSettings` above with
// identical fields; no duplicate is added here.
// `GameCommandHost` above already bundles the equivalent call surface; the
// standalone `GameCommandImports` seam below keeps the exact TS engine-import
// interface for hosts that do not need the full game-module delegates.

/// `GameCommandError` in `commands.ts`: thrown by `Arguments` validation,
/// `bounded` byte checks and concat start/length guards. Caught by
/// `dispatch` and printed as the inner message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameCommandError(pub String);

impl GameCommandError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
    /// Exact TS `error.message` (without the `name` prefix).
    pub fn message(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for GameCommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "GameCommandError: {}", self.0)
    }
}

impl std::error::Error for GameCommandError {}

/// `GameCommandImports` in `commands.ts`: engine imports the command runtime
/// calls. Engine effects stay host-bound; the orchestrator supplies the
/// implementation. Note `print` here is the console print (no slot), unlike
/// `GameCommandHost::print_to` which targets one client via slot.
pub trait GameCommandImports {
    fn send_server_command(&mut self, client_num: i32, text: &str);
    fn set_configstring(&mut self, index: i32, text: &str);
    fn append_console_command(&mut self, text: &str);
    fn get_cvar(&self, name: &str) -> String;
    fn get_userinfo(&self, client_num: i32) -> String;
    fn set_userinfo(&mut self, client_num: i32, text: &str);
    fn log(&mut self, text: &str);
    fn print(&mut self, text: &str);
}

/// Checked `bounded` (`commands.ts`): cut at NUL, cap at `capacity - 1`
/// chars, reject chars above 255.
fn bounded_checked(text: &str, capacity: usize) -> Result<String, GameCommandError> {
    let nul = text.find('\0').unwrap_or(text.len());
    let result: String = text[..nul].chars().take(capacity - 1).collect();
    for ch in result.chars() {
        if (ch as u32) > 255 {
            return Err(GameCommandError::new("Game commands require byte strings"));
        }
    }
    Ok(result)
}

/// `concatCommandArgs` in `commands.ts` (`Arguments` validation + concat):
/// rejects a negative/non-integer start, argv longer than 1024 tokens, and
/// any non-byte arg (all args, not only from `start`). Concatenates from
/// `start` with single-space separators, stopping before the result would
/// reach `MAX_STRING_CHARS - 1` chars.
pub fn concat_command_args(argv: &[String], start: i32) -> Result<String, GameCommandError> {
    if start < 0 {
        return Err(GameCommandError::new(
            "ConcatArgs start must be a nonnegative integer",
        ));
    }
    if argv.len() > 1024 {
        return Err(GameCommandError::new("Command exceeds MAX_STRING_TOKENS"));
    }
    let mut values = Vec::with_capacity(argv.len());
    for value in argv {
        values.push(bounded_checked(value, MAX_STRING_CHARS)?);
    }
    let from = start as usize;
    let mut result = String::new();
    let mut result_chars = 0usize;
    for (index, value) in values.iter().enumerate().skip(from) {
        let value_chars = value.chars().count();
        if result_chars + value_chars >= MAX_STRING_CHARS - 1 {
            break;
        }
        result.push_str(value);
        result_chars += value_chars;
        if index != values.len() - 1 {
            result.push(' ');
            result_chars += 1;
        }
    }
    Ok(result)
}

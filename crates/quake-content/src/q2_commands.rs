// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 player command kernels. Pure core of
//! `src/content/q2/base/player/commands.ts`: inventory order, chat
//! flood protection, say formatting, team scope, cheat gating, and
//! the client command table.

pub const CHAT_MAX_CHARS: usize = 150;
pub const FLOOD_WINDOW: usize = 10;
pub const DMFLAG_TEAM_CHAT: i32 = 64;
pub const DMFLAG_FORCE_TEAM: i32 = 128;
pub const DEATHMATCH_FLAG: i32 = 512;
pub const FL_CHEAT_GOD: i32 = 16;
pub const FL_CHEAT_NOTARGET: i32 = 32;

/// `inventoryOrder` from g_items.c restricted to holdable items.
pub const INVENTORY_ORDER: [&str; 36] = [
    "item_power_screen",
    "item_power_shield",
    "weapon_blaster",
    "weapon_shotgun",
    "weapon_supershotgun",
    "weapon_machinegun",
    "weapon_chaingun",
    "ammo_grenades",
    "weapon_grenadelauncher",
    "weapon_rocketlauncher",
    "weapon_hyperblaster",
    "weapon_railgun",
    "weapon_bfg",
    "ammo_shells",
    "ammo_bullets",
    "ammo_cells",
    "ammo_rockets",
    "ammo_slugs",
    "item_quad",
    "item_invulnerability",
    "item_silencer",
    "item_breather",
    "item_enviro",
    "item_ancient_head",
    "item_adrenaline",
    "item_bandolier",
    "item_pack",
    "key_data_cd",
    "key_power_cube",
    "key_pyramid",
    "key_data_spinner",
    "key_pass",
    "key_blue_key",
    "key_red_key",
    "key_commander_head",
    "key_airstrike_target",
];

/// Gesture animations: name, first frame, last frame.
pub const GESTURES: [(&str, i32, i32); 5] = [
    ("flipoff", 72, 83),
    ("salute", 84, 94),
    ("taunt", 95, 111),
    ("wave", 112, 122),
    ("point", 123, 134),
];

/// Gesture lookup; out-of-range waves fall back to the last entry.
pub fn gesture(wave: i32) -> Option<(&'static str, i32, i32)> {
    let indexed = wave as usize;
    if indexed < GESTURES.len() {
        Some(GESTURES[indexed])
    } else {
        GESTURES.last().copied()
    }
}

/// Team from skin: prefix before `/` when the force-team flag is set,
/// else the suffix.
pub fn team_from_skin(deathmatch_flags: i32, skin: &str) -> String {
    match skin.find('/') {
        None => skin.to_string(),
        Some(slash) => {
            if (deathmatch_flags & DMFLAG_FORCE_TEAM) != 0 {
                skin[..slash].to_string()
            } else {
                skin[slash + 1..].to_string()
            }
        }
    }
}

/// Rank in inventory order; unknown items sort after all known items.
pub fn item_rank(classname: &str) -> usize {
    INVENTORY_ORDER
        .iter()
        .position(|name| *name == classname)
        .unwrap_or(INVENTORY_ORDER.len())
}

/// Client command definitions: name -> intermission flag.
pub const CLIENT_COMMANDS: [(&str, bool); 28] = [
    ("say", true),
    ("say_team", true),
    ("players", true),
    ("playerlist", true),
    ("score", true),
    ("help", true),
    ("use", false),
    ("drop", false),
    ("inven", false),
    ("invnext", false),
    ("invprev", false),
    ("invnextw", false),
    ("invprevw", false),
    ("invnextp", false),
    ("invprevp", false),
    ("invuse", false),
    ("invdrop", false),
    ("weapprev", false),
    ("weapnext", false),
    ("weaplast", false),
    ("kill", false),
    ("putaway", false),
    ("wave", false),
    ("god", false),
    ("notarget", false),
    ("noclip", false),
    ("give", false),
    ("target", false),
];

/// players line: score padded to 3, name.
pub fn players_line(score: i32, name: &str) -> String {
    format!("{:>3} {name}\n", score)
}

/// playerlist line: mm:ss ping padded 4, score padded 3, name (+ spectator).
pub fn playerlist_line(seconds: i64, ping: i32, score: i32, name: &str, spectator: bool) -> String {
    let minutes = seconds / 60;
    let secs = seconds % 60;
    let suffix = if spectator { " (spectator)" } else { "" };
    format!("{minutes:>02}:{secs:>02} {ping:>4} {score:>3} {name}{suffix}\n")
}

/// Total message cap for player lists.
pub const PLAYER_LIST_CAP: usize = 1280;

/// Item filter for inventory cycling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemFilter {
    All,
    Weapon,
    Power,
}

/// Cycling select: next usable, owned, filter-matching item after `first`
/// in rank-sorted order, wrapping around. Per-item flags are
/// (usable, owned, is_weapon, is_power).
pub fn select_next(
    sorted_ids: &[String],
    first: usize,
    direction: i32,
    flags: &[(bool, bool, bool, bool)],
    filter: ItemFilter,
) -> Option<usize> {
    let len = sorted_ids.len();
    if len == 0 {
        return None;
    }
    for step in 1..=len {
        let index = (first as i64 + direction as i64 * step as i64 + 2 * len as i64)
            .rem_euclid(len as i64) as usize;
        let (usable, owned, is_weapon, is_power) = flags[index];
        let filter_ok = match filter {
            ItemFilter::All => true,
            ItemFilter::Weapon => is_weapon,
            ItemFilter::Power => is_power,
        };
        if usable && owned && filter_ok {
            return Some(index);
        }
    }
    None
}

/// Chat allowed when the flood window is clear.
pub fn chat_allowed(
    flood_messages: i32,
    flood_seconds: f64,
    flood_times: &[f64],
    now: f64,
    lock_until: f64,
) -> bool {
    if flood_messages == 0 {
        return true;
    }
    if now < lock_until {
        return false;
    }
    if (flood_times.len() as i32) >= flood_messages {
        let window = flood_messages.min(FLOOD_WINDOW as i32) as usize;
        let previous = flood_times.get(flood_times.len().saturating_sub(window));
        if let Some(previous) = previous {
            if now - previous < flood_seconds {
                return false;
            }
        }
    }
    true
}

/// Say words: strip one pair of surrounding quotes.
pub fn say_words(args: &[String]) -> String {
    let mut words = args.join(" ");
    if words.starts_with('"') {
        words = words[1..].to_string();
        if words.ends_with('"') {
            words.pop();
        }
    }
    words
}

/// Say message: team-scoped name in parens, truncated to 150 chars + newline.
pub fn say_message(name: &str, words: &str, team: bool) -> String {
    let text = if team {
        format!("({name})")
    } else {
        name.to_string()
    };
    let full = format!("{text}: {words}");
    let mut truncated: String = full.chars().take(CHAT_MAX_CHARS).collect();
    truncated.push('\n');
    truncated
}

/// Team chat applies when either team flag is set.
pub fn team_chat(deathmatch_flags: i32) -> bool {
    (deathmatch_flags & (DMFLAG_TEAM_CHAT | DMFLAG_FORCE_TEAM)) != 0
}

/// Cheats require the cheats cvar in deathmatch-ish modes.
pub fn cheats_allowed(
    edition_rerelease: bool,
    max_clients: i32,
    deathmatch: bool,
    cheats: bool,
) -> bool {
    if (edition_rerelease && max_clients > 1) || deathmatch {
        return cheats;
    }
    true
}

#[cfg(test)]
mod q2_commands_tests {
    use super::*;

    #[test]
    fn inventory_order() {
        assert_eq!(INVENTORY_ORDER.len(), 36);
        assert_eq!(item_rank("weapon_blaster"), 2);
        assert_eq!(item_rank("key_airstrike_target"), 35);
        assert_eq!(item_rank("unknown_item"), 36);
    }

    #[test]
    fn command_table() {
        assert_eq!(CLIENT_COMMANDS.len(), 28);
        assert!(CLIENT_COMMANDS
            .iter()
            .any(|(name, intermission)| *name == "say" && *intermission));
        assert!(CLIENT_COMMANDS
            .iter()
            .any(|(name, intermission)| *name == "invnext" && !*intermission));
    }

    #[test]
    fn chat_flood() {
        assert!(chat_allowed(0, 4.0, &[], 100.0, 0.0));
        assert!(chat_allowed(4, 4.0, &[10.0, 11.0, 12.0, 13.0], 20.0, 0.0));
        assert!(!chat_allowed(4, 4.0, &[10.0, 11.0, 12.0, 13.0], 13.0, 0.0));
        assert!(!chat_allowed(4, 4.0, &[], 10.0, 20.0));
    }

    #[test]
    fn say_format() {
        assert_eq!(say_words(&["\"hi there\"".to_string()]), "hi there");
        assert_eq!(
            say_words(&["hi".to_string(), "there".to_string()]),
            "hi there"
        );
        assert_eq!(say_message("bob", "hi", false), "bob: hi\n");
        assert_eq!(say_message("bob", "hi", true), "(bob): hi\n");
        let long = "x".repeat(200);
        assert_eq!(say_message("n", &long, false).len(), 150 + 1);
        assert!(team_chat(DMFLAG_TEAM_CHAT));
        assert!(team_chat(DMFLAG_FORCE_TEAM));
        assert!(!team_chat(0));
        assert_eq!(team_from_skin(0, "red/bob"), "bob");
        assert_eq!(team_from_skin(128, "red/bob"), "red");
        assert_eq!(team_from_skin(0, "bob"), "bob");
    }

    #[test]
    fn cheats_gate() {
        assert!(cheats_allowed(true, 2, false, true));
        assert!(!cheats_allowed(true, 2, false, false));
        assert!(cheats_allowed(false, 1, false, false));
        assert!(!cheats_allowed(false, 1, true, false));
    }

    #[test]
    fn gestures_and_lines() {
        assert_eq!(gesture(0), Some(("flipoff", 72, 83)));
        assert_eq!(gesture(4), Some(("point", 123, 134)));
        assert_eq!(gesture(9), Some(("point", 123, 134)));
        assert_eq!(gesture(-1), Some(("point", 123, 134)));
        assert_eq!(players_line(12, "bob"), " 12 bob\n");
        assert_eq!(
            playerlist_line(125, 42, 7, "bob", false),
            "02:05   42   7 bob\n"
        );
        assert_eq!(
            playerlist_line(5, 9, 1, "bob", true),
            "00:05    9   1 bob (spectator)\n"
        );
    }

    #[test]
    fn item_cycling() {
        let ids: Vec<String> = vec!["a".into(), "b".into(), "c".into()];
        let flags = [
            (true, true, false, false),
            (true, true, true, false),
            (true, true, false, true),
        ];
        assert_eq!(select_next(&ids, 0, 1, &flags, ItemFilter::All), Some(1));
        assert_eq!(select_next(&ids, 0, 1, &flags, ItemFilter::Power), Some(2));
        assert_eq!(select_next(&ids, 0, 1, &flags, ItemFilter::Weapon), Some(1));
        assert_eq!(select_next(&ids, 2, 1, &flags, ItemFilter::All), Some(0));
        assert_eq!(select_next(&ids, 0, -1, &flags, ItemFilter::All), Some(2));
        let unusable = [(false, true, true, false); 3];
        assert_eq!(select_next(&ids, 0, 1, &unusable, ItemFilter::All), None);
    }
}

// ---------------------------------------------------------------------------
// Live dispatch (`runQ2ClientCommand` in `src/content/q2/base/player/commands.ts`).
// ---------------------------------------------------------------------------

/// Host hook override seam (TS `context.hooks.command`).
pub trait Q2CommandHost {
    fn hook_command(&self, command: &str, args: &[String]) -> bool {
        let _ = (command, args);
        false
    }
}

/// Client command lookup (lowercased in TS).
pub fn find_client_command(command: &str) -> Option<(&'static str, bool)> {
    let lower = command.to_lowercase();
    CLIENT_COMMANDS
        .iter()
        .find(|(name, _)| *name == lower)
        .copied()
}

/// Intermission gate: non-intermission commands are swallowed in intermission.
pub fn intermission_allows(definition: Option<(&str, bool)>, intermission_playing: bool) -> bool {
    if intermission_playing {
        return true;
    }
    matches!(definition, Some((_, true)))
}

/// Dispatch outcome from `runQ2ClientCommand`.
#[derive(Clone, Debug, PartialEq)]
pub enum CommandDispatch {
    HookHandled,
    IntermissionBlocked,
    SayFallback { words: String },
    Handled { name: &'static str, intermission: bool },
}

/// Port of `runQ2ClientCommand` control flow (pure part).
pub fn run_q2_client_command(
    source_command: &str,
    args: &[String],
    intermission_playing: bool,
    hook_handled: bool,
) -> CommandDispatch {
    let command = source_command.to_lowercase();
    if hook_handled {
        return CommandDispatch::HookHandled;
    }
    let definition = CLIENT_COMMANDS
        .iter()
        .find(|(name, _)| *name == command)
        .copied();
    if !intermission_playing && !matches!(definition, Some((_, true))) {
        return CommandDispatch::IntermissionBlocked;
    }
    if definition.is_none() {
        let mut words = vec![source_command.to_string()];
        words.extend(args.iter().cloned());
        let words = say_words(&words);
        return CommandDispatch::SayFallback { words };
    }
    let (name, intermission) = definition.unwrap();
    CommandDispatch::Handled { name, intermission }
}

/// Stateful chat flood state (`Q2PlayerState` flood fields).
#[derive(Clone, Debug, Default)]
pub struct ChatState {
    pub flood_times: Vec<f64>,
    pub flood_lock_until: f64,
}

/// Outcome of `q2ChatAllowed` (stateful, TS `q2ChatAllowed`).
#[derive(Clone, Debug, PartialEq)]
pub enum ChatOutcome {
    Allowed,
    Locked { seconds: f64, message: String },
    Flooded { message: String },
}

/// Port of `q2ChatAllowed` (stateful mutation).
pub fn q2_chat_allowed(
    state: &mut ChatState,
    flood_messages: i32,
    flood_seconds: f64,
    flood_wait_seconds: f64,
    now: f64,
) -> ChatOutcome {
    if flood_messages == 0 {
        return ChatOutcome::Allowed;
    }
    if now < state.flood_lock_until {
        let seconds = (state.flood_lock_until - now).trunc();
        return ChatOutcome::Locked {
            seconds,
            message: format!("You can't talk for {seconds} more seconds\n"),
        };
    }
    if state.flood_times.len() >= flood_messages as usize {
        let window = flood_messages.min(FLOOD_WINDOW as i32) as usize;
        let idx = state.flood_times.len().saturating_sub(window);
        if let Some(previous) = state.flood_times.get(idx) {
            if now - previous < flood_seconds {
                state.flood_lock_until = now + flood_wait_seconds;
                return ChatOutcome::Flooded {
                    message: format!(
                        "Flood protection:  You can't talk for {} seconds.\n",
                        flood_wait_seconds.trunc()
                    ),
                };
            }
        }
    }
    state.flood_times.push(now);
    if state.flood_times.len() > FLOOD_WINDOW {
        state.flood_times.remove(0);
    }
    ChatOutcome::Allowed
}

/// Player list row for `listPlayers`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerListRow {
    pub slot: i32,
    pub score: i32,
    pub name: String,
    pub entered_at: f64,
    pub ping: i32,
    pub spectator: bool,
}

/// `listPlayers` sort order: players by score, playerlist by slot.
pub fn sort_list_rows(rows: &mut [PlayerListRow], by_score: bool) {
    if by_score {
        rows.sort_by(|a, b| a.score.cmp(&b.score).then(a.slot.cmp(&b.slot)));
    } else {
        rows.sort_by(|a, b| a.slot.cmp(&b.slot));
    }
}

/// `listPlayers` message assembly with the 1280-char cap.
pub fn format_player_list(rows: &[PlayerListRow], by_score: bool, now: f64) -> String {
    let mut sorted = rows.to_vec();
    // sort without mutating caller slice order expectation is via helper above;
    // this helper sorts a copy.
    if by_score {
        sorted.sort_by(|a, b| a.score.cmp(&b.score).then(a.slot.cmp(&b.slot)));
    } else {
        sorted.sort_by(|a, b| a.slot.cmp(&b.slot));
    }
    let mut message = String::new();
    for row in &sorted {
        let seconds = (now - row.entered_at).trunc() as i64;
        let line = if by_score {
            players_line(row.score, &row.name)
        } else {
            playerlist_line(seconds, row.ping, row.score, &row.name, row.spectator)
        };
        if message.len() + line.len() > PLAYER_LIST_CAP {
            message.push_str("...\n");
            break;
        }
        message.push_str(&line);
    }
    if by_score {
        message.push_str(&format!("\n{} players\n", sorted.len()));
    }
    message
}

/// Scoreboard row (`scoreboard` in `index.ts`, top 12).
#[derive(Clone, Debug, PartialEq)]
pub struct ScoreboardRow {
    pub slot: i32,
    pub name: String,
    pub score: i32,
    pub ping: i32,
    pub minutes: i64,
    pub spectator: bool,
}

/// `scoreboard` rows: connected non-spectators by score desc, slot asc, top 12.
pub fn scoreboard_rows(rows: &[PlayerListRow], now: f64) -> Vec<ScoreboardRow> {
    let mut candidates: Vec<&PlayerListRow> = rows
        .iter()
        .filter(|r| !r.spectator)
        .collect();
    candidates.sort_by(|a, b| b.score.cmp(&a.score).then(a.slot.cmp(&b.slot)));
    candidates.truncate(12);
    candidates
        .into_iter()
        .map(|r| ScoreboardRow {
            slot: r.slot,
            name: r.name.clone(),
            score: r.score,
            ping: r.ping.min(999),
            minutes: ((now - r.entered_at) / 60.0).trunc() as i64,
            spectator: r.spectator,
        })
        .collect()
}

/// `give` classification (TS `give` first-pass routing).
#[derive(Clone, Debug, PartialEq)]
pub enum GivePlan {
    HealthOnly { amount: Option<i64> },
    Weapons,
    Ammo,
    Armor,
    PowerShield,
    All,
    SingleItem { name: String },
}

/// Classify a `give` request per TS routing (host execution stays a seam).
pub fn classify_give(args: &[String], rerelease: bool) -> GivePlan {
    if args.is_empty() {
        return GivePlan::SingleItem { name: String::new() };
    }
    let requested = args.join(" ").to_lowercase();
    if requested == "all" {
        return GivePlan::All;
    }
    if args[0].to_lowercase() == "health" {
        let amount = if args.len() == 2 {
            args[1].parse::<i64>().unwrap_or(0)
        } else {
            0
        };
        return GivePlan::HealthOnly {
            amount: if args.len() == 2 { Some(amount) } else { None },
        };
    }
    if requested == "weapons" {
        return GivePlan::Weapons;
    }
    if requested == "ammo" {
        return GivePlan::Ammo;
    }
    if requested == "armor" {
        return GivePlan::Armor;
    }
    if !rerelease && requested == "power shield" {
        return GivePlan::PowerShield;
    }
    GivePlan::SingleItem { name: requested }
}

// ---------------------------------------------------------------------------
// Client-command execution (`commands.ts` handlers). State-acting part.
// ---------------------------------------------------------------------------

use crate::q2_player_rules::Q2PlayerState;

/// Handler family for a client command (execution routing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandHandlerKind {
    Chat { team_only: bool },
    ListPlayers,
    Score,
    Help,
    Use,
    Drop,
    Inventory,
    SelectItem,
    SelectedItem { is_use: bool },
    WeaponPrevious,
    WeaponNext,
    WeaponLast,
    Kill,
    PutAway,
    Wave,
    Cheat,
    Give,
    Target,
}

/// Execution routing for a defined client command name.
pub fn command_handler_kind(name: &str) -> Option<CommandHandlerKind> {
    match name {
        "say" => Some(CommandHandlerKind::Chat { team_only: false }),
        "say_team" => Some(CommandHandlerKind::Chat { team_only: true }),
        "players" | "playerlist" => Some(CommandHandlerKind::ListPlayers),
        "score" => Some(CommandHandlerKind::Score),
        "help" => Some(CommandHandlerKind::Help),
        "use" => Some(CommandHandlerKind::Use),
        "drop" => Some(CommandHandlerKind::Drop),
        "inven" => Some(CommandHandlerKind::Inventory),
        "invnext" | "invprev" | "invnextw" | "invprevw" | "invnextp" | "invprevp" => {
            Some(CommandHandlerKind::SelectItem)
        }
        "invuse" => Some(CommandHandlerKind::SelectedItem { is_use: true }),
        "invdrop" => Some(CommandHandlerKind::SelectedItem { is_use: false }),
        "weapprev" => Some(CommandHandlerKind::WeaponPrevious),
        "weapnext" => Some(CommandHandlerKind::WeaponNext),
        "weaplast" => Some(CommandHandlerKind::WeaponLast),
        "kill" => Some(CommandHandlerKind::Kill),
        "putaway" => Some(CommandHandlerKind::PutAway),
        "wave" => Some(CommandHandlerKind::Wave),
        "god" | "notarget" | "noclip" => Some(CommandHandlerKind::Cheat),
        "give" => Some(CommandHandlerKind::Give),
        "target" => Some(CommandHandlerKind::Target),
        _ => None,
    }
}

/// Direction + item filter for `invnext*` / `invprev*` (`selectItem`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemSelectPlan {
    pub direction: i32,
    pub filter: ItemFilter,
}

/// `selectItem` direction/filter mapping. `weapon` = weapon cycle,
/// `power` = powerup cycle, otherwise all items.
pub fn item_select_plan(command: &str) -> Option<ItemSelectPlan> {
    if !command.starts_with("invnext") && !command.starts_with("invprev") {
        return None;
    }
    let direction = if command.starts_with("invnext") { 1 } else { -1 };
    let filter = if command.ends_with('w') {
        ItemFilter::Weapon
    } else if command.ends_with('p') {
        ItemFilter::Power
    } else {
        ItemFilter::All
    };
    Some(ItemSelectPlan { direction, filter })
}

/// Outcome of the `score` handler (inventory publish + scoreboard emit).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScoreOutcome {
    pub publish_inventory: bool,
    pub show_scoreboard: bool,
}

/// `score` handler state transitions (singleplayer only publishes).
pub fn score_command(state: &mut Q2PlayerState, mode: &str) -> ScoreOutcome {
    state.show_inventory = false;
    state.show_help = false;
    if mode == "singleplayer" {
        return ScoreOutcome {
            publish_inventory: true,
            show_scoreboard: false,
        };
    }
    state.show_scores = !state.show_scores;
    ScoreOutcome {
        publish_inventory: true,
        show_scoreboard: state.show_scores,
    }
}

/// Outcome of the `help` handler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HelpOutcome {
    pub show_scoreboard: bool,
    pub emit_help: bool,
}

/// `showHelp` handler state transitions. Deathmatch delegates to `score`;
/// the classic edition keeps the unread-objective gate.
pub fn help_command(
    state: &mut Q2PlayerState,
    mode: &str,
    classic: bool,
    game_help_changed: i32,
) -> HelpOutcome {
    if mode == "deathmatch" {
        let out = score_command(state, mode);
        return HelpOutcome {
            show_scoreboard: out.show_scoreboard,
            emit_help: false,
        };
    }
    state.show_inventory = false;
    state.show_scores = false;
    if classic {
        if state.show_help && state.game_help_changed == game_help_changed {
            state.show_help = false;
        } else {
            state.show_help = true;
            state.help_changed = 0;
        }
    } else {
        state.show_help = !state.show_help;
    }
    HelpOutcome {
        show_scoreboard: false,
        emit_help: state.show_help,
    }
}

/// `inven` handler state transitions.
pub fn inventory_command(state: &mut Q2PlayerState) {
    state.show_scores = false;
    state.show_help = false;
    state.show_inventory = !state.show_inventory;
}

/// `putaway` handler state transitions.
pub fn put_away(state: &mut Q2PlayerState) {
    state.show_scores = false;
    state.show_help = false;
    state.show_inventory = false;
}

/// `kill` handler outcome. The god clear happens before the dead check.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KillOutcome {
    Blocked,
    GodCleared,
    Execute { amount: f64 },
}

/// `kill` gate (rerelease spectator block, 5s respawn delay) + clear.
pub fn kill_command(
    state: &mut Q2PlayerState,
    rerelease: bool,
    now: f64,
    health: f64,
) -> KillOutcome {
    if (rerelease && state.spectator) || (now - state.respawn_time) < 5.0 {
        return KillOutcome::Blocked;
    }
    state.god = false;
    if health <= 0.0 {
        return KillOutcome::GodCleared;
    }
    KillOutcome::Execute { amount: health }
}

/// `kill` damage constants (means 23, flags 32).
pub const KILL_MEANS: i32 = 23;
pub const KILL_FLAGS: i32 = 32;

/// `wave` animation gated on duck and animation priority (host sets frame).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WavePlan {
    pub priority: i32,
    pub first: i32,
    pub last: i32,
}

/// `wave` handler decision: parse the arg (`parseInt`; out-of-range and
/// NaN both fall back to the last gesture), then apply the duck/priority
/// gate. Frame entry is `first - 1` (host writes it).
pub fn wave_command(ducked: bool, animation_priority: i32, arg: Option<&str>) -> Option<WavePlan> {
    if ducked || animation_priority > 1 {
        return None;
    }
    let wave = arg.map_or(Some(0), parse_int_radix10);
    let index = match wave {
        Some(value) if (0..GESTURES.len() as i32).contains(&value) => value as usize,
        _ => GESTURES.len() - 1,
    };
    let (_name, first, last) = GESTURES[index];
    Some(WavePlan {
        priority: 1,
        first: first - 1,
        last,
    })
}

/// `Number.parseInt(s, 10)` port: leading whitespace/sign/digits; None on NaN.
fn parse_int_radix10(value: &str) -> Option<i32> {
    let trimmed = value.trim_start();
    let (sign, digits) = if let Some(rest) = trimmed.strip_prefix('-') {
        (-1i32, rest)
    } else if let Some(rest) = trimmed.strip_prefix('+') {
        (1i32, rest)
    } else {
        (1i32, trimmed)
    };
    let mut end = 0usize;
    for c in digits.chars() {
        if c.is_ascii_digit() {
            end += 1;
        } else {
            break;
        }
    }
    if end == 0 {
        None
    } else {
        Some(sign * digits[..end].parse::<i32>().unwrap_or(0))
    }
}

/// `god`/`notarget`/`noclip` toggle message (`cheat` handler).
pub fn cheat_message(command: &str, now_on: bool) -> Option<&'static str> {
    match (command, now_on) {
        ("god", true) => Some("godmode ON\n"),
        ("god", false) => Some("godmode OFF\n"),
        ("notarget", true) => Some("notarget ON\n"),
        ("notarget", false) => Some("notarget OFF\n"),
        ("noclip", true) => Some("noclip ON\n"),
        ("noclip", false) => Some("noclip OFF\n"),
        _ => None,
    }
}

/// Item facts for the `use` / `drop` gates (host item rows).
#[derive(Clone, Debug, PartialEq)]
pub struct ItemFact {
    pub id: String,
    pub name: String,
    pub usable: bool,
    pub droppable: bool,
    pub stay_coop: bool,
    pub kind: String,
    pub quantity: i64,
}

/// `use` outcome (host performs the weapon request / item use, then the
/// selection re-validation).
#[derive(Clone, Debug, PartialEq)]
pub enum UseOutcome {
    Print(String),
    WeaponAmmoMissing { item: String },
    UseItem,
}

/// `use` gate decisions (`unknown item`, usability, ownership, ammo).
pub fn use_gate(
    item: Option<&ItemFact>,
    requested: &str,
    owned: bool,
    weapon_ammo_missing: bool,
) -> UseOutcome {
    let item = match item {
        None => {
            return UseOutcome::Print(format!("unknown item: {requested}\n"));
        }
        Some(item) => item,
    };
    if !item.usable {
        return UseOutcome::Print("Item is not usable.\n".to_string());
    }
    if !owned {
        return UseOutcome::Print(format!("Out of item: {}\n", item.name));
    }
    if weapon_ammo_missing {
        return UseOutcome::WeaponAmmoMissing {
            item: item.name.clone(),
        };
    }
    UseOutcome::UseItem
}

/// `drop` outcome (host performs the drop + consume).
#[derive(Clone, Debug, PartialEq)]
pub enum DropOutcome {
    Print(String),
    Execute { quantity: i64 },
}

/// `drop` gate decisions (host performs the drop + consume).
#[allow(clippy::too_many_arguments)]
pub fn drop_gate(
    item: Option<&ItemFact>,
    requested: &str,
    owned_count: i64,
    mode: &str,
    can_drop_coop_stay: bool,
    is_current_weapon: bool,
    holding_grenades: bool,
) -> DropOutcome {
    let item = match item {
        None => {
            return DropOutcome::Print(format!("unknown item: {requested}\n"));
        }
        Some(item) => item,
    };
    if !item.droppable || (mode == "coop" && item.stay_coop && !can_drop_coop_stay) {
        return DropOutcome::Print("Item is not dropable.\n".to_string());
    }
    if owned_count == 0 {
        return DropOutcome::Print(format!("Out of item: {}\n", item.name));
    }
    if is_current_weapon {
        return DropOutcome::Print("Can't drop current weapon\n".to_string());
    }
    let quantity = if item.kind == "ammo" {
        item.quantity.min(owned_count)
    } else {
        1
    };
    if holding_grenades && owned_count - quantity <= 0 {
        return DropOutcome::Print("Can't drop current weapon\n".to_string());
    }
    DropOutcome::Execute { quantity }
}

/// `invuse` / `invdrop` pre-check (`selectedItem` handler).
#[derive(Clone, Debug, PartialEq)]
pub enum SelectedItemOutcome {
    SelectThenAct,
    Act,
}

/// `invuse` / `invdrop` decision: re-select when nothing is selected or the
/// selection is not owned; act when the selection is owned.
pub fn selected_item_check(selected_owned: bool) -> SelectedItemOutcome {
    if !selected_owned {
        SelectedItemOutcome::SelectThenAct
    } else {
        SelectedItemOutcome::Act
    }
}

/// `invuse` / `invdrop` message when no item can be selected.
pub fn selected_item_empty_message(is_use: bool) -> &'static str {
    if is_use {
        "No item to use.\n"
    } else {
        "No item to drop.\n"
    }
}

/// Single-item `give` catalog lookup (name, then first word, then rerelease
/// classname/id). Returns the catalog index.
pub fn give_single_lookup(
    catalog: &[(&str, &str, &str)],
    requested: &str,
    first: &str,
    rerelease: bool,
) -> Option<usize> {
    if let Some(index) = catalog
        .iter()
        .position(|(name, _, _)| name.to_ascii_lowercase() == requested)
    {
        return Some(index);
    }
    if let Some(index) = catalog
        .iter()
        .position(|(name, _, _)| name.to_ascii_lowercase() == first)
    {
        return Some(index);
    }
    if rerelease {
        if let Some(index) = catalog
            .iter()
            .position(|(_, classname, id)| {
                classname.to_ascii_lowercase() == first || id.to_ascii_lowercase() == first
            })
        {
            return Some(index);
        }
    }
    None
}

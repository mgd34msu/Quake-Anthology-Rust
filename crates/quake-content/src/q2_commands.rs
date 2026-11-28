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
    SayFallback {
        words: String,
    },
    Handled {
        name: &'static str,
        intermission: bool,
    },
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
        rows.sort_by_key(|a| a.slot);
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
        sorted.sort_by_key(|a| a.slot);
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
    let mut candidates: Vec<&PlayerListRow> = rows.iter().filter(|r| !r.spectator).collect();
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
        return GivePlan::SingleItem {
            name: String::new(),
        };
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
    let direction = if command.starts_with("invnext") {
        1
    } else {
        -1
    };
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
        if let Some(index) = catalog.iter().position(|(_, classname, id)| {
            classname.to_ascii_lowercase() == first || id.to_ascii_lowercase() == first
        }) {
            return Some(index);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Executing command bodies (`runQ2ClientCommand` + the 28 handlers in
// `commands.ts`). Inventory/combat/health/armor writes execute through
// the `Q2CommandLiveHost` seams; `give` also records its writes as a
// `GiveWrite` plan. `Q2PlayerState` has no `chaseTarget`/`floodTimes`
// fields in Rust, so the context carries them.
// ---------------------------------------------------------------------------

use crate::q2_player_rules::Q2PlayerRules;

/// Per-command documentation (`q2ClientCommands[].documentation`):
/// name, summary, usage.
pub const CLIENT_COMMAND_DOCS: [(&str, &str, &str); 28] = [
    ("say", "Send a chat message.", "say <message>"),
    (
        "say_team",
        "Send chat to your team when model or skin teams are enabled.",
        "say_team <message>",
    ),
    (
        "players",
        "List connected players sorted by score.",
        "players",
    ),
    (
        "playerlist",
        "List connected players with time, ping, score, and spectator status.",
        "playerlist",
    ),
    ("score", "Toggle the scoreboard.", "score"),
    (
        "help",
        "Toggle mission help, or show the deathmatch scoreboard.",
        "help",
    ),
    (
        "use",
        "Use an inventory item or select a weapon by name.",
        "use <item name>",
    ),
    (
        "drop",
        "Drop an inventory item by name.",
        "drop <item name>",
    ),
    ("inven", "Toggle the inventory display.", "inven"),
    (
        "invnext",
        "Select the next usable item, or cycle chase targets.",
        "invnext",
    ),
    (
        "invprev",
        "Select the previous usable item, or cycle chase targets.",
        "invprev",
    ),
    (
        "invnextw",
        "Select the next weapon, or cycle chase targets.",
        "invnextw",
    ),
    (
        "invprevw",
        "Select the previous weapon, or cycle chase targets.",
        "invprevw",
    ),
    (
        "invnextp",
        "Select the next powerup, or cycle chase targets.",
        "invnextp",
    ),
    (
        "invprevp",
        "Select the previous powerup, or cycle chase targets.",
        "invprevp",
    ),
    ("invuse", "Use the selected inventory item.", "invuse"),
    ("invdrop", "Drop the selected inventory item.", "invdrop"),
    (
        "weapprev",
        "Select the previous available weapon.",
        "weapprev",
    ),
    ("weapnext", "Select the next available weapon.", "weapnext"),
    ("weaplast", "Select the last weapon used.", "weaplast"),
    (
        "kill",
        "Kill yourself after the five-second respawn delay.",
        "kill",
    ),
    (
        "putaway",
        "Close score, help, and inventory displays.",
        "putaway",
    ),
    (
        "wave",
        "Play a gesture: 0 flipoff, 1 salute, 2 taunt, 3 wave, 4 point.",
        "wave [0-4]",
    ),
    (
        "god",
        "Toggle invulnerability; deathmatch requires cheats.",
        "god",
    ),
    (
        "notarget",
        "Toggle monster targeting immunity; deathmatch requires cheats.",
        "notarget",
    ),
    (
        "noclip",
        "Toggle movement through walls; deathmatch requires cheats.",
        "noclip",
    ),
    (
        "give",
        "Give items, health, weapons, ammo, or armor; deathmatch requires cheats.",
        "give <all|health [amount]|weapons|ammo|armor|item name [amount]>",
    ),
    (
        "target",
        "Activate entities with the supplied target name; deathmatch requires cheats.",
        "target <targetname>",
    ),
];

/// Catalog row the command bodies read (`Q2ItemModule` list/lookup rows).
#[derive(Clone, Debug, PartialEq)]
pub struct CommandItem {
    pub id: String,
    pub classname: String,
    pub name: String,
    pub kind: String,
    pub weapon: bool,
    pub usable: bool,
    pub droppable: bool,
    pub stay_coop: bool,
    pub quantity: i64,
    pub capacity: i64,
    /// `pickup` | `inventory-only` | `individual-only` | `forbidden`.
    pub console_give: String,
}

/// Weapon definition row (`weapons.registeredDefinitions()`).
#[derive(Clone, Debug, PartialEq)]
pub struct CommandWeaponDef {
    pub name: String,
    pub item: String,
    pub ammo: Option<String>,
}

/// `weapons.requestWeapon` result (TS string union; only these matter).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponRequestResult {
    Selected,
    NoAmmo,
    NotEnoughAmmo,
    Other,
}

/// Connected player row for `say` routing and `listPlayers`.
#[derive(Clone, Debug, PartialEq)]
pub struct CommandPlayer {
    pub actor: u32,
    pub slot: i32,
    pub name: String,
    pub skin: String,
    pub score: i32,
    pub ping: i32,
    pub entered_at: f64,
    pub spectator: bool,
    pub connected: bool,
}

/// One executed `give` write, recorded in execution order.
#[derive(Clone, Debug, PartialEq)]
pub enum GiveWrite {
    SetHealth {
        value: f64,
    },
    ConfigureInventory {
        item: String,
        count: i64,
        capacity: i64,
    },
    SetRegularArmor {
        item: String,
        points: i64,
        normal: f64,
        energy: f64,
    },
    Pickup {
        classname: String,
    },
    GiveAmmoCount {
        item: String,
        amount: Option<i64>,
    },
    SetPowerCubes {
        value: i32,
    },
    GrantArsenal {
        category: String,
    },
    GiveSelectedItem {
        args: Vec<String>,
    },
    Print {
        text: String,
    },
}

/// Host seams for the executing bodies (`Q2PlayerContext` services:
/// hooks emit/command, host inventory/combat/callbacks, items, weapons,
/// players chase/scoreboard/canDropCoopStayItems, game targets/create).
/// Defaults are inert so partial hosts still compile.
#[allow(unused_variables)]
pub trait Q2CommandLiveHost {
    /// `hooks.command` override; true swallows the command.
    fn hook_command(&mut self, actor: u32, command: &str, args: &[String]) -> bool {
        false
    }
    /// `print` helper: high-level print to the commanding actor.
    fn print_high(&mut self, actor: u32, text: &str) {}
    /// Chat-level print to one recipient actor.
    fn print_chat(&mut self, actor: u32, text: &str) {}
    /// `publishInventory` emit (host reads entries/labels itself).
    fn publish_inventory(&mut self, actor: u32, visible: bool, selected: Option<&str>) {}
    /// `help` event emit.
    fn emit_help(&mut self, actor: u32, visible: bool) {}
    /// `players.scoreboard(entity, game)`.
    fn scoreboard(&mut self, actor: u32) {}
    /// `players.chase(entity, game, direction)`; returns the new target.
    fn chase(&mut self, actor: u32, direction: i32) -> Option<u32> {
        None
    }
    /// `players.canDropCoopStayItems(game)`.
    fn can_drop_coop_stay(&self) -> bool {
        false
    }
    fn inventory_count(&self, actor: u32, item: &str) -> i64 {
        0
    }
    /// `(count, capacity)` of one inventory entry, if present.
    fn inventory_entry(&self, actor: u32, item: &str) -> Option<(i64, i64)> {
        None
    }
    /// `inventory.configure` with the source-counter/int32 policy.
    fn configure_inventory(&mut self, actor: u32, item: &str, count: i64, capacity: i64) {}
    fn consume_inventory(&mut self, actor: u32, item: &str, quantity: i64) {}
    fn item_lookup(&self, value: &str) -> Option<CommandItem> {
        None
    }
    fn item_list(&self) -> Vec<CommandItem> {
        Vec::new()
    }
    /// `items.use(actor, item, game)`.
    fn use_item(&mut self, actor: u32, item: &str) {}
    /// `items.drop` + `dropped.count = quantity`; true when dropped.
    fn drop_item(&mut self, actor: u32, item: &str, quantity: i64) -> bool {
        false
    }
    fn sync_power_armor(&mut self, actor: u32) {}
    fn give_ammo_count(&mut self, actor: u32, item: &str, amount: Option<i64>) {}
    fn maps_supply(&self, item: &str) -> bool {
        false
    }
    /// `give` `pickup(classname)`: create/spawn/cancel/touch/remove.
    fn pickup_classname(&mut self, actor: u32, classname: &str) {}
    fn weapon_definitions(&self) -> Vec<CommandWeaponDef> {
        Vec::new()
    }
    fn current_weapon(&self, actor: u32) -> Option<String> {
        None
    }
    fn last_weapon(&self, actor: u32) -> Option<String> {
        None
    }
    fn request_weapon(
        &mut self,
        actor: u32,
        name: &str,
        select_empty: bool,
    ) -> WeaponRequestResult {
        WeaponRequestResult::Other
    }
    fn can_drop_weapon(&self, actor: u32, name: &str) -> bool {
        true
    }
    /// `hooks.selectEmpty` (`g_select_empty`).
    fn select_empty(&self) -> bool {
        false
    }
    fn set_health(&mut self, actor: u32, value: f64) {}
    fn read_health(&self, actor: u32) -> f64 {
        0.0
    }
    fn set_regular_armor(&mut self, actor: u32, item: &str, points: i64, normal: f64, energy: f64) {
    }
    /// `combat.setTraits(actor, { invulnerable })`.
    fn set_invulnerable(&mut self, actor: u32, invulnerable: bool) {}
    /// `combat.apply` self-damage (`kill`): direct delivery, no knockback.
    fn apply_self_damage(
        &mut self,
        actor: u32,
        amount: f64,
        means: i32,
        flags: i32,
        point: [f64; 3],
    ) {
    }
    /// Combat readback: powered armor kind is not `none`.
    fn armor_powered(&self, actor: u32) -> bool {
        false
    }
    /// `hooks.setMovement(actor, { kind: "noclip", enabled })`.
    fn set_noclip(&mut self, actor: u32, enabled: bool) {}
    fn grant_selected_arsenal(&mut self, actor: u32, category: &str) -> bool {
        false
    }
    fn give_selected_item(&mut self, actor: u32, args: &[String]) -> bool {
        false
    }
    /// `game.targets(name)` actor ids.
    fn targets(&self, name: &str) -> Vec<u32> {
        Vec::new()
    }
    /// `host.callbacks.use(target, activator, caller)`.
    fn use_callback(&mut self, target: u32, activator: u32, caller: u32) {}
    /// `Q2RereleasePlayers.extension !== null` (help routing presence).
    fn has_rerelease_help_extension(&self) -> bool {
        false
    }
    /// `Q2RereleasePlayerExtension.help(entity, game)`.
    fn rerelease_help_extension(&mut self, actor: u32) {}
}

/// Executing context (`Q2PlayerContext` + entity fields the bodies write).
pub struct Q2CommandContext<'a> {
    pub state: &'a mut Q2PlayerState,
    pub chat: &'a mut ChatState,
    pub rules: &'a Q2PlayerRules,
    pub actor: u32,
    pub entity_flags: i32,
    pub entity_frame: i32,
    pub max_health: f64,
    pub power_cubes: i32,
    pub ducked: bool,
    pub mode: String,
    /// `classic` | `rerelease`.
    pub edition: String,
    pub deathmatch_flags: i32,
    pub max_clients: i32,
    pub game_help_changed: i32,
    pub now: f64,
    pub body_origin: [f64; 3],
    pub chase_target: Option<u32>,
}

impl Q2CommandContext<'_> {
    fn rerelease(&self) -> bool {
        self.edition == "rerelease"
    }
}

fn parse_int_or_zero(value: &str) -> i64 {
    parse_int_radix10(value).unwrap_or(0) as i64
}

fn live_print<H: Q2CommandLiveHost>(host: &mut H, ctx: &Q2CommandContext, text: &str) {
    host.print_high(ctx.actor, text);
}

fn live_publish<H: Q2CommandLiveHost>(host: &mut H, ctx: &Q2CommandContext) {
    host.publish_inventory(
        ctx.actor,
        ctx.state.show_inventory,
        ctx.state.selected_item.as_deref(),
    );
}

/// `select`: rank-sorted catalog cycle; clears selection when nothing fits.
fn live_select<H: Q2CommandLiveHost>(
    host: &H,
    ctx: &mut Q2CommandContext,
    direction: i32,
    filter: ItemFilter,
) {
    let mut list = host.item_list();
    list.sort_by_key(|item| item_rank(&item.classname));
    let len = list.len() as i64;
    if len == 0 {
        ctx.state.selected_item = None;
        return;
    }
    let first: i64 = ctx
        .state
        .selected_item
        .as_ref()
        .and_then(|sel| list.iter().position(|item| &item.id == sel))
        .map(|i| i as i64)
        .unwrap_or(-1);
    for step in 1..=len {
        let item = &list[(first + direction as i64 * step + 2 * len).rem_euclid(len) as usize];
        let filter_ok = match filter {
            ItemFilter::All => true,
            ItemFilter::Weapon => item.weapon,
            ItemFilter::Power => item.kind == "power",
        };
        if item.usable && host.inventory_count(ctx.actor, &item.id) > 0 && filter_ok {
            ctx.state.selected_item = Some(item.id.clone());
            return;
        }
    }
    ctx.state.selected_item = None;
}

/// `validateSelection`.
fn live_validate_selection<H: Q2CommandLiveHost>(host: &H, ctx: &mut Q2CommandContext) {
    if let Some(selected) = ctx.state.selected_item.clone() {
        if host.inventory_count(ctx.actor, &selected) == 0 {
            live_select(host, ctx, 1, ItemFilter::All);
        }
    }
}

/// `use(value)` body.
fn live_use<H: Q2CommandLiveHost>(host: &mut H, ctx: &mut Q2CommandContext, value: &str) {
    let item = match host.item_lookup(value) {
        None => return live_print(host, ctx, &format!("unknown item: {value}\n")),
        Some(item) => item,
    };
    if !item.usable {
        return live_print(host, ctx, "Item is not usable.\n");
    }
    if host.inventory_count(ctx.actor, &item.id) == 0 {
        return live_print(host, ctx, &format!("Out of item: {}\n", item.name));
    }
    let weapon = host
        .weapon_definitions()
        .into_iter()
        .find(|w| w.item == item.id);
    match weapon {
        Some(weapon) => {
            let select_empty = host.select_empty();
            let result = host.request_weapon(ctx.actor, &weapon.name, select_empty);
            if result == WeaponRequestResult::NoAmmo || result == WeaponRequestResult::NotEnoughAmmo
            {
                let ammo = weapon
                    .ammo
                    .as_ref()
                    .and_then(|a| host.item_lookup(a))
                    .map(|i| i.name);
                let prefix = if result == WeaponRequestResult::NoAmmo {
                    "No"
                } else {
                    "Not enough"
                };
                return live_print(
                    host,
                    ctx,
                    &format!(
                        "{prefix} {} for {}.\n",
                        ammo.as_deref().unwrap_or("ammo"),
                        item.name
                    ),
                );
            }
        }
        None => host.use_item(ctx.actor, &item.id),
    }
    live_validate_selection(host, ctx);
}

/// `drop(value)` body.
fn live_drop<H: Q2CommandLiveHost>(host: &mut H, ctx: &mut Q2CommandContext, value: &str) {
    let item = match host.item_lookup(value) {
        None => return live_print(host, ctx, &format!("unknown item: {value}\n")),
        Some(item) => item,
    };
    if !item.droppable || (ctx.mode == "coop" && item.stay_coop && !host.can_drop_coop_stay()) {
        return live_print(host, ctx, "Item is not dropable.\n");
    }
    let count = host.inventory_count(ctx.actor, &item.id);
    if count == 0 {
        return live_print(host, ctx, &format!("Out of item: {}\n", item.name));
    }
    if let Some(weapon) = host
        .weapon_definitions()
        .into_iter()
        .find(|w| w.item == item.id)
    {
        if !host.can_drop_weapon(ctx.actor, &weapon.name) {
            return live_print(host, ctx, "Can't drop current weapon\n");
        }
    }
    let grenade = host.current_weapon(ctx.actor).as_deref() == Some("grenades")
        && item.id == "q2:ammo_grenades";
    let quantity = if item.kind == "ammo" {
        item.quantity.min(count)
    } else {
        1
    };
    if grenade && count - quantity <= 0 {
        return live_print(host, ctx, "Can't drop current weapon\n");
    }
    if host.drop_item(ctx.actor, &item.id, quantity) {
        host.consume_inventory(ctx.actor, &item.id, quantity);
    }
    if item.kind == "power-armor" {
        host.sync_power_armor(ctx.actor);
    }
    live_validate_selection(host, ctx);
}

/// `weaponCycle(direction)` body.
fn live_weapon_cycle<H: Q2CommandLiveHost>(host: &mut H, ctx: &Q2CommandContext, direction: i32) {
    let current = host.current_weapon(ctx.actor);
    let definitions = host.weapon_definitions();
    let len = definitions.len() as i64;
    if len == 0 {
        return;
    }
    let index: i64 = current
        .as_ref()
        .and_then(|c| definitions.iter().position(|w| &w.name == c))
        .map(|i| i as i64)
        .unwrap_or(-1);
    for step in 1..=len {
        let weapon =
            &definitions[(index + direction as i64 * step + 2 * len).rem_euclid(len) as usize];
        if host.request_weapon(ctx.actor, &weapon.name, false) == WeaponRequestResult::Selected {
            break;
        }
    }
}

/// `q2ChatAllowed` executing form: prints the lock/flood reason.
pub fn live_chat_allowed<H: Q2CommandLiveHost>(host: &mut H, ctx: &mut Q2CommandContext) -> bool {
    let (messages, seconds, wait) = (
        ctx.rules.flood_messages,
        ctx.rules.flood_seconds,
        ctx.rules.flood_wait_seconds,
    );
    // Sync the kernel ChatState lock with the player-state mirror.
    ctx.chat.flood_lock_until = ctx.state.flood_lock_until;
    let outcome = q2_chat_allowed(ctx.chat, messages, seconds, wait, ctx.now);
    ctx.state.flood_lock_until = ctx.chat.flood_lock_until;
    match outcome {
        ChatOutcome::Allowed => true,
        ChatOutcome::Locked { message, .. } | ChatOutcome::Flooded { message } => {
            live_print(host, ctx, &message);
            false
        }
    }
}

/// `say(args, teamOnly)` body. Errors when the chat actor left mid-command.
fn live_say<H: Q2CommandLiveHost>(
    host: &mut H,
    ctx: &mut Q2CommandContext,
    players: &[CommandPlayer],
    args: &[String],
    team_only: bool,
) -> Result<(), String> {
    if args.is_empty() || !live_chat_allowed(host, ctx) {
        return Ok(());
    }
    let is_team = team_only && team_chat(ctx.deathmatch_flags);
    let words = say_words(args);
    let message = say_message(&ctx.state.name.clone(), &words, is_team);
    let own_team = team_from_skin(ctx.deathmatch_flags, &ctx.state.skin.clone());
    for other in players {
        if !other.connected {
            continue;
        }
        if is_team && team_from_skin(ctx.deathmatch_flags, &other.skin) != own_team {
            continue;
        }
        host.print_chat(other.actor, &message);
    }
    if !players.iter().any(|p| p.actor == ctx.actor) {
        return Err("Chat actor disconnected during synchronous command".to_string());
    }
    Ok(())
}

/// `q2CheatsAllowed` message.
pub const CHEATS_MESSAGE: &str =
    "You must run the server with '+set cheats 1' to enable this command.\n";

/// `q2CheatsAllowed`: rerelease gates on `maxClients > 1`, classic on
/// deathmatch mode; either requires the cheats rule.
pub fn live_cheats_allowed<H: Q2CommandLiveHost>(host: &mut H, ctx: &Q2CommandContext) -> bool {
    let gated = if ctx.rerelease() {
        ctx.max_clients > 1
    } else {
        ctx.mode == "deathmatch"
    };
    if gated && !ctx.rules.cheats {
        live_print(host, ctx, CHEATS_MESSAGE);
        return false;
    }
    true
}

/// `checkPowerArmorAfterGive` body.
fn live_check_power_armor<H: Q2CommandLiveHost>(host: &mut H, ctx: &Q2CommandContext) {
    let fields: Vec<&str> = ctx.state.userinfo.split('\\').collect();
    let mut automatic: i64 = -1;
    let mut index = 1usize;
    while index < fields.len() {
        if fields[index] == "autoshield" {
            automatic = fields
                .get(index + 1)
                .map(|v| parse_int_or_zero(v))
                .unwrap_or(0);
        }
        index += 2;
    }
    let cells = host.inventory_count(ctx.actor, "q2:ammo_cells");
    let enough = cells != 0
        && (automatic < 0 || ((ctx.entity_flags & 0x4000_0000) != 0 && cells > automatic));
    let active = host.armor_powered(ctx.actor);
    let shield = if host.inventory_count(ctx.actor, "q2:item_power_shield") != 0 {
        "q2:item_power_shield"
    } else {
        "q2:item_power_screen"
    };
    if (active && !enough) || (!active && automatic != -1 && enough) {
        host.use_item(ctx.actor, shield);
    }
}

/// Regular armor written by `give armor` / `give all`.
pub const GIVE_ARMOR_ITEM: &str = "q2:item_armor_body";
pub const GIVE_ARMOR_POINTS: i64 = 200;
pub const GIVE_ARMOR_NORMAL: f64 = 0.8;
pub const GIVE_ARMOR_ENERGY: f64 = 0.6;

/// `give(args)` body: executes every write through the host and returns
/// the writes in execution order (the executing plan).
pub fn live_give<H: Q2CommandLiveHost>(
    host: &mut H,
    ctx: &mut Q2CommandContext,
    args: &[String],
) -> Vec<GiveWrite> {
    let mut plan: Vec<GiveWrite> = Vec::new();
    let requested = args.join(" ").to_lowercase();
    let all = requested == "all";
    let rerelease = ctx.rerelease();
    let catalog = host.item_list();
    let actor = ctx.actor;
    // `write(item, count)`: entry capacity wins over the catalog capacity.
    let write = |host: &mut H, plan: &mut Vec<GiveWrite>, item: &CommandItem, count: i64| {
        let capacity = host
            .inventory_entry(actor, &item.id)
            .map(|(_, cap)| cap)
            .unwrap_or(item.capacity);
        host.configure_inventory(actor, &item.id, count, capacity);
        plan.push(GiveWrite::ConfigureInventory {
            item: item.id.clone(),
            count,
            capacity,
        });
    };
    if all || args.first().map(|a| a.to_lowercase()) == Some("health".to_string()) {
        let value = if args.len() == 2 {
            parse_int_or_zero(&args[1]) as f64
        } else {
            ctx.max_health
        };
        host.set_health(actor, value);
        plan.push(GiveWrite::SetHealth { value });
        if !all {
            return plan;
        }
    }
    if all || requested == "weapons" {
        if host.grant_selected_arsenal(actor, "weapons") {
            plan.push(GiveWrite::GrantArsenal {
                category: "weapons".to_string(),
            });
        } else {
            for item in &catalog {
                if item.weapon && item.console_give != "inventory-only" {
                    let count = host.inventory_count(actor, &item.id) + 1;
                    write(host, &mut plan, item, count);
                }
            }
        }
        if !all {
            return plan;
        }
    }
    if all || requested == "ammo" {
        if host.grant_selected_arsenal(actor, "ammo") {
            plan.push(GiveWrite::GrantArsenal {
                category: "ammo".to_string(),
            });
        } else {
            if all && rerelease {
                host.pickup_classname(actor, "item_pack");
                plan.push(GiveWrite::Pickup {
                    classname: "item_pack".to_string(),
                });
            }
            for item in &catalog {
                if item.kind == "ammo" {
                    let entry = host.inventory_entry(actor, &item.id);
                    let count = (entry.map(|(c, _)| c).unwrap_or(0) + 1000)
                        .min(entry.map(|(_, cap)| cap).unwrap_or(item.capacity));
                    write(host, &mut plan, item, count);
                }
            }
        }
        if !all {
            return plan;
        }
    }
    if all || requested == "armor" {
        host.set_regular_armor(
            actor,
            GIVE_ARMOR_ITEM,
            GIVE_ARMOR_POINTS,
            GIVE_ARMOR_NORMAL,
            GIVE_ARMOR_ENERGY,
        );
        plan.push(GiveWrite::SetRegularArmor {
            item: GIVE_ARMOR_ITEM.to_string(),
            points: GIVE_ARMOR_POINTS,
            normal: GIVE_ARMOR_NORMAL,
            energy: GIVE_ARMOR_ENERGY,
        });
        if !all {
            return plan;
        }
    }
    if all || (!rerelease && requested == "power shield") {
        host.pickup_classname(actor, "item_power_shield");
        plan.push(GiveWrite::Pickup {
            classname: "item_power_shield".to_string(),
        });
        if !all {
            return plan;
        }
    }
    if all {
        for item in &catalog {
            if item.weapon
                || item.kind == "ammo"
                || item.kind == "armor"
                || item.kind == "shard"
                || item.console_give == "inventory-only"
            {
                continue;
            }
            if rerelease
                && (item.console_give == "forbidden"
                    || item.console_give == "individual-only"
                    || item.kind == "health"
                    || (item.kind == "maximum-health" && item.classname != "item_adrenaline"))
            {
                continue;
            }
            write(
                host,
                &mut plan,
                item,
                if rerelease && item.kind == "key" {
                    8
                } else {
                    1
                },
            );
        }
        if rerelease {
            ctx.power_cubes = 0xff;
            plan.push(GiveWrite::SetPowerCubes { value: 0xff });
            live_check_power_armor(host, ctx);
        }
        return plan;
    }
    let first = args.first().map(|a| a.to_lowercase()).unwrap_or_default();
    let triples: Vec<(&str, &str, &str)> = catalog
        .iter()
        .map(|i| (i.name.as_str(), i.classname.as_str(), i.id.as_str()))
        .collect();
    let item =
        give_single_lookup(&triples, &requested, &first, rerelease).map(|i| catalog[i].clone());
    let item = match item {
        None => {
            if host.give_selected_item(actor, args) {
                plan.push(GiveWrite::GiveSelectedItem {
                    args: args.to_vec(),
                });
            } else {
                live_print(host, ctx, "unknown item\n");
                plan.push(GiveWrite::Print {
                    text: "unknown item\n".to_string(),
                });
            }
            return plan;
        }
        Some(item) => item,
    };
    if rerelease && item.console_give == "forbidden" {
        live_print(host, ctx, "Item is not giveable.\n");
        plan.push(GiveWrite::Print {
            text: "Item is not giveable.\n".to_string(),
        });
        return plan;
    }
    if (item.weapon || item.kind == "ammo") && !host.maps_supply(&item.id) {
        let mut hook_args = vec![item.id.clone()];
        if item.kind == "ammo" && args.len() == 2 {
            hook_args.push(args[1].clone());
        }
        if host.give_selected_item(actor, &hook_args) {
            plan.push(GiveWrite::GiveSelectedItem { args: hook_args });
            return plan;
        }
    }
    if item.console_give == "inventory-only" {
        if rerelease {
            write(host, &mut plan, &item, 1);
        } else {
            live_print(host, ctx, "non-pickup item\n");
            plan.push(GiveWrite::Print {
                text: "non-pickup item\n".to_string(),
            });
        }
    } else if item.kind == "ammo" {
        let amount = if args.len() == 2 {
            Some(parse_int_or_zero(&args[1]))
        } else {
            None
        };
        host.give_ammo_count(actor, &item.id, amount);
        plan.push(GiveWrite::GiveAmmoCount {
            item: item.id.clone(),
            amount,
        });
    } else {
        host.pickup_classname(actor, &item.classname);
        plan.push(GiveWrite::Pickup {
            classname: item.classname.clone(),
        });
    }
    plan
}

/// `cheat` handler body (`god`/`notarget`/`noclip`/`target`/`give`).
fn live_cheat<H: Q2CommandLiveHost>(
    host: &mut H,
    ctx: &mut Q2CommandContext,
    args: &[String],
    command: &str,
) {
    if !live_cheats_allowed(host, ctx) {
        return;
    }
    match command {
        "god" => {
            ctx.state.god = !ctx.state.god;
            ctx.entity_flags ^= FL_CHEAT_GOD;
            let god = ctx.state.god;
            host.set_invulnerable(ctx.actor, god);
            if let Some(text) = cheat_message("god", god) {
                live_print(host, ctx, text);
            }
        }
        "notarget" => {
            ctx.state.notarget = !ctx.state.notarget;
            ctx.entity_flags ^= FL_CHEAT_NOTARGET;
            if let Some(text) = cheat_message("notarget", ctx.state.notarget) {
                live_print(host, ctx, text);
            }
        }
        "noclip" => {
            ctx.state.noclip = !ctx.state.noclip;
            let noclip = ctx.state.noclip;
            host.set_noclip(ctx.actor, noclip);
            if let Some(text) = cheat_message("noclip", noclip) {
                live_print(host, ctx, text);
            }
        }
        "target" => {
            let actor = ctx.actor;
            for target in host.targets(&args.join(" ")) {
                host.use_callback(target, actor, actor);
            }
        }
        _ => {
            live_give(host, ctx, args);
        }
    }
}

/// `score` handler body.
fn live_score<H: Q2CommandLiveHost>(host: &mut H, ctx: &mut Q2CommandContext) {
    let mode = ctx.mode.clone();
    let outcome = score_command(ctx.state, &mode);
    if outcome.publish_inventory {
        live_publish(host, ctx);
    }
    if outcome.show_scoreboard {
        host.scoreboard(ctx.actor);
    }
}

/// `showHelp` handler body (publish precedes the help toggle).
fn live_help<H: Q2CommandLiveHost>(host: &mut H, ctx: &mut Q2CommandContext) {
    if ctx.mode == "deathmatch" {
        live_score(host, ctx);
        return;
    }
    ctx.state.show_inventory = false;
    ctx.state.show_scores = false;
    live_publish(host, ctx);
    if ctx.edition == "classic" {
        if ctx.state.show_help && ctx.state.game_help_changed == ctx.game_help_changed {
            ctx.state.show_help = false;
        } else {
            ctx.state.show_help = true;
            ctx.state.help_changed = 0;
        }
    } else {
        ctx.state.show_help = !ctx.state.show_help;
    }
    host.emit_help(ctx.actor, ctx.state.show_help);
}

/// `listPlayers` handler body.
fn live_list_players<H: Q2CommandLiveHost>(
    host: &mut H,
    ctx: &Q2CommandContext,
    players: &[CommandPlayer],
    command: &str,
) {
    let rows: Vec<PlayerListRow> = players
        .iter()
        .filter(|p| p.connected)
        .map(|p| PlayerListRow {
            slot: p.slot,
            score: p.score,
            name: p.name.clone(),
            entered_at: p.entered_at,
            ping: p.ping,
            spectator: p.spectator,
        })
        .collect();
    let message = format_player_list(&rows, command == "players", ctx.now);
    live_print(host, ctx, &message);
}

/// `selectItem` handler body (chase cycling while chasing).
fn live_select_item<H: Q2CommandLiveHost>(host: &mut H, ctx: &mut Q2CommandContext, command: &str) {
    let direction = if command.starts_with("invnext") {
        1
    } else {
        -1
    };
    if ctx.chase_target.is_some() {
        ctx.chase_target = host.chase(ctx.actor, direction);
        return;
    }
    let filter = item_select_plan(command)
        .map(|p| p.filter)
        .unwrap_or(ItemFilter::All);
    live_select(host, ctx, direction, filter);
    if ctx.state.show_inventory {
        live_publish(host, ctx);
    }
}

/// `selectedItem` handler body (`invuse`/`invdrop`).
fn live_selected_item<H: Q2CommandLiveHost>(
    host: &mut H,
    ctx: &mut Q2CommandContext,
    command: &str,
) {
    let unowned = match &ctx.state.selected_item {
        None => true,
        Some(selected) => host.inventory_count(ctx.actor, selected) == 0,
    };
    if unowned {
        live_select(host, ctx, 1, ItemFilter::All);
    }
    match ctx.state.selected_item.clone() {
        None => live_print(host, ctx, selected_item_empty_message(command == "invuse")),
        Some(selected) if command == "invuse" => live_use(host, ctx, &selected),
        Some(selected) => live_drop(host, ctx, &selected),
    }
}

/// `killPlayer` handler body.
fn live_kill<H: Q2CommandLiveHost>(host: &mut H, ctx: &mut Q2CommandContext) {
    if (ctx.rerelease() && ctx.state.spectator) || (ctx.now - ctx.state.respawn_time) < 5.0 {
        return;
    }
    ctx.state.god = false;
    ctx.entity_flags &= !FL_CHEAT_GOD;
    host.set_invulnerable(ctx.actor, false);
    let health = host.read_health(ctx.actor);
    if health <= 0.0 {
        return;
    }
    host.apply_self_damage(ctx.actor, health, KILL_MEANS, KILL_FLAGS, ctx.body_origin);
}

/// `gesture` (`wave`) handler body.
fn live_wave<H: Q2CommandLiveHost>(host: &mut H, ctx: &mut Q2CommandContext, args: &[String]) {
    if ctx.ducked || ctx.state.animation_priority > 1 {
        return;
    }
    let wave = args
        .first()
        .map(|a| parse_int_radix10(a))
        .unwrap_or(Some(0));
    let index = match wave {
        Some(value) if (0..GESTURES.len() as i32).contains(&value) => value as usize,
        _ => GESTURES.len() - 1,
    };
    let (name, first, last) = GESTURES[index];
    ctx.state.animation_priority = 1;
    ctx.entity_frame = first - 1;
    ctx.state.animation_end = last;
    live_print(host, ctx, &format!("{name}\n"));
}

/// Executing `runQ2ClientCommand`: hook override, intermission gate,
/// unknown-command say fallback, then the matched handler body.
/// Always `Ok(true)` like TS; `Err` is the say-disconnect throw.
pub fn run_q2_client_command_live<H: Q2CommandLiveHost>(
    host: &mut H,
    ctx: &mut Q2CommandContext,
    players: &[CommandPlayer],
    intermission_playing: bool,
    source_command: &str,
    args: &[String],
) -> Result<bool, String> {
    let command = source_command.to_lowercase();
    if host.hook_command(ctx.actor, &command, args) {
        return Ok(true);
    }
    let definition = find_client_command(&command);
    if !intermission_playing && !matches!(definition, Some((_, true))) {
        return Ok(true);
    }
    let Some((name, _)) = definition else {
        let mut words = vec![source_command.to_string()];
        words.extend(args.iter().cloned());
        live_say(host, ctx, players, &words, false)?;
        return Ok(true);
    };
    match name {
        "say" | "say_team" => live_say(host, ctx, players, args, name == "say_team")?,
        "players" | "playerlist" => live_list_players(host, ctx, players, name),
        "score" => live_score(host, ctx),
        "help" => live_help(host, ctx),
        "use" => live_use(host, ctx, &args.join(" ")),
        "drop" => live_drop(host, ctx, &args.join(" ")),
        "inven" => {
            inventory_command(ctx.state);
            live_publish(host, ctx);
        }
        "invnext" | "invprev" | "invnextw" | "invprevw" | "invnextp" | "invprevp" => {
            live_select_item(host, ctx, name)
        }
        "invuse" | "invdrop" => live_selected_item(host, ctx, name),
        "weapprev" => live_weapon_cycle(host, ctx, -1),
        "weapnext" => live_weapon_cycle(host, ctx, 1),
        "weaplast" => {
            if let Some(weapon) = host.last_weapon(ctx.actor) {
                host.request_weapon(ctx.actor, &weapon, false);
            }
        }
        "kill" => live_kill(host, ctx),
        "putaway" => put_away(ctx.state),
        "wave" => live_wave(host, ctx, args),
        "god" | "notarget" | "noclip" | "give" | "target" => live_cheat(host, ctx, args, name),
        _ => {}
    }
    Ok(true)
}

// ---------------------------------------------------------------------------
// Dispatch entry points (`Q2Players.clientCommand` / `chatAllowed` in
// `base/player/index.ts`, `Q2RereleasePlayers.clientCommand` in
// `rerelease/players.ts`). `context()` throws for unadmitted players, so
// the executing context is optional: `None` is that missing state.
// ---------------------------------------------------------------------------

/// `context()` admission failure (`"Q2 player has not been admitted"`).
pub const NOT_ADMITTED_MESSAGE: &str = "Q2 player has not been admitted";

/// `Q2Players.clientCommand`: build the context (admission throw when the
/// player has no state), then `runQ2ClientCommand`.
pub fn client_command_live<H: Q2CommandLiveHost>(
    host: &mut H,
    ctx: Option<&mut Q2CommandContext>,
    players: &[CommandPlayer],
    intermission_playing: bool,
    source_command: &str,
    args: &[String],
) -> Result<bool, String> {
    match ctx {
        None => Err(NOT_ADMITTED_MESSAGE.to_string()),
        Some(ctx) => run_q2_client_command_live(
            host,
            ctx,
            players,
            intermission_playing,
            source_command,
            args,
        ),
    }
}

/// `Q2Players.chatAllowed`: false without a live entity or an admitted
/// state; the admitted check short-circuits before `context()` can throw,
/// then `q2ChatAllowed` runs.
pub fn actor_chat_allowed_live<H: Q2CommandLiveHost>(
    host: &mut H,
    ctx: Option<&mut Q2CommandContext>,
    entity_exists: bool,
) -> bool {
    if !entity_exists {
        return false;
    }
    match ctx {
        None => false,
        Some(ctx) => live_chat_allowed(host, ctx),
    }
}

/// `Q2RereleasePlayers.clientCommand`: a non-deathmatch `help` with an
/// extension installed routes to `extension.help` and returns true without
/// building a context; everything else falls through to the base dispatch.
#[allow(clippy::too_many_arguments)]
pub fn rerelease_client_command_live<H: Q2CommandLiveHost>(
    host: &mut H,
    actor: u32,
    mode: &str,
    ctx: Option<&mut Q2CommandContext>,
    players: &[CommandPlayer],
    intermission_playing: bool,
    source_command: &str,
    args: &[String],
) -> Result<bool, String> {
    if source_command.to_lowercase() == "help"
        && mode != "deathmatch"
        && host.has_rerelease_help_extension()
    {
        host.rerelease_help_extension(actor);
        return Ok(true);
    }
    client_command_live(
        host,
        ctx,
        players,
        intermission_playing,
        source_command,
        args,
    )
}

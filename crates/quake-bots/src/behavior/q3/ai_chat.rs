// SPDX-License-Identifier: GPL-2.0-or-later
//! Chat helpers. Port of `bots/behavior/q3/ai-chat.ts` (chat-state
//! helpers, active-player queries, `botInitialChat`, and the
//! `botChat*` family; the `botValidChatPosition` /
//! `botVisibleEnemies` world probes remain staged).

use std::collections::HashMap;

pub const TIME_BETWEEN_CHATTING: i32 = 25;
pub const INVALID_VARIABLE: &str = "[invalid var]";
pub const MAX_CLIENTS: i32 = 128;

pub struct GameAiChatState {
    pub max_clients: HashMap<String, i32>,
}

impl GameAiChatState {
    pub fn new() -> Self {
        GameAiChatState {
            max_clients: HashMap::new(),
        }
    }
    pub fn cached_max_clients(&mut self, name: &str, sv_maxclients: Option<i32>) -> i32 {
        let value = self.max_clients.get(name).copied();
        match value {
            Some(v) if v != 0 => std::cmp::min(v, MAX_CLIENTS),
            _ => {
                let v = sv_maxclients.unwrap_or(0);
                self.max_clients.insert(name.to_string(), v);
                std::cmp::min(v, MAX_CLIENTS)
            }
        }
    }
}

pub const CHAT_POSITION_INVENTORY: [i32; 5] = [35, 37, 38, 39, 40];

pub fn bot_valid_chat_position_inventory(dead: bool, inventory: &[i32]) -> bool {
    if dead {
        return true;
    }
    for index in CHAT_POSITION_INVENTORY {
        let amount = inventory.get(index as usize).copied().unwrap_or(0);
        if amount != 0 {
            return false;
        }
    }
    true
}

/// `botChatTime`: touch the CHAT_CPM characteristic, then 2.
pub fn bot_chat_time(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) -> i32 {
    context.library.characters.bounded_integer(
        state.character as usize,
        crate::behavior::q3::ai_definitions::BotCharacteristic::CHAT_CPM as usize,
        1.0,
        4000.0,
    );
    2
}

pub fn bot_is_first_in_rankings(own_score: i32, others: &[Option<i32>]) -> bool {
    others
        .iter()
        .all(|other| other.map(|s| own_score >= s).unwrap_or(true))
}

pub fn bot_is_last_in_rankings(own_score: i32, others: &[Option<i32>]) -> bool {
    others
        .iter()
        .all(|other| other.map(|s| own_score <= s).unwrap_or(true))
}

pub fn ranked_client(first: bool, scores: &[Option<i32>]) -> usize {
    let mut score = if first { -999999 } else { 999999 };
    let mut selected = 0usize;
    for (client, current) in scores.iter().enumerate() {
        let Some(current) = current else {
            continue;
        };
        if (first && *current > score) || (!first && *current < score) {
            score = *current;
            selected = client;
        }
    }
    selected
}

pub fn bot_weapon_name_for_means_of_death(method: i32, missionpack: bool) -> &'static str {
    match method {
        1 | 2 => "Gauntlet",
        3 => "Machinegun",
        4 | 5 => "Grenade Launcher",
        6 | 7 => "Rocket Launcher",
        8 | 9 => "Plasmagun",
        10 => "Railgun",
        11 => "Lightning Gun",
        12 | 13 => "BFG10K",
        23 => {
            if missionpack {
                "Nailgun"
            } else {
                "Grapple"
            }
        }
        24 => {
            if missionpack {
                "Chaingun"
            } else {
                "[unknown weapon]"
            }
        }
        25 => {
            if missionpack {
                "Proximity Launcher"
            } else {
                "[unknown weapon]"
            }
        }
        26 => {
            if missionpack {
                "Kamikaze"
            } else {
                "[unknown weapon]"
            }
        }
        27 => {
            if missionpack {
                "Prox mine"
            } else {
                "[unknown weapon]"
            }
        }
        28 => {
            if missionpack {
                "Grapple"
            } else {
                "[unknown weapon]"
            }
        }
        _ => "[unknown weapon]",
    }
}

#[cfg(test)]
mod tests;

/// `botInitialChat`: seed the chat buffer for one bot message. The
/// variable list is capped at eight slots and stops at the first
/// absent (null) variable, matching the source loop.
pub fn bot_initial_chat(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
    type_: &str,
    variables: &[Option<&str>],
) {
    use crate::behavior::library::chat_data::ChatTextSource;
    use crate::behavior::q3::ai_orders::bot_synonym_context;

    let mut values: [Option<ChatTextSource<'_>>; 8] =
        [None, None, None, None, None, None, None, None];
    for index in 0..8 {
        let Some(Some(value)) = variables.get(index) else {
            break;
        };
        values[index] = Some(ChatTextSource::Text(value));
    }
    let gametype = context.game_type();
    let missionpack = state.product == "missionpack";
    let info = context
        .configstrings
        .get(&(crate::behavior::q3::ai_team::CS_PLAYERS as usize + state.client as usize))
        .cloned()
        .unwrap_or_default();
    let team = crate::behavior::q3::ai_orders::team_from_config(state.client, &info);
    let team_red = team == crate::behavior::q3::ai_orders::TEAM_RED;
    let synonym = bot_synonym_context(gametype, missionpack, team_red);
    let handle = state.cs as usize;
    context.library.chat.initial_chat(
        handle,
        Some(&ChatTextSource::Text(type_)),
        synonym as u32,
        values,
    );
}

/// `activePlayer`: configstring present, named, not a spectator.
pub fn active_player(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    client: i32,
) -> bool {
    if !(0..MAX_CLIENTS).contains(&client) {
        return false;
    }
    let info = context.client_info(client);
    if info.is_empty() {
        return false;
    }
    crate::behavior::q3::ai_orders::bot_clean_string(&info_value_for_key(&info, "n")).is_empty()
        == false
        && game_atoi(&info_value_for_key(&info, "t"))
            != crate::behavior::q3::ai_orders::TEAM_SPECTATOR
}

fn info_value_for_key(input: &str, wanted: &str) -> String {
    crate::behavior::q3::ai_orders::info_value_for_key(input, wanted)
}

fn game_atoi(text: &str) -> i32 {
    crate::behavior::q3::ai_orders::game_atoi(text)
}

/// `botNumActivePlayers`.
pub fn bot_num_active_players(context: &mut crate::behavior::q3::ai_context::GameAiContext) -> i32 {
    let maximum = cached_max_clients(context, "BotNumActivePlayers");
    let mut count = 0;
    for client in 0..maximum {
        if active_player(context, client) {
            count += 1;
        }
    }
    count
}

fn cached_max_clients(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    name: &str,
) -> i32 {
    let value = context.chat.max_clients.get(name).copied();
    match value {
        Some(v) if v != 0 => std::cmp::min(v, MAX_CLIENTS),
        _ => {
            let v = context.sv_maxclients();
            context.chat.max_clients.insert(name.to_string(), v);
            std::cmp::min(v, MAX_CLIENTS)
        }
    }
}

/// `botRandomOpponentName`: a random non-teammate name (or client 0).
pub fn bot_random_opponent_name(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) -> String {
    use crate::behavior::q3::ai_orders::{bot_same_team_context, easy_client_name};
    let maximum = cached_max_clients(context, "BotRandomOpponentName");
    let mut opponents: Vec<i32> = Vec::new();
    for client in 0..maximum {
        if client != state.client
            && active_player(context, client)
            && !bot_same_team_context(context, state, client)
        {
            opponents.push(client);
        }
    }
    let mut count = (context.random() * opponents.len() as f64).trunc() as i64;
    for opponent in &opponents {
        count -= 1;
        if count <= 0 {
            return easy_client_name(context, *opponent, 32);
        }
    }
    easy_client_name(context, opponents.first().copied().unwrap_or(0), 32)
}

/// `botMapTitle`: the mapname info string (127 chars).
pub fn bot_map_title(context: &crate::behavior::q3::ai_context::GameAiContext) -> String {
    crate::behavior::q3::ai_orders::info_value_for_key(&context.server_info, "mapname")
        .chars()
        .take(127)
        .collect()
}

/// `botRandomWeaponName`.
pub fn bot_random_weapon_name(context: &crate::behavior::q3::ai_context::GameAiContext) -> String {
    let missionpack = !context.states.product.is_empty() && context.states.product == "missionpack";
    let selected = (context.random() * if missionpack { 11.9 } else { 8.9 }).trunc() as i32;
    let name = match selected {
        0 => "Gauntlet",
        1 => "Shotgun",
        2 => "Machinegun",
        3 => "Grenade Launcher",
        4 => "Rocket Launcher",
        5 => "Plasmagun",
        6 => "Railgun",
        7 => "Lightning Gun",
        8 => {
            if missionpack {
                "Nailgun"
            } else {
                return "BFG10K".to_string();
            }
        }
        9 => {
            if missionpack {
                "Chaingun"
            } else {
                return "BFG10K".to_string();
            }
        }
        10 => {
            if missionpack {
                "Proximity Launcher"
            } else {
                return "BFG10K".to_string();
            }
        }
        _ => return "BFG10K".to_string(),
    };
    name.to_string()
}

/// `unavailable`: bot_nochat set, or within TIME_BETWEEN_CHATTING.
pub fn bot_chat_unavailable(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) -> bool {
    context
        .cvars
        .get("bot_nochat")
        .map(|c| c.integer_value != 0)
        .unwrap_or(false)
        || state.last_chat_time > context.time - TIME_BETWEEN_CHATTING as f64
}

/// `characteristic`: fuzzy character float for one index.
pub fn bot_characteristic(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
    index: i32,
) -> f64 {
    context
        .library
        .characters
        .bounded_float(state.character as usize, index as usize, 0.0, 1.0)
}

/// `randomRefused`: bot_fastchat off and the roll loses.
pub fn bot_chat_random_refused(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    probability: f64,
) -> bool {
    context
        .cvars
        .get("bot_fastchat")
        .map(|c| c.integer_value != 0)
        .unwrap_or(false)
        == false
        && context.random() > probability
}

/// `allChat`: stamp the chat time, route to everyone.
pub fn bot_chat_all(state: &mut crate::behavior::q3::ai_state::BotState, now: f64) -> i32 {
    state.last_chat_time = now;
    state.chat_to = crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL;
    crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL
}

/// `botChatExitGame`: no world probes; fully portable.
/// `botChatExitGame`: gating + initial chat + allChat. The
/// `botValidChatPosition` world probe (pointContents + trace +
/// nav bounds) is staged with the world host and is skipped here.
pub fn bot_chat_exit_game(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) -> bool {
    if bot_chat_unavailable(context, state)
        || context.game_type() >= crate::behavior::q3::ai_orders::GT_TEAM
        || context.game_type() == crate::behavior::q3::ai_orders::GT_TOURNAMENT
    {
        return false;
    }
    let roll = bot_characteristic(
        context,
        state,
        crate::behavior::q3::ai_definitions::BotCharacteristic::CHAT_ENTEREXITGAME as i32,
    );
    if bot_chat_random_refused(context, roll) {
        return false;
    }
    if bot_num_active_players(context) <= 1 {
        return false;
    }
    let name = crate::behavior::q3::ai_orders::easy_client_name(context, state.client, 32);
    let opponent = bot_random_opponent_name(context, state);
    let map = bot_map_title(context);
    bot_initial_chat(
        context,
        state,
        "game_exit",
        &[
            Some(&name),
            Some(&opponent),
            Some(INVALID_VARIABLE),
            Some(INVALID_VARIABLE),
            Some(&map),
        ],
    );
    let chat_to = bot_chat_all(state, context.time);
    chat_to == crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL
}

/// `botChatStartLevel`: observe-only gating; vtaunt command in
/// team modes. `botValidChatPosition` world probe staged (see
/// `bot_chat_exit_game`).
pub fn bot_chat_start_level(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) -> bool {
    let nochat = context
        .cvars
        .get("bot_nochat")
        .map(|c| c.integer_value != 0)
        .unwrap_or(false);
    if nochat
        || crate::behavior::q3::ai_combat::bot_is_observer(context, state)
        || state.last_chat_time > context.time - TIME_BETWEEN_CHATTING as f64
    {
        return false;
    }
    if context.game_type() >= crate::behavior::q3::ai_orders::GT_TEAM {
        context
            .library
            .actions
            .command(state.client as usize, "vtaunt");
        return false;
    }
    if context.game_type() == crate::behavior::q3::ai_orders::GT_TOURNAMENT {
        return false;
    }
    let roll = bot_characteristic(
        context,
        state,
        crate::behavior::q3::ai_definitions::BotCharacteristic::CHAT_STARTENDLEVEL as i32,
    );
    if bot_chat_random_refused(context, roll) || bot_num_active_players(context) <= 1 {
        return false;
    }
    let name = crate::behavior::q3::ai_orders::easy_client_name(context, state.client, 32);
    bot_initial_chat(context, state, "level_start", &[Some(&name)]);
    bot_chat_all(state, context.time) == crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL
}

/// `botChatDeath`: fully portable (no world probes).
pub fn bot_chat_death(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) -> bool {
    use crate::behavior::library::chat_data::ChatTextSource;
    use crate::behavior::q3::ai_definitions::BotCharacteristic;
    use crate::behavior::q3::ai_orders::{
        bot_same_team_context, easy_client_name, GT_TEAM, GT_TOURNAMENT,
    };

    if bot_chat_unavailable(context, state) {
        return false;
    }
    let chance = bot_characteristic(context, state, BotCharacteristic::CHAT_DEATH as i32);
    if context.game_type() == GT_TOURNAMENT
        || bot_chat_random_refused(context, chance)
        || bot_num_active_players(context) <= 1
    {
        return false;
    }
    let name = if state.last_killed_by >= 0 && state.last_killed_by < MAX_CLIENTS {
        easy_client_name(context, state.last_killed_by, 32)
    } else {
        "[world]".to_string()
    };
    if context.game_type() >= GT_TEAM && bot_same_team_context(context, state, state.last_killed_by)
    {
        if state.last_killed_by == state.client {
            return false;
        }
        bot_initial_chat(context, state, "death_teammate", &[Some(&name)]);
        state.chat_to = crate::behavior::q3::ai_team::CHAT_DESTINATION_TEAM;
    } else {
        if context.game_type() >= GT_TEAM {
            context
                .library
                .actions
                .command(state.client as usize, "vtaunt");
            return true;
        }
        let method = state.bot_death_type;
        let missionpack = state.product == "missionpack";
        if method == 14 {
            let opponent = bot_random_opponent_name(context, state);
            bot_initial_chat(context, state, "death_drown", &[Some(&opponent)]);
        } else if method == 15 {
            let opponent = bot_random_opponent_name(context, state);
            bot_initial_chat(context, state, "death_slime", &[Some(&opponent)]);
        } else if method == 16 {
            let opponent = bot_random_opponent_name(context, state);
            bot_initial_chat(context, state, "death_lava", &[Some(&opponent)]);
        } else if method == 19 {
            let opponent = bot_random_opponent_name(context, state);
            bot_initial_chat(context, state, "death_cratered", &[Some(&opponent)]);
        } else if state.bot_suicide
            || method == 17
            || method == 20
            || method == 21
            || method == 22
            || method == 0
        {
            let opponent = bot_random_opponent_name(context, state);
            bot_initial_chat(context, state, "death_suicide", &[Some(&opponent)]);
        } else if method == 18 {
            bot_initial_chat(context, state, "death_telefrag", &[Some(&name)]);
        } else if missionpack
            && method == 26
            && context.library.chat.num_initial_chats(
                state.cs as usize,
                Some(&ChatTextSource::Text("death_kamikaze")),
            ) != 0
        {
            bot_initial_chat(context, state, "death_kamikaze", &[Some(&name)]);
        } else {
            let type_ = if (method == 2 || method == 10 || method == 12 || method == 13)
                && context.random() < 0.5
            {
                if method == 2 {
                    "death_gauntlet"
                } else if method == 10 {
                    "death_rail"
                } else {
                    "death_bfg"
                }
            } else {
                let insult = context.random()
                    < bot_characteristic(context, state, BotCharacteristic::CHAT_INSULT as i32);
                if insult {
                    "death_insult"
                } else {
                    "death_praise"
                }
            };
            let weapon = bot_weapon_name_for_means_of_death(method, missionpack);
            bot_initial_chat(context, state, type_, &[Some(&name), Some(weapon)]);
        }
        state.chat_to = crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL;
    }
    state.last_chat_time = context.time;
    true
}

/// `botChatKill`: gating + initial chat. The
/// `botValidChatPosition` / `botVisibleEnemies` world probes
/// (entity observations + trace) are staged with the world host.
pub fn bot_chat_kill(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) -> bool {
    use crate::behavior::library::chat_data::ChatTextSource;
    use crate::behavior::q3::ai_definitions::BotCharacteristic;
    use crate::behavior::q3::ai_orders::{
        bot_same_team_context, easy_client_name, GT_TEAM, GT_TOURNAMENT,
    };

    if bot_chat_unavailable(context, state) {
        return false;
    }
    let chance = bot_characteristic(context, state, BotCharacteristic::CHAT_KILL as i32);
    if context.game_type() == GT_TOURNAMENT
        || bot_chat_random_refused(context, chance)
        || state.last_killed_player == state.client
        || bot_num_active_players(context) <= 1
    {
        return false;
    }
    let name = easy_client_name(context, state.last_killed_player, 32);
    state.chat_to = crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL;
    if context.game_type() >= GT_TEAM
        && bot_same_team_context(context, state, state.last_killed_player)
    {
        bot_initial_chat(context, state, "kill_teammate", &[Some(&name)]);
        state.chat_to = crate::behavior::q3::ai_team::CHAT_DESTINATION_TEAM;
    } else {
        if context.game_type() >= GT_TEAM {
            context
                .library
                .actions
                .command(state.client as usize, "vtaunt");
            return false;
        }
        let method = state.enemy_death_type;
        let type_ = if method == 2 {
            "kill_gauntlet"
        } else if method == 10 {
            "kill_rail"
        } else if method == 18 {
            "kill_telefrag"
        } else if state.product == "missionpack"
            && state.bot_death_type == 26
            && context.library.chat.num_initial_chats(
                state.cs as usize,
                Some(&ChatTextSource::Text("kill_kamikaze")),
            ) != 0
        {
            "kill_kamikaze"
        } else if context.random()
            < bot_characteristic(context, state, BotCharacteristic::CHAT_INSULT as i32)
        {
            "kill_insult"
        } else {
            "kill_praise"
        };
        bot_initial_chat(context, state, type_, &[Some(&name)]);
    }
    state.last_chat_time = context.time;
    true
}

/// `botChatEnemySuicide`: gating + initial chat + allChat.
/// `botValidChatPosition` / `botVisibleEnemies` probes staged.
pub fn bot_chat_enemy_suicide(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) -> bool {
    use crate::behavior::q3::ai_definitions::BotCharacteristic;
    use crate::behavior::q3::ai_orders::{easy_client_name, GT_TEAM, GT_TOURNAMENT};
    if bot_chat_unavailable(context, state) || bot_num_active_players(context) <= 1 {
        return false;
    }
    let chance = bot_characteristic(context, state, BotCharacteristic::CHAT_KILL as i32);
    if context.game_type() >= GT_TEAM
        || context.game_type() == GT_TOURNAMENT
        || bot_chat_random_refused(context, chance)
    {
        return false;
    }
    let name = if state.enemy >= 0 {
        easy_client_name(context, state.enemy, 32)
    } else {
        String::new()
    };
    bot_initial_chat(context, state, "enemy_suicide", &[Some(&name)]);
    bot_chat_all(state, context.time) == crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL
}

/// `botChatRandom`: gating + initial chat + allChat.
/// `botValidChatPosition` / `botVisibleEnemies` probes staged.
pub fn bot_chat_random(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) -> bool {
    use crate::behavior::q3::ai_definitions::BotCharacteristic;
    use crate::behavior::q3::ai_definitions::BotLongTermGoal;
    use crate::behavior::q3::ai_orders::{easy_client_name, GT_TEAM, GT_TOURNAMENT};
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    if context
        .cvars
        .get("bot_nochat")
        .map(|c| c.integer_value != 0)
        .unwrap_or(false)
        || crate::behavior::q3::ai_combat::bot_is_observer(context, state)
        || state.last_chat_time > f(context.time - TIME_BETWEEN_CHATTING as f64)
    {
        return false;
    }
    if context.game_type() == GT_TOURNAMENT
        || state.ltg_type == BotLongTermGoal::TEAMHELP as i32
        || state.ltg_type == BotLongTermGoal::TEAMACCOMPANY as i32
        || state.ltg_type == BotLongTermGoal::RUSHBASE as i32
    {
        return false;
    }
    let chance = bot_characteristic(context, state, BotCharacteristic::CHAT_RANDOM as i32);
    if context.random() > f(state.think_time * f(0.1)) {
        return false;
    }
    let fastchat = context
        .cvars
        .get("bot_fastchat")
        .map(|c| c.integer_value != 0)
        .unwrap_or(false);
    if !fastchat && (context.random() > chance || context.random() > 0.25) {
        return false;
    }
    if bot_num_active_players(context) <= 1 {
        return false;
    }
    let name = if state.last_killed_player == state.client {
        bot_random_opponent_name(context, state)
    } else {
        easy_client_name(context, state.last_killed_player, 32)
    };
    if context.game_type() >= GT_TEAM {
        context
            .library
            .actions
            .command(state.client as usize, "vtaunt");
        return false;
    }
    let type_ = if context.random()
        < bot_characteristic(context, state, BotCharacteristic::CHAT_MISC as i32)
    {
        "random_misc"
    } else {
        "random_insult"
    };
    let opponent = bot_random_opponent_name(context, state);
    let map_title = bot_map_title(context);
    let weapon = bot_random_weapon_name(context);
    bot_initial_chat(
        context,
        state,
        type_,
        &[
            Some(&opponent),
            Some(&name),
            Some(INVALID_VARIABLE),
            Some(INVALID_VARIABLE),
            Some(&map_title),
            Some(&weapon),
        ],
    );
    bot_chat_all(state, context.time) == crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL
}

/// `botChatEnterGame`: gating + initial chat + allChat.
/// `botValidChatPosition` world probe staged.
pub fn bot_chat_enter_game(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) -> bool {
    use crate::behavior::q3::ai_definitions::BotCharacteristic;
    use crate::behavior::q3::ai_orders::{easy_client_name, GT_TEAM, GT_TOURNAMENT};
    if bot_chat_unavailable(context, state)
        || context.game_type() >= GT_TEAM
        || context.game_type() == GT_TOURNAMENT
    {
        return false;
    }
    let roll = bot_characteristic(context, state, BotCharacteristic::CHAT_ENTEREXITGAME as i32);
    if bot_chat_random_refused(context, roll) {
        return false;
    }
    if bot_num_active_players(context) <= 1 {
        return false;
    }
    let name = easy_client_name(context, state.client, 32);
    let opponent = bot_random_opponent_name(context, state);
    let map = bot_map_title(context);
    bot_initial_chat(
        context,
        state,
        "game_enter",
        &[
            Some(&name),
            Some(&opponent),
            Some(INVALID_VARIABLE),
            Some(INVALID_VARIABLE),
            Some(&map),
        ],
    );
    bot_chat_all(state, context.time) == crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL
}

/// `botChatHitTalking`: gating + initial chat + allChat.
/// `botValidChatPosition` world probe staged. The attacker and
/// weapon come from the `last_hurt_*` brain mirror (the world
/// host syncs these from the game client).
pub fn bot_chat_hit_talking(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) -> bool {
    use crate::behavior::q3::ai_definitions::BotCharacteristic;
    use crate::behavior::q3::ai_orders::{client_name, GT_TEAM, GT_TOURNAMENT};
    if bot_chat_unavailable(context, state) || bot_num_active_players(context) <= 1 {
        return false;
    }
    let attacker = state.last_hurt_client;
    if attacker == 0 || attacker == state.client || attacker < 0 || attacker >= MAX_CLIENTS {
        return false;
    }
    let chance = bot_characteristic(context, state, BotCharacteristic::CHAT_HITTALKING as i32);
    if context.game_type() >= GT_TEAM
        || context.game_type() == GT_TOURNAMENT
        || bot_chat_random_refused(context, chance * 0.5)
    {
        return false;
    }
    let attacker_name = client_name(context, attacker, 32);
    let missionpack = state.product == "missionpack";
    // Source passes lasthurt_client, not lasthurt_mod, here.
    let weapon = bot_weapon_name_for_means_of_death(attacker, missionpack).to_string();
    bot_initial_chat(
        context,
        state,
        "hit_talking",
        &[Some(&attacker_name), Some(&weapon)],
    );
    bot_chat_all(state, context.time) == crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL
}

/// `botChatHitNoDeath`: gating + initial chat + allChat.
/// `botValidChatPosition` / `botVisibleEnemies` /
/// `entityIsShooting` world probes staged.
pub fn bot_chat_hit_no_death(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) -> bool {
    use crate::behavior::q3::ai_definitions::BotCharacteristic;
    use crate::behavior::q3::ai_orders::{client_name, GT_TEAM, GT_TOURNAMENT};
    let attacker = state.last_hurt_client;
    if attacker == 0 || attacker == state.client || attacker < 0 || attacker >= MAX_CLIENTS {
        return false;
    }
    if bot_chat_unavailable(context, state) || bot_num_active_players(context) <= 1 {
        return false;
    }
    let chance = bot_characteristic(context, state, BotCharacteristic::CHAT_HITNODEATH as i32);
    if context.game_type() >= GT_TEAM
        || context.game_type() == GT_TOURNAMENT
        || bot_chat_random_refused(context, chance * 0.5)
    {
        return false;
    }
    let attacker_name = client_name(context, attacker, 32);
    let missionpack = state.product == "missionpack";
    let weapon = bot_weapon_name_for_means_of_death(state.last_hurt_mod, missionpack).to_string();
    bot_initial_chat(
        context,
        state,
        "hit_nodeath",
        &[Some(&attacker_name), Some(&weapon)],
    );
    bot_chat_all(state, context.time) == crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL
}

/// `botChatHitNoKill`: gating + initial chat + allChat.
/// `botValidChatPosition` / `botVisibleEnemies` /
/// `entityIsShooting` world probes staged. The enemy's hurt
/// mod comes from the enemy bot's `last_hurt_mod` brain mirror
/// (TS reads `game.entity(enemy).player`).
pub fn bot_chat_hit_no_kill(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) -> bool {
    use crate::behavior::q3::ai_definitions::BotCharacteristic;
    use crate::behavior::q3::ai_orders::{client_name, GT_TEAM, GT_TOURNAMENT};
    if bot_chat_unavailable(context, state) || bot_num_active_players(context) <= 1 {
        return false;
    }
    let chance = bot_characteristic(context, state, BotCharacteristic::CHAT_HITNOKILL as i32);
    if context.game_type() >= GT_TEAM
        || context.game_type() == GT_TOURNAMENT
        || bot_chat_random_refused(context, chance * 0.5)
    {
        return false;
    }
    let enemy_mod = if state.enemy >= 0 {
        context
            .states
            .get(state.enemy as usize)
            .map(|s| s.last_hurt_mod)
            .unwrap_or(0)
    } else {
        0
    };
    let name = client_name(context, state.enemy, 32);
    let missionpack = state.product == "missionpack";
    let weapon = bot_weapon_name_for_means_of_death(enemy_mod, missionpack).to_string();
    bot_initial_chat(context, state, "hit_nokill", &[Some(&name), Some(&weapon)]);
    bot_chat_all(state, context.time) == crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL
}

/// `botChatEndLevel`: gating + initial chat + allChat.
/// Rankings come from caller-supplied PERS_SCORE values (the
/// world host passes them; TS reads game client state).
pub fn bot_chat_end_level(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    own_score: i32,
    scores: &[Option<i32>],
) -> bool {
    use crate::behavior::q3::ai_definitions::BotCharacteristic;
    use crate::behavior::q3::ai_orders::{easy_client_name, GT_TEAM, GT_TOURNAMENT};
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    if context
        .cvars
        .get("bot_nochat")
        .map(|c| c.integer_value != 0)
        .unwrap_or(false)
        || crate::behavior::q3::ai_combat::bot_is_observer(context, state)
        || state.last_chat_time > f(context.time - TIME_BETWEEN_CHATTING as f64)
    {
        return false;
    }
    if context.game_type() >= GT_TEAM {
        if bot_is_first_in_rankings(own_score, scores) {
            context
                .library
                .actions
                .command(state.client as usize, "vtaunt");
        }
        return true;
    }
    if context.game_type() == GT_TOURNAMENT {
        return false;
    }
    let roll = bot_characteristic(context, state, BotCharacteristic::CHAT_STARTENDLEVEL as i32);
    if bot_chat_random_refused(context, roll) || bot_num_active_players(context) <= 1 {
        return false;
    }
    let first = bot_is_first_in_rankings(own_score, scores);
    let last = !first && bot_is_last_in_rankings(own_score, scores);
    let type_ = if first {
        "level_end_victory"
    } else if last {
        "level_end_lose"
    } else {
        "level_end"
    };
    let name = easy_client_name(context, state.client, 32);
    let opponent = bot_random_opponent_name(context, state);
    let first_name = if first {
        INVALID_VARIABLE.to_string()
    } else {
        let index = ranked_client(true, scores);
        easy_client_name(context, index as i32, 32)
    };
    let last_name = if last {
        INVALID_VARIABLE.to_string()
    } else {
        let index = ranked_client(false, scores);
        easy_client_name(context, index as i32, 32)
    };
    let map = bot_map_title(context);
    bot_initial_chat(
        context,
        state,
        type_,
        &[
            Some(&name),
            Some(&opponent),
            Some(&first_name),
            Some(&last_name),
            Some(&map),
        ],
    );
    bot_chat_all(state, context.time) == crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL
}

/// `botChatTest`: emit every initial chat type for the current
/// brain state. Rankings come from caller-supplied PERS_SCORE
/// values (TS reads game client state); hurt names come from
/// the `last_hurt_*` brain mirror.
pub fn bot_chat_test(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
    scores: &[Option<i32>],
) {
    use crate::behavior::library::chat_data::ChatTextSource;
    use crate::behavior::q3::ai_orders::{client_name, easy_client_name};

    fn emit(
        context: &mut crate::behavior::q3::ai_context::GameAiContext,
        state: &crate::behavior::q3::ai_state::BotState,
        type_: &str,
        variables: Vec<Option<String>>,
    ) {
        let count = context
            .library
            .chat
            .num_initial_chats(state.cs as usize, Some(&ChatTextSource::Text(type_)));
        let refs: Vec<Option<&str>> = variables.iter().map(|v| v.as_deref()).collect();
        for _ in 0..count {
            bot_initial_chat(context, state, type_, &refs);
            context.library.chat.enter_chat(
                state.cs as usize,
                0,
                crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL,
                None,
            );
        }
    }

    for type_ in ["game_enter", "game_exit"] {
        let name = easy_client_name(context, state.client, 32);
        let opponent = bot_random_opponent_name(context, state);
        let map = bot_map_title(context);
        emit(
            context,
            state,
            type_,
            vec![
                Some(name),
                Some(opponent),
                Some(INVALID_VARIABLE.to_string()),
                Some(INVALID_VARIABLE.to_string()),
                Some(map),
                None,
                None,
                None,
            ],
        );
    }
    {
        let name = easy_client_name(context, state.client, 32);
        emit(
            context,
            state,
            "level_start",
            vec![Some(name), None, None, None, None, None, None, None],
        );
    }
    for type_ in ["level_end_victory", "level_end_lose", "level_end"] {
        let name = easy_client_name(context, state.client, 32);
        let opponent = bot_random_opponent_name(context, state);
        let first = easy_client_name(context, ranked_client(true, scores) as i32, 32);
        let last = easy_client_name(context, ranked_client(false, scores) as i32, 32);
        let map = bot_map_title(context);
        emit(
            context,
            state,
            type_,
            vec![
                Some(name),
                Some(opponent),
                Some(first),
                Some(last),
                Some(map),
                None,
                None,
                None,
            ],
        );
    }
    let name = easy_client_name(context, state.last_killed_by, 32);
    for type_ in [
        "death_drown",
        "death_slime",
        "death_lava",
        "death_cratered",
        "death_suicide",
        "death_telefrag",
    ] {
        emit(
            context,
            state,
            type_,
            vec![Some(name.clone()), None, None, None, None, None, None, None],
        );
    }
    for type_ in [
        "death_gauntlet",
        "death_rail",
        "death_bfg",
        "death_insult",
        "death_praise",
    ] {
        let missionpack = state.product == "missionpack";
        let weapon =
            bot_weapon_name_for_means_of_death(state.bot_death_type, missionpack).to_string();
        emit(
            context,
            state,
            type_,
            vec![
                Some(name.clone()),
                Some(weapon),
                None,
                None,
                None,
                None,
                None,
                None,
            ],
        );
    }
    let name = easy_client_name(context, state.last_killed_player, 32);
    for type_ in [
        "kill_gauntlet",
        "kill_rail",
        "kill_telefrag",
        "kill_insult",
        "kill_praise",
        "enemy_suicide",
    ] {
        emit(
            context,
            state,
            type_,
            vec![Some(name.clone()), None, None, None, None, None, None, None],
        );
    }
    let name = client_name(context, state.last_hurt_client, 32);
    let missionpack = state.product == "missionpack";
    let weapon =
        bot_weapon_name_for_means_of_death(state.last_hurt_client, missionpack).to_string();
    for type_ in ["hit_talking", "hit_nodeath", "hit_nokill"] {
        emit(
            context,
            state,
            type_,
            vec![
                Some(name.clone()),
                Some(weapon.clone()),
                None,
                None,
                None,
                None,
                None,
                None,
            ],
        );
    }
    let name = if state.last_killed_player == state.client {
        bot_random_opponent_name(context, state)
    } else {
        easy_client_name(context, state.last_killed_player, 32)
    };
    for type_ in ["random_misc", "random_insult"] {
        let opponent = bot_random_opponent_name(context, state);
        let map = bot_map_title(context);
        let weapon = bot_random_weapon_name(context);
        emit(
            context,
            state,
            type_,
            vec![
                Some(opponent),
                Some(name.clone()),
                Some(INVALID_VARIABLE.to_string()),
                Some(INVALID_VARIABLE.to_string()),
                Some(map),
                Some(weapon),
                None,
                None,
            ],
        );
    }
}

/// World probes for the rankings / visibility chat wrappers
/// (persistant scores + entity visibility stay host-side).
pub trait ChatHost {
    /// `PERS_SCORE` for one client.
    fn client_score(&self, client: i32) -> i32;
    fn entity_visible_enemy(
        &self,
        state: &crate::behavior::q3::ai_state::BotState,
        client: i32,
    ) -> f64;
}

/// `botFirstClientInRankings` port.
pub fn bot_first_client_in_rankings<H: ChatHost>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
) -> String {
    bot_ranked_client(host, context, true)
}

/// `botLastClientInRankings` port.
pub fn bot_last_client_in_rankings<H: ChatHost>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
) -> String {
    bot_ranked_client(host, context, false)
}

fn bot_ranked_client<H: ChatHost>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    first: bool,
) -> String {
    let maximum = cached_max_clients(
        context,
        if first {
            "BotFirstClientInRankings"
        } else {
            "BotLastClientInRankings"
        },
    );
    let mut scores: Vec<Option<i32>> = Vec::new();
    for client in 0..maximum {
        if !active_player(context, client) {
            scores.push(None);
        } else {
            scores.push(Some(host.client_score(client)));
        }
    }
    let selected = ranked_client(first, &scores) as i32;
    crate::behavior::q3::ai_orders::easy_client_name(context, selected, 32)
}

/// `botVisibleEnemies` port.
pub fn bot_visible_enemies<H: crate::behavior::q3::ai_combat::CombatHost + ChatHost>(
    host: &H,
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) -> bool {
    use crate::behavior::q3::ai_orders::bot_same_team_context;
    for client in 0..MAX_CLIENTS {
        if client == state.client {
            continue;
        }
        let info = crate::behavior::q3::ai_combat::bot_entity_info(context, client);
        if !info.valid || host.entity_is_dead(&info) || info.number == state.entity_num {
            continue;
        }
        if crate::behavior::q3::ai_combat::entity_is_invisible(
            &info,
            state.product == "missionpack",
        ) && !crate::behavior::q3::ai_combat::entity_is_shooting(&info)
        {
            continue;
        }
        if bot_same_team_context(context, state, client) {
            continue;
        }
        if host.entity_visible_enemy(state, client) > 0.0 {
            return true;
        }
    }
    false
}

/// `BotWorldProbe` dispatch marker: any host that can answer combat and
/// movement probes is a chat world probe. The kernels
/// (`bot_valid_chat_position`, `bot_visible_enemies`) dispatch over this
/// bound, so `botChat*` wrappers below are the live chat layer.
pub trait BotChatProbe:
    crate::behavior::q3::ai_combat::CombatHost + ChatHost + crate::behavior::q3::ai_navigation::MovementHost
{
}

impl<T> BotChatProbe for T where
    T: crate::behavior::q3::ai_combat::CombatHost + ChatHost + crate::behavior::q3::ai_navigation::MovementHost
{
}

// ---------------------------------------------------------------------------
// Probed `botChat*` wrappers: the earlier `bot_chat_*` functions are the
// gating-only forms (probes staged). These probed forms call the kernels
// above, making chat decisions world-aware through the probe.
// ---------------------------------------------------------------------------

/// Probed `botChatEnterGame` (adds `botValidChatPosition`).
pub fn bot_chat_enter_game_probed<H: BotChatProbe>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) -> bool {
    use crate::behavior::q3::ai_definitions::BotCharacteristic;
    use crate::behavior::q3::ai_orders::{easy_client_name, GT_TEAM, GT_TOURNAMENT};
    if bot_chat_unavailable(context, state)
        || context.game_type() >= GT_TEAM
        || context.game_type() == GT_TOURNAMENT
    {
        return false;
    }
    let roll = bot_characteristic(context, state, BotCharacteristic::CHAT_ENTEREXITGAME as i32);
    if bot_chat_random_refused(context, roll) {
        return false;
    }
    if bot_num_active_players(context) <= 1 || !bot_valid_chat_position(host, state) {
        return false;
    }
    let name = easy_client_name(context, state.client, 32);
    let opponent = bot_random_opponent_name(context, state);
    let map = bot_map_title(context);
    bot_initial_chat(
        context,
        state,
        "game_enter",
        &[
            Some(&name),
            Some(&opponent),
            Some(INVALID_VARIABLE),
            Some(INVALID_VARIABLE),
            Some(&map),
        ],
    );
    bot_chat_all(state, context.time) == crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL
}

/// Probed `botChatKill` (adds valid-position + visible-enemy probes).
pub fn bot_chat_kill_probed<H: BotChatProbe>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) -> bool {
    use crate::behavior::library::chat_data::ChatTextSource;
    use crate::behavior::q3::ai_definitions::BotCharacteristic;
    use crate::behavior::q3::ai_orders::{bot_same_team_context, easy_client_name, GT_TEAM, GT_TOURNAMENT};
    if bot_chat_unavailable(context, state) {
        return false;
    }
    let chance = bot_characteristic(context, state, BotCharacteristic::CHAT_KILL as i32);
    if context.game_type() == GT_TOURNAMENT
        || bot_chat_random_refused(context, chance)
        || state.last_killed_player == state.client
        || bot_num_active_players(context) <= 1
        || !bot_valid_chat_position(host, state)
        || bot_visible_enemies(host, context, state)
    {
        return false;
    }
    let name = easy_client_name(context, state.last_killed_player, 32);
    state.chat_to = crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL;
    if context.game_type() >= GT_TEAM && bot_same_team_context(context, state, state.last_killed_player) {
        bot_initial_chat(context, state, "kill_teammate", &[Some(&name)]);
        state.chat_to = crate::behavior::q3::ai_team::CHAT_DESTINATION_TEAM;
    } else {
        if context.game_type() >= GT_TEAM {
            context.library.actions.command(state.client as usize, "vtaunt");
            return false;
        }
        let method = state.enemy_death_type;
        let type_ = if method == 2 {
            "kill_gauntlet"
        } else if method == 10 {
            "kill_rail"
        } else if method == 18 {
            "kill_telefrag"
        } else if state.product == "missionpack"
            && state.bot_death_type == 26
            && context.library.chat.num_initial_chats(state.cs as usize, Some(&ChatTextSource::Text("kill_kamikaze"))) != 0
        {
            "kill_kamikaze"
        } else if context.random() < bot_characteristic(context, state, BotCharacteristic::CHAT_INSULT as i32) {
            "kill_insult"
        } else {
            "kill_praise"
        };
        bot_initial_chat(context, state, type_, &[Some(&name)]);
    }
    state.last_chat_time = context.time;
    true
}

/// Probed `botChatEnemySuicide` (adds valid-position + visible-enemy probes).
pub fn bot_chat_enemy_suicide_probed<H: BotChatProbe>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) -> bool {
    use crate::behavior::q3::ai_definitions::BotCharacteristic;
    use crate::behavior::q3::ai_orders::{easy_client_name, GT_TEAM, GT_TOURNAMENT};
    if bot_chat_unavailable(context, state) || bot_num_active_players(context) <= 1 {
        return false;
    }
    let chance = bot_characteristic(context, state, BotCharacteristic::CHAT_KILL as i32);
    if context.game_type() >= GT_TEAM
        || context.game_type() == GT_TOURNAMENT
        || bot_chat_random_refused(context, chance)
    {
        return false;
    }
    if !bot_valid_chat_position(host, state) || bot_visible_enemies(host, context, state) {
        return false;
    }
    let name = if state.enemy >= 0 {
        easy_client_name(context, state.enemy, 32)
    } else {
        String::new()
    };
    bot_initial_chat(context, state, "enemy_suicide", &[Some(&name)]);
    bot_chat_all(state, context.time) == crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL
}

/// Probed `botChatHitTalking` (adds `botValidChatPosition`).
pub fn bot_chat_hit_talking_probed<H: BotChatProbe>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) -> bool {
    use crate::behavior::q3::ai_definitions::BotCharacteristic;
    use crate::behavior::q3::ai_orders::{client_name, GT_TEAM, GT_TOURNAMENT};
    if bot_chat_unavailable(context, state) || bot_num_active_players(context) <= 1 {
        return false;
    }
    let attacker = state.last_hurt_client;
    if attacker == 0 || attacker == state.client || attacker < 0 || attacker >= MAX_CLIENTS {
        return false;
    }
    let chance = bot_characteristic(context, state, BotCharacteristic::CHAT_HITTALKING as i32);
    if context.game_type() >= GT_TEAM
        || context.game_type() == GT_TOURNAMENT
        || bot_chat_random_refused(context, chance * 0.5)
    {
        return false;
    }
    if !bot_valid_chat_position(host, state) {
        return false;
    }
    let attacker_name = client_name(context, attacker, 32);
    let missionpack = state.product == "missionpack";
    // Source passes lasthurt_client, not lasthurt_mod, here.
    let weapon = bot_weapon_name_for_means_of_death(attacker, missionpack).to_string();
    bot_initial_chat(
        context,
        state,
        "hit_talking",
        &[Some(&attacker_name), Some(&weapon)],
    );
    bot_chat_all(state, context.time) == crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL
}

/// Probed `botChatHitNoDeath` (adds valid-position + visible-enemy +
/// enemy-shooting probes).
pub fn bot_chat_hit_no_death_probed<H: BotChatProbe>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) -> bool {
    use crate::behavior::q3::ai_definitions::BotCharacteristic;
    use crate::behavior::q3::ai_orders::{client_name, GT_TEAM, GT_TOURNAMENT};
    let attacker = state.last_hurt_client;
    if attacker == 0 || attacker == state.client || attacker < 0 || attacker >= MAX_CLIENTS {
        return false;
    }
    if bot_chat_unavailable(context, state) || bot_num_active_players(context) <= 1 {
        return false;
    }
    let chance = bot_characteristic(context, state, BotCharacteristic::CHAT_HITNODEATH as i32);
    if context.game_type() >= GT_TEAM
        || context.game_type() == GT_TOURNAMENT
        || bot_chat_random_refused(context, chance * 0.5)
    {
        return false;
    }
    if !bot_valid_chat_position(host, state)
        || bot_visible_enemies(host, context, state)
        || crate::behavior::q3::ai_combat::entity_is_shooting(
            &crate::behavior::q3::ai_combat::bot_entity_info(context, state.enemy),
        )
    {
        return false;
    }
    let attacker_name = client_name(context, attacker, 32);
    let missionpack = state.product == "missionpack";
    let weapon = bot_weapon_name_for_means_of_death(state.last_hurt_mod, missionpack).to_string();
    bot_initial_chat(
        context,
        state,
        "hit_nodeath",
        &[Some(&attacker_name), Some(&weapon)],
    );
    bot_chat_all(state, context.time) == crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL
}

/// Probed `botChatHitNoKill` (adds valid-position + visible-enemy +
/// enemy-shooting probes).
pub fn bot_chat_hit_no_kill_probed<H: BotChatProbe>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) -> bool {
    use crate::behavior::q3::ai_definitions::BotCharacteristic;
    use crate::behavior::q3::ai_orders::{client_name, GT_TEAM, GT_TOURNAMENT};
    if bot_chat_unavailable(context, state) || bot_num_active_players(context) <= 1 {
        return false;
    }
    let chance = bot_characteristic(context, state, BotCharacteristic::CHAT_HITNOKILL as i32);
    if context.game_type() >= GT_TEAM
        || context.game_type() == GT_TOURNAMENT
        || bot_chat_random_refused(context, chance * 0.5)
    {
        return false;
    }
    if !bot_valid_chat_position(host, state)
        || bot_visible_enemies(host, context, state)
        || crate::behavior::q3::ai_combat::entity_is_shooting(
            &crate::behavior::q3::ai_combat::bot_entity_info(context, state.enemy),
        )
    {
        return false;
    }
    let enemy_mod = if state.enemy >= 0 {
        context
            .states
            .get(state.enemy as usize)
            .map(|s| s.last_hurt_mod)
            .unwrap_or(0)
    } else {
        0
    };
    let name = client_name(context, state.enemy, 32);
    let missionpack = state.product == "missionpack";
    let weapon = bot_weapon_name_for_means_of_death(enemy_mod, missionpack).to_string();
    bot_initial_chat(context, state, "hit_nokill", &[Some(&name), Some(&weapon)]);
    bot_chat_all(state, context.time) == crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL
}

/// Probed `botChatRandom` (adds valid-position + visible-enemy probes).
pub fn bot_chat_random_probed<H: BotChatProbe>(
    host: &H,
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) -> bool {
    use crate::behavior::q3::ai_definitions::BotCharacteristic;
    use crate::behavior::q3::ai_definitions::BotLongTermGoal;
    use crate::behavior::q3::ai_orders::{easy_client_name, GT_TEAM, GT_TOURNAMENT};
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    if context
        .cvars
        .get("bot_nochat")
        .map(|c| c.integer_value != 0)
        .unwrap_or(false)
        || crate::behavior::q3::ai_combat::bot_is_observer(context, state)
        || state.last_chat_time > f(context.time - TIME_BETWEEN_CHATTING as f64)
    {
        return false;
    }
    if context.game_type() == GT_TOURNAMENT
        || state.ltg_type == BotLongTermGoal::TEAMHELP as i32
        || state.ltg_type == BotLongTermGoal::TEAMACCOMPANY as i32
        || state.ltg_type == BotLongTermGoal::RUSHBASE as i32
    {
        return false;
    }
    let chance = bot_characteristic(context, state, BotCharacteristic::CHAT_RANDOM as i32);
    if context.random() > f(state.think_time * f(0.1)) {
        return false;
    }
    let fastchat = context
        .cvars
        .get("bot_fastchat")
        .map(|c| c.integer_value != 0)
        .unwrap_or(false);
    if !fastchat && (context.random() > chance || context.random() > 0.25) {
        return false;
    }
    if bot_num_active_players(context) <= 1
        || !bot_valid_chat_position(host, state)
        || bot_visible_enemies(host, context, state)
    {
        return false;
    }
    let name = if state.last_killed_player == state.client {
        bot_random_opponent_name(context, state)
    } else {
        easy_client_name(context, state.last_killed_player, 32)
    };
    if context.game_type() >= GT_TEAM {
        context
            .library
            .actions
            .command(state.client as usize, "vtaunt");
        return false;
    }
    let type_ = if context.random()
        < bot_characteristic(context, state, BotCharacteristic::CHAT_MISC as i32)
    {
        "random_misc"
    } else {
        "random_insult"
    };
    let opponent = bot_random_opponent_name(context, state);
    let map_title = bot_map_title(context);
    let weapon = bot_random_weapon_name(context);
    bot_initial_chat(
        context,
        state,
        type_,
        &[
            Some(&opponent),
            Some(&name),
            Some(INVALID_VARIABLE),
            Some(INVALID_VARIABLE),
            Some(&map_title),
            Some(&weapon),
        ],
    );
    bot_chat_all(state, context.time) == crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL
}

/// `botValidChatPosition` port.
pub fn bot_valid_chat_position<
    H: crate::behavior::q3::ai_navigation::MovementHost + crate::behavior::q3::ai_combat::CombatHost,
>(
    host: &H,
    state: &crate::behavior::q3::ai_state::BotState,
) -> bool {
    use crate::behavior::q3::ai_definitions::BotInventory;
    use quake_contracts::math::Vec3;
    if state.pm_type == crate::behavior::q3::ai_combat::PM_DEAD {
        return true;
    }
    for index in [
        BotInventory::QUAD as usize,
        BotInventory::HASTE as usize,
        BotInventory::INVISIBILITY as usize,
        BotInventory::REGEN as usize,
        BotInventory::FLIGHT as usize,
    ] {
        if state.inventory_value(index) != 0 {
            return false;
        }
    }
    let origin = state.origin;
    if (<H as crate::behavior::q3::ai_navigation::MovementHost>::point_contents(
        host,
        Vec3 {
            x: origin.x,
            y: origin.y,
            z: (origin.z - 24.0) as f32,
        },
    ) & 24)
        != 0
    {
        return false;
    }
    if (<H as crate::behavior::q3::ai_navigation::MovementHost>::point_contents(
        host,
        Vec3 {
            x: origin.x,
            y: origin.y,
            z: (origin.z + 32.0) as f32,
        },
    ) & 56)
        != 0
    {
        return false;
    }
    let (bounds_min, bounds_max) = host.presence_bounds();
    let trace = <H as crate::behavior::q3::ai_combat::CombatHost>::box_trace(
        host,
        Vec3 {
            x: origin.x,
            y: origin.y,
            z: (origin.z + 1.0) as f32,
        },
        Vec3 {
            x: origin.x,
            y: origin.y,
            z: (origin.z - 10.0) as f32,
        },
        state.client,
        1,
        bounds_min,
        bounds_max,
    );
    trace.entity_num == crate::behavior::q3::ai_combat::ENTITYNUM_WORLD
}

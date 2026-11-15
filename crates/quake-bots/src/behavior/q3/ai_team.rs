// SPDX-License-Identifier: GPL-2.0-or-later
//! Team orders. Port of `bots/behavior/q3/ai-team.ts` (team state,
//! team-mate queries, task preferences, say/voice orders, CTF /
//! 1FCTF / obelisk / harvester issuers, team orders, travel-
//! sorted mates, human-leader scan, and team-AI orchestration).

pub const CS_PLAYERS: i32 = 544;
pub const MAX_CLIENTS: i32 = 128;

pub fn bot_valid_team_leader(team_leader: &str, found_client: i32) -> bool {
    !team_leader.is_empty() && found_client != -1
}

pub struct TaskPreference {
    pub name: String,
    pub preference: i32,
}

pub struct GameAiTeamState {
    pub task_preferences: Vec<TaskPreference>,
    pub num_team_mates_max_clients: i32,
    pub sort_team_mates_max_clients: i32,
    pub team_orders_max_clients: i32,
    pub client_from_name_max_clients: i32,
    pub client_on_same_team_from_name_max_clients: i32,
}

impl GameAiTeamState {
    pub fn set_task_preference(&mut self, teammate: usize, preference: i32, name: &str) {
        if let Some(entry) = self.task_preferences.get_mut(teammate) {
            entry.preference = preference;
            entry.name = name.to_string();
        }
    }
    pub fn get_task_preference(&self, teammate: usize, current_name: &str) -> i32 {
        match self.task_preferences.get(teammate) {
            Some(entry) => {
                if entry.preference == 0 {
                    0
                } else if current_name.to_lowercase() == entry.name.to_lowercase() {
                    entry.preference
                } else {
                    0
                }
            }
            None => 0,
        }
    }
    pub fn new() -> Self {
        GameAiTeamState {
            task_preferences: (0..MAX_CLIENTS)
                .map(|_| TaskPreference {
                    name: String::new(),
                    preference: 0,
                })
                .collect(),
            num_team_mates_max_clients: 0,
            sort_team_mates_max_clients: 0,
            team_orders_max_clients: 0,
            client_from_name_max_clients: 0,
            client_on_same_team_from_name_max_clients: 0,
        }
    }

    pub fn element<'a>(&'a self, index: usize) -> &'a TaskPreference {
        self.task_preferences
            .get(index)
            .expect("Bot team source array index is outside populated entries")
    }
}

pub fn sort_by_task_preference(teammates: &mut [i32], count: usize, preferences: &[i32]) -> usize {
    let mut defenders: Vec<i32> = Vec::new();
    let mut attackers: Vec<i32> = Vec::new();
    let mut roamers: Vec<i32> = Vec::new();
    for teammate in teammates.iter().take(count) {
        let pref = preferences.get(*teammate as usize).copied().unwrap_or(0);
        if (pref & 1) != 0 {
            defenders.push(*teammate);
        } else if (pref & 2) != 0 {
            attackers.push(*teammate);
        } else {
            roamers.push(*teammate);
        }
    }
    let mut next = 0usize;
    for teammate in defenders.into_iter().chain(roamers).chain(attackers) {
        if next < teammates.len() {
            teammates[next] = teammate;
            next += 1;
        }
    }
    next
}

/// `teamMates`: active same-team clients up to `maximum`.
pub fn team_mates(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
    maximum: i32,
) -> Vec<i32> {
    use crate::behavior::q3::ai_orders::{
        bot_same_team_context, game_atoi, info_value_for_key, TEAM_SPECTATOR,
    };
    let mut teammates: Vec<i32> = Vec::new();
    for i in 0..maximum.min(MAX_CLIENTS) {
        let info = context.client_info(i);
        if info.is_empty() {
            continue;
        }
        if info_value_for_key(&info, "n").is_empty() {
            continue;
        }
        if game_atoi(&info_value_for_key(&info, "t")) == TEAM_SPECTATOR {
            continue;
        }
        if bot_same_team_context(context, state, i) {
            teammates.push(i);
        }
    }
    teammates
}

/// `botValidTeamLeader` (context form).
pub fn bot_valid_team_leader_context(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) -> bool {
    if state.team_leader.is_empty() {
        return false;
    }
    let name = state.team_leader.clone();
    crate::behavior::q3::ai_orders::client_from_name(context, &name) != -1
}

/// `botNumTeamMates` (cached sv_maxclients).
pub fn bot_num_team_mates(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) -> i32 {
    if context.team.num_team_mates_max_clients == 0 {
        context.team.num_team_mates_max_clients = context.sv_maxclients();
    }
    let maximum = context.team.num_team_mates_max_clients;
    team_mates(context, state, maximum).len() as i32
}

/// `botSetTeamMateTaskPreference` + `botGetTeamMateTaskPreference`
/// (context forms).
pub fn bot_set_team_mate_task_preference(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    teammate: i32,
    preference: i32,
) {
    if teammate < 0 || teammate >= MAX_CLIENTS {
        return;
    }
    let name = crate::behavior::q3::ai_orders::client_name(context, teammate, 36);
    context
        .team
        .set_task_preference(teammate as usize, preference, &name);
}

pub fn bot_get_team_mate_task_preference(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    teammate: i32,
) -> i32 {
    if teammate < 0 || teammate >= MAX_CLIENTS {
        return 0;
    }
    let name = crate::behavior::q3::ai_orders::client_name(context, teammate, 36);
    context.team.get_task_preference(teammate as usize, &name)
}

/// `botSortTeamMatesByTaskPreference` (context form).
pub fn bot_sort_team_mates_by_task_preference(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    teammates: &mut [i32],
    count: usize,
) -> usize {
    let preferences: Vec<i32> = (0..MAX_CLIENTS)
        .map(|i| bot_get_team_mate_task_preference(context, i))
        .collect();
    sort_by_task_preference(teammates, count, &preferences)
}

#[cfg(test)]
mod tests;

use crate::behavior::q3::ai_chat::bot_initial_chat;
use crate::behavior::q3::ai_context::GameAiContext;
use crate::behavior::q3::ai_orders::client_name;
use crate::behavior::q3::ai_state::BotState;

pub const CHAT_DESTINATION_ALL: i32 = 0;
pub const CHAT_DESTINATION_TEAM: i32 = 1;
pub const CHAT_DESTINATION_TELL: i32 = 2;

fn element(teammates: &[i32], index: usize) -> i32 {
    teammates[index]
}

fn count_role(count: usize, fraction: f64, maximum: i32) -> usize {
    std::cmp::min((count as f64 * fraction + 0.5).trunc() as i32, maximum) as usize
}

fn aggressive(state: &BotState) -> bool {
    (state.ctf_strategy & crate::behavior::q3::ai_definitions::BotCtfStrategy::AGRESSIVE as i32)
        != 0
}

/// `botSayTeamOrderAlways`: console the message to self, or tell.
pub fn bot_say_team_order_always(context: &mut GameAiContext, state: &BotState, client: i32) {
    if state.client == client {
        let text = context
            .library
            .chat
            .get_chat_message(state.cs as usize, 256);
        let name = client_name(context, state.client, 36);
        let message = format!("\u{19}({}\u{19})\u{19}: {}", name, text);
        context.library.chat.queue_console_message(
            state.cs as usize,
            1,
            &crate::behavior::library::chat_data::ChatTextSource::Text(
                &message.chars().take(255).collect::<String>(),
            ),
        );
    } else {
        context
            .library
            .chat
            .enter_chat(state.cs as usize, client, CHAT_DESTINATION_TELL, None);
    }
}

/// `botSayTeamOrder`: missionpack only drains the buffer.
pub fn bot_say_team_order(context: &mut GameAiContext, state: &BotState, client: i32) {
    if state.product == "missionpack" {
        context
            .library
            .chat
            .get_chat_message(state.cs as usize, 256);
    } else {
        bot_say_team_order_always(context, state, client);
    }
}

/// `botSayVoiceTeamOrder`: voice confirmation of a team order.
pub fn bot_say_voice_team_order(
    context: &mut GameAiContext,
    state: &BotState,
    client: i32,
    voice: &str,
) {
    bot_voice_chat(context, state, client, voice);
}

/// `botVoiceChat`: missionpack vsay/vtell command.
pub fn bot_voice_chat(context: &mut GameAiContext, state: &BotState, client: i32, voice: &str) {
    if state.product == "missionpack" {
        let command = if client == -1 {
            format!("vsay_team {}", voice)
        } else {
            format!("vtell {} {}", client, voice)
        };
        context
            .library
            .actions
            .command(state.client as usize, &command);
    }
}

/// `botVoiceChatOnly`: missionpack vosay/votell command.
pub fn bot_voice_chat_only(
    context: &mut GameAiContext,
    state: &BotState,
    client: i32,
    voice: &str,
) {
    if state.product == "missionpack" {
        let command = if client == -1 {
            format!("vosay_team {}", voice)
        } else {
            format!("votell {} {}", client, voice)
        };
        context
            .library
            .actions
            .command(state.client as usize, &command);
    }
}

/// `sortedTeamMates` without a navigation host: task-preference
/// order only. The full TS order (base-travel sort, then
/// task-preference sort) is [`sorted_team_mates_hosted`]; this
/// host-free form is kept for callers without a nav host and
/// documents that it omits the travel-time half.
pub fn sorted_team_mates(context: &mut GameAiContext, state: &BotState) -> Vec<i32> {
    let mut teammates = team_mates(context, state, MAX_CLIENTS);
    if context.team.sort_team_mates_max_clients == 0 {
        context.team.sort_team_mates_max_clients = context.sv_maxclients();
    }
    let count = teammates.len();
    bot_sort_team_mates_by_task_preference(context, &mut teammates, count);
    teammates
}

/// `sortedTeamMates` full: base-travel sort via the nav host,
/// then task-preference sort (TS `sortedTeamMates`).
pub fn sorted_team_mates_hosted<H: crate::behavior::q3::ai_navigation::MovementHost>(
    host: &H,
    context: &mut GameAiContext,
    state: &BotState,
) -> Vec<i32> {
    let mut teammates: Vec<i32> = Vec::new();
    bot_sort_team_mates_by_base_travel_time(host, context, state, &mut teammates, MAX_CLIENTS * 4);
    let count = teammates.len();
    bot_sort_team_mates_by_task_preference(context, &mut teammates, count);
    teammates
}

/// `botCTFOrders` full-context form: computes `sortedTeamMates`
/// internally (TS takes only context+state).
pub fn bot_ctf_orders_full<H: crate::behavior::q3::ai_navigation::MovementHost>(
    host: &H,
    context: &mut GameAiContext,
    state: &BotState,
) {
    let teammates = sorted_team_mates_hosted(host, context, state);
    bot_ctf_orders(context, state, &teammates);
}

/// `bot1FCTFOrders` full-context form.
pub fn bot_1fctf_orders_full<H: crate::behavior::q3::ai_navigation::MovementHost>(
    host: &H,
    context: &mut GameAiContext,
    state: &BotState,
) {
    let teammates = sorted_team_mates_hosted(host, context, state);
    bot_1fctf_orders(context, state, &teammates);
}

/// `botObeliskOrders` full-context form.
pub fn bot_obelisk_orders_full<H: crate::behavior::q3::ai_navigation::MovementHost>(
    host: &H,
    context: &mut GameAiContext,
    state: &BotState,
) {
    let teammates = sorted_team_mates_hosted(host, context, state);
    bot_obelisk_orders(context, state, &teammates);
}

/// `botHarvesterOrders` full-context form.
pub fn bot_harvester_orders_full<H: crate::behavior::q3::ai_navigation::MovementHost>(
    host: &H,
    context: &mut GameAiContext,
    state: &BotState,
) {
    let teammates = sorted_team_mates_hosted(host, context, state);
    bot_harvester_orders(context, state, &teammates);
}

/// `issue`: initial chat + optional voice + team order.
#[allow(clippy::too_many_arguments)]
fn issue(
    context: &mut GameAiContext,
    state: &BotState,
    teammate: i32,
    chat: &str,
    voice: &str,
    voice_client: i32,
    voice_first: bool,
) {
    let name = client_name(context, teammate, 36);
    bot_initial_chat(context, state, chat, &[Some(&name), None]);
    if voice_first {
        bot_say_voice_team_order(context, state, voice_client, voice);
    }
    bot_say_team_order(context, state, teammate);
    if !voice_first {
        bot_say_voice_team_order(context, state, voice_client, voice);
    }
}

fn follow_carrier(
    context: &mut GameAiContext,
    state: &BotState,
    teammate: i32,
    carrier_name: &str,
) {
    let name = client_name(context, teammate, 36);
    if state.flag_carrier == state.client {
        bot_initial_chat(context, state, "cmd_accompanyme", &[Some(&name), None]);
        bot_say_voice_team_order(context, state, teammate, "followme");
    } else {
        bot_initial_chat(
            context,
            state,
            "cmd_accompany",
            &[Some(&name), Some(carrier_name), None],
        );
        bot_say_voice_team_order(context, state, teammate, "followflagcarrier");
    }
    bot_say_team_order(context, state, teammate);
}

/// `botCTFOrdersBothFlagsNotAtBase`.
pub fn bot_ctf_orders_both_flags_not_at_base(
    context: &mut GameAiContext,
    state: &BotState,
    teammates: &[i32],
) {
    let count = teammates.len();
    if state.num_teammates == 1 {
        return;
    }
    if state.num_teammates == 2 {
        let other = element(
            teammates,
            if element(teammates, 0) != state.flag_carrier {
                0
            } else {
                1
            },
        );
        issue(
            context,
            state,
            other,
            "cmd_getflag",
            "getflag",
            other,
            false,
        );
        return;
    }
    if state.num_teammates == 3 {
        let first = element(
            teammates,
            if element(teammates, 0) != state.flag_carrier {
                0
            } else {
                1
            },
        );
        if state.flag_carrier != -1 {
            let carrier_name = client_name(context, state.flag_carrier, 36);
            follow_carrier(context, state, first, &carrier_name);
        } else {
            issue(context, state, first, "cmd_getflag", "getflag", first, true);
        }
        let last = element(
            teammates,
            if element(teammates, 2) != state.flag_carrier {
                2
            } else {
                1
            },
        );
        issue(
            context,
            state,
            last,
            "cmd_getflag",
            "returnflag",
            last,
            false,
        );
        return;
    }
    let defenders = count_role(count, 0.4, 4);
    let attackers = count_role(count, 0.5, 5);
    let carrier_name = if state.flag_carrier == -1 {
        String::new()
    } else {
        client_name(context, state.flag_carrier, 36)
    };
    for i in 0..defenders {
        let teammate = element(teammates, i);
        if teammate == state.flag_carrier {
            continue;
        }
        if state.flag_carrier != -1 {
            follow_carrier(context, state, teammate, &carrier_name);
        } else {
            issue(
                context,
                state,
                teammate,
                "cmd_getflag",
                "getflag",
                teammate,
                true,
            );
        }
    }
    for i in 0..attackers {
        let teammate = element(teammates, count - i - 1);
        if teammate != state.flag_carrier {
            issue(
                context,
                state,
                teammate,
                "cmd_getflag",
                "returnflag",
                teammate,
                false,
            );
        }
    }
}

/// `botCTFOrdersFlagNotAtBase`.
pub fn bot_ctf_orders_flag_not_at_base(
    context: &mut GameAiContext,
    state: &BotState,
    teammates: &[i32],
) {
    let count = teammates.len();
    let attack = aggressive(state);
    if state.num_teammates == 1 {
        return;
    }
    if state.num_teammates == 2 {
        issue(
            context,
            state,
            element(teammates, 0),
            if attack {
                "cmd_getflag"
            } else {
                "cmd_defendbase"
            },
            "getflag",
            element(teammates, 0),
            false,
        );
        issue(
            context,
            state,
            element(teammates, 1),
            "cmd_getflag",
            "getflag",
            element(teammates, 1),
            false,
        );
        return;
    }
    if state.num_teammates == 3 {
        issue(
            context,
            state,
            element(teammates, 0),
            "cmd_defendbase",
            if attack { "getflag" } else { "defend" },
            element(teammates, 0),
            false,
        );
        issue(
            context,
            state,
            element(teammates, 1),
            "cmd_getflag",
            "getflag",
            element(teammates, 1),
            false,
        );
        issue(
            context,
            state,
            element(teammates, 2),
            "cmd_getflag",
            "getflag",
            element(teammates, 2),
            false,
        );
        return;
    }
    let defenders = count_role(
        count,
        if attack { 0.2 } else { 0.3 },
        if attack { 2 } else { 3 },
    );
    let attackers = count_role(count, 0.7, if attack { 7 } else { 6 });
    for i in 0..defenders {
        issue(
            context,
            state,
            element(teammates, i),
            "cmd_defendbase",
            "defend",
            element(teammates, i),
            false,
        );
    }
    for i in 0..attackers {
        let teammate = element(teammates, count - i - 1);
        let voice_client = if attack {
            teammate
        } else {
            element(teammates, 0)
        };
        issue(
            context,
            state,
            teammate,
            "cmd_getflag",
            "getflag",
            voice_client,
            false,
        );
    }
}

/// `botCTFOrdersEnemyFlagNotAtBase`.
pub fn bot_ctf_orders_enemy_flag_not_at_base(
    context: &mut GameAiContext,
    state: &BotState,
    teammates: &[i32],
) {
    let count = teammates.len();
    if count == 1 {
        return;
    }
    if count == 2 || count == 3 {
        let first = element(
            teammates,
            if element(teammates, 0) == state.flag_carrier {
                1
            } else {
                0
            },
        );
        issue(
            context,
            state,
            first,
            "cmd_defendbase",
            "defend",
            first,
            false,
        );
        if count == 3 {
            let other = element(
                teammates,
                if element(teammates, 2) != state.flag_carrier {
                    2
                } else {
                    1
                },
            );
            issue(
                context,
                state,
                other,
                "cmd_defendbase",
                "defend",
                other,
                false,
            );
        }
        return;
    }
    let defenders = count_role(count, 0.6, 6);
    let attackers = count_role(count, 0.3, 3);
    for i in 0..defenders {
        let teammate = element(teammates, i);
        if teammate != state.flag_carrier {
            issue(
                context,
                state,
                teammate,
                "cmd_defendbase",
                "defend",
                teammate,
                false,
            );
        }
    }
    let carrier_name = if state.flag_carrier == -1 {
        String::new()
    } else {
        client_name(context, state.flag_carrier, 36)
    };
    for i in 0..attackers {
        let teammate = element(teammates, count - i - 1);
        if teammate == state.flag_carrier {
            continue;
        }
        if state.flag_carrier != -1 {
            follow_carrier(context, state, teammate, &carrier_name);
        } else {
            issue(
                context,
                state,
                teammate,
                "cmd_getflag",
                "getflag",
                teammate,
                true,
            );
        }
    }
}

/// `botCTFOrdersBothFlagsAtBase`.
pub fn bot_ctf_orders_both_flags_at_base(
    context: &mut GameAiContext,
    state: &BotState,
    teammates: &[i32],
) {
    let count = teammates.len();
    let attack = aggressive(state);
    if count == 1 {
        return;
    }
    if count == 2 || count == 3 {
        issue(
            context,
            state,
            element(teammates, 0),
            "cmd_defendbase",
            "defend",
            element(teammates, 0),
            false,
        );
        if count == 3 {
            issue(
                context,
                state,
                element(teammates, 1),
                if attack {
                    "cmd_getflag"
                } else {
                    "cmd_defendbase"
                },
                if attack { "getflag" } else { "defend" },
                element(teammates, 1),
                false,
            );
        }
        let last = element(teammates, count - 1);
        issue(context, state, last, "cmd_getflag", "getflag", last, false);
        return;
    }
    let defenders = count_role(
        count,
        if attack { 0.4 } else { 0.5 },
        if attack { 4 } else { 5 },
    );
    let attackers = count_role(
        count,
        if attack { 0.5 } else { 0.4 },
        if attack { 5 } else { 4 },
    );
    for i in 0..defenders {
        issue(
            context,
            state,
            element(teammates, i),
            "cmd_defendbase",
            "defend",
            element(teammates, i),
            false,
        );
    }
    for i in 0..attackers {
        let teammate = element(teammates, count - i - 1);
        issue(
            context,
            state,
            teammate,
            "cmd_getflag",
            "getflag",
            teammate,
            false,
        );
    }
}

/// `botCTFOrders` (teammates-slice form; the full-context form
/// computes `sortedTeamMates`).
pub fn bot_ctf_orders(context: &mut GameAiContext, state: &BotState, teammates: &[i32]) {
    use crate::behavior::q3::ai_orders::{bot_team, TEAM_RED};
    let status = if bot_team(context, state) == TEAM_RED {
        state.red_flag_status * 2 + state.blue_flag_status
    } else {
        state.blue_flag_status * 2 + state.red_flag_status
    };
    match status {
        0 => bot_ctf_orders_both_flags_at_base(context, state, teammates),
        1 => bot_ctf_orders_enemy_flag_not_at_base(context, state, teammates),
        2 => bot_ctf_orders_flag_not_at_base(context, state, teammates),
        3 => bot_ctf_orders_both_flags_not_at_base(context, state, teammates),
        _ => {}
    }
}

/// `botCreateGroup` (teammates-slice form).
pub fn bot_create_group(
    context: &mut GameAiContext,
    state: &BotState,
    teammates: &[i32],
    group_size: i32,
) {
    let leader = element(teammates, 0);
    let leader_name = client_name(context, leader, 36);
    for i in 1..group_size {
        let teammate = element(teammates, i as usize);
        let name = client_name(context, teammate, 36);
        if leader == state.client {
            bot_initial_chat(context, state, "cmd_accompanyme", &[Some(&name), None]);
        } else {
            bot_initial_chat(
                context,
                state,
                "cmd_accompany",
                &[Some(&name), Some(&leader_name), None],
            );
        }
        bot_say_team_order_always(context, state, teammate);
    }
}

/// `botTeamOrders` (full context form).
pub fn bot_team_orders(context: &mut GameAiContext, state: &BotState) {
    if context.team.team_orders_max_clients == 0 {
        context.team.team_orders_max_clients = context.sv_maxclients();
    }
    let teammates = team_mates(context, state, context.team.team_orders_max_clients);
    let count = teammates.len();
    match count {
        1 | 2 => {}
        3 => bot_create_group(context, state, &teammates, 2),
        4 => {
            bot_create_group(context, state, &teammates, 2);
            bot_create_group(context, state, &teammates[2..], 2);
        }
        5 => {
            bot_create_group(context, state, &teammates, 2);
            bot_create_group(context, state, &teammates[2..], 3);
        }
        _ => {
            if count <= 10 {
                for i in 0..(count / 2) {
                    bot_create_group(context, state, &teammates[i * 2..], 2);
                }
            }
        }
    }
}

/// `bot1FCTFOrdersFlagAtCenter`.
pub fn bot_1fctf_orders_flag_at_center(
    context: &mut GameAiContext,
    state: &BotState,
    teammates: &[i32],
) {
    let count = teammates.len();
    let attack = aggressive(state);
    if count == 1 {
        return;
    }
    if count == 2 || count == 3 {
        issue(
            context,
            state,
            element(teammates, 0),
            "cmd_defendbase",
            "defend",
            element(teammates, 0),
            false,
        );
        if count == 3 {
            let voice = element(teammates, if attack { 1 } else { 0 });
            issue(
                context,
                state,
                element(teammates, 1),
                if attack {
                    "cmd_getflag"
                } else {
                    "cmd_defendbase"
                },
                if attack { "getflag" } else { "defend" },
                voice,
                false,
            );
        }
        let last = element(teammates, count - 1);
        issue(context, state, last, "cmd_getflag", "getflag", last, false);
        return;
    }
    let defenders = count_role(
        count,
        if attack { 0.3 } else { 0.5 },
        if attack { 3 } else { 5 },
    );
    let attackers = count_role(
        count,
        if attack { 0.6 } else { 0.4 },
        if attack { 6 } else { 4 },
    );
    for i in 0..defenders {
        issue(
            context,
            state,
            element(teammates, i),
            "cmd_defendbase",
            "defend",
            element(teammates, i),
            false,
        );
    }
    for i in 0..attackers {
        let teammate = element(teammates, count - i - 1);
        issue(
            context,
            state,
            teammate,
            "cmd_getflag",
            "getflag",
            teammate,
            false,
        );
    }
}

/// `bot1FCTFOrdersTeamHasFlag`.
pub fn bot_1fctf_orders_team_has_flag(
    context: &mut GameAiContext,
    state: &BotState,
    teammates: &[i32],
) {
    let count = teammates.len();
    let attack = aggressive(state);
    if count == 1 {
        return;
    }
    if count == 2 {
        let other = element(
            teammates,
            if element(teammates, 0) == state.flag_carrier {
                1
            } else {
                0
            },
        );
        issue(
            context,
            state,
            other,
            if attack {
                "cmd_defendbase"
            } else {
                "cmd_attackenemybase"
            },
            if attack { "defend" } else { "offense" },
            other,
            false,
        );
        return;
    }
    if count == 3 {
        let first = element(
            teammates,
            if element(teammates, 0) != state.flag_carrier {
                0
            } else {
                1
            },
        );
        issue(
            context,
            state,
            first,
            "cmd_defendbase",
            "defend",
            first,
            false,
        );
        let other = element(
            teammates,
            if element(teammates, 2) != state.flag_carrier {
                2
            } else {
                1
            },
        );
        if attack || state.flag_carrier != -1 {
            let carrier_name = client_name(context, state.flag_carrier, 36);
            follow_carrier(context, state, other, &carrier_name);
        } else {
            issue(context, state, other, "cmd_getflag", "getflag", other, true);
        }
        return;
    }
    let defenders = count_role(
        count,
        if attack { 0.2 } else { 0.3 },
        if attack { 2 } else { 3 },
    );
    let attackers = count_role(
        count,
        if attack { 0.8 } else { 0.7 },
        if attack { 8 } else { 7 },
    );
    for i in 0..defenders {
        let teammate = element(teammates, i);
        if teammate != state.flag_carrier {
            issue(
                context,
                state,
                teammate,
                "cmd_defendbase",
                "defend",
                teammate,
                false,
            );
        }
    }
    let carrier_name = if attack || state.flag_carrier != -1 {
        client_name(context, state.flag_carrier, 36)
    } else {
        String::new()
    };
    for i in 0..attackers {
        let teammate = element(teammates, count - i - 1);
        if teammate == state.flag_carrier {
            continue;
        }
        if attack || state.flag_carrier != -1 {
            follow_carrier(context, state, teammate, &carrier_name);
        } else {
            issue(
                context,
                state,
                teammate,
                "cmd_getflag",
                "getflag",
                teammate,
                false,
            );
        }
    }
}

/// `bot1FCTFOrdersEnemyHasFlag`.
pub fn bot_1fctf_orders_enemy_has_flag(
    context: &mut GameAiContext,
    state: &BotState,
    teammates: &[i32],
) {
    let count = teammates.len();
    let attack = aggressive(state);
    if count == 1 {
        return;
    }
    if count == 2 || count == 3 {
        issue(
            context,
            state,
            element(teammates, 0),
            "cmd_defendbase",
            "defend",
            element(teammates, 0),
            false,
        );
        issue(
            context,
            state,
            element(teammates, 1),
            "cmd_defendbase",
            "defend",
            element(teammates, 1),
            false,
        );
        if count == 3 {
            issue(
                context,
                state,
                element(teammates, 2),
                if attack {
                    "cmd_returnflag"
                } else {
                    "cmd_defendbase"
                },
                if attack { "getflag" } else { "defend" },
                element(teammates, 2),
                false,
            );
        }
        return;
    }
    let defenders = count_role(count, if attack { 0.7 } else { 0.8 }, 8);
    let attackers = count_role(count, if attack { 0.2 } else { 0.1 }, 2);
    for i in 0..defenders {
        issue(
            context,
            state,
            element(teammates, i),
            "cmd_defendbase",
            "defend",
            element(teammates, i),
            false,
        );
    }
    for i in 0..attackers {
        let teammate = element(teammates, count - i - 1);
        issue(
            context,
            state,
            teammate,
            "cmd_returnflag",
            "getflag",
            teammate,
            false,
        );
    }
}

/// `bot1FCTFOrdersEnemyDroppedFlag`.
pub fn bot_1fctf_orders_enemy_dropped_flag(
    context: &mut GameAiContext,
    state: &BotState,
    teammates: &[i32],
) {
    let count = teammates.len();
    let attack = aggressive(state);
    if count == 1 {
        return;
    }
    if count == 2 || count == 3 {
        issue(
            context,
            state,
            element(teammates, 0),
            "cmd_defendbase",
            "defend",
            element(teammates, 0),
            false,
        );
        if count == 3 {
            issue(
                context,
                state,
                element(teammates, 1),
                if attack {
                    "cmd_getflag"
                } else {
                    "cmd_defendbase"
                },
                if attack { "getflag" } else { "defend" },
                element(teammates, 1),
                false,
            );
        }
        let last = element(teammates, count - 1);
        issue(context, state, last, "cmd_getflag", "getflag", last, false);
        return;
    }
    let defenders = count_role(
        count,
        if attack { 0.3 } else { 0.5 },
        if attack { 3 } else { 5 },
    );
    let attackers = count_role(
        count,
        if attack { 0.6 } else { 0.4 },
        if attack { 6 } else { 4 },
    );
    for i in 0..defenders {
        issue(
            context,
            state,
            element(teammates, i),
            "cmd_defendbase",
            "defend",
            element(teammates, i),
            false,
        );
    }
    for i in 0..attackers {
        let teammate = element(teammates, count - i - 1);
        issue(
            context,
            state,
            teammate,
            "cmd_getflag",
            if attack { "defend" } else { "getflag" },
            teammate,
            false,
        );
    }
}

/// `bot1FCTFOrders` (teammates-slice form; full-context form
/// computes `sortedTeamMates`).
pub fn bot_1fctf_orders(context: &mut GameAiContext, state: &BotState, teammates: &[i32]) {
    match state.neutral_flag_status {
        0 => bot_1fctf_orders_flag_at_center(context, state, teammates),
        1 => bot_1fctf_orders_team_has_flag(context, state, teammates),
        2 => bot_1fctf_orders_enemy_has_flag(context, state, teammates),
        _ => bot_1fctf_orders_enemy_dropped_flag(context, state, teammates),
    }
}

fn obelisk_or_harvester_orders(
    context: &mut GameAiContext,
    state: &BotState,
    attack_command: &str,
    teammates: &[i32],
) {
    let count = teammates.len();
    let attack = aggressive(state);
    if count == 1 {
        return;
    }
    if count == 2 || count == 3 {
        issue(
            context,
            state,
            element(teammates, 0),
            "cmd_defendbase",
            "defend",
            element(teammates, 0),
            false,
        );
        if count == 3 {
            issue(
                context,
                state,
                element(teammates, 1),
                if attack {
                    attack_command
                } else {
                    "cmd_defendbase"
                },
                if attack { "offense" } else { "defend" },
                element(teammates, 1),
                false,
            );
        }
        let last = element(teammates, count - 1);
        issue(context, state, last, attack_command, "offense", last, false);
        return;
    }
    let defenders = count_role(
        count,
        if attack { 0.3 } else { 0.5 },
        if attack { 3 } else { 5 },
    );
    let attackers = count_role(
        count,
        if attack { 0.7 } else { 0.4 },
        if attack { 7 } else { 4 },
    );
    for i in 0..defenders {
        issue(
            context,
            state,
            element(teammates, i),
            "cmd_defendbase",
            "defend",
            element(teammates, i),
            false,
        );
    }
    for i in 0..attackers {
        let teammate = element(teammates, count - i - 1);
        issue(
            context,
            state,
            teammate,
            attack_command,
            "offense",
            teammate,
            false,
        );
    }
}

/// `botObeliskOrders` (teammates-slice form).
pub fn bot_obelisk_orders(context: &mut GameAiContext, state: &BotState, teammates: &[i32]) {
    obelisk_or_harvester_orders(context, state, "cmd_attackenemybase", teammates);
}

/// `botHarvesterOrders` (teammates-slice form).
pub fn bot_harvester_orders(context: &mut GameAiContext, state: &BotState, teammates: &[i32]) {
    obelisk_or_harvester_orders(context, state, "cmd_harvest", teammates);
}

/// `findHumanTeamLeader`: first human teammate. The TS
/// `entity.present && !entity.bot` probe is approximated with
/// brain-side data: a present CS_PLAYERS name with no inuse bot
/// state is a human; the world entity host (game-host.ts
/// `SourceBotGame`) provides the exact probe when wired.
/// The remembered-task restore uses the pure form; the hosted
/// form below uses the nav-aware restore.
pub fn find_human_team_leader(
    context: &mut GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) -> bool {
    for i in 0..MAX_CLIENTS {
        let info = context.client_info(i);
        if info.is_empty() {
            continue;
        }
        if crate::behavior::q3::ai_orders::info_value_for_key(&info, "n").is_empty() {
            continue;
        }
        if context.command.is_not_leader(i as usize) {
            continue;
        }
        if !crate::behavior::q3::ai_orders::bot_same_team_context(context, state, i) {
            continue;
        }
        let is_bot = context
            .states
            .get(i as usize)
            .is_some_and(|cell| cell.inuse);
        if is_bot {
            continue;
        }
        crate::behavior::q3::ai_orders::copy_client_name_to_team_leader(context, state, i);
        if !crate::behavior::q3::ai_orders::bot_set_last_ordered_task(context, state) {
            crate::behavior::q3::ai_voice::bot_voice_chat_defend(&*context, state, i);
        }
        return true;
    }
    false
}

/// `findHumanTeamLeader` with the nav-aware task restore.
pub fn find_human_team_leader_hosted<H: crate::behavior::q3::ai_navigation::MovementHost>(
    host: &H,
    context: &mut GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) -> bool {
    for i in 0..MAX_CLIENTS {
        let info = context.client_info(i);
        if info.is_empty() {
            continue;
        }
        if crate::behavior::q3::ai_orders::info_value_for_key(&info, "n").is_empty() {
            continue;
        }
        if context.command.is_not_leader(i as usize) {
            continue;
        }
        if !crate::behavior::q3::ai_orders::bot_same_team_context(context, state, i) {
            continue;
        }
        let is_bot = context
            .states
            .get(i as usize)
            .is_some_and(|cell| cell.inuse);
        if is_bot {
            continue;
        }
        crate::behavior::q3::ai_orders::copy_client_name_to_team_leader(context, state, i);
        if !crate::behavior::q3::ai_orders::bot_set_last_ordered_task_with_nav(host, context, state)
        {
            crate::behavior::q3::ai_voice::bot_voice_chat_defend(&*context, state, i);
        }
        return true;
    }
    false
}

/// `botTeamAI`: lone-brain team leadership orchestration.
/// Host-free form: CTF/1FCTF dispatch uses the task-sorted
/// mates; the full travel-sorted dispatch is
/// [`bot_team_ai_hosted`].
pub fn bot_team_ai(
    context: &mut GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    use crate::behavior::q3::ai_definitions::BotCtfStrategy;
    use crate::behavior::q3::ai_orders::{GT_1FCTF, GT_CTF, GT_TEAM};
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    if context.game_type() < GT_TEAM {
        return;
    }
    if !bot_valid_team_leader_context(context, state) && !find_human_team_leader(context, state) {
        if state.ask_team_leader_time == 0.0 && state.become_team_leader_time == 0.0 {
            if f(state.enter_game_time + 10.0) > context.time {
                state.ask_team_leader_time = f(f(context.time + 5.0) + f(context.random() * 10.0));
            } else {
                state.become_team_leader_time =
                    f(f(context.time + 5.0) + f(context.random() * 10.0));
            }
        }
        if state.ask_team_leader_time != 0.0 && state.ask_team_leader_time < context.time {
            crate::behavior::q3::ai_chat::bot_initial_chat(context, state, "whoisteamleader", &[]);
            context.library.chat.enter_chat(
                state.cs as usize,
                0,
                crate::behavior::q3::ai_decision::CHAT_TEAM,
                None,
            );
            state.ask_team_leader_time = 0.0;
            state.become_team_leader_time = f(f(context.time + 8.0) + f(context.random() * 10.0));
        }
        if state.become_team_leader_time != 0.0 && state.become_team_leader_time < context.time {
            crate::behavior::q3::ai_chat::bot_initial_chat(context, state, "iamteamleader", &[]);
            context.library.chat.enter_chat(
                state.cs as usize,
                0,
                crate::behavior::q3::ai_decision::CHAT_TEAM,
                None,
            );
            bot_say_voice_team_order(context, state, -1, "startleader");
            let name = crate::behavior::q3::ai_orders::client_name(context, state.client, 36);
            state.copy_team_leader_with_overflow(&name);
            state.become_team_leader_time = 0.0;
        }
        return;
    }
    state.ask_team_leader_time = 0.0;
    state.become_team_leader_time = 0.0;
    let own = crate::behavior::q3::ai_orders::client_name(context, state.client, 128);
    if own.to_lowercase() != state.team_leader.to_lowercase() {
        return;
    }
    let count = bot_num_team_mates(context, state);
    match context.game_type() {
        x if x == GT_TEAM => {
            if state.num_teammates != count || state.force_orders {
                state.team_give_orders_time = context.time;
                state.num_teammates = count;
                state.force_orders = false;
            }
            if state.team_give_orders_time != 0.0
                && state.team_give_orders_time < f(context.time - 5.0)
            {
                bot_team_orders(context, state);
                state.team_give_orders_time = f(context.time + 120.0);
            }
        }
        x if x == GT_CTF || x == GT_1FCTF => {
            if context.game_type() == GT_1FCTF && state.product != "missionpack" {
                return;
            }
            if state.num_teammates != count || state.flag_status_changed || state.force_orders {
                state.team_give_orders_time = context.time;
                state.num_teammates = count;
                state.flag_status_changed = false;
                state.force_orders = false;
            }
            if state.last_flag_capture_time < f(context.time - 240.0) {
                state.last_flag_capture_time = context.time;
                if context.random() < 0.4 {
                    state.ctf_strategy ^= BotCtfStrategy::AGRESSIVE as i32;
                    state.team_give_orders_time = context.time;
                }
            }
            let delay = if context.game_type() == GT_CTF {
                3.0
            } else {
                2.0
            };
            if state.team_give_orders_time != 0.0
                && state.team_give_orders_time < f(context.time - delay)
            {
                let teammates = sorted_team_mates(context, state);
                if context.game_type() == GT_CTF {
                    bot_ctf_orders(context, state, &teammates);
                } else {
                    bot_1fctf_orders(context, state, &teammates);
                }
                state.team_give_orders_time = 0.0;
            }
        }
        x if x == crate::behavior::q3::ai_orders::GT_OBELISK
            || x == crate::behavior::q3::ai_orders::GT_HARVESTER =>
        {
            if state.product == "missionpack" {
                if state.num_teammates != count || state.force_orders {
                    state.team_give_orders_time = context.time;
                    state.num_teammates = count;
                    state.force_orders = false;
                }
                if state.team_give_orders_time != 0.0
                    && state.team_give_orders_time < f(context.time - 5.0)
                {
                    let teammates = sorted_team_mates(context, state);
                    if context.game_type() == crate::behavior::q3::ai_orders::GT_OBELISK {
                        bot_obelisk_orders(context, state, &teammates);
                    } else {
                        bot_harvester_orders(context, state, &teammates);
                    }
                    state.team_give_orders_time = f(context.time + 30.0);
                }
            }
        }
        _ => {}
    }
}

/// `botTeamAI` with the navigation host: full travel-sorted
/// dispatch plus the nav-aware human-leader restore.
pub fn bot_team_ai_hosted<H: crate::behavior::q3::ai_navigation::MovementHost>(
    host: &H,
    context: &mut GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    use crate::behavior::q3::ai_definitions::BotCtfStrategy;
    use crate::behavior::q3::ai_orders::{GT_1FCTF, GT_CTF, GT_TEAM};
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    if context.game_type() < GT_TEAM {
        return;
    }
    if !bot_valid_team_leader_context(context, state)
        && !find_human_team_leader_hosted(host, context, state)
    {
        if state.ask_team_leader_time == 0.0 && state.become_team_leader_time == 0.0 {
            if f(state.enter_game_time + 10.0) > context.time {
                state.ask_team_leader_time = f(f(context.time + 5.0) + f(context.random() * 10.0));
            } else {
                state.become_team_leader_time =
                    f(f(context.time + 5.0) + f(context.random() * 10.0));
            }
        }
        if state.ask_team_leader_time != 0.0 && state.ask_team_leader_time < context.time {
            crate::behavior::q3::ai_chat::bot_initial_chat(context, state, "whoisteamleader", &[]);
            context.library.chat.enter_chat(
                state.cs as usize,
                0,
                crate::behavior::q3::ai_decision::CHAT_TEAM,
                None,
            );
            state.ask_team_leader_time = 0.0;
            state.become_team_leader_time = f(f(context.time + 8.0) + f(context.random() * 10.0));
        }
        if state.become_team_leader_time != 0.0 && state.become_team_leader_time < context.time {
            crate::behavior::q3::ai_chat::bot_initial_chat(context, state, "iamteamleader", &[]);
            context.library.chat.enter_chat(
                state.cs as usize,
                0,
                crate::behavior::q3::ai_decision::CHAT_TEAM,
                None,
            );
            bot_say_voice_team_order(context, state, -1, "startleader");
            let name = crate::behavior::q3::ai_orders::client_name(context, state.client, 36);
            state.copy_team_leader_with_overflow(&name);
            state.become_team_leader_time = 0.0;
        }
        return;
    }
    state.ask_team_leader_time = 0.0;
    state.become_team_leader_time = 0.0;
    let own = crate::behavior::q3::ai_orders::client_name(context, state.client, 128);
    if own.to_lowercase() != state.team_leader.to_lowercase() {
        return;
    }
    let count = bot_num_team_mates(context, state);
    match context.game_type() {
        x if x == GT_TEAM => {
            if state.num_teammates != count || state.force_orders {
                state.team_give_orders_time = context.time;
                state.num_teammates = count;
                state.force_orders = false;
            }
            if state.team_give_orders_time != 0.0
                && state.team_give_orders_time < f(context.time - 5.0)
            {
                bot_team_orders(context, state);
                state.team_give_orders_time = f(context.time + 120.0);
            }
        }
        x if x == GT_CTF || x == GT_1FCTF => {
            if context.game_type() == GT_1FCTF && state.product != "missionpack" {
                return;
            }
            if state.num_teammates != count || state.flag_status_changed || state.force_orders {
                state.team_give_orders_time = context.time;
                state.num_teammates = count;
                state.flag_status_changed = false;
                state.force_orders = false;
            }
            if state.last_flag_capture_time < f(context.time - 240.0) {
                state.last_flag_capture_time = context.time;
                if context.random() < 0.4 {
                    state.ctf_strategy ^= BotCtfStrategy::AGRESSIVE as i32;
                    state.team_give_orders_time = context.time;
                }
            }
            let delay = if context.game_type() == GT_CTF {
                3.0
            } else {
                2.0
            };
            if state.team_give_orders_time != 0.0
                && state.team_give_orders_time < f(context.time - delay)
            {
                if context.game_type() == GT_CTF {
                    bot_ctf_orders_full(host, context, state);
                } else {
                    bot_1fctf_orders_full(host, context, state);
                }
                state.team_give_orders_time = 0.0;
            }
        }
        x if x == crate::behavior::q3::ai_orders::GT_OBELISK
            || x == crate::behavior::q3::ai_orders::GT_HARVESTER =>
        {
            if state.product == "missionpack" {
                if state.num_teammates != count || state.force_orders {
                    state.team_give_orders_time = context.time;
                    state.num_teammates = count;
                    state.force_orders = false;
                }
                if state.team_give_orders_time != 0.0
                    && state.team_give_orders_time < f(context.time - 5.0)
                {
                    if context.game_type() == crate::behavior::q3::ai_orders::GT_OBELISK {
                        bot_obelisk_orders_full(host, context, state);
                    } else {
                        bot_harvester_orders_full(host, context, state);
                    }
                    state.team_give_orders_time = f(context.time + 30.0);
                }
            }
        }
        _ => {}
    }
}

/// `botClientTravelTimeToGoal`: nav travel-time estimate for a
/// client (origins from entity observations; area via host).
pub fn bot_client_travel_time_to_goal<H: crate::behavior::q3::ai_navigation::MovementHost>(
    host: &H,
    context: &GameAiContext,
    client: i32,
    goal_area: i32,
) -> i32 {
    let info = context.observations.info(client);
    let area = crate::behavior::q3::ai_navigation::bot_point_area_num(host, info.origin);
    if area == 0 {
        return 1;
    }
    // MovementHost::travel_time resolves the area from the
    // state; for a client origin we synthesize a probe state.
    let mut probe = crate::behavior::q3::ai_state::BotState::new();
    probe.origin = info.origin;
    host.travel_time(
        &probe,
        goal_area,
        crate::behavior::q3::ai_navigation::TRAVEL_FLAGS_DEFAULT,
    )
}

/// `botSortTeamMatesByBaseTravelTime`: insertion-sort teammates
/// by base travel time into `teammates`, capped at `maximum`.
pub fn bot_sort_team_mates_by_base_travel_time<
    H: crate::behavior::q3::ai_navigation::MovementHost,
>(
    host: &H,
    context: &mut GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
    teammates: &mut Vec<i32>,
    maximum: i32,
) -> i32 {
    use crate::behavior::q3::ai_orders::{GT_1FCTF, GT_CTF, TEAM_RED};
    let red = crate::behavior::q3::ai_orders::bot_team(context, state) == TEAM_RED;
    let goal_area = if context.game_type() == GT_CTF || context.game_type() == GT_1FCTF {
        if red {
            context.deathmatch.ctf_red_flag.area
        } else {
            context.deathmatch.ctf_blue_flag.area
        }
    } else {
        if red {
            context.deathmatch.red_obelisk.area
        } else {
            context.deathmatch.blue_obelisk.area
        }
    };
    if state.product != "missionpack"
        && context.game_type() != GT_CTF
        && context.game_type() != GT_1FCTF
    {
        panic!("BotSortTeamMatesByBaseTravelTime has no source base goal in this base-game mode");
    }
    if context.team.sort_team_mates_max_clients == 0 {
        context.team.sort_team_mates_max_clients = context.sv_maxclients();
    }
    let maximum_clients = context.team.sort_team_mates_max_clients;
    let mut times: Vec<i32> = Vec::new();
    let mut count = 0usize;
    for client in team_mates(context, state, maximum_clients) {
        let time = bot_client_travel_time_to_goal(host, context, client, goal_area);
        let mut at = 0usize;
        while at < times.len() && time >= times[at] {
            at += 1;
        }
        times.insert(at, time);
        teammates.insert(at, client);
        count += 1;
        if count as i32 >= maximum {
            break;
        }
    }
    count as i32
}

#[cfg(test)]
mod hosted_tests {
    use super::*;

    #[test]
    fn sorted_mates_applies_task_order() {
        use crate::behavior::q3::ai_context::GameAiContext;
        use crate::behavior::q3::ai_state::BotState;
        let mut context = GameAiContext::new();
        context.cvar("sv_maxclients").integer_value = 4;
        context.deathmatch.gametype = 3;
        context
            .configstrings
            .insert(544, "\\n\\A\\t\\1\\".to_string());
        context
            .configstrings
            .insert(545, "\\n\\B\\t\\1\\".to_string());
        let mut state = BotState::new();
        state.client = 0;
        // Mark client 1 as defender preference; client 0 roams.
        bot_set_team_mate_task_preference(&mut context, 1, 1);
        let mates = sorted_team_mates(&mut context, &state);
        // Defender (1) sorts ahead of the roamer (0).
        assert_eq!(mates, vec![1, 0]);
    }

    #[test]
    fn human_leader_scan_finds_first_human() {
        use crate::behavior::q3::ai_context::GameAiContext;
        use crate::behavior::q3::ai_state::BotState;
        let mut context = GameAiContext::new();
        context.cvar("sv_maxclients").integer_value = 4;
        context.deathmatch.gametype = 3;
        // Bot at 0, human at 1 (no inuse state), bot at 2.
        context
            .configstrings
            .insert(544, "\\n\\Bot\\t\\1\\".to_string());
        context
            .configstrings
            .insert(545, "\\n\\Human\\t\\1\\".to_string());
        context
            .configstrings
            .insert(546, "\\n\\Bot2\\t\\2\\".to_string());
        let bot = context.states.acquire(0);
        bot.inuse = true;
        bot.client = 0;
        bot.product = "baseq3".to_string();
        let bot = context.states.acquire(2);
        bot.inuse = true;
        bot.client = 2;
        let mut state = BotState::new();
        state.client = 0;
        state.team_leader = String::new();
        state.product = "baseq3".to_string();
        assert!(find_human_team_leader(&mut context, &mut state));
        assert_eq!(state.team_leader, "Human");
        // notLeader excludes the only human.
        context.command.set_not_leader(1, true);
        let mut state = BotState::new();
        state.client = 0;
        state.team_leader = String::new();
        state.product = "baseq3".to_string();
        assert!(!find_human_team_leader(&mut context, &mut state));
    }
}

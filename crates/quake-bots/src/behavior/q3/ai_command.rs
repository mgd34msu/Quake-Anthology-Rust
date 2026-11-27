// SPDX-License-Identifier: GPL-2.0-or-later
//! Command helpers. Port of `bots/behavior/q3/ai-command.ts` (pure
//! command id helpers; full `bot*Command` dispatch remains staged).

use std::collections::HashMap;

pub const MAX_COMMANDS: usize = 256;
pub const MAX_CLIENTS: i32 = 64;

pub struct GameAiCommandState {
    pub not_leader: Vec<bool>,
    pub max_clients: HashMap<String, i32>,
}

pub fn num_players_on_same_team(
    maximum: usize,
    config_nonempty: &[bool],
    mut same_team: impl FnMut(i32) -> bool,
) -> i32 {
    let mut count = 0i32;
    for client in 0..maximum {
        let nonempty = config_nonempty.get(client).copied().unwrap_or(false);
        if nonempty && same_team((client + 1) as i32) {
            count += 1;
        }
    }
    count
}

impl GameAiCommandState {
    pub fn new() -> Self {
        GameAiCommandState {
            not_leader: vec![false; MAX_CLIENTS as usize],
            max_clients: HashMap::new(),
        }
    }
    pub fn set_not_leader(&mut self, client: usize, value: bool) {
        if let Some(slot) = self.not_leader.get_mut(client) {
            *slot = value;
        }
    }
    pub fn is_not_leader(&self, client: usize) -> bool {
        self.not_leader.get(client).copied().unwrap_or(false)
    }
    pub fn cached_max_clients(&mut self, name: &str, sv_maxclients: Option<i32>) -> i32 {
        let cached = self.max_clients.get(name).copied();
        match cached {
            Some(v) if v != 0 => std::cmp::min(v, MAX_CLIENTS),
            _ => {
                let v = sv_maxclients.unwrap_or(0);
                self.max_clients.insert(name.to_string(), v);
                std::cmp::min(v, MAX_CLIENTS)
            }
        }
    }
}

pub fn command_id(name: &str) -> Option<usize> {
    ["kill", "help", "join", "quit"]
        .iter()
        .position(|&n| n == name)
}

use crate::behavior::library::chat::ChatMatch;
use crate::behavior::q3::ai_context::GameAiContext;
use crate::behavior::q3::ai_definitions::{
    BotMatchContext, BotMatchSubtype, BotMatchVariable, BotMessage,
};
use crate::behavior::q3::ai_state::BotState;

fn variable(context: &mut GameAiContext, match_: &ChatMatch, index: i32) -> String {
    context
        .library
        .chat
        .match_variable(match_, index as usize, 256)
}

/// `numPlayersOnSameTeam` (context form).
pub fn num_players_on_same_team_context(context: &mut GameAiContext, state: &BotState) -> i32 {
    if context
        .command
        .max_clients
        .get("NumPlayersOnSameTeam")
        .copied()
        .unwrap_or(0)
        == 0
    {
        let v = context.sv_maxclients();
        context
            .command
            .max_clients
            .insert("NumPlayersOnSameTeam".to_string(), v);
    }
    let maximum = context
        .command
        .max_clients
        .get("NumPlayersOnSameTeam")
        .copied()
        .unwrap_or(0) as usize;
    let mut count = 0i32;
    for client in 0..maximum {
        let nonempty = context
            .configstrings
            .get(&(crate::behavior::q3::ai_team::CS_PLAYERS as usize + client))
            .map(|s| !s.is_empty())
            .unwrap_or(false);
        if nonempty
            && crate::behavior::q3::ai_orders::bot_same_team_context(
                context,
                state,
                client as i32 + 1,
            )
        {
            count += 1;
        }
    }
    count
}

/// `botAddressedToBot`: the match names this bot (or everyone),
/// directly or through a chat-tell.
pub fn bot_addressed_to_bot(
    context: &mut GameAiContext,
    state: &BotState,
    match_: &ChatMatch,
) -> bool {
    let name = variable(context, match_, BotMatchVariable::NETNAME);
    if crate::behavior::q3::ai_orders::client_on_same_team_from_name(context, state, &name) < 0 {
        return false;
    }
    if (match_.subtype & BotMatchSubtype::ADDRESSED) != 0 {
        let mut addressed = variable(context, match_, BotMatchVariable::ADDRESSEE);
        let bot_name = crate::behavior::q3::ai_orders::client_name(context, state.client, 128);
        while let Some(addressee) = context
            .library
            .chat
            .find_match(&addressed, BotMatchContext::ADDRESSEE as u32)
        {
            if addressee.type_ == BotMessage::EVERYONE as i32 {
                return true;
            }
            let teammate = variable(context, &addressee, BotMatchVariable::TEAMMATE);
            if !teammate.is_empty()
                && (crate::behavior::library::chat::string_contains(
                    Some(&bot_name),
                    Some(&teammate),
                    false,
                ) >= 0
                    || crate::behavior::library::chat::string_contains(
                        Some(&state.subteam),
                        Some(&teammate),
                        false,
                    ) >= 0)
            {
                return true;
            }
            if addressee.type_ != BotMessage::MULTIPLENAMES as i32 {
                break;
            }
            addressed = variable(context, &addressee, BotMatchVariable::MORE);
        }
        return false;
    }
    let tell = context
        .library
        .chat
        .find_match(&match_.text.clone(), BotMatchContext::REPLYCHAT as u32);
    let is_tell = tell
        .as_ref()
        .map(|t| t.type_ == BotMessage::CHATTELL as i32)
        .unwrap_or(false);
    if !is_tell
        && context.random() > 1.0 / (num_players_on_same_team_context(context, state) - 1) as f64
    {
        return false;
    }
    true
}

use crate::behavior::q3::ai_chat::bot_initial_chat;
use crate::behavior::q3::ai_definitions::BotLongTermGoal;
use crate::behavior::q3::ai_orders::{
    client_from_name, client_name, copy_client_name_to_team_leader, easy_client_name,
    find_client_by_name, GT_TEAM,
};
use crate::behavior::q3::ai_team::{CHAT_DESTINATION_TEAM, CHAT_DESTINATION_TELL};

fn gate(context: &mut GameAiContext, state: &BotState, match_: &ChatMatch) -> bool {
    context.game_type() >= GT_TEAM && bot_addressed_to_bot(context, state, match_)
}

pub fn bot_match_join_subteam(
    context: &mut GameAiContext,
    state: &mut BotState,
    match_: &ChatMatch,
) {
    if !gate(context, state, match_) {
        return;
    }
    let team = variable(context, match_, BotMatchVariable::TEAMNAME);
    state.copy_subteam(&team);
    let name = variable(context, match_, BotMatchVariable::NETNAME);
    bot_initial_chat(context, state, "joinedteam", &[Some(&team)]);
    let client = client_from_name(context, &name);
    context
        .library
        .chat
        .enter_chat(state.cs as usize, client, CHAT_DESTINATION_TELL, None);
}

pub fn bot_match_leave_subteam(
    context: &mut GameAiContext,
    state: &mut BotState,
    match_: &ChatMatch,
) {
    if !gate(context, state, match_) {
        return;
    }
    if !state.subteam.is_empty() {
        let team = state.subteam.clone();
        bot_initial_chat(context, state, "leftteam", &[Some(&team)]);
        let name = variable(context, match_, BotMatchVariable::NETNAME);
        let client = client_from_name(context, &name);
        context
            .library
            .chat
            .enter_chat(state.cs as usize, client, CHAT_DESTINATION_TELL, None);
    }
    state.clear_subteam();
}

pub fn bot_match_which_team(context: &mut GameAiContext, state: &BotState, match_: &ChatMatch) {
    if !gate(context, state, match_) {
        return;
    }
    if !state.subteam.is_empty() {
        let team = state.subteam.clone();
        bot_initial_chat(context, state, "inteam", &[Some(&team)]);
    } else {
        bot_initial_chat(context, state, "noteam", &[]);
    }
    context
        .library
        .chat
        .enter_chat(state.cs as usize, state.client, CHAT_DESTINATION_TEAM, None);
}

pub fn bot_match_formation_space(
    context: &mut GameAiContext,
    state: &mut BotState,
    match_: &ChatMatch,
) {
    if !gate(context, state, match_) {
        return;
    }
    let value =
        quake_core::game_numeric::game_atof(&variable(context, match_, BotMatchVariable::NUMBER));
    let mut space = if (match_.subtype & BotMatchSubtype::FEET) != 0 {
        0.3048 * 32.0 * value
    } else {
        32.0 * value
    };
    if space < 48.0 || space > 500.0 {
        space = 100.0;
    }
    state.formation_dist = space;
}

pub fn bot_match_dismiss(context: &mut GameAiContext, state: &mut BotState, match_: &ChatMatch) {
    if !gate(context, state, match_) {
        return;
    }
    let name = variable(context, match_, BotMatchVariable::NETNAME);
    let client = client_from_name(context, &name);
    state.decisionmaker = client;
    state.ltg_type = 0;
    state.lead_time = 0.0;
    state.last_goal_ltg_type = 0;
    bot_initial_chat(context, state, "dismissed", &[]);
    context
        .library
        .chat
        .enter_chat(state.cs as usize, client, CHAT_DESTINATION_TELL, None);
}

pub fn bot_match_suicide(context: &mut GameAiContext, state: &BotState, match_: &ChatMatch) {
    if !gate(context, state, match_) {
        return;
    }
    context
        .library
        .actions
        .command(state.client as usize, "kill");
    let name = variable(context, match_, BotMatchVariable::NETNAME);
    let client = client_from_name(context, &name);
    crate::behavior::q3::ai_team::bot_voice_chat(context, state, client, "taunt");
    context.library.actions.action(
        state.client as usize,
        crate::behavior::library::actions::flags::AFFIRMATIVE,
    );
}

pub fn bot_match_start_team_leadership(
    context: &mut GameAiContext,
    state: &mut BotState,
    match_: &ChatMatch,
) {
    if context.game_type() < GT_TEAM {
        return;
    }
    if (match_.subtype & BotMatchSubtype::I) != 0 {
        let name = variable(context, match_, BotMatchVariable::NETNAME);
        state.copy_team_leader_with_overflow(&name);
    } else {
        let teammate = variable(context, match_, BotMatchVariable::TEAMMATE);
        let client = find_client_by_name(context, &teammate);
        if client >= 0 {
            copy_client_name_to_team_leader(context, state, client);
        }
    }
}

pub fn bot_match_stop_team_leadership(
    context: &mut GameAiContext,
    state: &mut BotState,
    match_: &ChatMatch,
) {
    if context.game_type() < GT_TEAM {
        return;
    }
    let teammate = variable(context, match_, BotMatchVariable::TEAMMATE);
    let name = if (match_.subtype & BotMatchSubtype::I) != 0 {
        variable(context, match_, BotMatchVariable::NETNAME)
    } else {
        teammate
    };
    let client = find_client_by_name(context, &name);
    if client >= 0
        && crate::behavior::q3::ai_voice::folded(&state.team_leader.clone())
            == crate::behavior::q3::ai_voice::folded(&client_name(context, client, 256))
    {
        state.clear_team_leader();
        if client as usize >= context.command.not_leader.len() {
            panic!("BotMatch_StopTeamLeadership: client outside notLeader array");
        }
        context.command.not_leader[client as usize] = true;
    }
}

pub fn bot_match_who_is_team_leader(
    context: &mut GameAiContext,
    state: &BotState,
    match_: &ChatMatch,
) {
    let _ = match_;
    if context.game_type() >= GT_TEAM
        && crate::behavior::q3::ai_voice::folded(&client_name(context, state.client, 256))
            == crate::behavior::q3::ai_voice::folded(&state.team_leader.clone())
    {
        context
            .library
            .actions
            .say_team(state.client as usize, "I'm the team leader\n");
    }
}

pub fn bot_match_what_are_you_doing(
    context: &mut GameAiContext,
    state: &BotState,
    match_: &ChatMatch,
) {
    if !bot_addressed_to_bot(context, state, match_) {
        return;
    }
    let missionpack = state.product == "missionpack";
    let goal_name = context.library.goals.goal_name(state.team_goal.number);
    let goal_name = &goal_name[..goal_name.len().min(255)];
    match state.ltg_type {
        x if x == BotLongTermGoal::TEAMHELP as i32 => {
            let name = easy_client_name(context, state.teammate, 256);
            bot_initial_chat(context, state, "helping", &[Some(&name)]);
        }
        x if x == BotLongTermGoal::TEAMACCOMPANY as i32 => {
            let name = easy_client_name(context, state.teammate, 256);
            bot_initial_chat(context, state, "accompanying", &[Some(&name)]);
        }
        x if x == BotLongTermGoal::DEFENDKEYAREA as i32 => {
            bot_initial_chat(context, state, "defending", &[Some(goal_name)]);
        }
        x if x == BotLongTermGoal::GETITEM as i32 => {
            bot_initial_chat(context, state, "gettingitem", &[Some(goal_name)]);
        }
        x if x == BotLongTermGoal::KILL as i32 => {
            let name = client_name(context, state.team_goal.entity, 256);
            bot_initial_chat(context, state, "killing", &[Some(&name)]);
        }
        x if x == BotLongTermGoal::CAMP as i32 || x == BotLongTermGoal::CAMPORDER as i32 => {
            bot_initial_chat(context, state, "camping", &[]);
        }
        x if x == BotLongTermGoal::PATROL as i32 => {
            bot_initial_chat(context, state, "patrolling", &[]);
        }
        x if x == BotLongTermGoal::GETFLAG as i32 => {
            bot_initial_chat(context, state, "capturingflag", &[]);
        }
        x if x == BotLongTermGoal::RUSHBASE as i32 => {
            bot_initial_chat(context, state, "rushingbase", &[]);
        }
        x if x == BotLongTermGoal::RETURNFLAG as i32 => {
            bot_initial_chat(context, state, "returningflag", &[]);
        }
        x if x == BotLongTermGoal::ATTACKENEMYBASE as i32 => {
            bot_initial_chat(
                context,
                state,
                if missionpack {
                    "attackingenemybase"
                } else {
                    "roaming"
                },
                &[],
            );
        }
        x if x == BotLongTermGoal::HARVEST as i32 => {
            bot_initial_chat(
                context,
                state,
                if missionpack { "harvesting" } else { "roaming" },
                &[],
            );
        }
        _ => {
            bot_initial_chat(context, state, "roaming", &[]);
        }
    }
    let name = variable(context, match_, BotMatchVariable::NETNAME);
    let client = client_from_name(context, &name);
    context
        .library
        .chat
        .enter_chat(state.cs as usize, client, CHAT_DESTINATION_TELL, None);
}

/// `botMatchWhatIsMyCommand`: a leader asking for orders gets
/// forceOrders set, so the next decision pass re-issues them.
pub fn bot_match_what_is_my_command(
    context: &mut GameAiContext,
    state: &mut BotState,
    match_: &ChatMatch,
) {
    let _ = match_;
    if crate::behavior::q3::ai_voice::folded(&client_name(context, state.client, 36))
        == crate::behavior::q3::ai_voice::folded(&state.team_leader.clone())
    {
        state.force_orders = true;
    }
}

/// `botGetTime`: parse the chat-match time reference into an
/// absolute time (fround once at the end, matching the source).
pub fn bot_get_time(context: &mut GameAiContext, match_: &ChatMatch) -> f64 {
    if (match_.subtype & BotMatchSubtype::TIME) == 0 {
        return 0.0;
    }
    let text = variable(context, match_, BotMatchVariable::TIME);
    let Some(time_match) = context
        .library
        .chat
        .find_match(&text, BotMatchContext::TIME as u32)
    else {
        return 0.0;
    };
    let duration: f64 = if time_match.type_ == BotMessage::FOREVER as i32 {
        99999999.0
    } else if time_match.type_ == BotMessage::FORAWHILE as i32 {
        600.0
    } else if time_match.type_ == BotMessage::FORALONGTIME as i32 {
        1800.0
    } else {
        let text = variable(context, &time_match, BotMatchVariable::TIME);
        if time_match.type_ == BotMessage::MINUTES as i32 {
            quake_core::game_numeric::game_atof(&text) * 60.0
        } else if time_match.type_ == BotMessage::SECONDS as i32 {
            quake_core::game_numeric::game_atof(&text)
        } else {
            0.0
        }
    };
    if duration > 0.0 {
        (context.time + duration) as f32 as f64
    } else {
        0.0
    }
}

fn ordered(_context: &mut GameAiContext, state: &mut BotState, client: i32, now: f64, delay: f64) {
    state.decisionmaker = client;
    state.ordered = true;
    state.order_time = now as f32 as f64;
    state.team_message_time = (now + 2.0 * delay) as f32 as f64;
}

/// `botMatchTaskPreference`: leader assigns defender/attacker/roamer.
pub fn bot_match_task_preference(
    context: &mut GameAiContext,
    state: &mut BotState,
    match_: &ChatMatch,
) {
    let own = crate::behavior::q3::ai_voice::folded(&client_name(context, state.client, 36));
    let leader = crate::behavior::q3::ai_voice::folded(&state.team_leader.clone());
    if own != leader {
        return;
    }
    let name = variable(context, match_, BotMatchVariable::NETNAME);
    let teammate = client_from_name(context, &name);
    if teammate < 0 {
        return;
    }
    let mut preference =
        crate::behavior::q3::ai_team::bot_get_team_mate_task_preference(context, teammate);
    const DEFENDER: i32 = 1;
    const ATTACKER: i32 = 2;
    if match_.subtype == BotMatchSubtype::DEFENDER {
        preference = (preference & !ATTACKER) | DEFENDER;
    } else if match_.subtype == BotMatchSubtype::ATTACKER {
        preference = (preference & !DEFENDER) | ATTACKER;
    } else if match_.subtype == BotMatchSubtype::ROAMER {
        preference &= !(ATTACKER | DEFENDER);
    }
    crate::behavior::q3::ai_team::bot_set_team_mate_task_preference(context, teammate, preference);
    let easy = easy_client_name(context, teammate, 256);
    bot_initial_chat(context, state, "keepinmind", &[Some(&easy), None]);
    context
        .library
        .chat
        .enter_chat(state.cs as usize, teammate, CHAT_DESTINATION_TELL, None);
    crate::behavior::q3::ai_voice::bot_voice_chat_only(context, state, teammate, "yes");
    context.library.actions.action(
        state.client as usize,
        crate::behavior::library::actions::flags::AFFIRMATIVE,
    );
}

/// `botGPSToPosition`: parse `x y z` from text. The per-coordinate
/// `print` calls need the engine print route (staged); only the
/// value column is returned.
pub fn bot_gps_to_position(text: &str) -> quake_contracts::math::Vec3 {
    let bytes: Vec<char> = text.chars().collect();
    let mut offset = 0usize;
    let mut coordinate = || -> f32 {
        while offset < bytes.len() && bytes[offset] == ' ' {
            offset += 1;
        }
        let sign = if offset < bytes.len() && bytes[offset] == '-' {
            -1i32
        } else {
            1i32
        };
        if sign == -1 {
            offset += 1;
        }
        let mut number: i32 = 0;
        while offset < bytes.len() && bytes[offset] >= '0' && bytes[offset] <= '9' {
            number = number
                .wrapping_mul(10)
                .wrapping_add(bytes[offset] as i32 - '0' as i32);
            offset += 1;
        }
        (sign.wrapping_mul(number)) as f32
    };
    quake_contracts::math::Vec3 {
        x: coordinate(),
        y: coordinate(),
        z: coordinate(),
    }
}

/// `botMatchCTF`: flag status updates from chat matches.
pub fn bot_match_ctf(context: &mut GameAiContext, state: &mut BotState, match_: &ChatMatch) {
    use crate::behavior::q3::ai_orders::{bot_team, GT_CTF, TEAM_BLUE, TEAM_RED};
    let gametype = context.game_type();
    let netname = variable(context, match_, BotMatchVariable::NETNAME);
    if gametype == GT_CTF {
        let flag =
            context
                .library
                .chat
                .match_variable(match_, BotMatchVariable::FLAG as usize, 128);
        if (match_.subtype & BotMatchSubtype::GOTFLAG) != 0 {
            if crate::behavior::q3::ai_voice::folded(&flag) == "red" {
                state.red_flag_status = 1;
                if bot_team(context, state) == TEAM_BLUE {
                    state.flag_carrier = client_from_name(context, &netname);
                }
            } else {
                state.blue_flag_status = 1;
                if bot_team(context, state) == TEAM_RED {
                    state.flag_carrier = client_from_name(context, &netname);
                }
            }
            state.flag_status_changed = true;
            state.last_flag_capture_time = context.time as f32 as f64;
        } else if (match_.subtype & BotMatchSubtype::CAPTUREDFLAG) != 0 {
            state.red_flag_status = 0;
            state.blue_flag_status = 0;
            state.flag_carrier = 0;
            state.flag_status_changed = true;
        } else if (match_.subtype & BotMatchSubtype::RETURNEDFLAG) != 0 {
            if crate::behavior::q3::ai_voice::folded(&flag) == "red" {
                state.red_flag_status = 0;
            } else {
                state.blue_flag_status = 0;
            }
            state.flag_status_changed = true;
        }
    } else if state.product == "missionpack"
        && gametype == crate::behavior::q3::ai_orders::GT_1FCTF
        && (match_.subtype & BotMatchSubtype::ONEFLAG_CTF_GOTFLAG) != 0
    {
        state.flag_carrier = client_from_name(context, &netname);
    }
}

/// `botMatchEnterGame`: new player name clears its not-leader flag.
pub fn bot_match_enter_game(context: &mut GameAiContext, match_: &ChatMatch) {
    let name = variable(context, match_, BotMatchVariable::NETNAME);
    let client = crate::behavior::q3::ai_orders::find_client_by_name(context, &name);
    if client >= 0 {
        context.command.set_not_leader(client as usize, false);
    }
}

/// `botMatchNewLeader`: a same-team named player becomes leader.
pub fn bot_match_new_leader(context: &mut GameAiContext, state: &mut BotState, match_: &ChatMatch) {
    let name = variable(context, match_, BotMatchVariable::NETNAME);
    let client = crate::behavior::q3::ai_orders::find_client_by_name(context, &name);
    if !crate::behavior::q3::ai_orders::bot_same_team_context(context, state, client) {
        return;
    }
    state.copy_team_leader(&name);
}

/// `botGetItemTeamGoal`: first non-dropped level item by name.
pub fn bot_get_item_team_goal(
    context: &mut GameAiContext,
    name: &str,
    goal: &mut crate::behavior::q3::ai_state::BotGoalState,
) -> bool {
    if name.is_empty() {
        return false;
    }
    use crate::behavior::library::goals::{GoalNameQuery, GOAL_FLAG_DROPPED};
    let mut index = -1i32;
    loop {
        let query = GoalNameQuery::Text(name);
        let Some(item) = context
            .library
            .goals
            .get_level_item_goal(index, &query, None)
        else {
            return false;
        };
        goal.origin = item.origin;
        goal.area = item.area;
        goal.mins = item.mins;
        goal.maxs = item.maxs;
        goal.entity = item.entity;
        goal.number = item.number;
        goal.flags = item.flags;
        goal.item_info = item.item_info;
        index = item.number;
        if index > 0 && (goal.flags & GOAL_FLAG_DROPPED) == 0 {
            return true;
        }
        if index <= 0 {
            break;
        }
    }
    false
}

/// `botGetMessageTeamGoal`: item goal, else a checkpoint waypoint.
pub fn bot_get_message_team_goal(
    context: &mut GameAiContext,
    state: &BotState,
    name: &str,
    goal: &mut crate::behavior::q3::ai_state::BotGoalState,
) -> bool {
    if bot_get_item_team_goal(context, name, goal) {
        return true;
    }
    let head = state.checkpoints;
    let Some(index) = crate::behavior::q3::ai_navigation::bot_find_way_point(context, head, name)
    else {
        return false;
    };
    let checkpoint = context.deathmatch.waypoints.get(index);
    let Some(checkpoint) = checkpoint else {
        return false;
    };
    let checkpoint_goal = checkpoint.goal;
    goal.copy_from(&checkpoint_goal);
    true
}

/// `locate`: fill a goal from the target's entity observation.
/// The area comes from the target bot's brain mirror (TS runs
/// the nav point-area probe; the nav host remains staged, so
/// non-bot targets locate as entity=-1).
fn locate(
    context: &mut GameAiContext,
    client: i32,
    goal: &mut crate::behavior::q3::ai_state::BotGoalState,
) {
    goal.entity = -1;
    let info = context.observations.info(client);
    if !info.valid {
        return;
    }
    let area = if client >= 0 {
        context
            .states
            .get(client as usize)
            .map(|s| s.area_num)
            .unwrap_or(0)
    } else {
        0
    };
    if area == 0 {
        return;
    }
    goal.entity = client;
    goal.area = area;
    goal.origin = info.origin;
    goal.mins = quake_contracts::math::Vec3 {
        x: -8.0,
        y: -8.0,
        z: -8.0,
    };
    goal.maxs = quake_contracts::math::Vec3 {
        x: 8.0,
        y: 8.0,
        z: 8.0,
    };
}

fn ordered_now(context: &mut GameAiContext, state: &mut BotState, client: i32) {
    let delay = context.random();
    ordered(context, state, client, context.time, delay);
}

/// `botGetPatrolWaypoints`: parse patrol keyareas into a
/// waypoint chain. Reports via sayTeam / frees on failure.
pub fn bot_get_patrol_waypoints(
    context: &mut GameAiContext,
    state: &mut BotState,
    match_: &ChatMatch,
) -> bool {
    use crate::behavior::q3::ai_definitions::{BotMatchContext, BotMatchSubtype, BotPatrolFlag};
    use crate::behavior::q3::ai_state::BotGoalState;
    let mut points: Option<usize> = None;
    let mut flags = 0i32;
    let mut text = variable(context, match_, BotMatchVariable::KEYAREA);
    let mut goal = BotGoalState::new();
    loop {
        let area_match = context
            .library
            .chat
            .find_match(&text, BotMatchContext::PATROLKEYAREA as u32);
        let Some(area_match) = area_match else {
            context
                .library
                .actions
                .say_team(state.client as usize, "what do you say?");
            crate::behavior::q3::ai_navigation::bot_free_waypoints(context, points);
            state.patrol_points = None;
            return false;
        };
        let area_name = variable(context, &area_match, BotMatchVariable::KEYAREA);
        if !bot_get_message_team_goal(context, state, &area_name, &mut goal) {
            crate::behavior::q3::ai_navigation::bot_free_waypoints(context, points);
            state.patrol_points = None;
            return false;
        }
        let Some(point) = crate::behavior::q3::ai_navigation::bot_create_way_point(
            context,
            &area_name,
            goal.origin,
            goal.area,
        ) else {
            break;
        };
        context.deathmatch.waypoints[point].next = None;
        let mut tail = points;
        while let Some(index) = tail {
            let next = context.deathmatch.waypoints[index].next;
            match next {
                Some(_) => tail = next,
                None => break,
            }
        }
        if let Some(index) = tail {
            context.deathmatch.waypoints[index].next = Some(point);
            context.deathmatch.waypoints[point].prev = Some(index);
        } else {
            points = Some(point);
            context.deathmatch.waypoints[point].prev = None;
        }
        if (area_match.subtype & BotMatchSubtype::BACK) != 0 {
            flags = BotPatrolFlag::LOOP as i32;
            break;
        }
        if (area_match.subtype & BotMatchSubtype::REVERSE) != 0 {
            flags = BotPatrolFlag::REVERSE as i32;
            break;
        }
        if (area_match.subtype & BotMatchSubtype::MORE) == 0 {
            break;
        }
        text = variable(context, &area_match, BotMatchVariable::MORE);
    }
    // Patrol needs at least two key points (TS checks head + head.next).
    let single = match points {
        None => true,
        Some(head) => context.deathmatch.waypoints[head].next.is_none(),
    };
    if single {
        context
            .library
            .actions
            .say_team(state.client as usize, "I need more key points to patrol\n");
        crate::behavior::q3::ai_navigation::bot_free_waypoints(context, points);
        return false;
    }
    crate::behavior::q3::ai_navigation::bot_free_waypoints(context, state.patrol_points);
    state.patrol_points = points;
    state.current_patrol_point = points;
    state.patrol_flags = flags;
    true
}

/// `botPrintTeamGoal`: debug print of the current team goal.
pub fn bot_print_team_goal(context: &mut GameAiContext, state: &BotState) {
    use crate::behavior::q3::ai_definitions::BotLongTermGoal;
    use crate::behavior::q3::ai_orders::client_name;
    let name = client_name(context, state.client, 36);
    let time = (state.team_goal_time - context.time) as f32 as f64;
    let missionpack = state.product == "missionpack";
    let action: Option<&str> = match state.ltg_type {
        x if x == BotLongTermGoal::TEAMHELP as i32 => Some("help a team mate"),
        x if x == BotLongTermGoal::TEAMACCOMPANY as i32 => Some("accompany a team mate"),
        x if x == BotLongTermGoal::GETFLAG as i32 => Some("get the flag"),
        x if x == BotLongTermGoal::RUSHBASE as i32 => Some("rush to the base"),
        x if x == BotLongTermGoal::RETURNFLAG as i32 => Some("try to return the flag"),
        x if x == BotLongTermGoal::ATTACKENEMYBASE as i32 => {
            if missionpack {
                Some("attack the enemy base")
            } else {
                None
            }
        }
        x if x == BotLongTermGoal::HARVEST as i32 => {
            if missionpack {
                Some("harvest")
            } else {
                None
            }
        }
        x if x == BotLongTermGoal::DEFENDKEYAREA as i32 => Some("defend a key area"),
        x if x == BotLongTermGoal::GETITEM as i32 => Some("get an item"),
        x if x == BotLongTermGoal::KILL as i32 => Some("kill someone"),
        x if x == BotLongTermGoal::CAMP as i32 || x == BotLongTermGoal::CAMPORDER as i32 => {
            Some("camp")
        }
        x if x == BotLongTermGoal::PATROL as i32 => Some("patrol"),
        _ => None,
    };
    let (time, action) = if let Some(action) = action {
        (time, action)
    } else if state.ctf_roam_time > context.time {
        (state.ctf_roam_time - context.time, "roam")
    } else {
        let message = quake_core::game_format::game_format(
            "%s: I've got a regular goal\n",
            &[quake_core::game_format::GameFormatArgument::Text(name)],
            2048,
        );
        context.library.engine_print(&message);
        return;
    };
    let message = quake_core::game_format::game_format(
        "%s: I'm gonna %s for %1.0f secs\n",
        &[
            quake_core::game_format::GameFormatArgument::Text(name),
            quake_core::game_format::GameFormatArgument::Text(action.to_string()),
            quake_core::game_format::GameFormatArgument::Number(time),
        ],
        2048,
    );
    context.library.engine_print(&message);
}

fn debug_print(context: &mut GameAiContext, state: &BotState) {
    if context.library.debug_build() {
        bot_print_team_goal(context, state);
    }
}

/// `botMatchHelpAccompany`: help or accompany orders.
pub fn bot_match_help_accompany(
    context: &mut GameAiContext,
    state: &mut BotState,
    match_: &ChatMatch,
) {
    use crate::behavior::q3::ai_chat::bot_initial_chat;
    use crate::behavior::q3::ai_definitions::{
        BotLongTermGoal, BotMatchContext, BotMatchSubtype, BotMessage, TEAM_ACCOMPANY_TIME,
        TEAM_HELP_TIME,
    };
    use crate::behavior::q3::ai_orders::{
        bot_same_team_context, bot_set_team_status, client_from_name,
        client_on_same_team_from_name, find_client_by_name, GT_TEAM,
    };
    if context.game_type() < GT_TEAM || !bot_addressed_to_bot(context, state, match_) {
        return;
    }
    let teammate_text = variable(context, match_, BotMatchVariable::TEAMMATE);
    let teammate_match = context
        .library
        .chat
        .find_match(&teammate_text, BotMatchContext::TEAMMATE as u32);
    let mut netname: Option<String> = None;
    let (mut client, other) =
        if teammate_match.as_ref().map(|m| m.type_) == Some(BotMessage::ME as i32) {
            netname = Some(variable(context, match_, BotMatchVariable::NETNAME));
            let client = client_from_name(context, netname.as_deref().unwrap_or(""));
            (client, false)
        } else {
            let client = find_client_by_name(context, &teammate_text);
            if client == state.client {
                (client, false)
            } else if client < 0 || !bot_same_team_context(context, state, client) {
                return;
            } else {
                (client, true)
            }
        };
    if client < 0 {
        if netname.is_none() {
            netname = Some(variable(context, match_, BotMatchVariable::NETNAME));
        }
        let shown = if other {
            teammate_text.clone()
        } else {
            netname.clone().unwrap_or_default()
        };
        bot_initial_chat(context, state, "whois", &[Some(&shown)]);
        let tell = client_from_name(context, netname.as_deref().unwrap_or(""));
        context.library.chat.enter_chat(
            state.cs as usize,
            tell,
            crate::behavior::q3::ai_team::CHAT_DESTINATION_TELL,
            None,
        );
        return;
    }
    if client == state.client {
        return;
    }
    locate(context, client, &mut state.team_goal);
    if state.team_goal.entity < 0 && (match_.subtype & BotMatchSubtype::NEARITEM) != 0 {
        let item_name = variable(context, match_, BotMatchVariable::ITEM);
        let mut goal = crate::behavior::q3::ai_state::BotGoalState::new();
        if !bot_get_message_team_goal(context, state, &item_name, &mut goal) {
            return;
        }
        state.team_goal.copy_from(&goal);
    }
    if state.team_goal.entity < 0 {
        if other {
            bot_initial_chat(context, state, "whereis", &[Some(&teammate_text)]);
        } else {
            if netname.is_none() {
                netname = Some(variable(context, match_, BotMatchVariable::NETNAME));
            }
            let shown = netname.clone().unwrap_or_default();
            bot_initial_chat(context, state, "whereareyou", &[Some(&shown)]);
        }
        if netname.is_none() {
            netname = Some(variable(context, match_, BotMatchVariable::NETNAME));
        }
        let to = client_from_name(context, netname.as_deref().unwrap_or(""));
        context.library.chat.enter_chat(
            state.cs as usize,
            to,
            crate::behavior::q3::ai_team::CHAT_DESTINATION_TEAM,
            None,
        );
        return;
    }
    state.teammate = client;
    netname = Some(variable(context, match_, BotMatchVariable::NETNAME));
    client = client_from_name(context, netname.as_deref().unwrap_or(""));
    state.decisionmaker = client;
    state.ordered = true;
    state.order_time = context.time as f32 as f64;
    state.teammate_visible_time = context.time as f32 as f64;
    state.team_message_time = (context.time + 2.0 * context.random()) as f32 as f64;
    state.team_goal_time = bot_get_time(context, match_);
    if match_.type_ == BotMessage::HELP as i32 {
        state.ltg_type = BotLongTermGoal::TEAMHELP as i32;
        if state.team_goal_time == 0.0 {
            state.team_goal_time = (context.time + TEAM_HELP_TIME as f64) as f32 as f64;
        }
    } else {
        state.ltg_type = BotLongTermGoal::TEAMACCOMPANY as i32;
        if state.team_goal_time == 0.0 {
            state.team_goal_time = (context.time + TEAM_ACCOMPANY_TIME as f64) as f32 as f64;
        }
        state.formation_dist = 112.0;
        state.arrive_time = 0.0;
        bot_set_team_status(context, state);
        crate::behavior::q3::ai_orders::bot_remember_last_ordered_task(context, state);
    }
    debug_print(context, state);
    let _ = client_on_same_team_from_name;
}

/// `botMatchDefendKeyArea`: defend a named area.
pub fn bot_match_defend_key_area(
    context: &mut GameAiContext,
    state: &mut BotState,
    match_: &ChatMatch,
) {
    use crate::behavior::q3::ai_definitions::{BotLongTermGoal, TEAM_DEFENDKEYAREA_TIME};
    use crate::behavior::q3::ai_orders::{
        bot_set_team_status, client_on_same_team_from_name, GT_TEAM,
    };
    if context.game_type() < GT_TEAM || !bot_addressed_to_bot(context, state, match_) {
        return;
    }
    let keyarea_name = variable(context, match_, BotMatchVariable::KEYAREA);
    let netname = variable(context, match_, BotMatchVariable::NETNAME);
    let mut goal = crate::behavior::q3::ai_state::BotGoalState::new();
    if !bot_get_message_team_goal(context, state, &keyarea_name, &mut goal) {
        return;
    }
    state.team_goal.copy_from(&goal);
    let client = client_on_same_team_from_name(context, state, &netname);
    ordered_now(context, state, client);
    state.ltg_type = BotLongTermGoal::DEFENDKEYAREA as i32;
    state.team_goal_time = bot_get_time(context, match_);
    if state.team_goal_time == 0.0 {
        state.team_goal_time = (context.time + TEAM_DEFENDKEYAREA_TIME as f64) as f32 as f64;
    }
    state.defend_away_time = 0.0;
    bot_set_team_status(context, state);
    crate::behavior::q3::ai_orders::bot_remember_last_ordered_task(context, state);
    debug_print(context, state);
}

/// `botMatchGetItem`: go get a named item.
pub fn bot_match_get_item(context: &mut GameAiContext, state: &mut BotState, match_: &ChatMatch) {
    use crate::behavior::q3::ai_definitions::{BotLongTermGoal, TEAM_GETITEM_TIME};
    use crate::behavior::q3::ai_orders::{
        bot_set_team_status, client_on_same_team_from_name, GT_TEAM,
    };
    if context.game_type() < GT_TEAM || !bot_addressed_to_bot(context, state, match_) {
        return;
    }
    let item_name = variable(context, match_, BotMatchVariable::ITEM);
    let netname = variable(context, match_, BotMatchVariable::NETNAME);
    let mut goal = crate::behavior::q3::ai_state::BotGoalState::new();
    if !bot_get_message_team_goal(context, state, &item_name, &mut goal) {
        return;
    }
    state.team_goal.copy_from(&goal);
    let client = client_on_same_team_from_name(context, state, &netname);
    ordered_now(context, state, client);
    state.ltg_type = BotLongTermGoal::GETITEM as i32;
    state.team_goal_time = (context.time + TEAM_GETITEM_TIME as f64) as f32 as f64;
    bot_set_team_status(context, state);
    debug_print(context, state);
}

/// `botMatchCamp`: camp at own position, a teammate, or a keyarea.
pub fn bot_match_camp(context: &mut GameAiContext, state: &mut BotState, match_: &ChatMatch) {
    use crate::behavior::q3::ai_chat::bot_initial_chat;
    use crate::behavior::q3::ai_definitions::{BotLongTermGoal, BotMatchSubtype, TEAM_CAMP_TIME};
    use crate::behavior::q3::ai_orders::{
        bot_set_team_status, client_from_name, find_client_by_name, GT_TEAM,
    };
    if context.game_type() < GT_TEAM || !bot_addressed_to_bot(context, state, match_) {
        return;
    }
    let netname = variable(context, match_, BotMatchVariable::NETNAME);
    let client = find_client_by_name(context, &netname);
    if client < 0 {
        bot_initial_chat(context, state, "whois", &[Some(&netname)]);
        context.library.chat.enter_chat(
            state.cs as usize,
            state.client,
            crate::behavior::q3::ai_team::CHAT_DESTINATION_TEAM,
            None,
        );
        return;
    }
    let keyarea = variable(context, match_, BotMatchVariable::KEYAREA);
    if (match_.subtype & BotMatchSubtype::THERE) != 0 {
        state.team_goal.entity = state.entity_num;
        state.team_goal.area = state.area_num;
        state.team_goal.origin = state.origin;
        state.team_goal.mins = quake_contracts::math::Vec3 {
            x: -8.0,
            y: -8.0,
            z: -8.0,
        };
        state.team_goal.maxs = quake_contracts::math::Vec3 {
            x: 8.0,
            y: 8.0,
            z: 8.0,
        };
    } else if (match_.subtype & BotMatchSubtype::HERE) != 0 {
        if client == state.client {
            return;
        }
        locate(context, client, &mut state.team_goal);
        if state.team_goal.entity < 0 {
            bot_initial_chat(context, state, "whereareyou", &[Some(&netname)]);
            let tell = client_from_name(context, &netname);
            context.library.chat.enter_chat(
                state.cs as usize,
                tell,
                crate::behavior::q3::ai_team::CHAT_DESTINATION_TELL,
                None,
            );
            return;
        }
    } else {
        let mut goal = crate::behavior::q3::ai_state::BotGoalState::new();
        if !bot_get_message_team_goal(context, state, &keyarea, &mut goal) {
            return;
        }
        state.team_goal.copy_from(&goal);
    }
    ordered_now(context, state, client);
    state.ltg_type = BotLongTermGoal::CAMPORDER as i32;
    state.team_goal_time = bot_get_time(context, match_);
    if state.team_goal_time == 0.0 {
        state.team_goal_time = (context.time + TEAM_CAMP_TIME as f64) as f32 as f64;
    }
    state.arrive_time = 0.0;
    bot_set_team_status(context, state);
    crate::behavior::q3::ai_orders::bot_remember_last_ordered_task(context, state);
    debug_print(context, state);
}

/// `botMatchPatrol`: patrol the named waypoints.
pub fn bot_match_patrol(context: &mut GameAiContext, state: &mut BotState, match_: &ChatMatch) {
    use crate::behavior::q3::ai_definitions::{BotLongTermGoal, TEAM_PATROL_TIME};
    use crate::behavior::q3::ai_orders::{bot_set_team_status, find_client_by_name, GT_TEAM};
    if context.game_type() < GT_TEAM
        || !bot_addressed_to_bot(context, state, match_)
        || !bot_get_patrol_waypoints(context, state, match_)
    {
        return;
    }
    let netname = variable(context, match_, BotMatchVariable::NETNAME);
    let client = find_client_by_name(context, &netname);
    ordered_now(context, state, client);
    state.ltg_type = BotLongTermGoal::PATROL as i32;
    state.team_goal_time = bot_get_time(context, match_);
    if state.team_goal_time == 0.0 {
        state.team_goal_time = (context.time + TEAM_PATROL_TIME as f64) as f32 as f64;
    }
    bot_set_team_status(context, state);
    crate::behavior::q3::ai_orders::bot_remember_last_ordered_task(context, state);
    debug_print(context, state);
}

/// `botMatchGetFlag`: attack the enemy flag.
pub fn bot_match_get_flag(context: &mut GameAiContext, state: &mut BotState, match_: &ChatMatch) {
    use crate::behavior::q3::ai_definitions::{BotLongTermGoal, CTF_GETFLAG_TIME};
    use crate::behavior::q3::ai_orders::{
        bot_opposite_team_context, bot_set_team_status, find_client_by_name, GT_1FCTF, GT_CTF,
    };
    let gametype = context.game_type();
    let red_area = context.deathmatch.ctf_red_flag.area;
    let blue_area = context.deathmatch.ctf_blue_flag.area;
    if gametype == GT_CTF {
        if red_area == 0 || blue_area == 0 {
            return;
        }
    } else if state.product == "missionpack" && gametype == GT_1FCTF {
        let neutral_area = context.deathmatch.ctf_neutral_flag.area;
        if neutral_area == 0 || red_area == 0 || blue_area == 0 {
            return;
        }
    } else {
        return;
    }
    if !bot_addressed_to_bot(context, state, match_) {
        return;
    }
    let netname = variable(context, match_, BotMatchVariable::NETNAME);
    let client = find_client_by_name(context, &netname);
    ordered_now(context, state, client);
    state.ltg_type = BotLongTermGoal::GETFLAG as i32;
    state.team_goal_time = (context.time + CTF_GETFLAG_TIME as f64) as f32 as f64;
    if gametype == GT_CTF {
        let base = bot_opposite_team_context(context, state);
        crate::behavior::q3::ai_navigation::bot_get_alternate_route_goal(context, state, base);
    }
    bot_set_team_status(context, state);
    crate::behavior::q3::ai_orders::bot_remember_last_ordered_task(context, state);
    debug_print(context, state);
}

/// `botMatchAttackEnemyBase`: attack order (CTF defers to GetFlag).
pub fn bot_match_attack_enemy_base(
    context: &mut GameAiContext,
    state: &mut BotState,
    match_: &ChatMatch,
) {
    use crate::behavior::q3::ai_definitions::{BotLongTermGoal, TEAM_ATTACKENEMYBASE_TIME};
    use crate::behavior::q3::ai_orders::{
        bot_set_team_status, find_client_by_name, GT_1FCTF, GT_CTF, GT_HARVESTER, GT_OBELISK,
    };
    let gametype = context.game_type();
    if gametype == GT_CTF {
        bot_match_get_flag(context, state, match_);
    } else if state.product == "missionpack"
        && (gametype == GT_1FCTF || gametype == GT_OBELISK || gametype == GT_HARVESTER)
    {
        if context.deathmatch.red_obelisk.area == 0 || context.deathmatch.blue_obelisk.area == 0 {
            return;
        }
    } else {
        return;
    }
    // Source continues after GetFlag in CTF, including its second address check.
    if !bot_addressed_to_bot(context, state, match_) {
        return;
    }
    let netname = variable(context, match_, BotMatchVariable::NETNAME);
    let client = find_client_by_name(context, &netname);
    ordered_now(context, state, client);
    state.ltg_type = BotLongTermGoal::ATTACKENEMYBASE as i32;
    state.team_goal_time = (context.time + TEAM_ATTACKENEMYBASE_TIME as f64) as f32 as f64;
    state.attack_away_time = 0.0;
    bot_set_team_status(context, state);
    crate::behavior::q3::ai_orders::bot_remember_last_ordered_task(context, state);
    debug_print(context, state);
}

/// `botMatchHarvest`: harvest order (missionpack harvester only).
pub fn bot_match_harvest(context: &mut GameAiContext, state: &mut BotState, match_: &ChatMatch) {
    use crate::behavior::q3::ai_definitions::{BotLongTermGoal, TEAM_HARVEST_TIME};
    use crate::behavior::q3::ai_orders::{bot_set_team_status, find_client_by_name, GT_HARVESTER};
    if state.product != "missionpack"
        || context.game_type() != GT_HARVESTER
        || context.deathmatch.neutral_obelisk.area == 0
        || context.deathmatch.red_obelisk.area == 0
        || context.deathmatch.blue_obelisk.area == 0
    {
        return;
    }
    if !bot_addressed_to_bot(context, state, match_) {
        return;
    }
    let netname = variable(context, match_, BotMatchVariable::NETNAME);
    let client = find_client_by_name(context, &netname);
    ordered_now(context, state, client);
    state.ltg_type = BotLongTermGoal::HARVEST as i32;
    state.team_goal_time = (context.time + TEAM_HARVEST_TIME as f64) as f32 as f64;
    state.harvest_away_time = 0.0;
    bot_set_team_status(context, state);
    crate::behavior::q3::ai_orders::bot_remember_last_ordered_task(context, state);
    debug_print(context, state);
}

/// `botMatchRushBase`: rush the enemy base.
pub fn bot_match_rush_base(context: &mut GameAiContext, state: &mut BotState, match_: &ChatMatch) {
    use crate::behavior::q3::ai_definitions::{BotLongTermGoal, CTF_RUSHBASE_TIME};
    use crate::behavior::q3::ai_orders::{
        bot_set_team_status, find_client_by_name, GT_1FCTF, GT_CTF, GT_HARVESTER,
    };
    let gametype = context.game_type();
    if gametype == GT_CTF {
        if context.deathmatch.ctf_red_flag.area == 0 || context.deathmatch.ctf_blue_flag.area == 0 {
            return;
        }
    } else if state.product == "missionpack" && (gametype == GT_1FCTF || gametype == GT_HARVESTER) {
        if context.deathmatch.red_obelisk.area == 0 || context.deathmatch.blue_obelisk.area == 0 {
            return;
        }
    } else {
        return;
    }
    if !bot_addressed_to_bot(context, state, match_) {
        return;
    }
    let netname = variable(context, match_, BotMatchVariable::NETNAME);
    let client = find_client_by_name(context, &netname);
    ordered_now(context, state, client);
    state.ltg_type = BotLongTermGoal::RUSHBASE as i32;
    state.team_goal_time = (context.time + CTF_RUSHBASE_TIME as f64) as f32 as f64;
    state.rush_base_away_time = 0.0;
    bot_set_team_status(context, state);
    debug_print(context, state);
}

/// `botMatchReturnFlag`: return the flag (CTF / 1FCTF).
pub fn bot_match_return_flag(
    context: &mut GameAiContext,
    state: &mut BotState,
    match_: &ChatMatch,
) {
    use crate::behavior::q3::ai_definitions::{BotLongTermGoal, CTF_RETURNFLAG_TIME};
    use crate::behavior::q3::ai_orders::{
        bot_set_team_status, find_client_by_name, GT_1FCTF, GT_CTF,
    };
    if context.game_type() != GT_CTF
        && !(state.product == "missionpack" && context.game_type() == GT_1FCTF)
    {
        return;
    }
    if !bot_addressed_to_bot(context, state, match_) {
        return;
    }
    let netname = variable(context, match_, BotMatchVariable::NETNAME);
    let client = find_client_by_name(context, &netname);
    ordered_now(context, state, client);
    state.ltg_type = BotLongTermGoal::RETURNFLAG as i32;
    state.team_goal_time = (context.time + CTF_RETURNFLAG_TIME as f64) as f32 as f64;
    state.rush_base_away_time = 0.0;
    bot_set_team_status(context, state);
    debug_print(context, state);
}

/// `botMatchKill`: kill the named enemy.
pub fn bot_match_kill(context: &mut GameAiContext, state: &mut BotState, match_: &ChatMatch) {
    use crate::behavior::q3::ai_chat::bot_initial_chat;
    use crate::behavior::q3::ai_definitions::{BotLongTermGoal, TEAM_KILL_SOMEONE};
    use crate::behavior::q3::ai_orders::{
        bot_set_team_status, client_from_name, find_enemy_by_name, GT_TEAM,
    };
    if context.game_type() < GT_TEAM || !bot_addressed_to_bot(context, state, match_) {
        return;
    }
    let enemy = variable(context, match_, BotMatchVariable::ENEMY);
    let client = find_enemy_by_name(context, state, &enemy);
    if client < 0 {
        bot_initial_chat(context, state, "whois", &[Some(&enemy)]);
        let netname = variable(context, match_, BotMatchVariable::NETNAME);
        let tell = client_from_name(context, &netname);
        context.library.chat.enter_chat(
            state.cs as usize,
            tell,
            crate::behavior::q3::ai_team::CHAT_DESTINATION_TELL,
            None,
        );
        return;
    }
    state.team_goal.entity = client;
    state.team_message_time = (context.time + 2.0 * context.random()) as f32 as f64;
    state.ltg_type = BotLongTermGoal::KILL as i32;
    state.team_goal_time = (context.time + TEAM_KILL_SOMEONE as f64) as f32 as f64;
    bot_set_team_status(context, state);
    debug_print(context, state);
}

/// `botMatchLeadTheWay`: lead orders (writes lead_team_goal).
pub fn bot_match_lead_the_way(
    context: &mut GameAiContext,
    state: &mut BotState,
    match_: &ChatMatch,
) {
    use crate::behavior::q3::ai_chat::bot_initial_chat;
    use crate::behavior::q3::ai_definitions::{BotLongTermGoal, BotMatchSubtype, TEAM_LEAD_TIME};
    use crate::behavior::q3::ai_orders::{
        bot_same_team_context, client_from_name, find_client_by_name, GT_TEAM,
    };
    if context.game_type() < GT_TEAM || !bot_addressed_to_bot(context, state, match_) {
        return;
    }
    let mut netname: Option<String> = None;
    let mut teammate: Option<String> = None;
    let (client, other) = if (match_.subtype & BotMatchSubtype::SOMEONE) != 0 {
        teammate = Some(variable(context, match_, BotMatchVariable::TEAMMATE));
        let client = find_client_by_name(context, teammate.as_deref().unwrap_or(""));
        if client == state.client {
            (client, false)
        } else if client < 0 || !bot_same_team_context(context, state, client) {
            return;
        } else {
            (client, true)
        }
    } else {
        netname = Some(variable(context, match_, BotMatchVariable::NETNAME));
        let client = client_from_name(context, netname.as_deref().unwrap_or(""));
        (client, false)
    };
    if client < 0 {
        if netname.is_none() {
            netname = Some(variable(context, match_, BotMatchVariable::NETNAME));
        }
        let shown = netname.clone().unwrap_or_default();
        bot_initial_chat(context, state, "whois", &[Some(&shown)]);
        context.library.chat.enter_chat(
            state.cs as usize,
            state.client,
            crate::behavior::q3::ai_team::CHAT_DESTINATION_TEAM,
            None,
        );
        return;
    }
    locate(context, client, &mut state.lead_team_goal);
    // Source checks teamgoal here, after writing lead_teamgoal.
    if state.team_goal.entity < 0 {
        let name = if other {
            teammate.clone()
        } else {
            netname.clone()
        };
        if let Some(name) = name {
            bot_initial_chat(
                context,
                state,
                if other { "whereis" } else { "whereareyou" },
                &[Some(&name)],
            );
        }
        context.library.chat.enter_chat(
            state.cs as usize,
            state.client,
            crate::behavior::q3::ai_team::CHAT_DESTINATION_TEAM,
            None,
        );
        return;
    }
    state.lead_teammate = client;
    state.lead_time = (context.time + TEAM_LEAD_TIME as f64) as f32 as f64;
    state.lead_visible_time = 0.0;
    let neg = (context.time + 2.0 * context.random()) as f32 as f64;
    state.lead_message_time = -neg;
    let _ = BotLongTermGoal::NONE;
}

/// `botMatchMessage`: dispatch one team-chat command.
pub fn bot_match_message(context: &mut GameAiContext, state: &mut BotState, message: &str) -> bool {
    use crate::behavior::q3::ai_definitions::{BotMatchContext, BotMessage};
    let match_ = context.library.chat.find_match(
        message,
        (BotMatchContext::MISC as u32)
            | (BotMatchContext::INITIALTEAMCHAT as u32)
            | (BotMatchContext::CTF as u32),
    );
    let Some(match_) = match_ else {
        return false;
    };
    let missionpack = state.product == "missionpack";
    match match_.type_ {
        x if x == BotMessage::HELP as i32 || x == BotMessage::ACCOMPANY as i32 => {
            bot_match_help_accompany(context, state, &match_)
        }
        x if x == BotMessage::DEFENDKEYAREA as i32 => {
            bot_match_defend_key_area(context, state, &match_)
        }
        x if x == BotMessage::CAMP as i32 => bot_match_camp(context, state, &match_),
        x if x == BotMessage::PATROL as i32 => bot_match_patrol(context, state, &match_),
        x if x == BotMessage::GETFLAG as i32 => bot_match_get_flag(context, state, &match_),
        x if x == BotMessage::ATTACKENEMYBASE as i32 => {
            if missionpack {
                bot_match_attack_enemy_base(context, state, &match_)
            } else {
                context.library.engine_print("unknown match type\n");
            }
        }
        x if x == BotMessage::HARVEST as i32 => {
            if missionpack {
                bot_match_harvest(context, state, &match_)
            } else {
                context.library.engine_print("unknown match type\n");
            }
        }
        x if x == BotMessage::RUSHBASE as i32 => bot_match_rush_base(context, state, &match_),
        x if x == BotMessage::RETURNFLAG as i32 => bot_match_return_flag(context, state, &match_),
        x if x == BotMessage::TASKPREFERENCE as i32 => {
            bot_match_task_preference(context, state, &match_)
        }
        x if x == BotMessage::CTF as i32 => bot_match_ctf(context, state, &match_),
        x if x == BotMessage::GETITEM as i32 => bot_match_get_item(context, state, &match_),
        x if x == BotMessage::JOINSUBTEAM as i32 => bot_match_join_subteam(context, state, &match_),
        x if x == BotMessage::LEAVESUBTEAM as i32 => {
            bot_match_leave_subteam(context, state, &match_)
        }
        x if x == BotMessage::WHICHTEAM as i32 => bot_match_which_team(context, state, &match_),
        x if x == BotMessage::CHECKPOINT as i32 => bot_match_check_point(context, state, &match_),
        x if x == BotMessage::CREATENEWFORMATION as i32
            || x == BotMessage::FORMATIONPOSITION as i32 =>
        {
            context.library.actions.say_team(
                state.client as usize,
                "the part of my brain to create formations has been damaged",
            );
        }
        x if x == BotMessage::FORMATIONSPACE as i32 => {
            bot_match_formation_space(context, state, &match_)
        }
        x if x == BotMessage::DOFORMATION as i32 || x == BotMessage::WAIT as i32 => {}
        x if x == BotMessage::DISMISS as i32 => bot_match_dismiss(context, state, &match_),
        x if x == BotMessage::STARTTEAMLEADERSHIP as i32 => {
            bot_match_start_team_leadership(context, state, &match_)
        }
        x if x == BotMessage::STOPTEAMLEADERSHIP as i32 => {
            bot_match_stop_team_leadership(context, state, &match_)
        }
        x if x == BotMessage::WHOISTEAMLAEDER as i32 => {
            bot_match_who_is_team_leader(context, state, &match_)
        }
        x if x == BotMessage::WHATAREYOUDOING as i32 => {
            bot_match_what_are_you_doing(context, state, &match_)
        }
        x if x == BotMessage::WHATISMYCOMMAND as i32 => {
            bot_match_what_is_my_command(context, state, &match_)
        }
        x if x == BotMessage::WHEREAREYOU as i32 => {
            bot_match_where_are_you(context, state, &match_)
        }
        x if x == BotMessage::LEADTHEWAY as i32 => bot_match_lead_the_way(context, state, &match_),
        x if x == BotMessage::KILL as i32 => bot_match_kill(context, state, &match_),
        x if x == BotMessage::ENTERGAME as i32 => bot_match_enter_game(context, &match_),
        x if x == BotMessage::NEWLEADER as i32 => bot_match_new_leader(context, state, &match_),
        x if x == BotMessage::SUICIDE as i32 => bot_match_suicide(context, state, &match_),
        _ => context.library.engine_print("unknown match type\n"),
    }
    true
}

/// `botNearestVisibleItem`: nearest visible level item by name.
/// World probe staged: the level-item lookup is brain-side but
/// the visibility trace needs the world host, so without it no
/// item qualifies (the 999999 sentinel is returned).
pub fn bot_nearest_visible_item(
    context: &mut GameAiContext,
    state: &BotState,
    name: &str,
    goal: &mut crate::behavior::q3::ai_state::BotGoalState,
) -> f64 {
    use crate::behavior::library::goals::GoalNameQuery;
    let _ = state;
    let _ = name;
    let _ = goal;
    let _ = context
        .library
        .goals
        .get_level_item_goal(-1, &GoalNameQuery::Text(name), None);
    999999.0
}

/// `botMatchCheckPoint`: record a named checkpoint waypoint.
/// World probe staged: the position-to-area lookup needs the
/// nav host, so the area reads as 0 (TS: `checkpoint_invalid`).
pub fn bot_match_check_point(
    context: &mut GameAiContext,
    state: &mut BotState,
    match_: &ChatMatch,
) {
    use crate::behavior::q3::ai_orders::{client_from_name, GT_TEAM};
    if context.game_type() < GT_TEAM {
        return;
    }
    let position_text = variable(context, match_, BotMatchVariable::POSITION);
    let netname = variable(context, match_, BotMatchVariable::NETNAME);
    let client = client_from_name(context, &netname);
    let scanned = bot_gps_to_position(&position_text);
    let position = quake_contracts::math::Vec3 {
        x: scanned.x,
        y: scanned.y,
        z: scanned.z + 0.5,
    };
    let _ = position;
    if bot_addressed_to_bot(context, state, match_) {
        crate::behavior::q3::ai_chat::bot_initial_chat(context, state, "checkpoint_invalid", &[]);
        context.library.chat.enter_chat(
            state.cs as usize,
            client,
            crate::behavior::q3::ai_team::CHAT_DESTINATION_TELL,
            None,
        );
    }
}

/// `botMatchWhereAreYou`: report the nearest item. World probes
/// staged: item visibility (trace) and red/blue travel times
/// (nav) need the world host; without visible items there is
/// nothing to report.
pub fn bot_match_where_are_you(
    context: &mut GameAiContext,
    state: &mut BotState,
    match_: &ChatMatch,
) {
    use crate::behavior::q3::ai_orders::GT_TEAM;
    use crate::behavior::q3::ai_state::BotGoalState;
    if context.game_type() < GT_TEAM || !bot_addressed_to_bot(context, state, match_) {
        return;
    }
    let items = [
        "Shotgun",
        "Grenade Launcher",
        "Rocket Launcher",
        "Plasmagun",
        "Railgun",
        "Lightning Gun",
        "BFG10K",
        "Quad Damage",
        "Regeneration",
        "Battle Suit",
        "Speed",
        "Invisibility",
        "Flight",
        "Armor",
        "Heavy Armor",
        "Red Flag",
        "Blue Flag",
    ];
    let missionpack = state.product == "missionpack";
    let mut nearest: Option<String> = None;
    let mut best = 999999.0f64;
    let mut goal = BotGoalState::new();
    for name in items {
        let distance = bot_nearest_visible_item(context, state, name, &mut goal);
        if distance < best {
            best = distance;
            nearest = Some(name.to_string());
        }
    }
    if missionpack {
        for name in [
            "Nailgun",
            "Prox Launcher",
            "Chaingun",
            "Scout",
            "Guard",
            "Doubler",
            "Ammo Regen",
            "Neutral Flag",
            "Red Obelisk",
            "Blue Obelisk",
            "Neutral Obelisk",
        ] {
            let distance = bot_nearest_visible_item(context, state, name, &mut goal);
            if distance < best {
                best = distance;
                nearest = Some(name.to_string());
            }
        }
    }
    if nearest.is_none() {
        return;
    }
    let nearest = nearest.unwrap_or_default();
    // Staged form: red/blue travel times need the nav host, so they stay
    // at 0 and the report always falls through to `location`.
    let red = 0.0f64;
    let blue = 0.0f64;
    let netname = variable(context, match_, BotMatchVariable::NETNAME);
    let tell = crate::behavior::q3::ai_orders::client_from_name(context, &netname);
    if red < ((red + blue) * 0.4) as f32 as f64 {
        crate::behavior::q3::ai_chat::bot_initial_chat(
            context,
            state,
            "teamlocation",
            &[Some(&nearest), Some("red")],
        );
    } else if blue < ((red + blue) * 0.4) as f32 as f64 {
        crate::behavior::q3::ai_chat::bot_initial_chat(
            context,
            state,
            "teamlocation",
            &[Some(&nearest), Some("blue")],
        );
    } else {
        crate::behavior::q3::ai_chat::bot_initial_chat(
            context,
            state,
            "location",
            &[Some(&nearest)],
        );
    }
    context.library.chat.enter_chat(
        state.cs as usize,
        tell,
        crate::behavior::q3::ai_team::CHAT_DESTINATION_TELL,
        None,
    );
}

// ---------------------------------------------------------------------------
// World-probe dispatch for command helpers (`ai-command.ts` world probes):
// the level-item visibility trace, position->area lookup, and travel-time
// queries dispatch over this bound. The staged functions above are the
// no-probe forms; the probed forms below are the live layer.
// ---------------------------------------------------------------------------

/// World probe for `bot*Command` helpers: visibility traces, navigation
/// area/travel queries, and entity observations.
pub trait BotCommandProbe {
    /// Trace from the bot eye to an item origin; `None` when blocked.
    fn trace_visible(
        &self,
        eye: quake_contracts::math::Vec3,
        target: quake_contracts::math::Vec3,
        pass_entity: i32,
    ) -> Option<f32>;
    /// Navigation area containing `position` (0 = invalid, as in TS).
    fn area_for_position(&self, position: quake_contracts::math::Vec3) -> i32;
    /// Travel time (seconds) to a goal value, or large when unreachable.
    fn travel_time(&self, from_area: i32, to_area: i32) -> f64;
    /// Item name for a goal number, if known.
    fn item_name(&self, goal_number: i32) -> Option<String>;
    /// Entity observation mirror (`BotEntityObservations::info`).
    fn entity_origin(&self, entity: i32) -> quake_contracts::math::Vec3;
}

/// Probed `botNearestVisibleItem`: nearest visible level item with trace.
/// Walks every level item matching `name` (TS `getLevelItemGoal` loop),
/// keeps the closest one whose goal name folds equal (63-char cut) and
/// whose eye→item trace is unblocked (`fraction >= 1`).
pub fn bot_nearest_visible_item_probed<H: BotCommandProbe>(
    probe: &H,
    context: &mut GameAiContext,
    state: &BotState,
    name: &str,
    goal: &mut crate::behavior::q3::ai_state::BotGoalState,
) -> f64 {
    use crate::behavior::library::goals::GoalNameQuery;
    use crate::behavior::q3::ai_state::BotGoalState;
    let mut best_distance = 999999.0f64;
    let mut best_goal = BotGoalState::new();
    let mut index = -1i32;
    loop {
        let query = GoalNameQuery::Text(name);
        let Some(found) = context
            .library
            .goals
            .get_level_item_goal(index, &query, None)
        else {
            break;
        };
        let candidate = BotGoalState {
            origin: found.origin,
            area: found.area,
            mins: found.mins,
            maxs: found.maxs,
            entity: found.entity,
            number: found.number,
            flags: found.flags,
            item_info: found.item_info,
        };
        index = found.number;
        let item_name: String = context
            .library
            .goals
            .goal_name(candidate.number)
            .chars()
            .take(63)
            .collect();
        if crate::behavior::q3::ai_voice::folded(&item_name)
            == crate::behavior::q3::ai_voice::folded(name)
        {
            let dx = candidate.origin.x - state.origin.x;
            let dy = candidate.origin.y - state.origin.y;
            let dz = candidate.origin.z - state.origin.z;
            let distance = (dx * dx + dy * dy + dz * dz).sqrt() as f64;
            if distance < best_distance {
                let visible = matches!(
                    probe.trace_visible(state.eye, candidate.origin, state.client),
                    Some(fraction) if fraction >= 1.0
                );
                if visible {
                    best_distance = distance;
                    best_goal = candidate;
                }
            }
        }
        if index <= 0 {
            break;
        }
    }
    goal.copy_from(&best_goal);
    best_distance as f32 as f64
}

/// Probed `botMatchCheckPoint`: records the position's navigation area
/// through the probe (area 0 is the invalid checkpoint).
pub fn bot_match_check_point_probed<H: BotCommandProbe>(
    probe: &H,
    context: &mut GameAiContext,
    state: &mut BotState,
    match_: &ChatMatch,
) {
    use crate::behavior::q3::ai_orders::{client_from_name, GT_TEAM};
    if context.game_type() < GT_TEAM {
        return;
    }
    let position_text = variable(context, match_, BotMatchVariable::POSITION);
    let netname = variable(context, match_, BotMatchVariable::NETNAME);
    let client = client_from_name(context, &netname);
    let scanned = bot_gps_to_position(&position_text);
    let position = quake_contracts::math::Vec3 {
        x: scanned.x,
        y: scanned.y,
        z: scanned.z + 0.5,
    };
    let area = probe.area_for_position(position);
    if area == 0 {
        if bot_addressed_to_bot(context, state, match_) {
            crate::behavior::q3::ai_chat::bot_initial_chat(
                context,
                state,
                "checkpoint_invalid",
                &[],
            );
            context.library.chat.enter_chat(
                state.cs as usize,
                client,
                crate::behavior::q3::ai_team::CHAT_DESTINATION_TELL,
                None,
            );
        }
        return;
    }
    // Valid checkpoint: replace any same-named waypoint, then push the
    // new one at the head of the bot's checkpoint chain (TS list surgery).
    let name = variable(context, match_, BotMatchVariable::NAME);
    if let Some(old) =
        crate::behavior::q3::ai_navigation::bot_find_way_point(context, state.checkpoints, &name)
    {
        let (old_prev, old_next) = {
            let cell = &context.deathmatch.waypoints[old];
            (cell.prev, cell.next)
        };
        if let Some(next) = old_next {
            context.deathmatch.waypoints[next].prev = old_prev;
        }
        if let Some(prev) = old_prev {
            context.deathmatch.waypoints[prev].next = old_next;
        } else {
            state.checkpoints = old_next;
        }
        let cell = &mut context.deathmatch.waypoints[old];
        cell.in_use = false;
        cell.prev = None;
        cell.next = context.deathmatch.free_waypoints;
        context.deathmatch.free_waypoints = Some(old);
    }
    let Some(checkpoint) =
        crate::behavior::q3::ai_navigation::bot_create_way_point(context, &name, position, area)
    else {
        return; // BotCreateWayPoint already warned.
    };
    context.deathmatch.waypoints[checkpoint].next = state.checkpoints;
    if let Some(head) = state.checkpoints {
        context.deathmatch.waypoints[head].prev = Some(checkpoint);
    }
    state.checkpoints = Some(checkpoint);
    if bot_addressed_to_bot(context, state, match_) {
        let origin = context.deathmatch.waypoints[checkpoint].goal.origin;
        let coords = quake_core::game_format::game_format(
            "%1.0f %1.0f %1.0f",
            &[
                quake_core::game_format::GameFormatArgument::Number(origin.x as f64),
                quake_core::game_format::GameFormatArgument::Number(origin.y as f64),
                quake_core::game_format::GameFormatArgument::Number(origin.z as f64),
            ],
            256,
        );
        let saved_name = context.deathmatch.waypoints[checkpoint].name.clone();
        crate::behavior::q3::ai_chat::bot_initial_chat(
            context,
            state,
            "checkpoint_confirm",
            &[Some(&saved_name), Some(&coords)],
        );
        context.library.chat.enter_chat(
            state.cs as usize,
            client,
            crate::behavior::q3::ai_team::CHAT_DESTINATION_TELL,
            None,
        );
    }
}

/// Probed `botMatchWhereAreYou` distance probe: travel-time ranking over
/// visible items (returns the nearest goal + distance).
pub fn bot_nearest_item_by_travel<H: BotCommandProbe>(
    probe: &H,
    context: &mut GameAiContext,
    state: &BotState,
    names: &[&str],
) -> Option<(String, f64)> {
    use crate::behavior::q3::ai_state::BotGoalState;
    let mut best: Option<(String, f64)> = None;
    for &name in names {
        let mut goal = BotGoalState::new();
        let distance = bot_nearest_visible_item_probed(probe, context, state, name, &mut goal);
        if distance >= 999999.0 {
            continue;
        }
        let from_area = probe.area_for_position(state.origin);
        let to_area = goal.area;
        let travel = if from_area == 0 || to_area == 0 {
            distance
        } else {
            probe.travel_time(from_area, to_area)
        };
        match &best {
            Some((_, best_travel)) if travel >= *best_travel => {}
            _ => best = Some((name.to_string(), travel)),
        }
    }
    best
}

/// Probed `botMatchWhereAreYou`: nearest visible item plus the
/// red/blue travel-time report (TS `botMatchWhereAreYou`).
pub fn bot_match_where_are_you_probed<H: BotCommandProbe>(
    probe: &H,
    context: &mut GameAiContext,
    state: &mut BotState,
    match_: &ChatMatch,
) {
    use crate::behavior::q3::ai_orders::{
        client_from_name, GT_1FCTF, GT_CTF, GT_HARVESTER, GT_OBELISK, GT_TEAM,
    };
    use crate::behavior::q3::ai_state::BotGoalState;
    if context.game_type() < GT_TEAM || !bot_addressed_to_bot(context, state, match_) {
        return;
    }
    let mut items: Vec<&str> = vec![
        "Shotgun",
        "Grenade Launcher",
        "Rocket Launcher",
        "Plasmagun",
        "Railgun",
        "Lightning Gun",
        "BFG10K",
        "Quad Damage",
        "Regeneration",
        "Battle Suit",
        "Speed",
        "Invisibility",
        "Flight",
        "Armor",
        "Heavy Armor",
        "Red Flag",
        "Blue Flag",
    ];
    if state.product == "missionpack" {
        items.extend_from_slice(&[
            "Nailgun",
            "Prox Launcher",
            "Chaingun",
            "Scout",
            "Guard",
            "Doubler",
            "Ammo Regen",
            "Neutral Flag",
            "Red Obelisk",
            "Blue Obelisk",
            "Neutral Obelisk",
        ]);
    }
    let mut nearest: Option<String> = None;
    let mut best = 999999.0f64;
    let mut goal = BotGoalState::new();
    for name in &items {
        let distance = bot_nearest_visible_item_probed(probe, context, state, name, &mut goal);
        if distance < best {
            best = distance;
            nearest = Some((*name).to_string());
        }
    }
    let Some(nearest) = nearest else {
        return;
    };
    let gametype = context.game_type();
    let missionpack = state.product == "missionpack";
    let flags = gametype == GT_CTF || (missionpack && gametype == GT_1FCTF);
    let obelisks = missionpack && (gametype == GT_OBELISK || gametype == GT_HARVESTER);
    let (mut red, mut blue) = (0.0f64, 0.0f64);
    if flags || obelisks {
        let from_area = probe.area_for_position(state.origin);
        let red_area = if flags {
            context.deathmatch.ctf_red_flag.area
        } else {
            context.deathmatch.red_obelisk.area
        };
        let blue_area = if flags {
            context.deathmatch.ctf_blue_flag.area
        } else {
            context.deathmatch.blue_obelisk.area
        };
        red = if from_area == 0 || red_area == 0 {
            0.0
        } else {
            probe.travel_time(from_area, red_area)
        };
        blue = if from_area == 0 || blue_area == 0 {
            0.0
        } else {
            probe.travel_time(from_area, blue_area)
        };
    }
    let netname = variable(context, match_, BotMatchVariable::NETNAME);
    let tell = client_from_name(context, &netname);
    if red < ((red + blue) * 0.4) as f32 as f64 {
        crate::behavior::q3::ai_chat::bot_initial_chat(
            context,
            state,
            "teamlocation",
            &[Some(&nearest), Some("red")],
        );
    } else if blue < ((red + blue) * 0.4) as f32 as f64 {
        crate::behavior::q3::ai_chat::bot_initial_chat(
            context,
            state,
            "teamlocation",
            &[Some(&nearest), Some("blue")],
        );
    } else {
        crate::behavior::q3::ai_chat::bot_initial_chat(
            context,
            state,
            "location",
            &[Some(&nearest)],
        );
    }
    context.library.chat.enter_chat(
        state.cs as usize,
        tell,
        crate::behavior::q3::ai_team::CHAT_DESTINATION_TELL,
        None,
    );
}

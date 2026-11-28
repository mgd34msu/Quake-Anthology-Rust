// SPDX-License-Identifier: GPL-2.0-or-later
//! Voice chat command parsing + order core. Port of
//! `bots/behavior/q3/ai-voice.ts` (parsing helpers, `ordered`,
//! getflag/offense/defend; the remaining modes remain staged).

pub const VOICE_COMMANDS: &[&str] = &[
    "getflag",
    "offense",
    "defend",
    "defendflag",
    "patrol",
    "camp",
    "followme",
    "followflagcarrier",
    "returnflag",
    "startleader",
    "stopleader",
    "whoisleader",
    "wantondefense",
    "wantonoffense",
];

pub fn folded(text: &str) -> String {
    let nul = text.find('\0');
    let visible = match nul {
        Some(idx) => &text[..idx],
        None => text,
    };
    let mut out = String::with_capacity(visible.len());
    for c in visible.chars() {
        if c.is_ascii_uppercase() {
            out.push(char::from_u32(c as u32 + 32).unwrap());
        } else {
            out.push(c);
        }
    }
    out
}

pub struct VoiceChatParse {
    pub client: i32,
    pub command: String,
}

pub fn parse_voice_chat(voice_chat: &str) -> Result<VoiceChatParse, String> {
    let nul = voice_chat.find('\0');
    let visible = match nul {
        Some(idx) => &voice_chat[..idx],
        None => voice_chat,
    };
    let truncated: String = visible.chars().take(255).collect();
    for ch in truncated.chars() {
        if ch as u32 > 255 {
            return Err("Bot voice chat requires source byte characters".to_string());
        }
    }
    let chars: Vec<char> = truncated.chars().collect();
    let signed = |idx: usize| -> i32 {
        let v = chars[idx] as u32;
        let raw = v as i32;
        if raw < 128 {
            raw
        } else {
            raw - 256
        }
    };
    let mut offset = 0usize;
    let token = |offset: &mut usize| -> String {
        let start = *offset;
        while *offset < chars.len() && signed(*offset) > 32 {
            *offset += 1;
        }
        let value: String = chars[start..*offset].iter().collect();
        while *offset < chars.len() && signed(*offset) <= 32 {
            *offset += 1;
        }
        value
    };
    // gameAtoi(token) discarded
    let _ = token(&mut offset);
    let client_str = token(&mut offset);
    let client = client_str.parse::<i32>().unwrap_or(0);
    let _ = token(&mut offset);
    let remainder: String = chars[offset..].iter().collect();
    let command = folded(&remainder);
    Ok(VoiceChatParse { client, command })
}

pub fn voice_command_known(command: &str) -> bool {
    VOICE_COMMANDS.contains(&command)
}

/// `ordered`: stamp the long-term goal orders onto the state.
pub fn ordered_goal(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    client: i32,
    goal: i32,
    duration: f64,
) {
    state.decisionmaker = client;
    state.ordered = true;
    state.order_time = context.time;
    state.team_message_time = context.time + 2.0 * context.random();
    state.ltg_type = goal;
    state.team_goal_time = context.time + duration;
}

/// `botVoiceChatGetFlag`. The alternate-route goal,
/// `botSetTeamStatus` and the debug print need a mutable context;
/// the immutable signature (shared with `ai_team`/`tests` callers)
/// keeps them staged, so only the remembered-task snapshot (which
/// takes a shared context) is applied here.
pub fn bot_voice_chat_get_flag(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    client: i32,
) {
    use crate::behavior::q3::ai_definitions::{BotLongTermGoal, CTF_GETFLAG_TIME};
    let goals = &context.deathmatch;
    let gametype = context.game_type();
    let missionpack = state.product == "missionpack";
    if gametype == crate::behavior::q3::ai_orders::GT_CTF {
        if goals.ctf_red_flag.area == 0 || goals.ctf_blue_flag.area == 0 {
            return;
        }
    } else if missionpack && gametype == crate::behavior::q3::ai_orders::GT_1FCTF {
        if goals.ctf_neutral_flag.area == 0
            || goals.ctf_red_flag.area == 0
            || goals.ctf_blue_flag.area == 0
        {
            return;
        }
    } else {
        return;
    }
    ordered_goal(
        context,
        state,
        client,
        BotLongTermGoal::GETFLAG as i32,
        CTF_GETFLAG_TIME as f64,
    );
    crate::behavior::q3::ai_orders::bot_remember_last_ordered_task(context, state);
}

/// `botVoiceChatOffense`.
pub fn bot_voice_chat_offense(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    client: i32,
) {
    use crate::behavior::q3::ai_definitions::{
        BotLongTermGoal, TEAM_ATTACKENEMYBASE_TIME, TEAM_HARVEST_TIME,
    };
    let gametype = context.game_type();
    let missionpack = state.product == "missionpack";
    if gametype == crate::behavior::q3::ai_orders::GT_CTF
        || (missionpack && gametype == crate::behavior::q3::ai_orders::GT_1FCTF)
    {
        bot_voice_chat_get_flag(context, state, client);
        return;
    }
    if missionpack && gametype == crate::behavior::q3::ai_orders::GT_HARVESTER {
        ordered_goal(
            context,
            state,
            client,
            BotLongTermGoal::HARVEST as i32,
            TEAM_HARVEST_TIME as f64,
        );
        state.harvest_away_time = 0.0;
    } else {
        ordered_goal(
            context,
            state,
            client,
            BotLongTermGoal::ATTACKENEMYBASE as i32,
            TEAM_ATTACKENEMYBASE_TIME as f64,
        );
        state.attack_away_time = 0.0;
    }
    crate::behavior::q3::ai_orders::bot_remember_last_ordered_task(context, state);
}

/// `botVoiceChatDefend` (also serves `botVoiceChatDefendFlag`).
pub fn bot_voice_chat_defend(
    context: &crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    client: i32,
) {
    use crate::behavior::q3::ai_definitions::{BotLongTermGoal, TEAM_DEFENDKEYAREA_TIME};
    let goals = &context.deathmatch;
    let team = crate::behavior::q3::ai_orders::bot_team(context, state);
    if team != crate::behavior::q3::ai_orders::TEAM_RED
        && team != crate::behavior::q3::ai_orders::TEAM_BLUE
    {
        return;
    }
    let gametype = context.game_type();
    let missionpack = state.product == "missionpack";
    if missionpack
        && (gametype == crate::behavior::q3::ai_orders::GT_OBELISK
            || gametype == crate::behavior::q3::ai_orders::GT_HARVESTER)
    {
        state.team_goal = if team == crate::behavior::q3::ai_orders::TEAM_RED {
            goals.red_obelisk
        } else {
            goals.blue_obelisk
        };
    } else if gametype == crate::behavior::q3::ai_orders::GT_CTF
        || (missionpack && gametype == crate::behavior::q3::ai_orders::GT_1FCTF)
    {
        state.team_goal = if team == crate::behavior::q3::ai_orders::TEAM_RED {
            goals.ctf_red_flag
        } else {
            goals.ctf_blue_flag
        };
    } else {
        return;
    }
    ordered_goal(
        context,
        state,
        client,
        BotLongTermGoal::DEFENDKEYAREA as i32,
        TEAM_DEFENDKEYAREA_TIME as f64,
    );
    state.defend_away_time = 0.0;
    crate::behavior::q3::ai_orders::bot_remember_last_ordered_task(context, state);
}

use crate::behavior::q3::ai_chat::bot_initial_chat;
use crate::behavior::q3::ai_context::GameAiContext;
use crate::behavior::q3::ai_orders::{client_name, easy_client_name, GT_1FCTF, GT_CTF, GT_TEAM};
use crate::behavior::q3::ai_state::BotState;
use crate::behavior::q3::ai_team::{
    bot_get_team_mate_task_preference, bot_set_team_mate_task_preference, CHAT_DESTINATION_TEAM,
    CHAT_DESTINATION_TELL,
};

/// `botVoiceChatPatrol`: dismiss the order, order state cleared.
pub fn bot_voice_chat_patrol(context: &mut GameAiContext, state: &mut BotState, client: i32) {
    state.decisionmaker = client;
    state.ltg_type = crate::behavior::q3::ai_definitions::BotLongTermGoal::NONE as i32;
    state.lead_time = 0.0;
    state.last_goal_ltg_type = 0;
    bot_initial_chat(context, state, "dismissed", &[]);
    context
        .library
        .chat
        .enter_chat(state.cs as usize, client, CHAT_DESTINATION_TELL, None);
    bot_voice_chat_only(context, state, -1, "onpatrol");
    crate::behavior::q3::ai_orders::bot_set_team_status(context, state);
    debug_print(context, state);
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

/// `botVoiceChatReturnFlag`.
pub fn bot_voice_chat_return_flag(context: &mut GameAiContext, state: &mut BotState, client: i32) {
    let missionpack = state.product == "missionpack";
    if context.game_type() != GT_CTF && !(missionpack && context.game_type() == GT_1FCTF) {
        return;
    }
    ordered_goal(
        context,
        state,
        client,
        crate::behavior::q3::ai_definitions::BotLongTermGoal::RETURNFLAG as i32,
        crate::behavior::q3::ai_definitions::CTF_RETURNFLAG_TIME as f64,
    );
    state.rush_base_away_time = 0.0;
    crate::behavior::q3::ai_orders::bot_set_team_status(context, state);
    debug_print(context, state);
}

/// `botVoiceChatStartLeader`.
pub fn bot_voice_chat_start_leader(context: &GameAiContext, state: &mut BotState, client: i32) {
    let name = client_name(context, client, 256);
    state.copy_team_leader_client_name(&name);
}

/// `botVoiceChatStopLeader`.
pub fn bot_voice_chat_stop_leader(context: &mut GameAiContext, state: &mut BotState, client: i32) {
    if folded(&state.team_leader.clone()) != folded(&client_name(context, client, 256)) {
        return;
    }
    state.clear_team_leader();
    if client < 0 || client >= context.command.not_leader.len() as i32 {
        panic!("BotVoiceChat_StopLeader: client outside notleader array");
    }
    context.command.not_leader[client as usize] = true;
}

/// `botVoiceChatWhoIsLeader`.
pub fn bot_voice_chat_who_is_leader(context: &mut GameAiContext, state: &BotState) {
    if context.game_type() < GT_TEAM
        || folded(&client_name(context, state.client, 256)) != folded(&state.team_leader.clone())
    {
        return;
    }
    bot_initial_chat(context, state, "iamteamleader", &[]);
    context
        .library
        .chat
        .enter_chat(state.cs as usize, 0, CHAT_DESTINATION_TEAM, None);
    bot_voice_chat_only(context, state, -1, "startleader");
}

fn task_preference(
    context: &mut GameAiContext,
    state: &BotState,
    client: i32,
    desired: i32,
    removed: i32,
) {
    let preference = (bot_get_team_mate_task_preference(context, client) & !removed) | desired;
    bot_set_team_mate_task_preference(context, client, preference);
    let name = easy_client_name(context, client, 36);
    bot_initial_chat(context, state, "keepinmind", &[Some(&name)]);
    context
        .library
        .chat
        .enter_chat(state.cs as usize, client, CHAT_DESTINATION_TELL, None);
    bot_voice_chat_only(context, state, client, "yes");
    context.library.actions.action(
        state.client as usize,
        crate::behavior::library::actions::flags::AFFIRMATIVE,
    );
}

/// `botVoiceChatWantOnDefense`.
pub fn bot_voice_chat_want_on_defense(context: &mut GameAiContext, state: &BotState, client: i32) {
    task_preference(
        context,
        state,
        client,
        crate::behavior::q3::ai_definitions::BotTeamTaskPreference::DEFENDER as i32,
        crate::behavior::q3::ai_definitions::BotTeamTaskPreference::ATTACKER as i32,
    );
}

/// `botVoiceChatWantOnOffense`.
pub fn bot_voice_chat_want_on_offense(context: &mut GameAiContext, state: &BotState, client: i32) {
    task_preference(
        context,
        state,
        client,
        crate::behavior::q3::ai_definitions::BotTeamTaskPreference::ATTACKER as i32,
        crate::behavior::q3::ai_definitions::BotTeamTaskPreference::DEFENDER as i32,
    );
}

/// `botVoiceChatCommand` dispatch: parse, check team, run handler.
pub fn bot_voice_chat_command(
    context: &mut GameAiContext,
    state: &mut BotState,
    mode: i32,
    voice_chat: &str,
) -> bool {
    if context.game_type() < GT_TEAM || mode == 0 {
        return false;
    }
    let Ok(parsed) = parse_voice_chat(voice_chat) else {
        return false;
    };
    if !crate::behavior::q3::ai_orders::bot_same_team_context(context, state, parsed.client) {
        return false;
    }
    let client = parsed.client;
    match parsed.command.as_str() {
        "getflag" => bot_voice_chat_get_flag(context, state, client),
        "offense" => bot_voice_chat_offense(context, state, client),
        "defend" => bot_voice_chat_defend(context, state, client),
        "defendflag" => bot_voice_chat_defend_flag(context, state, client, mode),
        "patrol" => bot_voice_chat_patrol(context, state, client),
        "camp" => bot_voice_chat_camp(context, state, client),
        "followme" => bot_voice_chat_follow_me(context, state, client),
        "followflagcarrier" => bot_voice_chat_follow_flag_carrier(context, state),
        "returnflag" => bot_voice_chat_return_flag(context, state, client),
        "startleader" => bot_voice_chat_start_leader(context, state, client),
        "stopleader" => bot_voice_chat_stop_leader(context, state, client),
        "whoisleader" => bot_voice_chat_who_is_leader(context, state),
        "wantondefense" => bot_voice_chat_want_on_defense(context, state, client),
        "wantonoffense" => bot_voice_chat_want_on_offense(context, state, client),
        _ => return false,
    }
    true
}

/// `locateRequester`: aim the team goal at a requester.
/// The area comes from the target bot's brain mirror (TS runs
/// the nav point-area probe; the nav host remains staged, so
/// non-bot targets locate as entity=-1).
fn locate_requester(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    client: i32,
) -> bool {
    state.team_goal.entity = -1;
    let info = context.observations.info(client);
    if info.valid {
        let area = if client >= 0 {
            context
                .states
                .get(client as usize)
                .map(|s| s.area_num)
                .unwrap_or(0)
        } else {
            0
        };
        if area != 0 {
            state.team_goal.entity = client;
            state.team_goal.area = area;
            state.team_goal.origin = info.origin;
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
        }
    }
    if state.team_goal.entity >= 0 {
        return true;
    }
    let name = crate::behavior::q3::ai_orders::easy_client_name(context, client, 36);
    crate::behavior::q3::ai_chat::bot_initial_chat(context, state, "whereareyou", &[Some(&name)]);
    context.library.chat.enter_chat(
        state.cs as usize,
        client,
        crate::behavior::q3::ai_team::CHAT_DESTINATION_TELL,
        None,
    );
    false
}

fn debug_print(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &crate::behavior::q3::ai_state::BotState,
) {
    if context.library.debug_build() {
        crate::behavior::q3::ai_command::bot_print_team_goal(context, state);
    }
}

/// `botVoiceChatCamp`.
pub fn bot_voice_chat_camp(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    client: i32,
) {
    use crate::behavior::q3::ai_definitions::{BotLongTermGoal, TEAM_CAMP_TIME};
    if !locate_requester(context, state, client) {
        return;
    }
    let time = context.time;
    ordered_goal(
        context,
        state,
        client,
        BotLongTermGoal::CAMPORDER as i32,
        TEAM_CAMP_TIME as f64,
    );
    // ordered_goal stamps time from a shared reader; normalize
    // order/team times from the face value.
    state.order_time = time;
    state.team_message_time = time + 2.0 * context.random();
    state.teammate = client;
    state.arrive_time = 0.0;
    crate::behavior::q3::ai_orders::bot_set_team_status(context, state);
    crate::behavior::q3::ai_orders::bot_remember_last_ordered_task(context, state);
    debug_print(context, state);
}

/// `botVoiceChatDefendFlag` (voice dispatch to defend).
pub fn bot_voice_chat_defend_flag(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    client: i32,
    mode: i32,
) {
    let _ = mode;
    bot_voice_chat_defend(context, state, client);
}

/// `botVoiceChatFollowMe`.
pub fn bot_voice_chat_follow_me(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
    client: i32,
) {
    use crate::behavior::q3::ai_definitions::{BotLongTermGoal, TEAM_ACCOMPANY_TIME};
    fn f(v: f64) -> f64 {
        v as f32 as f64
    }
    if !locate_requester(context, state, client) {
        return;
    }
    state.decisionmaker = client;
    state.ordered = true;
    state.order_time = f(context.time);
    state.teammate = client;
    state.teammate_visible_time = f(context.time);
    state.team_message_time = f(context.time + f(2.0 * context.random()));
    state.team_goal_time = f(context.time + TEAM_ACCOMPANY_TIME as f64);
    state.ltg_type = BotLongTermGoal::TEAMACCOMPANY as i32;
    state.formation_dist = 112.0;
    state.arrive_time = 0.0;
    crate::behavior::q3::ai_orders::bot_set_team_status(context, state);
    crate::behavior::q3::ai_orders::bot_remember_last_ordered_task(context, state);
    debug_print(context, state);
}

/// `botVoiceChatFollowFlagCarrier`.
pub fn bot_voice_chat_follow_flag_carrier(
    context: &mut crate::behavior::q3::ai_context::GameAiContext,
    state: &mut crate::behavior::q3::ai_state::BotState,
) {
    let carrier = crate::behavior::q3::ai_orders::bot_team_flag_carrier(context, state);
    if carrier >= 0 {
        bot_voice_chat_follow_me(context, state, carrier);
    }
    debug_print(context, state);
}

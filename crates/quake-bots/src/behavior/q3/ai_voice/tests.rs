// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for ai-voice parsing helpers.

use super::*;

#[test]
fn folded_matches_source() {
    assert_eq!(folded("GETFLAG"), "getflag");
    assert_eq!(folded("GetFlag\0junk"), "getflag");
    assert_eq!(folded(""), "");
}

#[test]
fn parse_voice_chat_matches_source() {
    let p = parse_voice_chat("0 2 0 getflag").unwrap();
    assert_eq!(p.client, 2);
    assert_eq!(p.command, "getflag");
    let p2 = parse_voice_chat("0 3 0 OFFENSE").unwrap();
    assert_eq!(p2.command, "offense");
    let p3 = parse_voice_chat("0 5 0 unknown").unwrap();
    assert_eq!(p3.command, "unknown");
    assert!(!voice_command_known("unknown"));
    assert!(voice_command_known("getflag"));
    assert!(voice_command_known("wantondefense"));
    // byte range guard
    assert!(parse_voice_chat("0 0 0 ç").is_ok());
}

#[test]
fn voice_getflag_and_defend() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    let mut context = GameAiContext::new();
    context.deathmatch.gametype = 4;
    context.deathmatch.ctf_red_flag.area = 1;
    context.deathmatch.ctf_blue_flag.area = 1;
    let mut state = BotState::new();
    super::bot_voice_chat_get_flag(&context, &mut state, 3);
    assert_eq!(state.decisionmaker, 3);
    assert!(state.ordered);
    assert_eq!(state.ltg_type, 4);
    assert_eq!(state.team_goal_time, 600.0);

    let mut state = BotState::new();
    context
        .configstrings
        .insert(544, "\\n\\D\\t\\1\\".to_string());
    state.client = 0;
    super::bot_voice_chat_defend(&context, &mut state, 2);
    assert_eq!(state.ltg_type, 3);
    assert_eq!(state.team_goal.area, 1);
    assert_eq!(state.defend_away_time, 0.0);

    // No flag areas: getflag is a no-op (returns before ordering).
    let mut noflag = GameAiContext::new();
    noflag.deathmatch.gametype = 4;
    let mut state = BotState::new();
    super::bot_voice_chat_get_flag(&noflag, &mut state, 3);
    assert!(!state.ordered);
}

#[test]
fn voice_dispatch_and_patrol() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    let mut context = GameAiContext::new();
    context.deathmatch.gametype = 4;
    context.deathmatch.ctf_red_flag.area = 1;
    context.deathmatch.ctf_blue_flag.area = 1;
    context
        .configstrings
        .insert(544, "\\n\\D\\t\\1\\".to_string());
    context
        .configstrings
        .insert(545, "\\n\\E\\t\\1\\".to_string());
    let mut state = BotState::new();
    state.client = 0;
    // getflag dispatch.
    let ok = super::bot_voice_chat_command(&mut context, &mut state, 1, "0 1 0 getflag");
    assert!(ok);
    assert_eq!(state.ltg_type, 4);
    assert!(state.ordered);
    // Unknown command -> false.
    assert!(!super::bot_voice_chat_command(
        &mut context,
        &mut state,
        1,
        "0 1 0 nope"
    ));
    // whoisleader with no team leader set -> false path via gate.
    state.team_leader = String::new();
    let ok = super::bot_voice_chat_command(&mut context, &mut state, 1, "0 0 0 whoisleader");
    assert!(ok);
    // wantondefense dispatches too, but its library action needs an
    // allocated input state (staged with the live library); the
    // preference leg alone is covered in ai_team tests.
}

#[test]
fn voice_follow_smoke() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_definitions::BotLongTermGoal;
    let mut context = GameAiContext::new();
    context.cvar("sv_maxclients").integer_value = 2;
    context.deathmatch.gametype = 4;
    context
        .configstrings
        .insert(544, "\\n\\A\\t\\2\\".to_string());
    context
        .configstrings
        .insert(545, "\\n\\B\\t\\2\\".to_string());
    let mut state = crate::behavior::q3::ai_state::BotState::new();
    state.client = 0;
    // Unobserved requester: locate fails, no state change.
    super::bot_voice_chat_follow_me(&mut context, &mut state, 1);
    assert_eq!(state.ltg_type, 0);
    // No flag carrier: no-op.
    super::bot_voice_chat_follow_flag_carrier(&mut context, &mut state);
    assert_eq!(state.ltg_type, 0);
    // Camp with unobserved requester: no-op.
    super::bot_voice_chat_camp(&mut context, &mut state, 1);
    assert_eq!(state.ltg_type, 0);
    // Observed requester with bot mirror area: follow lands.
    context.observations.update(1, None, 0.0);
    // seed the target bot's area mirror
    context.states.acquire(1).area_num = 5;
    context.observations.update(1, None, 0.0);
    // info still invalid (None update) -> still no-op.
    super::bot_voice_chat_follow_me(&mut context, &mut state, 1);
    assert_eq!(state.ltg_type, 0);
}

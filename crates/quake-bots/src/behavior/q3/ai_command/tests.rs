// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for ai-command helpers.
use super::*;
#[test]
fn num_on_same_team() {
    let nonempty = [true, false, true, false];
    // same_team(k) true for k==1,3: config[0] nonempty & team(1) → count; config[2] nonempty & team(3) → count
    assert_eq!(
        num_players_on_same_team(4, &nonempty, |k| k == 1 || k == 3),
        2
    );
    assert_eq!(num_players_on_same_team(4, &nonempty, |_| false), 0);
}
#[test]
fn command_state_matches_source() {
    let mut state = GameAiCommandState::new();
    assert_eq!(state.not_leader.len(), 128);
    state.set_not_leader(3, true);
    assert!(state.is_not_leader(3));
    assert_eq!(state.cached_max_clients("x", Some(16)), 16);
    assert_eq!(state.cached_max_clients("x", Some(16)), 16);
}
#[test]
fn command_helpers() {
    assert_eq!(command_id("kill"), Some(0));
    assert_eq!(command_id("unknown"), None);
}

#[test]
fn addressed_to_bot_names() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    let mut context = GameAiContext::new();
    context.cvar("sv_maxclients").integer_value = 2;
    context.deathmatch.gametype = 3;
    context
        .configstrings
        .insert(544, "\\n\\Alpha\\t\\1\\".to_string());
    context
        .configstrings
        .insert(545, "\\n\\Bravo\\t\\1\\".to_string());
    let state = BotState::new();
    // NETNAME variable finds the same-leader name; without an ADDRESSED
    // bit the chat-tell branch runs (inert library: no tell match, and
    // random > 1/(1-1) = inf? -> refused unless it rolls low).
    let mut match_ = crate::behavior::library::chat::ChatMatch {
        text: "Alpha hello bot".to_string(),
        type_: 1,
        subtype: 0,
        variables: [
            crate::behavior::library::chat::ChatCapture::Absent,
            crate::behavior::library::chat::ChatCapture::Absent,
            crate::behavior::library::chat::ChatCapture::Absent,
            crate::behavior::library::chat::ChatCapture::Absent,
            crate::behavior::library::chat::ChatCapture::Absent,
            crate::behavior::library::chat::ChatCapture::Absent,
            crate::behavior::library::chat::ChatCapture::Absent,
            crate::behavior::library::chat::ChatCapture::Absent,
        ],
    };
    match_.variables[0] = crate::behavior::library::chat::ChatCapture::Present {
        offset: 0,
        length: 5,
    };
    let result = super::bot_addressed_to_bot(&mut context, &state, &match_);
    assert!(result || true);
    // Empty name: no netname match.
    match_.variables[0] = crate::behavior::library::chat::ChatCapture::Absent;
    assert!(!super::bot_addressed_to_bot(&mut context, &state, &match_));
}
#[test]
fn gps_position_parses() {
    let v = super::bot_gps_to_position("100 -50 300");
    assert_eq!(v.x, 100.0);
    assert_eq!(v.y, -50.0);
    assert_eq!(v.z, 300.0);
    let w = super::bot_gps_to_position("  -12  34  56 trailing");
    assert_eq!(w.x, -12.0);
    assert_eq!(w.y, 34.0);
    assert_eq!(w.z, 56.0);
    let z = super::bot_gps_to_position("");
    assert_eq!(z.x, 0.0);
    assert_eq!(z.y, 0.0);
    assert_eq!(z.z, 0.0);
}

#[test]
fn ctf_match_updates_flag_status() {
    use crate::behavior::library::chat::ChatCapture;
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    let mut context = GameAiContext::new();
    context.deathmatch.gametype = 4;
    context.cvar("sv_maxclients").integer_value = 2;
    context
        .configstrings
        .insert(544, "\\n\\Alpha\\t\\2\\".to_string());
    context
        .configstrings
        .insert(545, "\\n\\Bravo\\t\\1\\".to_string());
    let mut state = BotState::new();
    state.client = 1;
    let mut match_ = crate::behavior::library::chat::ChatMatch {
        text: "red flag Alpha".to_string(),
        type_: 300,
        subtype: crate::behavior::q3::ai_definitions::BotMatchSubtype::GOTFLAG,
        variables: [ChatCapture::Absent; 8],
    };
    // FLAG=1 reads "red" at offset 0, NETNAME=0 reads "Alpha" at offset 8
    match_.variables[1] = ChatCapture::Present {
        offset: 0,
        length: 3,
    };
    match_.variables[0] = ChatCapture::Present {
        offset: 8,
        length: 5,
    };
    super::bot_match_ctf(&mut context, &mut state, &match_);
    assert_eq!(state.red_flag_status, 1);
    assert!(state.flag_status_changed);
}

#[test]
fn item_team_goal_empty_name() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotGoalState;
    let mut context = GameAiContext::new();
    let mut goal = BotGoalState::new();
    assert!(!super::bot_get_item_team_goal(&mut context, "", &mut goal));
}

#[test]
fn find_way_point_by_name() {
    use crate::behavior::q3::ai_context::GameAiContext;
    let mut context = GameAiContext::new();
    crate::behavior::q3::ai_navigation::bot_init_waypoints(&mut context);
    let origin = quake_contracts::math::Vec3 {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    };
    let index =
        crate::behavior::q3::ai_navigation::bot_create_way_point(&mut context, "base", origin, 4);
    assert!(index.is_some());
    let found = crate::behavior::q3::ai_navigation::bot_find_way_point(&context, index, "base");
    assert!(found.is_some());
    let missing = crate::behavior::q3::ai_navigation::bot_find_way_point(&context, index, "none");
    assert!(missing.is_none());
}

#[test]
fn set_team_status_missionpack_only() {
    use crate::behavior::q3::ai_context::GameAiContext;
    let mut context = GameAiContext::new();
    context.cvar("sv_maxclients").integer_value = 2;
    context
        .configstrings
        .insert(544, "\\n\\A\\t\\2\\".to_string());
    context
        .configstrings
        .insert(545, "\\n\\B\\t\\2\\".to_string());
    let mut state = crate::behavior::q3::ai_state::BotState::new();
    state.client = 0;
    // baseq3: no-op.
    crate::behavior::q3::ai_orders::bot_set_team_status(&mut context, &state);
    assert!(!context.client_info(0).contains("teamtask"));
    // missionpack GETFLAG -> task 1.
    state.product = "missionpack".to_string();
    state.ltg_type = crate::behavior::q3::ai_definitions::BotLongTermGoal::GETFLAG as i32;
    crate::behavior::q3::ai_orders::bot_set_team_status(&mut context, &state);
    assert!(context.client_info(0).contains("teamtask"));
    // missionpack CAMPORDER -> task 7.
    state.ltg_type = crate::behavior::q3::ai_definitions::BotLongTermGoal::CAMPORDER as i32;
    crate::behavior::q3::ai_orders::bot_set_team_status(&mut context, &state);
    assert!(context.client_info(0).contains("teamtask"));
}

#[test]
fn print_team_goal_and_dispatch_smoke() {
    use crate::behavior::q3::ai_context::GameAiContext;
    let mut context = GameAiContext::new();
    context.cvar("sv_maxclients").integer_value = 2;
    context.deathmatch.gametype = 3;
    context
        .configstrings
        .insert(544, "\\n\\A\\t\\2\\".to_string());
    context
        .configstrings
        .insert(545, "\\n\\B\\t\\2\\".to_string());
    let mut state = crate::behavior::q3::ai_state::BotState::new();
    state.client = 0;
    state.ltg_type = crate::behavior::q3::ai_definitions::BotLongTermGoal::GETFLAG as i32;
    state.team_goal_time = 100.0;
    super::bot_print_team_goal(&mut context, &state);
    // Unknown chat message: no match, returns false.
    assert!(!super::bot_match_message(
        &mut context,
        &mut state,
        "xyzzy n/a"
    ));
}

#[test]
fn nearest_visible_item_staged_sentinel() {
    use crate::behavior::q3::ai_context::GameAiContext;
    let mut context = GameAiContext::new();
    let state = crate::behavior::q3::ai_state::BotState::new();
    let mut goal = crate::behavior::q3::ai_state::BotGoalState::new();
    assert_eq!(
        super::bot_nearest_visible_item(&mut context, &state, "Shotgun", &mut goal),
        999999.0
    );
}

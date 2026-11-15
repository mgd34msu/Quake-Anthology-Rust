// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for ai-chat pure helpers.

use super::*;

#[test]
fn chat_time_constant() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    let mut context = GameAiContext::new();
    let state = BotState::new();
    assert_eq!(bot_chat_time(&mut context, &state), 2);
}
#[test]
fn chat_position_inventory() {
    assert_eq!(CHAT_POSITION_INVENTORY.len(), 5);
    let mut inv = vec![0; 256];
    assert!(bot_valid_chat_position_inventory(false, &inv));
    inv[35] = 1;
    assert!(!bot_valid_chat_position_inventory(false, &inv));
    assert!(bot_valid_chat_position_inventory(true, &inv));
}
#[test]
fn rankings_helpers() {
    assert!(bot_is_first_in_rankings(10, &[Some(10), Some(5), None]));
    assert!(!bot_is_first_in_rankings(5, &[Some(10)]));
    assert!(bot_is_last_in_rankings(-5, &[Some(-5), Some(0), None]));
    assert!(!bot_is_last_in_rankings(0, &[Some(-5)]));
    assert_eq!(ranked_client(true, &[Some(1), Some(9), Some(3)]), 1);
    assert_eq!(ranked_client(false, &[Some(1), Some(9), Some(3)]), 0);
    assert_eq!(ranked_client(true, &[None, None]), 0);
}
#[test]
fn weapon_name_for_means_of_death() {
    assert_eq!(bot_weapon_name_for_means_of_death(1, false), "Gauntlet");
    assert_eq!(
        bot_weapon_name_for_means_of_death(6, false),
        "Rocket Launcher"
    );
    assert_eq!(bot_weapon_name_for_means_of_death(12, false), "BFG10K");
    assert_eq!(bot_weapon_name_for_means_of_death(23, true), "Nailgun");
    assert_eq!(bot_weapon_name_for_means_of_death(23, false), "Grapple");
    assert_eq!(bot_weapon_name_for_means_of_death(24, true), "Chaingun");
    assert_eq!(
        bot_weapon_name_for_means_of_death(24, false),
        "[unknown weapon]"
    );
    assert_eq!(
        bot_weapon_name_for_means_of_death(99, true),
        "[unknown weapon]"
    );
}
#[test]
fn chat_state_matches_source() {
    assert_eq!(TIME_BETWEEN_CHATTING, 25);
    assert_eq!(INVALID_VARIABLE, "[invalid var]");
    let mut state = GameAiChatState::new();
    assert_eq!(
        state.cached_max_clients("BotNumActivePlayers", Some(16)),
        16
    );
    assert_eq!(
        state.cached_max_clients("BotNumActivePlayers", Some(16)),
        16
    );
    let mut state2 = GameAiChatState::new();
    assert_eq!(state2.cached_max_clients("x", Some(256)), 128);
    assert_eq!(state2.cached_max_clients("y", None), 0);
}

#[test]
fn initial_chat_smoke() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    let mut context = GameAiContext::new();
    context.deathmatch.gametype = 1;
    let state = BotState::new();
    // Inert library: no state for the handle, so this is a no-op (no panic).
    super::bot_initial_chat(&mut context, &state, "game_enter", &[Some("n"), None]);
    super::bot_initial_chat(&mut context, &state, "game_exit", &[]);
}

#[test]
fn active_players_and_opponent_names() {
    use crate::behavior::q3::ai_context::GameAiContext;
    let mut context = GameAiContext::new();
    context.cvar("sv_maxclients").integer_value = 4;
    context.deathmatch.gametype = 1;
    // client 0: named player; client 1: spectator; client 2/3: absent
    context
        .configstrings
        .insert(544, "\\n\\Ax\\t\\2\\".to_string());
    context
        .configstrings
        .insert(545, "\\n\\Ay\\t\\3\\".to_string());
    assert!(super::active_player(&context, 0));
    assert!(!super::active_player(&context, 1));
    assert!(!super::active_player(&context, 2));
    assert_eq!(super::bot_num_active_players(&mut context), 1);
    let mut state = crate::behavior::q3::ai_state::BotState::new();
    state.client = 0;
    // Only client 0 active: no opponents, falls back to client 0's name.
    let name = super::bot_random_opponent_name(&mut context, &state);
    assert_eq!(name, "ax");
    // Out-of-range client names.
    let name = crate::behavior::q3::ai_orders::client_name(&context, 500, 36);
    assert_eq!(name, "[client out of range]");
}

#[test]
fn chat_exit_and_start_gates() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    let mut context = GameAiContext::new();
    context.cvar("sv_maxclients").integer_value = 2;
    // bot_fastchat on: randomRefused always false; bot_nochat off.
    context.cvar("bot_fastchat").integer_value = 1;
    context.deathmatch.gametype = 0;
    context
        .configstrings
        .insert(544, "\\n\\A\\t\\2\\".to_string());
    context
        .configstrings
        .insert(545, "\\n\\B\\t\\2\\".to_string());
    let mut state = BotState::new();
    state.client = 0;
    state.last_chat_time = -100.0;
    assert!(super::bot_chat_exit_game(&mut context, &mut state));
    assert_eq!(state.last_chat_time, 0.0);
    assert_eq!(
        state.chat_to,
        crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL
    );
    // Team mode: start level issues vtaunt (inert library) and returns false.
    context.deathmatch.gametype = 3;
    let mut state = BotState::new();
    state.client = 0;
    state.last_chat_time = -100.0;
    assert!(!super::bot_chat_start_level(&mut context, &mut state));
}

#[test]
fn chat_death_paths() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    let mut context = GameAiContext::new();
    context.cvar("sv_maxclients").integer_value = 2;
    context.cvar("bot_fastchat").integer_value = 1;
    context.deathmatch.gametype = 0;
    context
        .configstrings
        .insert(544, "\\n\\A\\t\\2\\".to_string());
    context
        .configstrings
        .insert(545, "\\n\\B\\t\\2\\".to_string());
    let mut state = BotState::new();
    state.client = 0;
    state.last_chat_time = -100.0;
    state.last_killed_by = 1;
    // Death branch: fires (inert library no-ops).
    assert!(super::bot_chat_death(&mut context, &mut state));
    assert_eq!(
        state.chat_to,
        crate::behavior::q3::ai_team::CHAT_DESTINATION_ALL
    );
    // bot_nochat set: refused.
    context.cvar("bot_nochat").integer_value = 1;
    state.last_chat_time = -100.0;
    assert!(!super::bot_chat_death(&mut context, &mut state));
}

#[test]
fn chat_hit_family_gates() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    fn setup() -> (GameAiContext, BotState) {
        let mut context = GameAiContext::new();
        context.cvar("sv_maxclients").integer_value = 3;
        context.cvar("bot_fastchat").integer_value = 1;
        context.deathmatch.gametype = 0;
        context
            .configstrings
            .insert(544, "\\n\\A\\t\\2\\".to_string());
        context
            .configstrings
            .insert(545, "\\n\\B\\t\\2\\".to_string());
        context
            .configstrings
            .insert(546, "\\n\\C\\t\\2\\".to_string());
        let mut state = BotState::new();
        state.client = 0;
        state.last_chat_time = -100.0;
        state.last_hurt_client = 1;
        state.last_hurt_mod = 6;
        (context, state)
    }
    let (mut context, mut state) = setup();
    assert!(super::bot_chat_hit_talking(&mut context, &mut state));
    let (mut context, mut state) = setup();
    assert!(super::bot_chat_hit_no_death(&mut context, &mut state));
    let (mut context, mut state) = setup();
    state.enemy = 1;
    assert!(super::bot_chat_hit_no_kill(&mut context, &mut state));
    // Self-hurt refused.
    let (mut context, mut state) = setup();
    state.last_hurt_client = 0;
    assert!(!super::bot_chat_hit_talking(&mut context, &mut state));
    assert!(!super::bot_chat_hit_no_death(&mut context, &mut state));
    // Team mode refused.
    let (mut context, mut state) = setup();
    context.deathmatch.gametype = 3;
    assert!(!super::bot_chat_hit_talking(&mut context, &mut state));
}

#[test]
fn chat_enter_end_test_smoke() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    let mut context = GameAiContext::new();
    context.cvar("sv_maxclients").integer_value = 2;
    context.cvar("bot_fastchat").integer_value = 1;
    context.deathmatch.gametype = 0;
    context
        .configstrings
        .insert(544, "\\n\\A\\t\\2\\".to_string());
    context
        .configstrings
        .insert(545, "\\n\\B\\t\\2\\".to_string());
    let mut state = BotState::new();
    state.client = 0;
    state.last_chat_time = -100.0;
    assert!(super::bot_chat_enter_game(&mut context, &mut state));
    state.last_chat_time = -100.0;
    assert!(super::bot_chat_end_level(
        &mut context,
        &mut state,
        10,
        &[Some(10), Some(5)]
    ));
    // Team mode: vtaunt path returns true.
    context.deathmatch.gametype = 3;
    state.last_chat_time = -100.0;
    assert!(super::bot_chat_end_level(
        &mut context,
        &mut state,
        10,
        &[Some(10), Some(5)]
    ));
    // Test: inert library, no panic.
    super::bot_chat_test(&mut context, &state, &[Some(3), Some(1)]);
    assert_eq!(super::bot_chat_time(&mut context, &state), 2);
}

#[test]
fn rankings_chat_wrappers_smoke() {
    use crate::behavior::q3::ai_chat::{
        bot_first_client_in_rankings, bot_last_client_in_rankings, ChatHost,
    };
    use crate::behavior::q3::ai_context::GameAiContext;
    struct Host {
        scores: std::collections::HashMap<i32, i32>,
    }
    impl ChatHost for Host {
        fn client_score(&self, client: i32) -> i32 {
            *self.scores.get(&client).unwrap_or(&0)
        }
        fn entity_visible_enemy(
            &self,
            _state: &crate::behavior::q3::ai_state::BotState,
            _client: i32,
        ) -> f64 {
            0.0
        }
    }
    let mut context = GameAiContext::new();
    context.cvar("sv_maxclients").integer_value = 2;
    context
        .configstrings
        .insert(544, "\\n\\alice\\t\\1".to_string());
    context
        .configstrings
        .insert(545, "\\n\\bob\\t\\1".to_string());
    let host = Host {
        scores: [(0, 10), (1, 20)].into_iter().collect(),
    };
    assert_eq!(bot_first_client_in_rankings(&host, &mut context), "bob");
    assert_eq!(bot_last_client_in_rankings(&host, &mut context), "alice");
}

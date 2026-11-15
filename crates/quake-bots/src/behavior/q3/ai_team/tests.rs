// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for ai-team state.

use super::*;

#[test]
fn valid_team_leader() {
    assert!(bot_valid_team_leader("bob", 3));
    assert!(!bot_valid_team_leader("", 3));
    assert!(!bot_valid_team_leader("bob", -1));
}
#[test]
fn task_preference_roundtrip() {
    let mut state = GameAiTeamState::new();
    state.set_task_preference(3, 1, "bob");
    assert_eq!(state.get_task_preference(3, "BOB"), 1);
    assert_eq!(state.get_task_preference(3, "alice"), 0);
    assert_eq!(state.get_task_preference(9, "nobody"), 0);
    let mut mates = [1, 2, 3, 4];
    let prefs = [0, 2, 0, 0, 1];
    assert_eq!(sort_by_task_preference(&mut mates, 4, &prefs), 4);
    assert_eq!(mates, [4, 2, 3, 1]);
}
#[test]
fn team_state_matches_source() {
    assert_eq!(CS_PLAYERS, 544);
    assert_eq!(MAX_CLIENTS, 128);
    let state = GameAiTeamState::new();
    assert_eq!(state.task_preferences.len(), 128);
    assert_eq!(state.element(0).preference, 0);
}

#[test]
fn team_mates_and_task_preferences() {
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
    context
        .configstrings
        .insert(546, "\\n\\C\\t\\2\\".to_string());
    let mut state = BotState::new();
    state.client = 0;
    let mates = super::team_mates(&context, &state, 4);
    assert_eq!(mates, vec![0, 1]);
    assert_eq!(super::bot_num_team_mates(&mut context, &state), 2);
    // Task preference set/get with the client name.
    super::bot_set_team_mate_task_preference(&mut context, 1, 1);
    assert_eq!(super::bot_get_team_mate_task_preference(&context, 1), 1);
    let mut mates = vec![0, 1, 2];
    let n = super::bot_sort_team_mates_by_task_preference(&context, &mut mates, 3);
    assert_eq!(&mates[..n], [1, 0, 2]);
}

#[test]
fn ctf_orders_dispatch_and_groups() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    // Inert library: issuing is a no-op; the splits are observable only
    // through not panicking. State with one teammate exits immediately.
    let mut context = GameAiContext::new();
    context.deathmatch.gametype = 4;
    let mut state = BotState::new();
    state.num_teammates = 1;
    state.flag_carrier = -1;
    super::bot_ctf_orders_both_flags_not_at_base(&mut context, &state, &[0]);
    state.num_teammates = 3;
    state.red_flag_status = 1;
    state.blue_flag_status = 1;
    super::bot_ctf_orders(&mut context, &state, &[0, 1, 2]);
    super::bot_create_group(&mut context, &state, &[0, 1, 2], 2);
    assert_eq!(super::count_role(4, 0.4, 4), 2);
    assert_eq!(super::count_role(5, 0.5, 5), 3);
}

#[test]
fn one_fctf_and_obelisk_dispatch() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    let mut context = GameAiContext::new();
    let mut state = BotState::new();
    state.flag_carrier = 0;
    state.neutral_flag_status = 1;
    super::bot_1fctf_orders(&mut context, &state, &[0, 1, 2]);
    super::bot_obelisk_orders(&mut context, &state, &[0, 1]);
    super::bot_harvester_orders(&mut context, &state, &[0, 1, 2, 3]);
}

#[test]
fn team_orders_pairs() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    let mut context = GameAiContext::new();
    context.cvar("sv_maxclients").integer_value = 5;
    context.deathmatch.gametype = 3;
    for i in 0..5 {
        context
            .configstrings
            .insert(544 + i, format!("\\n\\P{}\\t\\1\\", i));
    }
    let mut state = BotState::new();
    state.client = 0;
    super::bot_team_orders(&mut context, &state);
    assert_eq!(context.team.team_orders_max_clients, 5);
}

#[test]
fn team_ai_leadership_smoke() {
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
    context.states.acquire(0).inuse = true;
    context.states.acquire(1).inuse = true;
    let mut state = crate::behavior::q3::ai_state::BotState::new();
    state.client = 0;
    // No leader: ask/become timers arm; no crash.
    super::bot_team_ai(&mut context, &mut state);
    assert!(state.ask_team_leader_time != 0.0 || state.become_team_leader_time != 0.0);
    // IPCC: GT_TEAM leader self.
    context.deathmatch.gametype = 3;
    state.team_leader = "A".to_string();
    state.num_teammates = -1;
    super::bot_team_ai(&mut context, &mut state);
    assert_eq!(state.num_teammates, 2);
}

#[test]
fn travel_sort_smoke() {
    use crate::behavior::q3::ai_context::GameAiContext;
    struct Host;
    impl crate::behavior::q3::ai_navigation::MovementHost for Host {
        fn point_area(&self, _origin: quake_contracts::math::Vec3) -> i32 {
            3
        }
        fn trace_areas(
            &self,
            _start: quake_contracts::math::Vec3,
            _end: quake_contracts::math::Vec3,
            _maximum: i64,
        ) -> Vec<(i32, quake_contracts::math::Vec3)> {
            vec![]
        }
        fn trace(
            &self,
            _start: quake_contracts::math::Vec3,
            _end: quake_contracts::math::Vec3,
            _pass_entity: i32,
            _mask: i32,
        ) -> crate::behavior::q3::game_host::ServerTraceResult {
            crate::behavior::q3::game_host::ServerTraceResult {
                solidity: "empty",
                fraction: 1.0,
                entity_num: -1,
                end: quake_contracts::math::Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
            }
        }
        fn point_contents(&self, _point: quake_contracts::math::Vec3) -> i32 {
            0
        }
        fn move_to_goal(
            &self,
            _result: &mut crate::behavior::q3::movement_state::BotMoveResult,
            _handle: i32,
            _goal: &crate::behavior::library::goals::BotGoal,
            _travel_flags: i32,
        ) {
        }
        fn move_in_direction(
            &self,
            _handle: i32,
            _direction: quake_contracts::math::Vec3,
            _speed: f64,
            _move_type: i32,
        ) -> bool {
            false
        }
        fn characteristic(
            &self,
            _state: &crate::behavior::q3::ai_state::BotState,
            _index: crate::behavior::library::character::Characteristic,
        ) -> f64 {
            0.0
        }
        fn random(&self) -> f64 {
            0.0
        }
        fn crandom(&self) -> f64 {
            0.0
        }
        fn weapon_melee(&self, _state: &crate::behavior::q3::ai_state::BotState) -> bool {
            false
        }
        fn time(&self) -> f64 {
            0.0
        }
        fn player_state(
            &self,
            _state: &crate::behavior::q3::ai_state::BotState,
        ) -> crate::behavior::q3::ai_navigation::MovePlayerState {
            crate::behavior::q3::ai_navigation::MovePlayerState {
                origin: quake_contracts::math::Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                velocity: quake_contracts::math::Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                ground_entity_num: -1,
                pm_flags: 0,
                pm_time: 0,
                viewheight: 56.0,
                weapon: 0,
            }
        }
        fn enemy_origin(&self, _entity: i32) -> quake_contracts::math::Vec3 {
            quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            }
        }
        fn travel_time(
            &self,
            state: &crate::behavior::q3::ai_state::BotState,
            _goal_area: i32,
            _flags: i32,
        ) -> i32 {
            state.origin.x as i32
        }
        fn area_reachability(&self, _area: i32) -> i32 {
            1
        }
    }
    let mut context = GameAiContext::new();
    context.cvar("sv_maxclients").integer_value = 3;
    context.deathmatch.gametype = 4;
    context.deathmatch.ctf_red_flag.area = 7;
    context
        .configstrings
        .insert(544, "\\n\\A\\t\\2\\".to_string());
    context
        .configstrings
        .insert(545, "\\n\\B\\t\\2\\".to_string());
    context
        .configstrings
        .insert(546, "\\n\\C\\t\\2\\".to_string());
    let state = crate::behavior::q3::ai_state::BotState::new();
    assert_eq!(
        super::bot_client_travel_time_to_goal(&Host, &context, 1, 7),
        0
    );
    let mut teammates: Vec<i32> = Vec::new();
    let count = super::bot_sort_team_mates_by_base_travel_time(
        &Host,
        &mut context,
        &state,
        &mut teammates,
        10,
    );
    assert_eq!(count, 3);
    assert_eq!(teammates.len(), 3);
}

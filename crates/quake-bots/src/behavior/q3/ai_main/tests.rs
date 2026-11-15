// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for ai-main helpers.
use super::*;
#[test]
fn remove_color_sequences() {
    assert_eq!(remove_color_escape_sequences("hi^1there"), "hithere");
    assert_eq!(remove_color_escape_sequences("a^^b"), "a^");
}
#[test]
fn setup_cvar_tables() {
    assert_eq!(SETUP_CVARS.len(), 8);
    assert_eq!(SETUP_CVARS[0], ("bot_thinktime", "100"));
    assert_eq!(INTERBREED_CVARS.len(), 4);
    assert_eq!(INTERBREED_CVARS[1], ("bot_interbreedbots", "10"));
}
#[test]
fn frame_helpers() {
    assert_eq!(AI_FRAMES_PER_SECOND, 20.0);
    assert_eq!(ticks_per_frame(1.0), 20.0);
}

#[test]
fn think_clock_matches_oracle() {
    let mut clock = GameAiClock::new();
    assert_eq!(GameAiClock::validate_frame_time(123456), Ok(123456));
    assert_eq!(
        GameAiClock::validate_frame_time(i32::MIN as i64),
        Ok(i32::MIN)
    );
    assert!(GameAiClock::validate_frame_time(i32::MAX as i64 + 1).is_err());
    assert!(GameAiClock::validate_frame_time(i32::MIN as i64 - 1).is_err());
    // Thinktime clamps at 200; first set is a reschedule, repeat is not.
    assert!(clock.set_thinktime(500));
    assert_eq!(clock.thinktime_ms, 200);
    assert!(!clock.set_thinktime(200));
    assert!(clock.set_thinktime(100));
    assert_eq!(clock.last_bot_think_time, 100);
    // First frame: elapsed 50 < thinktime 100 -> library not due.
    let window = clock.start_frame(50);
    assert_eq!(window.elapsed_ms, 50);
    assert_eq!(window.think_time_ms, 100);
    assert!(!window.library_due);
    // Second frame at 150: residual 150 >= 100 -> library due once.
    let window = clock.start_frame(150);
    assert_eq!(window.elapsed_ms, 100);
    assert_eq!(window.think_time_ms, 100);
    assert!(window.library_due);
    // Per-bot residual: below interval no fire, then fire + subtract.
    let mut residual = 60;
    assert!(!clock.bot_think_due(&mut residual, 30, 100));
    assert_eq!(residual, 90);
    assert!(clock.bot_think_due(&mut residual, 30, 100));
    assert_eq!(residual, 20);
    // Schedule residuals spread bots evenly; zero bots errors.
    assert_eq!(GameAiClock::schedule_residual(100, 0, 2).unwrap(), 0);
    assert_eq!(GameAiClock::schedule_residual(100, 1, 2).unwrap(), 50);
    assert!(GameAiClock::schedule_residual(100, 0, 0).is_err());
}

#[test]
fn team_leader_matches_oracle() {
    use crate::behavior::q3::ai_state::BotStateStore;
    let mut states = BotStateStore::new();
    states.acquire(3).inuse = true;
    let mut state = crate::behavior::q3::ai_state::BotState::new();
    state.team_leader = "alice".to_string();
    let resolve = |name: &str| if name == "alice" { 3 } else { -1 };
    assert!(bot_team_leader(&states, resolve, &state));
    state.team_leader = "nobody".to_string();
    assert!(!bot_team_leader(&states, resolve, &state));
    // Name resolves but the cell is empty.
    state.team_leader = "alice".to_string();
    states.clear();
    assert!(!bot_team_leader(&states, resolve, &state));
}

#[test]
fn session_round_trip_matches_oracle() {
    let mut state = crate::behavior::q3::ai_state::BotState::new();
    state.last_goal_decisionmaker = 7;
    state.last_goal_ltg_type = 4;
    state.last_goal_teammate = 9;
    state.last_goal_team_goal.area = 11;
    state.last_goal_team_goal.entity = 13;
    state.last_goal_team_goal.flags = 1;
    state.last_goal_team_goal.item_info = 2;
    state.last_goal_team_goal.number = 3;
    state.last_goal_team_goal.origin = quake_contracts::math::Vec3 {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    };
    let text = write_session(&state);
    let mut fresh = crate::behavior::q3::ai_state::BotState::new();
    read_session(&text, &mut fresh);
    assert_eq!(fresh.last_goal_decisionmaker, 7);
    assert_eq!(fresh.last_goal_ltg_type, 4);
    assert_eq!(fresh.last_goal_teammate, 9);
    assert_eq!(fresh.last_goal_team_goal.area, 11);
    assert_eq!(fresh.last_goal_team_goal.entity, 13);
    assert_eq!(
        fresh.last_goal_team_goal.origin,
        state.last_goal_team_goal.origin
    );
    // Source goal numbers clear the goal and reset the session triple.
    let mut sourced_state = crate::behavior::q3::ai_state::BotState::new();
    sourced_state.last_goal_decisionmaker = -5;
    sourced_state.last_goal_ltg_type = 4;
    sourced_state.last_goal_teammate = 6;
    sourced_state.last_goal_team_goal.number = 1073741824;
    let sourced = write_session(&sourced_state);
    let mut cleared = crate::behavior::q3::ai_state::BotState::new();
    read_session(&sourced, &mut cleared);
    assert_eq!(cleared.last_goal_team_goal.number, 0);
    assert_eq!(cleared.last_goal_decisionmaker, 0);
    // Empty text parses to zeros without error.
    let mut blank = crate::behavior::q3::ai_state::BotState::new();
    read_session("", &mut blank);
    assert_eq!(blank.last_goal_decisionmaker, 0);
    // Negative integers survive; past-end offsets error.
    let mut offset = 99usize;
    assert_eq!(
        read_session_integer("-12", &mut offset),
        Err("Bot session scan reads past its source string".to_string())
    );
    let mut offset = 0usize;
    assert_eq!(read_session_integer("-12 34", &mut offset), Ok(-12));
    assert_eq!(offset, 4);
    let mut offset = 0usize;
    assert_eq!(read_session_integer("+7", &mut offset), Ok(7));
}

struct StubAiHost {
    reset: std::cell::Cell<bool>,
    usercmd: std::cell::Cell<bool>,
}

impl crate::behavior::q3::ai_main::AiHost for StubAiHost {
    fn cur_player(
        &self,
        _state: &crate::behavior::q3::ai_state::BotState,
    ) -> crate::behavior::q3::ai_navigation::MovePlayerState {
        crate::behavior::q3::ai_navigation::MovePlayerState {
            origin: quake_contracts::math::Vec3 {
                x: 5.0,
                y: 6.0,
                z: 7.0,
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
    fn reset_input(&self, state: &mut crate::behavior::q3::ai_state::BotState) {
        self.reset.set(true);
        state.viewangle_speed = quake_contracts::math::Vec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        };
        state.viewangles = quake_contracts::math::Vec3 {
            x: 10.0,
            y: 20.0,
            z: 30.0,
        };
    }
    fn copy_player_state(&self, _state: &mut crate::behavior::q3::ai_state::BotState) {}
    fn next_console_message(&self, _state: &mut crate::behavior::q3::ai_state::BotState) -> bool {
        false
    }
    fn user_command(&self, _state: &mut crate::behavior::q3::ai_state::BotState) {
        self.usercmd.set(true);
    }
    fn choose_weapon(&self, _state: &mut crate::behavior::q3::ai_state::BotState) {}
    fn time(&self) -> f64 {
        20.0
    }
}

#[test]
fn game_ai_think_matches_oracle() {
    use crate::behavior::q3::ai_decision::*;
    let mut ai = GameAi::new();
    {
        let state = ai.context.states.acquire(1);
        state.inuse = true;
        state.client = 1;
        state.entity_num = 1;
        state.ai_node = Some(crate::behavior::q3::ai_state::AiNode::Stand);
        state.stand_find_enemy_time = 100.0;
        state.stand_time = 10.0;
        state.set_inventory(
            crate::behavior::q3::ai_definitions::BotInventory::HEALTH as usize,
            100,
        );
        let mut host = StubAiHost {
            reset: std::cell::Cell::new(false),
            usercmd: std::cell::Cell::new(false),
        };
        ai.ai(&mut host, 1, 0.05);
        assert!(host.reset.get());
        assert!(host.usercmd.get());
    }
    assert_eq!(ai.clock.thinktime_ms, 0);
    // stand_time 10 < time 20: the stand node times out to seek-ltg.
    assert_eq!(
        ai.context.states.get(1).expect("state").ai_node,
        Some(crate::behavior::q3::ai_state::AiNode::SeekLtg)
    );
}

use crate::behavior::library::character::Characteristic;
use crate::behavior::library::goals::BotGoal;
use crate::behavior::q3::ai_combat::*;
use crate::behavior::q3::ai_decision::*;
use crate::behavior::q3::ai_navigation::{MovePlayerState, MovementHost};
use crate::behavior::q3::ai_state::BotState;
use crate::behavior::q3::game_host::ServerTraceResult;
use crate::behavior::q3::movement_state::BotMoveResult;
use crate::behavior::q3::observations::AasEntityInfo;
use quake_contracts::math::Vec3;

impl crate::behavior::q3::ai_combat::CombatHost for StubAiHost {
    fn entity_info(&self, entity: i32) -> AasEntityInfo {
        AasEntityInfo::empty(entity)
    }
    fn entity_is_dead(&self, _info: &AasEntityInfo) -> bool {
        false
    }
    fn same_team(&self, _client: i32) -> bool {
        false
    }
    fn characteristic(&self, _state: &BotState, _index: i32) -> f64 {
        0.7
    }
    fn time(&self) -> f64 {
        20.0
    }
    fn missionpack(&self) -> bool {
        false
    }
    fn gametype(&self) -> i32 {
        0
    }
    fn maxclients(&self) -> i32 {
        8
    }
    fn last_teleport_time(&self) -> f64 {
        0.0
    }
    fn last_teleport_origin(&self) -> Vec3 {
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }
    }
    fn obelisk_goal(&self, _red_team: bool) -> i32 {
        -1
    }
    fn obelisk_origin(&self, _red_team: bool) -> Vec3 {
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }
    }
    fn point_contents(&self, _point: Vec3) -> i32 {
        0
    }
    fn trace(&self, _start: Vec3, end: Vec3, pass_entity: i32, _mask: i32) -> ServerTraceResult {
        ServerTraceResult {
            solidity: "clear",
            fraction: 1.0,
            entity_num: pass_entity,
            end,
        }
    }
    fn team(&self, _state: &BotState) -> i32 {
        0
    }
    fn carrying_objective(&self, _state: &BotState) -> bool {
        false
    }
    fn aggression(&self, _state: &BotState) -> f64 {
        100.0
    }
    fn feeling_bad(&self, _state: &BotState) -> i32 {
        0
    }
    fn battle_retreat(&self, _state: &mut BotState, _origin: Vec3) -> bool {
        false
    }
}

impl MovementHost for StubAiHost {
    fn point_area(&self, _origin: Vec3) -> i32 {
        1
    }
    fn trace_areas(&self, _start: Vec3, _end: Vec3, _maximum: i64) -> Vec<(i32, Vec3)> {
        Vec::new()
    }
    fn trace(&self, _start: Vec3, end: Vec3, pass_entity: i32, _mask: i32) -> ServerTraceResult {
        ServerTraceResult {
            solidity: "clear",
            fraction: 1.0,
            entity_num: pass_entity,
            end,
        }
    }
    fn point_contents(&self, _point: Vec3) -> i32 {
        0
    }
    fn move_to_goal(
        &self,
        _result: &mut BotMoveResult,
        _handle: i32,
        _goal: &BotGoal,
        _travel_flags: i32,
    ) {
    }
    fn move_in_direction(
        &self,
        _handle: i32,
        _direction: Vec3,
        _speed: f64,
        _move_type: i32,
    ) -> bool {
        true
    }
    fn characteristic(&self, _state: &BotState, _index: Characteristic) -> f64 {
        0.7
    }
    fn random(&self) -> f64 {
        0.5
    }
    fn crandom(&self) -> f64 {
        0.5
    }
    fn weapon_melee(&self, _state: &BotState) -> bool {
        false
    }
    fn time(&self) -> f64 {
        20.0
    }
    fn player_state(&self, _state: &BotState) -> MovePlayerState {
        MovePlayerState {
            origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            velocity: Vec3 {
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
    fn enemy_origin(&self, _entity: i32) -> Vec3 {
        Vec3 {
            x: 100.0,
            y: 0.0,
            z: 0.0,
        }
    }

    fn travel_time(
        &self,
        _state: &crate::behavior::q3::ai_state::BotState,
        _goal_area: i32,
        _flags: i32,
    ) -> i32 {
        0
    }
    fn area_reachability(&self, _area: i32) -> i32 {
        1
    }
}

impl DecisionHost for StubAiHost {
    fn client_name(&self, _client: i32, _max: usize) -> String {
        "bot".to_string()
    }
    fn time(&self) -> f64 {
        20.0
    }
    fn random(&self) -> f64 {
        0.5
    }
    fn reset_state(&self, state: &mut BotState) {
        state.reset_decision_state();
    }
    fn top_goal_name(&self, _state: &BotState) -> Option<String> {
        None
    }
    fn reset_move_state(&self, _ms: i32) {}
    fn reset_last_avoid_reach(&self, _ms: i32) {}
    fn reset_goal_state(&self, _gs: i32) {}
    fn reset_avoid_goals(&self, _gs: i32) {}
    fn reset_avoid_reach(&self, _ms: i32) {}
    fn chat_end_level(&self, _state: &BotState) -> bool {
        false
    }
    fn chat_death(&self, _state: &BotState) -> bool {
        false
    }
    fn chat_time(&self, _state: &BotState) -> f64 {
        2.0
    }
    fn enter_chat(&self, _cs: i32, _destination: i32, _to: i32) {}
    fn enter_move_state(&self, _state: &mut BotState) {}
}

impl DecisionRuleHost for StubAiHost {
    fn is_observer(&self, _state: &BotState) -> bool {
        false
    }
    fn is_intermission(&self, _state: &BotState) -> bool {
        false
    }
    fn is_dead(&self, _state: &BotState) -> bool {
        false
    }
    fn chat_start_level(&self, _state: &BotState) -> bool {
        false
    }
    fn chat_hit_talking(&self, _state: &BotState) -> bool {
        false
    }
    fn actions_respawn(&self, _client: i32) {}
    fn actions_talk(&self, _client: i32) {}
    fn actions_use(&self, _client: i32) {}
}

impl SeekHost for StubAiHost {
    fn grapple_cvar(&self) -> bool {
        false
    }
    fn in_lava_or_slime(&self, _state: &BotState) -> bool {
        false
    }
    fn can_rocket_jump(&self, _state: &BotState) -> bool {
        false
    }
    fn swimming(&self, _state: &BotState) -> bool {
        false
    }
    fn goals_top(&self, _state: &BotState) -> Option<BotGoal> {
        None
    }
    fn goals_second(&self, _state: &BotState) -> Option<BotGoal> {
        None
    }
    fn goals_pop(&self, _state: &mut BotState) {}
    fn goals_empty_stack(&self, _state: &mut BotState) {}
    fn goals_source_status(&self, _state: &BotState, _goal: &BotGoal) -> i32 {
        0
    }
    fn goals_set_avoid_goal_time(&self, _state: &mut BotState, _number: i32, _time: i32) {}
    fn goals_item_in_vis_but_not_visible(&self, _state: &BotState, _goal: &BotGoal) -> bool {
        false
    }
    fn choose_weapon(&self, _state: &mut BotState) {}
    fn map_scripts(&self, _state: &mut BotState) {}
    fn weapon_info_exists(&self, _state: &BotState, _weapon: i32) -> bool {
        false
    }
    fn movement_view_target(&self, _state: &BotState, _goal: &BotGoal) -> Option<Vec3> {
        None
    }
    fn predict_obstacles(&self, _state: &mut BotState, _goal: &BotGoal) -> bool {
        false
    }
    fn clear_path(&self, _state: &mut BotState, _result: &mut BotMoveResult) {}
    fn wants_to_retreat(&self, _state: &BotState) -> bool {
        false
    }
    fn high_roll(&self, _state: &mut BotState, _target: Vec3) {}
    fn roam_goal(&self, state: &BotState) -> Vec3 {
        state.origin
    }
}

impl BattleHost for StubAiHost {
    fn debug_build(&self) -> bool {
        true
    }
    fn chat_enemy_suicide(&self, _state: &BotState) -> bool {
        false
    }
    fn chat_kill(&self, _state: &BotState) -> bool {
        false
    }
    fn chat_hit_no_death(&self, _state: &BotState) -> bool {
        false
    }
    fn chat_hit_no_kill(&self, _state: &BotState) -> bool {
        false
    }
    fn battle_use_items(&self, _state: &mut BotState) {}
    fn aim_at_enemy(&self, _state: &mut BotState) {}
    fn check_attack(&self, _state: &mut BotState) {}
    fn enemy_hits(&self, _state: &BotState) -> i32 {
        0
    }
    fn wants_to_chase(&self, _state: &BotState) -> bool {
        false
    }
    fn team_goals(&mut self, _state: &mut BotState, _retreat: bool) {}
    fn long_term_goal(
        &mut self,
        _state: &mut BotState,
        _flags: i32,
        _retreat: bool,
        _goal: &mut BotGoal,
    ) -> bool {
        false
    }
    fn nearby_goal(
        &mut self,
        _state: &mut BotState,
        _flags: i32,
        _goal: &mut BotGoal,
        _range: f64,
    ) -> bool {
        false
    }
    fn print_better_enemy(&self) {}
    fn attack_move(&self, _state: &mut BotState, _flags: i32) -> BotMoveResult {
        BotMoveResult::new()
    }
}

impl PathHost for StubAiHost {
    fn entity_state(&self, _entity: i32) -> Option<(i32, Vec3)> {
        None
    }
    fn activation_weapon(&self, _state: &BotState) -> i32 {
        0
    }
    fn cur_weapon(&self, _state: &BotState) -> i32 {
        0
    }
    fn actions_attack(&self, _client: i32) {}
}

impl ActivateHost for StubAiHost {
    fn activation_target_visible(
        &self,
        _state: &BotState,
        _activation: &crate::behavior::q3::ai_state::BotActivateGoal,
    ) -> bool {
        false
    }
    fn activation_attack(&self, _state: &BotState) {}
    fn activation_origin(&self, _entity: i32) -> Vec3 {
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }
    }
    fn activation_weapon(&self, _state: &BotState) -> i32 {
        0
    }
    fn clear_activation_stack(&self, state: &mut BotState) {
        state.activate_stack = None;
    }
    fn print_touched_open(&self) {}
    fn print_hit_shootable(&self) {}
}

impl LtgHost for StubAiHost {
    fn chat_start(&self, _state: &BotState) -> bool {
        false
    }
    fn wants_to_camp(&self, _state: &BotState) -> bool {
        false
    }
    fn scripted_goal(&self, _state: &BotState) -> Option<BotGoal> {
        None
    }
    fn scripted_combat(&self, _state: &BotState) -> bool {
        false
    }
    fn bot_ai_predict_obstacles(&self, _state: &mut BotState, _goal: &BotGoal) -> bool {
        false
    }
}

#[test]
fn frame_gate_matches_oracle() {
    let mut clock = GameAiClock::new();
    assert!(clock.set_thinktime(100));
    let mut residuals = vec![0, 50, 99, 100];
    let gate = compute_frame(&mut clock, 100, 100, &mut residuals, |_| true, |_| true);
    assert_eq!(gate.elapsed_ms, 100);
    assert_eq!(gate.think_time_ms, 100);
    assert!(gate.library_due);
    // 100 + 100 = 200 >= 100: fires and subtracts to 100.
    assert!(gate.per_bot_due[3]);
    assert_eq!(residuals[3], 100);
    // 99 + 100 = 199 >= 100: also fires.
    assert!(gate.per_bot_due[2]);
    assert_eq!(residuals[2], 99);
    // Second frame at 180: elapsed 80, think 100, library residual 0+80 < 100.
    let gate = compute_frame(&mut clock, 180, 100, &mut residuals, |_| true, |_| true);
    assert_eq!(gate.elapsed_ms, 80);
    assert!(!gate.library_due);
    assert!(gate.per_bot_due[2]);
    // Disconnected bots never fire.
    let gate = compute_frame(
        &mut clock,
        400,
        100,
        &mut residuals,
        |index| index != 0,
        |_| true,
    );
    assert!(!gate.per_bot_due[0]);
}

#[test]
fn interbreed_rank_matches_oracle() {
    use crate::behavior::q3::ai_state::BotStateStore;
    assert_eq!(interbreed_rank(None), -1.0);
    let mut states = BotStateStore::new();
    states.acquire(0).inuse = false;
    states.acquire(1).inuse = true;
    states.acquire(1).num_kills = 5;
    states.acquire(1).num_deaths = 3;
    states.acquire(2).inuse = true;
    states.acquire(2).num_kills = 1;
    states.acquire(2).num_deaths = 4;
    assert_eq!(interbreed_rank(states.get(0)), -1.0);
    assert_eq!(interbreed_rank(states.get(1)), 7.0);
    assert_eq!(interbreed_rank(states.get(2)), -2.0);
    assert_eq!(interbreed_ranks(&states, 3), vec![-1.0, 7.0, -2.0]);
}

impl crate::behavior::q3::ai_main::DeathmatchHost for StubAiHost {
    fn userinfo(&self, _client: i32) -> String {
        String::new()
    }
    fn set_userinfo(&self, _client: i32, _userinfo: &str) {}
    fn persistant_hits(&self) -> i32 {
        0
    }
    fn deathmatch_print(&self, _text: &str) {}
}

impl crate::behavior::q3::ai_combat::EventHost for StubAiHost {
    fn entity_event_time(&self, _entity: i32) -> i32 {
        0
    }
    fn entity_powerups(&self, _entity: i32) -> i32 {
        0
    }
    fn entity_same_team(&self, _entity: i32) -> bool {
        false
    }
    fn bot_team(&self, _state: &crate::behavior::q3::ai_state::BotState) -> i32 {
        2
    }
    fn engine_print(&self, _text: &str) {}
    fn intermission_time(&self) -> f64 {
        0.0
    }
}

impl crate::behavior::q3::ai_combat::SnapshotHost for StubAiHost {
    fn snapshot_entities(
        &self,
        _client: i32,
    ) -> Vec<crate::behavior::q3::ai_combat::BotEventEntity> {
        vec![]
    }
    fn self_entity(&self, _client: i32) -> Option<crate::behavior::q3::ai_combat::BotEventEntity> {
        None
    }
    fn external_event(&self, _client: i32) -> (i32, i32) {
        (0, 0)
    }
}

impl crate::behavior::q3::ai_combat::PlayerStateHost for StubAiHost {
    fn player_armor(&self) -> i32 {
        0
    }
    fn player_weapons(&self) -> i32 {
        0
    }
    fn player_ammo(&self, _weapon: i32) -> i32 {
        0
    }
    fn player_health(&self) -> i32 {
        100
    }
    fn holdable_model(&self) -> i32 {
        0
    }
    fn active_powerups(&self) -> i32 {
        0
    }
    fn persistent_model(&self) -> i32 {
        0
    }
    fn persistant3_is_red(&self) -> bool {
        false
    }
    fn player_generic1(&self) -> i32 {
        0
    }
}

impl crate::behavior::q3::ai_navigation::AlternativeRouteHost for StubAiHost {
    fn alternative_route_goals(
        &self,
        _query: &crate::behavior::q3::navigation::AlternativeRouteQuery,
    ) -> Vec<crate::behavior::q3::navigation::AlternativeGoal> {
        vec![]
    }
}

#[test]
fn deathmatch_ai_setup_smoke() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_main::bot_deathmatch_ai;
    use crate::behavior::q3::ai_state::BotState;
    let mut context = GameAiContext::new();
    context.library.actions.setup(2);
    let mut host = StubAiHost {
        reset: std::cell::Cell::new(false),
        usercmd: std::cell::Cell::new(false),
    };
    let mut state = BotState::new();
    state.client = 0;
    state.character = 0;
    state.inuse = true;
    state.setup_count = 1;
    // Setup block runs, then the frame dispatch proceeds.
    bot_deathmatch_ai(&mut context, &mut state, &mut host);
    assert_eq!(state.setup_count, 0);
    assert_eq!(state.last_frame_health, 100);
}

#[test]
fn info_strings_smoke() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_main::bot_update_info_config_strings;
    use crate::behavior::q3::ai_state::BotState;
    let mut context = GameAiContext::new();
    context.cvar("sv_maxclients").integer_value = 1;
    let state = context.states.acquire(0);
    state.client = 0;
    state.inuse = true;
    context
        .configstrings
        .insert(544, "\\n\\bot\\t\\2".to_string());
    bot_update_info_config_strings(&mut context);
    let stored = context.configstrings.get(&25).expect("botinfo set");
    assert!(stored.starts_with("l\\"));
}

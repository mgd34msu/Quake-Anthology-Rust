// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for ai-decision helpers.
use super::*;
#[test]
fn half_roll_matches_source() {
    let mut v = quake_contracts::math::Vec3 {
        x: 10.0,
        y: 20.0,
        z: 30.0,
    };
    half_roll(&mut v);
    assert_eq!(v.x, 10.0);
    assert_eq!(v.z, 15.0);
}
#[test]
fn fill_air_goal_matches_source() {
    let mut goal = super::super::ai_state::BotGoalState::new();
    let surface = quake_contracts::math::Vec3 {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    };
    fill_air_goal(&mut goal, &surface, 7);
    assert_eq!(goal.origin.z, 1.0);
    assert_eq!(goal.area, 7);
    assert_eq!(goal.flags, AIR_GOAL);
    assert_eq!(goal.mins.z, -1.0);
}
#[test]
fn decision_helpers() {
    assert_eq!(MAX_DECISION_WEIGHTS, 256);
    assert_eq!(AIR_GOAL, 128);
    assert_eq!(CHAT_TEAM, 1);
    assert_eq!(CHAT_TELL, 2);
    assert_eq!(MOVEMENT_VIEW, 11);
    assert_eq!(BotDecisionAction::Roam.name(), "roam");
    assert_eq!(decision_score(&[1.0, 2.0], 1), 2.0);
    assert_eq!(decision_score(&[1.0], 5), 0.0);
}

struct StubDecisionHost {
    time: f64,
    random: f64,
    top_goal: Option<String>,
    chat_end_level: bool,
    chat_death: bool,
}

impl DecisionHost for StubDecisionHost {
    fn client_name(&self, _client: i32, _max: usize) -> String {
        "bot".to_string()
    }
    fn time(&self) -> f64 {
        self.time
    }
    fn random(&self) -> f64 {
        self.random
    }
    fn reset_state(&self, state: &mut BotState) {
        state.reset_decision_state();
    }
    fn top_goal_name(&self, _state: &BotState) -> Option<String> {
        self.top_goal.clone()
    }
    fn reset_move_state(&self, _ms: i32) {}
    fn reset_last_avoid_reach(&self, _ms: i32) {}
    fn reset_goal_state(&self, _gs: i32) {}
    fn reset_avoid_goals(&self, _gs: i32) {}
    fn reset_avoid_reach(&self, _ms: i32) {}
    fn chat_end_level(&self, _state: &BotState) -> bool {
        self.chat_end_level
    }
    fn chat_death(&self, _state: &BotState) -> bool {
        self.chat_death
    }
    fn chat_time(&self, _state: &BotState) -> f64 {
        2.0
    }
    fn enter_chat(&self, _cs: i32, _destination: i32, _to: i32) {}
    fn enter_move_state(&self, _state: &mut BotState) {}
}

use crate::behavior::q3::ai_state::{AiNode, BotState};

fn host() -> StubDecisionHost {
    StubDecisionHost {
        time: 20.0,
        random: 0.5,
        top_goal: Some("medkit".to_string()),
        chat_end_level: false,
        chat_death: false,
    }
}

#[test]
fn enter_stand_matches_oracle() {
    let host = host();
    let mut state = BotState::new();
    let mut switches = Vec::new();
    ai_enter_stand(&mut switches, &host, &mut state, "test");
    assert_eq!(state.ai_node, Some(AiNode::Stand));
    assert_eq!(state.stand_find_enemy_time, 21.0);
    assert_eq!(switches.len(), 1);
    assert!(switches[0].starts_with("bot at 20.0 entered stand:  from test"));
}

#[test]
fn enter_battle_variants_match_oracle() {
    let host = host();
    let mut state = BotState::new();
    let mut switches = Vec::new();
    ai_enter_battle_chase(&mut switches, &host, &mut state, "test");
    assert_eq!(state.ai_node, Some(AiNode::BattleChase));
    assert_eq!(state.chase_time, 20.0);
    ai_enter_battle_suicidal_fight(&mut switches, &host, &mut state, "test");
    assert_eq!(state.ai_node, Some(AiNode::BattleFight));
    assert_eq!(state.flags & BOT_FLAG_FIGHTSUICIDAL, BOT_FLAG_FIGHTSUICIDAL);
    ai_enter_battle_retreat(&mut switches, &host, &mut state, "test");
    assert_eq!(state.ai_node, Some(AiNode::BattleRetreat));
    ai_enter_battle_nbg(&mut switches, &host, &mut state, "test");
    assert_eq!(state.ai_node, Some(AiNode::BattleNbg));
    ai_enter_seek_activate_entity(&mut switches, &host, &mut state, "test");
    assert_eq!(state.ai_node, Some(AiNode::SeekActivateEntity));
    ai_enter_seek_nbg(&mut switches, &host, &mut state, "test");
    assert_eq!(state.ai_node, Some(AiNode::SeekNbg));
    assert!(switches
        .iter()
        .any(|line| line.contains("seek NBG: medkit")));
    ai_enter_seek_ltg(&mut switches, &host, &mut state, "test");
    assert_eq!(state.ai_node, Some(AiNode::SeekLtg));
}

#[test]
fn enter_observer_intermission_respawn_match_oracle() {
    let host = host();
    let mut state = BotState::new();
    state.enemy = 9;
    let mut switches = Vec::new();
    ai_enter_observer(&mut switches, &host, &mut state, "test");
    assert_eq!(state.ai_node, Some(AiNode::Observer));
    assert_eq!(state.enemy, 0); // reset wiped decision state
    ai_enter_intermission(&mut switches, &host, &mut state, "test");
    assert_eq!(state.ai_node, Some(AiNode::Intermission));
    ai_enter_respawn(&mut switches, &host, &mut state, "test");
    assert_eq!(state.ai_node, Some(AiNode::Respawn));
    assert_eq!(state.respawn_time, 21.5); // time + 1 + random
    assert_eq!(state.respawn_chat_time, 0.0);
    assert!(!state.respawn_wait);
}

#[test]
fn check_lifecycle_matches_oracle() {
    let host = host();
    let mut state = BotState::new();
    let mut switches = Vec::new();
    assert!(check_lifecycle(
        &mut switches,
        &host,
        &mut state,
        "stand",
        true,
        false,
        false,
        false
    ));
    assert_eq!(state.ai_node, Some(AiNode::Observer));
    assert!(check_lifecycle(
        &mut switches,
        &host,
        &mut state,
        "stand",
        false,
        true,
        false,
        false
    ));
    assert_eq!(state.ai_node, Some(AiNode::Intermission));
    assert!(check_lifecycle(
        &mut switches,
        &host,
        &mut state,
        "stand",
        false,
        false,
        true,
        false
    ));
    assert_eq!(state.ai_node, Some(AiNode::Respawn));
    assert!(!check_lifecycle(
        &mut switches,
        &host,
        &mut state,
        "stand",
        false,
        false,
        false,
        false
    ));
}

struct StandHost {
    time: f64,
    infos: std::collections::HashMap<i32, AasEntityInfo>,
    maxclients: i32,
}

impl DecisionHost for StandHost {
    fn client_name(&self, _client: i32, _max: usize) -> String {
        "bot".to_string()
    }
    fn time(&self) -> f64 {
        self.time
    }
    fn random(&self) -> f64 {
        0.0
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

impl DecisionRuleHost for StandHost {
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

impl CombatHost for StandHost {
    fn entity_info(&self, entity: i32) -> AasEntityInfo {
        self.infos.get(&entity).cloned().unwrap_or_else(|| {
            let mut info = AasEntityInfo::empty(entity);
            info.valid = false;
            info
        })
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
        self.time
    }
    fn missionpack(&self) -> bool {
        false
    }
    fn gametype(&self) -> i32 {
        0
    }
    fn maxclients(&self) -> i32 {
        self.maxclients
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
    fn battle_retreat(&self, _state: &mut BotState, _enemy_origin: Vec3) -> bool {
        false
    }
}

use crate::behavior::q3::ai_combat::CombatHost;
use crate::behavior::q3::game_host::ServerTraceResult;
use crate::behavior::q3::observations::AasEntityInfo;
use quake_contracts::math::Vec3;

#[test]
fn node_intermission_observer_match_oracle() {
    let host = StandHost {
        time: 20.0,
        infos: std::collections::HashMap::new(),
        maxclients: 8,
    };
    let mut state = BotState::new();
    let mut switches = Vec::new();
    // Not intermission (stub): leaves for stand.
    assert!(ai_node_intermission(&mut switches, &host, &mut state));
    assert_eq!(state.ai_node, Some(AiNode::Stand));
    assert_eq!(state.stand_find_enemy_time, 21.0);
    // Not in observer: re-enter stand.
    assert!(ai_node_observer(&mut switches, &host, &mut state));
    assert_eq!(state.ai_node, Some(AiNode::Stand));
}

#[test]
fn node_respawn_matches_oracle() {
    let host = StandHost {
        time: 20.0,
        infos: std::collections::HashMap::new(),
        maxclients: 8,
    };
    let mut state = BotState::new();
    let mut switches = Vec::new();
    // Waiting + not dead: leave to seek-ltg.
    state.respawn_wait = true;
    assert!(ai_node_respawn(&mut switches, &host, &mut state));
    assert_eq!(state.ai_node, Some(AiNode::SeekLtg));
}

#[test]
fn node_stand_timeout_matches_oracle() {
    let host = StandHost {
        time: 20.0,
        infos: std::collections::HashMap::new(),
        maxclients: 8,
    };
    let mut state = BotState::new();
    state.client = 1;
    state.entity_num = 1;
    state.ai_node = Some(AiNode::Stand);
    state.stand_find_enemy_time = 100.0;
    state.stand_time = 10.0;
    state.set_inventory(
        crate::behavior::q3::ai_definitions::BotInventory::HEALTH as usize,
        100,
    );
    let mut switches = Vec::new();
    // stand_time < now: time out to seek-ltg, false.
    assert!(!ai_node_stand(&mut switches, &host, &mut state));
    assert_eq!(state.ai_node, Some(AiNode::SeekLtg));
}

impl crate::behavior::q3::ai_navigation::MovementHost for StandHost {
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
        _result: &mut crate::behavior::q3::movement_state::BotMoveResult,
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
    fn characteristic(
        &self,
        _state: &BotState,
        _index: crate::behavior::library::character::Characteristic,
    ) -> f64 {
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
        self.time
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

use crate::behavior::library::goals::BotGoal;
use crate::behavior::q3::ai_navigation::MovePlayerState;

impl SeekHost for StandHost {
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
    fn clear_path(
        &self,
        _state: &mut BotState,
        _result: &mut crate::behavior::q3::movement_state::BotMoveResult,
    ) {
    }
    fn wants_to_retreat(&self, _state: &BotState) -> bool {
        false
    }
    fn high_roll(&self, _state: &mut BotState, _target: Vec3) {}
    fn roam_goal(&self, state: &BotState) -> Vec3 {
        state.origin
    }
}

#[test]
fn travel_flags_match_oracle() {
    let host = StandHost {
        time: 20.0,
        infos: std::collections::HashMap::new(),
        maxclients: 8,
    };
    let mut state = BotState::new();
    set_travel_flags(&host, &mut state, false);
    assert_eq!(state.tfl, 0);
}

#[test]
fn seek_nbg_empty_stack_matches_oracle() {
    let host = StandHost {
        time: 20.0,
        infos: std::collections::HashMap::new(),
        maxclients: 8,
    };
    let mut state = BotState::new();
    state.client = 1;
    state.entity_num = 1;
    state.ai_node = Some(AiNode::SeekNbg);
    state.nbg_time = 0.0;
    let mut switches = Vec::new();
    // Empty goal stack: nbgTime zeroed and immediately time out.
    assert!(!ai_node_seek_nbg(&mut switches, &host, &mut state));
    assert_eq!(state.ai_node, Some(AiNode::SeekLtg));
    assert_eq!(state.check_time, 20.05);
}

impl PathHost for StandHost {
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

use crate::behavior::q3::movement_state::BotMoveResult;

#[test]
fn clear_path_matches_oracle() {
    let host = StandHost {
        time: 20.0,
        infos: std::collections::HashMap::new(),
        maxclients: 8,
    };
    let mut state = BotState::new();
    // BlockedByAvoidSpot stamps the timer.
    let mut result = BotMoveResult {
        flags: crate::behavior::q3::movement_state::BotMoveResultFlag::BlockedByAvoidSpot as i32,
        ..BotMoveResult::new()
    };
    bot_clear_path(&host, &mut state, &mut result);
    assert_eq!(state.blocked_by_avoid_spot_time, 25.0);
}

#[test]
fn remember_and_range_match_oracle() {
    use super::objective_nearby_range;
    assert_eq!(
        objective_nearby_range(
            true,
            crate::behavior::q3::ai_orders::GT_CTF,
            true,
            false,
            150.0
        ),
        50.0
    );
    assert_eq!(
        objective_nearby_range(
            true,
            crate::behavior::q3::ai_orders::GT_HARVESTER,
            false,
            true,
            150.0
        ),
        80.0
    );
    assert_eq!(objective_nearby_range(false, 0, false, false, 150.0), 150.0);
    let host = StandHost {
        time: 20.0,
        infos: std::collections::HashMap::new(),
        maxclients: 8,
    };
    let mut state = BotState::new();
    state.enemy = 3;
    remember_enemy_position(
        &host,
        &mut state,
        Vec3 {
            x: 10.0,
            y: 0.0,
            z: 0.0,
        },
        false,
        (-1, -1),
    );
    assert_eq!(state.last_enemy_area_num, 1);
    assert_eq!(
        state.last_enemy_origin,
        Vec3 {
            x: 10.0,
            y: 0.0,
            z: 0.0
        }
    );
}

impl BattleHost for StandHost {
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

#[test]
fn battle_nodes_match_oracle() {
    let mut host = StandHost {
        time: 20.0,
        infos: std::collections::HashMap::new(),
        maxclients: 8,
    };
    let mut switches = Vec::new();
    // Fight with no enemy: straight to seek-ltg.
    let mut state = BotState::new();
    state.enemy = -1;
    assert!(!ai_node_battle_fight(&mut switches, &mut host, &mut state));
    assert_eq!(state.ai_node, Some(AiNode::SeekLtg));
    // Chase with no enemy: straight to seek-ltg.
    let mut state = BotState::new();
    state.enemy = -1;
    assert!(!ai_node_battle_chase(&mut switches, &mut host, &mut state));
    assert_eq!(state.ai_node, Some(AiNode::SeekLtg));
    // Retreat with no enemy: straight to seek-ltg.
    let mut state = BotState::new();
    state.enemy = -1;
    assert!(!ai_node_battle_retreat(
        &mut switches,
        &mut host,
        &mut state
    ));
    assert_eq!(state.ai_node, Some(AiNode::SeekLtg));
    // NBG with no enemy: straight to seek-nbg.
    let mut state = BotState::new();
    state.enemy = -1;
    assert!(!ai_node_battle_nbg(&mut switches, &mut host, &mut state));
    assert_eq!(state.ai_node, Some(AiNode::SeekNbg));
}

impl ActivateHost for StandHost {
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

#[test]
fn run_ai_node_dispatch_matches_oracle() {
    let mut host = StandHost {
        time: 20.0,
        infos: std::collections::HashMap::new(),
        maxclients: 8,
    };
    let mut switches = Vec::new();
    // Stand node with expired stand_time: leaves to seek-ltg.
    let mut state = BotState::new();
    state.client = 1;
    state.entity_num = 1;
    state.ai_node = Some(AiNode::Stand);
    state.stand_find_enemy_time = 100.0;
    state.stand_time = 10.0;
    state.set_inventory(
        crate::behavior::q3::ai_definitions::BotInventory::HEALTH as usize,
        100,
    );
    assert!(!run_ai_node(&mut switches, &mut host, &mut state));
    assert_eq!(state.ai_node, Some(AiNode::SeekLtg));
    // No node: false.
    let mut state = BotState::new();
    assert!(!run_ai_node(&mut switches, &mut host, &mut state));
}

#[test]
fn activate_no_goal_matches_oracle() {
    let mut host = StandHost {
        time: 20.0,
        infos: std::collections::HashMap::new(),
        maxclients: 8,
    };
    let mut state = BotState::new();
    state.client = 1;
    state.entity_num = 1;
    state.ai_node = Some(AiNode::SeekActivateEntity);
    let mut switches = Vec::new();
    assert!(!ai_node_seek_activate_entity(
        &mut switches,
        &host,
        &mut state
    ));
    assert_eq!(state.ai_node, Some(AiNode::SeekNbg));
}

impl LtgHost for StandHost {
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
fn seek_ltg_timeout_matches_oracle() {
    let mut host = StandHost {
        time: 20.0,
        infos: std::collections::HashMap::new(),
        maxclients: 8,
    };
    let mut switches = Vec::new();
    let mut state = BotState::new();
    state.client = 1;
    state.entity_num = 1;
    state.ai_node = Some(AiNode::SeekLtg);
    state.ltg_time = 0.0;
    state.check_time = 30.0;
    assert!(ai_node_seek_ltg(&mut switches, &mut host, &mut state));
    assert_eq!(state.ai_node, Some(AiNode::SeekLtg));
}

#[test]
fn node_switches_reset_clears() {
    use super::super::ai_context::GameAiContext;
    let mut context = GameAiContext::new();
    context.node_switches.push("line1".to_string());
    context.node_switches.push("line2".to_string());
    super::bot_reset_node_switches(&mut context);
    assert!(context.node_switches.is_empty());
    let state = super::super::ai_state::BotState::new();
    super::bot_dump_node_switches(&context, &state);
}

#[test]
fn air_nearby_item_goals() {
    use crate::behavior::q3::ai_context::GameAiContext;
    struct Host;
    impl crate::behavior::q3::ai_navigation::MovementHost for Host {
        fn point_area(&self, _origin: quake_contracts::math::Vec3) -> i32 {
            0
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
                fraction: 0.0,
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
    let mut context = GameAiContext::new();
    let mut state = crate::behavior::q3::ai_state::BotState::new();
    state.client = 0;
    let mut goal = crate::behavior::q3::ai_state::BotGoalState::new();
    // Trace fraction 0: no air goal.
    assert!(!super::bot_get_air_goal(&Host, &state, &mut goal));
    // No goals data: go_for_air / nearby / item goals false.
    assert!(!super::bot_go_for_air(
        &Host,
        &mut context,
        &mut state,
        0,
        None,
        400.0
    ));
    assert!(!super::bot_nearby_goal(
        &Host,
        &mut context,
        &mut state,
        0,
        None,
        400.0
    ));
    // fill_air_goal pure helper.
    let mut g = crate::behavior::q3::ai_state::BotGoalState::new();
    super::fill_air_goal(
        &mut g,
        &quake_contracts::math::Vec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
        7,
    );
    assert_eq!(g.area, 7);
    assert_eq!(g.origin.z, 1.0);
    assert_eq!(g.flags, super::AIR_GOAL);
}

#[test]
fn ltg_dispatch_smoke() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_definitions::BotLongTermGoal;
    let mut context = GameAiContext::new();
    context.cvar("sv_maxclients").integer_value = 2;
    context.deathmatch.gametype = 0;
    context
        .configstrings
        .insert(544, "\\n\\A\\t\\2\\".to_string());
    context
        .configstrings
        .insert(545, "\\n\\B\\t\\2\\".to_string());
    let mut state = crate::behavior::q3::ai_state::BotState::new();
    state.client = 0;
    // NONE ltg: falls to item goals (empty stack) -> false.
    let mut goal = crate::behavior::q3::ai_state::BotGoalState::new();
    // NONE ltg with empty stack: TS resets ltgTime to 0 on the
    // null arm, then returns true (ltgTime == time).
    assert!(super::bot_long_term_goal(
        &StandHost {
            time: 20.0,
            infos: std::collections::HashMap::new(),
            maxclients: 8
        },
        &mut context,
        &mut state,
        0,
        false,
        &mut goal
    ));
    // KILL with empty stack: item-goal fallback true (null arm).
    state.ltg_type = BotLongTermGoal::KILL as i32;
    assert!(super::bot_get_long_term_goal(
        &StandHost {
            time: 20.0,
            infos: std::collections::HashMap::new(),
            maxclients: 8
        },
        &mut context,
        &mut state,
        0,
        false,
        &mut goal
    ));
    // TEAMHELP with teammate far away (visible info): team goal path.
    state.ltg_type = BotLongTermGoal::TEAMHELP as i32;
    {
        let mut far = crate::behavior::q3::observations::AasEntityInfo::empty(1);
        far.valid = true;
        far.origin = quake_contracts::math::Vec3 {
            x: 500.0,
            y: 0.0,
            z: 0.0,
        };
        let mut infos = std::collections::HashMap::new();
        infos.insert(1, far.clone());
        context.observations.update(
            1,
            Some(&crate::behavior::q3::observations::BotEntityUpdate {
                generation: None,
                entity_type: 1,
                flags: 0,
                origin: quake_contracts::math::Vec3 {
                    x: 500.0,
                    y: 0.0,
                    z: 0.0,
                },
                angles: quake_contracts::math::Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                old_origin: quake_contracts::math::Vec3 {
                    x: 500.0,
                    y: 0.0,
                    z: 0.0,
                },
                mins: quake_contracts::math::Vec3 {
                    x: -8.0,
                    y: -8.0,
                    z: -8.0,
                },
                maxs: quake_contracts::math::Vec3 {
                    x: 8.0,
                    y: 8.0,
                    z: 8.0,
                },
                ground_entity: 0,
                solid: 0,
                model_index: 0,
                model_index2: 0,
                frame: 0,
                event: 0,
                event_parameter: 0,
                powerups: 0,
                weapon: 0,
                legs_animation: 0,
                torso_animation: 0,
                generic1: 0,
            }),
            0.0,
        );
        let host = StandHost {
            time: 20.0,
            infos,
            maxclients: 8,
        };
        state.teammate = 1;
        state.team_goal.entity = 1;
        assert!(super::bot_get_long_term_goal(
            &host,
            &mut context,
            &mut state,
            0,
            false,
            &mut goal
        ));
    }
    assert_eq!(goal.entity, 1);
    // alt-route helper: empty alt goals -> goal unchanged, time unset.
    let mut goal2 = crate::behavior::q3::ai_state::BotGoalState::new();
    goal2.entity = 9;
    super::bot_alternate_route(
        &StandHost {
            time: 20.0,
            infos: std::collections::HashMap::new(),
            maxclients: 8,
        },
        &mut context,
        &mut state,
        &mut goal2,
    );
    assert_eq!(goal2.entity, 9);
    assert_eq!(state.reached_alt_route_goal_time, 0.0);
}

#[test]
fn run_ai_node_scripted_redirects_to_seek_ltg() {
    use crate::behavior::orders::{BotOrder, BotOrderProgress, BotOrderState};
    use quake_contracts::math::vec3 as v3;
    // Non-exempt node + active scripted order redirects to seek-ltg.
    let mut host = StandHost {
        time: 20.0,
        infos: std::collections::HashMap::new(),
        maxclients: 8,
    };
    let mut switches = Vec::new();
    let mut state = BotState::new();
    state.client = 1;
    state.entity_num = 1;
    state.ai_node = Some(AiNode::Stand);
    state.stand_find_enemy_time = 100.0;
    state.stand_time = 100.0;
    state.set_inventory(
        crate::behavior::q3::ai_definitions::BotInventory::HEALTH as usize,
        100,
    );
    state.scripted_order = Some(BotOrderState {
        order: BotOrder::Point {
            point: v3(10.0, 0.0, 0.0),
        },
        progress: BotOrderProgress::InProgress,
    });
    assert!(run_ai_node(&mut switches, &mut host, &mut state));
    assert_eq!(state.ai_node, Some(AiNode::SeekLtg));
    assert!(switches
        .iter()
        .any(|line| line.contains("scripted order")));
    // Exempt node is not redirected even with an active order.
    let mut state = BotState::new();
    state.client = 1;
    state.entity_num = 1;
    state.ai_node = Some(AiNode::SeekLtg);
    state.scripted_order = Some(BotOrderState {
        order: BotOrder::Point {
            point: v3(10.0, 0.0, 0.0),
        },
        progress: BotOrderProgress::InProgress,
    });
    let switches_before = switches.len();
    assert!(run_ai_node(&mut switches, &mut host, &mut state));
    assert_eq!(state.ai_node, Some(AiNode::SeekLtg));
    assert!(!switches[switches_before..]
        .iter()
        .any(|line| line.contains("scripted order")));
}

#[test]
fn run_ai_node_seek_activate_dispatches_body() {
    let mut host = StandHost {
        time: 20.0,
        infos: std::collections::HashMap::new(),
        maxclients: 8,
    };
    let mut switches = Vec::new();
    let mut state = BotState::new();
    state.client = 1;
    state.entity_num = 1;
    state.ai_node = Some(AiNode::SeekActivateEntity);
    // Empty activation stack: body transitions to seek-nbg
    // (previously the dispatch returned false and hung).
    assert!(!run_ai_node(&mut switches, &mut host, &mut state));
    assert_eq!(state.ai_node, Some(AiNode::SeekNbg));
}

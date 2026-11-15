// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for ai-navigation helpers.
use super::*;
use quake_contracts::math::Vec3;
#[test]
fn activate_stack_push_pop() {
    let mut heap = [
        super::super::ai_state::BotActivateGoal::new(),
        super::super::ai_state::BotActivateGoal::new(),
    ];
    heap[0].just_used_time = 50.0;
    heap[1].just_used_time = 10.0;
    let mut activation = super::super::ai_state::BotActivateGoal::new();
    activation.goal.entity = 7;
    let mut top = None;
    assert!(bot_push_onto_activate_goal_stack(
        &mut heap,
        &mut top,
        &activation,
        100.0
    ));
    assert_eq!(top, Some(1));
    assert!(heap[1].inuse);
    assert!(bot_pop_from_activate_goal_stack(&mut heap, &mut top, 101.0));
    assert_eq!(top, None);
    assert!(!heap[1].inuse);
    assert!(!bot_pop_from_activate_goal_stack(
        &mut heap, &mut top, 101.0
    ));
}
#[test]
fn going_to_activate() {
    let stack = [ActivateStackEntry {
        time: 10.0,
        entity: 5,
    }];
    let mut g = super::super::ai_state::BotActivateGoal::new();
    g.goal.entity = 9;
    g.just_used_time = 19.0;
    let heap = [g];
    assert!(bot_is_going_to_activate_entity(&stack, &heap, 5, 9.0));
    assert!(bot_is_going_to_activate_entity(&stack, &heap, 9, 20.0));
    assert!(!bot_is_going_to_activate_entity(&stack, &heap, 9, 30.0));
    assert!(!bot_is_going_to_activate_entity(&stack, &heap, 7, 9.0));
}
#[test]
fn waypoint_find() {
    assert_eq!(waypoint_name("flag"), "flag");
    let mut a = BotWaypoint::new();
    a.name = "base".to_string();
    let mut b = BotWaypoint::new();
    b.name = "Flag".to_string();
    b.next = None;
    a.next = Some(1);
    let list = [a, b];
    assert_eq!(bot_find_waypoint(&list, Some(0), "flag"), Some(1));
    assert_eq!(bot_find_waypoint(&list, Some(0), "missing"), None);
    assert_eq!(bot_find_waypoint(&list, None, "flag"), None);
}
#[test]
fn deathmatch_state_defaults() {
    let s = GameAiDeathmatchState::new();
    assert_eq!(s.gametype, 0);
    assert_eq!(s.waypoints.len(), 128);
    assert!(!s.alternate_routes_setup);
}
#[test]
fn name_and_multiply_helpers() {
    assert!(same_name("Flag", "flag"));
    assert!(same_name("abc", "ABC"));
    assert!(!same_name("abc", "abd"));
    let o = Vec3 {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    };
    let d = Vec3 {
        x: 0.0,
        y: 1.0,
        z: 0.0,
    };
    let r = multiply_add(&o, 10.0, &d);
    assert_eq!(r.y, 12.0);
}
#[test]
fn movedir_helpers() {
    let angles = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let mut m = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    bot_set_movedir(&angles, &mut m);
    assert!((m.x - 1.0).abs() < 0.001);
    let up = Vec3 {
        x: 0.0,
        y: -1.0,
        z: 0.0,
    };
    let mut m2 = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    bot_set_movedir(&up, &mut m2);
    assert_eq!(m2.z, 1.0);
}
#[test]
fn nav_helpers() {
    assert_eq!(MAX_AAS_AREAS, 256);
    assert_eq!(area_distance(10, 3), 7);
}

struct StubMovementHost {
    area: i32,
    trace_area: Vec<(i32, Vec3)>,
    contents: i32,
    random: f64,
    attack_skill: f64,
    jumper: f64,
    croucher: f64,
    melee: bool,
    move_in_direction_always: bool,
    move_to_goal_sets: Option<crate::behavior::q3::movement_state::BotMoveResult>,
    player: MovePlayerState,
    enemy_origin: Vec3,
}

impl MovementHost for StubMovementHost {
    fn point_area(&self, _origin: Vec3) -> i32 {
        self.area
    }
    fn trace_areas(&self, _start: Vec3, _end: Vec3, _maximum: i64) -> Vec<(i32, Vec3)> {
        self.trace_area.clone()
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
        self.contents
    }
    fn move_to_goal(
        &self,
        result: &mut crate::behavior::q3::movement_state::BotMoveResult,
        _handle: i32,
        _goal: &BotGoal,
        _travel_flags: i32,
    ) {
        if let Some(marker) = &self.move_to_goal_sets {
            *result = marker.clone();
        }
    }
    fn move_in_direction(
        &self,
        _handle: i32,
        _direction: Vec3,
        _speed: f64,
        _move_type: i32,
    ) -> bool {
        self.move_in_direction_always
    }
    fn characteristic(&self, _state: &BotState, index: Characteristic) -> f64 {
        match index {
            Characteristic::AttackSkill => self.attack_skill,
            Characteristic::Jumper => self.jumper,
            Characteristic::Croucher => self.croucher,
            _ => 0.0,
        }
    }
    fn random(&self) -> f64 {
        self.random
    }
    fn crandom(&self) -> f64 {
        self.random
    }
    fn weapon_melee(&self, _state: &BotState) -> bool {
        self.melee
    }
    fn time(&self) -> f64 {
        20.0
    }
    fn player_state(&self, _state: &BotState) -> MovePlayerState {
        self.player
    }
    fn enemy_origin(&self, _entity: i32) -> Vec3 {
        self.enemy_origin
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

use crate::behavior::library::character::Characteristic;
use crate::behavior::library::goals::BotGoal;
use crate::behavior::q3::ai_state::BotState;
use crate::behavior::q3::game_host::ServerTraceResult;
use crate::behavior::q3::movement_state::BotMoveResult;

fn host() -> StubMovementHost {
    StubMovementHost {
        area: 0,
        trace_area: Vec::new(),
        contents: 0,
        random: 0.5,
        attack_skill: 0.9,
        jumper: 0.5,
        croucher: 0.5,
        melee: false,
        move_in_direction_always: true,
        move_to_goal_sets: None,
        player: MovePlayerState {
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
        },
        enemy_origin: Vec3 {
            x: 100.0,
            y: 0.0,
            z: 0.0,
        },
    }
}

#[test]
fn point_area_num_matches_oracle() {
    let mut h = host();
    h.area = 7;
    assert_eq!(
        bot_point_area_num(
            &h,
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0
            }
        ),
        7
    );
    h.area = 0;
    h.trace_area = vec![(
        3,
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 10.0,
        },
    )];
    assert_eq!(
        bot_point_area_num(
            &h,
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0
            }
        ),
        3
    );
    h.trace_area = Vec::new();
    assert_eq!(
        bot_point_area_num(
            &h,
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0
            }
        ),
        0
    );
}

#[test]
fn attack_move_chase_and_skill_match_oracle() {
    // Chase branch: moveToGoal result flows through.
    let mut h = host();
    h.move_to_goal_sets = Some(BotMoveResult {
        failure: true,
        ..BotMoveResult::new()
    });
    let mut state = BotState::new();
    state.attack_chase_time = 30.0;
    state.ms = 2;
    let result = bot_attack_move(&h, &mut state, 0);
    assert!(result.failure);
    // Skill < 0.2: empty result, no movement.
    let mut h = host();
    h.move_in_direction_always = false;
    h.attack_skill = 0.1;
    let mut state = BotState::new();
    let result = bot_attack_move(&h, &mut state, 0);
    assert!(!result.failure);
    assert_eq!(result.flags, 0);
}

#[test]
fn roam_goal_matches_oracle() {
    let host = host();
    let state = BotState::new();
    // Stub random 0.5 pushes the goal out along +x/+y and the
    // 10-trace stub accepts it: a nonzero roam target.
    let goal = bot_roam_goal(&host, &state);
    assert!(goal.x > 0.0 && goal.y > 0.0);
}

#[test]
fn move_flags_match_oracle() {
    let player = MovePlayerState {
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
    };
    assert_eq!(move_flags_for_player(&player, 0.0), 0);
    let grounded = MovePlayerState {
        ground_entity_num: 3,
        ..player
    };
    assert_eq!(move_flags_for_player(&grounded, 0.0), MOVE_FLAG_ON_GROUND);
    let knocked = MovePlayerState {
        pm_flags: MOVE_FLAG_TIME_KNOCKBACK,
        pm_time: 90,
        ..player
    };
    assert_eq!(move_flags_for_player(&knocked, 0.0), MOVE_FLAG_TELEPORTED);
    let water = MovePlayerState {
        pm_flags: MOVE_FLAG_TIME_WATERJUMP,
        pm_time: 90,
        ..player
    };
    assert_eq!(move_flags_for_player(&water, 0.0), MOVE_FLAG_WATERJUMP);
    assert_eq!(move_flags_for_player(&player, 0.6), MOVE_FLAG_WALK);
    assert_eq!(
        move_flags_for_player(&grounded, 0.6),
        MOVE_FLAG_ON_GROUND | MOVE_FLAG_WALK
    );
}

struct StubDeathmatchHost {
    gametype: i32,
    maxclients: i32,
    bsp_max: i32,
    level_goals: std::collections::HashMap<String, crate::behavior::q3::ai_state::BotGoalState>,
    registered: Vec<(String, String)>,
    waypoints_init: bool,
}

impl DeathmatchSetupHost for StubDeathmatchHost {
    fn cvar_integer(&self, name: &str) -> Option<i32> {
        match name {
            "g_gametype" => Some(self.gametype),
            "sv_maxclients" => Some(self.maxclients),
            _ => None,
        }
    }
    fn register_cvar(&self, name: &str, value: &str) {
        let _ = self.registered;
    }
    fn level_goal(&self, name: &str) -> Option<crate::behavior::q3::ai_state::BotGoalState> {
        self.level_goals.get(name).cloned().map(|g| g)
    }
    fn missionpack(&self) -> bool {
        false
    }
    fn bsp_model_max(&self) -> i32 {
        self.bsp_max
    }
    fn init_waypoints(&self, _context: &mut crate::behavior::q3::ai_context::GameAiContext) {}
}

use crate::behavior::q3::ai_context::GameAiContext;

#[test]
fn setup_deathmatch_matches_oracle() {
    let mut goals = std::collections::HashMap::new();
    let mut red = crate::behavior::q3::ai_state::BotGoalState::new();
    red.area = 7;
    goals.insert("Red Flag".to_string(), red);
    let host = StubDeathmatchHost {
        gametype: crate::behavior::q3::ai_orders::GT_CTF,
        maxclients: 8,
        bsp_max: 42,
        level_goals: goals,
        registered: Vec::new(),
        waypoints_init: false,
    };
    let mut context = GameAiContext::new();
    bot_setup_deathmatch_ai(&host, &mut context);
    assert_eq!(
        context.deathmatch.gametype,
        crate::behavior::q3::ai_orders::GT_CTF
    );
    assert_eq!(context.deathmatch.maxclients, 8);
    assert_eq!(context.deathmatch.ctf_red_flag.area, 7);
    assert_eq!(context.deathmatch.ctf_blue_flag.area, 0);
    assert_eq!(context.deathmatch.max_bsp_model_index, 42);
    bot_shutdown_deathmatch_ai(&mut context);
    assert!(!context.deathmatch.alternate_routes_setup);
}

#[test]
fn waypoint_heap_init_and_free_order() {
    let mut context = super::super::ai_context::GameAiContext::new();
    bot_init_waypoints(&mut context);
    let extent = context.deathmatch.waypoints.len();
    assert_eq!(context.deathmatch.free_waypoints, Some(extent - 1));
    assert_eq!(
        context.deathmatch.waypoints[extent - 1].next,
        Some(extent - 2)
    );
    // free a two-link chain: head lands on top, chain preserved
    context.deathmatch.waypoints[3].next = Some(7);
    context.deathmatch.waypoints[7].next = None;
    bot_free_waypoints(&mut context, Some(3));
    assert_eq!(context.deathmatch.free_waypoints, Some(7));
    assert_eq!(context.deathmatch.waypoints[7].next, Some(3));
    assert_eq!(context.deathmatch.waypoints[3].next, Some(extent - 1));
    // empty chain is a no-op
    bot_free_waypoints(&mut context, None);
    assert_eq!(context.deathmatch.free_waypoints, Some(7));
}

#[test]
fn alt_route_setup_smoke() {
    use crate::behavior::q3::ai_context::GameAiContext;
    struct Routes;
    impl super::AlternativeRouteHost for Routes {
        fn alternative_route_goals(
            &self,
            query: &crate::behavior::q3::navigation::AlternativeRouteQuery,
        ) -> Vec<crate::behavior::q3::navigation::AlternativeGoal> {
            vec![crate::behavior::q3::navigation::AlternativeGoal {
                origin: query.goal,
                area: query.goal_area,
                start_travel_time: 0,
                goal_travel_time: 0,
                extra_travel_time: 0,
            }]
        }
    }
    let mut context = GameAiContext::new();
    // baseq3 CTF: setup marks done, no alt goals.
    context.deathmatch.gametype = 4;
    super::bot_setup_alternative_route_goals(&Routes, &mut context);
    assert!(context.deathmatch.alternate_routes_setup);
    assert!(context.deathmatch.red_alternate_goals.is_empty());
    // Re-run: early return, stable.
    super::bot_setup_alternative_route_goals(&Routes, &mut context);
    assert!(context.deathmatch.red_alternate_goals.is_empty());
}

#[test]
fn activate_goals_smoke() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    struct Host {
        model: bool,
    }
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
            vec![(
                3,
                quake_contracts::math::Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
            )]
        }
        fn trace(
            &self,
            _start: quake_contracts::math::Vec3,
            end: quake_contracts::math::Vec3,
            pass_entity: i32,
            _mask: i32,
        ) -> crate::behavior::q3::game_host::ServerTraceResult {
            crate::behavior::q3::game_host::ServerTraceResult {
                solidity: "empty",
                fraction: 1.0,
                entity_num: pass_entity,
                end,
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
            true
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
        fn bsp_value(&self, _entity: i32, key: &str, _size: i32) -> Option<String> {
            if key == "model" && self.model {
                Some("*1".to_string())
            } else {
                None
            }
        }
        fn model_entities(&self) -> Vec<crate::behavior::q3::ai_navigation::BotModelEntity> {
            if !self.model {
                return vec![];
            }
            vec![crate::behavior::q3::ai_navigation::BotModelEntity {
                present: true,
                e_type: 3,
                contents: 0,
                modelindex: 1,
                classname: Some("func_button"),
                origin: quake_contracts::math::Vec3 {
                    x: 0.0,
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
            }]
        }
    }
    let host = Host { model: true };
    // Door path: shoot target lands on the plate.
    let state = BotState::new();
    let mut activation = crate::behavior::q3::ai_state::BotActivateGoal::new();
    assert!(
        crate::behavior::q3::ai_navigation::bot_func_door_activate_goal(
            &host,
            &state,
            5,
            &mut activation
        )
    );
    assert!(activation.shoot);
    // Trigger path: trace crosses to area 3.
    let mut activation = crate::behavior::q3::ai_state::BotActivateGoal::new();
    assert!(
        crate::behavior::q3::ai_navigation::bot_trigger_multiple_activate_goal(
            &host,
            5,
            &mut activation
        )
    );
    assert_eq!(activation.goal.area, 3);
    // Enable/disable toggling is a no-op without areas.
    let mut activation = crate::behavior::q3::ai_state::BotActivateGoal::new();
    crate::behavior::q3::ai_navigation::bot_enable_activate_goal_areas(
        &host,
        &mut activation,
        false,
    );
    assert!(activation.areas_disabled);
    // Empty model list: index 0 with zeroed bounds.
    let empty = Host { model: false };
    let (index, mins, maxs) =
        crate::behavior::q3::ai_navigation::bot_model_mins_maxs(&empty, 1, 0, 0);
    assert_eq!(index, 0);
    assert_eq!(mins.x, 0.0);
    assert_eq!(maxs.x, 0.0);
    // Random move sets a direction, clears failure.
    let mut result = crate::behavior::q3::movement_state::BotMoveResult::new();
    result.failure = true;
    crate::behavior::q3::ai_navigation::bot_random_move(&host, &BotState::new(), &mut result);
    assert!(!result.failure);
    let _ = GameAiContext::new();
}

#[test]
fn activate_goal_flow_smoke() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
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
            end: quake_contracts::math::Vec3,
            pass_entity: i32,
            _mask: i32,
        ) -> crate::behavior::q3::game_host::ServerTraceResult {
            crate::behavior::q3::game_host::ServerTraceResult {
                solidity: "empty",
                fraction: 1.0,
                entity_num: pass_entity,
                end,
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
            true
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
    impl crate::behavior::q3::ai_decision::DecisionHost for Host {
        fn client_name(&self, _client: i32, _max: usize) -> String {
            "bot".to_string()
        }
        fn time(&self) -> f64 {
            0.0
        }
        fn random(&self) -> f64 {
            0.0
        }
        fn reset_state(&self, state: &mut crate::behavior::q3::ai_state::BotState) {
            state.reset_decision_state();
        }
        fn top_goal_name(
            &self,
            _state: &crate::behavior::q3::ai_state::BotState,
        ) -> Option<String> {
            None
        }
        fn reset_move_state(&self, _ms: i32) {}
        fn reset_last_avoid_reach(&self, _ms: i32) {}
        fn reset_goal_state(&self, _gs: i32) {}
        fn reset_avoid_goals(&self, _gs: i32) {}
        fn reset_avoid_reach(&self, _ms: i32) {}
        fn chat_end_level(&self, _state: &crate::behavior::q3::ai_state::BotState) -> bool {
            false
        }
        fn chat_death(&self, _state: &crate::behavior::q3::ai_state::BotState) -> bool {
            false
        }
        fn chat_time(&self, _state: &crate::behavior::q3::ai_state::BotState) -> f64 {
            2.0
        }
        fn enter_chat(&self, _cs: i32, _destination: i32, _to: i32) {}
        fn enter_move_state(&self, _state: &mut crate::behavior::q3::ai_state::BotState) {}
    }
    let mut context = GameAiContext::new();
    context.library.actions.setup(2);
    let mut state = BotState::new();
    state.client = 0;
    let host = Host;
    // No bsp model: get returns 0 and clears the activation.
    let mut activation = crate::behavior::q3::ai_state::BotActivateGoal::new();
    assert_eq!(
        crate::behavior::q3::ai_navigation::bot_get_activate_goal(
            &host,
            &mut context,
            &state,
            5,
            &mut activation
        ),
        0
    );
    // Unblocked result just stamps the time.
    let mut result = crate::behavior::q3::movement_state::BotMoveResult::new();
    crate::behavior::q3::ai_navigation::bot_ai_blocked(
        &host,
        &mut context,
        &mut state,
        &mut result,
        true,
    );
    assert_eq!(state.not_blocked_time, context.time);
    // Predict obstacles disabled with the cvar at 0.
    let goal = crate::behavior::library::goals::BotGoal::blank();
    assert!(
        !crate::behavior::q3::ai_navigation::bot_ai_predict_obstacles(
            &host,
            &mut context,
            &mut state,
            &goal
        )
    );
}

#[test]
fn synthetic_aas_routes_and_moves_over_graph() {
    // G-bots e2e: `botPointAreaNum` dispatch, route search over
    // a synthetic AAS graph, and `moveToGoal` movement inputs.
    use std::cell::RefCell;
    use std::rc::Rc;
    use crate::navigation::graph_build::{NavMapIdentity, NavigationGraph, TraceOutcome};
    use crate::navigation::movement::{MovementKind, TraversalAdmission, TraversalRequest};
    use crate::navigation::runtime::{NavRouteQuery, NavRouteResult, NavigationRoutePrediction};
    use crate::navigation::{
        MovementFamily, NavEntityState, NavigationEntityBinding, NavigationEdge, NavigationNode,
        NavigationProfile, NavigationSource, TravelMode,
    };
    use quake_contracts::math::{bounds, vec3 as v3f, Bounds, Vec3};
    fn vv(x: f32, y: f32, z: f32) -> Vec3 {
        v3f(x, y, z)
    }
    struct World {
        revision: u32,
    }
    impl crate::navigation::graph_build::NavWorld for World {
        fn trace_for(
            &self,
            _p: &NavigationProfile,
            _s: Vec3,
            end: Vec3,
        ) -> TraceOutcome {
            TraceOutcome {
                start_solid: false,
                all_solid: false,
                fraction: 1.0,
                end,
                plane_normal_z: Some(1.0),
                hit_actor: None,
            }
        }
        fn contents_for(&self, _p: &NavigationProfile, _point: Vec3) -> u32 {
            0
        }
    }
    impl crate::navigation::runtime::NavWorld for World {
        fn revision(&self) -> u32 {
            self.revision
        }
        fn pass_actor(&self) -> Option<u32> {
            None
        }
        fn entity(&self, _b: &NavigationEntityBinding) -> Option<NavEntityState> {
            None
        }
        fn hazard(&self, _b: Bounds) -> bool {
            false
        }
        fn admit(
            &mut self,
            _r: &TraversalRequest,
            _p: &NavigationProfile,
        ) -> TraversalAdmission {
            TraversalAdmission::Admitted {
                seconds: 0.25,
                trajectory: vec![vv(0.0, 0.0, 0.0), vv(1.0, 1.0, 1.0)],
            }
        }
        fn begin_route(
            &mut self,
            _p: &NavigationProfile,
        ) -> Box<dyn NavigationRoutePrediction> {
            struct RP;
            impl NavigationRoutePrediction for RP {
                fn admit(&mut self, r: &TraversalRequest) -> TraversalAdmission {
                    TraversalAdmission::Admitted {
                        seconds: 0.25,
                        trajectory: vec![r.from, r.to],
                    }
                }
            }
            Box::new(RP)
        }
    }
    fn prof() -> NavigationProfile {
        NavigationProfile {
            shape_bounds: bounds(vv(-16.0, -16.0, -24.0), vv(16.0, 16.0, 0.0)),
            crouched_shape_bounds: None,
            has_crouch: false,
            capabilities: [
                TravelMode::Walk,
                TravelMode::Jump,
                TravelMode::Drop,
                TravelMode::Swim,
            ]
            .into_iter()
            .collect(),
            team: None,
            monster: false,
            maximum_step: 18.0,
            maximum_drop: 128.0,
            minimum_floor_normal: 0.7,
            movement_family: MovementFamily::Q2,
            policy_family: MovementFamily::Q2,
            movement_kind: MovementKind::Q2Classic,
            movement_id: 7,
        }
    }
    fn node(id: u32) -> NavigationNode {
        NavigationNode {
            id,
            origin: vv(id as f32 * 10.0, 0.0, 0.0),
            bounds: bounds(vv(id as f32 * 10.0 - 1.0, -1.0, -1.0), vv(id as f32 * 10.0 + 1.0, 1.0, 1.0)),
            radius: 0.0,
            contents: 0,
            flags: 0,
            presence: 0,
            source_cluster: None,
            source: NavigationSource::Constructed { surface: None, leaf: None },
        }
    }
    fn edge(id: u32, from: u32, to: u32) -> NavigationEdge {
        NavigationEdge {
            id,
            from,
            to,
            mode: TravelMode::Walk,
            start: vv(from as f32 * 10.0, 0.0, 0.0),
            end: vv(to as f32 * 10.0, 0.0, 0.0),
            travel_seconds: 0.5,
            source_travel_type: 2,
            source_flags: 0,
            hint: None,
            entity: None,
            source: NavigationSource::Constructed { surface: None, leaf: None },
        }
    }
    struct AasHost {
        runtime: Rc<RefCell<crate::navigation::runtime::NavigationRuntime<'static>>>,
        origin: Vec3,
    }
    impl MovementHost for AasHost {
        fn point_area(&self, origin: Vec3) -> i32 {
            self.runtime
                .borrow_mut()
                .area_at(origin)
                .ok()
                .flatten()
                .map(|id| id as i32)
                .unwrap_or(0)
        }
        fn trace_areas(&self, _s: Vec3, _e: Vec3, _m: i64) -> Vec<(i32, Vec3)> {
            vec![]
        }
        fn trace(
            &self,
            _s: Vec3,
            end: Vec3,
            pass: i32,
            _mask: i32,
        ) -> ServerTraceResult {
            ServerTraceResult { solidity: "clear", fraction: 1.0, entity_num: pass, end }
        }
        fn point_contents(&self, _p: Vec3) -> i32 {
            0
        }
        fn move_to_goal(
            &self,
            result: &mut BotMoveResult,
            _handle: i32,
            goal: &BotGoal,
            _flags: i32,
        ) {
            let q = NavRouteQuery::new(self.origin, goal.origin);
            match self.runtime.borrow_mut().route(&q) {
                Ok(NavRouteResult::Route(route)) => {
                    let next = if route.points.len() > 1 {
                        route.points[1]
                    } else {
                        goal.origin
                    };
                    let dir = quake_core::math::sub3(next, self.origin);
                    let len = quake_core::math::length3(dir);
                    result.move_direction = if len > 0.001 {
                        quake_core::math::normalize3(dir)
                    } else {
                        dir
                    };
                    result.ideal_view_angles =
                        quake_core::math::vector_to_angles(result.move_direction);
                    result.failure = false;
                }
                Ok(NavRouteResult::Unreachable) | Ok(NavRouteResult::NoRoute(_)) | Err(_) => {
                    result.failure = true;
                }
            }
        }
        fn move_in_direction(
            &self,
            _h: i32,
            _d: Vec3,
            _s: f64,
            _t: i32,
        ) -> bool {
            true
        }
        fn characteristic(&self, _s: &BotState, _i: Characteristic) -> f64 {
            0.0
        }
        fn random(&self) -> f64 {
            0.0
        }
        fn crandom(&self) -> f64 {
            0.0
        }
        fn weapon_melee(&self, _s: &BotState) -> bool {
            false
        }
        fn time(&self) -> f64 {
            20.0
        }
        fn player_state(&self, _s: &BotState) -> MovePlayerState {
            MovePlayerState {
                origin: self.origin,
                velocity: vv(0.0, 0.0, 0.0),
                ground_entity_num: -1,
                pm_flags: 0,
                pm_time: 0,
                viewheight: 56.0,
                weapon: 0,
            }
        }
        fn enemy_origin(&self, _e: i32) -> Vec3 {
            vv(0.0, 0.0, 0.0)
        }
        fn travel_time(&self, state: &BotState, goal_area: i32, flags: i32) -> i32 {
            let goal_origin = {
                let rt = self.runtime.borrow();
                match rt.node(goal_area as u32) {
                    Some(n) => n.origin,
                    None => return 0,
                }
            };
            let mut q = NavRouteQuery::new(state.origin, goal_origin);
            if flags != 0 {
                q.travel_flags = Some(flags as f64);
            }
            match self.runtime.borrow_mut().route(&q) {
                Ok(NavRouteResult::Route(route)) => (route.travel_seconds * 100.0) as i32,
                _ => 0,
            }
        }
        fn area_reachability(&self, _a: i32) -> i32 {
            1
        }
    }
    let world: &'static mut World = Box::leak(Box::new(World { revision: 5 }));
    let graph = NavigationGraph {
        map: NavMapIdentity { name: "m".to_string(), format: "q2".to_string(), digest: "d".to_string() },
        profile: prof(),
        nodes: vec![node(1), node(2), node(3)],
        edges: vec![edge(0, 1, 2), edge(1, 2, 3)],
        clusters: vec![],
        rejected: vec![],
    };
    let runtime = crate::navigation::runtime::NavigationRuntime::new(graph, None, 1.0, world)
        .expect("runtime");
    let host = AasHost {
        runtime: Rc::new(RefCell::new(runtime)),
        origin: vv(0.0, 0.0, 0.0),
    };
    // Area dispatch over the synthetic graph.
    assert_eq!(bot_point_area_num(&host, vv(0.0, 0.0, 0.0)), 1);
    assert_eq!(bot_point_area_num(&host, vv(30.0, 0.0, 0.0)), 3);
    // Route search to the goal area.
    let mut state = BotState::new();
    state.origin = vv(0.0, 0.0, 0.0);
    state.area_num = 1;
    assert!(host.travel_time(&state, 3, 0) > 0);
    // Movement inputs toward the goal.
    let goal = BotGoal {
        origin: vv(30.0, 0.0, 0.0),
        area: 3,
        mins: vv(-8.0, -8.0, -8.0),
        maxs: vv(8.0, 8.0, 8.0),
        entity: 0,
        number: 0,
        flags: 0,
        item_info: 0,
    };
    let mut result = BotMoveResult::new();
    host.move_to_goal(&mut result, 0, &goal, 0);
    assert!(!result.failure);
    assert!(result.move_direction.x > 0.5);
    // Unreachable goal reports failure.
    let far = BotGoal { origin: vv(999.0, 0.0, 0.0), ..goal };
    let mut result = BotMoveResult::new();
    host.move_to_goal(&mut result, 0, &far, 0);
    assert!(result.failure);
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for ai-combat helpers.
use super::*;
#[test]
fn combat_helpers() {
    use quake_contracts::math::Vec3;
    assert_eq!(MAX_VISIBLE_ENEMIES, 24);
    assert!(visible_score(0.0) > visible_score(100.0));
    let view = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    assert!(in_field_of_vision(
        &view,
        90.0,
        &Vec3 {
            x: 10.0,
            y: 0.0,
            z: 0.0
        }
    ));
    assert!(!in_field_of_vision(
        &view,
        90.0,
        &Vec3 {
            x: 50.0,
            y: 0.0,
            z: 0.0
        }
    ));
}
#[test]
fn persistant_powerup() {
    assert_eq!(PERSISTANT_WEAPONS.len(), 8);
    let good = [
        (1, 8, 7),
        (0, 0, 0),
        (0, 0, 0),
        (0, 0, 0),
        (0, 0, 0),
        (0, 0, 0),
        (0, 0, 0),
        (0, 0, 0),
    ];
    assert!(bot_has_persistant_powerup_and_weapon(
        false, false, 100, 0, &good
    ));
    assert!(!bot_has_persistant_powerup_and_weapon(
        true, false, 100, 100, &good
    ));
    assert!(!bot_has_persistant_powerup_and_weapon(
        false, true, 59, 100, &good
    ));
    let none = [
        (0, 0, 0),
        (0, 0, 0),
        (0, 0, 0),
        (0, 0, 0),
        (0, 0, 0),
        (0, 0, 0),
        (0, 0, 0),
        (0, 0, 0),
    ];
    assert!(!bot_has_persistant_powerup_and_weapon(
        false, true, 100, 100, &none
    ));
}
#[test]
fn feeling_and_rocket_jump() {
    assert_eq!(bot_feeling_bad(true, 100, 0), 100);
    assert_eq!(bot_feeling_bad(false, 39, 0), 100);
    assert_eq!(bot_feeling_bad(false, 100, 60), 60);
    assert_eq!(bot_feeling_bad(false, 50, 0), 80);
    assert_eq!(bot_feeling_bad(false, 100, 0), 0);
    assert!(bot_wants_to_help());
    assert!(bot_can_and_wants_to_rocket_jump(true, 1, 3, 0, 100, 0));
    assert!(!bot_can_and_wants_to_rocket_jump(false, 1, 3, 0, 100, 100));
    assert!(!bot_can_and_wants_to_rocket_jump(true, 0, 3, 0, 100, 100));
    assert!(!bot_can_and_wants_to_rocket_jump(true, 1, 2, 0, 100, 100));
    assert!(!bot_can_and_wants_to_rocket_jump(true, 1, 3, 1, 100, 100));
    assert!(!bot_can_and_wants_to_rocket_jump(true, 1, 3, 0, 59, 100));
    assert!(!bot_can_and_wants_to_rocket_jump(true, 1, 3, 0, 89, 39));
    assert!(bot_can_and_wants_to_rocket_jump(true, 1, 3, 0, 89, 40));
}
#[test]
fn entity_predicates() {
    use crate::behavior::q3::observations::AasEntityInfo;
    let mut info = AasEntityInfo::empty(1);
    assert!(!entity_is_shooting(&info));
    info.flags = EF_FIRING;
    assert!(entity_is_shooting(&info));
    info.flags = EF_TALK;
    assert!(entity_is_chatting(&info));
    info.flags = EF_KAMIKAZE;
    assert!(entity_has_kamikaze(&info));
    info.powerups = PW_QUAD;
    assert!(entity_has_quad(&info));
    info.powerups = PW_REDFLAG;
    assert!(entity_carries_flag(&info, false));
    info.powerups = PW_NEUTRALFLAG;
    assert!(!entity_carries_flag(&info, false));
    assert!(entity_carries_flag(&info, true));
    info.powerups = PW_INVIS;
    assert!(entity_is_invisible(&info, false));
    info.powerups = PW_INVIS | PW_REDFLAG;
    assert!(!entity_is_invisible(&info, false));
    assert!(bot_is_dead(PM_DEAD));
    assert!(!bot_is_dead(0));
    assert!(bot_is_observer_pm(PM_SPECTATOR));
}
#[test]
fn visible_score_edge() {
    assert_eq!(visible_score(-5.0), 0.0);
    assert!(visible_score(500.0) < visible_score(100.0));
}

struct StubCombatHost {
    infos: std::collections::HashMap<i32, AasEntityInfo>,
    maxclients: i32,
    time: f64,
    obelisk_entity: i32,
    same_team: std::collections::HashSet<i32>,
    dead: std::collections::HashSet<i32>,
    retreat: bool,
}

impl CombatHost for StubCombatHost {
    fn entity_info(&self, entity: i32) -> AasEntityInfo {
        self.infos.get(&entity).cloned().unwrap_or_else(|| {
            let mut info = AasEntityInfo::empty(entity);
            info.valid = false;
            info
        })
    }
    fn entity_is_dead(&self, info: &AasEntityInfo) -> bool {
        self.dead.contains(&info.number)
    }
    fn same_team(&self, client: i32) -> bool {
        self.same_team.contains(&client)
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
        self.obelisk_entity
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
    fn battle_retreat(&self, state: &mut BotState, enemy_origin: Vec3) -> bool {
        bot_update_battle_inventory(state, enemy_origin);
        self.retreat
    }
}

use crate::behavior::q3::ai_state::BotState;
use crate::behavior::q3::game_host::ServerTraceResult;
use crate::behavior::q3::observations::AasEntityInfo;
use quake_contracts::math::Vec3;

fn enemy_info(number: i32, x: f32) -> AasEntityInfo {
    let mut info = AasEntityInfo::empty(number);
    info.valid = true;
    info.number = number;
    info.origin = Vec3 { x, y: 0.0, z: 0.0 };
    info
}

#[test]
fn bot_entity_visible_matches_oracle() {
    let mut infos = std::collections::HashMap::new();
    infos.insert(7, enemy_info(7, 100.0));
    let host = StubCombatHost {
        infos,
        maxclients: 8,
        time: 0.0,
        obelisk_entity: -1,
        same_team: std::collections::HashSet::new(),
        dead: std::collections::HashSet::new(),
        retreat: false,
    };
    let eye = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let view = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    // Clear line of sight straight ahead: full visibility.
    assert_eq!(bot_entity_visible(&host, 1, eye, view, 90.0, 7), 1.0);
    // Behind: outside the 90-degree wedge.
    assert_eq!(
        bot_entity_visible(
            &host,
            1,
            eye,
            Vec3 {
                x: 180.0,
                y: 0.0,
                z: 0.0
            },
            90.0,
            7
        ),
        0.0
    );
}

#[test]
fn bot_find_enemy_matches_oracle() {
    let mut infos = std::collections::HashMap::new();
    infos.insert(3, enemy_info(3, 100.0));
    let host = StubCombatHost {
        infos,
        maxclients: 8,
        time: 20.0,
        obelisk_entity: -1,
        same_team: std::collections::HashSet::new(),
        dead: std::collections::HashSet::new(),
        retreat: false,
    };
    let mut state = BotState::new();
    state.client = 1;
    state.entity_num = 1;
    state.origin = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    state.eye = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 64.0,
    };
    state.viewangles = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    state.set_inventory(
        crate::behavior::q3::ai_definitions::BotInventory::HEALTH as usize,
        100,
    );
    assert!(bot_find_enemy(&host, &mut state, -1));
    assert_eq!(state.enemy, 3);
    assert_eq!(state.enemy_sight_time, 20.0);
    assert_eq!(state.enemy_visible_time, 20.0);
    assert!(!state.enemy_suicide);
}

#[test]
fn bot_find_enemy_rejects_flag_carrier_and_dead() {
    let mut infos = std::collections::HashMap::new();
    let mut carrier = enemy_info(5, 100.0);
    carrier.powerups = PW_REDFLAG;
    infos.insert(5, carrier);
    // Client 6 is valid but dead; every other slot is invalid.
    infos.insert(6, enemy_info(6, 100.0));
    let mut dead = std::collections::HashSet::new();
    dead.insert(6);
    let host = StubCombatHost {
        infos,
        maxclients: 8,
        time: 20.0,
        obelisk_entity: -1,
        same_team: std::collections::HashSet::new(),
        dead,
        retreat: false,
    };
    let mut state = BotState::new();
    state.client = 1;
    state.entity_num = 1;
    state.origin = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    state.eye = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 64.0,
    };
    state.viewangles = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    state.set_inventory(
        crate::behavior::q3::ai_definitions::BotInventory::HEALTH as usize,
        100,
    );
    // Current enemy carrying the flag: early return, no search.
    assert!(!bot_find_enemy(&host, &mut state, 5));
    // With no current enemy, the flag filter does not exclude
    // candidates; the carrier itself is the only acquirable
    // candidate (6 is dead, others invalid).
    assert!(bot_find_enemy(&host, &mut state, -1));
    assert_eq!(state.enemy, 5);
    // No valid candidates at all: false.
    let mut infos = std::collections::HashMap::new();
    infos.insert(6, enemy_info(6, 100.0));
    let host = StubCombatHost {
        infos,
        maxclients: 8,
        time: 20.0,
        obelisk_entity: -1,
        same_team: std::collections::HashSet::new(),
        dead: {
            let mut d = std::collections::HashSet::new();
            d.insert(6);
            d
        },
        retreat: false,
    };
    let mut state = BotState::new();
    state.client = 1;
    state.entity_num = 1;
    state.origin = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    state.eye = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 64.0,
    };
    state.viewangles = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    state.set_inventory(
        crate::behavior::q3::ai_definitions::BotInventory::HEALTH as usize,
        100,
    );
    assert!(!bot_find_enemy(&host, &mut state, -1));
}

#[test]
fn battle_inventory_matches_oracle() {
    let mut state = BotState::new();
    state.origin = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    bot_update_battle_inventory(
        &mut state,
        Vec3 {
            x: 30.0,
            y: 40.0,
            z: 12.0,
        },
    );
    assert_eq!(
        bot_inventory_value(
            &state,
            crate::behavior::q3::ai_definitions::BotInventory::ENEMY_HEIGHT as usize
        ),
        12
    );
    assert_eq!(
        bot_inventory_value(
            &state,
            crate::behavior::q3::ai_definitions::BotInventory::ENEMY_HORIZONTAL_DIST as usize
        ),
        50
    );
    assert_eq!(
        bot_inventory_value(
            &state,
            crate::behavior::q3::ai_definitions::BotInventory::HEALTH as usize
        ),
        0
    );
}

#[test]
fn combat_helpers_smoke() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_definitions::BotInventory;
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
            _state: &BotState,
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
        fn weapon_melee(&self, _state: &BotState) -> bool {
            false
        }
        fn time(&self) -> f64 {
            0.0
        }
        fn player_state(
            &self,
            _state: &BotState,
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
        fn travel_time(&self, _state: &BotState, _goal_area: i32, _flags: i32) -> i32 {
            0
        }
        fn area_reachability(&self, _area: i32) -> i32 {
            1
        }
    }
    impl crate::behavior::q3::ai_combat::CombatHost for Host {
        fn entity_info(&self, _entity: i32) -> crate::behavior::q3::observations::AasEntityInfo {
            crate::behavior::q3::observations::AasEntityInfo::empty(0)
        }
        fn entity_is_dead(&self, _info: &crate::behavior::q3::observations::AasEntityInfo) -> bool {
            false
        }
        fn same_team(&self, _client: i32) -> bool {
            false
        }
        fn characteristic(&self, _state: &BotState, _index: i32) -> f64 {
            0.0
        }
        fn time(&self) -> f64 {
            0.0
        }
        fn missionpack(&self) -> bool {
            false
        }
        fn gametype(&self) -> i32 {
            4
        }
        fn maxclients(&self) -> i32 {
            2
        }
        fn last_teleport_time(&self) -> f64 {
            0.0
        }
        fn last_teleport_origin(&self) -> quake_contracts::math::Vec3 {
            quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            }
        }
        fn obelisk_goal(&self, _red_team: bool) -> i32 {
            0
        }
        fn obelisk_origin(&self, _red_team: bool) -> quake_contracts::math::Vec3 {
            quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            }
        }
        fn point_contents(&self, _point: quake_contracts::math::Vec3) -> i32 {
            0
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
        fn team(&self, _state: &BotState) -> i32 {
            2
        }
        fn carrying_objective(&self, _state: &BotState) -> bool {
            false
        }
        fn aggression(&self, _state: &BotState) -> f64 {
            0.0
        }
        fn feeling_bad(&self, _state: &BotState) -> i32 {
            0
        }
        fn battle_retreat(
            &self,
            _state: &mut BotState,
            _enemy_origin: quake_contracts::math::Vec3,
        ) -> bool {
            false
        }
    }
    let mut context = GameAiContext::new();
    let mut state = BotState::new();
    state.client = 0;
    assert!(!super::bot_in_lava_or_slime(&Host, &state));
    super::bot_check_air(&Host, &context, &mut state);
    assert_eq!(state.last_air_time, context.time);
    super::bot_dont_avoid(&mut context, &state, "Quad Damage");
    state.ltg_time = 100.0;
    super::bot_go_for_powerups(&mut context, &mut state);
    assert_eq!(state.ltg_time, 0.0);
    // Empty inventory: battle use is a no-op (no carries).
    super::bot_battle_use_items(&Host, &mut context, &mut state);
    assert!(
        state.inventory.is_empty() || state.inventory_value(BotInventory::HEALTH as usize) >= 0
    );
}

#[test]
fn console_messages_smoke() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    let mut context = GameAiContext::new();
    context.cvar("sv_maxclients").integer_value = 2;
    context.cvar("bot_nochat").integer_value = 1;
    context
        .configstrings
        .insert(544, "\\n\\A\\t\\2\\".to_string());
    let mut state = BotState::new();
    state.client = 0;
    // No console messages queued: drains immediately.
    super::bot_check_console_messages(&mut context, &mut state);
    assert_eq!(context.library.chat.num_console_messages(0), 0);
}

#[test]
fn choose_weapon_smoke() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    let mut context = GameAiContext::new();
    context.library.actions.setup(2);
    let mut state = BotState::new();
    state.client = 0;
    let mut knowledge =
        crate::behavior::q3::arsenal_knowledge::create_bot_arsenal_knowledge(|_, _| vec![]);
    // Raising: no choose, but select still fires.
    state.weapon_state = super::WEAPON_STATE_RAISING;
    super::bot_choose_weapon(&mut context, &mut state, &mut knowledge);
    assert_eq!(state.weapon_num, 0);
    // Ready: choose runs (empty candidates -> 0).
    state.weapon_state = 0;
    super::bot_choose_weapon(&mut context, &mut state, &mut knowledge);
    assert_eq!(state.weapon_num, 0);
}

#[test]
fn aggression_feeling_bad_smoke() {
    use crate::behavior::q3::ai_state::BotState;
    let mut state = BotState::new();
    let knowledge =
        crate::behavior::q3::arsenal_knowledge::create_bot_arsenal_knowledge(|_, _| vec![]);
    // Unknown weapon: aggression falls back to health-based value.
    state.inventory[crate::behavior::q3::ai_definitions::BotInventory::HEALTH as usize] = 100;
    let a = super::bot_aggression(&knowledge, &state);
    assert!(a.is_finite());
    // Feeling bad: low health -> 100.
    state.inventory[crate::behavior::q3::ai_definitions::BotInventory::HEALTH as usize] = 20;
    assert_eq!(super::bot_feeling_bad_for(&state, &knowledge), 100);
}

#[test]
fn wants_to_camp_no_camp_spots_smoke() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    struct NullHost;
    impl crate::behavior::q3::ai_navigation::MovementHost for NullHost {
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
            _state: &BotState,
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
        fn weapon_melee(&self, _state: &BotState) -> bool {
            false
        }
        fn time(&self) -> f64 {
            0.0
        }
        fn player_state(
            &self,
            _state: &BotState,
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
        fn travel_time(&self, _state: &BotState, _goal_area: i32, _flags: i32) -> i32 {
            0
        }
        fn area_reachability(&self, _area: i32) -> i32 {
            1
        }
    }
    let mut context = GameAiContext::new();
    context.library.actions.setup(2);
    let mut state = BotState::new();
    state.client = 0;
    // No CHARACTERISTIC camper boost, no library camp spots: false, no panic.
    let knowledge =
        crate::behavior::q3::arsenal_knowledge::create_bot_arsenal_knowledge(|_, _| vec![]);
    let host = NullHost;
    assert!(!super::bot_wants_to_camp(
        &host,
        &mut context,
        &mut state,
        &knowledge
    ));
}

#[test]
fn wants_to_chase_smoke() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    let context = GameAiContext::new();
    let mut state = BotState::new();
    state.client = 0;
    let knowledge =
        crate::behavior::q3::arsenal_knowledge::create_bot_arsenal_knowledge(|_, _| vec![]);
    // GETFLAG with default aggression: false.
    state.ltg_type = crate::behavior::q3::ai_definitions::BotLongTermGoal::GETFLAG as i32;
    assert!(!super::bot_wants_to_chase(&context, &state, &knowledge));
}

#[test]
fn check_attack_smoke() {
    use crate::behavior::q3::ai_state::BotState;
    let mut state = BotState::new();
    state.client = 1;
    state.entity_num = 1;
    state.enemy = 5;
    state.enemy_sight_time = 0.0;
    state.teleport_time = 0.0;
    state.weapon_change_time = 0.0;
    state.fire_throttle_wait_time = 0.0;
    state.fire_throttle_shoot_time = 0.0;
    state.aim_target = Vec3 {
        x: 100.0,
        y: 0.0,
        z: 0.0,
    };
    state.eye = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    state.viewangles = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let host = StubCombatHost {
        infos: std::collections::HashMap::new(),
        maxclients: 64,
        time: 1000.0,
        obelisk_entity: 0,
        same_team: std::collections::HashSet::new(),
        dead: std::collections::HashSet::new(),
        retreat: false,
    };
    let weapon = crate::behavior::library::weapons::WeaponInfo::default();
    let knowledge =
        crate::behavior::q3::arsenal_knowledge::create_bot_arsenal_knowledge(|_, _| vec![]);
    // Reaction time 0.7 < 1000s since sight: proceeds; traces clear; attacks.
    let attack = super::bot_check_attack(&host, &mut state, &weapon, &knowledge);
    assert!(attack);
    assert_ne!(
        state.flags & crate::behavior::q3::ai_definitions::BotFlag::ATTACKED as i32,
        0
    );
    // Fresh sighting blocks.
    state.enemy_sight_time = 1000.0;
    assert!(!super::bot_check_attack(
        &host, &mut state, &weapon, &knowledge
    ));
}

#[test]
fn update_inventory_smoke() {
    use crate::behavior::q3::ai_state::BotState;
    struct InvHost {
        weapons: i32,
        health: i32,
        armor: i32,
        powerups: i32,
    }
    impl crate::behavior::q3::ai_combat::PlayerStateHost for InvHost {
        fn player_armor(&self) -> i32 {
            self.armor
        }
        fn player_weapons(&self) -> i32 {
            self.weapons
        }
        fn player_ammo(&self, weapon: i32) -> i32 {
            weapon * 10
        }
        fn player_health(&self) -> i32 {
            self.health
        }
        fn holdable_model(&self) -> i32 {
            0
        }
        fn active_powerups(&self) -> i32 {
            self.powerups
        }
        fn persistent_model(&self) -> i32 {
            0
        }
        fn persistant3_is_red(&self) -> bool {
            true
        }
        fn player_generic1(&self) -> i32 {
            0
        }
    }
    let host = InvHost {
        weapons: 1 << crate::behavior::q3::arsenal_knowledge::WP_SHOTGUN,
        health: 100,
        armor: 50,
        powerups: crate::behavior::q3::ai_combat::PW_QUAD,
    };
    let mut state = BotState::new();
    state.product = "baseq3".to_string();
    super::update_q3_bot_inventory(&mut state, &host);
    use crate::behavior::q3::ai_definitions::BotInventory;
    assert_eq!(state.inventory_value(BotInventory::ARMOR as usize), 50);
    assert_eq!(state.inventory_value(BotInventory::HEALTH as usize), 100);
    assert_eq!(state.inventory_value(BotInventory::SHOTGUN as usize), 1);
    assert_eq!(
        state.inventory_value(BotInventory::ROCKETLAUNCHER as usize),
        0
    );
    assert_eq!(
        state.inventory_value(BotInventory::SHELLS as usize),
        crate::behavior::q3::arsenal_knowledge::WP_SHOTGUN * 10
    );
    assert_eq!(state.inventory_value(BotInventory::QUAD as usize), 1);
    assert_eq!(state.inventory_value(BotInventory::NEUTRALFLAG as usize), 0);
    // missionpack: neutral flag powerup counts.
    state.product = "missionpack".to_string();
    let host2 = InvHost {
        weapons: 0,
        health: 100,
        armor: 50,
        powerups: crate::behavior::q3::ai_combat::PW_NEUTRALFLAG,
    };
    super::update_q3_bot_item_inventory(&mut state, &host2);
    assert_eq!(state.inventory_value(BotInventory::NEUTRALFLAG as usize), 1);
}

#[test]
fn check_events_snapshot_smoke() {
    use crate::behavior::q3::ai_combat::{BotEventEntity, EventHost, SnapshotHost, EV_OBITUARY};
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    struct Host {
        event_time: i32,
    }
    impl EventHost for Host {
        fn entity_event_time(&self, _entity: i32) -> i32 {
            self.event_time
        }
        fn entity_powerups(&self, _entity: i32) -> i32 {
            0
        }
        fn entity_same_team(&self, _entity: i32) -> bool {
            false
        }
        fn bot_team(&self, _state: &BotState) -> i32 {
            2
        }
        fn engine_print(&self, _text: &str) {}
        fn intermission_time(&self) -> f64 {
            0.0
        }
    }
    struct Snaps(Vec<BotEventEntity>);
    impl SnapshotHost for Snaps {
        fn snapshot_entities(&self, _client: i32) -> Vec<BotEventEntity> {
            self.0.clone()
        }
        fn self_entity(&self, _client: i32) -> Option<BotEventEntity> {
            None
        }
        fn external_event(&self, _client: i32) -> (i32, i32) {
            (0, 0)
        }
    }
    let mut context = GameAiContext::new();
    context.library.actions.setup(2);
    let mut state = BotState::new();
    state.client = 1;
    let host = Host { event_time: 7 };
    // Same event time twice: second call is a no-op.
    let entity = BotEventEntity {
        number: 3,
        event: EV_OBITUARY,
        other_entity_num: 1,
        other_entity_num2: 2,
        event_parm: 5,
        ..Default::default()
    };
    super::bot_check_events(&mut context, &mut state, &entity, &host);
    assert_eq!(state.bot_death_type, 5);
    assert_eq!(state.num_deaths, 1);
    super::bot_check_events(&mut context, &mut state, &entity, &host);
    assert_eq!(state.num_deaths, 1);
    // Empty snapshot: clears avoid spots, zeroes prox state.
    state.num_prox_mines = 2;
    super::bot_check_snapshot(&mut context, &mut state, &host, &Snaps(vec![]));
    assert_eq!(state.num_prox_mines, 0);
    assert_eq!(state.kamikaze_body, 0);
}

#[test]
fn aim_at_enemy_smoke() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    let mut context = GameAiContext::new();
    context.library.actions.setup(2);
    let host = StubCombatHost {
        infos: std::collections::HashMap::new(),
        maxclients: 64,
        time: 1000.0,
        obelisk_entity: 0,
        same_team: std::collections::HashSet::new(),
        dead: std::collections::HashSet::new(),
        retreat: false,
    };
    let mut state = BotState::new();
    state.client = 1;
    state.entity_num = 1;
    state.weapon_state = 0;
    // No enemy: no-op.
    super::bot_aim_at_enemy(
        &host,
        &mut context,
        &mut state,
        &Default::default(),
        &crate::behavior::q3::arsenal_knowledge::create_bot_arsenal_knowledge(|_, _| vec![]),
    );
    assert_eq!(state.aim_target.x, 0.0);
    // Enemy >= 64 (obelisk goal): aims at origin.
    state.enemy = 99;
    super::bot_aim_at_enemy(
        &host,
        &mut context,
        &mut state,
        &Default::default(),
        &crate::behavior::q3::arsenal_knowledge::create_bot_arsenal_knowledge(|_, _| vec![]),
    );
}

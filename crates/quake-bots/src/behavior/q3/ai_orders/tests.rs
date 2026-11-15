// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for ai-orders helpers.
use super::*;
use quake_contracts::math::Vec3;
#[test]
fn carrier_helpers() {
    assert_eq!(bot_ctf_carrying_flag(GT_CTF, 1, 0), 1);
    assert_eq!(bot_ctf_carrying_flag(GT_CTF, 0, 1), 2);
    assert_eq!(bot_ctf_carrying_flag(0, 1, 1), 0);
    assert!(bot_1fctf_carrying_flag(GT_1FCTF, 1));
    assert!(!bot_1fctf_carrying_flag(GT_CTF, 1));
    assert!(bot_harvester_carrying_cubes(GT_HARVESTER, 0, 2));
    assert!(!bot_harvester_carrying_cubes(GT_CTF, 1, 0));
    assert_eq!(bot_synonym_context(GT_CTF, false, true), 1027 + 4);
    assert_eq!(bot_synonym_context(GT_CTF, false, false), 1027 + 8);
    assert_eq!(bot_synonym_context(GT_OBELISK, true, true), 1027 + 32);
    assert_eq!(bot_synonym_context(0, false, true), 1027);
}
#[test]
fn team_helpers() {
    assert!(team_play_is_on(GT_TEAM));
    assert!(!team_play_is_on(0));
    assert_eq!(bot_opposite_team(TEAM_RED), TEAM_BLUE);
    assert_eq!(bot_opposite_team(TEAM_BLUE), TEAM_RED);
    assert_eq!(bot_opposite_team(TEAM_FREE), TEAM_FREE);
    assert_eq!(team_from_config(0, "\\t\\1\\n\\bot"), TEAM_RED);
    assert_eq!(team_from_config(0, "\\t\\2"), TEAM_BLUE);
    assert_eq!(team_from_config(0, "\\t\\3"), TEAM_FREE);
    assert_eq!(team_from_config(200, "\\t\\1"), TEAM_FREE);
    assert!(bot_same_team(0, "\\t\\1", 1, "\\t\\1", GT_TEAM));
    assert!(!bot_same_team(0, "\\t\\1", 1, "\\t\\2", GT_TEAM));
    assert!(!bot_same_team(0, "\\t\\1", 1, "\\t\\1", 0));
}
#[test]
fn clean_and_stristr() {
    assert_eq!(bot_clean_string("hi^1there"), "hithere");
    assert_eq!(bot_clean_string("a^^b"), "a^");
    assert_eq!(bot_clean_string("x\x00y"), "x");
    assert_eq!(stristr("Hello World", "world"), Some("World".to_string()));
    assert_eq!(stristr("abc", "zzz"), None);
}
#[test]
fn target_kind() {
    let n = BotOrderTargetNode {
        name: "flag".to_string(),
        order: 7,
        origin: Some(Vec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        }),
        group: None,
        slot: None,
        waypoint: None,
    };
    match kin_target_kind(&n) {
        BotOrderTargetKind::Position { order, origin } => {
            assert_eq!(order, 7);
            assert_eq!(origin.x, 1.0);
        }
        _ => panic!("expected position"),
    }
    let m = BotOrderTargetNode {
        name: "patrol".to_string(),
        order: 1,
        origin: None,
        group: None,
        slot: None,
        waypoint: None,
    };
    match kin_target_kind(&m) {
        BotOrderTargetKind::Assigned { name, order } => {
            assert_eq!(name, "patrol");
            assert_eq!(order, 1);
        }
        _ => panic!("expected assigned"),
    }
}

#[test]
fn flag_context_forms() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    let mut context = GameAiContext::new();
    context.deathmatch.gametype = 4;
    context.cvar("sv_maxclients").integer_value = 3;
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
    state.inventory[crate::behavior::q3::ai_definitions::BotInventory::REDFLAG as usize] = 1;
    assert_eq!(
        super::bot_ctf_carrying_flag_context(&context, &state),
        crate::behavior::q3::ai_definitions::BotCtfFlag::RED
    );
    state.inventory[crate::behavior::q3::ai_definitions::BotInventory::REDFLAG as usize] = 0;
    assert_eq!(
        super::bot_ctf_carrying_flag_context(&context, &state),
        crate::behavior::q3::ai_definitions::BotCtfFlag::NONE
    );
    assert_eq!(super::client_skin(&context, 0, 128), "");
    context
        .configstrings
        .insert(544, "\\n\\A\\t\\1\\model\\skins/x\\".to_string());
    assert_eq!(super::client_skin(&context, 0, 128), "skins/x");
    assert_eq!(
        super::client_on_same_team_from_name(&mut context, &state, "b"),
        1
    );
    assert_eq!(super::raw_client_name(&context, 999), None);
}

#[test]
fn find_by_name_and_stristr() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    let mut context = GameAiContext::new();
    context.cvar("sv_maxclients").integer_value = 3;
    context.deathmatch.gametype = 3;
    context
        .configstrings
        .insert(544, "\\n\\Alpha\\t\\1\\".to_string());
    context
        .configstrings
        .insert(545, "\\n\\Bravo\\t\\1\\".to_string());
    context
        .configstrings
        .insert(546, "\\n\\Alpha\\t\\2\\".to_string());
    assert_eq!(super::find_client_by_name(&context, "bravo"), 1);
    assert_eq!(super::find_client_by_name(&context, "nosuch"), -1);
    let mut state = BotState::new();
    state.client = 0;
    assert_eq!(super::find_enemy_by_name(&context, &state, "ALPHA"), 0);
    assert_eq!(
        super::stristr("Hello World", "world"),
        Some("World".to_string())
    );
    assert_eq!(super::stristr("Hello", "bye"), None);
    assert!(super::team_play_is_on_context(&context));
}

#[test]
fn carriers_and_helpers() {
    use crate::behavior::q3::ai_context::GameAiContext;
    use crate::behavior::q3::ai_state::BotState;
    struct Host;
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
            100.0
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
    context.cvar("sv_maxclients").integer_value = 3;
    context.deathmatch.gametype = 4;
    context.deathmatch.ctf_red_flag.area = 5;
    context.deathmatch.ctf_blue_flag.area = 6;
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
    // No carriers observed: -1.
    assert_eq!(super::bot_team_flag_carrier(&context, &state), -1);
    assert_eq!(
        super::bot_team_flag_carrier_visible(&Host, &context, &state),
        -1
    );
    assert_eq!(
        super::bot_visible_team_mates_and_enemies(&Host, &context, &state, 1000.0),
        (0, 0)
    );
    // CTF retreat with no flag: no-op; seek reaches decision tail.
    super::bot_ctf_retreat_goals(&Host, &mut context, &mut state);
    super::bot_ctf_seek_goals(&Host, &mut context, &mut state);
    super::bot_team_goals(&Host, &mut context, &mut state, false);
    assert_eq!(state.order_time, 0.0);
    // Obelisk retreat is a source no-op.
    super::bot_obelisk_retreat_goals(&Host, &mut context, &mut state);
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for ai-state cells.

use super::*;
#[test]
fn activate_goal_matches_source() {
    assert_eq!(ACTIVATE_GOAL_BYTES, 244);
    let mut a = BotActivateGoal::new();
    assert_eq!(a.areas.len(), 32);
    a.weapon = 5;
    let mut b = BotActivateGoal::new();
    b.copy_from(&a);
    assert_eq!(b.weapon, 5);
    b.clear();
    assert_eq!(b.weapon, 0);
}
#[test]
fn lookup_tables_match_source() {
    assert_eq!(COMMAND_WEAPONS.len(), 14);
    assert_eq!(COMMAND_WEAPONS[9], 9);
    assert_eq!(PLAYER_MOVE_TYPES.len(), 7);
    assert_eq!(PLAYER_MOVE_TYPES[3], 3);
    assert_eq!(PLAYER_WEAPON_STATES, [0, 1, 2, 3]);
    assert_eq!(BOT_SETUP_STAGES.len(), 17);
    assert_eq!(BOT_SETUP_STAGES[0], "allocated");
    assert_eq!(BOT_SETUP_STAGES[16], "session");
}

#[test]
fn goal_state_matches_source_bytes() {
    assert_eq!(
        BOT_STATE_SOURCE_BYTES,
        57 * 4
            + 56 * 4
            + 12 * 12
            + 5 * 4
            + (1024 + 256 + 64) * 4
            + 5 * 56
            + 8 * 244
            + 80
            + 468
            + 24
            + 292
    );
    let zero = BotGoalState::new();
    assert_eq!(zero.area, 0);
    let bytes = vec![0u8; 56];
    let parsed = BotGoalState::from_bytes(&bytes).unwrap();
    assert_eq!(parsed.area, 0);
    assert_eq!(
        BotGoalState::from_bytes(&bytes[..10]).unwrap_err(),
        "bot_goal_t requires 56 bytes"
    );
    let mut w = BotWaypoint::new();
    assert!(!w.in_use);
    assert_eq!(w.goal.area, 0);
}

#[test]
fn bot_state_inventory() {
    let mut s = BotState::new();
    s.set_inventory(29, 42);
    assert_eq!(s.inventory_value(29), 42);
    assert_eq!(s.inventory_value(0), 0);
}
#[test]
fn goal_state_copy_and_clear() {
    let mut a = BotGoalState::new();
    a.area = 7;
    a.origin.x = 1.0;
    let b = BotGoalState {
        area: 1,
        origin: quake_contracts::math::Vec3 {
            x: 2.0,
            y: 0.0,
            z: 0.0,
        },
        mins: quake_contracts::math::Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        maxs: quake_contracts::math::Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        entity: 0,
        number: 0,
        flags: 0,
        item_info: 0,
    };
    a.copy_from(&b);
    assert_eq!(a.area, 1);
    assert_eq!(a.origin.x, 2.0);
    a.clear();
    assert_eq!(a.area, 0);
    assert_eq!(a.origin.x, 0.0);
}

#[test]
fn full_bot_state_defaults_match_source() {
    let s = BotState::new();
    assert!(!s.inuse);
    assert_eq!(s.client, 0);
    assert_eq!(s.entity_num, 0);
    assert_eq!(s.inventory.len(), 256);
    assert_eq!(s.prox_mines.len(), 64);
    assert_eq!(s.entity_event_time.len(), 1024);
    assert_eq!(s.activate_goal_heap.len(), 8);
    assert_eq!((s.origin.x, s.origin.y, s.origin.z), (0.0, 0.0, 0.0));
    assert_eq!(s.presence_type, 0);
    assert!(matches!(s.setup, BotSetupProgress::Empty));
    assert!(s.scripted_order.is_none());
    assert!(s.ai_node.is_none());
    assert!(s.activate_stack.is_none());
    assert!(s.checkpoints.is_none());
    assert!(s.team_leader.is_empty());
    assert!(s.subteam.is_empty());
}

#[test]
fn reset_decision_state_matches_source_preservation() {
    let mut s = BotState::new();
    s.inuse = true;
    s.client = 3;
    s.entity_num = 7;
    s.settings.skill = 2;
    s.settings.character_file = "bomber.c".to_string();
    s.enter_game_time = 99.0;
    s.character = 5;
    s.ms = 1;
    s.gs = 2;
    s.cs = 3;
    s.ws = 4;
    // Decision state to be wiped.
    s.enemy = 9;
    s.think_time = 1.0;
    s.ltg_type = 6;
    s.team_leader = "alice".to_string();
    s.ai_node = Some(AiNode::BattleFight);
    s.checkpoints = Some(2);
    s.activate_stack = Some(1);
    s.reset_decision_state();
    // Preserved (TS memset/restore leaves these + raw bits).
    assert!(s.inuse);
    assert_eq!(s.client, 3);
    assert_eq!(s.entity_num, 7);
    assert_eq!(s.settings.skill, 2);
    assert_eq!(s.settings.character_file, "bomber.c");
    assert_eq!(s.enter_game_time, 99.0);
    assert_eq!(s.character, 5);
    assert_eq!(s.ms, 1);
    assert_eq!(s.gs, 2);
    assert_eq!(s.cs, 3);
    assert_eq!(s.ws, 4);
    // Wiped.
    assert_eq!(s.enemy, 0);
    assert_eq!(s.think_time, 0.0);
    assert_eq!(s.ltg_type, 0);
    assert!(s.team_leader.is_empty());
    assert!(s.ai_node.is_none());
    assert!(s.checkpoints.is_none());
    assert!(s.activate_stack.is_none());
    assert!(s.activate_goal_heap.iter().all(|goal| goal.next.is_none()));
}

#[test]
fn bot_state_clear_matches_source_full_memset() {
    let mut s = BotState::new();
    s.inuse = true;
    s.client = 5;
    s.settings.skill = 1;
    s.setup = BotSetupProgress::Complete;
    s.clear();
    assert!(!s.inuse);
    assert_eq!(s.client, 0);
    assert_eq!(s.settings.skill, 0);
    assert!(matches!(s.setup, BotSetupProgress::Empty));
}

#[test]
fn team_leader_copy_variants_match_source() {
    let mut s = BotState::new();
    // Q_strncpyz pads the destination (plain copy).
    s.copy_team_leader("bob");
    assert_eq!(s.team_leader, "bob");
    // Client-name variant: color escapes and bytes >126 dropped.
    s.copy_team_leader_client_name("^1b^8ob");
    assert_eq!(s.team_leader, "bob");
    s.copy_team_leader_client_name("a\x7fb");
    assert_eq!(s.team_leader, "ab");
    s.copy_team_leader_with_overflow("carl");
    assert_eq!(s.team_leader, "carl");
    s.clear_team_leader();
    assert!(s.team_leader.is_empty());
    s.copy_subteam("dave");
    assert_eq!(s.subteam, "dave");
    s.clear_subteam();
    assert!(s.subteam.is_empty());
}

#[test]
fn bot_state_store_matches_source() {
    let mut store = BotStateStore::new();
    assert!(store.get(0).is_none());
    {
        let state = store.acquire(5);
        state.client = 5;
        state.inuse = true;
    }
    assert!(store.get(5).is_some());
    assert_eq!(store.get(5).expect("state").client, 5);
    // Acquire reuses the cell.
    {
        let state = store.acquire(5);
        assert!(state.inuse);
    }
    assert!(store.get(6).is_none());
    store.clear();
    assert!(store.get(5).is_none());
}

#[test]
fn bot_state_save_restore_matches_oracle() {
    use crate::behavior::orders::{BotOrder, BotOrderEntity, BotOrderProgress, BotOrderState};
    use quake_contracts::math::Vec3;
    let mut s = BotState::new();
    s.inuse = true;
    s.client = 3;
    s.entity_num = 44;
    s.enemy = 9;
    s.think_time = 12.5;
    s.origin = Vec3 {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    };
    s.presence_type = 2;
    s.team_leader = "alice".to_string();
    s.subteam = "red".to_string();
    s.formation_teammate = "bob".to_string();
    s.ai_node = Some(AiNode::BattleChase);
    s.settings.skill = 2;
    s.settings.character_file = "bomber.c".to_string();
    s.settings.team = "red".to_string();
    s.setup = BotSetupProgress::SettingUp {
        stage: "move-state",
    };
    s.scripted_order = Some(BotOrderState {
        order: BotOrder::Follow {
            entity: BotOrderEntity {
                number: 7,
                generation: 3,
            },
        },
        progress: BotOrderProgress::InProgress,
    });
    s.activate_stack = Some(2);
    s.activate_goal_heap[2].next = Some(1);
    s.checkpoints = Some(4);
    s.inventory[29] = 42;
    s.prox_mines[1] = 5;
    let waypoint_id = |id: Option<usize>| id;
    let saved = s.capture_save_state(&waypoint_id);
    assert_eq!(saved["aiNode"], "battle-chase");
    assert_eq!(saved["fields"]["enemy"], 9);
    assert_eq!(saved["fields"]["origin"]["z"], 3.0);
    let mut fresh = BotState::new();
    fresh
        .restore_save_state(&saved, &waypoint_id)
        .expect("restore");
    assert!(fresh.inuse);
    assert_eq!(fresh.client, 3);
    assert_eq!(fresh.enemy, 9);
    assert_eq!(fresh.think_time, 12.5);
    assert_eq!(
        fresh.origin,
        Vec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0
        }
    );
    assert_eq!(fresh.presence_type, 2);
    assert_eq!(fresh.team_leader, "alice");
    assert_eq!(fresh.subteam, "red");
    assert_eq!(fresh.formation_teammate, "bob");
    assert_eq!(fresh.ai_node, Some(AiNode::BattleChase));
    assert_eq!(fresh.settings.skill, 2);
    assert_eq!(fresh.settings.character_file, "bomber.c");
    assert!(matches!(
        fresh.setup,
        BotSetupProgress::SettingUp {
            stage: "move-state"
        }
    ));
    assert_eq!(
        fresh.scripted_order,
        Some(BotOrderState {
            order: BotOrder::Follow {
                entity: BotOrderEntity {
                    number: 7,
                    generation: 3
                }
            },
            progress: BotOrderProgress::InProgress,
        })
    );
    assert_eq!(fresh.activate_stack, Some(2));
    assert_eq!(fresh.activate_goal_heap[2].next, Some(1));
    assert_eq!(fresh.checkpoints, Some(4));
    assert_eq!(fresh.inventory[29], 42);
    assert_eq!(fresh.prox_mines[1], 5);
    // Capture is a fixpoint.
    assert_eq!(fresh.capture_save_state(&waypoint_id), saved);
    // Empty state round-trips.
    let empty = BotState::new();
    let saved = empty.capture_save_state(&waypoint_id);
    let mut fresh2 = BotState::new();
    fresh2
        .restore_save_state(&saved, &waypoint_id)
        .expect("restore");
    assert!(!fresh2.inuse);
    assert_eq!(fresh2.enemy, 0);
    // Tampered activation extent is rejected.
    let mut bad = saved.clone();
    bad["activationNext"] = serde_json::json!([]);
    let mut fresh3 = BotState::new();
    assert!(fresh3.restore_save_state(&bad, &waypoint_id).is_err());
    // Point order round-trips.
    let mut s = BotState::new();
    s.scripted_order = Some(BotOrderState {
        order: BotOrder::Point {
            point: Vec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
        },
        progress: BotOrderProgress::Success,
    });
    let saved = s.capture_save_state(&waypoint_id);
    let mut fresh4 = BotState::new();
    fresh4
        .restore_save_state(&saved, &waypoint_id)
        .expect("restore");
    assert_eq!(
        fresh4.scripted_order,
        Some(BotOrderState {
            order: BotOrder::Point {
                point: Vec3 {
                    x: 1.0,
                    y: 2.0,
                    z: 3.0
                }
            },
            progress: BotOrderProgress::Success,
        })
    );
}

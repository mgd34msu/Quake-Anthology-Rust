// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for behavior orders.
use super::*;
use quake_contracts::math::Vec3;

#[test]
fn order_status_and_active() {
    let p = BotOrderState {
        order: BotOrder::Point {
            point: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        },
        progress: BotOrderProgress::InProgress,
    };
    assert_eq!(bot_order_status(None), 0);
    assert_eq!(bot_order_status(Some(&p)), 2);
    assert!(bot_order_active(Some(&p)));
    let done = BotOrderState {
        progress: BotOrderProgress::Success,
        ..p
    };
    assert_eq!(bot_order_status(Some(&done)), 1);
    assert!(!bot_order_active(Some(&done)));
    let bad = BotOrderState {
        progress: BotOrderProgress::Error,
        ..p
    };
    assert_eq!(bot_order_status(Some(&bad)), 0);
    assert!(!bot_order_active(Some(&bad)));
    let follow = BotOrderState {
        order: BotOrder::Follow {
            entity: BotOrderEntity {
                number: 1,
                generation: 2,
            },
        },
        progress: BotOrderProgress::Success,
    };
    assert!(bot_order_active(Some(&follow)));
}

#[test]
fn same_order() {
    let a = BotOrder::Point {
        point: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
    };
    let b = BotOrder::Point {
        point: Vec3 {
            x: 7.0,
            y: 0.0,
            z: 0.0,
        },
    };
    let c = BotOrder::Point {
        point: Vec3 {
            x: 8.0,
            y: 0.0,
            z: 0.0,
        },
    };
    assert!(same_bot_order(&a, &b));
    assert!(!same_bot_order(&a, &c));
    let f1 = BotOrder::Follow {
        entity: BotOrderEntity {
            number: 1,
            generation: 2,
        },
    };
    let f2 = BotOrder::Follow {
        entity: BotOrderEntity {
            number: 1,
            generation: 3,
        },
    };
    assert!(same_bot_order(&f1, &f1));
    assert!(!same_bot_order(&f1, &f2));
    assert!(!same_bot_order(&a, &f1));
}

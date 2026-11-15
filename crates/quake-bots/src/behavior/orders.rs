// SPDX-License-Identifier: GPL-2.0-or-later
//! Order status helpers. Port of `bots/behavior/orders.ts` (pure).

use quake_contracts::math::Vec3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BotOrderEntity {
    pub number: i32,
    pub generation: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BotOrder {
    Point { point: Vec3 },
    Follow { entity: BotOrderEntity },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotOrderProgress {
    InProgress,
    Success,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BotOrderState {
    pub order: BotOrder,
    pub progress: BotOrderProgress,
}

/// `BotGoalStatus` (`0 | 1 | 2`) from `bots/behavior/orders.ts`.
pub type BotGoalStatus = i32;

pub fn bot_order_status(state: Option<&BotOrderState>) -> i32 {
    match state {
        None => 0,
        Some(s) => match s.progress {
            BotOrderProgress::Error => 0,
            BotOrderProgress::Success => 1,
            BotOrderProgress::InProgress => 2,
        },
    }
}

pub fn bot_order_active(state: Option<&BotOrderState>) -> bool {
    match state {
        None => false,
        Some(s) => {
            s.progress != BotOrderProgress::Error
                && (s.progress == BotOrderProgress::InProgress
                    || matches!(s.order, BotOrder::Follow { .. }))
        }
    }
}

pub fn same_bot_order(left: &BotOrder, right: &BotOrder) -> bool {
    match (left, right) {
        (BotOrder::Point { point: a }, BotOrder::Point { point: b }) => {
            ((a.x - b.x).powi(2) + (a.y - b.y).powi(2) + (a.z - b.z).powi(2)).sqrt() < 8.0
        }
        (BotOrder::Follow { entity: a }, BotOrder::Follow { entity: b }) => {
            a.number == b.number && a.generation == b.generation
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests;

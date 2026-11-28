// SPDX-License-Identifier: GPL-2.0-or-later
//! Random step result.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RandomStep {
    pub seed: i32,
    pub value: f64,
}

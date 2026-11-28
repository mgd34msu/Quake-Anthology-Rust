// SPDX-License-Identifier: GPL-2.0-or-later
//! Damage feedback.
//! Port of `src/world/gameplay/authority.ts` feedback subset.

#[derive(Clone, Debug, PartialEq)]
pub enum FeedbackKind {
    Q1,
    Q2 { knockback: f32 },
    Q3,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DamageFeedback {
    pub kind: FeedbackKind,
    pub instruction: Option<String>,
}

/// Selects the knockback to apply: Q2 feedback overrides the request.
pub fn feedback_kick(request_knockback: f32, feedback: Option<&DamageFeedback>) -> f32 {
    match feedback {
        Some(DamageFeedback {
            kind: FeedbackKind::Q2 { knockback },
            ..
        }) => *knockback,
        _ => request_knockback,
    }
}

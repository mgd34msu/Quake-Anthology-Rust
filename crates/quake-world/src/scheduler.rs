// SPDX-License-Identifier: GPL-2.0-or-later
//! Frame scheduler. Port of `src/world/scheduler.ts` (ordering + think time).

use quake_contracts::time::{ClockProfile, FrameContext, SourceTime};

use crate::clocks::{same_time_unit, validate_time};

/// Deadlines select eligibility; source traversal selects execution order.
#[derive(Debug)]
pub struct InvocationOrder<'a> {
    pub source_slot: u32,
    pub sequence: u64,
    pub _marker: std::marker::PhantomData<&'a ()>,
}


/// Invocation identity for ordering: provider, source slot, sequence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvocationOrderWithProvider {
    pub provider: quake_contracts::identity::ProviderId,
    pub source_slot: u32,
    pub sequence: u64,
}

/// `compareInvocationOrder` in `world/scheduler.ts`: provider rank under
/// mixed ordering, then source slot, then sequence.
pub fn compare_invocation_order(
    ordering: &quake_contracts::time::FrameOrdering,
    left: &InvocationOrderWithProvider,
    right: &InvocationOrderWithProvider,
) -> std::cmp::Ordering {
    if let quake_contracts::time::FrameOrdering::Mixed { providers } = ordering {
        let left_provider = providers
            .iter()
            .position(|provider| *provider == left.provider)
            .expect("Provider is absent from mixed frame ordering");
        let right_provider = providers
            .iter()
            .position(|provider| *provider == right.provider)
            .expect("Provider is absent from mixed frame ordering");
        if left_provider != right_provider {
            return left_provider.cmp(&right_provider);
        }
    }
    left.source_slot
        .cmp(&right.source_slot)
        .then(left.sequence.cmp(&right.sequence))
}

/// null means not due; the returned time is the time visible inside the callback.
pub fn think_callback_time(
    profile: &ClockProfile,
    due: SourceTime,
    frame: &FrameContext,
) -> Option<SourceTime> {
    validate_time(&due);
    validate_time(&frame.time);
    validate_time(&frame.elapsed);
    same_time_unit(&due, &frame.time);
    same_time_unit(&frame.time, &frame.elapsed);
    assert!(
        frame.elapsed.value() >= 0.0,
        "Frame elapsed time cannot be negative"
    );
    let seconds = matches!(
        profile,
        ClockProfile::Q1Netquake { .. }
            | ClockProfile::Q1Quakeworld { .. }
            | ClockProfile::Q2Classic { .. }
    );
    let is_seconds = matches!(due, SourceTime::Seconds(_));
    assert!(
        is_seconds == seconds,
        "Think clock has the wrong source unit"
    );
    if due.value() <= 0.0 {
        return None;
    }
    match profile {
        ClockProfile::Q1Netquake { .. } | ClockProfile::Q1Quakeworld { .. } => {
            if due.value() > frame.time.value() + frame.elapsed.value() {
                None
            } else {
                Some(SourceTime::seconds(due.value().max(frame.time.value())))
            }
        }
        ClockProfile::Q2Classic { .. } => {
            if due.value() > frame.time.value() + 0.001 {
                None
            } else {
                Some(frame.time)
            }
        }
        ClockProfile::Q2Rerelease { .. } => {
            if due.value() > frame.time.value() {
                None
            } else {
                Some(frame.time)
            }
        }
        ClockProfile::Q3 { .. } => {
            if (due.value() as f32 as f64) > frame.time.value() {
                None
            } else {
                Some(frame.time)
            }
        }
    }
}

fn compare_source_slot(
    left_slot: u32,
    left_seq: u64,
    right_slot: u32,
    right_seq: u64,
) -> std::cmp::Ordering {
    left_slot.cmp(&right_slot).then(left_seq.cmp(&right_seq))
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::time::{FramePhase, SourceTime};

    #[test]
    fn q1_think_due_window() {
        let profile = ClockProfile::Q1Netquake {
            minimum_frame_seconds: 0.001,
            maximum_frame_seconds: 0.1,
            fixed_frame_seconds: None,
        };
        let frame = FrameContext {
            frame: 0,
            time: SourceTime::seconds(1.0),
            elapsed: SourceTime::seconds(0.016),
            phase: FramePhase::FrameEntry,
        };
        assert!(think_callback_time(&profile, SourceTime::seconds(1.01), &frame).is_some());
        assert!(think_callback_time(&profile, SourceTime::seconds(2.0), &frame).is_none());
        assert!(think_callback_time(&profile, SourceTime::seconds(0.0), &frame).is_none());
    }

    #[test]
    fn ordering_is_source_slot_then_sequence() {
        assert_eq!(
            compare_source_slot(2, 0, 1, 99),
            std::cmp::Ordering::Greater
        );
        assert_eq!(compare_source_slot(1, 2, 1, 1), std::cmp::Ordering::Greater);
    }
}

#[cfg(test)]
mod ordering_tests {
    use super::*;

    fn order(provider: &str, slot: u32, sequence: u64) -> InvocationOrderWithProvider {
        InvocationOrderWithProvider {
            provider: provider.to_string(),
            source_slot: slot,
            sequence,
        }
    }

    #[test]
    fn native_orders_by_slot_then_sequence() {
        let ordering = quake_contracts::time::FrameOrdering::Native {
            clock: ClockProfile::default(),
        };
        let left = order("world:actors", 3, 2);
        let right = order("world:actors", 3, 1);
        assert_eq!(
            compare_invocation_order(&ordering, &left, &right),
            std::cmp::Ordering::Greater
        );
        let earlier = order("world:actors", 1, 9);
        assert_eq!(
            compare_invocation_order(&ordering, &earlier, &left),
            std::cmp::Ordering::Less
        );
    }

    #[test]
    fn mixed_orders_by_provider_first() {
        let ordering = quake_contracts::time::FrameOrdering::Mixed {
            providers: vec![
                "world:actors".to_string(),
                "game:missions".to_string(),
            ],
        };
        let left = order("game:missions", 1, 0);
        let right = order("world:actors", 9, 9);
        assert_eq!(
            compare_invocation_order(&ordering, &left, &right),
            std::cmp::Ordering::Greater
        );
    }
}

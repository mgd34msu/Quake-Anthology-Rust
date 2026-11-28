// SPDX-License-Identifier: GPL-2.0-or-later
//! Provider frame projection.
//! Port of `src/app/bootstrap/simulation/provider-frames.ts`
//! (`providerFrame`).

use crate::time::{ClockProfile, FrameContext, SourceTime};

fn starts_interval(profile: &ClockProfile) -> bool {
    matches!(
        profile,
        ClockProfile::Q1Netquake { .. } | ClockProfile::Q1Quakeworld { .. }
    )
}

fn same_kind(first: &ClockProfile, second: &ClockProfile) -> bool {
    std::mem::discriminant(first) == std::mem::discriminant(second)
}

/// Projects the active shared-world interval into a source callback's clock.
pub fn provider_frame(
    frame: &FrameContext,
    world_profile: &ClockProfile,
    provider_profile: &ClockProfile,
) -> FrameContext {
    if same_kind(world_profile, provider_profile) {
        return frame.clone();
    }
    let milliseconds = frame.time.to_milliseconds();
    let elapsed_milliseconds = frame.elapsed.to_milliseconds();
    let start = if starts_interval(world_profile) {
        milliseconds
    } else {
        milliseconds - elapsed_milliseconds
    };
    let time = if starts_interval(provider_profile) {
        start
    } else {
        start + elapsed_milliseconds
    };
    let use_milliseconds = matches!(
        provider_profile,
        ClockProfile::Q2Rerelease { .. } | ClockProfile::Q3 { .. }
    );
    FrameContext {
        frame: frame.frame,
        phase: frame.phase,
        time: if use_milliseconds {
            SourceTime::milliseconds(time)
        } else {
            SourceTime::seconds(time / 1000.0)
        },
        elapsed: if use_milliseconds {
            SourceTime::milliseconds(elapsed_milliseconds)
        } else {
            SourceTime::seconds(elapsed_milliseconds / 1000.0)
        },
    }
}

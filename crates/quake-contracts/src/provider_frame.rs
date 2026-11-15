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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::FramePhase;

    fn context(time: SourceTime, elapsed: SourceTime) -> FrameContext {
        FrameContext {
            frame: 1,
            time,
            elapsed,
            phase: FramePhase::FrameEntry,
        }
    }

    #[test]
    fn same_kind_passes_through() {
        let frame = context(SourceTime::seconds(1.5), SourceTime::seconds(0.1));
        let projected = provider_frame(
            &frame,
            &ClockProfile::Q1Netquake {
                minimum_frame_seconds: 0.001,
                maximum_frame_seconds: 0.1,
                fixed_frame_seconds: None,
            },
            &ClockProfile::Q1Netquake {
                minimum_frame_seconds: 0.001,
                maximum_frame_seconds: 0.1,
                fixed_frame_seconds: None,
            },
        );
        assert_eq!(projected.time, frame.time);
        assert_eq!(projected.elapsed, frame.elapsed);
    }

    #[test]
    fn netquake_to_rerelease_converts_units() {
        let frame = context(SourceTime::seconds(1.5), SourceTime::seconds(0.1));
        let projected = provider_frame(
            &frame,
            &ClockProfile::Q1Netquake {
                minimum_frame_seconds: 0.001,
                maximum_frame_seconds: 0.1,
                fixed_frame_seconds: None,
            },
            &ClockProfile::Q2Rerelease { frame_milliseconds: 25 },
        );
        assert_eq!(projected.time, SourceTime::milliseconds(1600.0));
        assert_eq!(projected.elapsed, SourceTime::milliseconds(100.0));
    }

    #[test]
    fn classic_to_netquake_uses_interval_start() {
        let frame = context(SourceTime::milliseconds(1500.0), SourceTime::milliseconds(100.0));
        let projected = provider_frame(
            &frame,
            &ClockProfile::Q2Classic { frame_milliseconds: 100 },
            &ClockProfile::Q1Netquake {
                minimum_frame_seconds: 0.001,
                maximum_frame_seconds: 0.1,
                fixed_frame_seconds: None,
            },
        );
        // World profile does not start at interval: start = 1400ms.
        assert_eq!(projected.time, SourceTime::seconds(1.4));
        assert_eq!(projected.elapsed, SourceTime::seconds(0.1));
    }

    #[test]
    fn preserves_identity_fields() {
        let mut frame = context(SourceTime::seconds(1.0), SourceTime::seconds(0.05));
        frame.frame = 42;
        frame.phase = FramePhase::EntityPhysics;
        let projected = provider_frame(
            &frame,
            &ClockProfile::Q1Netquake {
                minimum_frame_seconds: 0.001,
                maximum_frame_seconds: 0.1,
                fixed_frame_seconds: None,
            },
            &ClockProfile::Q3 {
                server_frame_milliseconds: 50,
                fixed_movement_milliseconds: None,
                maximum_command_milliseconds: 200,
            },
        );
        assert_eq!(projected.frame, 42);
        assert_eq!(projected.phase, FramePhase::EntityPhysics);
    }
}

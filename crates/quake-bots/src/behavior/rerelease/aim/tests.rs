// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for rerelease aim.
use super::*;
#[test]
fn aim_converges_and_leads() {
    let settings = BotAimingSettings {
        max_acceleration: 360.0,
        spring_stiffness: 100.0,
        damping: 20.0,
        velocity_offset: 0.5,
        lead_targets: false,
        modifier_max_angle: 0.0,
        modifier_apply_time: 0.0,
        modifier_accel_scalar: 1.0,
        modifier_spring_scalar: 1.0,
        modifier_damping_scalar: 1.0,
    };
    let lead = aim_lead_point((0.0, 0.0, 0.0), (2.0, 0.0, 0.0), &settings);
    assert_eq!(lead.0, 1.0);
    let mut state = BotAimState::new(10.0, 0.0);
    let (pitch, yaw) = aim_step(&mut state, (1.0, 0.0, 0.0), &settings, 0.05, 0.0);
    assert!(pitch.is_finite() && yaw.is_finite());
    assert!(aim_error(&state, (1.0, 0.0, 0.0)) < 10.0);
}

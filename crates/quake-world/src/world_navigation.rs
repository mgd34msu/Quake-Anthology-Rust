// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot navigation profiles and mover-admission kernels.
//! Port of the pure remainder of `src/app/bootstrap/simulation/navigation.ts`
//! (`botNavigationProfile`, the prediction-driver input scaling, and the
//! checkpoint remap rules). The host-bound parts — `SharedSimulation`,
//! scene queries, entity/hazard lookup, map loading, and the AAS
//! `NavigationRuntime` — stay cross-crate behind injected closures.

use quake_contracts::math::Vec3;

/// Travel modes admitted by a bot navigation profile (`TravelMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TravelMode {
    Walk,
    Crouch,
    Jump,
    Drop,
    Swim,
    WaterJump,
    Ladder,
    Mover,
    Teleport,
    JumpPad,
}

impl TravelMode {
    pub fn name(&self) -> &'static str {
        match self {
            TravelMode::Walk => "walk",
            TravelMode::Crouch => "crouch",
            TravelMode::Jump => "jump",
            TravelMode::Drop => "drop",
            TravelMode::Swim => "swim",
            TravelMode::WaterJump => "water-jump",
            TravelMode::Ladder => "ladder",
            TravelMode::Mover => "mover",
            TravelMode::Teleport => "teleport",
            TravelMode::JumpPad => "jump-pad",
        }
    }
}

/// Movement family a profile is built for (from `MovementProfile` kinds).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovementKind {
    Q1Netquake,
    Q1Quakeworld,
    Q2Classic,
    Q2Rerelease,
    Q3,
}

impl MovementKind {
    pub fn from_kind(kind: &str) -> Option<Self> {
        match kind {
            "q1-netquake" => Some(Self::Q1Netquake),
            "q1-quakeworld" => Some(Self::Q1Quakeworld),
            "q2-classic" => Some(Self::Q2Classic),
            "q2-rerelease" => Some(Self::Q2Rerelease),
            "q3" => Some(Self::Q3),
            _ => None,
        }
    }
}

/// `NavigationProfile` from `bots/navigation` as consumed by
/// `botNavigationProfile` in `simulation/navigation.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NavigationProfile {
    pub movement_kind: MovementKind,
    pub crouches: bool,
    pub has_crouched_shape: bool,
    pub capabilities: Vec<TravelMode>,
    pub maximum_step: f64,
    pub minimum_floor_normal: f64,
    pub maximum_drop: f64,
    pub team: Option<i64>,
    pub monster: bool,
}

/// `botNavigationProfile`: walking modes always; crouching adds `crouch`;
/// Q3 adds teleport/jump-pad (TFL_DEFAULT includes both, routing selects
/// by travel flag).
pub fn bot_navigation_profile(movement_kind: MovementKind) -> NavigationProfile {
    let crouches = matches!(
        movement_kind,
        MovementKind::Q2Classic | MovementKind::Q2Rerelease | MovementKind::Q3
    );
    let mut capabilities = vec![
        TravelMode::Walk,
        TravelMode::Jump,
        TravelMode::Drop,
        TravelMode::Swim,
        TravelMode::WaterJump,
        TravelMode::Ladder,
        TravelMode::Mover,
    ];
    if crouches {
        capabilities.insert(1, TravelMode::Crouch);
    }
    if movement_kind == MovementKind::Q3 {
        capabilities.push(TravelMode::Teleport);
        capabilities.push(TravelMode::JumpPad);
    }
    NavigationProfile {
        movement_kind,
        crouches,
        has_crouched_shape: crouches,
        capabilities,
        maximum_step: 18.0,
        minimum_floor_normal: 0.7,
        maximum_drop: 128.0,
        team: None,
        monster: false,
    }
}

/// Prediction-driver input for one navigation action: planar motion scaled
/// to `min(400, dist * 20) / dist`, vertical full-thrust for jump-like
/// modes and full-down for crouch.
pub fn navigation_input_delta(from: Vec3, to: Vec3, mode: TravelMode) -> Vec3 {
    let x = to.x - from.x;
    let y = to.y - from.y;
    let distance = ((x as f64).hypot(y as f64)) as f32;
    let scale = if distance == 0.0 {
        0.0
    } else {
        ((distance * 20.0).min(400.0)) / distance
    };
    let vertical = match mode {
        TravelMode::Jump | TravelMode::WaterJump | TravelMode::Ladder => 400.0,
        TravelMode::Crouch => -400.0,
        _ => 0.0,
    };
    Vec3 {
        x: x * scale,
        y: y * scale,
        z: vertical,
    }
}

/// Host-injected entity binding query (the TS `entity` closure over the
/// simulation scene). Returns whether the mover is `enabled` and whether
/// it is `locked`; `None` means the binding does not resolve to a mover.
pub trait NavigationEntityHost {
    fn mover_state(&self, binding_index: u32) -> Option<NavigationMoverState>;
}

/// `NavigationEntity` mover state for one binding.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavigationMoverState {
    pub enabled: bool,
    pub locked: bool,
}

/// Host-injected hazard query (the TS `hazard` closure).
pub trait NavigationHazardHost {
    /// True when any trigger-hurt touches the bounds.
    fn is_hazardous(&self, minimum: Vec3, maximum: Vec3) -> bool;
}

/// Checkpoint client-remap validation from `restoreCheckpoint`:
/// remapped clients must be non-negative integers and unique both in the
/// saved slot and in the remapped target.
pub fn validate_client_remap(pairs: &[(i64, i64)]) -> Result<(), String> {
    let mut saved_seen: Vec<i64> = Vec::new();
    let mut target_seen: Vec<i64> = Vec::new();
    for (saved, client) in pairs {
        if *client < 0 {
            return Err("invalid or duplicate navigation client mapping".to_string());
        }
        if saved_seen.contains(saved) || target_seen.contains(client) {
            return Err("invalid or duplicate navigation client mapping".to_string());
        }
        saved_seen.push(*saved);
        target_seen.push(*client);
    }
    Ok(())
}

#[cfg(test)]
mod world_navigation_tests {
    use super::*;

    #[test]
    fn q1_profile_has_no_crouch_or_q3_modes() {
        let profile = bot_navigation_profile(MovementKind::Q1Netquake);
        assert!(!profile.crouches);
        assert!(!profile.has_crouched_shape);
        assert!(!profile.capabilities.contains(&TravelMode::Crouch));
        assert!(!profile.capabilities.contains(&TravelMode::Teleport));
        assert_eq!(profile.maximum_step, 18.0);
        assert_eq!(profile.minimum_floor_normal, 0.7);
        assert_eq!(profile.maximum_drop, 128.0);
    }

    #[test]
    fn q3_profile_adds_crouch_and_special_modes() {
        let profile = bot_navigation_profile(MovementKind::Q3);
        assert!(profile.crouches);
        assert!(profile.capabilities.contains(&TravelMode::Crouch));
        assert!(profile.capabilities.contains(&TravelMode::Teleport));
        assert!(profile.capabilities.contains(&TravelMode::JumpPad));
    }

    #[test]
    fn input_delta_scales_planar_and_lifts() {
        let from = Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let to = Vec3 {
            x: 10.0,
            y: 0.0,
            z: 5.0,
        };
        let delta = navigation_input_delta(from, to, TravelMode::Walk);
        assert_eq!(delta.x, 200.0);
        assert_eq!(delta.y, 0.0);
        assert_eq!(delta.z, 0.0);
        let jump = navigation_input_delta(from, to, TravelMode::Jump);
        assert_eq!(jump.z, 400.0);
        let crouch = navigation_input_delta(from, to, TravelMode::Crouch);
        assert_eq!(crouch.z, -400.0);
        // Cap: dist 100 -> min(400, 2000)/100 = 4 per unit -> x = 400.
        let far = navigation_input_delta(
            from,
            Vec3 {
                x: 100.0,
                y: 0.0,
                z: 0.0,
            },
            TravelMode::Walk,
        );
        assert_eq!(far.x, 400.0);
    }

    #[test]
    fn remap_validation_rejects_duplicates() {
        assert!(validate_client_remap(&[(0, 5), (1, 6)]).is_ok());
        assert!(validate_client_remap(&[(0, 5), (0, 6)]).is_err());
        assert!(validate_client_remap(&[(0, 5), (1, 5)]).is_err());
        assert!(validate_client_remap(&[(0, -1)]).is_err());
    }
}

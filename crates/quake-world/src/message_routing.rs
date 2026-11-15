// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld message routing.
//! Port of `src/compat/qc/message-routing.ts`
//! (`receivesQuakeWorldMessage`).

use quake_contracts::math::Vec3;

/// Multicust visibility mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    All,
    Pvs,
    Phs,
}

/// QC message destination.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MessageDestination {
    Broadcast,
    Client { actor: u64 },
    Signon,
    Multicast { origin: Vec3, visibility: Visibility },
}

/// Cluster visibility scene callbacks.
pub struct VisibilityScene<'a> {
    pub point_leaf: &'a mut dyn FnMut(Vec3) -> i32,
    pub leaf_cluster: &'a mut dyn FnMut(i32) -> i32,
    pub cluster_visible: &'a mut dyn FnMut(i32, i32, Visibility) -> bool,
}

/// QW SV_Multicast uses the client origin and includes nearby PHS
/// listeners.
pub fn receives_quakeworld_message(
    actor: u64,
    destination: &MessageDestination,
    origin: &mut dyn FnMut() -> Vec3,
    visibility: &mut VisibilityScene<'_>,
) -> bool {
    match destination {
        MessageDestination::Client { actor: target } => actor == *target,
        MessageDestination::Signon => false,
        MessageDestination::Broadcast => true,
        MessageDestination::Multicast { origin: dest, visibility: mode } => {
            if *mode == Visibility::All {
                return true;
            }
            let point = origin();
            let dx = (point.x - dest.x) as f64;
            let dy = (point.y - dest.y) as f64;
            let dz = (point.z - dest.z) as f64;
            if *mode == Visibility::Phs && dx * dx + dy * dy + dz * dz <= 1024.0 * 1024.0 {
                return true;
            }
            let from = (visibility.leaf_cluster)((visibility.point_leaf)(*dest));
            let to = (visibility.leaf_cluster)((visibility.point_leaf)(point));
            (visibility.cluster_visible)(from, to, *mode)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(visible: bool) -> VisibilityScene<'static> {
        VisibilityScene {
            point_leaf: Box::leak(Box::new(|_| 0)),
            leaf_cluster: Box::leak(Box::new(|leaf| leaf)),
            cluster_visible: Box::leak(Box::new(move |_, _, _| visible)),
        }
    }

    fn vec(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3 { x, y, z }
    }

    #[test]
    fn direct_destinations() {
        let mut scene = scene(false);
        let mut origin = || vec(0.0, 0.0, 0.0);
        assert!(receives_quakeworld_message(
            7,
            &MessageDestination::Client { actor: 7 },
            &mut origin,
            &mut scene,
        ));
        assert!(!receives_quakeworld_message(
            7,
            &MessageDestination::Client { actor: 8 },
            &mut origin,
            &mut scene,
        ));
        assert!(!receives_quakeworld_message(
            7,
            &MessageDestination::Signon,
            &mut origin,
            &mut scene,
        ));
        assert!(receives_quakeworld_message(
            7,
            &MessageDestination::Broadcast,
            &mut origin,
            &mut scene,
        ));
    }

    #[test]
    fn all_visibility_receives_everything() {
        let mut scene = scene(false);
        let mut origin = || vec(0.0, 0.0, 0.0);
        assert!(receives_quakeworld_message(
            7,
            &MessageDestination::Multicast {
                origin: vec(500.0, 0.0, 0.0),
                visibility: Visibility::All,
            },
            &mut origin,
            &mut scene,
        ));
    }

    #[test]
    fn phs_includes_nearby_listeners() {
        let mut scene = scene(false);
        let mut origin = || vec(0.0, 0.0, 0.0);
        // Within 1024 units: received even when clusters are invisible.
        assert!(receives_quakeworld_message(
            7,
            &MessageDestination::Multicast {
                origin: vec(100.0, 0.0, 0.0),
                visibility: Visibility::Phs,
            },
            &mut origin,
            &mut scene,
        ));
    }

    #[test]
    fn far_multicast_falls_back_to_clusters() {
        let mut origin = || vec(0.0, 0.0, 0.0);
        let mut hidden = scene(false);
        let distant = MessageDestination::Multicast {
            origin: vec(5000.0, 0.0, 0.0),
            visibility: Visibility::Phs,
        };
        assert!(!receives_quakeworld_message(7, &distant, &mut origin, &mut hidden));
        let mut visible = scene(true);
        assert!(receives_quakeworld_message(7, &distant, &mut origin, &mut visible));
        let pvs = MessageDestination::Multicast {
            origin: vec(0.0, 0.0, 0.0),
            visibility: Visibility::Pvs,
        };
        let mut visible = scene(true);
        assert!(receives_quakeworld_message(7, &pvs, &mut origin, &mut visible));
    }
}

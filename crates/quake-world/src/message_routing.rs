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
    Client {
        actor: u64,
    },
    Signon,
    Multicast {
        origin: Vec3,
        visibility: Visibility,
    },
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
        MessageDestination::Multicast {
            origin: dest,
            visibility: mode,
        } => {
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

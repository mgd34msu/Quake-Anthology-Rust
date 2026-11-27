// SPDX-License-Identifier: GPL-2.0-or-later
//! Train ride matching: a directed source route (waits and
//! teleport corners included) between the stops serving an edge.
//! Port of `bots/navigation/train.ts`.

use quake_contracts::math::Vec3;

use super::{NavEntityState, NavigationEdge, NavigationProfile, TrainState, TrainStop};

/// The stops an edge boards and alights at.
pub struct NavigationTrainRide {
    pub boarding: TrainStop,
    pub arrival: TrainStop,
}

fn supports(
    state: &NavEntityState,
    train: &TrainState,
    stop: &TrainStop,
    point: Vec3,
    profile: &NavigationProfile,
) -> bool {
    let x = stop.origin.x - train.origin.x;
    let y = stop.origin.y - train.origin.y;
    let z = stop.origin.z - train.origin.z;
    let b = profile.shape_bounds;
    point.x + b.max.x > state.bounds.min.x + x
        && point.x + b.min.x < state.bounds.max.x + x
        && point.y + b.max.y > state.bounds.min.y + y
        && point.y + b.min.y < state.bounds.max.y + y
        && (point.z + b.min.z - (state.bounds.max.z + z)).abs() <= profile.maximum_step as f32
}

/// A ride is a directed source route, including waits and teleport
/// corners, rather than a line to a mover's current destination.
pub fn navigation_train_ride(
    state: &NavEntityState,
    edge: &NavigationEdge,
    profile: &NavigationProfile,
) -> Option<NavigationTrainRide> {
    let train = state.train.as_ref()?;
    if !state.enabled || state.locked || !profile.capabilities.contains(&super::TravelMode::Mover) {
        return None;
    }
    let boarding = train
        .stops
        .iter()
        .find(|stop| !stop.teleport && supports(state, train, stop, edge.start, profile))?
        .clone();
    let arrival = train
        .stops
        .iter()
        .find(|stop| !stop.teleport && supports(state, train, stop, edge.end, profile))?
        .clone();
    if boarding.id == arrival.id {
        return None;
    }
    let mut visited: Vec<u32> = Vec::new();
    let mut current = Some(&boarding);
    while let Some(stop) = current {
        if visited.contains(&stop.id) {
            return None;
        }
        if stop.id == arrival.id {
            let boarding = train
                .stops
                .iter()
                .find(|s| s.id == boarding.id)
                .cloned()
                .expect("boarding stop exists");
            let arrival = train
                .stops
                .iter()
                .find(|s| s.id == arrival.id)
                .cloned()
                .expect("arrival stop exists");
            return Some(NavigationTrainRide { boarding, arrival });
        }
        if stop.wait < 0 || stop.teleport {
            return None;
        }
        visited.push(stop.id);
        current = stop
            .next
            .and_then(|next| train.stops.iter().find(|s| s.id == next));
    }
    None
}

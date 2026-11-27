// SPDX-License-Identifier: GPL-2.0-or-later
//! Trace media classification.
//! Port of `src/world/collision/media.ts`.

use quake_contracts::scene::BspPlane;
use quake_core::numeric::NumericOperations;

use crate::collision2::{convert_contents, CollisionFamily};

#[derive(Clone, Debug, PartialEq)]
pub struct MediumBrush {
    pub contents: i32,
    pub planes: Vec<BspPlane>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TraceMedia {
    pub in_open: bool,
    pub in_water: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaEndpoint {
    Start,
    End,
}

#[derive(Clone, Copy, PartialEq)]
struct Interval {
    start: f32,
    end: f32,
}

/// Classify the reached segment without changing brush visitation or impact selection.
pub fn trace_brush_media(
    brushes: &[MediumBrush],
    family: CollisionFamily,
    distance: &impl Fn(&BspPlane, MediaEndpoint) -> f32,
    numeric: &NumericOperations,
    fraction: f32,
) -> TraceMedia {
    let mut solids: Vec<Interval> = Vec::new();
    let mut liquids: Vec<Interval> = Vec::new();
    for brush in brushes {
        let contents = convert_contents(brush.contents, family, CollisionFamily::Q1);
        if contents == -1 {
            continue;
        }
        let mut start = 0.0f32;
        let mut end = fraction;
        let mut outside = false;
        for plane in &brush.planes {
            let first = distance(plane, MediaEndpoint::Start);
            let last = distance(plane, MediaEndpoint::End);
            if first > 0.0 && last > 0.0 {
                outside = true;
                break;
            }
            if first <= 0.0 && last <= 0.0 {
                continue;
            }
            let crossing = numeric.divide(first, numeric.subtract(first, last));
            if first > last {
                start = start.max(crossing);
            } else {
                end = end.min(crossing);
            }
            if start > end {
                outside = true;
                break;
            }
        }
        if !outside && !brush.planes.is_empty() {
            if contents == -2 {
                solids.push(Interval { start, end });
            } else {
                liquids.push(Interval { start, end });
            }
        }
    }
    solids.sort_by(|a, b| {
        a.start
            .partial_cmp(&b.start)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut occupied = solids.clone();
    occupied.extend(liquids.iter().copied());
    occupied.sort_by(|a, b| {
        a.start
            .partial_cmp(&b.start)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    TraceMedia {
        in_open: uncovered(
            Interval {
                start: 0.0,
                end: fraction,
            },
            &occupied,
        ),
        in_water: liquids.iter().any(|interval| uncovered(*interval, &solids)),
    }
}

fn uncovered(interval: Interval, occupied: &[Interval]) -> bool {
    if interval.start == interval.end {
        return !occupied
            .iter()
            .any(|part| part.start <= interval.start && part.end >= interval.end);
    }
    let mut position = interval.start;
    for part in occupied {
        if part.end < position {
            continue;
        }
        if part.start > position {
            return true;
        }
        position = position.max(part.end);
        if position >= interval.end {
            return false;
        }
    }
    position < interval.end
}

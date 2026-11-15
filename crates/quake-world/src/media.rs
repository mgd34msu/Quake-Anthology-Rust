// SPDX-License-Identifier: GPL-2.0-or-later
//! Trace media classification.
//! Port of `src/world/collision/media.ts`.

use quake_contracts::scene::BspPlane;
use quake_core::numeric::NumericOperations;

use crate::collision2::{convert_contents, CollisionFamily};

#[path = "media_goldens.rs"]
mod media_goldens;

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

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::{plane, vec3};
    use quake_contracts::numeric::NumericProfile;

    fn bsp_plane(distance: f32, axis: usize, sign: f32) -> BspPlane {
        let mut normal = vec3(0.0, 0.0, 0.0);
        match axis {
            0 => normal.x = sign,
            1 => normal.y = sign,
            _ => normal.z = sign,
        }
        BspPlane {
            plane: plane(normal, distance),
            plane_type: axis as i32,
            signbits: 0,
        }
    }

    fn numeric() -> NumericOperations {
        NumericOperations::new(NumericProfile::q3_binary32())
    }

    fn render(
        brushes: &[MediumBrush],
        family: CollisionFamily,
        start: f32,
        end: f32,
        fraction: f32,
    ) -> String {
        let distance = |probe: &BspPlane, endpoint: MediaEndpoint| {
            (match endpoint {
                MediaEndpoint::Start => start,
                MediaEndpoint::End => end,
            }) - probe.plane.distance
        };
        let media = trace_brush_media(brushes, family, &distance, &numeric(), fraction);
        format!("{}:{}", media.in_open, media.in_water)
    }

    fn run_case(case: &media_goldens::MediaCase) -> Vec<(String, String)> {
        let rendered = match case.name {
            "no-brushes" => render(&[], CollisionFamily::Q1, 0.0, 10.0, 1.0),
            "solid-only" => render(
                &[MediumBrush {
                    contents: -2,
                    planes: vec![bsp_plane(5.0, 0, 1.0)],
                }],
                CollisionFamily::Q1,
                0.0,
                10.0,
                1.0,
            ),
            "liquid-only" => render(
                &[MediumBrush {
                    contents: -3,
                    planes: vec![bsp_plane(5.0, 0, 1.0)],
                }],
                CollisionFamily::Q1,
                0.0,
                10.0,
                1.0,
            ),
            "empty-contents" => render(
                &[MediumBrush {
                    contents: -1,
                    planes: vec![bsp_plane(5.0, 0, 1.0)],
                }],
                CollisionFamily::Q1,
                0.0,
                10.0,
                1.0,
            ),
            "all-negative" => render(
                &[MediumBrush {
                    contents: -3,
                    planes: vec![bsp_plane(5.0, 0, 1.0)],
                }],
                CollisionFamily::Q1,
                -10.0,
                -5.0,
                0.6,
            ),
            "all-positive" => render(
                &[MediumBrush {
                    contents: -3,
                    planes: vec![bsp_plane(5.0, 0, 1.0)],
                }],
                CollisionFamily::Q1,
                6.0,
                8.0,
                0.6,
            ),
            "solid-and-liquid" => render(
                &[
                    MediumBrush {
                        contents: -2,
                        planes: vec![bsp_plane(2.0, 0, 1.0)],
                    },
                    MediumBrush {
                        contents: -3,
                        planes: vec![bsp_plane(8.0, 0, 1.0)],
                    },
                ],
                CollisionFamily::Q1,
                0.0,
                10.0,
                1.0,
            ),
            "two-planes-box" => render(
                &[MediumBrush {
                    contents: -3,
                    planes: vec![bsp_plane(2.0, 0, 1.0), bsp_plane(8.0, 0, -1.0)],
                }],
                CollisionFamily::Q1,
                0.0,
                10.0,
                1.0,
            ),
            "fraction-half" => render(
                &[MediumBrush {
                    contents: -3,
                    planes: vec![bsp_plane(5.0, 0, 1.0)],
                }],
                CollisionFamily::Q1,
                0.0,
                10.0,
                0.5,
            ),
            "no-planes" => render(
                &[MediumBrush {
                    contents: -3,
                    planes: vec![],
                }],
                CollisionFamily::Q1,
                0.0,
                10.0,
                1.0,
            ),
            "q3-family" => render(
                &[MediumBrush {
                    contents: -2,
                    planes: vec![bsp_plane(5.0, 0, 1.0)],
                }],
                CollisionFamily::Q3,
                0.0,
                10.0,
                1.0,
            ),
            _ => return Vec::new(),
        };
        vec![("media".to_string(), rendered)]
    }

    #[test]
    fn media_goldens() {
        for &case in media_goldens::MEDIA_CASES {
            let mut expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            expected.sort();
            assert_eq!(run_case(case), expected, "media case {}", case.name);
        }
    }
}

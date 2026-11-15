// SPDX-License-Identifier: GPL-2.0-or-later
//! Convex separating-axis sweeps (`world/geometry/q1-solid/sweep.ts`).
//! All vector math is f64 donor precision, matching the TS pipeline.

use crate::cells::{
    add, box_separating_planes, cross, dot, length, lerp, scale, sub, ConvexCell, FPlane, FVec3,
};

#[path = "sweep_goldens.rs"]
#[allow(dead_code)]
mod sweep_goldens;

#[derive(Clone, Debug, PartialEq)]
pub enum CellShape {
    Box {
        axes: [FVec3; 3],
        extents: FVec3,
    },
    Capsule {
        axis: FVec3,
        radius: f64,
        half_segment: f64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SweepInterval {
    pub enter: f64,
    pub exit: f64,
    pub plane: FPlane,
    pub contact: f64,
}

pub fn shape_support(shape: &CellShape, normal: FVec3) -> f64 {
    match shape {
        CellShape::Capsule {
            axis,
            radius,
            half_segment,
        } => radius + normal.dot(*axis).abs() * half_segment,
        CellShape::Box { axes, extents } => {
            normal.dot(axes[0]).abs() * extents.x
                + normal.dot(axes[1]).abs() * extents.y
                + normal.dot(axes[2]).abs() * extents.z
        }
    }
}

pub fn sweep_box_cell(
    cell: &ConvexCell,
    start: FVec3,
    end: FVec3,
    shape: &CellShape,
    epsilon: f64,
) -> Option<SweepInterval> {
    let CellShape::Box { axes, .. } = shape else {
        return None;
    };
    let mut enter = f64::NEG_INFINITY;
    let mut exit = f64::INFINITY;
    let mut contact = f64::NEG_INFINITY;
    let mut plane = FPlane {
        normal: FVec3::default(),
        distance: 0.0,
    };
    for candidate in box_separating_planes(cell, axes) {
        let distance = candidate.distance + shape_support(shape, candidate.normal);
        let a = dot(start, candidate.normal) - distance;
        let b = dot(end, candidate.normal) - distance;
        if a > 0.0 && b > 0.0 {
            return None;
        }
        if a <= 0.0 && b <= 0.0 {
            continue;
        }
        let fraction = a / (a - b);
        if a > b {
            if fraction > enter {
                enter = fraction;
                plane = candidate;
            }
            contact = contact.max((a - epsilon) / (a - b));
        } else {
            exit = exit.min(fraction);
        }
        if enter > exit {
            return None;
        }
    }
    if enter <= 1.0 && exit >= 0.0 {
        Some(SweepInterval {
            enter,
            exit,
            plane,
            contact,
        })
    } else {
        None
    }
}

#[derive(Clone, Copy)]
struct Closest {
    a: FVec3,
    b: FVec3,
    squared: f64,
}

fn pair(a: FVec3, b: FVec3) -> Closest {
    let d = sub(a, b);
    Closest {
        a,
        b,
        squared: dot(d, d),
    }
}

fn nearest(first: Closest, second: Closest) -> Closest {
    if first.squared <= second.squared {
        first
    } else {
        second
    }
}

fn point_triangle(p: FVec3, a: FVec3, b: FVec3, c: FVec3) -> Closest {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return pair(p, a);
    }
    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return pair(p, b);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return pair(p, add(a, scale(ab, d1 / (d1 - d3))));
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return pair(p, c);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return pair(p, add(a, scale(ac, d2 / (d2 - d6))));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        return pair(p, lerp(b, c, (d4 - d3) / (d4 - d3 + d5 - d6)));
    }
    let sum = va + vb + vc;
    if sum.abs() < 1e-25 {
        return nearest(nearest(pair(p, a), pair(p, b)), pair(p, c));
    }
    pair(p, add(a, add(scale(ab, vb / sum), scale(ac, vc / sum))))
}

fn clamp(f: f64) -> f64 {
    0.0f64.max(1.0f64.min(f))
}

fn segments(p: FVec3, q: FVec3, a: FVec3, b: FVec3) -> Closest {
    let u = sub(q, p);
    let v = sub(b, a);
    let w = sub(p, a);
    let uu = dot(u, u);
    let uv = dot(u, v);
    let vv = dot(v, v);
    let uw = dot(u, w);
    let vw = dot(v, w);
    let mut s = if uu == 0.0 {
        0.0
    } else {
        clamp((uv * vw - vv * uw) / (uu * vv - uv * uv).or_nan_zero())
    };
    let mut t = if vv == 0.0 { 0.0 } else { (uv * s + vw) / vv };
    if t < 0.0 {
        t = 0.0;
        s = if uu == 0.0 { 0.0 } else { clamp(-uw / uu) };
    } else if t > 1.0 {
        t = 1.0;
        s = if uu == 0.0 {
            0.0
        } else {
            clamp((uv - uw) / uu)
        };
    }
    pair(lerp(p, q, s), lerp(a, b, t))
}

trait OrNanZero {
    fn or_nan_zero(self) -> f64;
}

impl OrNanZero for f64 {
    fn or_nan_zero(self) -> f64 {
        if self == 0.0 {
            1.0
        } else {
            self
        }
    }
}

fn segment_cell(cell: &ConvexCell, p: FVec3, q: FVec3) -> Closest {
    let mut enter: f64 = 0.0;
    let mut exit: f64 = 1.0;
    for face in &cell.faces {
        let a = dot(p, face.plane.normal) - face.plane.distance;
        let b = dot(q, face.plane.normal) - face.plane.distance;
        if a > 0.0 && b > 0.0 {
            enter = f64::INFINITY;
            break;
        }
        if a > b && a > 0.0 {
            enter = enter.max(a / (a - b));
        }
        if a < b && b > 0.0 {
            exit = exit.min(a / (a - b));
        }
    }
    if enter <= exit {
        let point = lerp(p, q, enter);
        return pair(point, point);
    }
    let mut result = Closest {
        a: p,
        b: p,
        squared: f64::INFINITY,
    };
    for face in &cell.faces {
        let Some(a) = face.vertices.first().copied() else {
            continue;
        };
        for i in 1..face.vertices.len().saturating_sub(1) {
            let b = face.vertices[i];
            let c = face.vertices[i + 1];
            if length(cross(sub(b, a), sub(c, a))) < 1e-12 {
                continue;
            }
            result = nearest(result, point_triangle(p, a, b, c));
            result = nearest(result, point_triangle(q, a, b, c));
            result = nearest(result, segments(p, q, a, b));
            result = nearest(result, segments(p, q, b, c));
            result = nearest(result, segments(p, q, c, a));
        }
    }
    result
}

fn capsule_entrance(
    cell: &ConvexCell,
    start: FVec3,
    end: FVec3,
    shape: &CellShape,
    margin: f64,
) -> Option<(f64, FPlane)> {
    let CellShape::Capsule {
        axis,
        radius,
        half_segment,
    } = shape
    else {
        return None;
    };
    let offset = scale(*axis, *half_segment);
    let movement = sub(end, start);
    let mut fraction = 0.0;
    for _ in 0..96 {
        let center = lerp(start, end, fraction);
        let closest = segment_cell(cell, sub(center, offset), add(center, offset));
        let distance = closest.squared.sqrt();
        let separation = distance - radius - margin;
        let normal = if distance > 1e-12 {
            scale(sub(closest.a, closest.b), 1.0 / distance)
        } else {
            FVec3::default()
        };
        if separation <= 1e-7 {
            return Some((
                fraction,
                FPlane {
                    normal,
                    distance: dot(normal, closest.b),
                },
            ));
        }
        let closing = -dot(movement, normal);
        if closing <= 0.0 {
            return None;
        }
        let step = separation / closing;
        if fraction + step > 1.0 {
            return None;
        }
        fraction += step;
    }
    panic!("Quake solid-cell capsule sweep did not converge");
}

pub fn sweep_capsule_cell(
    cell: &ConvexCell,
    start: FVec3,
    end: FVec3,
    shape: &CellShape,
    epsilon: f64,
) -> Option<SweepInterval> {
    let entrance = capsule_entrance(cell, start, end, shape, 0.0)?;
    let reverse = capsule_entrance(cell, end, start, shape, 0.0);
    let contact = capsule_entrance(cell, start, end, shape, epsilon);
    Some(SweepInterval {
        enter: entrance.0,
        exit: reverse.map_or(entrance.0, |reverse| 1.0 - reverse.0),
        plane: entrance.1,
        contact: contact.map_or(entrance.0, |contact| contact.0),
    })
}

impl FVec3 {
    fn dot(self, other: FVec3) -> f64 {
        dot(self, other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cells::{box_cell, AXES};
    use quake_contracts::math::{Bounds, Vec3};

    fn num(value: f64) -> String {
        if value == 0.0 {
            return "0".to_string();
        }
        if value == f64::INFINITY {
            return "Infinity".to_string();
        }
        if value == f64::NEG_INFINITY {
            return "-Infinity".to_string();
        }
        format!("{value}")
    }

    fn interval_string(v: Option<&SweepInterval>) -> String {
        match v {
            None => "null".to_string(),
            Some(v) => format!("{},{},{}", num(v.enter), num(v.exit), num(v.contact)),
        }
    }

    fn envelope() -> Bounds {
        Bounds {
            min: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            max: Vec3 {
                x: 16.0,
                y: 16.0,
                z: 16.0,
            },
        }
    }

    fn cell() -> ConvexCell {
        box_cell(&envelope())
    }

    fn axes() -> [FVec3; 3] {
        AXES
    }

    fn run_case(case: &sweep_goldens::SweepCase) -> Vec<(String, String)> {
        let mut out = Vec::new();
        match case.name {
            "support" => {
                let box_shape = CellShape::Box {
                    axes: axes(),
                    extents: FVec3 {
                        x: 1.0,
                        y: 2.0,
                        z: 3.0,
                    },
                };
                out.push((
                    "support-box".to_string(),
                    num(shape_support(
                        &box_shape,
                        FVec3 {
                            x: 1.0,
                            y: 0.0,
                            z: 0.0,
                        },
                    )),
                ));
                let capsule = CellShape::Capsule {
                    axis: FVec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 1.0,
                    },
                    radius: 2.0,
                    half_segment: 4.0,
                };
                out.push((
                    "support-capsule".to_string(),
                    num(shape_support(
                        &capsule,
                        FVec3 {
                            x: 1.0,
                            y: 0.0,
                            z: 0.0,
                        },
                    )),
                ));
                out.push((
                    "support-capsule-z".to_string(),
                    num(shape_support(
                        &capsule,
                        FVec3 {
                            x: 0.0,
                            y: 0.0,
                            z: 1.0,
                        },
                    )),
                ));
            }
            "sweep" => {
                let cell = cell();
                let point_box = CellShape::Box {
                    axes: axes(),
                    extents: FVec3::default(),
                };
                let hit = sweep_box_cell(
                    &cell,
                    FVec3 {
                        x: -8.0,
                        y: 8.0,
                        z: 8.0,
                    },
                    FVec3 {
                        x: 8.0,
                        y: 8.0,
                        z: 8.0,
                    },
                    &point_box,
                    1e-6,
                );
                out.push(("sweep-box-enter".to_string(), interval_string(hit.as_ref())));
                let wide_box = CellShape::Box {
                    axes: axes(),
                    extents: FVec3 {
                        x: 2.0,
                        y: 2.0,
                        z: 2.0,
                    },
                };
                let hit = sweep_box_cell(
                    &cell,
                    FVec3 {
                        x: -8.0,
                        y: 8.0,
                        z: 8.0,
                    },
                    FVec3 {
                        x: 8.0,
                        y: 8.0,
                        z: 8.0,
                    },
                    &wide_box,
                    1e-6,
                );
                out.push(("sweep-box-wide".to_string(), interval_string(hit.as_ref())));
                let hit = sweep_box_cell(
                    &cell,
                    FVec3 {
                        x: -8.0,
                        y: 20.0,
                        z: 8.0,
                    },
                    FVec3 {
                        x: -2.0,
                        y: 20.0,
                        z: 8.0,
                    },
                    &point_box,
                    1e-6,
                );
                out.push(("sweep-box-miss".to_string(), interval_string(hit.as_ref())));
                let hit = sweep_box_cell(
                    &cell,
                    FVec3 {
                        x: 4.0,
                        y: 8.0,
                        z: 8.0,
                    },
                    FVec3 {
                        x: 24.0,
                        y: 8.0,
                        z: 8.0,
                    },
                    &point_box,
                    1e-6,
                );
                out.push(("sweep-box-exit".to_string(), interval_string(hit.as_ref())));
                let capsule = CellShape::Capsule {
                    axis: FVec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 1.0,
                    },
                    radius: 1.0,
                    half_segment: 2.0,
                };
                let hit = sweep_capsule_cell(
                    &cell,
                    FVec3 {
                        x: -6.0,
                        y: 8.0,
                        z: 8.0,
                    },
                    FVec3 {
                        x: 10.0,
                        y: 8.0,
                        z: 8.0,
                    },
                    &capsule,
                    1e-6,
                );
                out.push(("sweep-capsule".to_string(), interval_string(hit.as_ref())));
                let hit = sweep_capsule_cell(
                    &cell,
                    FVec3 {
                        x: -6.0,
                        y: 30.0,
                        z: 8.0,
                    },
                    FVec3 {
                        x: 10.0,
                        y: 30.0,
                        z: 8.0,
                    },
                    &capsule,
                    1e-6,
                );
                out.push((
                    "sweep-capsule-miss".to_string(),
                    interval_string(hit.as_ref()),
                ));
            }
            _ => panic!("unknown case {}", case.name),
        }
        out
    }

    #[test]
    fn sweep_match_oracle() {
        for &case in sweep_goldens::SWEEP_CASES {
            let got = run_case(case);
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(got, expected, "sweep case {}", case.name);
        }
    }
}

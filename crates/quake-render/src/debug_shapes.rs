// SPDX-License-Identifier: GPL-2.0-or-later
//! Debug shapes to line segments.
//! Port of `src/debug/shapes.ts` (q2repro refresh/debug.c).

use crate::vmath::{Vec3f64, Vec4f64};

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

fn add3_f64(a: Vec3f64, b: Vec3f64) -> Vec3f64 {
    Vec3f64 {
        x: fround(a.x + b.x),
        y: fround(a.y + b.y),
        z: fround(a.z + b.z),
    }
}

fn sub3_f64(a: Vec3f64, b: Vec3f64) -> Vec3f64 {
    Vec3f64 {
        x: fround(a.x - b.x),
        y: fround(a.y - b.y),
        z: fround(a.z - b.z),
    }
}

fn scale3_f64(value: Vec3f64, scale: f64) -> Vec3f64 {
    Vec3f64 {
        x: fround(value.x * scale),
        y: fround(value.y * scale),
        z: fround(value.z * scale),
    }
}

fn dot3_f64(a: Vec3f64, b: Vec3f64) -> f64 {
    fround(a.x * b.x) + fround(a.y * b.y) + fround(a.z * b.z)
}

fn length3_f64(value: Vec3f64) -> f64 {
    (value.x * value.x + value.y * value.y + value.z * value.z).sqrt()
}

fn normalize3_f64(value: Vec3f64) -> Vec3f64 {
    let length = length3_f64(value);
    if length == 0.0 {
        return Vec3f64::default();
    }
    scale3_f64(value, fround(1.0 / length))
}

/// `DebugLine` in `debug/shapes.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DebugLine {
    pub start: Vec3f64,
    pub end: Vec3f64,
    pub color: Vec4f64,
    pub depth_test: bool,
}

/// `DebugShape` in `debug/shapes.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DebugShape {
    Line {
        start: Vec3f64,
        end: Vec3f64,
    },
    Point {
        origin: Vec3f64,
        size: f64,
    },
    Circle {
        origin: Vec3f64,
        radius: f64,
    },
    Sphere {
        origin: Vec3f64,
        radius: f64,
    },
    Bounds {
        min: Vec3f64,
        max: Vec3f64,
    },
    Cylinder {
        origin: Vec3f64,
        half_height: f64,
        radius: f64,
    },
    Arrow {
        start: Vec3f64,
        end: Vec3f64,
        size: f64,
        cap_color: Vec4f64,
    },
    Ray {
        origin: Vec3f64,
        direction: Vec3f64,
        length: f64,
        size: f64,
    },
}

/// `debugShapeLines` in `debug/shapes.ts` (q2repro refresh/debug.c).
pub fn debug_shape_lines(shape: &DebugShape, color: Vec4f64, depth_test: bool) -> Vec<DebugLine> {
    let mut lines: Vec<DebugLine> = Vec::new();
    let mut push = |start: Vec3f64, end: Vec3f64, tint: Vec4f64| {
        lines.push(DebugLine {
            start,
            end,
            color: tint,
            depth_test,
        });
    };
    let mut arrow = |start: Vec3f64, end: Vec3f64, size: f64, cap_color: Vec4f64| {
        let delta = sub3_f64(end, start);
        let length = length3_f64(delta);
        let dir = normalize3_f64(delta);
        let apex = if length > size {
            add3_f64(start, scale3_f64(dir, length - size))
        } else {
            end
        };
        if length > size {
            push(start, apex, color);
        }
        let extent = if length > size { size } else { length };
        let tip = add3_f64(apex, scale3_f64(dir, extent));
        let rotated = Vec3f64 {
            x: dir.z,
            y: -dir.x,
            z: dir.y,
        };
        let right = normalize3_f64(sub3_f64(rotated, scale3_f64(dir, dot3_f64(rotated, dir))));
        push(apex, tip, cap_color);
        push(add3_f64(apex, scale3_f64(right, extent)), tip, cap_color);
        push(add3_f64(apex, scale3_f64(right, -extent)), tip, cap_color);
    };
    match *shape {
        DebugShape::Line { start, end } => push(start, end, color),
        DebugShape::Point { origin, size } => {
            let h = size * 0.5;
            for axis in [
                Vec3f64 {
                    x: h,
                    y: 0.0,
                    z: 0.0,
                },
                Vec3f64 {
                    x: 0.0,
                    y: h,
                    z: 0.0,
                },
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: h,
                },
            ] {
                push(sub3_f64(origin, axis), add3_f64(origin, axis), color);
            }
        }
        DebugShape::Bounds { min, max } => {
            let corner = |i: usize, z: f64| -> Vec3f64 {
                Vec3f64 {
                    x: if i > 1 { min.x } else { max.x },
                    y: if (i + 1) % 4 > 1 { min.y } else { max.y },
                    z,
                }
            };
            for i in 0..4usize {
                push(corner(i, min.z), corner(i, max.z), color);
                for z in [min.z, max.z] {
                    push(corner(i, z), corner((i + 1) % 4, z), color);
                }
            }
        }
        DebugShape::Circle { origin, radius } | DebugShape::Cylinder { origin, radius, .. } => {
            let count = ((5.0 + radius / 8.0).min(16.0)).trunc() as usize;
            let point = |i: usize, z: f64| -> Vec3f64 {
                let angle = (i as f64 * std::f64::consts::PI * 2.0) / count as f64;
                Vec3f64 {
                    x: origin.x + angle.cos() * radius,
                    y: origin.y + angle.sin() * radius,
                    z,
                }
            };
            for i in 0..count {
                match *shape {
                    DebugShape::Circle { .. } => {
                        push(point(i, origin.z), point((i + 1) % count, origin.z), color);
                    }
                    DebugShape::Cylinder { half_height, .. } => {
                        let bottom = origin.z - half_height;
                        let top = origin.z + half_height;
                        push(point(i, bottom), point((i + 1) % count, bottom), color);
                        push(point(i, top), point((i + 1) % count, top), color);
                        push(point(i, bottom), point(i, top), color);
                    }
                    _ => unreachable!(),
                }
            }
        }
        DebugShape::Sphere { origin, radius } => {
            let stacks = ((4.0 + radius / 32.0).min(10.0)).trunc() as usize;
            let slices = ((6.0 + radius / 32.0).min(16.0)).trunc() as usize;
            let ring = |stack: usize, slice: usize| -> Vec3f64 {
                let phi = (std::f64::consts::PI * (stack as f64 + 1.0)) / stacks as f64;
                let theta = (std::f64::consts::PI * 2.0 * slice as f64) / slices as f64;
                add3_f64(
                    origin,
                    scale3_f64(
                        Vec3f64 {
                            x: phi.sin() * theta.cos(),
                            y: phi.sin() * theta.sin(),
                            z: phi.cos(),
                        },
                        radius,
                    ),
                )
            };
            let north = add3_f64(
                origin,
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: radius,
                },
            );
            let south = sub3_f64(
                origin,
                Vec3f64 {
                    x: 0.0,
                    y: 0.0,
                    z: radius,
                },
            );
            for i in 0..slices {
                let next = (i + 1) % slices;
                push(north, ring(0, next), color);
                push(ring(0, next), ring(0, i), color);
                push(ring(0, i), north, color);
                push(south, ring(stacks - 2, i), color);
                push(ring(stacks - 2, i), ring(stacks - 2, next), color);
                push(ring(stacks - 2, next), south, color);
            }
            for j in 0..stacks.saturating_sub(2) {
                for i in 0..slices {
                    let next = (i + 1) % slices;
                    push(ring(j, i), ring(j, next), color);
                    push(ring(j, next), ring(j + 1, next), color);
                    push(ring(j + 1, next), ring(j + 1, i), color);
                    push(ring(j + 1, i), ring(j, i), color);
                }
            }
        }
        DebugShape::Arrow {
            start,
            end,
            size,
            cap_color,
        } => arrow(start, end, size, cap_color),
        DebugShape::Ray {
            origin,
            direction,
            length,
            size,
        } => arrow(
            origin,
            add3_f64(origin, scale3_f64(direction, length)),
            size,
            color,
        ),
    }
    lines
}

/// `rereleaseDebugLifetime` in `content/q2/rerelease/debug-shapes.ts`:
/// float seconds to unsigned milliseconds, including negative wrapping.
pub fn rerelease_debug_lifetime(seconds: f64) -> u32 {
    let scaled = ((seconds as f32) as f64 * 1000.0) as f32 as f64;
    (scaled.trunc() as i64) as u32
}

/// Checked `rereleaseDebugLifetime`: TS throws
/// `RangeError("Invalid debug lifetime")` on non-finite input.
pub fn rerelease_debug_lifetime_checked(seconds: f64) -> Result<u32, String> {
    if !seconds.is_finite() {
        return Err("Invalid debug lifetime".to_string());
    }
    Ok(rerelease_debug_lifetime(seconds))
}

/// `Q2RereleaseEvent` debug-shapes payload in
/// `content/q2/rerelease/debug-shapes.ts` (narrow variant; the full
/// 25-variant union stays host-side).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2DebugShapesEvent {
    pub lines: Vec<DebugLine>,
    pub lifetime_milliseconds: u32,
}

/// `q2DebugShape` in `content/q2/rerelease/debug-shapes.ts`.
pub fn q2_debug_shape(
    shape: &DebugShape,
    color: Vec4f64,
    lifetime_seconds: f64,
    depth_test: bool,
) -> Q2DebugShapesEvent {
    Q2DebugShapesEvent {
        lines: debug_shape_lines(shape, color, depth_test),
        lifetime_milliseconds: rerelease_debug_lifetime(lifetime_seconds),
    }
}

/// Checked `q2DebugShape`: fails on non-finite lifetimes per TS
/// `rereleaseDebugLifetime` (no silent wrapping of `NaN`).
pub fn q2_debug_shape_checked(
    shape: &DebugShape,
    color: Vec4f64,
    lifetime_seconds: f64,
    depth_test: bool,
) -> Result<Q2DebugShapesEvent, String> {
    Ok(Q2DebugShapesEvent {
        lines: debug_shape_lines(shape, color, depth_test),
        lifetime_milliseconds: rerelease_debug_lifetime_checked(lifetime_seconds)?,
    })
}

/// Debug-shape draw emission (`{ kind: "draw", batches }` frame view
/// operation in `src/app/bootstrap/presentation.ts`): debug lines
/// projected into line batches after scene fog. `camera` is the
/// submission-contract scene camera consumed by
/// [`crate::debug_shapes_scene::prepare_debug_shapes`].
pub fn debug_shape_draw_operation(
    lines: &[DebugLine],
    camera: &crate::submissions::SceneCamera,
    white_image: crate::submissions::RendererImage,
    line_width: f64,
) -> Result<crate::submissions::RenderOperation, String> {
    let batches = crate::debug_shapes_scene::prepare_debug_shapes(lines, camera, white_image, line_width)?;
    Ok(crate::submissions::RenderOperation::Draw { batches })
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod emission_tests {
    use super::*;
    use crate::submissions::SceneCamera;

    fn camera() -> SceneCamera {
        SceneCamera {
            origin: quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            axis: quake_contracts::math::Axis {
                forward: quake_contracts::math::Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: -1.0,
                },
                left: quake_contracts::math::Vec3 {
                    x: 0.0,
                    y: 1.0,
                    z: 0.0,
                },
                up: quake_contracts::math::Vec3 {
                    x: 1.0,
                    y: 0.0,
                    z: 0.0,
                },
            },
            projection: [
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, -2.0, -1.0, 0.0, 0.0, 0.0, 0.0,
            ],
            viewport: crate::submissions::Rect {
                x: 0.0,
                y: 0.0,
                width: 640.0,
                height: 480.0,
            },
            clip: None,
        }
    }

    #[test]
    fn checked_lifetime_rejects_non_finite_per_ts() {
        assert_eq!(rerelease_debug_lifetime_checked(1.5).expect("finite"), 1500);
        assert_eq!(
            rerelease_debug_lifetime_checked(-0.001).expect("negative wraps"),
            4_294_967_295
        );
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let error = rerelease_debug_lifetime_checked(value).expect_err("non-finite");
            assert_eq!(error, "Invalid debug lifetime");
        }
    }

    #[test]
    fn checked_event_fails_without_silent_nan_wrap() {
        let shape = DebugShape::Line {
            start: Vec3f64 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            end: Vec3f64 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
        };
        let color = Vec4f64 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        };
        assert!(q2_debug_shape_checked(&shape, color, f64::NAN, true).is_err());
        let event = q2_debug_shape_checked(&shape, color, 1.5, true).expect("valid");
        assert_eq!(event.lifetime_milliseconds, 1500);
        assert_eq!(event.lines.len(), 1);
    }

    #[test]
    fn draw_operation_emits_line_batches() {
        let camera = camera();
        let lines = vec![DebugLine {
            start: Vec3f64 {
                x: 0.0,
                y: 0.0,
                z: -10.0,
            },
            end: Vec3f64 {
                x: 0.0,
                y: 10.0,
                z: -10.0,
            },
            color: Vec4f64 {
                x: 0.5,
                y: 0.25,
                z: 0.75,
                w: 1.0,
            },
            depth_test: true,
        }];
        let operation = debug_shape_draw_operation(
            &lines,
            &camera,
            crate::submissions::RendererImage { ordinal: 9 },
            2.0,
        )
        .expect("emission");
        match operation {
            crate::submissions::RenderOperation::Draw { batches } => {
                assert_eq!(batches.len(), 1);
                assert!(matches!(
                    &*batches[0].primitive,
                    crate::submissions::BatchPrimitive::Lines { .. }
                ));
            }
            _ => panic!("draw operation"),
        }
        assert!(
            debug_shape_draw_operation(
                &lines,
                &camera,
                crate::submissions::RendererImage { ordinal: 9 },
                0.0,
            )
            .is_err()
        );
    }
}

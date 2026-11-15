// SPDX-License-Identifier: GPL-2.0-or-later
//! 2D draw coordinate transforms.
//! Pure core of `src/text/draw2d.ts` (`Draw2D` scales/biases/adjust
//! and handle-pic UV flips). Picture/material plumbing stays
//! host-side.

/// Coordinate spaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoordinateSpace {
    Pixels,
    Stretch640,
    BaseUi640,
    TeamUi640,
}

/// A rect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RectF {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A UV rect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UvRect {
    pub s: f64,
    pub t: f64,
    pub s2: f64,
    pub t2: f64,
}

fn f(value: f64) -> f32 {
    value as f32
}

fn ff(value: f32) -> f32 {
    value
}

/// X scale for the space.
pub fn scale_x(space: CoordinateSpace, width: f64, height: f64) -> f32 {
    match space {
        CoordinateSpace::Pixels => f(1.0),
        CoordinateSpace::Stretch640 => ff(f(width) / 640.0),
        CoordinateSpace::BaseUi640 => ff(f(height) * ff(1.0 / 480.0)),
        CoordinateSpace::TeamUi640 => ff(f(width) * ff(1.0 / 640.0)),
    }
}

/// Y scale for the space.
pub fn scale_y(space: CoordinateSpace, width: f64, height: f64) -> f32 {
    match space {
        CoordinateSpace::Pixels => f(1.0),
        CoordinateSpace::Stretch640 => ff(f(height) / 480.0),
        CoordinateSpace::BaseUi640 => scale_x(space, width, height),
        CoordinateSpace::TeamUi640 => ff(f(height) * ff(1.0 / 480.0)),
    }
}

/// Horizontal center bias for wide base-UI frames.
pub fn bias_x(space: CoordinateSpace, width: f64, height: f64) -> f32 {
    if space == CoordinateSpace::BaseUi640
        && (width as i32).wrapping_mul(480) > (height as i32).wrapping_mul(640)
    {
        ff(0.5 * ff(f(width) - ff(f(height) * ff(640.0 / 480.0))))
    } else {
        0.0
    }
}

/// `adjust`: scale a rect into target pixels (team-UI skips bias x).
pub fn adjust(space: CoordinateSpace, target: RectF, rect: RectF) -> RectF {
    let scale_x = scale_x(space, target.width, target.height);
    let scale_y = scale_y(space, target.width, target.height);
    let bias = bias_x(space, target.width, target.height);
    let x = ff(f(rect.x) * scale_x);
    RectF {
        x: if space == CoordinateSpace::TeamUi640 {
            x as f64
        } else {
            (x + bias) as f64
        },
        y: (ff(f(rect.y) * scale_y)) as f64,
        width: (ff(f(rect.width) * scale_x)) as f64,
        height: (ff(f(rect.height) * scale_y)) as f64,
    }
}

/// `drawHandlePic` UV flips for negative sizes.
pub fn handle_uv(width: f64, height: f64) -> UvRect {
    UvRect {
        s: if width < 0.0 { 1.0 } else { 0.0 },
        s2: if width < 0.0 { 0.0 } else { 1.0 },
        t: if height < 0.0 { 1.0 } else { 0.0 },
        t2: if height < 0.0 { 0.0 } else { 1.0 },
    }
}

/// Handle-pic rect: absolute sizes.
pub fn handle_rect(rect: RectF) -> RectF {
    RectF {
        x: rect.x,
        y: rect.y,
        width: rect.width.abs(),
        height: rect.height.abs(),
    }
}

#[cfg(test)]
mod draw_2d_tests {
    use super::*;

    #[test]
    fn scales() {
        assert_eq!(scale_x(CoordinateSpace::Pixels, 800.0, 600.0), 1.0);
        assert_eq!(scale_y(CoordinateSpace::Pixels, 800.0, 600.0), 1.0);
        assert_eq!(scale_x(CoordinateSpace::Stretch640, 640.0, 480.0), 1.0);
        assert_eq!(scale_y(CoordinateSpace::Stretch640, 640.0, 480.0), 1.0);
        // Base UI: scale follows height:480, Y follows X.
        assert_eq!(
            scale_y(CoordinateSpace::BaseUi640, 1280.0, 960.0),
            scale_x(CoordinateSpace::BaseUi640, 1280.0, 960.0)
        );
        assert_eq!(bias_x(CoordinateSpace::Stretch640, 1280.0, 960.0), 0.0);
        assert!(bias_x(CoordinateSpace::BaseUi640, 1920.0, 480.0) > 0.0);
    }

    #[test]
    fn adjust_and_flip() {
        let target = RectF { x: 0.0, y: 0.0, width: 640.0, height: 480.0 };
        let rect = RectF { x: 10.0, y: 20.0, width: 30.0, height: 40.0 };
        assert_eq!(adjust(CoordinateSpace::Pixels, target, rect), rect);
        let uv = handle_uv(-5.0, 5.0);
        assert_eq!(uv, UvRect { s: 1.0, t: 0.0, s2: 0.0, t2: 1.0 });
        let uv = handle_uv(5.0, -5.0);
        assert_eq!(uv, UvRect { s: 0.0, t: 1.0, s2: 1.0, t2: 0.0 });
        let fixed = handle_rect(RectF { x: 1.0, y: 2.0, width: -5.0, height: -6.0 });
        assert_eq!(fixed.width, 5.0);
        assert_eq!(fixed.height, 6.0);
    }
}

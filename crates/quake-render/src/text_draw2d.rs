// SPDX-License-Identifier: GPL-2.0-or-later
//! 2D text draw coordinates (port of `src/text/draw2d.ts` and `clipPicture`
//! in `src/render/commands/frame.ts`). Material pictures and their shader
//! sink are not staged; image pictures carry staged image ordinals.
use crate::submissions::Rect;
use quake_contracts::math::Vec4;

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

/// `TextureRect` in `text/draw2d.ts` and `render/commands/frame.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextureRect {
    pub s: f64,
    pub t: f64,
    pub s2: f64,
    pub t2: f64,
}

/// `clipPicture` in `render/commands/frame.ts`.
pub fn clip_picture(rect: &Rect, uv: &TextureRect, clip: &Rect) -> Option<(Rect, TextureRect)> {
    if rect.width == 0.0 || rect.height == 0.0 {
        return None;
    }
    let left = rect.x.min(rect.x + rect.width).max(clip.x);
    let right = rect.x.max(rect.x + rect.width).min(clip.x + clip.width);
    let top = rect.y.min(rect.y + rect.height).max(clip.y);
    let bottom = rect.y.max(rect.y + rect.height).min(clip.y + clip.height);
    if left >= right || top >= bottom {
        return None;
    }
    Some((
        Rect {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        },
        TextureRect {
            s: uv.s + ((uv.s2 - uv.s) * (left - rect.x)) / rect.width,
            t: uv.t + ((uv.t2 - uv.t) * (top - rect.y)) / rect.height,
            s2: uv.s + ((uv.s2 - uv.s) * (right - rect.x)) / rect.width,
            t2: uv.t + ((uv.t2 - uv.t) * (bottom - rect.y)) / rect.height,
        },
    ))
}

/// `CoordinateSpace` in `text/draw2d.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoordinateSpace {
    Pixels,
    Stretch640,
    BaseUi640,
    TeamUi640,
}

/// Staged picture: only image pictures are ported.
#[derive(Clone, Debug, PartialEq)]
pub struct ImagePicture {
    pub name: String,
    pub ordinal: u32,
}

/// Staged emitted draw command (`RenderCommand` subset).
#[derive(Clone, Debug, PartialEq)]
pub enum EmittedCommand {
    SetColor {
        color: Vec4,
    },
    StretchPic {
        rect: Rect,
        uv: TextureRect,
        picture: ImagePicture,
    },
}

/// `Draw2D` in `text/draw2d.ts`.
pub struct Draw2D {
    pub target: Rect,
    pub space: CoordinateSpace,
    pub commands: Vec<EmittedCommand>,
    color: Vec4,
}

impl Draw2D {
    pub fn new(target: Rect, space: CoordinateSpace) -> Draw2D {
        Draw2D {
            target,
            space,
            commands: Vec::new(),
            color: Vec4 {
                x: 1.0,
                y: 1.0,
                z: 1.0,
                w: 1.0,
            },
        }
    }

    pub fn width(&self) -> f64 {
        self.target.width
    }

    pub fn height(&self) -> f64 {
        self.target.height
    }

    /// `scaleX` in `text/draw2d.ts`.
    pub fn scale_x(&self) -> f64 {
        match self.space {
            CoordinateSpace::Pixels => 1.0,
            CoordinateSpace::Stretch640 => fround(fround(self.width()) / 640.0),
            CoordinateSpace::BaseUi640 => fround(fround(self.height()) * fround(1.0 / 480.0)),
            CoordinateSpace::TeamUi640 => fround(fround(self.width()) * fround(1.0 / 640.0)),
        }
    }

    /// `scaleY` in `text/draw2d.ts`.
    pub fn scale_y(&self) -> f64 {
        match self.space {
            CoordinateSpace::Pixels => 1.0,
            CoordinateSpace::Stretch640 => fround(fround(self.height()) / 480.0),
            CoordinateSpace::BaseUi640 => self.scale_x(),
            CoordinateSpace::TeamUi640 => fround(fround(self.height()) * fround(1.0 / 480.0)),
        }
    }

    /// `biasX` in `text/draw2d.ts`.
    pub fn bias_x(&self) -> f64 {
        if self.space == CoordinateSpace::BaseUi640
            && (self.width() as i32).wrapping_mul(480) > (self.height() as i32).wrapping_mul(640)
        {
            fround(
                0.5 * fround(
                    fround(self.width()) - fround(fround(self.height()) * fround(640.0 / 480.0)),
                ),
            )
        } else {
            0.0
        }
    }

    pub fn set_color(&mut self, color: Option<Vec4>) {
        self.color = color.unwrap_or(Vec4 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
            w: 1.0,
        });
        self.commands
            .push(EmittedCommand::SetColor { color: self.color });
    }

    /// `adjust` in `text/draw2d.ts`.
    pub fn adjust(&self, rect: &Rect) -> Rect {
        let x = fround(fround(rect.x) * self.scale_x());
        Rect {
            x: if self.space == CoordinateSpace::TeamUi640 {
                x
            } else {
                fround(x + self.bias_x())
            },
            y: fround(fround(rect.y) * self.scale_y()),
            width: fround(fround(rect.width) * self.scale_x()),
            height: fround(fround(rect.height) * self.scale_y()),
        }
    }

    /// `stretchPixels` in `text/draw2d.ts`.
    pub fn stretch_pixels(&mut self, rect: &Rect, uv: &TextureRect, picture: &ImagePicture) {
        let destination = Rect {
            x: rect.x + self.target.x,
            y: rect.y + self.target.y,
            width: rect.width,
            height: rect.height,
        };
        if let Some((rect, uv)) = clip_picture(&destination, uv, &self.target) {
            self.commands.push(EmittedCommand::StretchPic {
                rect,
                uv,
                picture: picture.clone(),
            });
        }
    }

    pub fn stretch_pic(&mut self, rect: &Rect, uv: &TextureRect, picture: &ImagePicture) {
        let adjusted = self.adjust(rect);
        self.stretch_pixels(&adjusted, uv, picture);
    }

    pub fn draw_pic(&mut self, rect: &Rect, picture: &ImagePicture) {
        self.stretch_pic(
            rect,
            &TextureRect {
                s: 0.0,
                t: 0.0,
                s2: 1.0,
                t2: 1.0,
            },
            picture,
        );
    }

    /// `drawHandlePic` in `text/draw2d.ts`.
    pub fn draw_handle_pic(&mut self, rect: &Rect, picture: &ImagePicture) {
        let flipped = Rect {
            x: rect.x,
            y: rect.y,
            width: rect.width.abs(),
            height: rect.height.abs(),
        };
        let uv = TextureRect {
            s: if rect.width < 0.0 { 1.0 } else { 0.0 },
            s2: if rect.width < 0.0 { 0.0 } else { 1.0 },
            t: if rect.height < 0.0 { 1.0 } else { 0.0 },
            t2: if rect.height < 0.0 { 0.0 } else { 1.0 },
        };
        self.stretch_pic(&flipped, &uv, picture);
    }

    pub fn fill_rect(&mut self, rect: &Rect, color: Vec4, picture: &ImagePicture) {
        let previous = self.color;
        self.set_color(Some(color));
        self.stretch_pic(
            rect,
            &TextureRect {
                s: 0.0,
                t: 0.0,
                s2: 0.0,
                t2: 0.0,
            },
            picture,
        );
        self.set_color(Some(previous));
    }
}

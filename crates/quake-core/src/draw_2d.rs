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

/// RGBA color (`Vec4` in `contracts/math.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color4 {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

pub const WHITE: Color4 = Color4 {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 1.0,
};

fn black(alpha: f32) -> Color4 {
    Color4 {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: alpha,
    }
}

fn color_from_rgba(value: [f32; 4]) -> Color4 {
    Color4 {
        r: value[0],
        g: value[1],
        b: value[2],
        a: value[3],
    }
}

/// `PictureAsset` in `text/draw2d.ts`: image pictures carry staged image
/// ordinals; material pictures retain the shader order for the scene's
/// material evaluator.
#[derive(Clone, Debug, PartialEq)]
pub enum PictureAsset {
    Image { name: String, ordinal: u32 },
    Material { name: String, order: u32 },
}

impl PictureAsset {
    pub fn name(&self) -> &str {
        match self {
            PictureAsset::Image { name, .. } => name,
            PictureAsset::Material { name, .. } => name,
        }
    }
}

/// One emitted text command (`RenderCommand` subset).
#[derive(Clone, Debug, PartialEq)]
pub enum DrawEvent {
    SetColor {
        color: Color4,
    },
    StretchPic {
        rect: RectF,
        uv: UvRect,
        picture: PictureAsset,
    },
}

/// `MaterialTextDraw` in `text/draw2d.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialDraw {
    pub rect: RectF,
    pub uv: UvRect,
    pub color: Color4,
    pub name: String,
    pub order: u32,
}

/// `clipPicture` in `render/commands/frame.ts` (also used by
/// `TextCommandSink` in `text/draw2d.ts`).
pub fn clip_picture(rect: &RectF, uv: &UvRect, clip: &RectF) -> Option<(RectF, UvRect)> {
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
        RectF {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        },
        UvRect {
            s: uv.s + ((uv.s2 - uv.s) * (left - rect.x)) / rect.width,
            t: uv.t + ((uv.t2 - uv.t) * (top - rect.y)) / rect.height,
            s2: uv.s + ((uv.s2 - uv.s) * (right - rect.x)) / rect.width,
            t2: uv.t + ((uv.t2 - uv.t) * (bottom - rect.y)) / rect.height,
        },
    ))
}

/// `TextCommandSink` in `text/draw2d.ts`: material pictures go straight
/// to the material evaluator (no clip); image pictures are clipped to
/// the sink target.
pub struct TextCommandSink {
    pub target: RectF,
    color: Color4,
    pub events: Vec<DrawEvent>,
    pub materials: Vec<MaterialDraw>,
}

impl TextCommandSink {
    pub fn new(target: RectF) -> Self {
        Self {
            target,
            color: WHITE,
            events: Vec::new(),
            materials: Vec::new(),
        }
    }

    pub fn color(&self) -> Color4 {
        self.color
    }

    /// `setColor` in `text/draw2d.ts` (`null` resets to white).
    pub fn set_color(&mut self, color: Option<Color4>) {
        self.color = color.unwrap_or(WHITE);
        self.events.push(DrawEvent::SetColor { color: self.color });
    }

    /// `stretchPixels` in `text/draw2d.ts`.
    pub fn stretch_pixels(&mut self, rect: &RectF, uv: &UvRect, picture: &PictureAsset) {
        let destination = RectF {
            x: rect.x + self.target.x,
            y: rect.y + self.target.y,
            width: rect.width,
            height: rect.height,
        };
        match picture {
            PictureAsset::Material { name, order } => {
                self.materials.push(MaterialDraw {
                    rect: destination,
                    uv: *uv,
                    color: self.color,
                    name: name.clone(),
                    order: *order,
                });
            }
            PictureAsset::Image { .. } => {
                if let Some((rect, uv)) = clip_picture(&destination, uv, &self.target) {
                    self.events.push(DrawEvent::StretchPic {
                        rect,
                        uv,
                        picture: picture.clone(),
                    });
                }
            }
        }
    }
}

/// `stretchPic` in `text/draw2d.ts` (adjust + stretch).
pub fn stretch_pic(
    sink: &mut TextCommandSink,
    space: CoordinateSpace,
    rect: &RectF,
    uv: &UvRect,
    picture: &PictureAsset,
) {
    let target = RectF {
        x: 0.0,
        y: 0.0,
        width: sink.target.width,
        height: sink.target.height,
    };
    let adjusted = adjust(space, target, *rect);
    sink.stretch_pixels(&adjusted, uv, picture);
}

/// `drawPic` in `text/draw2d.ts` (full UV).
pub fn draw_pic(
    sink: &mut TextCommandSink,
    space: CoordinateSpace,
    rect: &RectF,
    picture: &PictureAsset,
) {
    stretch_pic(
        sink,
        space,
        rect,
        &UvRect {
            s: 0.0,
            t: 0.0,
            s2: 1.0,
            t2: 1.0,
        },
        picture,
    );
}

/// `drawHandlePic` in `text/draw2d.ts` (abs sizes, flipped UVs).
pub fn draw_handle_pic(
    sink: &mut TextCommandSink,
    space: CoordinateSpace,
    rect: &RectF,
    picture: &PictureAsset,
) {
    stretch_pic(
        sink,
        space,
        &handle_rect(*rect),
        &handle_uv(rect.width, rect.height),
        picture,
    );
}

/// `fillRect` in `text/draw2d.ts`.
pub fn fill_rect(
    sink: &mut TextCommandSink,
    space: CoordinateSpace,
    rect: &RectF,
    color: Color4,
    picture: &PictureAsset,
) {
    sink.set_color(Some(color));
    stretch_pic(
        sink,
        space,
        rect,
        &UvRect {
            s: 0.0,
            t: 0.0,
            s2: 0.0,
            t2: 0.0,
        },
        picture,
    );
    sink.set_color(None);
}

/// `drawChar` in `text/q3-font.ts` (space-skipping 16x16 atlas cell).
pub fn draw_char(
    sink: &mut TextCommandSink,
    space: CoordinateSpace,
    charset: &PictureAsset,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    code: u32,
) {
    let ch = (code & 0xff) as u8;
    if ch == 32 {
        return;
    }
    let uv = match crate::q3_font_draw::draw_char_rect(ch) {
        Some(rect) => UvRect {
            s: rect.s as f64,
            t: rect.t as f64,
            s2: rect.s2 as f64,
            t2: rect.t2 as f64,
        },
        None => return,
    };
    stretch_pic(
        sink,
        space,
        &RectF {
            x,
            y,
            width,
            height,
        },
        &uv,
        charset,
    );
}

/// `FixedTextOptions` in `text/q3-font.ts`.
#[derive(Clone, Debug)]
pub struct FixedTextOptions {
    pub x: f64,
    pub y: f64,
    pub text: String,
    pub color: Color4,
    pub char_width: f64,
    pub char_height: f64,
    pub max_chars: i64,
    pub force_color: bool,
    pub shadow: bool,
}

/// `drawCgString` in `text/q3-font.ts`.
pub fn draw_cg_string(
    sink: &mut TextCommandSink,
    space: CoordinateSpace,
    charset: &PictureAsset,
    options: &FixedTextOptions,
) {
    let text = crate::q3_font_draw::byte_text(&options.text);
    let maximum = if options.max_chars <= 0 {
        32767
    } else {
        options.max_chars as usize
    };
    let chars: Vec<char> = text.chars().collect();
    let pass = |sink: &mut TextCommandSink, shadow: bool| {
        let mut x = options.x.trunc();
        let mut count = 0usize;
        sink.set_color(Some(if shadow {
            black(options.color.a)
        } else {
            options.color
        }));
        let mut i = 0usize;
        while i < chars.len() && count < maximum {
            let byte_index = text[..chars[..i].iter().map(|c| c.len_utf8()).sum::<usize>()].len();
            if crate::q3_font_draw::escape_at(&text, byte_index) {
                if !shadow && !options.force_color {
                    let code = text.as_bytes()[byte_index + 1];
                    sink.set_color(Some(color_from_rgba(crate::q3_font_draw::escape_color(
                        code,
                        options.color.a,
                    ))));
                }
                i += 2;
                continue;
            }
            draw_char(
                sink,
                space,
                charset,
                x + if shadow { 2.0 } else { 0.0 },
                options.y.trunc() + if shadow { 2.0 } else { 0.0 },
                options.char_width.trunc(),
                options.char_height.trunc(),
                chars[i] as u32,
            );
            x += options.char_width.trunc();
            count += 1;
            i += 1;
        }
    };
    if options.shadow {
        pass(sink, true);
    }
    pass(sink, false);
    sink.set_color(None);
}

/// `UiTextOptions` in `text/q3-font.ts`.
#[derive(Clone, Debug)]
pub struct UiTextOptions {
    pub x: f64,
    pub y: f64,
    pub text: String,
    pub color: Color4,
    pub style: i32,
    pub time: i32,
}

/// `drawUiString` in `text/q3-font.ts`.
pub fn draw_ui_string(
    sink: &mut TextCommandSink,
    space: CoordinateSpace,
    charset: &PictureAsset,
    options: &UiTextOptions,
) {
    if !crate::q3_font_draw::blink_visible(options.style, options.time) {
        return;
    }
    let text = crate::q3_font_draw::byte_text(&options.text);
    let (width, height) = crate::q3_font_draw::ui_text_size(options.style);
    let mut color = options.color;
    if (options.style & crate::q3_font_draw::UI_PULSE) != 0 {
        let pulse = crate::q3_font_draw::pulse(options.time);
        let channel = |value: f32| -> f32 {
            let value = (value as f64) as f32;
            (value + pulse * (0.8 * value - value)).clamp(0.0, 1.0)
        };
        color = Color4 {
            r: channel(color.r),
            g: channel(color.g),
            b: channel(color.b),
            a: channel(color.a),
        };
    }
    let start = crate::q3_font_draw::aligned_x(
        options.x.trunc() as f32,
        text.len() as f32 * width,
        options.style,
    );
    let chars: Vec<char> = text.chars().collect();
    let target = RectF {
        x: 0.0,
        y: 0.0,
        width: sink.target.width,
        height: sink.target.height,
    };
    let pass = |sink: &mut TextCommandSink, offset: f64, pass_color: Color4| {
        if options.y.trunc() + offset < -(height as f64) {
            return;
        }
        sink.set_color(Some(pass_color));
        let rect = adjust(
            space,
            target,
            RectF {
                x: start as f64 + offset,
                y: options.y.trunc() + offset,
                width: width as f64,
                height: height as f64,
            },
        );
        let mut x = rect.x;
        let mut i = 0usize;
        while i < chars.len() {
            let byte_index = text[..chars[..i].iter().map(|c| c.len_utf8()).sum::<usize>()].len();
            if crate::q3_font_draw::escape_at(&text, byte_index) {
                let code = text.as_bytes()[byte_index + 1];
                sink.set_color(Some(color_from_rgba(crate::q3_font_draw::escape_color(
                    code,
                    pass_color.a,
                ))));
                i += 2;
                continue;
            }
            let ch = chars[i] as u32;
            if ch != 32 {
                let cell = (ch & 15) as f64 / 16.0;
                let row = ((ch >> 4) & 15) as f64 / 16.0;
                sink.stretch_pixels(
                    &RectF {
                        x,
                        y: rect.y,
                        width: rect.width,
                        height: rect.height,
                    },
                    &UvRect {
                        s: cell,
                        t: row,
                        s2: cell + 1.0 / 16.0,
                        t2: row + 1.0 / 16.0,
                    },
                    charset,
                );
            }
            x += rect.width;
            i += 1;
        }
        sink.set_color(None);
    };
    if (options.style & crate::q3_font_draw::UI_DROPSHADOW) != 0 {
        pass(sink, 2.0, black(color.a));
    }
    pass(sink, 0.0, color);
}

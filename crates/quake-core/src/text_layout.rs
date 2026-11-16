// SPDX-License-Identifier: GPL-2.0-or-later
//! Text layout.
//! Pure core of `src/text/layout.ts` (`layoutText`): Q3 color-code
//! palette, tab advances, word wrapping, alignment, and line metrics.
//! Glyph resolution is caller-supplied (font/atlas stays host-side).

/// Q3 color palette (8 entries, alpha from the line color).
pub const COLORS: [[f64; 4]; 8] = [
    [0.0, 0.0, 0.0, 1.0],
    [1.0, 0.0, 0.0, 1.0],
    [0.0, 1.0, 0.0, 1.0],
    [1.0, 1.0, 0.0, 1.0],
    [0.0, 0.0, 1.0, 1.0],
    [0.0, 1.0, 1.0, 1.0],
    [1.0, 0.0, 1.0, 1.0],
    [1.0, 1.0, 1.0, 1.0],
];

/// Layout options.
#[derive(Clone, Debug)]
pub struct LayoutOptions {
    pub text: String,
    pub scale: f64,
    pub color: [f64; 4],
    pub color_codes_q3: bool,
    pub force_color: bool,
    pub alternate: bool,
    pub max_width: Option<f64>,
    pub align: Align,
    pub line_height: Option<f64>,
    pub max_glyphs: Option<usize>,
    pub tab_columns: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// One positioned cell.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedCell {
    pub source_offset: usize,
    pub glyph_height: f64,
    pub glyph_width: f64,
    pub rect: (f64, f64, f64),
    pub color: [f64; 4],
}

/// One laid-out line.
#[derive(Clone, Debug)]
pub struct LayoutLine {
    pub width: f64,
    pub y: f64,
    pub cells: Vec<PlacedCell>,
}

/// Full layout result.
#[derive(Clone, Debug)]
pub struct TextLayout {
    pub width: f64,
    pub height: f64,
    pub line_height: f64,
    pub lines: Vec<LayoutLine>,
    pub glyph_count: usize,
}

/// Validated layout dimensions (errors match the source).
pub fn validate_dimensions(scale: f64, line_height: Option<f64>, max_width: Option<f64>, tab_columns: usize) -> Result<(f64, f64), String> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err("Text scale must be positive".to_string());
    }
    let line_height = line_height.unwrap_or(8.0 * scale);
    let maximum = max_width.unwrap_or(f64::INFINITY);
    if !line_height.is_finite() || line_height <= 0.0 || maximum <= 0.0 || maximum.is_nan() {
        return Err("Invalid text layout dimensions".to_string());
    }
    if tab_columns == 0 {
        return Err("Invalid tab width".to_string());
    }
    Ok((line_height, maximum))
}

/// `layoutText` with a caller-provided advance resolver
/// (`codepoint -> (advance, width, height)`).
pub fn layout_text(
    options: &LayoutOptions,
    resolve: &dyn Fn(u32) -> (f64, f64, f64),
) -> Result<TextLayout, String> {
    let (line_height, maximum) = validate_dimensions(
        options.scale,
        options.line_height,
        options.max_width,
        options.tab_columns,
    )?;
    if options.tab_columns == 0 {
        return Err("Invalid tab width".to_string());
    }
    #[derive(Clone)]
    struct Cell {
        advance: f64,
        width: f64,
        height: f64,
        color: [f64; 4],
        source_offset: usize,
        character: char,
        scale: f64,
    }
    let mut rows: Vec<Vec<Cell>> = Vec::new();
    let mut current: Vec<Cell> = Vec::new();
    let mut width = 0.0;
    let mut color = options.color;
    let mut count = 0usize;
    let mut skip_through = 0usize;
    let chars: Vec<char> = options.text.chars().collect();
    for (offset, character) in chars.iter().enumerate() {
        if offset < skip_through {
            continue;
        }
        if *character == '\0' {
            break;
        }
        let next = chars.get(offset + 1).copied().unwrap_or('\0');
        if options.color_codes_q3 && *character == '^' && next != '\0' && next != '^' {
            let palette = COLORS[((next as usize).wrapping_sub('0' as usize)) & 7];
            if !options.force_color {
                color = [palette[0], palette[1], palette[2], options.color[3]];
            }
            skip_through = offset + 2;
            continue;
        }
        if *character == '\r' {
            continue;
        }
        if *character == '\n' {
            rows.push(std::mem::take(&mut current));
            width = 0.0;
            continue;
        }
        if let Some(max_glyphs) = options.max_glyphs {
            if count >= max_glyphs {
                break;
            }
        }
        let (advance, glyph_width, glyph_height) = resolve(*character as u32);
        let scale = line_height / glyph_height.max(1.0);
        let advance = if *character == '\t' {
            let tab_width = line_height * options.tab_columns as f64;
            tab_width - (width % tab_width)
        } else {
            advance * scale
        };
        let tint = if options.alternate {
            [0.85, 0.65, 0.12, color[3]]
        } else {
            color
        };
        // Word wrap: break at the last space/tab, else split lines.
        if width + advance > maximum && !current.is_empty() {
            let break_at = current.iter().rposition(|c| c.character == ' ' || c.character == '\t');
            if let Some(break_index) = break_at {
                let remainder: Vec<Cell> = current.drain(break_index + 1..).collect();
                current.truncate(break_index);
                rows.push(std::mem::take(&mut current));
                current = remainder;
                width = current.iter().map(|c| c.advance).sum();
                if width + advance > maximum && !current.is_empty() {
                    rows.push(std::mem::take(&mut current));
                    width = 0.0;
                }
            } else {
                rows.push(std::mem::take(&mut current));
                width = 0.0;
            }
        }
        current.push(Cell {
            advance,
            width: glyph_width,
            height: glyph_height,
            color: tint,
            source_offset: offset,
            character: *character,
            scale,
        });
        width += advance;
        count += 1;
    }
    if !current.is_empty() || rows.is_empty() || options.text.ends_with('\n') {
        rows.push(current);
    }
    let mut lines = Vec::new();
    let mut widest: f64 = 0.0;
    for (line_number, row) in rows.iter().enumerate() {
        let row_width: f64 = row.iter().map(|c| c.advance).sum();
        let y = line_number as f64 * line_height;
        let available = if maximum.is_finite() { maximum } else { row_width };
        let mut x = match options.align {
            Align::Center => (available - row_width) / 2.0,
            Align::Right => available - row_width,
            Align::Left => 0.0,
        };
        let mut cells = Vec::new();
        for cell in row {
            cells.push(PlacedCell {
                source_offset: cell.source_offset,
                glyph_height: cell.height,
                glyph_width: cell.width,
                rect: (x, y, cell.width * cell.scale),
                color: cell.color,
            });
            x += cell.advance;
        }
        widest = widest.max(row_width);
        lines.push(LayoutLine { width: row_width, y, cells });
    }
    Ok(TextLayout {
        width: widest,
        height: lines.len() as f64 * line_height,
        line_height,
        lines,
        glyph_count: count,
    })
}

#[cfg(test)]
mod text_layout_tests {
    use super::*;

    fn options(text: &str) -> LayoutOptions {
        LayoutOptions {
            text: text.to_string(),
            scale: 1.0,
            color: [1.0, 1.0, 1.0, 1.0],
            color_codes_q3: false,
            force_color: false,
            alternate: false,
            max_width: None,
            align: Align::Left,
            line_height: None,
            max_glyphs: None,
            tab_columns: 4,
        }
    }

    fn fixed(_: u32) -> (f64, f64, f64) {
        (8.0, 8.0, 8.0)
    }

    #[test]
    fn dimensions() {
        assert_eq!(validate_dimensions(1.0, None, None, 4), Ok((8.0, f64::INFINITY)));
        assert!(validate_dimensions(0.0, None, None, 4).is_err());
        assert!(validate_dimensions(1.0, Some(0.0), None, 4).is_err());
        assert!(validate_dimensions(1.0, None, Some(0.0), 4).is_err());
        assert!(validate_dimensions(1.0, None, None, 0).is_err());
    }

    #[test]
    fn wrap_and_align() {
        let mut opts = options("hello world");
        opts.max_width = Some(48.0);
        opts.align = Align::Center;
        let layout = layout_text(&opts, &fixed).unwrap();
        assert_eq!(layout.lines.len(), 2);
        assert_eq!(layout.glyph_count, 11);
        assert_eq!(layout.line_height, 8.0);
        assert_eq!(layout.height, 16.0);
    }

    #[test]
    fn color_codes() {
        let mut opts = options("^1red");
        opts.color_codes_q3 = true;
        let layout = layout_text(&opts, &fixed).unwrap();
        // ^1 consumes the code: 3 glyphs remain ('r','e','d').
        assert_eq!(layout.glyph_count, 3);
        assert_eq!(COLORS[1], [1.0, 0.0, 0.0, 1.0]);
    }
}

// ---------------------------------------------------------------------------
// Two-pass emit. Port of `drawTextLayout` / `SeatTextPresentation` in
// `src/text/layout.ts`: measurement and draw positions come from the
// same layout, and the emit paints the shadow pass first when
// `shadow_offset > 0`, then the main pass. Glyph UVs and visibility
// are caller-supplied (font/atlas stays host-side, as in `layout_text`).

use crate::draw_2d::{stretch_pic, Color4, CoordinateSpace, PictureAsset, RectF, TextCommandSink, UvRect};

/// One glyph ready to paint (`PositionedGlyph` in `src/text/layout.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct PositionedGlyph {
    pub source_offset: usize,
    pub rect: RectF,
    pub uv: UvRect,
    pub color: Color4,
    pub visible: bool,
}

fn color4(color: [f64; 4]) -> Color4 {
    Color4 {
        r: color[0] as f32,
        g: color[1] as f32,
        b: color[2] as f32,
        a: color[3] as f32,
    }
}

/// Builds the paintable glyph rows: UVs and visibility come from the
/// caller's font resolver, keyed by `(line, cell)` position.
pub fn positioned_glyphs(
    layout: &TextLayout,
    uv_of: &dyn Fn(usize, usize, &PlacedCell) -> UvRect,
    visible_of: &dyn Fn(usize, usize, &PlacedCell) -> bool,
) -> Vec<Vec<PositionedGlyph>> {
    layout
        .lines
        .iter()
        .enumerate()
        .map(|(line_index, line)| {
            line.cells
                .iter()
                .enumerate()
                .map(|(cell_index, cell)| PositionedGlyph {
                    source_offset: cell.source_offset,
                    rect: RectF {
                        x: cell.rect.0,
                        y: cell.rect.1,
                        width: cell.rect.2,
                        height: cell.glyph_height
                            * (layout.line_height / cell.glyph_height.max(1.0)),
                    },
                    uv: uv_of(line_index, cell_index, cell),
                    color: color4(cell.color),
                    visible: visible_of(line_index, cell_index, cell),
                })
                .collect()
        })
        .collect()
}

/// `drawTextLayout` in `src/text/layout.ts`: two passes over the
/// layout's positioned glyphs. The shadow pass paints black at
/// `shadow_offset` first; the main pass paints the laid-out colors.
/// The sink color is reset to white at the end.
pub fn draw_text_layout(
    sink: &mut TextCommandSink,
    space: CoordinateSpace,
    layout: &TextLayout,
    origin_x: f64,
    origin_y: f64,
    shadow_offset: f64,
    picture: &PictureAsset,
    uv_of: &dyn Fn(usize, usize, &PlacedCell) -> UvRect,
    visible_of: &dyn Fn(usize, usize, &PlacedCell) -> bool,
) {
    let rows = positioned_glyphs(layout, uv_of, visible_of);
    let pass = |sink: &mut TextCommandSink, shadow: bool| {
        for row in &rows {
            for glyph in row {
                if !glyph.visible {
                    continue;
                }
                sink.set_color(Some(if shadow {
                    Color4 {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: glyph.color.a,
                    }
                } else {
                    glyph.color
                }));
                let offset = if shadow { shadow_offset } else { 0.0 };
                stretch_pic(
                    sink,
                    space,
                    &RectF {
                        x: origin_x + glyph.rect.x + offset,
                        y: origin_y + glyph.rect.y + offset,
                        width: glyph.rect.width,
                        height: glyph.rect.height,
                    },
                    &glyph.uv,
                    picture,
                );
            }
        }
    };
    if shadow_offset > 0.0 {
        pass(sink, true);
    }
    pass(sink, false);
    sink.set_color(None);
}

/// `SeatTextPresentation` in `src/text/layout.ts`: a per-seat font
/// binding. `draw` refuses a sink owned by a different seat.
pub struct SeatTextPresentation {
    seat: quake_contracts::identity::SeatId,
    font: String,
}

impl SeatTextPresentation {
    /// Binds one seat to one font resource name.
    pub fn new(seat: quake_contracts::identity::SeatId, font: String) -> Self {
        Self { seat, font }
    }

    /// The seat this presentation belongs to.
    pub fn seat(&self) -> &quake_contracts::identity::SeatId {
        &self.seat
    }

    /// The bound font resource.
    pub fn font(&self) -> &str {
        &self.font
    }

    /// Lays out text with the bound font's advance resolver.
    pub fn layout(
        &self,
        options: &LayoutOptions,
        resolve: &dyn Fn(u32) -> (f64, f64, f64),
    ) -> Result<TextLayout, String> {
        layout_text(options, resolve)
    }

    /// Lays out and draws, refusing a different seat's sink.
    pub fn draw(
        &self,
        draw_seat: &quake_contracts::identity::SeatId,
        sink: &mut TextCommandSink,
        space: CoordinateSpace,
        options: &LayoutOptions,
        origin_x: f64,
        origin_y: f64,
        shadow_offset: f64,
        picture: &PictureAsset,
        resolve: &dyn Fn(u32) -> (f64, f64, f64),
        uv_of: &dyn Fn(usize, usize, &PlacedCell) -> UvRect,
        visible_of: &dyn Fn(usize, usize, &PlacedCell) -> bool,
    ) -> Result<TextLayout, String> {
        if !self.seat.equals(draw_seat) {
            return Err("Text presentation belongs to a different seat".to_string());
        }
        let layout = self.layout(options, resolve)?;
        draw_text_layout(
            sink,
            space,
            &layout,
            origin_x,
            origin_y,
            shadow_offset,
            picture,
            uv_of,
            visible_of,
        );
        Ok(layout)
    }
}

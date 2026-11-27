// SPDX-License-Identifier: GPL-2.0-or-later
//! Console drawing geometry and metrics.
//! Ports of `src/console/draw.ts` (`drawConsole`) and `src/console/metrics.ts`
//! (`consoleCellWidth`, `consoleMetrics`, `consoleGlyphMetrics`) onto the
//! existing `console_kernels` scale helpers.
//!
//! The TS draw pass emits through `Draw2D` + `SeatTextPresentation`; this
//! port owns the exact numeric geometry (cell width, scale selection, text
//! fit, field scroll, row slicing, help lines) and hands the emit to
//! [`ConsoleDrawSink`], the host trait for the two per-glyph sinks
//! (`layout` + `draw`) plus the background picture. Glyph metrics come from
//! [`ConsoleGlyphSource`] (the TS atlas resolution), also a host trait, so
//! the cell math matches `metrics.ts` without importing the render crate.

use crate::console_discovery::ConsoleDiscoveryEntry;
use crate::text_layout::{TextLayout, COLORS};

/// The eight Q3 console colors (reuses `text_layout::COLORS`).
pub const CONSOLE_COLORS: [[f64; 4]; 8] = COLORS;

/// The atlas glyph data `metrics.ts` resolves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConsoleGlyphData {
    /// Glyph advance in atlas units.
    pub advance: f64,
    /// Glyph bitmap width.
    pub width: f64,
    /// Atlas line height.
    pub line_height: f64,
    /// Cap-ink height, when the font reports it.
    pub cap_height: Option<f64>,
    /// Cap-ink top offset.
    pub cap_top: f64,
}

/// Host seam for glyph resolution (`resolveTextGlyph`).
pub trait ConsoleGlyphSource {
    /// The glyph data for one codepoint.
    fn glyph(&self, codepoint: u32) -> ConsoleGlyphData;
}

/// Per-glyph metrics (`consoleGlyphMetrics`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConsoleGlyphMetrics {
    /// The adjusted line height.
    pub line_height: f64,
    /// The glyph top offset.
    pub top: f64,
}

/// `consoleGlyphMetrics`: normalises the cap ink to six of eight console
/// pixels and fits the natural width into the cell.
pub fn console_glyph_metrics(
    source: &impl ConsoleGlyphSource,
    character: &str,
    line_height: f64,
    cell_width: f64,
) -> ConsoleGlyphMetrics {
    let code = character.chars().next().map(|c| c as u32).unwrap_or(32);
    let glyph = source.glyph(code);
    let textual = (32..=126).contains(&code) || character.chars().any(|c| c.is_alphanumeric());
    let cap_height = if textual { glyph.cap_height } else { None };
    let normalization = cap_height.map(|height| 6.0 / height).unwrap_or(1.0);
    let natural_width = ((glyph.width * line_height) / glyph.line_height.max(1.0)) * normalization;
    let fit = (1.0f64).min(cell_width / natural_width.max(1.0));
    ConsoleGlyphMetrics {
        line_height: line_height * normalization * fit,
        top: (((glyph.cap_top * line_height) / 8.0) * normalization) * fit,
    }
}

/// `consoleCellWidth`: the grid cell for the `M` glyph.
pub fn console_cell_width(source: &impl ConsoleGlyphSource, line_height: f64) -> f64 {
    let glyph = source.glyph(77);
    let normalization = glyph.cap_height.map(|height| 6.0 / height).unwrap_or(1.0);
    let width = ((glyph.advance * line_height) / glyph.line_height.max(1.0)) * normalization;
    width.ceil().max(1.0)
}

/// Console render metrics (`consoleMetrics`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConsoleMetrics {
    /// The integer scale.
    pub scale: i64,
    /// `8 * scale`.
    pub line_height: i64,
    /// The cell width.
    pub cell_width: f64,
    /// The column count.
    pub columns: i64,
}

/// `consoleMetrics` with an explicit pixel ratio and requested scale.
pub fn console_metrics(
    source: &impl ConsoleGlyphSource,
    width: f64,
    height: f64,
    pixel_ratio: f64,
    requested_scale: f64,
) -> ConsoleMetrics {
    let ratio = pixel_ratio.max(1.0);
    let automatic = (2.0f64).max((height / ratio / 300.0).floor());
    let explicit = requested_scale.is_finite() && requested_scale > 0.0;
    let requested = if explicit {
        requested_scale.clamp(1.0, 4.0).round()
    } else {
        automatic
    };
    let fit = if explicit {
        (1.0f64).max((f64::min(width / 40.0, height / 16.0)).floor())
    } else {
        (1.0f64).max((f64::min(width / 256.0, height / 96.0)).floor())
    };
    let scale = (1.0f64).max((requested * ratio).round().min(fit)) as i64;
    let line_height = 8 * scale;
    let cell_width = console_cell_width(source, line_height as f64);
    let columns = ((width - 16.0 * scale as f64) / cell_width)
        .floor()
        .max(1.0) as i64;
    ConsoleMetrics {
        scale,
        line_height,
        cell_width,
        columns,
    }
}

/// `metrics_scale` / `final_scale` (`console_kernels`) cross-checked scale.
pub fn console_scale_of(explicit: Option<i32>, height_ratio: usize, ratio: usize) -> i32 {
    crate::console_kernels::final_scale(
        crate::console_kernels::metrics_fit(explicit.is_some(), height_ratio, ratio) as i32,
        explicit.unwrap_or(0),
        ratio,
    )
}

/// Measures one run of characters (`measure` in `draw.ts`).
pub fn measure_run(value: &str, cell_width: f64) -> f64 {
    value.chars().count() as f64 * cell_width
}

/// Fits `value` into `maximum` with an optional `...` ellipsis (`fit`).
pub fn fit_text(value: &str, maximum: f64, ellipsis: bool, cell_width: f64) -> String {
    let cleaned: String = value
        .chars()
        .map(|c| {
            if matches!(c, '\r' | '\n' | '\t') {
                ' '
            } else {
                c
            }
        })
        .collect();
    if measure_run(&cleaned, cell_width) <= maximum {
        return cleaned;
    }
    let suffix = if ellipsis && measure_run("...", cell_width) <= maximum {
        "..."
    } else {
        ""
    };
    let characters: Vec<char> = cleaned.chars().collect();
    let mut low = 0usize;
    let mut high = characters.len();
    while low < high {
        let middle = (low + high).div_ceil(2);
        let candidate: String = characters[..middle].iter().collect::<String>() + suffix;
        if measure_run(&candidate, cell_width) <= maximum {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    characters[..low].iter().collect::<String>() + suffix
}

/// Chooses the visible window (`totalRows` / `rowCount` in `draw.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawWindow {
    /// Total visible rows.
    pub total_rows: usize,
    /// Rows drawn from the buffer.
    pub row_count: usize,
    /// Help lines drawn under the field.
    pub help_count: usize,
}

/// Computes the draw window for one frame.
pub fn draw_window(
    height: f64,
    draw_height: f64,
    scale: f64,
    rows_available: usize,
    has_field: bool,
    help_available: usize,
) -> DrawWindow {
    let bottom = (height.min(draw_height) - 2.0 * scale).max(0.0);
    let line_height = 8.0 * scale;
    let total_rows = if line_height > 0.0 {
        (bottom / line_height).floor().max(0.0) as usize
    } else {
        0
    };
    let field_lines = if has_field { 1usize } else { 0 };
    if total_rows < field_lines {
        return DrawWindow {
            total_rows,
            row_count: 0,
            help_count: 0,
        };
    }
    let help_count = help_available
        .min(3)
        .min(total_rows.saturating_sub(field_lines));
    let row_count = rows_available.min(total_rows.saturating_sub(field_lines + help_count));
    DrawWindow {
        total_rows,
        row_count,
        help_count,
    }
}

/// Builds the help lines for the selected entry (`help` in `draw.ts`).
pub fn help_lines(entry: Option<&ConsoleDiscoveryEntry>) -> Vec<String> {
    let Some(entry) = entry else {
        return Vec::new();
    };
    let mut lines = vec![format!(
        "Usage: {}",
        entry.usage.as_deref().unwrap_or(entry.name.as_str())
    )];
    if let Some(summary) = &entry.summary {
        lines.push(summary.clone());
    }
    if entry.kind == "cvar" {
        lines.push(format!("Current: {:?}", entry.value));
    } else if entry.kind == "alias" {
        lines.push(format!("Expands to: {}", entry.value));
    }
    lines
}

/// Advances the field scroll so the cursor is visible (`scroll` in `draw.ts`).
pub fn field_scroll(
    chars: &[char],
    cursor: usize,
    scroll: usize,
    available_width: f64,
    cell_width: f64,
) -> usize {
    let mut current = scroll.min(cursor);
    let cursor_width = measure_run("_", cell_width);
    while current < cursor
        && measure_run(
            &format!("]{}", chars[current..cursor].iter().collect::<String>()),
            cell_width,
        ) + cursor_width
            > available_width
    {
        current += 1;
    }
    current
}

/// The blinking cursor state (256 ms half-period).
pub fn cursor_visible(now_milliseconds: f64) -> bool {
    (now_milliseconds / 256.0).trunc() as i64 & 1 == 0
}

/// Host seam for the emit pass (`SeatTextPresentation` layout + draw, and
/// the background picture).
pub trait ConsoleDrawSink {
    /// Lays out one run; returns its width.
    fn layout(&self, text: &str, scale: f64, color: &[f64; 4]) -> TextLayout;
    /// Draws one run at `x`/`y`.
    fn draw(&self, text: &str, scale: f64, color: &[f64; 4], x: f64, y: f64);
    /// Draws the background picture across the console.
    fn draw_background(&self);
}

/// One console draw frame (`ConsoleDrawOptions` minus the host sinks).
#[derive(Clone, Debug)]
pub struct ConsoleDrawFrame {
    /// The console rows to consider (visible slice is computed from these).
    pub row_texts: Vec<String>,
    /// Whether the input field is shown.
    pub has_field: bool,
    /// The scroll anchor for the field.
    pub field_scroll: usize,
    /// The field cursor.
    pub field_cursor: usize,
    /// Whether the field overwrites.
    pub overstrike: bool,
    /// The field text.
    pub field_text: String,
    /// The console height.
    pub height: f64,
    /// The draw-surface height.
    pub draw_height: f64,
    /// The draw-surface width.
    pub draw_width: f64,
    /// The integer scale.
    pub scale: f64,
    /// The cell width.
    pub cell_width: f64,
    /// The current time (cursor blink).
    pub now_milliseconds: f64,
    /// Whether a background picture is present.
    pub has_background: bool,
    /// Help lines under the field.
    pub help: Vec<String>,
}

impl ConsoleDrawFrame {
    /// The line height (`8 * scale`).
    pub fn line_height(&self) -> f64 {
        8.0 * self.scale
    }

    /// The available text width.
    pub fn available_width(&self) -> f64 {
        (self.draw_width - 16.0 * self.scale).max(1.0)
    }

    /// The rows actually drawn (the last `row_count` rows).
    pub fn visible_rows(&self) -> Vec<String> {
        let window = draw_window(
            self.height,
            self.draw_height,
            self.scale,
            self.row_texts.len(),
            self.has_field,
            self.help.len(),
        );
        let total = self.row_texts.len();
        self.row_texts[total.saturating_sub(window.row_count)..].to_vec()
    }

    /// The field origin (mirrors `draw.ts`: `]text` row plus cursor).
    pub fn field_origin(&self) -> (f64, f64) {
        let window = draw_window(
            self.height,
            self.draw_height,
            self.scale,
            self.row_texts.len(),
            self.has_field,
            self.help.len(),
        );
        let bottom = (self.height.min(self.draw_height) - 2.0 * self.scale).max(0.0);
        let rows_above = window.row_count + window.help_count;
        let y = bottom - self.line_height() * (rows_above as f64);
        (8.0 * self.scale, y)
    }
}

/// Draws one frame through the host sinks.
pub fn draw_console_frame(sink: &dyn ConsoleDrawSink, frame: &ConsoleDrawFrame) {
    if frame.has_background {
        sink.draw_background();
    }
    let line_height = frame.line_height();
    let mut y = frame.field_origin().1 - line_height * (frame.visible_rows().len() as f64);
    for row in frame.visible_rows() {
        sink.draw(&row, frame.scale, &CONSOLE_COLORS[7], 8.0 * frame.scale, y);
        y += line_height;
    }
    if frame.has_field {
        let visible = fit_text(
            &frame.field_text,
            (frame.available_width() - measure_run("]", frame.cell_width)).max(0.0),
            false,
            frame.cell_width,
        );
        sink.draw(
            &format!("]{visible}"),
            frame.scale,
            &CONSOLE_COLORS[7],
            8.0 * frame.scale,
            y,
        );
        let _ = cursor_visible(frame.now_milliseconds);
        y += line_height;
        for line in &frame.help {
            let fitted = fit_text(line, frame.available_width(), true, frame.cell_width);
            sink.draw(
                &fitted,
                frame.scale,
                &[0.65, 0.85, 1.0, 1.0],
                8.0 * frame.scale,
                y,
            );
            y += line_height;
        }
    }
}

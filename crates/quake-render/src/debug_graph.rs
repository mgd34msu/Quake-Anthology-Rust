// SPDX-License-Identifier: GPL-2.0-or-later
//! Debug graph bars (port of `src/render/debug-graph.ts`, from Quake II
//! cl_scrn.c `SCR_DebugGraph`/`SCR_DrawDebugGraph`/`CL_AddNetgraph`).

use crate::submissions::Rect as SubmissionRect;
use crate::text_draw2d::{Draw2D, ImagePicture};
use quake_contracts::math::Vec4;

fn fround(value: f64) -> f64 {
    value as f32 as f64
}

/// `DebugGraphSettings` in `render/debug-graph.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DebugGraphSettings {
    pub debuggraph: f64,
    pub timegraph: f64,
    pub netgraph: f64,
    pub height: f64,
    pub scale: f64,
    pub shift: f64,
}

/// `Rect` in `contracts/render.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// `DebugGraphBar` in `render/debug-graph.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DebugGraphBar {
    pub rect: Rect,
    pub color: i64,
}

/// `debugGraphColor` in `render/debug-graph.ts`. TS returns unfround'd
/// doubles (`r / 255`), so this port keeps f64 exactly; consumers that need
/// the contracts f32 `Vec4` round at the boundary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DebugColor {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub w: f64,
}

pub fn debug_graph_color(palette: &[u8], index: i64) -> Result<DebugColor, String> {
    let offset = ((index & 255) * 3) as usize;
    let r = palette.get(offset);
    let g = palette.get(offset + 1);
    let b = palette.get(offset + 2);
    match (r, g, b) {
        (Some(r), Some(g), Some(b)) => Ok(DebugColor {
            x: f64::from(*r) / 255.0,
            y: f64::from(*g) / 255.0,
            z: f64::from(*b) / 255.0,
            w: 1.0,
        }),
        _ => Err("Incomplete debug graph palette".to_string()),
    }
}

/// `SourceDebugGraph` in `render/debug-graph.ts` (1024-entry ring).
pub struct SourceDebugGraph {
    values: [f64; 1024],
    colors: [i64; 1024],
    current: usize,
}

impl Default for SourceDebugGraph {
    fn default() -> Self {
        Self::new()
    }
}

impl SourceDebugGraph {
    pub fn new() -> Self {
        Self {
            values: [0.0; 1024],
            colors: [0; 1024],
            current: 0,
        }
    }

    pub fn add(&mut self, value: f64, color: i64) {
        self.values[self.current] = value;
        self.colors[self.current] = color;
        self.current = self.current.wrapping_add(1) & 1023;
    }

    pub fn add_frame(&mut self, seconds: f64, settings: &DebugGraphSettings) {
        if settings.timegraph != 0.0 {
            self.add(fround(fround(seconds) * 300.0), 0);
        }
    }

    pub fn add_network(
        &mut self,
        dropped: i64,
        suppressed: i64,
        ping_milliseconds: f64,
        settings: &DebugGraphSettings,
    ) {
        if settings.debuggraph != 0.0 || settings.timegraph != 0.0 {
            return;
        }
        for _ in 0..dropped {
            self.add(30.0, 0x40);
        }
        for _ in 0..suppressed {
            self.add(30.0, 0xdf);
        }
        self.add((ping_milliseconds / 30.0).trunc().min(30.0), 0xd0);
    }

    pub fn bars(&self, rect: Rect, settings: &DebugGraphSettings) -> Vec<DebugGraphBar> {
        if settings.debuggraph == 0.0 && settings.timegraph == 0.0 && settings.netgraph == 0.0 {
            return Vec::new();
        }
        let height = settings.height.trunc();
        // Source modulo by zero is undefined; invalid user heights produce no graph.
        if !settings.height.is_finite() || height <= 0.0 {
            return Vec::new();
        }
        let y = rect.y + rect.height;
        let mut bars = vec![DebugGraphBar {
            rect: Rect {
                x: rect.x,
                y: y - settings.height,
                width: rect.width,
                height: settings.height,
            },
            color: 8,
        }];
        let mut a = 0i64;
        while (a as f64) < rect.width {
            let index = (self.current as i64 - 1 - a + 1024) & 1023;
            let value = self.values[index as usize];
            let mut v = fround(fround(value * fround(settings.scale)) + fround(settings.shift));
            if v < 0.0 {
                v = fround(v + fround(settings.height * (1.0 + (-v / settings.height).trunc())));
            }
            let h = v.trunc() as i64 % height as i64;
            bars.push(DebugGraphBar {
                rect: Rect {
                    x: rect.x + rect.width - 1.0 - a as f64,
                    y: y - h as f64,
                    width: 1.0,
                    height: h as f64,
                },
                color: self.colors[index as usize],
            });
            a += 1;
        }
        bars
    }

    /// `SourceDebugGraph.draw` in `render/debug-graph.ts`.
    pub fn draw(
        &self,
        draw: &mut Draw2D,
        rect: Rect,
        settings: &DebugGraphSettings,
        palette_color: &impl Fn(i64) -> Vec4,
        white: &ImagePicture,
    ) {
        for bar in self.bars(rect, settings) {
            let color = palette_color(bar.color);
            let bar_rect = SubmissionRect {
                x: bar.rect.x,
                y: bar.rect.y,
                width: bar.rect.width,
                height: bar.rect.height,
            };
            draw.fill_rect(&bar_rect, color, white);
        }
    }
}

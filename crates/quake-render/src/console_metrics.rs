// SPDX-License-Identifier: GPL-2.0-or-later
//! Console metrics.
//! Pure core of `src/console/metrics.ts`.

use crate::text_atlas::{resolve_text_glyph, TextFontSelection};

/// Console metrics in pixels and grid columns.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConsoleMetrics {
    pub scale: f64,
    pub line_height: f64,
    pub cell_width: f64,
    pub columns: f64,
}

/// Cap-ink normalization: six of eight source pixels, or 1 without cap data.
/// `cap_ink` is `(top, height)`.
fn normalization(atlas_cap: Option<(f64, f64)>) -> f64 {
    match atlas_cap {
        Some((_, height)) => 6.0 / height,
        None => 1.0,
    }
}

/// Cell width for a console line height, from the `M` glyph.
pub fn console_cell_width(font: &TextFontSelection, line_height: f64) -> Result<f64, String> {
    let glyph = resolve_text_glyph(font, 77, false)?;
    let norm = normalization(glyph.atlas.cap_ink);
    Ok(((glyph.glyph.advance * line_height) / glyph.atlas.line_height * norm).ceil())
}

/// Full console metrics for a viewport.
#[allow(clippy::too_many_arguments)]
pub fn console_metrics(
    font: &TextFontSelection,
    width: f64,
    height: f64,
    pixel_ratio: f64,
    requested_scale: f64,
) -> Result<ConsoleMetrics, String> {
    let ratio = pixel_ratio.max(1.0);
    let automatic = (height / ratio / 300.0).floor().max(2.0);
    let explicit = requested_scale.is_finite() && requested_scale > 0.0;
    let requested = if explicit {
        requested_scale.round().clamp(1.0, 4.0)
    } else {
        automatic
    };
    let fit = if explicit {
        (width / 40.0).min(height / 16.0).floor().max(1.0)
    } else {
        (width / 256.0).min(height / 96.0).floor().max(1.0)
    };
    let scale = (requested * ratio).round().min(fit).max(1.0);
    let line_height = 8.0 * scale;
    let cell_width = console_cell_width(font, line_height)?;
    let columns = ((width - 16.0 * scale) / cell_width).floor().max(1.0);
    Ok(ConsoleMetrics { scale, line_height, cell_width, columns })
}

/// Glyph metrics for one character: fitted line height and top offset.
pub fn console_glyph_metrics(
    font: &TextFontSelection,
    character: &str,
    line_height: f64,
    cell_width: f64,
) -> Result<(f64, f64), String> {
    let (code, text) = match character.chars().next() {
        Some(c) => {
            let code = c as i64;
            let text = (32..=126).contains(&code) || c.is_alphabetic() || c.is_numeric();
            (code, text)
        }
        None => (32, true),
    };
    let glyph = resolve_text_glyph(font, code, false)?;
    let cap = if text { glyph.atlas.cap_ink } else { None };
    let norm = normalization(cap);
    let natural_width = ((glyph.glyph.width * line_height) / glyph.atlas.line_height) * norm;
    let fit = (cell_width / natural_width.max(1.0)).min(1.0);
    let top = cap.map(|(top, _)| (top * line_height / 8.0) * norm * fit).unwrap_or(0.0);
    Ok((line_height * norm * fit, top))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::{RendererImage, RendererImageSource, RendererResourceOwner};
    use crate::text_atlas::classic_charset;
    use std::rc::Rc;

    fn font() -> TextFontSelection {
        let image = Rc::new(RendererImage {
            owner: Rc::new(RendererResourceOwner {
                session: quake_contracts::create_identity_owner("console-metrics-test").session().clone(),
                generation: 0,
            }),
            ordinal: 0,
            source: RendererImageSource::Generated { name: "test".to_string() },
            width: 256,
            height: 256,
        });
        let atlas = classic_charset(image, "conchars", true).unwrap();
        TextFontSelection::Classic { classic: Rc::new(atlas), unicode: None }
    }

    #[test]
    fn cell_width_from_m_glyph() {
        assert_eq!(console_cell_width(&font(), 16.0).unwrap(), 16.0);
        assert_eq!(console_cell_width(&font(), 8.0).unwrap(), 8.0);
    }

    #[test]
    fn metrics_automatic_scale() {
        let metrics = console_metrics(&font(), 1024.0, 768.0, 1.0, 0.0).unwrap();
        assert_eq!(metrics.scale, 2.0);
        assert_eq!(metrics.line_height, 16.0);
        assert_eq!(metrics.cell_width, 16.0);
        assert_eq!(metrics.columns, 62.0);
    }

    #[test]
    fn metrics_explicit_scale() {
        let metrics = console_metrics(&font(), 1600.0, 900.0, 2.0, 3.0).unwrap();
        assert_eq!(metrics.scale, 6.0);
        assert_eq!(metrics.line_height, 48.0);
    }

    #[test]
    fn glyph_metrics_fit() {
        assert_eq!(console_glyph_metrics(&font(), "M", 16.0, 16.0).unwrap(), (16.0, 0.0));
        assert_eq!(console_glyph_metrics(&font(), "", 16.0, 16.0).unwrap(), (16.0, 0.0));
    }
}

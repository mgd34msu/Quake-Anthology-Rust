// SPDX-License-Identifier: GPL-2.0-or-later
//! Splash screen scaling.
//! Port of `scaleCover` (`src/app/bootstrap/splash.ts`).

use quake_formats::png::PngImage;

/// Bilinear cover-fit scale of the title art into a width*height RGBA frame.
pub fn scale_cover(image: &PngImage, width: usize, height: usize) -> Vec<u8> {
    let mut out = vec![0u8; width * height * 4];
    let scale = (width as f64 / image.width as f64).max(height as f64 / image.height as f64);
    let source_width = width as f64 / scale;
    // Anchor vertical crops to the top so the title treatment is never cut.
    let origin_x = (image.width as f64 - source_width) / 2.0;
    let origin_y = 0.0;
    let max_x = image.width.saturating_sub(1) as i32;
    let max_y = image.height.saturating_sub(1) as i32;
    let pixel = |x: i32, y: i32, channel: usize| -> f64 {
        image
            .pixels
            .get((y as usize * image.width + x as usize) * 4 + channel)
            .copied()
            .unwrap_or(0) as f64
    };
    for y in 0..height {
        let source_y = origin_y + (y as f64 + 0.5) / scale - 0.5;
        let y0 = (source_y.floor() as i32).clamp(0, max_y);
        let y1 = (y0 + 1).min(max_y);
        let fy = (source_y - y0 as f64).clamp(0.0, 1.0);
        for x in 0..width {
            let source_x = origin_x + (x as f64 + 0.5) / scale - 0.5;
            let x0 = (source_x.floor() as i32).clamp(0, max_x);
            let x1 = (x0 + 1).min(max_x);
            let fx = (source_x - x0 as f64).clamp(0.0, 1.0);
            let target = (y * width + x) * 4;
            for channel in 0..3 {
                let top = pixel(x0, y0, channel) * (1.0 - fx) + pixel(x1, y0, channel) * fx;
                let bottom = pixel(x0, y1, channel) * (1.0 - fx) + pixel(x1, y1, channel) * fx;
                out[target + channel] = (top * (1.0 - fy) + bottom * fy).round() as u8;
            }
            out[target + 3] = 255;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: usize, height: usize, fill: u8) -> PngImage {
        PngImage {
            width,
            height,
            pixels: vec![fill; width * height * 4],
            bit_depth: 8,
            color_type: 6,
            gamma: None,
            srgb_intent: None,
            indexed: None,
        }
    }

    #[test]
    fn cover_scales() {
        let out = scale_cover(&image(4, 2, 200), 2, 2);
        assert_eq!(out.len(), 16);
        assert!(out.chunks_exact(4).all(|pixel| pixel == [200, 200, 200, 255]));
        // Source-to-target at the same aspect keeps every pixel.
        let out = scale_cover(&image(2, 2, 64), 2, 2);
        assert_eq!(out, vec![64, 64, 64, 255, 64, 64, 64, 255, 64, 64, 64, 255, 64, 64, 64, 255]);
        // Alpha is forced opaque regardless of the source.
        let mut source = image(1, 1, 0);
        source.pixels = vec![10, 20, 30, 40];
        let out = scale_cover(&source, 3, 3);
        assert_eq!(out.len(), 36);
        assert!(out.chunks_exact(4).all(|pixel| pixel[3] == 255));
        assert!(out.windows(4).any(|window| window == [10, 20, 30, 255]));
    }

    #[test]
    fn cover_blends() {
        // 2x1 black/white upscaled to 4x2: the middle pixels blend.
        let source = PngImage {
            width: 2,
            height: 1,
            pixels: vec![0, 0, 0, 0, 255, 255, 255, 255],
            bit_depth: 8,
            color_type: 6,
            gamma: None,
            srgb_intent: None,
            indexed: None,
        };
        let out = scale_cover(&source, 4, 2);
        let first_row: Vec<u8> = out.iter().step_by(4).take(4).copied().collect();
        assert_eq!(first_row, vec![0, 64, 191, 255]);
    }
}

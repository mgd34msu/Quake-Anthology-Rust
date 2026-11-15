// SPDX-License-Identifier: GPL-2.0-or-later
//! Screenshot capture kernels.
//! Pure core of `src/capture/index.ts`: levelshot averaging and
//! screenshot naming. Encoding and file writes stay host-side.

/// Levelshot image (128x128).
#[derive(Clone, Debug, PartialEq)]
pub struct Levelshot {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// Screenshot naming: directory, prefix, and digit count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenshotNaming {
    pub directory: String,
    pub prefix: String,
    pub digits: usize,
}

/// Quake 3 screenshot naming.
pub fn q3_screenshot_naming() -> ScreenshotNaming {
    ScreenshotNaming { directory: "screenshots".to_string(), prefix: "shot".to_string(), digits: 4 }
}

/// R_LevelShot: samples a 512x384 grid, averaging 12 samples per texel.
pub fn make_levelshot(width: usize, height: usize, pixels: &[u8], gamma: Option<&[u8]>) -> Result<Levelshot, String> {
    if width < 1 || height < 1 || pixels.len() != width * height * 4 {
        return Err("Renderer returned invalid RGBA frame dimensions".to_string());
    }
    if let Some(gamma) = gamma {
        if gamma.len() != 256 {
            return Err("Gamma table must contain 256 entries".to_string());
        }
    }
    fn f(value: f64) -> f64 {
        (value as f32) as f64
    }
    let x_scale = f(width as f64 / 512.0);
    let y_scale = f(height as f64 / 384.0);
    let mut out = vec![0u8; 128 * 128 * 4];
    for y in 0..128 {
        for x in 0..128 {
            let mut r = 0u32;
            let mut g = 0u32;
            let mut b = 0u32;
            for yy in 0..3 {
                for xx in 0..4 {
                    let sx = ((x * 4 + xx) as f64 * x_scale).trunc() as usize;
                    let sy = ((y * 3 + yy) as f64 * y_scale).trunc() as usize;
                    let sx = sx.min(width - 1);
                    let sy = sy.min(height - 1);
                    let offset = (sy * width + sx) * 4;
                    r += pixels[offset] as u32;
                    g += pixels[offset + 1] as u32;
                    b += pixels[offset + 2] as u32;
                }
            }
            let offset = (y * 128 + x) * 4;
            out[offset] = gamma.map(|gamma| gamma[(r / 12) as usize]).unwrap_or((r / 12) as u8);
            out[offset + 1] = gamma.map(|gamma| gamma[(g / 12) as usize]).unwrap_or((g / 12) as u8);
            out[offset + 2] = gamma.map(|gamma| gamma[(b / 12) as usize]).unwrap_or((b / 12) as u8);
            out[offset + 3] = 255;
        }
    }
    Ok(Levelshot { width: 128, height: 128, pixels: out })
}

/// First index to try for a format (per-format scan cursor).
pub fn screenshot_limit(digits: usize) -> usize {
    if digits >= 4 { 10usize.pow(digits as u32) } else { 1_000_000 }
}

/// Screenshot filename for an index.
pub fn screenshot_name(naming: &ScreenshotNaming, index: usize) -> String {
    format!("{}{:0>width$}", naming.prefix, index, width = naming.digits)
}


/// `ScreenshotFormat` in `capture/index.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenshotFormat {
    Tga,
    Png,
    Jpg,
}

/// `encodeScreenshot`: frame validation then format dispatch.
pub fn encode_screenshot(
    width: usize,
    height: usize,
    pixels: &[u8],
    format: ScreenshotFormat,
    quality: i32,
) -> Result<Vec<u8>, String> {
    if width < 1 || height < 1 || pixels.len() != width * height * 4 {
        return Err("Renderer returned invalid RGBA frame dimensions".to_string());
    }
    match format {
        ScreenshotFormat::Tga => crate::tga::encode_tga(width, height, pixels),
        ScreenshotFormat::Png => crate::png::encode_png(width, height, pixels),
        ScreenshotFormat::Jpg => crate::jpeg_encoder::encode_jpeg(
            &crate::jpeg::JpegImage {
                width,
                height,
                pixels: pixels.to_vec(),
            },
            quality,
            &crate::jpeg_encoder::JpegEncodingProfile::DiagnosticOwned,
        ),
    }
}

/// Joins a directory and name.
pub fn join_folder(directory: &str, name: &str) -> String {
    if directory.is_empty() { name.to_string() } else { format!("{directory}/{name}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levelsot_averages() {
        let pixels = vec![120u8, 60, 30, 255];
        let pixels: Vec<u8> = (0..16).flat_map(|_| [120u8, 60, 30, 255]).collect();
        let frame = make_levelshot(4, 4, &pixels, None).unwrap();
        assert_eq!(frame.width, 128);
        assert_eq!(frame.height, 128);
        assert_eq!(frame.pixels[0..4], [120, 60, 30, 255]);
        assert!(make_levelshot(0, 4, &[], None).is_err());
        assert!(make_levelshot(4, 4, &pixels, Some(&[])).is_err());
    }

    #[test]
    fn naming() {
        let naming = q3_screenshot_naming();
        assert_eq!(screenshot_name(&naming, 0), "shot0000");
        assert_eq!(screenshot_name(&naming, 9999), "shot9999");
        assert_eq!(screenshot_limit(4), 10000);
        assert_eq!(screenshot_limit(2), 1_000_000);
        assert_eq!(join_folder("", "a.tga"), "a.tga");
        assert_eq!(join_folder("screenshots", "a.png"), "screenshots/a.png");
    }

    #[test]
    fn encode_dispatch() {
        let pixels = vec![10u8, 20, 30, 255, 40, 50, 60, 255];
        let tga = encode_screenshot(2, 1, &pixels, ScreenshotFormat::Tga, 90).unwrap();
        assert!(tga.len() > 18);
        let png = encode_screenshot(2, 1, &pixels, ScreenshotFormat::Png, 90).unwrap();
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));
        let jpg = encode_screenshot(2, 1, &pixels, ScreenshotFormat::Jpg, 90).unwrap();
        assert!(jpg.starts_with(&[0xFF, 0xD8]));
        assert!(encode_screenshot(0, 1, &[], ScreenshotFormat::Tga, 90).is_err());
    }
}

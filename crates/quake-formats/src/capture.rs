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
    ScreenshotNaming {
        directory: "screenshots".to_string(),
        prefix: "shot".to_string(),
        digits: 4,
    }
}

/// R_LevelShot: samples a 512x384 grid, averaging 12 samples per texel.
pub fn make_levelshot(
    width: usize,
    height: usize,
    pixels: &[u8],
    gamma: Option<&[u8]>,
) -> Result<Levelshot, String> {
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
            out[offset] = gamma
                .map(|gamma| gamma[(r / 12) as usize])
                .unwrap_or((r / 12) as u8);
            out[offset + 1] = gamma
                .map(|gamma| gamma[(g / 12) as usize])
                .unwrap_or((g / 12) as u8);
            out[offset + 2] = gamma
                .map(|gamma| gamma[(b / 12) as usize])
                .unwrap_or((b / 12) as u8);
            out[offset + 3] = 255;
        }
    }
    Ok(Levelshot {
        width: 128,
        height: 128,
        pixels: out,
    })
}

/// First index to try for a format (per-format scan cursor).
pub fn screenshot_limit(digits: usize) -> usize {
    if digits >= 4 {
        10usize.pow(digits as u32)
    } else {
        1_000_000
    }
}

/// Screenshot filename for an index.
pub fn screenshot_name(naming: &ScreenshotNaming, index: usize) -> String {
    format!("{}{:0>width$}", naming.prefix, index, width = naming.digits)
}

/// `ScreenshotFormat` in `capture/index.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
    if directory.is_empty() {
        name.to_string()
    } else {
        format!("{directory}/{name}")
    }
}

// ---------------------------------------------------------------------------
// `FrameCapture` live layer (`src/capture/index.ts`): write queue
// plus file IO. The TS `writes` Promise chain serializes writes;
// here the queue is synchronous (one process, one capture), so
// `screenshot` / `levelshot` run in call order with the same
// per-format `nextShot` cursor and exclusive-create scan. Renderer
// readbacks stay caller-provided (host remainder); file writes go
// through `std::fs` (named/levelshot via atomic temp+rename,
// unnamed via exclusive create).
// ---------------------------------------------------------------------------

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// File extension per format (TS `ScreenshotFormat`).
pub fn screenshot_extension(format: ScreenshotFormat) -> &'static str {
    match format {
        ScreenshotFormat::Tga => "tga",
        ScreenshotFormat::Png => "png",
        ScreenshotFormat::Jpg => "jpg",
    }
}

/// Parses a `ScreenshotFormat` name; `None` is the TS default leg
/// (callers default to `png`).
pub fn parse_screenshot_format(text: &str) -> Option<ScreenshotFormat> {
    match text.to_ascii_lowercase().as_str() {
        "tga" => Some(ScreenshotFormat::Tga),
        "png" => Some(ScreenshotFormat::Png),
        "jpg" | "jpeg" => Some(ScreenshotFormat::Jpg),
        _ => None,
    }
}

/// `CaptureResult` in `capture/index.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct CaptureResult {
    pub path: String,
    pub width: usize,
    pub height: usize,
    pub byte_length: usize,
}

/// Contained path join (`settingsPath` in `core/files/atomic.ts`):
/// rejects absolute paths and `..` escapes below `root`.
pub fn settings_path(root: &str, relative: &str) -> Result<PathBuf, String> {
    let root = Path::new(root);
    let relative = Path::new(relative);
    if relative.is_absolute() {
        return Err("Screenshot path escapes the capture root".to_string());
    }
    for component in relative.components() {
        match component {
            std::path::Component::ParentDir => {
                return Err("Screenshot path escapes the capture root".to_string());
            }
            std::path::Component::Prefix(_) => {
                return Err("Screenshot path escapes the capture root".to_string());
            }
            _ => {}
        }
    }
    Ok(root.join(relative))
}

fn write_atomic_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|span| span.as_nanos() as u64)
        .unwrap_or(0)
        ^ (std::process::id() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let tmp = path.with_extension(format!(
        "tmp{:012x}",
        (nonce & 0xffff_ffff_ffff) % 1_000_000_000_000
    ));
    std::fs::write(&tmp, bytes)?;
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(error) => {
            let _ = std::fs::remove_file(&tmp);
            Err(error)
        }
    }
}

/// `FrameCapture` in `capture/index.ts`: per-format scan cursors
/// (`nextShot`), the `limit`, and the write-queue serialization.
/// Readbacks (`FrameReadback.readRgba`) stay caller-provided; the
/// methods below take an already-read frame.
pub struct FrameCapture {
    root: String,
    naming: ScreenshotNaming,
    next_shot: HashMap<ScreenshotFormat, usize>,
}

impl FrameCapture {
    pub fn new(root: String, naming: ScreenshotNaming) -> Self {
        Self {
            root,
            naming,
            next_shot: HashMap::new(),
        }
    }

    pub fn root(&self) -> &str {
        &self.root
    }

    pub fn naming(&self) -> &ScreenshotNaming {
        &self.naming
    }

    /// TS `get limit()`: `10^digits` for 4+ digits, else 1_000_000.
    pub fn limit(&self) -> usize {
        screenshot_limit(self.naming.digits)
    }

    /// Next unnamed index to try for `format` (scan cursor).
    pub fn next_index(&self, format: ScreenshotFormat) -> usize {
        self.next_shot.get(&format).copied().unwrap_or(0)
    }

    fn unnamed_relative(&self, format: ScreenshotFormat, index: usize) -> String {
        join_folder(
            &self.naming.directory,
            &format!(
                "{}.{}",
                screenshot_name(&self.naming, index),
                screenshot_extension(format)
            ),
        )
    }

    /// Unnamed screenshot path for `index` beneath the root.
    pub fn screenshot_path(
        &self,
        format: ScreenshotFormat,
        index: usize,
    ) -> Result<PathBuf, String> {
        settings_path(&self.root, &self.unnamed_relative(format, index))
    }

    /// Named screenshot path (`screenshot({name})`).
    pub fn named_path(&self, format: ScreenshotFormat, name: &str) -> Result<PathBuf, String> {
        settings_path(
            &self.root,
            &join_folder(
                &self.naming.directory,
                &format!("{name}.{}", screenshot_extension(format)),
            ),
        )
    }

    /// Levelshot path (`levelshots/{map}.tga`).
    pub fn levelshot_path(&self, map_name: &str) -> Result<PathBuf, String> {
        let map = map_name.strip_prefix("maps/").unwrap_or(map_name);
        let map = map.strip_suffix(".bsp").unwrap_or(map);
        settings_path(&self.root, &format!("levelshots/{map}.tga"))
    }

    /// `screenshot()`: encodes the frame and writes it, scanning
    /// for the first free unnamed name (updating the cursor on
    /// success) or writing the named path atomically.
    pub fn screenshot(
        &mut self,
        width: usize,
        height: usize,
        pixels: &[u8],
        format: ScreenshotFormat,
        name: Option<&str>,
        quality: i32,
    ) -> Result<CaptureResult, String> {
        let bytes = encode_screenshot(width, height, pixels, format, quality)?;
        if let Some(name) = name {
            let path = self.named_path(format, name)?;
            write_atomic_file(&path, &bytes).map_err(|error| error.to_string())?;
            return Ok(CaptureResult {
                path: path.to_string_lossy().into_owned(),
                width,
                height,
                byte_length: bytes.len(),
            });
        }
        let start = self.next_index(format);
        let limit = self.limit();
        for index in start..limit {
            let path = self.screenshot_path(format, index)?;
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            let mut file = match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(file) => file,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error.to_string()),
            };
            use std::io::Write as _;
            file.write_all(&bytes).map_err(|error| error.to_string())?;
            drop(file);
            self.next_shot.insert(format, index + 1);
            return Ok(CaptureResult {
                path: path.to_string_lossy().into_owned(),
                width,
                height,
                byte_length: bytes.len(),
            });
        }
        Err(format!(
            "No free screenshot filename after {}{}",
            self.naming.prefix,
            "9".repeat(self.naming.digits)
        ))
    }

    /// `levelshot()`: downsamples and writes `levelshots/{map}.tga`
    /// atomically.
    pub fn levelshot(
        &self,
        width: usize,
        height: usize,
        pixels: &[u8],
        map_name: &str,
        gamma: Option<&[u8]>,
    ) -> Result<CaptureResult, String> {
        let frame = make_levelshot(width, height, pixels, gamma)?;
        let bytes = crate::tga::encode_tga(frame.width, frame.height, &frame.pixels)?;
        let path = self.levelshot_path(map_name)?;
        write_atomic_file(&path, &bytes).map_err(|error| error.to_string())?;
        Ok(CaptureResult {
            path: path.to_string_lossy().into_owned(),
            width: frame.width,
            height: frame.height,
            byte_length: bytes.len(),
        })
    }
}

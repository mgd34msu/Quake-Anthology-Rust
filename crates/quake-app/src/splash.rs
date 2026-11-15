// SPDX-License-Identifier: GPL-2.0-or-later
//! Splash screen scaling and startup timing.
//! Port of `scaleCover`, the splash child lifecycle and `startupStamp`
//! (`src/app/bootstrap/splash.ts`, `src/app/bootstrap/startup-timing.ts`).
//! SDL window presentation lives in the platform crate; this module
//! owns the headless contracts (child args, ready/tick/quit protocol,
//! close handle) and the phase timer.

use std::time::Instant;

use quake_formats::png::PngImage;

/// Opt-in startup phase timing env (`startup-timing.ts`).
pub const STARTUP_TIMING_ENV: &str = "QTS_STARTUP_TIMING";

/// Timing enabled when the env var is present (`QTS_STARTUP_TIMING=1`).
pub fn startup_timing_enabled() -> bool {
    std::env::var_os(STARTUP_TIMING_ENV).is_some()
}

/// Stamp line: `[startup] {label}: +{d}ms (total {t}ms)`.
pub fn startup_stamp(label: &str, delta_ms: f64, total_ms: f64) -> String {
    format!("[startup] {label}: +{delta_ms:.0}ms (total {total_ms:.0}ms)")
}

/// Stateful phase timer mirroring `startupStamp`: each call reports the
/// delta since the last stamp and the total since construction, when the
/// env opt-in is set. Without the env var, `stamp` is a no-op.
pub struct StartupTimer {
    enabled: bool,
    started: Instant,
    last: Instant,
}

impl StartupTimer {
    pub fn new() -> Self {
        Self::new_with_enabled(startup_timing_enabled())
    }

    pub fn new_with_enabled(enabled: bool) -> Self {
        let now = Instant::now();
        Self {
            enabled,
            started: now,
            last: now,
        }
    }

    /// Record a phase and return the stamp line, or `None` when disabled.
    pub fn stamp(&mut self, label: &str) -> Option<String> {
        if !self.enabled {
            return None;
        }
        let now = Instant::now();
        let delta_ms = now.duration_since(self.last).as_secs_f64() * 1000.0;
        let total_ms = now.duration_since(self.started).as_secs_f64() * 1000.0;
        self.last = now;
        Some(startup_stamp(label, delta_ms, total_ms))
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }
}

impl Default for StartupTimer {
    fn default() -> Self {
        Self::new()
    }
}

/// Splash child window size (`--splash-child <width> <height>` in `main.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplashSpec {
    pub width: usize,
    pub height: usize,
}

/// Parse `--splash-child` args; width/height must be positive integers.
pub fn parse_splash_child_args(argv: &[String]) -> Result<SplashSpec, String> {
    if argv.first().map(|value| value.as_str()) != Some("--splash-child") {
        return Err("Expected --splash-child".to_string());
    }
    let width: usize = argv
        .get(1)
        .map(|value| value.parse::<usize>())
        .transpose()
        .map_err(|_| "Invalid splash width".to_string())?
        .ok_or_else(|| "Invalid splash width".to_string())?;
    let height: usize = argv
        .get(2)
        .map(|value| value.parse::<usize>())
        .transpose()
        .map_err(|_| "Invalid splash height".to_string())?
        .ok_or_else(|| "Invalid splash height".to_string())?;
    if width == 0 || height == 0 {
        return Err("Splash dimensions must be positive".to_string());
    }
    Ok(SplashSpec { width, height })
}

/// Minimal window events the splash pump inspects (`event.kind === "quit"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplashEvent {
    Quit,
    Other,
}

/// Headless model of `runSplashChild` in `splash.ts`: presents once,
/// reports `ready`, ticks, and exits on parent EOF or a quit event.
pub struct SplashChild {
    spec: SplashSpec,
    ticks: usize,
    parent_gone: bool,
}

impl SplashChild {
    pub fn new(spec: SplashSpec) -> Self {
        Self {
            spec,
            ticks: 0,
            parent_gone: false,
        }
    }

    pub fn spec(&self) -> SplashSpec {
        self.spec
    }

    /// Parent closed the stdin pipe (including parent death).
    pub fn on_parent_eof(&mut self) {
        self.parent_gone = true;
    }

    pub fn is_parent_gone(&self) -> bool {
        self.parent_gone
    }

    /// First presented frame marker (`process.stdout.write("ready\n")`).
    pub fn present_ready(&self) -> &'static str {
        "ready\n"
    }

    /// Tick marker (`tick {now}` every 30 polls); `now_ms` is `Date.now()`.
    pub fn tick_line(&mut self, now_ms: u64) -> Option<String> {
        self.ticks += 1;
        if self.ticks % 30 == 0 {
            Some(format!("tick {now_ms}\n"))
        } else {
            None
        }
    }

    /// Whether the pump should exit for this batch of events.
    pub fn should_exit(&self, events: &[SplashEvent]) -> bool {
        self.parent_gone || events.iter().any(|event| *event == SplashEvent::Quit)
    }
}

/// Child spawn command (`openSplash` in `splash.ts`): compiled executables
/// spawn `[exec, --splash-child, w, h]`, development runs add the entry file.
pub fn splash_child_command(
    exec_path: &str,
    main_path: &str,
    compiled: bool,
    spec: SplashSpec,
) -> Vec<String> {
    if compiled {
        vec![
            exec_path.to_string(),
            "--splash-child".to_string(),
            spec.width.to_string(),
            spec.height.to_string(),
        ]
    } else {
        vec![
            exec_path.to_string(),
            main_path.to_string(),
            "--splash-child".to_string(),
            spec.width.to_string(),
            spec.height.to_string(),
        ]
    }
}

/// `QTS_SPLASH_CHILD` guard: a splash child never spawns its own splash.
pub fn is_splash_child() -> bool {
    std::env::var_os("QTS_SPLASH_CHILD").is_some()
}

/// Parent-side splash handle (`SplashScreen` in `splash.ts`): `close` is
/// idempotent; the 300 ms kill escalation runs at the host.
pub struct SplashScreenHandle {
    closed: bool,
}

impl SplashScreenHandle {
    pub fn new() -> Self {
        Self { closed: false }
    }

    pub fn close(&mut self) {
        self.closed = true;
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }
}

impl Default for SplashScreenHandle {
    fn default() -> Self {
        Self::new()
    }
}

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

    #[test]
    fn timing_stamps_gated_by_env() {
        assert_eq!(STARTUP_TIMING_ENV, "QTS_STARTUP_TIMING");
        assert_eq!(startup_stamp("init", 12.4, 100.0), "[startup] init: +12ms (total 100ms)");
        let mut timer = StartupTimer::new_with_enabled(false);
        assert_eq!(timer.stamp("splash"), None);
        let mut timer = StartupTimer::new_with_enabled(true);
        let line = timer.stamp("splash").unwrap();
        assert!(line.starts_with("[startup] splash: +"));
        assert!(line.contains("total"));
    }

    #[test]
    fn splash_child_protocol() {
        let argv = vec![
            "--splash-child".to_string(),
            "960".to_string(),
            "600".to_string(),
        ];
        let spec = parse_splash_child_args(&argv).unwrap();
        assert_eq!(spec, SplashSpec { width: 960, height: 600 });
        assert!(parse_splash_child_args(&vec!["--splash-child".to_string()]).is_err());
        assert!(parse_splash_child_args(&vec!["--splash-child".to_string(), "0".to_string(), "600".to_string()]).is_err());
        let mut child = SplashChild::new(spec);
        assert_eq!(child.present_ready(), "ready\n");
        for tick in 1..30 {
            assert_eq!(child.tick_line(1000), None, "tick {tick}");
        }
        assert_eq!(child.tick_line(1000), Some("tick 1000\n".to_string()));
        assert!(!child.should_exit(&[SplashEvent::Other]));
        assert!(child.should_exit(&[SplashEvent::Quit]));
        child.on_parent_eof();
        assert!(child.should_exit(&[]));
        let command = splash_child_command("exec", "main.ts", true, spec);
        assert_eq!(command[1], "--splash-child");
        let command = splash_child_command("exec", "main.ts", false, spec);
        assert_eq!(command[2], "--splash-child");
        let mut handle = SplashScreenHandle::new();
        handle.close();
        handle.close();
        assert!(handle.is_closed());
    }
}

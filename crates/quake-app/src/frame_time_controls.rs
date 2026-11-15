// SPDX-License-Identifier: GPL-2.0-or-later
//! Frame time controls.
//! Port of `src/app/bootstrap/frame-time.ts` (`minimumFrameMilliseconds`,
//! `sourceFrameMilliseconds`).

/// Frame time control values.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameTimeControls {
    pub timescale: f64,
    pub fixedtime: f64,
    pub host_framerate: f64,
    pub camera_mode: f64,
}

/// Minimum frame milliseconds for a dialect and host type.
///
/// Non-Q1 dialects (or missing cvars) use 4 ms; Q1 uses the dedicated
/// ticrate or 1000/72.
pub fn minimum_frame_milliseconds(dialect: &str, ticrate: Option<f64>, dedicated: bool) -> f64 {
    if !dialect.starts_with("q1") {
        return 4.0;
    }
    let ticrate = ticrate.unwrap_or(0.05);
    if dedicated && ticrate.is_finite() && ticrate > 0.0 {
        ticrate * 1000.0
    } else {
        1000.0 / 72.0
    }
}

/// Transform a raw frame delta into source frame milliseconds.
///
/// Validation mirrors the source: raw must be finite and nonnegative, and
/// all controls must be finite.
pub fn source_frame_milliseconds(
    dialect: &str,
    raw_milliseconds: f64,
    controls: &FrameTimeControls,
    dedicated: bool,
    local_server: bool,
) -> Result<f64, String> {
    if !raw_milliseconds.is_finite() || raw_milliseconds < 0.0 {
        return Err("Frame milliseconds must be finite and nonnegative".to_string());
    }
    let controls_finite = [controls.timescale, controls.fixedtime, controls.host_framerate, controls.camera_mode]
        .iter()
        .all(|v| v.is_finite());
    if !controls_finite {
        return Err("Frame time controls must be finite".to_string());
    }
    if dialect == "q1-netquake" || dialect == "q1-quakeworld" {
        if controls.host_framerate > 0.0 {
            return Ok(controls.host_framerate * 1000.0);
        }
        let scaled = if controls.timescale == 0.0 {
            raw_milliseconds
        } else {
            raw_milliseconds * controls.timescale
        };
        return Ok(scaled.clamp(1.0, 100.0));
    }
    if dialect == "q2-classic" || dialect == "q2-rerelease" {
        if controls.fixedtime != 0.0 {
            return Ok(controls.fixedtime);
        }
        let scaled = if controls.timescale == 0.0 {
            raw_milliseconds
        } else {
            (raw_milliseconds * controls.timescale).max(1.0)
        };
        // sv_main never lets the server fall more than one tic behind.
        return Ok(scaled.min(if dedicated || !local_server { 5000.0 } else { 200.0 }));
    }
    let mut milliseconds = raw_milliseconds.trunc();
    let scale = (controls.timescale as f32) as f64;
    let fixedtime = controls.fixedtime.trunc();
    let camera_mode = controls.camera_mode.trunc();
    if fixedtime != 0.0 {
        milliseconds = fixedtime;
    } else if scale != 0.0 || camera_mode != 0.0 {
        let product = ((milliseconds as f32 * scale as f32) as f32) as f64;
        milliseconds = if !product.is_finite() || product < -2147483648.0 || product >= 2147483648.0 {
            0.0
        } else {
            product.trunc() + 0.0
        };
    }
    if milliseconds < 1.0 && scale != 0.0 {
        milliseconds = 1.0;
    }
    Ok(milliseconds.min(if dedicated || !local_server { 5000.0 } else { 200.0 }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controls(timescale: f64) -> FrameTimeControls {
        FrameTimeControls {
            timescale,
            fixedtime: 0.0,
            host_framerate: 0.0,
            camera_mode: 0.0,
        }
    }

    #[test]
    fn minimum_frame_non_q1_is_four() {
        assert_eq!(minimum_frame_milliseconds("q3", None, true), 4.0);
        assert_eq!(minimum_frame_milliseconds("q2-classic", None, false), 4.0);
    }

    #[test]
    fn minimum_frame_q1_dedicated_uses_ticrate() {
        assert_eq!(minimum_frame_milliseconds("q1-netquake", Some(0.05), true), 50.0);
    }

    #[test]
    fn minimum_frame_q1_non_dedicated_uses_72hz() {
        assert_eq!(minimum_frame_milliseconds("q1-quakeworld", Some(0.05), false), 1000.0 / 72.0);
    }

    #[test]
    fn q1_host_framerate_override() {
        let mut c = controls(1.0);
        c.host_framerate = 0.014;
        assert_eq!(source_frame_milliseconds("q1-netquake", 16.0, &c, false, true).unwrap(), 14.0);
    }

    #[test]
    fn q1_scales_and_clamps() {
        assert_eq!(source_frame_milliseconds("q1-netquake", 16.0, &controls(2.0), false, true).unwrap(), 32.0);
        assert_eq!(source_frame_milliseconds("q1-netquake", 1000.0, &controls(1.0), false, true).unwrap(), 100.0);
    }

    #[test]
    fn q2_fixedtime_wins() {
        let mut c = controls(1.0);
        c.fixedtime = 8.0;
        assert_eq!(source_frame_milliseconds("q2-rerelease", 16.0, &c, false, true).unwrap(), 8.0);
    }

    #[test]
    fn q3_truncates_and_caps() {
        assert_eq!(source_frame_milliseconds("q3", 10000.9, &controls(0.0), false, true).unwrap(), 200.0);
        assert_eq!(source_frame_milliseconds("q3", 16.9, &controls(0.0), false, true).unwrap(), 16.0);
        assert_eq!(source_frame_milliseconds("q3", 10000.0, &controls(0.0), true, false).unwrap(), 5000.0);
    }

    #[test]
    fn rejects_bad_input() {
        assert!(source_frame_milliseconds("q3", -1.0, &controls(1.0), false, true).is_err());
        assert!(source_frame_milliseconds("q3", f64::NAN, &controls(1.0), false, true).is_err());
        let mut c = controls(f64::INFINITY);
        assert!(source_frame_milliseconds("q3", 16.0, &c, false, true).is_err());
        c.timescale = 1.0;
    }
}

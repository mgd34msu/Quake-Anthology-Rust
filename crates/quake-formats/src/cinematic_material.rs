// SPDX-License-Identifier: GPL-2.0-or-later
//! Cinematic material binding.
//! Pure core of `src/media/types.ts` (`CinematicTarget`, `readCinematicFrame`)
//! plus the format aspect helpers. Material and mixer wiring stays
//! host-side.

/// Cinematic target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CinematicTarget {
    Seat(String),
    Material(String),
}

/// Cinematic frame for checkpoints.
#[derive(Clone, Debug, PartialEq)]
pub struct CinematicFrame {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub index: i64,
    pub loop_index: i64,
    pub source_time: f64,
    pub time: f64,
}

/// Copies a frame with detached pixels.
pub fn copy_cinematic_frame(frame: Option<&CinematicFrame>) -> Option<CinematicFrame> {
    frame.cloned()
}

fn finite(value: f64) -> Result<f64, String> {
    if !value.is_finite() {
        return Err("Cinematic timestamps must be finite".to_string());
    }
    Ok(value)
}

/// Validates readCinematicFrame payload shape: dimensions must match pixels.
pub fn validate_cinematic_frame(frame: &CinematicFrame) -> Result<(), String> {
    if frame.width as u64 * frame.height as u64 * 4 != frame.rgba.len() as u64 {
        return Err("Frame dimensions differ from pixels".to_string());
    }
    if frame.width < 1 || frame.height < 1 {
        return Err("Frame dimensions differ from pixels".to_string());
    }
    finite(frame.source_time)?;
    finite(frame.time)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_validation() {
        let frame = CinematicFrame { rgba: vec![0u8; 4], width: 1, height: 1, index: 0, loop_index: 0, source_time: 0.0, time: 0.0 };
        assert!(validate_cinematic_frame(&frame).is_ok());
        let bad = CinematicFrame { rgba: vec![0u8; 4], width: 2, height: 1, ..frame.clone() };
        assert!(validate_cinematic_frame(&bad).is_err());
        assert_eq!(copy_cinematic_frame(None), None);
    }

    #[test]
    fn targets() {
        assert_eq!(CinematicTarget::Seat("blue".to_string()), CinematicTarget::Seat("blue".to_string()));
        assert_ne!(CinematicTarget::Seat("blue".to_string()), CinematicTarget::Material("blue".to_string()));
    }
}

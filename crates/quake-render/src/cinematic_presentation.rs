// SPDX-License-Identifier: GPL-2.0-or-later
//! Cinematic presentation.
//! Pure core of `src/media/presentation.ts`: movie dimension probes and
//! the SCR_AdjustFrom640 pixel clamp.

use quake_formats::roq_decoder::{RoqChunkEvent, RoqDecoder};
use quake_formats::roq_stream::EndPolicy;

/// CIN dimensions from a movie header.
pub fn cin_dimensions(data: &[u8]) -> Result<(u32, u32), String> {
    if data.len() < 8 {
        return Err("Truncated CIN header".to_string());
    }
    let width = i32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    let height = i32::from_le_bytes([data[4], data[5], data[6], data[7]]);
    if width <= 0 || height <= 0 || width as i64 * height as i64 > 0x1000000 {
        return Err("Invalid CIN dimensions".to_string());
    }
    Ok((width as u32, height as u32))
}

/// RoQ dimensions from the first info chunk.
pub fn roq_dimensions(data: Vec<u8>) -> Result<(u16, u16), String> {
    let mut decoder = RoqDecoder::from_bytes(data, EndPolicy::CinematicLookahead, true)?;
    loop {
        match decoder.next_chunk()? {
            RoqChunkEvent::Info { width, height } => return Ok((width, height)),
            RoqChunkEvent::End => return Err("Cinematic contains no video info".to_string()),
            _ => {}
        }
    }
}

/// SCR_AdjustFrom640: stretches rect units within the viewport.
pub fn cinematic_pixel_rect(rect: (f64, f64, f64, f64), viewport: (f64, f64, f64, f64)) -> (i64, i64, i64, i64) {
    fn f(value: f64) -> f64 {
        (value as f32) as f64
    }
    let x_scale = f(viewport.2 / 640.0);
    let y_scale = f(viewport.3 / 480.0);
    (
        (viewport.0 + f(f(rect.0) * x_scale).trunc()) as i64,
        (viewport.1 + f(f(rect.1) * y_scale).trunc()) as i64,
        f(f(rect.2) * x_scale).trunc() as i64,
        f(f(rect.3) * y_scale).trunc() as i64,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cin_dimensions_check() {
        let mut data = vec![0u8; 8];
        data[0..4].copy_from_slice(&320i32.to_le_bytes());
        data[4..8].copy_from_slice(&240i32.to_le_bytes());
        assert_eq!(cin_dimensions(&data).unwrap(), (320, 240));
        assert!(cin_dimensions(&[0u8; 4]).is_err());
        let mut data = vec![0u8; 8];
        data[0..4].copy_from_slice(&(-1i32).to_le_bytes());
        assert!(cin_dimensions(&data).is_err());
    }

    #[test]
    fn pixel_rect_scales() {
        assert_eq!(cinematic_pixel_rect((320.0, 240.0, 320.0, 240.0), (0.0, 0.0, 1280.0, 960.0)), (640, 480, 640, 480));
        assert_eq!(cinematic_pixel_rect((10.0, 10.0, 100.0, 50.0), (5.0, 7.0, 640.0, 480.0)), (15, 17, 100, 50));
    }
}

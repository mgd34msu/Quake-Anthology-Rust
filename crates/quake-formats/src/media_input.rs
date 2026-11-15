// SPDX-License-Identifier: GPL-2.0-or-later
//! Media inputs and still cinematics.
//! Pure core of `src/media/source.ts` (`mediaBytes`) and
//! `src/media/still.ts` (`cinematicPcx`).

use crate::cin::cin_rgba;
use crate::indexed::decode_pcx;

/// In-memory media input.
pub struct MediaInput {
    data: Vec<u8>,
    closed: bool,
}

impl MediaInput {
    /// New input over bytes.
    pub fn from_bytes(data: Vec<u8>) -> Self {
        MediaInput { data, closed: false }
    }

    /// Input byte length.
    pub fn byte_length(&self) -> usize {
        self.data.len()
    }

    /// Reads at an offset into the destination; returns bytes copied.
    pub fn read_at(&mut self, offset: usize, destination: &mut [u8]) -> Result<usize, String> {
        if self.closed {
            return Err("Media input is closed".to_string());
        }
        let end = (offset + destination.len()).min(self.data.len());
        let part = self.data.get(offset..end).unwrap_or(&[]);
        destination[..part.len()].copy_from_slice(part);
        Ok(part.len())
    }

    /// Closes the input.
    pub fn close(&mut self) {
        self.closed = true;
    }
}


/// `CinematicFormat` in `media/playback.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CinematicFormat {
    Roq,
    Cin,
    Ogv,
}

/// Cinematic source.
#[derive(Clone, Debug)]
pub struct CinematicSource {
    pub format: CinematicFormat,
    pub source: String,
    pub bytes: Vec<u8>,
}

/// `cinematicBytes`.
pub fn cinematic_bytes(format: CinematicFormat, bytes: Vec<u8>, source: &str) -> CinematicSource {
    CinematicSource {
        format,
        source: source.to_string(),
        bytes,
    }
}

/// `cinematicDimensions` for the `image` and `cin` kinds (ogv/roq need
/// decoders, which stay host-side).
pub fn cinematic_dimensions(source: &CinematicSource, image_dimensions: Option<(i64, i64)>) -> Result<(i64, i64), String> {
    if let Some(dimensions) = image_dimensions {
        return Ok(dimensions);
    }
    if source.format == CinematicFormat::Cin {
        if source.bytes.len() < 8 {
            return Err("Invalid CIN dimensions".to_string());
        }
        let width = i32::from_le_bytes(source.bytes[0..4].try_into().unwrap()) as i64;
        let height = i32::from_le_bytes(source.bytes[4..8].try_into().unwrap()) as i64;
        if width <= 0 || height <= 0 || width * height > 0x10_0000 {
            return Err("Invalid CIN dimensions".to_string());
        }
        return Ok((width, height));
    }
    Err(format!("Cinematic contains no video info: {}", source.source))
}

/// Cinematic still image.
#[derive(Clone, Debug)]
pub struct CinematicStill {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// Decodes a PCX still into a cinematic still.
pub fn cinematic_pcx(bytes: &[u8], source: &str) -> Result<CinematicStill, String> {
    let image = decode_pcx(bytes, source).map_err(|error| error.to_string())?;
    let palette = image.palette.ok_or("A cinematic PCX needs its own palette".to_string())?;
    let rgba = cin_rgba(&image.indices, &palette)?;
    Ok(CinematicStill { width: image.width, height: image.height, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_at_bounds() {
        let mut input = MediaInput::from_bytes(vec![1, 2, 3]);
        let mut dest = [0u8; 4];
        assert_eq!(input.read_at(0, &mut dest).unwrap(), 3);
        assert_eq!(input.read_at(5, &mut dest).unwrap(), 0);
        input.close();
        assert!(input.read_at(0, &mut dest).is_err());
    }

    #[test]
    fn pcx_requires_palette() {
        let encoded = crate::indexed::encode_pcx(&crate::indexed::IndexedImage { width: 1, height: 1, indices: vec![4] }, &[0u8; 768]).unwrap();
        let still = cinematic_pcx(&encoded, "<test>").unwrap();
        assert_eq!(still.width, 1);
        assert_eq!(still.rgba.len(), 4);
        assert!(cinematic_pcx(&[0u8; 4], "<test>").is_err());
    }

    #[test]
    fn dimensions() {
        let text = cinematic_bytes(CinematicFormat::Cin, vec![0; 8], "<src>");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&320i32.to_le_bytes());
        bytes.extend_from_slice(&200i32.to_le_bytes());
        assert_eq!(cinematic_dimensions(&text, None), Err("Invalid CIN dimensions".to_string()));
        let source = cinematic_bytes(CinematicFormat::Cin, bytes, "<src>");
        assert_eq!(cinematic_dimensions(&source, None).unwrap(), (320, 200));
        assert_eq!(cinematic_dimensions(&source, Some((1, 1))).unwrap(), (1, 1));
        let roq = cinematic_bytes(CinematicFormat::Roq, vec![0; 8], "<c>");
        assert!(cinematic_dimensions(&roq, None).is_err());
    }
}

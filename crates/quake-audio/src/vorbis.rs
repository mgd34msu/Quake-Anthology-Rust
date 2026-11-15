// SPDX-License-Identifier: GPL-2.0-or-later
//! Vorbis header stub.
//! Port of the Vorbis stub in `src/audio/` music streams.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VorbisHeader {
    pub channels: u8,
    pub sample_rate: u32,
}

pub fn parse_vorbis_header(bytes: &[u8]) -> Result<VorbisHeader, String> {
    if bytes.len() < 30 || bytes.get(0..4) != Some(b"OggS".as_slice()) {
        return Err("Not an Ogg stream".to_string());
    }
    if bytes.get(14..21) != Some(b"vorbis\0".as_slice()) {
        // Real streams are identified later; this stub requires the codec marker.
        return Err("Not a Vorbis stream".to_string());
    }
    Ok(VorbisHeader {
        channels: 2,
        sample_rate: 44100,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_vorbis() {
        assert!(parse_vorbis_header(b"junk").is_err());
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! CIN decoding.
//! Pure core of `src/media/cin.ts`: order-1 Huffman frames, palette,
//! and 14 fps sample ranges. Checkpoints stay deferred.

/// CIN audio format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CinAudioFormat {
    pub sample_rate: i32,
    pub channels: u32,
    pub sample_bytes: u32,
}

/// Decoded audio block.
#[derive(Clone, Debug)]
pub struct CinAudio {
    pub samples: CinSamples,
    pub channels: u32,
    pub sample_rate: i32,
    pub source_sample: i64,
}

/// Audio samples: raw bytes or signed words.
#[derive(Clone, Debug)]
pub enum CinSamples {
    Bytes(Vec<u8>),
    Words(Vec<i16>),
}

/// Decoded frame or end.
#[derive(Clone, Debug)]
pub enum CinFrame {
    Frame { index: i64, time: f64, pixels: Vec<u8>, palette: Vec<u8>, audio: Option<CinAudio> },
    End,
}

/// Sample range for a frame: C integer division of rates over 14.
pub fn cin_sample_range(frame: i64, sample_rate: i64) -> Result<(i64, i64), String> {
    if frame < 0 || sample_rate < 0 || frame.checked_add(1).and_then(|next| next.checked_mul(sample_rate)).is_none() {
        return Err("Invalid CIN sample position".to_string());
    }
    Ok(((frame * sample_rate) / 14, ((frame + 1) * sample_rate) / 14))
}

/// Order-1 Huffman tree over 256 byte contexts.
pub struct CinHuffman {
    nodes: Vec<i32>,
    roots: [i32; 256],
}

impl CinHuffman {
    /// Builds the tree from 65536 counts.
    pub fn from_counts(counts: &[u8]) -> Result<Self, String> {
        if counts.len() != 65536 {
            return Err("CIN requires 65536 Huffman counts".to_string());
        }
        let mut nodes = vec![0i32; 256 * 256 * 2];
        let mut roots = [0i32; 256];
        let mut weights = vec![0i32; 512];
        let mut used = vec![0u8; 512];
        for context in 0..256 {
            weights.fill(0);
            used.fill(0);
            weights[..256].copy_from_slice(&counts[context * 256..(context + 1) * 256].iter().map(|item| *item as i32).collect::<Vec<_>>());
            let mut count = 256usize;
            while count != 511 {
                let left = smallest(&weights[..count], &mut used[..count]);
                if left < 0 {
                    break;
                }
                let right = smallest(&weights[..count], &mut used[..count]);
                if right < 0 {
                    break;
                }
                let offset = context * 512 + (count - 256) * 2;
                nodes[offset] = left;
                nodes[offset + 1] = right;
                weights[count] = weights[left as usize] + weights[right as usize];
                count += 1;
            }
            roots[context] = count as i32 - 1;
        }
        Ok(CinHuffman { nodes, roots })
    }

    /// Decodes a compressed frame.
    pub fn decode(&self, compressed: &[u8], expected_pixels: usize) -> Result<Vec<u8>, String> {
        if compressed.len() < 4 {
            return Err("Truncated CIN frame".to_string());
        }
        let count = i32::from_le_bytes([compressed[0], compressed[1], compressed[2], compressed[3]]);
        if count as usize != expected_pixels {
            return Err(format!("CIN frame has {count} pixels, expected {expected_pixels}"));
        }
        let mut output = vec![0u8; count as usize];
        let mut context = 0usize;
        let mut value = 0u32;
        let mut bits = 0usize;
        let mut offset = 4usize;
        for index in 0..count as usize {
            let mut node = self.roots[context] as i32;
            if node < 0 {
                return Err("Invalid CIN Huffman context".to_string());
            }
            while node >= 256 {
                if bits == 0 {
                    value = *compressed.get(offset).ok_or("Truncated CIN frame")? as u32;
                    offset += 1;
                    bits = 8;
                }
                let child = self.nodes[context * 512 + (node as usize - 256) * 2 + (value & 1) as usize];
                if child < 0 || child >= node {
                    return Err("Invalid CIN Huffman branch".to_string());
                }
                node = child;
                value >>= 1;
                bits -= 1;
            }
            output[index] = node as u8;
            context = node as usize;
        }
        Ok(output)
    }
}

fn smallest(weights: &[i32], used: &mut [u8]) -> i32 {
    let mut best = 99999999;
    let mut selected = -1;
    for index in 0..weights.len() {
        let weight = weights[index];
        if used[index] == 0 && weight != 0 && weight < best {
            best = weight;
            selected = index as i32;
        }
    }
    if selected != -1 {
        used[selected as usize] = 1;
    }
    selected
}

/// CIN decoder over in-memory bytes.
pub struct CinDecoder {
    data: Vec<u8>,
    pub width: i32,
    pub height: i32,
    pub audio_format: Option<CinAudioFormat>,
    huffman: CinHuffman,
    colors: Vec<u8>,
    offset: usize,
    frame_index: i64,
    ended: bool,
    closed: bool,
}

impl CinDecoder {
    /// New decoder over bytes.
    pub fn from_bytes(data: Vec<u8>) -> Result<Self, String> {
        if data.len() < 20 {
            return Err("Truncated CIN header".to_string());
        }
        let read = |offset: usize| -> Result<i32, String> {
            let bytes = data.get(offset..offset + 4).ok_or("Truncated CIN header")?;
            Ok(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        };
        let width = read(0)?;
        let height = read(4)?;
        let sample_rate = read(8)?;
        let sample_bytes = read(12)?;
        let channels = read(16)?;
        if width <= 0 || height <= 0 || width as i64 * height as i64 > 0x1000000 {
            return Err("Invalid CIN dimensions".to_string());
        }
        let audio_format = if sample_rate == 0 && sample_bytes == 0 && channels == 0 {
            None
        } else if sample_rate > 0 && (sample_bytes == 1 || sample_bytes == 2) && (channels == 1 || channels == 2) {
            Some(CinAudioFormat { sample_rate, channels: channels as u32, sample_bytes: sample_bytes as u32 })
        } else {
            return Err("Invalid CIN audio format".to_string());
        };
        let huffman = CinHuffman::from_counts(&data[20..65556.min(data.len())])?;
        Ok(CinDecoder { data, width, height, audio_format, huffman, colors: vec![0u8; 768], offset: 20 + 65536, frame_index: 0, ended: false, closed: false })
    }

    /// Palette snapshot.
    pub fn palette(&self) -> Vec<u8> {
        self.colors.clone()
    }

    /// Next frame index.
    pub fn next_frame_index(&self) -> i64 {
        self.frame_index
    }

    /// Rewinds to the first frame.
    pub fn rewind(&mut self) {
        self.offset = 20 + 65536;
        self.frame_index = 0;
        self.ended = false;
        self.colors.fill(0);
    }

    /// Closes the decoder.
    pub fn close(&mut self) {
        self.closed = true;
    }

    /// Next frame or end.
    pub fn next(&mut self) -> Result<CinFrame, String> {
        if self.closed {
            return Err("CIN decoder is closed".to_string());
        }
        if self.ended {
            return Ok(CinFrame::End);
        }
        if matches!(self.command()?, 2) {
            self.ended = true;
            return Ok(CinFrame::End);
        }
        if matches!(self.command()?, 1) {
            let colors = self.read(768)?;
            self.colors.copy_from_slice(&colors);
        }
        let size = self.read_i32()?;
        if size < 4 || size > 0x20000 {
            return Err("Bad CIN compressed frame size".to_string());
        }
        let compressed = self.read(size as usize)?;
        let mut audio = None;
        if let Some(format) = self.audio_format {
            let (start, end) = cin_sample_range(self.frame_index, format.sample_rate as i64)?;
            let bytes = self.read((end - start) as usize * format.sample_bytes as usize * format.channels as usize)?;
            let samples = if format.sample_bytes == 2 {
                let mut words = Vec::with_capacity(bytes.len() / 2);
                for index in (0..bytes.len()).step_by(2) {
                    words.push(i16::from_le_bytes([bytes[index], bytes[index + 1]]));
                }
                CinSamples::Words(words)
            } else {
                CinSamples::Bytes(bytes)
            };
            audio = Some(CinAudio { samples, channels: format.channels, sample_rate: format.sample_rate, source_sample: start });
        }
        let pixels = self.huffman.decode(&compressed, (self.width * self.height) as usize)?;
        let index = self.frame_index;
        self.frame_index += 1;
        Ok(CinFrame::Frame { index, time: index as f64 * 1000.0 / 14.0, pixels, palette: self.palette(), audio })
    }

    fn command(&mut self) -> Result<i32, String> {
        self.read_i32()
    }

    fn read_i32(&mut self) -> Result<i32, String> {
        let bytes = self.read(4)?;
        Ok(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn read(&mut self, length: usize) -> Result<Vec<u8>, String> {
        let bytes = self.data.get(self.offset..self.offset + length).ok_or("Truncated CIN data")?.to_vec();
        self.offset += length;
        Ok(bytes)
    }
}

/// Palette lookup to RGBA.
pub fn cin_rgba(pixels: &[u8], palette: &[u8]) -> Result<Vec<u8>, String> {
    if palette.len() != 768 {
        return Err("CIN palette requires 256 RGB colors".to_string());
    }
    let mut rgba = Vec::with_capacity(pixels.len() * 4);
    for pixel in pixels {
        rgba.extend_from_slice(&palette[*pixel as usize * 3..*pixel as usize * 3 + 3]);
        rgba.push(255);
    }
    Ok(rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_range() {
        assert_eq!(cin_sample_range(0, 44100).unwrap(), (0, 3150));
        assert_eq!(cin_sample_range(13, 44100).unwrap(), (40950, 44100));
        assert!(cin_sample_range(-1, 44100).is_err());
    }

    #[test]
    fn rgba_lookup() {
        let mut palette = vec![0u8; 768];
        palette[3..6].copy_from_slice(&[10, 20, 30]);
        assert_eq!(cin_rgba(&[1], &palette).unwrap(), vec![10, 20, 30, 255]);
        assert!(cin_rgba(&[0], &[0u8; 10]).is_err());
    }

    #[test]
    fn header_validation() {
        assert!(CinDecoder::from_bytes(vec![0u8; 10]).is_err());
        let mut data = vec![0u8; 20 + 65536];
        data[0..4].copy_from_slice(&(-1i32).to_le_bytes());
        assert!(CinDecoder::from_bytes(data).is_err());
    }
}

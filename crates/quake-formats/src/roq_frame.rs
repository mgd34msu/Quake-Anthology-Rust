// SPDX-License-Identifier: GPL-2.0-or-later
//! RoQ frame decode.
//! Pure core of the VQ block decode in `src/media/roq.ts`: code groups,
//! motion offsets into the physical linbuf, and book blits.

use crate::roq::{SourceRoqCodebooks, validate_roq_dimensions};

/// Frame index origin for front/back selection.
pub fn front_index(frame_index: i64) -> usize {
    ((frame_index & 1) + 2) as usize % 2
}

/// Motion block offset into the physical linbuf.
pub fn motion_offset(
    frame_index: i64,
    width: usize,
    height: usize,
    x: usize,
    y: usize,
    size: usize,
    flags: u16,
    motion: u8,
) -> usize {
    let mean_x = ((flags as i32) << 16) >> 24;
    let mean_y = ((flags as i32) << 24) >> 24;
    let scale: i64 = if width == height * 4 { 2 } else { 1 };
    let reference: i64 = if (frame_index & 1) == 0 { (width * height * 4) as i64 } else { 0 };
    let offset = reference
        + ((y as i64 + (8 - (motion & 15) as i64 - mean_y as i64) * scale) * width as i64
            + x as i64
            + (8 - (motion >> 4) as i64 - mean_x as i64) * scale)
            * 4;
    let length = ((size - 1) * width + size) as i64 * 4;
    if offset < 0 || offset + length > 512 * 512 * 4 * 2 {
        panic!("RoQ motion vector exceeds physical frame buffer");
    }
    offset as usize
}

/// Scratch frame views: two physical images in one linbuf.
pub struct RoqFrames {
    buffer: Vec<u8>,
}

impl RoqFrames {
    /// New scratch with the given frame size.
    pub fn new(width: u16, height: u16) -> Result<Self, String> {
        validate_roq_dimensions(width, height)?;
        Ok(RoqFrames { buffer: vec![0u8; 512 * 512 * 4 * 2] })
    }

    /// Frame byte length.
    pub fn frame_len(&self, width: u16, height: u16) -> usize {
        width as usize * height as usize * 4
    }

    /// Front frame bytes.
    pub fn front(&self, frame_index: i64, width: u16, height: u16) -> &[u8] {
        let length = self.frame_len(width, height);
        let start = length * front_index(frame_index);
        &self.buffer[start..start + length]
    }

    /// Back frame bytes.
    pub fn back(&self, frame_index: i64, width: u16, height: u16) -> &[u8] {
        let length = self.frame_len(width, height);
        let start = length * (1 - front_index(frame_index));
        &self.buffer[start..start + length]
    }

    /// Copies the front frame into the back frame.
    pub fn copy_front_to_back(&mut self, frame_index: i64, width: u16, height: u16) {
        let length = self.frame_len(width, height);
        let front = length * front_index(frame_index);
        let back = length * (1 - front_index(frame_index));
        self.buffer.copy_within(front..front + length, back);
    }

    /// View into the physical buffer for motion sources.
    pub fn linbuf(&self) -> &[u8] {
        &self.buffer
    }

    /// Mutable front-frame pixels.
    pub fn front_mut(&mut self, frame_index: i64, width: u16, height: u16) -> &mut [u8] {
        let length = self.frame_len(width, height);
        let start = length * front_index(frame_index);
        &mut self.buffer[start..start + length]
    }
}

/// VQ code reader: 2-bit codes from u16 words.
pub struct VqReader<'a> {
    data: &'a [u8],
    offset: usize,
    codes: i32,
    remaining: usize,
}

impl<'a> VqReader<'a> {
    /// New reader over chunk bytes.
    pub fn new(data: &'a [u8]) -> Self {
        VqReader { data, offset: 0, codes: 0, remaining: 0 }
    }

    /// Next 2-bit code.
    pub fn code(&mut self) -> Result<u8, String> {
        if self.remaining == 0 {
            let word = self.u16()?;
            self.codes = word as i32;
            self.remaining = 8;
        }
        let code = (self.codes >> 14) as u8;
        self.codes = (self.codes << 2) & 65535;
        self.remaining -= 1;
        Ok(code & 3)
    }

    /// Reads a byte.
    pub fn u8(&mut self) -> Result<u8, String> {
        *self.data.get(self.offset).ok_or_else(|| "Truncated RoQ frame".to_string())?;
        let byte = self.data[self.offset];
        self.offset += 1;
        Ok(byte)
    }

    fn u16(&mut self) -> Result<u16, String> {
        let low = self.u8()? as u16;
        let high = self.u8()? as u16;
        Ok(low | (high << 8))
    }
}

/// Decodes one RoQ frame into the front buffer. Returns the frame time.
pub fn decode_roq_frame(
    payload: &[u8],
    width: u16,
    height: u16,
    flags: u16,
    frame_index: i64,
    rate: u16,
    books: &SourceRoqCodebooks,
    frames: &mut RoqFrames,
) -> Result<i64, String> {
    if width == 0 || height == 0 {
        return Err("RoQ frame precedes quad info".to_string());
    }
    let mut vq = VqReader::new(payload);
    let (width_usize, height_usize) = (width as usize, height as usize);
    for y in (0..height_usize).step_by(16) {
        for x in (0..width_usize).step_by(16) {
            for quadrant in 0..4 {
                let block_x = x + (quadrant & 1) * 8;
                let block_y = y + (quadrant >> 1) * 8;
                if block_x + 8 <= width_usize && block_y + 8 <= height_usize {
                    decode_block(&mut vq, block_x, block_y, 8, flags, width_usize, height_usize, frame_index, books, frames)?;
                }
            }
        }
    }
    Ok(frame_index * 1000 / rate as i64)
}

#[allow(clippy::too_many_arguments)]
fn decode_block(
    vq: &mut VqReader,
    x: usize,
    y: usize,
    size: usize,
    flags: u16,
    width: usize,
    height: usize,
    frame_index: i64,
    books: &SourceRoqCodebooks,
    frames: &mut RoqFrames,
) -> Result<(), String> {
    match vq.code()? {
        0 => Ok(()),
        1 => {
            let motion = vq.u8()?;
            let offset = motion_offset(frame_index, width, height, x, y, size, flags, motion);
            let length = ((size - 1) * width + size) * 4;
            let source = frames.linbuf()[offset..offset + length].to_vec();
            let front = frames.front_mut(frame_index, width as u16, height as u16);
            for row in 0..size {
                for pair in (0..size * 4).step_by(8) {
                    let from = row * width * 4 + pair;
                    let to = ((y + row) * width + x) * 4 + pair;
                    front[to..to + 8].copy_from_slice(&source[from..from + 8]);
                }
            }
            Ok(())
        }
        2 => {
            let book = if size == 8 { &books.book8 } else { &books.book4 };
            blit(book, vq.u8()? as usize, size, x, y, width, height, frame_index, frames);
            Ok(())
        }
        _ => {
            for quadrant in 0..4 {
                let next_x = x + (quadrant & 1) * (size / 2);
                let next_y = y + (quadrant >> 1) * (size / 2);
                if size == 8 {
                    decode_block(vq, next_x, next_y, 4, flags, width, height, frame_index, books, frames)?;
                } else {
                    blit(&books.book2, vq.u8()? as usize, 2, next_x, next_y, width, height, frame_index, frames);
                }
            }
            Ok(())
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn blit(book: &[u8], index: usize, size: usize, x: usize, y: usize, width: usize, height: usize, frame_index: i64, frames: &mut RoqFrames) {
    let front = frames.front_mut(frame_index, width as u16, height as u16);
    for row in 0..size {
        let source = (index * size * size + row * size) * 4;
        let to = ((y + row) * width + x) * 4;
        front[to..to + size * 4].copy_from_slice(&book[source..source + size * 4]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn front_back_split() {
        let frames = RoqFrames::new(64, 64).unwrap();
        assert_eq!(frames.front(0, 64, 64).len(), 64 * 64 * 4);
        assert_ne!(frames.front(0, 64, 64).as_ptr(), frames.back(0, 64, 64).as_ptr());
        assert_eq!(frames.front(1, 64, 64).as_ptr(), frames.back(0, 64, 64).as_ptr());
    }

    #[test]
    fn code_groups() {
        let mut vq = VqReader::new(&[0x40, 0x09]);
        assert_eq!(vq.code().unwrap(), 0);
        assert_eq!(vq.code().unwrap(), 0);
        assert_eq!(vq.code().unwrap(), 2);
        assert_eq!(vq.code().unwrap(), 1);
    }

    #[test]
    fn empty_frame() {
        let books = SourceRoqCodebooks::new();
        let mut frames = RoqFrames::new(8, 8).unwrap();
        let payload = vec![0u8; 4];
        let time = decode_roq_frame(&payload, 8, 8, 0, 0, 30, &books, &mut frames).unwrap();
        assert_eq!(time, 0);
    }

    #[test]
    fn no_info_fails() {
        let books = SourceRoqCodebooks::new();
        let mut frames = RoqFrames::new(8, 8).unwrap();
        assert!(decode_roq_frame(&[0u8; 4], 0, 8, 0, 0, 30, &books, &mut frames).is_err());
    }
}

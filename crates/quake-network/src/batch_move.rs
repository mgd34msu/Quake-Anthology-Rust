// SPDX-License-Identifier: GPL-2.0-or-later
//! CLC batch-move framing.
//! Pure core of `src/network/q2/codecs/clc_batch_move.ts`:
//! bit-level reader/writer, angle components, frame lists, and
//! prev-seeding. Command encode/decode stays caller-side.

use crate::coord::{MessageReader, SizeBuf};
use crate::kex_usercmd::Usercmd;

/// Max frames / commands in one batch.
pub const MAX_CLC_BATCH_MOVE_FRAMES: usize = 4;
pub const MAX_CLC_BATCH_MOVE_CMDS: usize = 32;

/// `BitReader`.
pub struct BitReader<'a> {
    reader: &'a mut MessageReader<'a>,
    buffer: u32,
    left: u32,
}

impl<'a> BitReader<'a> {
    pub fn new(reader: &'a mut MessageReader<'a>) -> Self {
        Self {
            reader,
            buffer: 0,
            left: 0,
        }
    }

    fn fill(&mut self, bits: u32) -> Result<(), String> {
        while self.left < bits {
            let byte = self.reader.byte();
            self.buffer |= (byte as u32) << self.left;
            self.left += 8;
        }
        Ok(())
    }

    /// `readUnsigned`.
    pub fn read_unsigned(&mut self, bits: u32) -> Result<u32, String> {
        self.fill(bits)?;
        let value = self.buffer & ((1u32 << bits) - 1);
        self.buffer >>= bits;
        self.left -= bits;
        Ok(value)
    }

    /// `readSigned`.
    pub fn read_signed(&mut self, bits: u32) -> Result<i32, String> {
        let value = self.read_unsigned(bits)? as i32;
        let sign_bit = 1i32 << (bits - 1);
        Ok((value ^ sign_bit) - sign_bit)
    }
}

/// `BitWriter`.
pub struct BitWriter<'a> {
    buf: &'a mut SizeBuf,
    buffer: u32,
    left: u32,
}

impl<'a> BitWriter<'a> {
    pub fn new(buf: &'a mut SizeBuf) -> Self {
        Self {
            buf,
            buffer: 0,
            left: 0,
        }
    }

    /// `writeUnsigned`.
    pub fn write_unsigned(&mut self, value: u32, bits: u32) {
        self.buffer |= (value & ((1u32 << bits) - 1)) << self.left;
        self.left += bits;
        while self.left >= 8 {
            self.buf.write_byte((self.buffer & 0xff) as u8);
            self.buffer >>= 8;
            self.left -= 8;
        }
    }

    /// `writeSigned`.
    pub fn write_signed(&mut self, value: i32, bits: u32) {
        self.write_unsigned((value as u32) & ((1u32 << bits) - 1), bits);
    }

    /// `flush`.
    pub fn flush(&mut self) {
        if self.left > 0 {
            self.buf.write_byte((self.buffer & 0xff) as u8);
            self.buffer = 0;
            self.left = 0;
        }
    }
}

/// `readBatchMoveAngleComponent`.
pub fn read_angle_component(br: &mut BitReader<'_>, prev_angle: i32) -> Result<i32, String> {
    if br.read_unsigned(1)? != 0 {
        Ok(prev_angle + br.read_signed(8)?)
    } else {
        br.read_signed(16)
    }
}

/// `readBatchMoveAngleComponent` (exact-name alias).
pub fn read_batch_move_angle_component(
    br: &mut BitReader<'_>,
    prev_angle: i32,
) -> Result<i32, String> {
    read_angle_component(br, prev_angle)
}

/// One batch frame.
#[derive(Clone, Debug, PartialEq)]
pub struct BatchFrame {
    pub cmds: Vec<Usercmd>,
}

/// `readBatchMoveFrames` (exact-name alias).
pub fn read_batch_move_frames(
    br: &mut BitReader<'_>,
    num_dups: u32,
    decode: impl FnMut(&mut BitReader<'_>, Option<&Usercmd>) -> Result<Usercmd, String>,
) -> Result<Vec<BatchFrame>, String> {
    read_batch_frames(br, num_dups, decode)
}

/// `readBatchMoveFrames`.
pub fn read_batch_frames(
    br: &mut BitReader<'_>,
    num_dups: u32,
    mut decode: impl FnMut(&mut BitReader<'_>, Option<&Usercmd>) -> Result<Usercmd, String>,
) -> Result<Vec<BatchFrame>, String> {
    let mut frames = Vec::new();
    let mut prev: Option<Usercmd> = None;
    for _ in 0..=num_dups {
        let num_cmds = br.read_unsigned(5)? as usize;
        let mut cmds = Vec::new();
        for _ in 0..num_cmds {
            let cmd = decode(br, prev.as_ref())?;
            prev = Some(cmd.clone());
            cmds.push(cmd);
        }
        frames.push(BatchFrame { cmds });
    }
    Ok(frames)
}

/// `seedFromPrev`.
pub fn seed_from_prev(prev: Option<&Usercmd>) -> Usercmd {
    let mut cmd = Usercmd::default();
    if let Some(prev) = prev {
        cmd.angles = prev.angles;
        cmd.forwardmove = prev.forwardmove;
        cmd.sidemove = prev.sidemove;
        cmd.upmove = prev.upmove;
        cmd.buttons = prev.buttons;
        cmd.impulse = prev.impulse;
        cmd.msec = prev.msec;
        cmd.lightlevel = prev.lightlevel;
    }
    cmd
}

/// `writeBatchMoveFrames` (exact-name alias).
pub fn write_batch_move_frames(
    bw: &mut BitWriter<'_>,
    frames: &[BatchFrame],
    encode: impl FnMut(&mut BitWriter<'_>, &Usercmd, Option<&Usercmd>),
) {
    write_batch_frames(bw, frames, encode)
}

/// `writeBatchMoveFrames`.
pub fn write_batch_frames(
    bw: &mut BitWriter<'_>,
    frames: &[BatchFrame],
    mut encode: impl FnMut(&mut BitWriter<'_>, &Usercmd, Option<&Usercmd>),
) {
    let mut prev: Option<Usercmd> = None;
    for frame in frames {
        bw.write_unsigned(frame.cmds.len() as u32, 5);
        for cmd in &frame.cmds {
            encode(bw, cmd, prev.as_ref());
            prev = Some(cmd.clone());
        }
    }
    bw.flush();
}

#[cfg(test)]
mod batch_move_tests {
    use super::*;

    fn tagged_cmd(tag: u32) -> Usercmd {
        let mut cmd = Usercmd::default();
        cmd.impulse = tag as i32;
        cmd.buttons = tag as u8;
        cmd
    }

    #[test]
    fn bits_roundtrip() {
        let mut buf = SizeBuf::new(16);
        {
            let mut bw = BitWriter::new(&mut buf);
            bw.write_unsigned(0b10101, 5);
            bw.write_signed(-100, 16);
            bw.flush();
        }
        let mut reader = MessageReader::new(&buf.data[..buf.offset]);
        let mut br = BitReader::new(&mut reader);
        assert_eq!(br.read_unsigned(5).unwrap(), 0b10101);
        assert_eq!(br.read_signed(16).unwrap(), -100);
    }

    #[test]
    fn angle_component() {
        let mut buf = SizeBuf::new(16);
        {
            let mut bw = BitWriter::new(&mut buf);
            bw.write_unsigned(1, 1);
            bw.write_signed(7, 8);
            bw.write_unsigned(0, 1);
            bw.write_signed(-300, 16);
            bw.flush();
        }
        let mut reader = MessageReader::new(&buf.data[..buf.offset]);
        let mut br = BitReader::new(&mut reader);
        assert_eq!(read_angle_component(&mut br, 100).unwrap(), 107);
        assert_eq!(read_angle_component(&mut br, 100).unwrap(), -300);
    }

    #[test]
    fn frame_lists() {
        let frames = vec![
            BatchFrame {
                cmds: vec![tagged_cmd(1), tagged_cmd(2)],
            },
            BatchFrame {
                cmds: vec![tagged_cmd(3)],
            },
        ];
        let mut buf = SizeBuf::new(64);
        write_batch_frames(&mut BitWriter::new(&mut buf), &frames, |bw, cmd, _| {
            bw.write_unsigned(cmd.impulse as u32, 8);
        });
        let mut reader = MessageReader::new(&buf.data[..buf.offset]);
        let mut br = BitReader::new(&mut reader);
        let read = read_batch_frames(&mut br, 1, |br, _| {
            let mut cmd = Usercmd::default();
            cmd.impulse = br.read_unsigned(8).unwrap() as i32;
            Ok(cmd)
        })
        .unwrap();
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].cmds.len(), 2);
        assert_eq!(read[1].cmds[0].impulse, 3);
        // Seed carries the previous command.
        let seeded = seed_from_prev(Some(&read[0].cmds[1]));
        assert_eq!(seeded.impulse, 2);
    }
}

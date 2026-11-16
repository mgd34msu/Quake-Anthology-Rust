// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 message layer (`msg.c`): bitstream plus out-of-band modes.
//! Port of `src/network/q3/message.ts` `MessageWriter`/`MessageReader`:
//! full bytes of each value travel through the frozen message Huffman
//! codec in bitstream mode; OOB mode writes raw little-endian scalars
//! (8/16/32 bits only).
//!
//! `SourceMessageState` size accounting (`oldsize`/`newsize`/
//! `overflows`) is ported alongside; `None` counters identify
//! undefined native signed arithmetic, not a wrapped result.

use crate::q3_huffman::create_message_huffman;

pub const MAX_MESSAGE_LENGTH: usize = 16384;

/// `MessageMode` in `src/network/q3/message.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageMode {
    Bitstream,
    Oob,
}

/// `SourceMessageState` in `src/network/q3/message.ts`. Null
/// counters identify undefined native signed arithmetic.
pub struct SourceMessageState<'a> {
    pub oldsize: Option<i32>,
    pub newsize: Option<i32>,
    pub overflows: Option<i32>,
    pub print: Box<dyn FnMut(String) + 'a>,
}

impl<'a> SourceMessageState<'a> {
    pub fn new(print: Box<dyn FnMut(String) + 'a>) -> Self {
        Self {
            oldsize: Some(0),
            newsize: Some(0),
            overflows: Some(0),
            print,
        }
    }

    pub fn add_oldsize(&mut self, bits: i64) {
        self.oldsize = Self::add(self.oldsize, bits);
    }

    pub fn add_newsize(&mut self, bytes: i64) {
        self.newsize = Self::add(self.newsize, bytes);
    }

    pub fn check_overflow(&mut self, value: i64, bits: i32) {
        if bits == 32 {
            return;
        }
        if bits < 0 || bits == 31 {
            self.overflows = None;
            return;
        }
        if value > (1i64 << bits) - 1 || value < 0 {
            self.overflows = Self::add(self.overflows, 1);
        }
    }

    fn add(value: Option<i32>, increment: i64) -> Option<i32> {
        let value = value?;
        let result = value as i64 + increment;
        if result >= i32::MIN as i64 && result <= i32::MAX as i64 && result == result as i64 {
            Some(result as i32)
        } else {
            None
        }
    }
}

fn width_of(bits: i32) -> std::result::Result<usize, String> {
    if bits == 0 || !(-31..=32).contains(&bits) {
        return Err("Invalid message bit width".to_string());
    }
    Ok(bits.unsigned_abs() as usize)
}

fn width_of_mode(bits: i32, mode: MessageMode) -> std::result::Result<usize, String> {
    let width = width_of(bits)?;
    if mode == MessageMode::Oob && ![8, 16, 32].contains(&width) {
        return Err("OOB messages require 8, 16 or 32 bits".to_string());
    }
    Ok(width)
}

/// Message writer (`MessageWriter` in `src/network/q3/message.ts`).
pub struct MessageWriter<'a> {
    buffer: Vec<u8>,
    position: usize,
    size: usize,
    pub overflowed: bool,
    mode: MessageMode,
    source_state: Option<SourceMessageState<'a>>,
}

impl<'a> MessageWriter<'a> {
    pub fn new(capacity: usize) -> Self {
        MessageWriter {
            buffer: vec![0; capacity],
            position: 0,
            size: 0,
            overflowed: false,
            mode: MessageMode::Bitstream,
            source_state: None,
        }
    }

    /// Attach `SourceMessageState` size accounting.
    pub fn with_source_state(mut self, state: SourceMessageState<'a>) -> Self {
        self.source_state = Some(state);
        self
    }

    pub fn mode(&self) -> MessageMode {
        self.mode
    }

    pub fn bitstream(&mut self) {
        self.mode = MessageMode::Bitstream;
    }

    pub fn oob(&mut self) {
        self.mode = MessageMode::Oob;
    }

    pub fn source_state(&self) -> Option<&SourceMessageState<'a>> {
        self.source_state.as_ref()
    }

    /// `sourceState.addOldsize` (`state-delta.ts` sites).
    pub fn add_oldsize(&mut self, bits: i64) {
        if let Some(state) = self.source_state.as_mut() {
            state.add_oldsize(bits);
        }
    }

    pub fn bit_position(&self) -> usize {
        self.position
    }

    pub fn byte_length(&self) -> usize {
        self.size
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        self.buffer[..self.size].to_vec()
    }

    pub fn clear(&mut self) {
        self.position = 0;
        self.size = 0;
        self.overflowed = false;
    }

    pub fn write_bits(&mut self, value: i32, bits: i32) -> std::result::Result<(), String> {
        if let Some(state) = self.source_state.as_mut() {
            state.add_oldsize(bits as i64);
        }
        // MSG_WriteBits reserves four bytes before each scalar write.
        if self.buffer.len() - self.size < 4 {
            self.overflowed = true;
            return Ok(());
        }
        let width = width_of(bits)?;
        if let Some(state) = self.source_state.as_mut() {
            state.check_overflow(value as i64, bits);
        }
        if self.mode == MessageMode::Oob {
            let width = width_of_mode(bits, MessageMode::Oob)?;
            match width {
                8 => {
                    self.buffer[self.size] = value as u8;
                }
                16 => {
                    self.buffer[self.size..self.size + 2].copy_from_slice(&(value as u16).to_le_bytes());
                }
                _ => {
                    self.buffer[self.size..self.size + 4].copy_from_slice(&(value as i32).to_le_bytes());
                }
            }
            self.size += width >> 3;
            // The original OOB writer advances bit by eight for a long; readers advance by 32.
            self.position += if width == 32 { 8 } else { width };
            return Ok(());
        }
        let mut remaining = value as u32;
        let mut encoded: Vec<u8> = Vec::new();
        let low = width & 7;
        for _ in 0..low {
            encoded.push((remaining & 1) as u8);
            remaining >>= 1;
        }
        let codec = create_message_huffman();
        let mut index = low;
        while index < width {
            let byte = (remaining & 0xff) as u8;
            codec.encode_symbol(byte, &mut |bit| encoded.push(bit));
            remaining >>= 8;
            index += 8;
        }
        let size = ((self.position + encoded.len()) >> 3) + 1;
        if size > self.buffer.len() {
            self.overflowed = true;
            return Ok(());
        }
        for bit in encoded {
            let offset = self.position >> 3;
            if self.position & 7 == 0 {
                self.buffer[offset] = 0;
            }
            self.buffer[offset] |= bit << (self.position & 7);
            self.position += 1;
        }
        self.size = size;
        Ok(())
    }

    pub fn write_byte(&mut self, value: i32) -> std::result::Result<(), String> {
        self.write_bits(value, 8)
    }

    pub fn write_short(&mut self, value: i32) -> std::result::Result<(), String> {
        self.write_bits(value, 16)
    }

    pub fn write_long(&mut self, value: i32) -> std::result::Result<(), String> {
        self.write_bits(value, 32)
    }

    pub fn write_float(&mut self, value: f32) -> std::result::Result<(), String> {
        self.write_long(value.to_bits() as i32)
    }

    pub fn write_data(&mut self, data: &[u8]) -> std::result::Result<(), String> {
        for &byte in data {
            self.write_byte(byte as i32)?;
        }
        Ok(())
    }

    pub fn write_string(&mut self, value: Option<&str>) -> std::result::Result<(), String> {
        self.write_text(value, 1024)
    }

    pub fn write_big_string(&mut self, value: Option<&str>) -> std::result::Result<(), String> {
        self.write_text(value, 8192)
    }

    fn write_text(&mut self, value: Option<&str>, limit: usize) -> std::result::Result<(), String> {
        let Some(value) = value else {
            return self.write_byte(0);
        };
        let length = value.find('\0').unwrap_or(value.len());
        if length < limit {
            for &byte in &value.as_bytes()[..length] {
                self.write_byte(if byte > 127 { 46 } else { byte as i32 })?;
            }
        }
        self.write_byte(0)
    }

    pub fn write_delta(
        &mut self,
        previous: i64,
        value: i64,
        bits: i32,
    ) -> std::result::Result<(), String> {
        self.write_bits(if previous == value { 0 } else { 1 }, 1)?;
        if previous != value {
            self.write_bits(value as i32, bits)?;
        }
        Ok(())
    }

    pub fn write_delta_key(
        &mut self,
        key: i64,
        previous: i64,
        value: i64,
        bits: i32,
    ) -> std::result::Result<(), String> {
        self.write_bits(if previous == value { 0 } else { 1 }, 1)?;
        if previous != value {
            self.write_bits((value ^ key) as i32, bits)?;
        }
        Ok(())
    }

    pub fn write_delta_float(
        &mut self,
        previous: f32,
        value: f32,
    ) -> std::result::Result<(), String> {
        self.write_bits(if previous == value { 0 } else { 1 }, 1)?;
        if previous != value {
            self.write_bits(value.to_bits() as i32, 32)?;
        }
        Ok(())
    }

    pub fn write_delta_key_float(
        &mut self,
        key: i64,
        previous: f32,
        value: f32,
    ) -> std::result::Result<(), String> {
        self.write_bits(if previous == value { 0 } else { 1 }, 1)?;
        if previous != value {
            self.write_bits((value.to_bits() as i64 ^ key) as i32, 32)?;
        }
        Ok(())
    }
}

/// One backup user command (`usercmd_t` wire form).
#[derive(Clone, Debug, PartialEq)]
pub struct WireUserCommand {
    pub server_time: i32,
    pub angles: [i32; 3],
    pub forwardmove: i32,
    pub rightmove: i32,
    pub upmove: i32,
    pub buttons: i32,
    pub weapon: i32,
}

impl WireUserCommand {
    pub fn zero() -> Self {
        WireUserCommand {
            server_time: 0,
            angles: [0, 0, 0],
            forwardmove: 0,
            rightmove: 0,
            upmove: 0,
            buttons: 0,
            weapon: 0,
        }
    }
}

const COMMAND_WIDTHS: [i32; 8] = [16, 16, 16, 8, 8, 8, 16, 8];

/// `MSG_WriteDeltaUsercmd` (null key) / `MSG_WriteDeltaUsercmdKey`.
pub fn write_delta_user_command(
    writer: &mut MessageWriter,
    from: &WireUserCommand,
    to: &WireUserCommand,
    key: Option<i64>,
) -> std::result::Result<(), String> {
    let difference = to.server_time.wrapping_sub(from.server_time);
    writer.write_bits(if difference < 256 { 1 } else { 0 }, 1)?;
    writer.write_bits(
        if difference < 256 {
            difference
        } else {
            to.server_time
        },
        if difference < 256 { 8 } else { 32 },
    )?;
    let previous = [
        from.angles[0] as i64,
        from.angles[1] as i64,
        from.angles[2] as i64,
        from.forwardmove as i64,
        from.rightmove as i64,
        from.upmove as i64,
        from.buttons as i64,
        from.weapon as i64,
    ];
    let next = [
        to.angles[0] as i64,
        to.angles[1] as i64,
        to.angles[2] as i64,
        to.forwardmove as i64,
        to.rightmove as i64,
        to.upmove as i64,
        to.buttons as i64,
        to.weapon as i64,
    ];
    if let Some(key) = key {
        let changed = previous.iter().zip(next.iter()).any(|(a, b)| a != b);
        writer.write_bits(if changed { 1 } else { 0 }, 1)?;
        if !changed {
            writer.add_oldsize(7);
            return Ok(());
        }
    }
    let key_value = key.map(|key| key ^ (to.server_time as i64));
    for (index, width) in COMMAND_WIDTHS.iter().enumerate() {
        match key_value {
            None => writer.write_delta(previous[index], next[index], *width)?,
            Some(key) => writer.write_delta_key(key, previous[index], next[index], *width)?,
        }
    }
    Ok(())
}

fn read_delta_stub(
    reader: &mut MessageReader,
    previous: i32,
    bits: i32,
) -> std::result::Result<i32, String> {
    if reader.read_bits(1)? == 0 {
        Ok(previous)
    } else {
        Ok(reader.read_bits(bits)? as i32)
    }
}

fn read_delta_key_stub(
    reader: &mut MessageReader,
    key: i64,
    previous: i32,
    bits: i32,
) -> std::result::Result<i32, String> {
    if reader.read_bits(1)? == 0 {
        return Ok(previous);
    }
    let value = reader.read_bits(bits)?;
    if !(0..32).contains(&bits) {
        return Err("Keyed delta mask index is outside kbitmask".to_string());
    }
    let mask = (0xffff_ffffu64 >> (31 - bits as u64)) as i64;
    Ok((value ^ (key & mask)) as i32)
}

/// `MSG_ReadDeltaUsercmd` (null key) / `MSG_ReadDeltaUsercmdKey`.
pub fn read_delta_user_command(
    reader: &mut MessageReader,
    from: &WireUserCommand,
    key: Option<i64>,
) -> std::result::Result<WireUserCommand, String> {
    let server_time = if reader.read_bits(1)? != 0 {
        (from.server_time as i64 + reader.read_bits(8)?) as i32
    } else {
        reader.read_bits(32)? as i32
    };
    if let Some(key) = key {
        if reader.read_bits(1)? == 0 {
            return Ok(WireUserCommand {
                server_time,
                ..from.clone()
            });
        }
    }
    let key_value = key.map(|key| key ^ (server_time as i64));
    let delta = |reader: &mut MessageReader,
                 previous: i32,
                 width: i32|
     -> std::result::Result<i32, String> {
        match key_value {
            None => read_delta_stub(reader, previous, width),
            Some(key) => read_delta_key_stub(reader, key, previous, width),
        }
    };
    let angles = [
        delta(reader, from.angles[0], 16)?,
        delta(reader, from.angles[1], 16)?,
        delta(reader, from.angles[2], 16)?,
    ];
    let forwardmove = ((delta(reader, from.forwardmove, 8)? << 24) >> 24) as i32;
    let rightmove = ((delta(reader, from.rightmove, 8)? << 24) >> 24) as i32;
    let upmove = ((delta(reader, from.upmove, 8)? << 24) >> 24) as i32;
    let buttons = delta(reader, from.buttons, 16)?;
    let weapon = delta(reader, from.weapon, 8)? & 0xff;
    Ok(WireUserCommand {
        server_time,
        angles,
        forwardmove,
        rightmove,
        upmove,
        buttons,
        weapon,
    })
}

/// Message reader (`MessageReader` in `src/network/q3/message.ts`).
pub struct MessageReader<'a> {
    data: &'a [u8],
    position: usize,
    count: usize,
    mode: MessageMode,
}

impl<'a> MessageReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        MessageReader {
            data,
            position: 0,
            count: 0,
            mode: MessageMode::Bitstream,
        }
    }

    pub fn mode(&self) -> MessageMode {
        self.mode
    }

    pub fn bitstream(&mut self) {
        self.mode = MessageMode::Bitstream;
    }

    pub fn begin_reading(&mut self) {
        self.position = 0;
        self.count = 0;
        self.mode = MessageMode::Bitstream;
    }

    pub fn begin_reading_oob(&mut self) {
        self.position = 0;
        self.count = 0;
        self.mode = MessageMode::Oob;
    }

    pub fn bit_position(&self) -> usize {
        self.position
    }

    pub fn read_count(&self) -> usize {
        self.count
    }

    pub fn data_len(&self) -> usize {
        self.data.len()
    }

    fn get_bit(&mut self) -> std::result::Result<u8, String> {
        if self.position >= self.data.len() * 8 {
            return Err("truncated message bits".to_string());
        }
        let bit = (self.data[self.position >> 3] >> (self.position & 7)) & 1;
        self.position += 1;
        Ok(bit)
    }

    /// `MSG_ReadBits`: raw low bits; full bytes via the message
    /// Huffman; negative widths sign-extend. Returns i64 so 32-bit
    /// reads keep their unsigned range (like JS numbers). OOB reads
    /// are raw little-endian scalars keyed by `count`.
    pub fn read_bits(&mut self, bits: i32) -> std::result::Result<i64, String> {
        let width = width_of_mode(bits, self.mode)?;
        if self.mode == MessageMode::Oob {
            if self.count + (width >> 3) > self.data.len() {
                return Err("truncated OOB integer".to_string());
            }
            let mut value: u64 = match width {
                8 => self.data[self.count] as u64,
                16 => u16::from_le_bytes([self.data[self.count], self.data[self.count + 1]]) as u64,
                _ => u32::from_le_bytes([
                    self.data[self.count],
                    self.data[self.count + 1],
                    self.data[self.count + 2],
                    self.data[self.count + 3],
                ]) as u64,
            };
            // 32-bit longs read signed; narrower reads unsigned.
            if width == 32 {
                value = (value as u32 as i32) as u64;
            }
            self.count += width >> 3;
            self.position += width;
            if bits < 0 {
                let sign_width = width as u64;
                if value & (1u64 << (sign_width - 1)) != 0 {
                    value |= !0u64 & !((1u64 << sign_width) - 1);
                }
            }
            return Ok((value as u32 as i32) as i64);
        }
        let low = width & 7;
        let mut value: u64 = 0;
        for i in 0..low {
            value |= (self.get_bit()? as u64) << i;
        }
        let codec = create_message_huffman();
        let mut index = low;
        while index < width {
            let mut truncated = false;
            let byte = {
                let mut get_bit = || match self.get_bit() {
                    Ok(bit) => bit,
                    Err(_) => {
                        truncated = true;
                        0
                    }
                };
                codec.decode_symbol(&mut get_bit)?
            };
            if truncated {
                return Err("truncated message bits".to_string());
            }
            value |= (byte as u64) << index;
            index += 8;
        }
        self.count = (self.position >> 3) + 1;
        if bits < 0 {
            let sign_width = (width - low) as u64;
            if value & (1u64 << (sign_width - 1)) != 0 {
                value |= !0u64 & !((1u64 << sign_width) - 1);
            }
        }
        // JS `|=` accumulation keeps a signed 32-bit value.
        Ok((value as u32 as i32) as i64)
    }

    /// Scalar readers replace the value with -1 past end-of-data.
    fn read_scalar(&mut self, bits: i32) -> std::result::Result<i64, String> {
        let value = self.read_bits(bits)?;
        if self.count > self.data.len() {
            Ok(-1)
        } else {
            Ok(value)
        }
    }

    pub fn read_byte(&mut self) -> std::result::Result<i64, String> {
        let value = self.read_scalar(8)?;
        Ok(if value == -1 { -1 } else { value & 0xff })
    }

    pub fn read_short(&mut self) -> std::result::Result<i32, String> {
        let value = self.read_scalar(16)?;
        Ok(((value << 16) >> 16) as i16 as i32)
    }

    pub fn read_long(&mut self) -> std::result::Result<i64, String> {
        self.read_scalar(32)
    }

    pub fn read_float(&mut self) -> std::result::Result<f32, String> {
        let bits = self.read_bits(32)?;
        if self.count > self.data.len() {
            return Ok(-1.0);
        }
        Ok(f32::from_bits(bits as u32))
    }

    pub fn read_data(&mut self, length: usize) -> std::result::Result<Vec<u8>, String> {
        let mut data = Vec::with_capacity(length);
        for _ in 0..length {
            data.push(self.read_byte()? as u8);
        }
        Ok(data)
    }

    pub fn read_string(&mut self) -> std::result::Result<String, String> {
        self.read_text(1024, false, true)
    }

    pub fn read_big_string(&mut self) -> std::result::Result<String, String> {
        self.read_text(8192, false, false)
    }

    pub fn read_string_line(&mut self) -> std::result::Result<String, String> {
        self.read_text(1024, true, false)
    }

    fn read_text(
        &mut self,
        limit: usize,
        newline: bool,
        ascii: bool,
    ) -> std::result::Result<String, String> {
        let mut text = String::new();
        for _ in 0..limit - 1 {
            let char = self.read_byte()?;
            if char == -1 || char == 0 || (newline && char == 10) {
                break;
            }
            let mapped = if char == 37 || (ascii && char > 127) {
                46
            } else {
                char as u8
            };
            text.push(mapped as char);
        }
        Ok(text)
    }
}

#[cfg(test)]
mod q3_message_tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    #[test]
    fn oob_round_trip_scalars() {
        let mut writer = MessageWriter::new(64);
        writer.oob();
        writer.write_byte(0xAB).unwrap();
        writer.write_short(0x1234).unwrap();
        writer.write_long(-123456).unwrap();
        assert_eq!(writer.mode(), MessageMode::Oob);
        let bytes = writer.to_bytes();
        // Raw little-endian: 0xAB, 0x34 0x12, then -123456 LE.
        assert_eq!(bytes[0], 0xAB);
        assert_eq!(&bytes[1..3], &[0x34, 0x12]);
        assert_eq!(&bytes[3..7], &(-123456i32).to_le_bytes());
        // OOB 32-bit writer advances position by 8, not 32.
        assert_eq!(writer.bit_position(), 8 + 16 + 8);

        let mut reader = MessageReader::new(&bytes);
        reader.begin_reading_oob();
        assert_eq!(reader.mode(), MessageMode::Oob);
        assert_eq!(reader.read_byte().unwrap(), 0xAB);
        assert_eq!(reader.read_short().unwrap(), 0x1234);
        assert_eq!(reader.read_long().unwrap(), -123456);
        assert_eq!(reader.read_count(), 7);
    }

    #[test]
    fn oob_rejects_narrow_widths() {
        let mut writer = MessageWriter::new(64);
        writer.oob();
        assert!(writer.write_bits(1, 3).is_err());
        let mut reader = MessageReader::new(&[0u8; 8]);
        reader.begin_reading_oob();
        assert!(reader.read_bits(3).is_err());
    }

    #[test]
    fn source_state_accounting() {
        let prints = Rc::new(RefCell::new(Vec::new()));
        let prints_clone = Rc::clone(&prints);
        let state = SourceMessageState::new(Box::new(move |text: String| {
            prints_clone.borrow_mut().push(text);
        }));
        let mut writer = MessageWriter::new(64).with_source_state(state);
        writer.write_byte(1).unwrap();
        writer.write_short(2).unwrap();
        let state = writer.source_state().unwrap();
        // addOldsize accumulates the declared widths: 8 + 16.
        assert_eq!(state.oldsize, Some(24));
        assert_eq!(state.overflows, Some(0));

        // Oversize value trips checkOverflow; 32-bit skips it.
        let mut writer = MessageWriter::new(64).with_source_state(SourceMessageState::new(Box::new(|_| {})));
        writer.write_bits(256, 8).unwrap();
        writer.write_long(-1).unwrap();
        let state = writer.source_state().unwrap();
        assert_eq!(state.overflows, Some(1));
        assert_eq!(state.oldsize, Some(40));

        // Negative width nulls the overflow counter.
        let mut writer = MessageWriter::new(64).with_source_state(SourceMessageState::new(Box::new(|_| {})));
        writer.write_bits(-5, -16).unwrap();
        assert_eq!(writer.source_state().unwrap().overflows, None);

        // addNewsize accumulates independently.
        let mut state = SourceMessageState::new(Box::new(|_| {}));
        state.add_newsize(3);
        state.add_newsize(4);
        assert_eq!(state.newsize, Some(7));
        assert!(prints.borrow().is_empty());
    }

    #[test]
    fn bitstream_default_mode() {
        let mut writer = MessageWriter::new(64);
        assert_eq!(writer.mode(), MessageMode::Bitstream);
        writer.write_byte(7).unwrap();
        let bytes = writer.to_bytes();
        let mut reader = MessageReader::new(&bytes);
        assert_eq!(reader.mode(), MessageMode::Bitstream);
        assert_eq!(reader.read_byte().unwrap(), 7);
        reader.begin_reading();
        assert_eq!(reader.read_byte().unwrap(), 7);
    }
}

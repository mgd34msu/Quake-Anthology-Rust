// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 bitstream message layer (`msg.c` bitstream mode).
//! Port of `src/network/q3/message.ts` `MessageWriter`/`MessageReader`
//! bitstream subset: full bytes of each value travel through the
//! frozen message Huffman codec; sub-byte fragments are raw bits.
//!
//! Divergences: OOB mode is not ported (no Q3 caller here needs it);
//! SourceMessageState size accounting is not ported.

use crate::q3_huffman::create_message_huffman;

pub const MAX_MESSAGE_LENGTH: usize = 16384;

fn width_of(bits: i32) -> std::result::Result<usize, String> {
    if bits == 0 || !(-31..=32).contains(&bits) {
        return Err("Invalid message bit width".to_string());
    }
    Ok(bits.unsigned_abs() as usize)
}

/// Bitstream writer.
pub struct MessageWriter {
    buffer: Vec<u8>,
    position: usize,
    size: usize,
    pub overflowed: bool,
}

impl MessageWriter {
    pub fn new(capacity: usize) -> Self {
        MessageWriter {
            buffer: vec![0; capacity],
            position: 0,
            size: 0,
            overflowed: false,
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
        if self.buffer.len() - self.size < 4 {
            self.overflowed = true;
            return Ok(());
        }
        let width = width_of(bits)?;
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

/// Bitstream reader.
pub struct MessageReader<'a> {
    data: &'a [u8],
    position: usize,
    count: usize,
}

impl<'a> MessageReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        MessageReader {
            data,
            position: 0,
            count: 0,
        }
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
    /// reads keep their unsigned range (like JS numbers).
    pub fn read_bits(&mut self, bits: i32) -> std::result::Result<i64, String> {
        let width = width_of(bits)?;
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

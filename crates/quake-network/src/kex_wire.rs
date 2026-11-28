// SPDX-License-Identifier: GPL-2.0-or-later
//! KEX LAN wire framing.
//! Port of `src/network/q2/kex/packet.ts`: varint reader/writer and the
//! 1400-byte datagram header (length<<4|flags, sequence/reliable words, kind).

/// Maximum KEX datagram size.
pub const KEX_DATAGRAM_BYTES: usize = 1400;
/// Maximum KEX message size.
pub const KEX_MESSAGE_BYTES: usize = 1024 * 1024;

/// Varint reader over one datagram.
pub struct KexReader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> KexReader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    pub fn remaining(&self) -> usize {
        self.bytes.len() - self.position
    }

    pub fn byte(&mut self) -> Result<u8, String> {
        let value = *self
            .bytes
            .get(self.position)
            .ok_or("Truncated KEX message")?;
        self.position += 1;
        Ok(value)
    }

    /// Varint: 7 payload bits per byte, little-endian groups.
    pub fn integer(&mut self) -> Result<u64, String> {
        let mut value: u64 = 0;
        let mut shift = 0u32;
        loop {
            let byte = self.byte()?;
            if shift == 63 && byte > 1 {
                return Err("Invalid KEX integer".to_string());
            }
            value |= ((byte & 127) as u64) << shift;
            if byte & 128 == 0 {
                return Ok(value);
            }
            shift += 7;
            if shift >= 70 {
                return Err("Invalid KEX integer".to_string());
            }
        }
    }

    pub fn string(&mut self) -> Result<String, String> {
        let length = self.integer()?;
        if length > self.remaining() as u64 {
            return Err("Truncated KEX string".to_string());
        }
        let start = self.position;
        self.position += length as usize;
        std::str::from_utf8(&self.bytes[start..self.position])
            .map(str::to_string)
            .map_err(|_| "Invalid KEX string".to_string())
    }

    pub fn end(&self) -> Result<(), String> {
        if self.remaining() != 0 {
            return Err("Trailing KEX data".to_string());
        }
        Ok(())
    }
}

/// Varint writer.
#[derive(Default)]
pub struct KexWriter {
    bytes: Vec<u8>,
}

impl KexWriter {
    pub fn new() -> Self {
        Self { bytes: Vec::new() }
    }

    pub fn byte(&mut self, value: u8) -> Result<(), String> {
        self.bytes.push(value);
        Ok(())
    }

    pub fn integer(&mut self, mut value: u64) -> Result<(), String> {
        loop {
            let byte = (value & 127) as u8;
            value >>= 7;
            self.bytes.push(byte | if value == 0 { 0 } else { 128 });
            if value == 0 {
                break;
            }
        }
        Ok(())
    }

    pub fn string(&mut self, value: &str) -> Result<(), String> {
        self.integer(value.len() as u64)?;
        self.bytes.extend_from_slice(value.as_bytes());
        Ok(())
    }

    pub fn finish(self) -> Vec<u8> {
        self.bytes
    }
}

/// One framed KEX datagram.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KexPacket {
    pub flags: u8,
    pub sequence: u16,
    pub reliable: u16,
    pub kind: Option<u8>,
    pub payload: Vec<u8>,
}

fn be_u16(bytes: &[u8], offset: usize) -> u16 {
    ((bytes[offset] as u16) << 8) | bytes[offset + 1] as u16
}

fn put_be_u16(bytes: &mut [u8], offset: usize, value: u16) {
    bytes[offset] = (value >> 8) as u8;
    bytes[offset + 1] = (value & 0xff) as u8;
}

/// `readKexPacket`.
pub fn read_kex_packet(bytes: &[u8]) -> Result<KexPacket, String> {
    if bytes.len() < 3 || bytes.len() > KEX_DATAGRAM_BYTES {
        return Err("Invalid KEX datagram size".to_string());
    }
    let header = be_u16(bytes, 0);
    if (header >> 4) as usize != bytes.len() {
        return Err("Invalid KEX datagram length".to_string());
    }
    let flags = (header & 15) as u8;
    let sequential = flags & 2 != 0;
    let continued = flags & 8 != 0;
    let offset = if sequential { 6 } else { 2 };
    if (flags & 1) != 0 && !sequential || bytes.len() < offset + if continued { 0 } else { 1 } {
        return Err("Invalid KEX datagram flags".to_string());
    }
    Ok(KexPacket {
        flags,
        sequence: if sequential { be_u16(bytes, 2) } else { 0 },
        reliable: if sequential { be_u16(bytes, 4) } else { 0 },
        kind: if continued { None } else { Some(bytes[offset]) },
        payload: bytes[offset + if continued { 0 } else { 1 }..].to_vec(),
    })
}

/// `writeKexPacket`.
pub fn write_kex_packet(packet: &KexPacket) -> Result<Vec<u8>, String> {
    let sequential = packet.flags & 2 != 0;
    let continued = packet.flags & 8 != 0;
    let offset = if sequential { 6 } else { 2 };
    let length = offset + if continued { 0 } else { 1 } + packet.payload.len();
    if length > KEX_DATAGRAM_BYTES || packet.flags > 15 || continued != packet.kind.is_none() {
        return Err("Invalid KEX packet".to_string());
    }
    let mut bytes = vec![0u8; length];
    put_be_u16(&mut bytes, 0, ((length as u16) << 4) | packet.flags as u16);
    if sequential {
        put_be_u16(&mut bytes, 2, packet.sequence);
        put_be_u16(&mut bytes, 4, packet.reliable);
    }
    if !continued {
        if let Some(kind) = packet.kind {
            bytes[offset] = kind;
        }
    }
    bytes[offset + if continued { 0 } else { 1 }..].copy_from_slice(&packet.payload);
    Ok(bytes)
}

/// `kexText`.
pub fn kex_text(value: &str) -> Vec<u8> {
    value.as_bytes().to_vec()
}

/// `readKexText` (strict UTF-8).
pub fn read_kex_text(value: &[u8]) -> Result<String, String> {
    std::str::from_utf8(value)
        .map(str::to_string)
        .map_err(|_| "Invalid KEX text".to_string())
}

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
        let value = *self.bytes.get(self.position).ok_or("Truncated KEX message")?;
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
        if value > u64::MAX {
            return Err("Invalid KEX integer".to_string());
        }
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
    if length > KEX_DATAGRAM_BYTES
        || packet.flags > 15
        || continued != packet.kind.is_none()
    {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varints_roundtrip() {
        let mut writer = KexWriter::new();
        writer.integer(0).unwrap();
        writer.integer(300).unwrap();
        writer.integer(u64::MAX).unwrap();
        writer.string("hello").unwrap();
        let bytes = writer.finish();
        let mut reader = KexReader::new(&bytes);
        assert_eq!(reader.integer().unwrap(), 0);
        assert_eq!(reader.integer().unwrap(), 300);
        assert_eq!(reader.integer().unwrap(), u64::MAX);
        assert_eq!(reader.string().unwrap(), "hello");
        reader.end().unwrap();
    }

    #[test]
    fn varints_reject_overflow_and_truncation() {
        let mut reader = KexReader::new(&[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x02]);
        assert!(reader.integer().is_err());
        let mut reader = KexReader::new(&[]);
        assert!(reader.integer().is_err());
    }

    #[test]
    fn packets_roundtrip_sequential_and_plain() {
        let sequential = KexPacket {
            flags: 2,
            sequence: 513,
            reliable: 7,
            kind: Some(1),
            payload: vec![9, 8, 7],
        };
        let wire = write_kex_packet(&sequential).unwrap();
        assert_eq!(read_kex_packet(&wire).unwrap(), sequential);
        let plain = KexPacket { flags: 0, sequence: 0, reliable: 0, kind: Some(2), payload: vec![1] };
        assert_eq!(read_kex_packet(&write_kex_packet(&plain).unwrap()).unwrap(), plain);
        let continued = KexPacket { flags: 8, sequence: 0, reliable: 0, kind: None, payload: vec![1, 2] };
        assert_eq!(read_kex_packet(&write_kex_packet(&continued).unwrap()).unwrap(), continued);
        // Non-sequential reliable flag is invalid.
        assert!(write_kex_packet(&KexPacket {
            flags: 1,
            sequence: 0,
            reliable: 0,
            kind: Some(0),
            payload: vec![],
        })
        .is_ok()); // writer does not check this; the reader does
        let wire = write_kex_packet(&KexPacket {
            flags: 1,
            sequence: 0,
            reliable: 0,
            kind: Some(0),
            payload: vec![],
        })
        .unwrap();
        assert!(read_kex_packet(&wire).is_err());
    }

    #[test]
    fn text_is_strict_utf8() {
        assert_eq!(read_kex_text(&kex_text("abc")).unwrap(), "abc");
        assert!(read_kex_text(&[0xff]).is_err());
    }
}

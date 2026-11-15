// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 codec metadata.
//! Port of the profile constants and `writeProtocol`/
//! `readProtocolFlags` in `src/network/q1/codecs/codec.ts`,
//! `nq15.ts`, and `wide.ts`.

use crate::coord::{MessageReader, SizeBuf};

/// One codec's limits and name.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1CodecMeta {
    pub protocol: i32,
    pub name: &'static str,
    pub max_msglen: usize,
    pub max_datagram: usize,
    pub max_precache: usize,
}

/// NQ15 limits.
pub const NQ15_META: Q1CodecMeta = Q1CodecMeta {
    protocol: 15,
    name: "NetQuake",
    max_msglen: 8000,
    max_datagram: 1024,
    max_precache: 256,
};

/// FitzQuake (wide) limits.
pub const FITZ_META: Q1CodecMeta = Q1CodecMeta {
    protocol: 666,
    name: "FitzQuake",
    max_msglen: 64000,
    max_datagram: 64000,
    max_precache: 65536,
};

/// RMQ (wide) limits.
pub const RMQ_META: Q1CodecMeta = Q1CodecMeta {
    protocol: 999,
    name: "RMQ",
    max_msglen: 64000,
    max_datagram: 64000,
    max_precache: 65536,
};

/// `writeProtocol` (NQ15 flavor).
pub fn write_protocol_nq15(buf: &mut SizeBuf) {
    buf.write_long(15);
}

/// `writeProtocol` (wide flavor, RMQ flags when RMQ).
pub fn write_protocol_wide(buf: &mut SizeBuf, protocol: i32, flags: i32, is_rmq: bool) {
    buf.write_long(protocol);
    if is_rmq {
        buf.write_long(flags);
    }
}

/// `readProtocolFlags` (RMQ only).
pub fn read_protocol_flags(reader: &mut MessageReader<'_>, is_rmq: bool) -> i32 {
    if is_rmq {
        reader.long()
    } else {
        0
    }
}

#[cfg(test)]
mod q1_codec_meta_tests {
    use super::*;

    #[test]
    fn limits() {
        assert_eq!((NQ15_META.max_msglen, NQ15_META.max_datagram), (8000, 1024));
        assert_eq!(FITZ_META.max_precache, 65536);
        assert_eq!(RMQ_META.protocol, 999);
    }

    #[test]
    fn protocols() {
        let mut buf = SizeBuf::new(16);
        write_protocol_nq15(&mut buf);
        assert_eq!(i32::from_le_bytes(buf.data[0..4].try_into().unwrap()), 15);
        let mut buf = SizeBuf::new(16);
        write_protocol_wide(&mut buf, 666, 0, false);
        assert_eq!(i32::from_le_bytes(buf.data[0..4].try_into().unwrap()), 666);
        let mut buf = SizeBuf::new(16);
        write_protocol_wide(&mut buf, 999, 130, true);
        assert_eq!(i32::from_le_bytes(buf.data[4..8].try_into().unwrap()), 130);
        let mut reader = MessageReader::new(&buf.data[4..]);
        assert_eq!(read_protocol_flags(&mut reader, true), 130);
        let mut reader = MessageReader::new(&buf.data[4..]);
        assert_eq!(read_protocol_flags(&mut reader, false), 0);
    }
}

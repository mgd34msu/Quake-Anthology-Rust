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

// ---------------------------------------------------------------------------
// `ProtocolCodec` identities and factories (`nq15.ts`, `qw28.ts`,
// `qw29.ts`, `wide.ts` in `src/network/q1/codecs/`).
// ---------------------------------------------------------------------------

/// `NQ15_MAX_MSGLEN` (`nq15.ts`).
pub const NQ15_MAX_MSGLEN: usize = 8000;
/// `NQ15_MAX_DATAGRAM` (`nq15.ts`).
pub const NQ15_MAX_DATAGRAM: usize = 1024;
/// `NQ15_MAX_PRECACHE` (`nq15.ts`).
pub const NQ15_MAX_PRECACHE: usize = 256;
/// `WIDE_MAX_MSGLEN` (`wide.ts`).
pub const WIDE_MAX_MSGLEN: usize = 64000;
/// `WIDE_MAX_DATAGRAM` (`wide.ts`).
pub const WIDE_MAX_DATAGRAM: usize = 64000;
/// `WIDE_MAX_PRECACHE` (`wide.ts`).
pub const WIDE_MAX_PRECACHE: usize = 65536;
/// `MAX_MSGLEN` (`wire-types.ts`, QuakeWorld datagram cap).
pub const QW28_MAX_MSGLEN: usize = 1450;
/// `MAX_DATAGRAM` (`wire-types.ts`, QuakeWorld datagram cap).
pub const QW28_MAX_DATAGRAM: usize = 1450;
/// `QW28_MAX_ENTITY_NUMBER` (`qw28.ts`).
pub const QW28_MAX_ENTITY_NUMBER: usize = 512;
/// `QW28_MAX_PRECACHE` (`qw28.ts`).
pub const QW28_MAX_PRECACHE: usize = 256;
/// `MAX_PACKET_ENTITIES` (`qw-constants.ts`).
pub const QW_MAX_PACKET_ENTITIES: usize = 64;
/// `PROTOCOL_QW_WIDE` (`qw29.ts`).
pub const PROTOCOL_QW_WIDE: i32 = 29;
/// `QW29_DEFAULT_FLAGS` (`qw29.ts`): `PRFL_INT32COORD | PRFL_SHORTANGLE`.
pub const QW29_DEFAULT_FLAGS: i32 = (1 << 7) | (1 << 1);
/// `QW29_MAX_ENTITY_NUMBER` (`qw29.ts`).
pub const QW29_MAX_ENTITY_NUMBER: usize = 65536;
/// `MAX_MODELS` (`wire-types.ts`, QW29 precache cap).
pub const QW29_MAX_PRECACHE: usize = 8192;

/// One `ProtocolCodec`'s profile fields (`codec.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1Codec {
    pub protocol: i32,
    pub name: &'static str,
    pub max_msglen: usize,
    pub max_datagram: usize,
    pub max_precache: usize,
    pub default_flags: i32,
}

/// One `QwProtocolCodec` (`codec.ts`): a `ProtocolCodec` profile
/// plus the QuakeWorld-only entity/packet limits.
#[derive(Clone, Debug, PartialEq)]
pub struct QwCodec {
    pub base: Q1Codec,
    pub max_entity_number: usize,
    pub max_packet_entities: usize,
}

/// `createNq15Codec` profile (`nq15.ts`).
pub fn create_nq15_codec() -> Q1Codec {
    Q1Codec {
        protocol: 15,
        name: "NetQuake",
        max_msglen: NQ15_MAX_MSGLEN,
        max_datagram: NQ15_MAX_DATAGRAM,
        max_precache: NQ15_MAX_PRECACHE,
        default_flags: 0,
    }
}

/// `createQw28Codec` profile (`qw28.ts`).
pub fn create_qw28_codec() -> QwCodec {
    QwCodec {
        base: Q1Codec {
            protocol: 28,
            name: "QuakeWorld",
            max_msglen: QW28_MAX_MSGLEN,
            max_datagram: QW28_MAX_DATAGRAM,
            max_precache: QW28_MAX_PRECACHE,
            default_flags: 0,
        },
        max_entity_number: QW28_MAX_ENTITY_NUMBER,
        max_packet_entities: QW_MAX_PACKET_ENTITIES,
    }
}

/// `createQw29Codec` profile (`qw29.ts`): QW28 plus the wide
/// precache cap, 16-bit entity numbers, and the short-angle /
/// 32-bit-coordinate default flags.
pub fn create_qw29_codec() -> QwCodec {
    QwCodec {
        base: Q1Codec {
            protocol: PROTOCOL_QW_WIDE,
            name: "QuakeWorld wide",
            max_msglen: QW28_MAX_MSGLEN,
            max_datagram: QW28_MAX_DATAGRAM,
            max_precache: QW29_MAX_PRECACHE,
            default_flags: QW29_DEFAULT_FLAGS,
        },
        max_entity_number: QW29_MAX_ENTITY_NUMBER,
        max_packet_entities: QW_MAX_PACKET_ENTITIES,
    }
}

/// `makeWideCodec` profile (`wide.ts`): FitzQuake/RMQ-style wide
/// codec with caller-supplied protocol, name, and default flags.
pub fn make_wide_codec(protocol: i32, name: &'static str, default_flags: i32) -> Q1Codec {
    Q1Codec {
        protocol,
        name,
        max_msglen: WIDE_MAX_MSGLEN,
        max_datagram: WIDE_MAX_DATAGRAM,
        max_precache: WIDE_MAX_PRECACHE,
        default_flags,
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

// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 wire codec selection (`q2proto` codec negotiation).
//! Port of the selection shell of `src/network/q2/codec.ts`.
//!
//! Divergences: the codec contexts themselves (vanilla/r1/q2pro/
//! kex/rerelease) are not ported yet; `Q2WireCodec` is reduced to
//! the pure selection/negotiation/opcode rules.

use crate::q2_channel::Q2ChannelProtocolKind;

/// `q2-q2pro` revision reserved by the native protocol.
pub const Q2PRO_NATIVE_REVISION: u16 = 1016;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Q2CodecSupport {
    Supported { encode: bool, decode: bool },
    Unbound { reason: &'static str },
}

/// `q2CodecSupport`.
pub fn q2_codec_support(kind: Q2ChannelProtocolKind, revision: u16) -> Q2CodecSupport {
    if kind == Q2ChannelProtocolKind::Q2pro && revision == Q2PRO_NATIVE_REVISION {
        return Q2CodecSupport::Unbound {
            reason: "Q2PRO revision 1016 is reserved by the native protocol",
        };
    }
    Q2CodecSupport::Supported {
        encode: true,
        decode: true,
    }
}

/// `negotiatedR1Q2Protocol`: R1Q2 may report its highest revision
/// while sending the revision requested at connect.
pub fn negotiated_r1q2_revision(offered: u16, reported: Option<u16>) -> Result<u16, String> {
    let reported =
        reported.ok_or_else(|| "Unsupported R1Q2 server revision undefined".to_string())?;
    if ![1903, 1904, 1905].contains(&reported) {
        return Err(format!("Unsupported R1Q2 server revision {reported}"));
    }
    Ok(if reported < offered {
        reported
    } else {
        offered
    })
}

/// Frame opcode masking + extrabits capture (r1/q2pro only).
pub fn q2_opcode(kind: Q2ChannelProtocolKind, raw: u8) -> (u8, u8) {
    match kind {
        Q2ChannelProtocolKind::R1q2 | Q2ChannelProtocolKind::Q2pro => (raw & 31, raw & 0xe0),
        _ => (raw, 0),
    }
}

/// `Q2WireCodec`: per-connection message wrapper with the selected
/// protocol (codec contexts stay host-bound, see module doc).
pub struct Q2WireCodec {
    pub message: crate::q2_message::Q2SzBuf,
    pub protocol: crate::q2_channel::Q2ChannelProtocol,
}

impl Q2WireCodec {
    pub fn new(protocol: crate::q2_channel::Q2ChannelProtocol) -> Result<Self, String> {
        match q2_codec_support(protocol.kind, protocol.version) {
            Q2CodecSupport::Supported { .. } => Ok(Self {
                message: crate::q2_message::create_message(64),
                protocol,
            }),
            Q2CodecSupport::Unbound { reason } => Err(reason.to_string()),
        }
    }

    /// `begin` (`loadMessage`).
    pub fn begin(&mut self, bytes: &[u8]) {
        self.message = crate::q2_message::load_message(bytes.to_vec());
    }

    /// `finish` (`checkMessageRead`).
    pub fn finish(&self) -> Result<(), crate::q2_constants::ComError> {
        crate::q2_message::check_message_read(&self.message)
    }

    /// `opcode`.
    pub fn opcode(&self, raw: u8) -> (u8, u8) {
        q2_opcode(self.protocol.kind, raw)
    }

    /// `floatingCoordinates`.
    pub fn floating_coordinates(&self) -> bool {
        matches!(
            self.protocol.kind,
            Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::PrivateClassic | Q2ChannelProtocolKind::Kex
        )
    }

    /// `wideIndexes`.
    pub fn wide_indexes(&self) -> bool {
        self.protocol.version >= 1038
    }

    /// `nested`: compression envelopes resume their containing packet.
    pub fn nested<T>(&mut self, bytes: &[u8], read: impl FnOnce(&mut Self) -> Result<T, crate::q2_constants::ComError>) -> Result<T, crate::q2_constants::ComError> {
        let previous = self.message.clone();
        self.begin(bytes);
        let result = read(self);
        let outcome = match result {
            Ok(value) => {
                if let Err(error) = self.finish() {
                    Err(error)
                } else {
                    Ok(value)
                }
            }
            Err(error) => Err(error),
        };
        self.message = previous;
        outcome
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    use crate::q2_channel::Q2ChannelProtocol;

    #[test]
    fn wire_codec_begin_finish_nested() {
        let mut codec = Q2WireCodec::new(Q2ChannelProtocol { kind: Q2ChannelProtocolKind::Classic, version: 1038 }).unwrap();
        assert!(codec.wide_indexes());
        codec.begin(&[1, 2, 3]);
        assert_eq!(crate::q2_message::msg_read_byte(&mut codec.message), 1);
        assert_eq!(codec.finish().unwrap(), ());
        let value = codec
            .nested(&[9u8, 8], |wire| {
                let first = crate::q2_message::msg_read_byte(&mut wire.message);
                assert_eq!(first, 9);
                // mimic a successful nested read
                crate::q2_message::msg_read_byte(&mut wire.message);
                Ok(first)
            })
            .unwrap();
        assert_eq!(value, 9);
        // Outer message restored.
        assert_eq!(codec.message.cursize, 3);
        assert!(!codec.floating_coordinates());
    }

    #[test]
    fn wire_codec_rejects_unbound_revision() {
        let result = Q2WireCodec::new(Q2ChannelProtocol { kind: Q2ChannelProtocolKind::Q2pro, version: 1016 });
        assert!(result.is_err());
    }

    #[test]
    fn support_rules() {
        assert_eq!(
            q2_codec_support(Q2ChannelProtocolKind::Q2pro, 1016),
            Q2CodecSupport::Unbound {
                reason: "Q2PRO revision 1016 is reserved by the native protocol"
            }
        );
        assert_eq!(
            q2_codec_support(Q2ChannelProtocolKind::Q2pro, 1400),
            Q2CodecSupport::Supported {
                encode: true,
                decode: true
            }
        );
        assert_eq!(
            q2_codec_support(Q2ChannelProtocolKind::Classic, 1987),
            Q2CodecSupport::Supported {
                encode: true,
                decode: true
            }
        );
    }

    #[test]
    fn r1q2_negotiation() {
        assert_eq!(negotiated_r1q2_revision(1904, Some(1905)).unwrap(), 1904);
        assert_eq!(negotiated_r1q2_revision(1905, Some(1903)).unwrap(), 1903);
        assert!(negotiated_r1q2_revision(1904, Some(2000)).is_err());
        assert!(negotiated_r1q2_revision(1904, None).is_err());
    }

    #[test]
    fn opcode_masking() {
        assert_eq!(
            q2_opcode(Q2ChannelProtocolKind::R1q2, 0b111_00011),
            (0b000_00011, 0b111_00000)
        );
        assert_eq!(
            q2_opcode(Q2ChannelProtocolKind::Q2pro, 0b111_00011),
            (0b000_00011, 0b111_00000)
        );
        assert_eq!(
            q2_opcode(Q2ChannelProtocolKind::Classic, 0b111_00011),
            (0b111_00011, 0)
        );
    }
}

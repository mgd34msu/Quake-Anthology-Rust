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

/// `Q2WireCodec`: per-connection dispatch (`codec.ts`).
/// `protocol` is the selected protocol; `offered` is the
/// connect-time identity the R1Q2 negotiation caps against.
/// Codec contexts stay host-bound (see module doc); the live
/// layer here is the selection/negotiation/opcode/feature
/// dispatch plus the `begin`/`finish`/`nested` message cycle.
pub struct Q2WireCodec {
    pub message: crate::q2_message::Q2SzBuf,
    pub protocol: crate::q2_channel::Q2ChannelProtocol,
    pub offered: crate::q2_channel::Q2ChannelProtocol,
    q2pro_revision: i64,
    q2pro_flags: i64,
}

impl Q2WireCodec {
    pub fn new(protocol: crate::q2_channel::Q2ChannelProtocol) -> Result<Self, String> {
        match q2_codec_support(protocol.kind, protocol.version) {
            Q2CodecSupport::Supported { .. } => Ok(Self {
                message: crate::q2_message::create_message(64),
                protocol,
                offered: protocol,
                q2pro_revision: 0,
                q2pro_flags: 0,
            }),
            Q2CodecSupport::Unbound { reason } => Err(reason.to_string()),
        }
    }

    pub fn offered_protocol(&self) -> crate::q2_channel::Q2ChannelProtocol {
        self.offered
    }

    /// `q2CodecSupport` for the selected protocol.
    pub fn support(&self) -> Q2CodecSupport {
        q2_codec_support(self.protocol.kind, self.protocol.version)
    }

    /// Selected codec name (`Q2WireCodec` constructor switch):
    /// vanilla / r1q2 / q2pro / rerelease / private-classic / kex.
    pub fn codec_kind(&self) -> &'static str {
        match self.protocol.kind {
            Q2ChannelProtocolKind::Classic => "vanilla",
            Q2ChannelProtocolKind::R1q2 => "r1q2",
            Q2ChannelProtocolKind::Q2pro => "q2pro",
            Q2ChannelProtocolKind::Rerelease => "rerelease",
            Q2ChannelProtocolKind::PrivateClassic => "private-classic",
            Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => "kex",
        }
    }

    /// `acceptServerRevision` (`codec.ts`): negotiates the R1Q2
    /// revision against the offered identity; non-R1Q2 protocols
    /// ignore the report.
    pub fn accept_server_revision(&mut self, reported: Option<u16>) -> Result<(), String> {
        if self.offered.kind != Q2ChannelProtocolKind::R1q2 {
            return Ok(());
        }
        let negotiated = negotiated_r1q2_revision(self.offered.version, reported)?;
        self.protocol.version = negotiated;
        Ok(())
    }

    /// `acceptQ2ProFeatures` (`codec.ts`): records the server's
    /// Q2PRO revision/flags after validating the live protocol
    /// identity and flag width. Rust `protocol.version` is the
    /// wire minor (36 for Q2PRO); the feature revision lives on
    /// the codec, mirroring the TS `q2pro.features` store.
    pub fn accept_q2_pro_features(&mut self, revision: i64, flags: i64) -> Result<(), String> {
        if self.protocol.kind != Q2ChannelProtocolKind::Q2pro || !(0..=65535).contains(&flags) {
            return Err("Recorded Q2PRO features disagree with protocol identity".to_string());
        }
        self.q2pro_revision = revision;
        self.q2pro_flags = flags;
        Ok(())
    }

    /// `q2proRevision` (`codec.ts`).
    pub fn q2pro_revision(&self) -> i64 {
        self.q2pro_revision
    }

    pub fn q2pro_flags(&self) -> i64 {
        self.q2pro_flags
    }

    /// `q2proExtended` (`codec.ts`, `q2pro-fields.ts`).
    pub fn q2pro_extended(&self) -> bool {
        self.protocol.kind == Q2ChannelProtocolKind::Q2pro
            && crate::q2pro_scalars::q2pro_extensions(self.q2pro_revision, self.q2pro_flags)
    }

    /// `q2proExtendedV2` (`codec.ts`, `q2pro-fields.ts`).
    pub fn q2pro_extended_v2(&self) -> bool {
        self.protocol.kind == Q2ChannelProtocolKind::Q2pro
            && crate::q2pro_scalars::q2pro_extensions_v2(self.q2pro_revision, self.q2pro_flags)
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
            Q2ChannelProtocolKind::Rerelease
                | Q2ChannelProtocolKind::PrivateClassic
                | Q2ChannelProtocolKind::Kex
        )
    }

    /// `wideIndexes`.
    pub fn wide_indexes(&self) -> bool {
        self.protocol.version >= 1038
    }

    /// `nested`: compression envelopes resume their containing packet.
    pub fn nested<T>(
        &mut self,
        bytes: &[u8],
        read: impl FnOnce(&mut Self) -> Result<T, crate::q2_constants::ComError>,
    ) -> Result<T, crate::q2_constants::ComError> {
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

/// `decodeWithQ2Codec` (`codec.ts`): drives `begin`/`finish` around a
/// codec read closure over the codec-selected wire.
pub fn decode_with_q2_codec<T>(
    wire: &mut Q2WireCodec,
    bytes: &[u8],
    read: impl FnOnce(&mut Q2WireCodec) -> Result<T, crate::q2_constants::ComError>,
) -> Result<T, crate::q2_constants::ComError> {
    wire.begin(bytes);
    let result = read(wire);
    wire.finish()?;
    result
}

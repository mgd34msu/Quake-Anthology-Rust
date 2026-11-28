// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 codec dispatch (`Q2WireCodec` unified dispatch).
//! Port of `src/network/q2/codec.ts` (`Q2WireCodec`, `q2CodecSupport`,
//! `negotiatedR1Q2Protocol`, `decodeWithQ2Codec`) and
//! `src/network/q2/codecs/codec.ts` (`ServerDataParamsT`,
//! `FrameWriteParamsT`, `FrameHeaderT`, `ServerDataReadResultT`,
//! `ClcBatchMoveT`, `ClcUserinfoDeltaT`, `ClcClientSettingT`,
//! `ProtocolCodec`).
//!
//! The unified dispatch is the codec-selection struct in
//! [`crate::q2_wire::Q2WireCodec`] plus the codec-parameter lattice
//! below. Per-protocol kernels stay in their home modules
//! (`q2_vanilla`, `q2_r1_codec`, `q2_pro_codec`, `q2_rerelease_codec`);
//! this module is the unified parameter surface and the dispatch
//! helper layer (selection, names, checksum gate, conversions).
//!
//! Divergences: the TS `ProtocolCodec` object is a trait object with
//! method fields; here dispatch is by [`Q2ChannelProtocolKind`] and
//! the free conversions below. `Q2SzBuf` (rerelease) and `SizeBuf`
//! (vanilla/r1/q2pro) carriers stay separate; conversions bridge
//! them through the per-codec parameter structs.

use crate::q2_channel::{Q2ChannelProtocol, Q2ChannelProtocolKind};
use crate::q2_vanilla::{Q2FrameWriteParams, Q2PlayerState};
use crate::q2_wire::{q2_codec_support, q2_opcode, Q2CodecSupport, Q2WireCodec};

/// `ServerDataParamsT` (`codecs/codec.ts`): unified wire parameters.
/// Optional fields are `None` when the selected codec does not
/// write them.
#[derive(Clone, Debug)]
pub struct ServerDataParams {
    pub server_fps: Option<i32>,
    pub wire_flags: Option<i32>,
    pub protocol_revision: Option<i32>,
    pub servercount: i32,
    pub attractloop: bool,
    pub gamedir: String,
    pub clientnum: i32,
    pub clientnums: Option<Vec<i32>>,
    pub levelname: String,
    pub server_state: i32,
    pub r1q2_version: Option<i32>,
    pub r1q2_strafejump_hack: Option<bool>,
    pub q2pro_version: Option<i64>,
    pub q2pro_strafejump_hack: Option<bool>,
    pub q2pro_qw_mode: Option<bool>,
    pub q2pro_waterjump_hack: Option<bool>,
}

/// `ServerDataReadResultT` (`codecs/codec.ts`): unified read result.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerDataReadResult {
    pub server_fps: Option<i32>,
    pub wire_flags: Option<i32>,
    pub protocol_revision: Option<i32>,
    pub servercount: i32,
    pub attractloop: bool,
    pub gamedir: String,
    pub clientnum: i32,
    pub clientnums: Option<Vec<i32>>,
    pub levelname: String,
    pub server_state: i32,
    pub r1q2_version: Option<i32>,
    pub r1q2_strafejump_hack: Option<bool>,
    pub q2pro_version: Option<i64>,
    pub q2pro_strafejump_hack: Option<bool>,
    pub q2pro_qw_mode: Option<bool>,
    pub q2pro_waterjump_hack: Option<bool>,
}

/// `FrameWriteParamsT` (`codecs/codec.ts`): frame write parameters.
/// `ps_from` is `None` when the delta starts from the zero state.
#[derive(Clone, Debug)]
pub struct FrameWriteParams<'a> {
    pub framenum: i32,
    pub lastframe: i32,
    pub surpress_count: i32,
    pub areabits: &'a [u8],
    pub areabytes: usize,
    pub ps_from: Option<&'a Q2PlayerState>,
    pub ps_to: &'a Q2PlayerState,
}

/// `FrameHeaderT` (`codecs/codec.ts`): frame header read result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameHeader {
    pub areabytes: i32,
    pub serverframe: i32,
    pub deltaframe: i32,
    pub surpress_count: i32,
}

/// `ClcBatchMoveT` (`codecs/codec.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClcBatchMove {
    pub lastframe: i32,
    pub num_dups: i32,
    pub frames: Vec<ClcBatchMoveFrame>,
}

/// One batch-move frame (`ClcBatchMoveFrameT`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClcBatchMoveFrame {
    pub cmds: Vec<crate::q2_client_messages::BatchMoveFrame>,
}

/// `ClcUserinfoDeltaT` (`codecs/codec.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClcUserinfoDelta {
    pub name: String,
    pub value: String,
}

/// `ClcClientSettingT` (`codecs/codec.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClcClientSetting {
    pub index: i32,
    pub value: i32,
}

/// Codec name for a wire (`Q2WireCodec` constructor switch).
pub fn codec_name(kind: Q2ChannelProtocolKind) -> &'static str {
    match kind {
        Q2ChannelProtocolKind::Classic => "vanilla",
        Q2ChannelProtocolKind::R1q2 => "r1q2",
        Q2ChannelProtocolKind::Q2pro => "q2pro",
        Q2ChannelProtocolKind::Rerelease => "rerelease",
        Q2ChannelProtocolKind::PrivateClassic => "private-classic",
        Q2ChannelProtocolKind::Kex | Q2ChannelProtocolKind::KexDemo => "kex",
    }
}

/// `q2CodecSupport` (`codec.ts`) as kind + revision.
pub fn codec_support(kind: Q2ChannelProtocolKind, revision: u16) -> Q2CodecSupport {
    q2_codec_support(kind, revision)
}

/// `clcMoveHasChecksum` (`ProtocolCodec`): true only for vanilla.
pub fn clc_move_has_checksum(kind: Q2ChannelProtocolKind) -> bool {
    matches!(kind, Q2ChannelProtocolKind::Classic)
}

/// Per-protocol zpacket server command (q2proto `zpacket_cmd`):
/// `svc_r1q2_zpacket` for R1Q2/Q2PRO, `svc_q2repro_zpacket` for
/// Q2rePRO, `None` for vanilla and KEX (no deflated server messages).
pub fn codec_zpacket_cmd(kind: Q2ChannelProtocolKind) -> Option<u8> {
    crate::zpacket::zpacket_cmd(kind)
}

/// Frame opcode split (`codec.ts` `opcode`).
pub fn codec_opcode(kind: Q2ChannelProtocolKind, raw: u8) -> (u8, u8) {
    q2_opcode(kind, raw)
}

/// Unified dispatch struct (`Q2WireCodec` in `codec.ts`).
///
/// Selection, negotiation, feature acceptance, and the
/// `begin`/`finish`/`nested` message cycle live in the inner
/// [`Q2WireCodec`]; this wrapper is the unified codec-dispatch
/// surface for `codecs/codec.ts` (names, support, conversions, and
/// the frame-parameter helpers). Per-protocol payload kernels are
/// invoked through the conversion functions below, keeping the
/// dispatch free of duplicated wire logic.
pub struct Q2CodecDispatch {
    inner: Q2WireCodec,
}

impl Q2CodecDispatch {
    /// `new Q2WireCodec(offeredProtocol)`.
    pub fn new(protocol: Q2ChannelProtocol) -> Result<Self, String> {
        Ok(Self {
            inner: Q2WireCodec::new(protocol)?,
        })
    }

    /// Selected protocol identity.
    pub fn protocol(&self) -> Q2ChannelProtocol {
        self.inner.protocol
    }

    /// Offered protocol identity.
    pub fn offered_protocol(&self) -> Q2ChannelProtocol {
        self.inner.offered_protocol()
    }

    /// Selected codec name (`vanilla`/`r1q2`/`q2pro`/`rerelease`/`private-classic`/`kex`).
    pub fn codec_kind(&self) -> &'static str {
        self.inner.codec_kind()
    }

    /// Codec support for the selected protocol.
    pub fn support(&self) -> Q2CodecSupport {
        self.inner.support()
    }

    /// `acceptServerRevision` (R1Q2 only).
    pub fn accept_server_revision(&mut self, reported: Option<u16>) -> Result<(), String> {
        self.inner.accept_server_revision(reported)
    }

    /// `acceptQ2ProFeatures`.
    pub fn accept_q2_pro_features(&mut self, revision: i64, flags: i64) -> Result<(), String> {
        self.inner.accept_q2_pro_features(revision, flags)
    }

    /// `q2proRevision`.
    pub fn q2pro_revision(&self) -> i64 {
        self.inner.q2pro_revision()
    }

    /// Q2Pro negotiated flags.
    pub fn q2pro_flags(&self) -> i64 {
        self.inner.q2pro_flags()
    }

    /// `q2proExtended`.
    pub fn q2pro_extended(&self) -> bool {
        self.inner.q2pro_extended()
    }

    /// `q2proExtendedV2`.
    pub fn q2pro_extended_v2(&self) -> bool {
        self.inner.q2pro_extended_v2()
    }

    /// `floatingCoordinates`.
    pub fn floating_coordinates(&self) -> bool {
        self.inner.floating_coordinates()
    }

    /// `wideIndexes`.
    pub fn wide_indexes(&self) -> bool {
        self.inner.wide_indexes()
    }

    /// `opcode` split.
    pub fn opcode(&self, raw: u8) -> (u8, u8) {
        self.inner.opcode(raw)
    }

    /// `begin` (`loadMessage`).
    pub fn begin(&mut self, bytes: &[u8]) {
        self.inner.begin(bytes);
    }

    /// `finish` (`checkMessageRead`).
    pub fn finish(&self) -> Result<(), crate::q2_constants::ComError> {
        self.inner.finish()
    }

    /// `nested`: compression envelopes resume their containing packet.
    pub fn nested<T>(
        &mut self,
        bytes: &[u8],
        read: impl FnOnce(&mut Self) -> Result<T, crate::q2_constants::ComError>,
    ) -> Result<T, crate::q2_constants::ComError> {
        let previous = self.inner.message.clone();
        self.inner.begin(bytes);
        let result = read(self);
        let outcome = match result {
            Ok(value) => {
                if let Err(error) = self.inner.finish() {
                    Err(error)
                } else {
                    Ok(value)
                }
            }
            Err(error) => Err(error),
        };
        self.inner.message = previous;
        outcome
    }

    /// zpacket command of the selected codec (`zpacket_cmd`).
    pub fn zpacket_cmd(&self) -> Option<u8> {
        codec_zpacket_cmd(self.inner.protocol.kind)
    }

    /// True when `opcode` opens a zpacket for the selected codec.
    pub fn is_zpacket(&self, opcode: u8) -> bool {
        self.zpacket_cmd() == Some(opcode)
    }

    /// Server-side zpacket wrap with the selected codec's command
    /// (`q2proto_server_write_zpacket`); `None` when the codec cannot
    /// deflate or compression does not pay off.
    pub fn wrap_zpacket(&self, data: &[u8], max_out: usize) -> Option<Vec<u8>> {
        crate::zpacket::try_wrap_z_packet_for(self.inner.protocol.kind, data, max_out)
    }

    /// Inflates a zpacket body (bytes after the command byte).
    pub fn read_zpacket(&self, payload: &[u8]) -> Result<Vec<u8>, String> {
        crate::zpacket::read_z_packet_payload(payload)
    }

    /// `clcMoveHasChecksum` for the selected codec.
    pub fn clc_move_has_checksum(&self) -> bool {
        clc_move_has_checksum(self.inner.protocol.kind)
    }

    /// Borrow the inner wire codec.
    pub fn inner(&self) -> &Q2WireCodec {
        &self.inner
    }

    /// Mutably borrow the inner wire codec.
    pub fn inner_mut(&mut self) -> &mut Q2WireCodec {
        &mut self.inner
    }
}

/// `decodeWithQ2Codec` (`codec.ts`) over the unified dispatch.
pub fn decode_with_q2_dispatch<T>(
    dispatch: &mut Q2CodecDispatch,
    bytes: &[u8],
    read: impl FnOnce(&mut Q2CodecDispatch) -> Result<T, crate::q2_constants::ComError>,
) -> Result<T, crate::q2_constants::ComError> {
    dispatch.begin(bytes);
    let result = read(dispatch);
    dispatch.finish()?;
    result
}

// ---------------------------------------------------------------------------
// Unified <-> per-codec conversions (`codecs/codec.ts` parameters).

/// Vanilla `ServerDataParamsT` from the unified params.
pub fn to_vanilla_server_params(
    params: &ServerDataParams,
) -> crate::q2_vanilla::Q2ServerDataParams {
    crate::q2_vanilla::Q2ServerDataParams {
        servercount: params.servercount,
        attractloop: params.attractloop,
        gamedir: params.gamedir.clone(),
        clientnum: params.clientnum as i16,
        levelname: params.levelname.clone(),
    }
}

/// R1Q2 `ServerDataParamsT` from the unified params.
pub fn to_r1_server_params(params: &ServerDataParams) -> crate::q2_r1_codec::R1Q2ServerDataParams {
    crate::q2_r1_codec::R1Q2ServerDataParams {
        servercount: params.servercount,
        attractloop: params.attractloop,
        gamedir: params.gamedir.clone(),
        clientnum: params.clientnum as i16,
        levelname: params.levelname.clone(),
        r1q2_version: params.r1q2_version,
        strafejump_hack: params.r1q2_strafejump_hack.unwrap_or(false),
    }
}

/// Q2Pro `ServerDataParamsT` from the unified params.
pub fn to_q2pro_server_params(
    params: &ServerDataParams,
    minor_version: i64,
) -> crate::q2_pro_codec::Q2ProServerDataParams {
    crate::q2_pro_codec::Q2ProServerDataParams {
        servercount: params.servercount,
        attractloop: params.attractloop,
        gamedir: params.gamedir.clone(),
        clientnum: params.clientnum as i16,
        levelname: params.levelname.clone(),
        minor_version,
        q2pro_version: params.q2pro_version,
        wire_flags: params.wire_flags.map(|v| v as i64),
        strafejump_hack: params.q2pro_strafejump_hack.unwrap_or(false),
        qw_mode: params.q2pro_qw_mode.unwrap_or(false),
        waterjump_hack: params.q2pro_waterjump_hack.unwrap_or(false),
    }
}

/// Rerelease `ServerDataParamsT` from the unified params.
pub fn to_rerelease_server_params(
    params: &ServerDataParams,
) -> crate::q2_rerelease_codec::RereleaseServerDataParams {
    crate::q2_rerelease_codec::RereleaseServerDataParams {
        servercount: params.servercount,
        attractloop: params.attractloop,
        gamedir: params.gamedir.clone(),
        clientnum: params.clientnum,
        levelname: params.levelname.clone(),
        protocol_revision: params.protocol_revision.unwrap_or(0),
        server_state: params.server_state,
        wire_flags: params.wire_flags.unwrap_or(0),
        server_fps: params.server_fps.unwrap_or(0),
    }
}

/// Unified read result from the vanilla wire.
pub fn from_vanilla_read(read: &crate::q2_vanilla::Q2ServerDataRead) -> ServerDataReadResult {
    ServerDataReadResult {
        server_fps: None,
        wire_flags: None,
        protocol_revision: None,
        servercount: read.servercount,
        attractloop: read.attractloop,
        gamedir: read.gamedir.clone(),
        clientnum: read.clientnum as i32,
        clientnums: None,
        levelname: read.levelname.clone(),
        server_state: read.server_state,
        r1q2_version: None,
        r1q2_strafejump_hack: None,
        q2pro_version: None,
        q2pro_strafejump_hack: None,
        q2pro_qw_mode: None,
        q2pro_waterjump_hack: None,
    }
}

/// Unified read result from the R1Q2 wire.
pub fn from_r1_read(read: &crate::q2_r1_codec::R1Q2ServerData) -> ServerDataReadResult {
    ServerDataReadResult {
        server_fps: None,
        wire_flags: None,
        protocol_revision: None,
        servercount: read.servercount,
        attractloop: read.attractloop,
        gamedir: read.gamedir.clone(),
        clientnum: read.clientnum as i32,
        clientnums: None,
        levelname: read.levelname.clone(),
        server_state: 0,
        r1q2_version: Some(read.r1q2_version),
        r1q2_strafejump_hack: Some(read.strafejump_hack),
        q2pro_version: None,
        q2pro_strafejump_hack: None,
        q2pro_qw_mode: None,
        q2pro_waterjump_hack: None,
    }
}

/// Unified read result from the Q2Pro wire.
pub fn from_q2pro_read(read: &crate::q2_pro_codec::Q2ProServerData) -> ServerDataReadResult {
    ServerDataReadResult {
        server_fps: None,
        wire_flags: Some(read.wire_flags as i32),
        protocol_revision: None,
        servercount: read.servercount,
        attractloop: read.attractloop,
        gamedir: read.gamedir.clone(),
        clientnum: read.clientnum as i32,
        clientnums: None,
        levelname: read.levelname.clone(),
        server_state: read.server_state as i32,
        r1q2_version: None,
        r1q2_strafejump_hack: None,
        q2pro_version: Some(read.q2pro_version),
        q2pro_strafejump_hack: Some(read.strafejump_hack),
        q2pro_qw_mode: Some(read.qw_mode),
        q2pro_waterjump_hack: Some(read.waterjump_hack),
    }
}

/// Unified read result from the rerelease wire.
pub fn from_rerelease_read(
    read: &crate::q2_rerelease_codec::RereleaseServerData,
) -> ServerDataReadResult {
    ServerDataReadResult {
        server_fps: Some(read.server_fps),
        wire_flags: Some(read.wire_flags),
        protocol_revision: Some(read.protocol_revision),
        servercount: read.servercount,
        attractloop: read.attractloop,
        gamedir: read.gamedir.clone(),
        clientnum: read.clientnum,
        clientnums: None,
        levelname: read.levelname.clone(),
        server_state: read.server_state,
        r1q2_version: None,
        r1q2_strafejump_hack: None,
        q2pro_version: None,
        q2pro_strafejump_hack: None,
        q2pro_qw_mode: None,
        q2pro_waterjump_hack: None,
    }
}

/// Unified batch-move result from the client-message wire.
pub fn from_batch_move(batch: &crate::q2_client_messages::BatchMove) -> ClcBatchMove {
    ClcBatchMove {
        lastframe: batch.lastframe,
        num_dups: batch.num_dups,
        frames: batch
            .frames
            .iter()
            .map(|frame| ClcBatchMoveFrame {
                cmds: vec![crate::q2_client_messages::BatchMoveFrame {
                    cmds: frame.cmds.clone(),
                }],
            })
            .collect(),
    }
}

/// Frame-write helpers: the vanilla `Q2FrameWriteParams` from unified.
pub fn to_vanilla_frame_params<'a>(params: &FrameWriteParams<'a>) -> Q2FrameWriteParams<'a> {
    Q2FrameWriteParams {
        framenum: params.framenum,
        lastframe: params.lastframe,
        suppress_count: params.surpress_count as u8,
        areabits: params.areabits,
        ps_from: params.ps_from,
        ps_to: params.ps_to,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zpacket::{SVC_Q2REPRO_ZPACKET, SVC_R1Q2_ZPACKET};

    #[test]
    fn dispatch_zpacket_cmd_per_protocol() {
        let cases = [
            (Q2ChannelProtocolKind::Classic, 34u16, None),
            (Q2ChannelProtocolKind::R1q2, 35, Some(SVC_R1Q2_ZPACKET)),
            (Q2ChannelProtocolKind::Q2pro, 36, Some(SVC_R1Q2_ZPACKET)),
            (
                Q2ChannelProtocolKind::Rerelease,
                1038,
                Some(SVC_Q2REPRO_ZPACKET),
            ),
            (
                Q2ChannelProtocolKind::PrivateClassic,
                4038,
                Some(SVC_Q2REPRO_ZPACKET),
            ),
            (Q2ChannelProtocolKind::Kex, 2023, None),
        ];

        let mut payload = vec![10u8, 2];
        payload.extend(std::iter::repeat_n(b'q', 160));
        payload.push(0);

        for (kind, version, expected_cmd) in cases {
            let dispatch = Q2CodecDispatch::new(Q2ChannelProtocol { kind, version }).unwrap();
            assert_eq!(dispatch.zpacket_cmd(), expected_cmd);
            assert_eq!(codec_zpacket_cmd(kind), expected_cmd);
            match expected_cmd {
                Some(cmd) => {
                    assert!(dispatch.is_zpacket(cmd));
                    let other = if cmd == SVC_R1Q2_ZPACKET {
                        SVC_Q2REPRO_ZPACKET
                    } else {
                        SVC_R1Q2_ZPACKET
                    };
                    assert!(!dispatch.is_zpacket(other));
                    let wrapped = dispatch.wrap_zpacket(&payload, 1400).unwrap();
                    assert_eq!(wrapped[0], cmd);
                    let decoded = dispatch.read_zpacket(&wrapped[1..]).unwrap();
                    assert_eq!(decoded, payload);
                }
                None => {
                    assert!(!dispatch.is_zpacket(SVC_R1Q2_ZPACKET));
                    assert!(!dispatch.is_zpacket(SVC_Q2REPRO_ZPACKET));
                    assert!(dispatch.wrap_zpacket(&payload, 1400).is_none());
                }
            }
        }
    }
}

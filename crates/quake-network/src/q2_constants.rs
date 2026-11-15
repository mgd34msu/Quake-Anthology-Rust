// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 protocol constants.
//! Pure tables from `src/network/q2/constants.ts`:
//! protocol versions, EPS/CM/U/PS bits, SvcOpsT/ClcOpsT
//! opcodes, ports, and size limits.

/// Protocol versions.
pub const PROTOCOL_VERSION: i32 = 34;
pub const PROTOCOL_VERSION_RERELEASE: i32 = 1038;
pub const PROTOCOL_VERSION_RERELEASE_CLASSIC: i32 = 4038;
pub const PROTOCOL_VERSION_R1Q2: i32 = 35;
pub const PROTOCOL_VERSION_R1Q2_MINIMUM: i32 = 1903;
pub const PROTOCOL_VERSION_R1Q2_UCMD: i32 = 1904;
pub const PROTOCOL_VERSION_R1Q2_LONG_SOLID: i32 = 1905;
pub const PROTOCOL_VERSION_R1Q2_CURRENT: i32 = 1905;
pub const PROTOCOL_VERSION_Q2PRO: i32 = 36;
pub const PROTOCOL_VERSION_Q2PRO_MINIMUM: i32 = 1015;
pub const PROTOCOL_VERSION_Q2PRO_SERVER_STATE: i32 = 1019;
pub const PROTOCOL_VERSION_Q2PRO_CURRENT: i32 = PROTOCOL_VERSION_Q2PRO_SERVER_STATE;
/// Ports / limits.
pub const PORT_MASTER: i32 = 27900;
pub const PORT_CLIENT: i32 = 27901;
pub const PORT_SERVER: i32 = 27910;
pub const PORT_ANY: i32 = -1;
pub const MAX_MSGLEN: usize = 1400;
pub const PACKET_HEADER: usize = 10;
pub const UPDATE_BACKUP: usize = 16;
pub const UPDATE_MASK: usize = UPDATE_BACKUP - 1;
/// Errors.
pub const ERR_FATAL: i32 = 0;
pub const ERR_DROP: i32 = 1;
pub const ERR_QUIT: i32 = 2;

/// `ComError`.
#[derive(Clone, Debug, PartialEq)]
pub struct ComError {
    pub code: i32,
    pub message: String,
}

impl ComError {
    pub fn new(code: i32, message: String) -> Self {
        Self { code, message }
    }
}

impl std::fmt::Display for ComError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ComError {}

/// EPS bits (extended playerstate).
pub const EPS_GUNOFFSET: i32 = 1 << 0;
pub const EPS_GUNANGLES: i32 = 1 << 1;
pub const EPS_M_VELOCITY2: i32 = 1 << 2;
pub const EPS_M_ORIGIN2: i32 = 1 << 3;
pub const EPS_VIEWANGLE2: i32 = 1 << 4;
pub const EPS_STATS: i32 = 1 << 5;

/// Server opcodes (`SvcOpsT`).
pub const SVC_BAD: i32 = 0;
pub const SVC_MUZZLEFLASH: i32 = 1;
pub const SVC_MUZZLEFLASH2: i32 = 2;
pub const SVC_TEMP_ENTITY: i32 = 3;
pub const SVC_LAYOUT: i32 = 4;
pub const SVC_INVENTORY: i32 = 5;
pub const SVC_NOP: i32 = 6;
pub const SVC_DISCONNECT: i32 = 7;
pub const SVC_RECONNECT: i32 = 8;
pub const SVC_SOUND: i32 = 9;
pub const SVC_PRINT: i32 = 10;
pub const SVC_STUFFTEXT: i32 = 11;
pub const SVC_SERVERDATA: i32 = 12;
pub const SVC_CONFIGSTRING: i32 = 13;
pub const SVC_SPAWNBASELINE: i32 = 14;
pub const SVC_CENTERPRINT: i32 = 15;
pub const SVC_DOWNLOAD: i32 = 16;
pub const SVC_PLAYERINFO: i32 = 17;
pub const SVC_PACKETENTITIES: i32 = 18;
pub const SVC_DELTAPACKETENTITIES: i32 = 19;
pub const SVC_FRAME: i32 = 20;
pub const SVC_ZPACKET: i32 = 21;

/// Client opcodes (`ClcOpsT`).
pub const CLC_BAD: i32 = 0;
pub const CLC_NOP: i32 = 1;
pub const CLC_MOVE: i32 = 2;
pub const CLC_USERINFO: i32 = 3;
pub const CLC_STRINGCMD: i32 = 4;
pub const CLC_R1Q2_SETTING: i32 = 5;
pub const CLC_Q2PRO_MOVE_NODELTA: i32 = 10;

/// Command bits.
pub const CM_ANGLE1: i32 = 1 << 0;
pub const CM_ANGLE2: i32 = 1 << 1;
pub const CM_ANGLE3: i32 = 1 << 2;
pub const CM_FORWARD: i32 = 1 << 3;
pub const CM_SIDE: i32 = 1 << 4;
pub const CM_UP: i32 = 1 << 5;
pub const CM_BUTTONS: i32 = 1 << 6;
pub const CM_IMPULSE: i32 = 1 << 7;

/// Entity update bits.
pub const U_ORIGIN1: i32 = 1 << 0;
pub const U_ORIGIN2: i32 = 1 << 1;
pub const U_ANGLE2: i32 = 1 << 2;
pub const U_ANGLE3: i32 = 1 << 3;
pub const U_FRAME8: i32 = 1 << 4;
pub const U_EVENT: i32 = 1 << 5;
pub const U_REMOVE: i32 = 1 << 6;
pub const U_MOREBITS1: i32 = 1 << 7;
pub const U_NUMBER16: i32 = 1 << 8;
pub const U_ORIGIN3: i32 = 1 << 9;
pub const U_ANGLE1: i32 = 1 << 10;
pub const U_MODEL: i32 = 1 << 11;
pub const U_RENDERFX8: i32 = 1 << 12;
pub const U_EFFECTS8: i32 = 1 << 14;
pub const U_MOREBITS2: i32 = 1 << 15;
pub const U_SKIN8: i32 = 1 << 16;
pub const U_FRAME16: i32 = 1 << 17;
pub const U_RENDERFX16: i32 = 1 << 18;
pub const U_EFFECTS16: i32 = 1 << 19;
pub const U_MODEL2: i32 = 1 << 20;
pub const U_MODEL3: i32 = 1 << 21;
pub const U_MODEL4: i32 = 1 << 22;
pub const U_MOREBITS3: i32 = 1 << 23;
pub const U_OLDORIGIN: i32 = 1 << 24;
pub const U_SKIN16: i32 = 1 << 25;
pub const U_SOUND: i32 = 1 << 26;
pub const U_SOLID: i32 = 1 << 27;

/// Playerstate bits.
pub const PS_M_TYPE: i32 = 1 << 0;
pub const PS_M_ORIGIN: i32 = 1 << 1;
pub const PS_M_VELOCITY: i32 = 1 << 2;
pub const PS_M_TIME: i32 = 1 << 3;
pub const PS_M_FLAGS: i32 = 1 << 4;
pub const PS_M_GRAVITY: i32 = 1 << 5;
pub const PS_M_DELTA_ANGLES: i32 = 1 << 6;
pub const PS_VIEWOFFSET: i32 = 1 << 7;
pub const PS_VIEWANGLES: i32 = 1 << 8;
pub const PS_KICKANGLES: i32 = 1 << 9;
pub const PS_BLEND: i32 = 1 << 10;
pub const PS_FOV: i32 = 1 << 11;
pub const PS_WEAPONINDEX: i32 = 1 << 12;
pub const PS_WEAPONFRAME: i32 = 1 << 13;
pub const PS_RDFLAGS: i32 = 1 << 14;
pub const PS_RR_VIEWHEIGHT: i32 = 1 << 15;

/// Q2 is the classic wire only (no higher entity numbering).
pub const Q2_MAX_ENTITY: i32 = 1024;

#[cfg(test)]
mod q2_constants_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!((PROTOCOL_VERSION, PROTOCOL_VERSION_Q2PRO_CURRENT), (34, 1019));
        assert_eq!(SVC_FRAME, 20);
        assert_eq!(SVC_ZPACKET, 21);
        assert_eq!(CLC_Q2PRO_MOVE_NODELTA, 10);
        assert_eq!(U_SOLID, 1 << 27);
        assert_eq!(PS_RR_VIEWHEIGHT, 1 << 15);
        assert_eq!((UPDATE_BACKUP, UPDATE_MASK), (16, 15));
        let error = ComError::new(ERR_DROP, "x".to_string());
        assert_eq!(error.code, 1);
    }
}

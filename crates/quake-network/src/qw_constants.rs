// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld constants.
//! Pure tables from `src/network/q1/qw-constants.ts`:
//! connection letters, `SvcOpsT`/`ClcOpsT` opcodes, PF_/CM_/U_
//! bit tables, print levels, temp-entity ids, and the QW entity,
//! packet-entity, and usercmd default structs.

use crate::q1_constants::{ENTALPHA_DEFAULT, ENTSCALE_DEFAULT};

/// Protocol version and check hash.
pub const PROTOCOL_VERSION: i32 = 28;
pub const QW_CHECK_HASH: i32 = 0x5157;
/// Ports.
pub const PORT_CLIENT: i32 = 27001;
pub const PORT_MASTER: i32 = 27000;
pub const PORT_SERVER: i32 = 27500;
/// Connection letters.
pub const S2C_CHALLENGE: u8 = b'c';
pub const S2C_CONNECTION: u8 = b'j';
pub const A2A_PING: u8 = b'k';
pub const A2A_ACK: u8 = b'l';
pub const A2A_NACK: u8 = b'm';
pub const A2A_ECHO: u8 = b'e';
pub const A2C_PRINT: u8 = b'n';
pub const S2M_HEARTBEAT: u8 = b'a';
pub const A2C_CLIENT_COMMAND: u8 = b'B';
pub const S2M_SHUTDOWN: u8 = b'C';

/// Server opcodes (QW `SvcOpsT`).
pub const SVC_BAD: i32 = 0;
pub const SVC_NOP: i32 = 1;
pub const SVC_DISCONNECT: i32 = 2;
pub const SVC_UPDATESTAT: i32 = 3;
pub const SVC_SETVIEW: i32 = 5;
pub const SVC_SOUND: i32 = 6;
pub const SVC_PRINT: i32 = 8;
pub const SVC_STUFFTEXT: i32 = 9;
pub const SVC_SETANGLE: i32 = 10;
pub const SVC_SERVERDATA: i32 = 11;
pub const SVC_LIGHTSTYLE: i32 = 12;
pub const SVC_UPDATEFRAGS: i32 = 14;
pub const SVC_STOPSOUND: i32 = 16;
pub const SVC_DAMAGE: i32 = 19;
pub const SVC_SPAWNSTATIC: i32 = 20;
pub const SVC_SPAWNBASELINE: i32 = 22;
pub const SVC_TEMP_ENTITY: i32 = 23;
pub const SVC_SETPAUSE: i32 = 24;
pub const SVC_CENTERPRINT: i32 = 26;
pub const SVC_KILLEDMONSTER: i32 = 27;
pub const SVC_FOUNDSECRET: i32 = 28;
pub const SVC_SPAWNSTATICSOUND: i32 = 29;
pub const SVC_INTERMISSION: i32 = 30;
pub const SVC_FINALE: i32 = 31;
pub const SVC_CDTRACK: i32 = 32;
pub const SVC_SELLSCREEN: i32 = 33;
pub const SVC_SMALLKICK: i32 = 34;
pub const SVC_BIGKICK: i32 = 35;
pub const SVC_UPDATEPING: i32 = 36;
pub const SVC_UPDATEENTERTIME: i32 = 37;
pub const SVC_UPDATESTATLONG: i32 = 38;
pub const SVC_MUZZLEFLASH: i32 = 39;
pub const SVC_UPDATEUSERINFO: i32 = 40;
pub const SVC_DOWNLOAD: i32 = 41;
pub const SVC_PLAYERINFO: i32 = 42;
pub const SVC_NAILS: i32 = 43;
pub const SVC_CHOKECOUNT: i32 = 44;
pub const SVC_MODELLIST: i32 = 45;
pub const SVC_SOUNDLIST: i32 = 46;
pub const SVC_PACKETENTITIES: i32 = 47;
pub const SVC_DELTAPACKETENTITIES: i32 = 48;
pub const SVC_MAXSPEED: i32 = 49;
pub const SVC_ENTGRAVITY: i32 = 50;
pub const SVC_SETINFO: i32 = 51;
pub const SVC_SERVERINFO: i32 = 52;
pub const SVC_UPDATEPL: i32 = 53;

/// Client opcodes (QW `ClcOpsT`).
pub const CLC_BAD: i32 = 0;
pub const CLC_NOP: i32 = 1;
pub const CLC_MOVE: i32 = 3;
pub const CLC_STRINGCMD: i32 = 4;
pub const CLC_DELTA: i32 = 5;
pub const CLC_TMOVE: i32 = 6;
pub const CLC_UPLOAD: i32 = 7;

/// Player flags (PF_).
pub const PF_MSEC: i32 = 1 << 0;
pub const PF_COMMAND: i32 = 1 << 1;
pub const PF_VELOCITY1: i32 = 1 << 2;
pub const PF_VELOCITY2: i32 = 1 << 3;
pub const PF_VELOCITY3: i32 = 1 << 4;
pub const PF_MODEL: i32 = 1 << 5;
pub const PF_SKINNUM: i32 = 1 << 6;
pub const PF_EFFECTS: i32 = 1 << 7;
pub const PF_WEAPONFRAME: i32 = 1 << 8;
pub const PF_DEAD: i32 = 1 << 9;
pub const PF_GIB: i32 = 1 << 10;
pub const PF_NOGRAV: i32 = 1 << 11;

/// Command bits (CM_).
pub const CM_ANGLE1: i32 = 1 << 0;
pub const CM_ANGLE3: i32 = 1 << 1;
pub const CM_FORWARD: i32 = 1 << 2;
pub const CM_SIDE: i32 = 1 << 3;
pub const CM_UP: i32 = 1 << 4;
pub const CM_BUTTONS: i32 = 1 << 5;
pub const CM_IMPULSE: i32 = 1 << 6;
pub const CM_ANGLE2: i32 = 1 << 7;

/// Entity update bits (QW).
pub const U_ORIGIN1: i32 = 1 << 9;
pub const U_ORIGIN2: i32 = 1 << 10;
pub const U_ORIGIN3: i32 = 1 << 11;
pub const U_ANGLE2: i32 = 1 << 12;
pub const U_FRAME: i32 = 1 << 13;
pub const U_REMOVE: i32 = 1 << 14;
pub const U_MOREBITS: i32 = 1 << 15;
pub const U_ANGLE1: i32 = 1 << 0;
pub const U_ANGLE3: i32 = 1 << 1;
pub const U_MODEL: i32 = 1 << 2;
pub const U_COLORMAP: i32 = 1 << 3;
pub const U_SKIN: i32 = 1 << 4;
pub const U_EFFECTS: i32 = 1 << 5;
pub const U_SOLID: i32 = 1 << 6;

/// Sound bits (QW).
pub const SND_VOLUME: i32 = 1 << 15;
pub const SND_ATTENUATION: i32 = 1 << 14;

/// Print levels.
pub const PRINT_LOW: i32 = 0;
pub const PRINT_MEDIUM: i32 = 1;
pub const PRINT_HIGH: i32 = 2;
pub const PRINT_CHAT: i32 = 3;

/// Temp-entity ids (QW).
pub const TE_SPIKE: i32 = 0;
pub const TE_SUPERSPIKE: i32 = 1;
pub const TE_GUNSHOT: i32 = 2;
pub const TE_EXPLOSION: i32 = 3;
pub const TE_TAREXPLOSION: i32 = 4;
pub const TE_LIGHTNING1: i32 = 5;
pub const TE_LIGHTNING2: i32 = 6;
pub const TE_WIZSPIKE: i32 = 7;
pub const TE_KNIGHTSPIKE: i32 = 8;
pub const TE_LIGHTNING3: i32 = 9;
pub const TE_LAVASPLASH: i32 = 10;
pub const TE_TELEPORT: i32 = 11;
pub const TE_BLOOD: i32 = 12;
pub const TE_LIGHTNINGBLOOD: i32 = 13;

/// Limits.
pub const MAX_CLIENTS: usize = 32;
pub const UPDATE_BACKUP: usize = 64;
pub const UPDATE_MASK: usize = UPDATE_BACKUP - 1;
pub const MAX_PACKET_ENTITIES: usize = 64;

/// QW entity state (`QwEntityStateT`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QwEntityState {
    pub number: i32,
    pub flags: i32,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub modelindex: i32,
    pub frame: i32,
    pub colormap: i32,
    pub skinnum: i32,
    pub effects: i32,
}

impl QwEntityState {
    /// `clear()` resets alpha/scale to their defaults.
    pub fn cleared(&mut self) {
        *self = QwEntityState::default();
    }

    /// `copyFrom`.
    pub fn copy_from(&mut self, from: &QwEntityState) {
        *self = from.clone();
    }
}

/// Packet entities (`PacketEntitiesT`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PacketEntities {
    pub num_entities: usize,
    pub entities: Vec<QwEntityState>,
}

impl PacketEntities {
    pub fn new() -> Self {
        Self {
            num_entities: 0,
            entities: (0..MAX_PACKET_ENTITIES)
                .map(|_| QwEntityState::default())
                .collect(),
        }
    }
}

/// QW usercmd (`QwUsercmdT`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QwUsercmd {
    pub msec: i32,
    pub angles: [f64; 3],
    pub forwardmove: i32,
    pub sidemove: i32,
    pub upmove: i32,
    pub buttons: i32,
    pub impulse: i32,
}

/// Default alpha/scale accessors for a QW entity.
pub fn qw_entity_alpha() -> f64 {
    ENTALPHA_DEFAULT as f64
}

/// Default scale for a QW entity.
pub fn qw_entity_scale() -> f64 {
    ENTSCALE_DEFAULT
}

#[cfg(test)]
mod qw_constants_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!((PROTOCOL_VERSION, QW_CHECK_HASH), (28, 0x5157));
        assert_eq!((S2C_CHALLENGE, A2A_PING, A2C_PRINT), (b'c', b'k', b'n'));
        assert_eq!(SVC_UPDATEPL, 53);
        assert_eq!(CLC_TMOVE, 6);
        assert_eq!(U_REMOVE, 1 << 14);
        assert_eq!(PRINT_CHAT, 3);
        assert_eq!((UPDATE_BACKUP, UPDATE_MASK), (64, 63));
    }

    #[test]
    fn defaults() {
        let mut entity = QwEntityState::default();
        entity.number = 9;
        entity.cleared();
        assert_eq!(entity.number, 0);
        assert_eq!(qw_entity_alpha(), 0.0);
        assert_eq!(qw_entity_scale(), 16.0);
        let packets = PacketEntities::new();
        assert_eq!(packets.entities.len(), MAX_PACKET_ENTITIES);
        let cmd = QwUsercmd::default();
        assert_eq!(cmd.msec, 0);
    }
}

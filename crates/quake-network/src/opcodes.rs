// SPDX-License-Identifier: GPL-2.0-or-later
//! Server/client opcode tables.
//! Port of Q1 `SvcOpsT`, Q2 `SvcOpsT`/`ClcOpsT`, Q3 `ServerOpcode`.

/// Q1 server opcodes (NetQuake + QuakeWorld + wide/extra).
/// Values match the classic `SvcOpsT` ordering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Q1Svc {
    Bad = 0,
    Unused1 = 1,
    Print = 2,
    Stufftext = 3,
    Serverinfo = 4,
    Updating = 5,
    Signon = 6,
    Centerprint = 7,
    Nack = 8,
    Playerskin = 9,
    Tempentity = 10,
    Getcvars = 11,
    Modifyskin = 12,
    Cutscene = 13,
    Clientdata = 14,
    Weaponsound = 15,
    Particle = 16,
    Sound = 17,
    Setpause = 18,
    Particlename = 19,
    Baseline = 20,
    Signonbuffer = 21,
    Spawnstatic = 22,
    Spawnstaticsound = 23,
    Centerprint2 = 24,
    BufferMessage = 25,
    Wall = 26,
    Fade = 27,
    Clientdata2 = 28,
    Print2 = 29,
    Stufftext2 = 30,
    Updating2 = 31,
    Getcvars2 = 32,
    Packetentities = 33,
    Stringcmd = 34,
    Deltapacketentities = 35,
    Nack2 = 36,
    Particle2 = 37,
    Particle3 = 38,
    Particle4 = 39,
    Spawnbaseline2 = 40,
    Spawnstatic2 = 41,
    Spawnstaticsound2 = 42,
    UpdateNamed = 255,
}

impl Q1Svc {
    pub fn name(&self) -> &'static str {
        match self {
            Q1Svc::Print => "svc_print",
            Q1Svc::Stufftext => "svc_stufftext",
            Q1Svc::Serverinfo => "svc_serverinfo",
            Q1Svc::Signon => "svc_signon",
            Q1Svc::Centerprint => "svc_centerprint",
            Q1Svc::Tempentity => "svc_temp_entity",
            Q1Svc::Clientdata => "svc_clientdata",
            Q1Svc::Sound => "svc_sound",
            Q1Svc::Baseline => "svc_spawnbaseline",
            Q1Svc::Spawnstatic => "svc_spawnstatic",
            _ => "svc_unknown",
        }
    }
}

/// Q2 server opcodes (`SvcOpsT` in `src/network/q2/constants.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Q2Svc {
    Bad = 0,
    Muzzleflash = 1,
    Muzzleflash2 = 2,
    TempEntity = 3,
    Layout = 4,
    Inventory = 5,
    Nop = 6,
    Disconnect = 7,
    Reconnect = 8,
    Sound = 9,
    Print = 10,
    Stufftext = 11,
    Serverdata = 12,
    Configstring = 13,
    Spawnbaseline = 14,
    Centerprint = 15,
    Download = 16,
    Playerinfo = 17,
    Packetentities = 18,
    Deltapacketentities = 19,
    Frame = 20,
}

/// Q2 client ops (`ClcOpsT`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Q2Clc {
    Bad = 0,
    Nop = 1,
    Move = 2,
    Userinfo = 3,
    Stringcmd = 4,
    R1q2Setting = 5,
    Q2proMoveNodelta = 10,
}

/// Q3 server opcodes (`ServerOpcode` in `src/network/q3/server-message.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Q3Server {
    Bad = 0,
    Nop = 1,
    Gamestate = 2,
    Configstring = 3,
    Baseline = 4,
    Command = 5,
    Download = 6,
    Snapshot = 7,
    Eof = 8,
}

pub const Q3_ENTITY_SENTINEL: usize = 1023;
pub const Q3_MAX_CONFIGSTRINGS: usize = 1024;
pub const Q3_MAX_GAMESTATE_CHARS: usize = 16000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_match_sources() {
        assert_eq!(Q2Svc::Frame as u8, 20);
        assert_eq!(Q2Clc::Move as u8, 2);
        assert_eq!(Q3Server::Snapshot as u8, 7);
        assert_eq!(Q3Server::Eof as u8, 8);
        assert_eq!(Q1Svc::Spawnstatic as u8, 22);
    }
}

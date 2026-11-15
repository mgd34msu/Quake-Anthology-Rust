// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM client state syscall model.
//! Port of the model in
//! `src/compat/qvm/client-state-syscalls.ts`
//! (`qvmClientStateSyscall`): cgame/UI state traps and the
//! UI configstring index bound. Record writing stays host-bound.

/// `CG_GETGAMESTATE` trap number.
pub const CG_GETGAMESTATE: i32 = 50;

/// `CG_GETCURRENTSNAPSHOTNUMBER` trap number.
pub const CG_GETCURRENTSNAPSHOTNUMBER: i32 = 51;

/// `CG_GETSNAPSHOT` trap number.
pub const CG_GETSNAPSHOT: i32 = 52;

/// `CG_GETSERVERCOMMAND` trap number.
pub const CG_GETSERVERCOMMAND: i32 = 53;

/// `CG_GETCURRENTCMDNUMBER` trap number.
pub const CG_GETCURRENTCMDNUMBER: i32 = 54;

/// `CG_GETUSERCMD` trap number.
pub const CG_GETUSERCMD: i32 = 55;

/// `CG_SETUSERCMDVALUE` trap number.
pub const CG_SETUSERCMDVALUE: i32 = 56;

/// `UI_GETCONFIGSTRING` trap number.
pub const UI_GETCONFIGSTRING: i32 = 45;

/// Configstring count.
pub const CONFIGSTRING_COUNT: i32 = 1024;

/// `UI_GETCONFIGSTRING` index check (returns whether the read happens).
pub fn configstring_reads(index: i32) -> bool {
    (0..CONFIGSTRING_COUNT).contains(&index)
}

/// Client state trap kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientStateTrap {
    GameState,
    CurrentSnapshotNumber,
    Snapshot,
    ServerCommand,
    CurrentCommandNumber,
    UserCommand,
    SetUserCommandValue,
}

impl ClientStateTrap {
    pub fn from_code(code: i32) -> Option<Self> {
        match code {
            CG_GETGAMESTATE => Some(ClientStateTrap::GameState),
            CG_GETCURRENTSNAPSHOTNUMBER => Some(ClientStateTrap::CurrentSnapshotNumber),
            CG_GETSNAPSHOT => Some(ClientStateTrap::Snapshot),
            CG_GETSERVERCOMMAND => Some(ClientStateTrap::ServerCommand),
            CG_GETCURRENTCMDNUMBER => Some(ClientStateTrap::CurrentCommandNumber),
            CG_GETUSERCMD => Some(ClientStateTrap::UserCommand),
            CG_SETUSERCMDVALUE => Some(ClientStateTrap::SetUserCommandValue),
            _ => None,
        }
    }

    pub fn code(self) -> i32 {
        match self {
            ClientStateTrap::GameState => CG_GETGAMESTATE,
            ClientStateTrap::CurrentSnapshotNumber => CG_GETCURRENTSNAPSHOTNUMBER,
            ClientStateTrap::Snapshot => CG_GETSNAPSHOT,
            ClientStateTrap::ServerCommand => CG_GETSERVERCOMMAND,
            ClientStateTrap::CurrentCommandNumber => CG_GETCURRENTCMDNUMBER,
            ClientStateTrap::UserCommand => CG_GETUSERCMD,
            ClientStateTrap::SetUserCommandValue => CG_SETUSERCMDVALUE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_state_traps() {
        assert_eq!(ClientStateTrap::from_code(50), Some(ClientStateTrap::GameState));
        assert_eq!(
            ClientStateTrap::from_code(56),
            Some(ClientStateTrap::SetUserCommandValue)
        );
        assert_eq!(ClientStateTrap::from_code(49), None);
        assert_eq!(
            ClientStateTrap::UserCommand.code(),
            CG_GETUSERCMD
        );
        assert!(configstring_reads(0));
        assert!(configstring_reads(1023));
        assert!(!configstring_reads(1024));
        assert!(!configstring_reads(-1));
    }
}

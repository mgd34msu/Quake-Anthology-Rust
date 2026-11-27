// SPDX-License-Identifier: GPL-2.0-or-later
//! NetQuake private message reader.
//! Port of `NetQuakeDecoder.readPrivate` in
//! `src/network/q1/netquake.ts`: the donor-private rerelease
//! opcodes (botchat, spawned-monster, set-views, ping,
//! social, player-info, raw-print, server-vars, sequence,
//! chat, level-completed, back-to-lobby, prompts).

use crate::coord::MessageReader;

/// One private message.
#[derive(Clone, Debug, PartialEq)]
pub enum PrivateMessage {
    Botchat(String),
    SpawnedMonster(i32),
    SetViews(i32),
    Ping { slot: i32, value: i32 },
    Social { slot: i32, value: String },
    PlayerInfo { slot: i32, value: String },
    RawPrint(String),
    ServerVars(String),
    Sequence(i32),
    Chat(String),
    LevelCompleted,
    BackToLobby,
    PromptBegin { text: String, choices: i32 },
    PromptChoice { text: String, impulse: i32 },
    PromptClear,
}

/// `readPrivate` (only when donor-private layout is
/// identified).
pub fn read_private(reader: &mut MessageReader<'_>, op: u8) -> Result<PrivateMessage, String> {
    let message = match op {
        38 => PrivateMessage::Botchat(reader.string(2047)),
        39 => PrivateMessage::SpawnedMonster(reader.byte() as i32),
        45 => PrivateMessage::SetViews(reader.byte() as i32),
        46 => PrivateMessage::Ping {
            slot: reader.byte() as i32,
            value: reader.short() as i32,
        },
        47 => PrivateMessage::Social {
            slot: reader.byte() as i32,
            value: reader.string(2047),
        },
        48 => PrivateMessage::PlayerInfo {
            slot: reader.byte() as i32,
            value: reader.string(2047),
        },
        49 => PrivateMessage::RawPrint(reader.string(2047)),
        50 => PrivateMessage::ServerVars(reader.string(2047)),
        51 => PrivateMessage::Sequence(reader.long()),
        53 => PrivateMessage::Chat(reader.string(2047)),
        54 => PrivateMessage::LevelCompleted,
        55 => PrivateMessage::BackToLobby,
        57 => match reader.byte() {
            0 => PrivateMessage::PromptBegin {
                text: reader.string(2047),
                choices: reader.byte() as i32,
            },
            1 => PrivateMessage::PromptChoice {
                text: reader.string(2047),
                impulse: reader.byte() as i32,
            },
            2 => PrivateMessage::PromptClear,
            sub => return Err(format!("Unknown private prompt {sub}")),
        },
        _ => return Err(format!("Unknown service {op}")),
    };
    if reader.badread {
        return Err("Truncated message".to_string());
    }
    Ok(message)
}

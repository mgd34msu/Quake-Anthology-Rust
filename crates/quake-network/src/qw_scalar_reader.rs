// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld scalar message reader.
//! Pure core of the scalar decode arms in
//! `QuakeWorldDecoder.decode` in
//! `src/network/q1/quakeworld.ts`, mirroring the writers in
//! `qw_scalars.rs`.

use crate::coord::MessageReader;

/// One scalar message.
#[derive(Clone, Debug, PartialEq)]
pub enum QwDecodedMessage {
    Nop,
    Disconnect,
    Stat {
        index: i32,
        value: i32,
    },
    SetView {
        entity: i32,
    },
    Print {
        level: i32,
        text: String,
    },
    Stufftext(String),
    LightStyle {
        index: i32,
        value: String,
    },
    Frags {
        slot: i32,
        value: i32,
    },
    StopSound {
        entity: i32,
        channel: i32,
    },
    Damage {
        armor: i32,
        blood: i32,
    },
    Pause(bool),
    CenterPrint(String),
    KilledMonster,
    FoundSecret,
    CdTrack(i32),
    SellScreen,
    Ping {
        slot: i32,
        value: i32,
    },
    EnterTime {
        slot: i32,
        value: f64,
    },
    MuzzleFlash {
        entity: i32,
    },
    Userinfo {
        slot: i32,
        user_id: i32,
        value: String,
    },
    ChokeCount(i32),
    MaxSpeed(f64),
    EntityGravity(f64),
    SetInfo {
        slot: i32,
        key: String,
        value: String,
    },
    ServerInfo {
        key: String,
        value: String,
    },
    PacketLoss {
        slot: i32,
        value: i32,
    },
}

/// `QuakeWorldDecoder.decode` scalar arms.
pub fn decode_quake_world_scalar(
    reader: &mut MessageReader<'_>,
) -> Result<Option<QwDecodedMessage>, String> {
    let op = reader.byte();
    Ok(match op {
        1 => Some(QwDecodedMessage::Nop),
        2 => Some(QwDecodedMessage::Disconnect),
        3 => Some(QwDecodedMessage::Stat {
            index: reader.byte() as i32,
            value: reader.byte() as i32,
        }),
        38 => Some(QwDecodedMessage::Stat {
            index: reader.byte() as i32,
            value: reader.long(),
        }),
        5 => Some(QwDecodedMessage::SetView {
            entity: reader.short() as u32 as i32 & 65535,
        }),
        8 => Some(QwDecodedMessage::Print {
            level: reader.byte() as i32,
            text: reader.string(2047),
        }),
        9 => Some(QwDecodedMessage::Stufftext(reader.string(2047))),
        12 => Some(QwDecodedMessage::LightStyle {
            index: reader.byte() as i32,
            value: reader.string(2047),
        }),
        14 => Some(QwDecodedMessage::Frags {
            slot: reader.byte() as i32,
            value: reader.short() as i32,
        }),
        16 => {
            let word = reader.short() as u32 as i32 & 65535;
            Some(QwDecodedMessage::StopSound {
                entity: word >> 3,
                channel: word & 7,
            })
        }
        19 => Some(QwDecodedMessage::Damage {
            armor: reader.byte() as i32,
            blood: reader.byte() as i32,
        }),
        24 => Some(QwDecodedMessage::Pause(reader.byte() != 0)),
        26 => Some(QwDecodedMessage::CenterPrint(reader.string(2047))),
        27 => Some(QwDecodedMessage::KilledMonster),
        28 => Some(QwDecodedMessage::FoundSecret),
        32 => Some(QwDecodedMessage::CdTrack(reader.byte() as i32)),
        33 => Some(QwDecodedMessage::SellScreen),
        36 => Some(QwDecodedMessage::Ping {
            slot: reader.byte() as i32,
            value: reader.short() as i32,
        }),
        37 => Some(QwDecodedMessage::EnterTime {
            slot: reader.byte() as i32,
            value: reader.float() as f64,
        }),
        39 => Some(QwDecodedMessage::MuzzleFlash {
            entity: reader.short() as i32,
        }),
        40 => Some({
            let slot = reader.byte() as i32;
            let user_id = reader.long();
            QwDecodedMessage::Userinfo {
                slot,
                user_id,
                value: reader.string(2047),
            }
        }),
        44 => Some(QwDecodedMessage::ChokeCount(reader.byte() as i32)),
        49 => Some(QwDecodedMessage::MaxSpeed(reader.float() as f64)),
        50 => Some(QwDecodedMessage::EntityGravity(reader.float() as f64)),
        51 => Some({
            let slot = reader.byte() as i32;
            let key = reader.string(2047);
            QwDecodedMessage::SetInfo {
                slot,
                key,
                value: reader.string(2047),
            }
        }),
        52 => Some(QwDecodedMessage::ServerInfo {
            key: reader.string(2047),
            value: reader.string(2047),
        }),
        53 => Some(QwDecodedMessage::PacketLoss {
            slot: reader.byte() as i32,
            value: reader.byte() as i32,
        }),
        _ => None,
    })
}

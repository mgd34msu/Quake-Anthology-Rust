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
    Stat { index: i32, value: i32 },
    SetView { entity: i32 },
    Print { level: i32, text: String },
    Stufftext(String),
    LightStyle { index: i32, value: String },
    Frags { slot: i32, value: i32 },
    StopSound { entity: i32, channel: i32 },
    Damage { armor: i32, blood: i32 },
    Pause(bool),
    CenterPrint(String),
    KilledMonster,
    FoundSecret,
    CdTrack(i32),
    SellScreen,
    Ping { slot: i32, value: i32 },
    EnterTime { slot: i32, value: f64 },
    MuzzleFlash { entity: i32 },
    Userinfo { slot: i32, user_id: i32, value: String },
    ChokeCount(i32),
    MaxSpeed(f64),
    EntityGravity(f64),
    SetInfo { slot: i32, key: String, value: String },
    ServerInfo { key: String, value: String },
    PacketLoss { slot: i32, value: i32 },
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

#[cfg(test)]
mod qw_scalar_reader_tests {
    use super::*;

    fn read(bytes: &[u8]) -> QwDecodedMessage {
        let mut reader = MessageReader::new(bytes);
        decode_quake_world_scalar(&mut reader).unwrap().unwrap()
    }

    #[test]
    fn scalar_ops() {
        assert_eq!(read(&[1]), QwDecodedMessage::Nop);
        assert_eq!(read(&[2]), QwDecodedMessage::Disconnect);
        assert_eq!(
            read(&[3, 2, 99]),
            QwDecodedMessage::Stat { index: 2, value: 99 }
        );
        let mut stat = vec![38u8, 1u8];
        stat.extend_from_slice(&70000i32.to_le_bytes());
        assert_eq!(
            read(&stat),
            QwDecodedMessage::Stat {
                index: 1,
                value: 70000
            }
        );
        assert_eq!(
            read(&[16, 0x50, 0x01]),
            QwDecodedMessage::StopSound {
                entity: 42,
                channel: 0
            }
        );
        assert_eq!(read(&[27]), QwDecodedMessage::KilledMonster);
        assert_eq!(read(&[24, 1]), QwDecodedMessage::Pause(true));
        assert_eq!(read(&[24, 0]), QwDecodedMessage::Pause(false));
        assert_eq!(read(&[53, 1, 5]), QwDecodedMessage::PacketLoss { slot: 1, value: 5 });
        assert!(decode_quake_world_scalar(&mut MessageReader::new(&[47])).unwrap().is_none());
    }

    #[test]
    fn non_scalar_ops() {
        let mut reader = MessageReader::new(&[6u8, 0, 0]);
        assert!(decode_quake_world_scalar(&mut reader).unwrap().is_none());
    }
}

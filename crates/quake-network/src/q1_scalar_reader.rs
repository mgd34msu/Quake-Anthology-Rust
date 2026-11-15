// SPDX-License-Identifier: GPL-2.0-or-later
//! NetQuake scalar message reader.
//! Port of the scalar decode arms in
//! `NetQuakeDecoder.decode` in
//! `src/network/q1/netquake.ts`, mirroring the writers in
//! `q1_scalars.rs`. Entity, sound, server-data, and the
//! extended private arms stay with their codecs.

use crate::coord::MessageReader;
use crate::q1_constants::SND_LARGESOUND;

/// One scalar message.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1DecodedMessage {
    Nop,
    Disconnect,
    Stat { index: i32, value: i32 },
    SetView { entity: i32 },
    Print(String),
    Stufftext(String),
    LightStyle { index: i32, value: String },
    Name { slot: i32, value: String },
    Frags { slot: i32, value: i32 },
    StopSound { entity: i32, channel: i32 },
    Colors { slot: i32, value: i32 },
    Pause(bool),
    Signon(i32),
    CenterPrint(String),
    KilledMonster,
    FoundSecret,
    Intermission,
    Finale(String),
    CdTrack { track: i32, loop_track: i32 },
    SellScreen,
    Cutscene(String),
    Skybox(String),
    BonusFlash,
    Fog {
        density: f64,
        color: [f64; 3],
        transition_seconds: f64,
    },
    Achievement(String),
    LocalSound { index: i32 },
}

/// `NetQuakeDecoder.decode` scalar arms (returns None for
/// codec-owned opcodes).
pub fn decode_net_quake_scalar(
    op: u8,
    reader: &mut MessageReader<'_>,
) -> Option<Result<Q1DecodedMessage, String>> {
    let message = match op {
        1 => Q1DecodedMessage::Nop,
        2 => Q1DecodedMessage::Disconnect,
        3 => Q1DecodedMessage::Stat {
            index: reader.byte() as i32,
            value: reader.long(),
        },
        5 => Q1DecodedMessage::SetView {
            entity: reader.short() as u32 as i32 & 65535,
        },
        8 => Q1DecodedMessage::Print(reader.string(2047)),
        9 => Q1DecodedMessage::Stufftext(reader.string(2047)),
        12 => Q1DecodedMessage::LightStyle {
            index: reader.byte() as i32,
            value: reader.string(2047),
        },
        13 => Q1DecodedMessage::Name {
            slot: reader.byte() as i32,
            value: reader.string(2047),
        },
        14 => Q1DecodedMessage::Frags {
            slot: reader.byte() as i32,
            value: reader.short() as i32,
        },
        16 => {
            let channel = reader.short() as u32 as i32 & 65535;
            Q1DecodedMessage::StopSound {
                entity: channel >> 3,
                channel: channel & 7,
            }
        }
        17 => Q1DecodedMessage::Colors {
            slot: reader.byte() as i32,
            value: reader.byte() as i32,
        },
        24 => Q1DecodedMessage::Pause(reader.byte() != 0),
        25 => Q1DecodedMessage::Signon(reader.byte() as i32),
        26 => Q1DecodedMessage::CenterPrint(reader.string(2047)),
        27 => Q1DecodedMessage::KilledMonster,
        28 => Q1DecodedMessage::FoundSecret,
        30 => Q1DecodedMessage::Intermission,
        31 => Q1DecodedMessage::Finale(reader.string(2047)),
        32 => Q1DecodedMessage::CdTrack {
            track: reader.byte() as i32,
            loop_track: reader.byte() as i32,
        },
        33 => Q1DecodedMessage::SellScreen,
        34 => Q1DecodedMessage::Cutscene(reader.string(2047)),
        37 => Q1DecodedMessage::Skybox(reader.string(2047)),
        40 => Q1DecodedMessage::BonusFlash,
        41 => Q1DecodedMessage::Fog {
            density: reader.byte() as f64 / 255.0,
            color: [
                reader.byte() as f64 / 255.0,
                reader.byte() as f64 / 255.0,
                reader.byte() as f64 / 255.0,
            ],
            transition_seconds: reader.short() as f64 / 100.0,
        },
        52 => Q1DecodedMessage::Achievement(reader.string(2047)),
        56 => {
            let mask = reader.byte() as i32;
            Q1DecodedMessage::LocalSound {
                index: if mask & SND_LARGESOUND != 0 {
                    reader.short() as u32 as i32 & 65535
                } else {
                    reader.byte() as i32
                },
            }
        }
        _ => return None,
    };
    if reader.badread {
        return Some(Err("Truncated message".to_string()));
    }
    Some(Ok(message))
}

#[cfg(test)]
mod q1_scalar_reader_tests {
    use super::*;

    fn decode(op: u8, bytes: &[u8]) -> Option<Result<Q1DecodedMessage, String>> {
        let mut reader = MessageReader::new(bytes);
        decode_net_quake_scalar(op, &mut reader)
    }

    #[test]
    fn scalar_ops() {
        assert_eq!(decode(1, &[]).unwrap().unwrap(), Q1DecodedMessage::Nop);
        assert_eq!(decode(2, &[]).unwrap().unwrap(), Q1DecodedMessage::Disconnect);
        assert_eq!(
            decode(3, &[1, 0x70, 0x11, 0x01, 0x00]).unwrap().unwrap(),
            Q1DecodedMessage::Stat {
                index: 1,
                value: 70000
            }
        );
        assert_eq!(
            decode(8, b"hi\0").unwrap().unwrap(),
            Q1DecodedMessage::Print("hi".to_string())
        );
        assert_eq!(
            decode(16, &[0x50, 0x01]).unwrap().unwrap(),
            Q1DecodedMessage::StopSound {
                entity: 42,
                channel: 0
            }
        );
        assert_eq!(decode(56, &[0, 9]).unwrap().unwrap(), Q1DecodedMessage::LocalSound { index: 9 });
    }

    #[test]
    fn codec_owned_ops() {
        // 6 (sound), 11 (server-info), 15 (client-data), entity bit set.
        assert!(decode(6, &[]).is_none());
        assert!(decode(11, &[]).is_none());
        assert!(decode(15, &[]).is_none());
    }
}

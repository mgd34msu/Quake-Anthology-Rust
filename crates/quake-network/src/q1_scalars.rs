// SPDX-License-Identifier: GPL-2.0-or-later
//! NetQuake scalar message writers.
//! Pure core of the scalar arms of
//! `writeNetQuakeMessage` in
//! `src/network/q1/netquake.ts` (those not owned by the
//! move/entity/sound codecs).

use crate::coord::SizeBuf;
use crate::q1_constants::SND_LARGESOUND;

/// `writeNetQuakeMessage` scalar arms.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1ScalarMessage {
    Nop,
    Disconnect,
    Stat { index: i32, value: i32 },
    Version(i32),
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
    Time(f64),
}

/// `writeNetQuakeMessage` (scalar arms).
pub fn write_net_quake_scalar(buf: &mut SizeBuf, message: &Q1ScalarMessage) {
    match message {
        Q1ScalarMessage::Nop => buf.write_byte(1),
        Q1ScalarMessage::Disconnect => buf.write_byte(2),
        Q1ScalarMessage::Stat { index, value } => {
            buf.write_byte(3);
            buf.write_byte(*index as u8);
            buf.write_long(*value);
        }
        Q1ScalarMessage::Version(version) => {
            buf.write_byte(4);
            buf.write_long(*version);
        }
        Q1ScalarMessage::SetView { entity } => {
            buf.write_byte(5);
            buf.write_short(*entity as i16);
        }
        Q1ScalarMessage::Print(text) => {
            buf.write_byte(8);
            buf.write_string(Some(text));
        }
        Q1ScalarMessage::Stufftext(text) => {
            buf.write_byte(9);
            buf.write_string(Some(text));
        }
        Q1ScalarMessage::LightStyle { index, value } => {
            buf.write_byte(12);
            buf.write_byte(*index as u8);
            buf.write_string(Some(value));
        }
        Q1ScalarMessage::Name { slot, value } => {
            buf.write_byte(13);
            buf.write_byte(*slot as u8);
            buf.write_string(Some(value));
        }
        Q1ScalarMessage::Frags { slot, value } => {
            buf.write_byte(14);
            buf.write_byte(*slot as u8);
            buf.write_short(*value as i16);
        }
        Q1ScalarMessage::StopSound { entity, channel } => {
            buf.write_byte(16);
            buf.write_short((entity * 8 + channel) as i16);
        }
        Q1ScalarMessage::Colors { slot, value } => {
            buf.write_byte(17);
            buf.write_byte(*slot as u8);
            buf.write_byte(*value as u8);
        }
        Q1ScalarMessage::Pause(paused) => {
            buf.write_byte(24);
            buf.write_byte(if *paused { 1 } else { 0 });
        }
        Q1ScalarMessage::Signon(stage) => {
            buf.write_byte(25);
            buf.write_byte(*stage as u8);
        }
        Q1ScalarMessage::CenterPrint(text) => {
            buf.write_byte(26);
            buf.write_string(Some(text));
        }
        Q1ScalarMessage::KilledMonster => buf.write_byte(27),
        Q1ScalarMessage::FoundSecret => buf.write_byte(28),
        Q1ScalarMessage::Intermission => buf.write_byte(30),
        Q1ScalarMessage::Finale(text) => {
            buf.write_byte(31);
            buf.write_string(Some(text));
        }
        Q1ScalarMessage::CdTrack { track, loop_track } => {
            buf.write_byte(32);
            buf.write_byte(*track as u8);
            buf.write_byte(*loop_track as u8);
        }
        Q1ScalarMessage::SellScreen => buf.write_byte(33),
        Q1ScalarMessage::Cutscene(text) => {
            buf.write_byte(34);
            buf.write_string(Some(text));
        }
        Q1ScalarMessage::Skybox(text) => {
            buf.write_byte(37);
            buf.write_string(Some(text));
        }
        Q1ScalarMessage::BonusFlash => buf.write_byte(40),
        Q1ScalarMessage::Fog {
            density,
            color,
            transition_seconds,
        } => {
            buf.write_byte(41);
            buf.write_byte((density * 255.0) as u8);
            for channel in color {
                buf.write_byte((channel * 255.0) as u8);
            }
            buf.write_short((transition_seconds * 100.0) as i16);
        }
        Q1ScalarMessage::Achievement(text) => {
            buf.write_byte(52);
            buf.write_string(Some(text));
        }
        Q1ScalarMessage::LocalSound { index } => {
            buf.write_byte(56);
            buf.write_byte(if *index > 255 { SND_LARGESOUND as u8 } else { 0 });
            if *index > 255 {
                buf.write_short(*index as i16);
            } else {
                buf.write_byte(*index as u8);
            }
        }
        Q1ScalarMessage::Time(seconds) => {
            buf.write_byte(7);
            buf.write_float(*seconds as f32);
        }
    }
}

#[cfg(test)]
mod q1_scalars_tests {
    use super::*;

    fn bytes(message: &Q1ScalarMessage) -> Vec<u8> {
        let mut buf = SizeBuf::new(256);
        write_net_quake_scalar(&mut buf, message);
        buf.data[..buf.offset].to_vec()
    }

    #[test]
    fn small_messages() {
        assert_eq!(bytes(&Q1ScalarMessage::Nop), vec![1]);
        assert_eq!(
            bytes(&Q1ScalarMessage::Stat { index: 1, value: 70000 }),
            [3, 1, 0x70, 0x11, 0x01, 0x00]
        );
        assert_eq!(bytes(&Q1ScalarMessage::Print("hi".to_string())), b"\x08hi\0");
        assert_eq!(
            bytes(&Q1ScalarMessage::StopSound {
                entity: 42,
                channel: 0
            }),
            [16, 0x50, 0x01]
        );
        assert_eq!(bytes(&Q1ScalarMessage::Signon(2)), vec![25, 2]);
        assert_eq!(bytes(&Q1ScalarMessage::Intermission), vec![30]);
        assert_eq!(bytes(&Q1ScalarMessage::LocalSound { index: 9 }), vec![56, 0, 9]);
        assert_eq!(
            bytes(&Q1ScalarMessage::LocalSound { index: 300 }),
            [56, SND_LARGESOUND as u8, 44, 1]
        );
        let fog = bytes(&Q1ScalarMessage::Fog {
            density: 1.0,
            color: [0.0, 0.5, 1.0],
            transition_seconds: 1.5,
        });
        assert_eq!(fog.len(), 7);
        assert_eq!(fog[1], 255);
    }
}

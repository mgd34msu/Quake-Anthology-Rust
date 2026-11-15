// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 demo codecs.
//! Pure core of `src/network/q1/demos.ts`: the WinQuake `.dem`
//! reader/writer (track line + length + angles + message) and
//! the QuakeWorld `.qwd` reader/writer (seconds + type +
//! command/packet/sequence records) with playback drain.

use crate::coord::{MessageReader, SizeBuf};

/// One NetQuake demo record.
#[derive(Clone, Debug, PartialEq)]
pub struct NetQuakeDemoRecord {
    pub view_angles: [f64; 3],
    pub message: Vec<u8>,
}

/// `NetQuakeDemoReader`.
pub struct NetQuakeDemoReader<'a> {
    reader: MessageReader<'a>,
    total: usize,
    pub forced_track: i64,
    max_message_bytes: usize,
}

impl<'a> NetQuakeDemoReader<'a> {
    pub fn new(bytes: &'a [u8], max_message_bytes: usize) -> Result<Self, String> {
        let end = bytes
            .iter()
            .position(|b| *b == b'\n')
            .ok_or_else(|| "Missing demo track line".to_string())?;
        if end > 31 {
            return Err("Missing demo track line".to_string());
        }
        let track = std::str::from_utf8(&bytes[..end])
            .map_err(|_| "Invalid demo track".to_string())?;
        if track.is_empty()
            || !(track.starts_with('-') && track.len() > 1 || track.starts_with(|c: char| c.is_ascii_digit()))
            || track
                .trim_start_matches('-')
                .chars()
                .any(|c| !c.is_ascii_digit())
        {
            return Err("Invalid demo track".to_string());
        }
        let forced_track: i64 = track
            .parse()
            .map_err(|_| "Invalid demo track".to_string())?;
        let total = bytes.len() - (end + 1);
        Ok(Self {
            reader: MessageReader::new(&bytes[end + 1..]),
            total,
            forced_track,
            max_message_bytes,
        })
    }

    pub fn next(&mut self) -> Result<Option<NetQuakeDemoRecord>, String> {
        if self.reader.offset >= self.total {
            return Ok(None);
        }
        let size = self.reader.long();
        if size < 0 || size as usize > self.max_message_bytes {
            return Err("Invalid demo message size".to_string());
        }
        let view_angles = [
            self.reader.float() as f64,
            self.reader.float() as f64,
            self.reader.float() as f64,
        ];
        let mut message = vec![0u8; size as usize];
        for byte in &mut message {
            *byte = self.reader.byte();
        }
        Ok(Some(NetQuakeDemoRecord {
            view_angles,
            message,
        }))
    }
}

/// `writeNetQuakeDemoHeader`.
pub fn write_net_quake_demo_header(track: i64) -> Vec<u8> {
    format!("{}\n", track).into_bytes()
}

/// `writeNetQuakeDemoRecord`.
pub fn write_net_quake_demo_record(record: &NetQuakeDemoRecord) -> Vec<u8> {
    let mut buf = SizeBuf::new(record.message.len() + 16);
    buf.write_long(record.message.len() as i32);
    for angle in record.view_angles {
        buf.write_float(angle as f32);
    }
    for byte in &record.message {
        buf.write_byte(*byte);
    }
    buf.data[..buf.offset].to_vec()
}

/// QW demo command.
#[derive(Clone, Debug, PartialEq)]
pub struct QwDemoCommand {
    pub milliseconds: u8,
    pub angles: [f64; 3],
    pub forward_move: i16,
    pub side_move: i16,
    pub up_move: i16,
    pub buttons: u8,
    pub impulse: u8,
}

/// One QW demo record.
#[derive(Clone, Debug, PartialEq)]
pub enum QuakeWorldDemoRecord {
    Command {
        seconds: f64,
        command: QwDemoCommand,
        view_angles: [f64; 3],
    },
    Packet {
        seconds: f64,
        message: Vec<u8>,
    },
    Sequences {
        seconds: f64,
        outgoing: i32,
        incoming: i32,
    },
}

impl QuakeWorldDemoRecord {
    pub fn seconds(&self) -> f64 {
        match self {
            QuakeWorldDemoRecord::Command { seconds, .. }
            | QuakeWorldDemoRecord::Packet { seconds, .. }
            | QuakeWorldDemoRecord::Sequences { seconds, .. } => *seconds,
        }
    }
}

/// `QuakeWorldDemoReader`.
pub struct QuakeWorldDemoReader<'a> {
    reader: MessageReader<'a>,
    total: usize,
    max_message_bytes: usize,
}

impl<'a> QuakeWorldDemoReader<'a> {
    pub fn new(bytes: &'a [u8], max_message_bytes: usize) -> Self {
        let total = bytes.len();
        Self {
            reader: MessageReader::new(bytes),
            total,
            max_message_bytes,
        }
    }

    pub fn next(&mut self) -> Result<Option<QuakeWorldDemoRecord>, String> {
        if self.reader.offset >= self.total {
            return Ok(None);
        }
        let seconds = self.reader.float() as f64;
        let record = match self.reader.byte() {
            0 => {
                let mut raw = [0u8; 24];
                for (i, slot) in raw.iter_mut().enumerate() {
                    *slot = self.reader.byte();
                    let _ = i;
                }
                let command = QwDemoCommand {
                    milliseconds: raw[0],
                    angles: [
                        f32::from_le_bytes(raw[4..8].try_into().unwrap()) as f64,
                        f32::from_le_bytes(raw[8..12].try_into().unwrap()) as f64,
                        f32::from_le_bytes(raw[12..16].try_into().unwrap()) as f64,
                    ],
                    forward_move: i16::from_le_bytes(raw[16..18].try_into().unwrap()),
                    side_move: i16::from_le_bytes(raw[18..20].try_into().unwrap()),
                    up_move: i16::from_le_bytes(raw[20..22].try_into().unwrap()),
                    buttons: raw[22],
                    impulse: raw[23],
                };
                let view_angles = [
                    self.reader.float() as f64,
                    self.reader.float() as f64,
                    self.reader.float() as f64,
                ];
                QuakeWorldDemoRecord::Command {
                    seconds,
                    command,
                    view_angles,
                }
            }
            1 => {
                let size = self.reader.long();
                if size < 0 || size as usize > self.max_message_bytes {
                    return Err("Invalid QWD packet size".to_string());
                }
                let mut message = vec![0u8; size as usize];
                for byte in &mut message {
                    *byte = self.reader.byte();
                }
                QuakeWorldDemoRecord::Packet { seconds, message }
            }
            2 => QuakeWorldDemoRecord::Sequences {
                seconds,
                outgoing: self.reader.long(),
                incoming: self.reader.long(),
            },
            other => return Err(format!("Unknown QWD record {other}")),
        };
        Ok(Some(record))
    }
}

/// `writeQuakeWorldDemoRecord`.
pub fn write_quake_world_demo_record(record: &QuakeWorldDemoRecord) -> Vec<u8> {
    let capacity = match record {
        QuakeWorldDemoRecord::Packet { message, .. } => message.len() + 9,
        _ => 41,
    };
    let mut buf = SizeBuf::new(capacity);
    buf.write_float(record.seconds() as f32);
    match record {
        QuakeWorldDemoRecord::Command {
            command,
            view_angles,
            ..
        } => {
            buf.write_byte(0);
            let mut raw = [0u8; 24];
            raw[0] = command.milliseconds;
            raw[4..8].copy_from_slice(&(command.angles[0] as f32).to_le_bytes());
            raw[8..12].copy_from_slice(&(command.angles[1] as f32).to_le_bytes());
            raw[12..16].copy_from_slice(&(command.angles[2] as f32).to_le_bytes());
            raw[16..18].copy_from_slice(&command.forward_move.to_le_bytes());
            raw[18..20].copy_from_slice(&command.side_move.to_le_bytes());
            raw[20..22].copy_from_slice(&command.up_move.to_le_bytes());
            raw[22] = command.buttons;
            raw[23] = command.impulse;
            for byte in raw {
                buf.write_byte(byte);
            }
            for angle in view_angles {
                buf.write_float(*angle as f32);
            }
        }
        QuakeWorldDemoRecord::Packet { message, .. } => {
            buf.write_byte(1);
            buf.write_long(message.len() as i32);
            for byte in message {
                buf.write_byte(*byte);
            }
        }
        QuakeWorldDemoRecord::Sequences {
            outgoing,
            incoming,
            ..
        } => {
            buf.write_byte(2);
            buf.write_long(*outgoing);
            buf.write_long(*incoming);
        }
    }
    buf.data[..buf.offset].to_vec()
}

/// `QuakeWorldDemoPlayback`.
pub struct QuakeWorldDemoPlayback<'a> {
    reader: QuakeWorldDemoReader<'a>,
    pending: Option<QuakeWorldDemoRecord>,
}

impl<'a> QuakeWorldDemoPlayback<'a> {
    pub fn new(reader: QuakeWorldDemoReader<'a>) -> Result<Self, String> {
        let mut playback = Self { reader, pending: None };
        playback.pending = playback.reader.next()?;
        Ok(playback)
    }

    pub fn drain(&mut self, seconds: f64, force: bool) -> Result<Vec<QuakeWorldDemoRecord>, String> {
        let mut records = Vec::new();
        while let Some(record) = &self.pending {
            if !force && record.seconds() > seconds {
                break;
            }
            let record = self.pending.take().unwrap();
            records.push(record);
            self.pending = self.reader.next()?;
        }
        Ok(records)
    }

    pub fn ended(&self) -> bool {
        self.pending.is_none()
    }
}

#[cfg(test)]
mod q1_demo_tests {
    use super::*;

    #[test]
    fn nq_roundtrip() {
        let mut bytes = write_net_quake_demo_header(-1);
        let record = NetQuakeDemoRecord {
            view_angles: [10.0, 20.0, 30.0],
            message: b"packet".to_vec(),
        };
        bytes.extend_from_slice(&write_net_quake_demo_record(&record));
        let mut reader = NetQuakeDemoReader::new(&bytes, 64000).unwrap();
        assert_eq!(reader.forced_track, -1);
        let back = reader.next().unwrap().unwrap();
        assert_eq!(back.view_angles, [10.0, 20.0, 30.0]);
        assert_eq!(back.message, b"packet");
        assert!(reader.next().unwrap().is_none());
        assert!(NetQuakeDemoReader::new(b"no newline", 8).is_err());
        // Oversize message rejected.
        let mut big = write_net_quake_demo_header(0);
        let oversize = NetQuakeDemoRecord {
            view_angles: [0.0; 3],
            message: vec![0u8; 100],
        };
        big.extend_from_slice(&write_net_quake_demo_record(&oversize));
        let mut reader = NetQuakeDemoReader::new(&big, 8).unwrap();
        assert!(reader.next().is_err());
    }

    #[test]
    fn qwd_roundtrip() {
        let records = vec![
            QuakeWorldDemoRecord::Sequences {
                seconds: 1.0,
                outgoing: 100,
                incoming: 99,
            },
            QuakeWorldDemoRecord::Packet {
                seconds: 1.5,
                message: b"data".to_vec(),
            },
            QuakeWorldDemoRecord::Command {
                seconds: 2.0,
                command: QwDemoCommand {
                    milliseconds: 33,
                    angles: [90.0, 0.0, 180.0],
                    forward_move: 127,
                    side_move: -42,
                    up_move: 0,
                    buttons: 1,
                    impulse: 9,
                },
                view_angles: [45.0, 45.0, 0.0],
            },
        ];
        let mut bytes = Vec::new();
        for record in &records {
            bytes.extend_from_slice(&write_quake_world_demo_record(record));
        }
        let mut playback = QuakeWorldDemoPlayback::new(QuakeWorldDemoReader::new(&bytes, 1450)).unwrap();
        assert_eq!(playback.drain(1.2, false).unwrap(), vec![records[0].clone()]);
        assert_eq!(playback.drain(1.6, false).unwrap(), vec![records[1].clone()]);
        assert_eq!(playback.drain(99.0, false).unwrap(), vec![records[2].clone()]);
        assert!(playback.ended());
        // Unknown record type errors.
        let mut bad = Vec::new();
        bad.extend_from_slice(&1.0f32.to_le_bytes());
        bad.push(9);
        let mut reader = QuakeWorldDemoReader::new(&bad, 1450);
        assert!(reader.next().is_err());
    }
}

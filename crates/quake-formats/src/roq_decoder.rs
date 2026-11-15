// SPDX-License-Identifier: GPL-2.0-or-later
//! RoQ decoder orchestration.
//! Pure core of `src/media/roq.ts` dispatch: chunk selection, info/codebook/
//! frame/audio handling, silent mode, and end policies. Frame and codebook
//! bodies reuse the sibling modules.

use crate::roq::{SourceRoqCodebooks, read_roq_header, validate_roq_dimensions};
use crate::roq_audio::SourceRoqAudio;
use crate::roq_frame::{decode_roq_frame, RoqFrames};
use crate::roq_stream::{EndPolicy, RoqStream};

/// Decoder event.
#[derive(Clone, Debug)]
pub enum RoqEvent {
    Frame { rgba: Vec<u8>, index: i64, time: i64 },
    Audio { samples: Vec<i16>, channels: u32 },
    End,
}

/// Chunk event including info and metadata.
#[derive(Clone, Debug)]
pub enum RoqChunkEvent {
    Info { width: u16, height: u16 },
    Metadata,
    Frame { rgba: Vec<u8>, index: i64, time: i64 },
    Audio { samples: Vec<i16>, channels: u32 },
    End,
}

/// RoQ decoder over a bytes-backed stream.
pub struct RoqDecoder {
    audio: SourceRoqAudio,
    rate: u16,
    stream: RoqStream,
    books: SourceRoqCodebooks,
    frames: RoqFrames,
    width: u16,
    height: u16,
    frame_index: i64,
    interrupted: bool,
    ended_cleanly: bool,
    cinematic_lookahead: bool,
    silent: bool,
}

impl RoqDecoder {
    /// New decoder over bytes. The header magic is validated.
    pub fn from_bytes(data: Vec<u8>, end_policy: EndPolicy, silent: bool) -> Result<Self, String> {
        let mut audio = SourceRoqAudio::new();
        audio.setup_table();
        let mut stream = RoqStream::from_bytes(data, end_policy);
        let header = stream.initialize()?;
        let roq = read_roq_header(&header)?;
        Ok(RoqDecoder {
            audio,
            rate: roq.rate,
            stream,
            books: SourceRoqCodebooks::new(),
            frames: RoqFrames::new(8, 8)?,
            width: 0,
            height: 0,
            frame_index: -1,
            interrupted: false,
            ended_cleanly: false,
            cinematic_lookahead: matches!(end_policy, EndPolicy::CinematicLookahead),
            silent,
        })
    }

    /// New decoder over an existing stream.
    pub fn from_stream(stream: RoqStream, silent: bool) -> Result<Self, String> {
        let mut audio = SourceRoqAudio::new();
        audio.setup_table();
        let cinematic_lookahead = matches!(stream.end_policy(), EndPolicy::CinematicLookahead);
        let mut stream = stream;
        let header = stream.initialize()?;
        let roq = read_roq_header(&header)?;
        Ok(RoqDecoder {
            audio,
            rate: roq.rate,
            stream,
            books: SourceRoqCodebooks::new(),
            frames: RoqFrames::new(8, 8)?,
            width: 0,
            height: 0,
            frame_index: -1,
            interrupted: false,
            ended_cleanly: false,
            cinematic_lookahead,
            silent,
        })
    }

    /// Frame rate.
    pub fn frame_rate(&self) -> u16 {
        self.rate
    }

    /// Frame width.
    pub fn width(&self) -> u16 {
        self.width
    }

    /// Frame height.
    pub fn height(&self) -> u16 {
        self.height
    }

    /// Whether the stream ended with invalid lookahead.
    pub fn has_invalid_lookahead(&self) -> bool {
        self.interrupted
    }

    /// Whether the stream holds a packet.
    pub fn in_packet(&self) -> bool {
        self.stream.in_packet()
    }

    /// Whether playback must reset after a run tail.
    pub fn reset_after_run(&self) -> bool {
        !self.interrupted && self.ended_cleanly
    }

    fn stream_in_packet(&self) -> bool {
        self.stream.in_packet()
    }

    /// Resets to the file start.
    pub fn rewind(&mut self) -> Result<(), String> {
        self.stream.rewind()?;
        let header = self.stream.initialize()?;
        self.rate = read_roq_header(&header)?.rate;
        self.frame_index = -1;
        self.interrupted = false;
        self.ended_cleanly = false;
        Ok(())
    }

    /// Next frame/audio/end event, skipping info and metadata.
    pub fn next(&mut self) -> Result<RoqEvent, String> {
        loop {
            match self.next_chunk()? {
                RoqChunkEvent::Info { .. } | RoqChunkEvent::Metadata => {}
                RoqChunkEvent::Frame { rgba, index, time } => return Ok(RoqEvent::Frame { rgba, index, time }),
                RoqChunkEvent::Audio { samples, channels } => return Ok(RoqEvent::Audio { samples, channels }),
                RoqChunkEvent::End => return Ok(RoqEvent::End),
            }
        }
    }

    /// Next chunk event unfiltered.
    pub fn next_chunk(&mut self) -> Result<RoqChunkEvent, String> {
        if self.interrupted {
            return Ok(RoqChunkEvent::End);
        }
        let Some(chunk) = self.stream.next_chunk()? else {
            return Ok(RoqChunkEvent::End);
        };
        let event = match chunk.id {
            0x1001 => {
                self.read_info(&chunk.payload)?;
                RoqChunkEvent::Info { width: self.width, height: self.height }
            }
            0x1002 => {
                let mut cursor = crate::roq::ByteCursor::new("<RoQ>", &chunk.payload);
                self.books.decode(&mut cursor, chunk.flags, crate::roq::RoqCodebookMode::Normal, crate::roq::RoqCodebookFormat::Color { width: 4 }, !self.cinematic_lookahead)?;
                RoqChunkEvent::Metadata
            }
            0x1011 => {
                let time = decode_roq_frame(&chunk.payload, self.width, self.height, chunk.flags, self.frame_index, self.rate, &self.books, &mut self.frames)?;
                let rgba = self.frames.front(self.frame_index, self.width, self.height).to_vec();
                let index = self.frame_index;
                if self.frame_index == 0 {
                    self.frames.copy_front_to_back(self.frame_index, self.width, self.height);
                }
                self.frame_index += 1;
                RoqChunkEvent::Frame { rgba, index, time }
            }
            0x1012 | 0x1013 | 0x1030 => RoqChunkEvent::Metadata,
            0x1020 => {
                if self.silent {
                    RoqChunkEvent::Metadata
                } else {
                    RoqChunkEvent::Audio { samples: self.read_audio(&chunk.payload, chunk.flags, 1)?, channels: 1 }
                }
            }
            0x1021 => {
                if self.silent {
                    RoqChunkEvent::Metadata
                } else {
                    RoqChunkEvent::Audio { samples: self.read_audio(&chunk.payload, chunk.flags, 2)?, channels: 2 }
                }
            }
            _ => {
                if !self.cinematic_lookahead {
                    return Err(format!("Unsupported RoQ chunk 0x{:x}", chunk.id));
                }
                RoqChunkEvent::End
            }
        };
        let ended = matches!(event, RoqChunkEvent::End);
        self.stream.complete_chunk(ended)?;
        if ended {
            self.interrupted = self.stream.has_invalid_lookahead();
            self.ended_cleanly = !self.interrupted;
        }
        Ok(event)
    }

    fn read_info(&mut self, payload: &[u8]) -> Result<(), String> {
        if self.frame_index != -1 {
            if self.frame_index != 1 {
                self.frame_index = 0;
            }
            return Ok(());
        }
        let width = u16::from_le_bytes([*payload.first().ok_or("Truncated RoQ info")?, *payload.get(1).ok_or("Truncated RoQ info")?]);
        let height = u16::from_le_bytes([*payload.get(2).ok_or("Truncated RoQ info")?, *payload.get(3).ok_or("Truncated RoQ info")?]);
        validate_roq_dimensions(width, height)?;
        self.width = width;
        self.height = height;
        self.frames = RoqFrames::new(width, height)?;
        self.frame_index = 0;
        Ok(())
    }

    fn read_audio(&self, payload: &[u8], flags: u16, channels: u32) -> Result<Vec<i16>, String> {
        if payload.len() % channels as usize != 0 {
            return Err("Incomplete stereo sample pair".to_string());
        }
        let count = payload.len();
        let mut output = vec![0i16; if channels == 1 { count * 2 } else { count }];
        if channels == 1 {
            self.audio.decode_mono_to_stereo(payload, &mut output, count, false, flags)?;
            output.truncate(count);
        } else {
            self.audio.decode_stereo_to_stereo(payload, &mut output, count, false, flags)?;
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info_file() -> Vec<u8> {
        let mut data = vec![0u8; 8];
        data[0..2].copy_from_slice(&0x1084u16.to_le_bytes());
        data.extend_from_slice(&0x1001u16.to_le_bytes());
        data.extend_from_slice(&8u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&64u16.to_le_bytes());
        data.extend_from_slice(&64u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&0x1013u16.to_le_bytes());
        data.extend_from_slice(&8u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&[0u8; 8]);
        // The stream reads header (6 bytes) then 2 separator bytes before
        // the payload; info payload starts at file offset 16.
        let mut rebuilt = Vec::new();
        rebuilt.extend_from_slice(&data[..14]);
        rebuilt.extend_from_slice(&[0, 0]);
        rebuilt.extend_from_slice(&data[14..]);
        data = rebuilt;
        data
    }

    #[test]
    fn info_dispatch() {
        let mut decoder = RoqDecoder::from_bytes(info_file(), EndPolicy::Complete, false).unwrap();
        assert_eq!(decoder.frame_rate(), 30);
        match decoder.next_chunk().unwrap() {
            RoqChunkEvent::Info { width, height } => {
                assert_eq!(width, 64);
                assert_eq!(height, 64);
            }
            event => panic!("unexpected {event:?}"),
        }
    }

    #[test]
    fn bad_magic_fails() {
        let mut data = info_file();
        data[0] = 0;
        assert!(RoqDecoder::from_bytes(data, EndPolicy::Complete, false).is_err());
    }
}

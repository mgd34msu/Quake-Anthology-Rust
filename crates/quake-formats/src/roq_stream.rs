// SPDX-License-Identifier: GPL-2.0-or-later
//! RoQ stream framing.
//! Pure core of `src/media/roq-stream.ts`: CIN packet reads with both end
//! policies, lookahead retention, and in-memory packets. File inputs and
//! checkpoints stay host-side.

use crate::roq::RoqChunkHeader;

/// End-of-stream policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndPolicy {
    Complete,
    CinematicLookahead,
}

/// Stream chunk with its payload reader range.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoqStreamChunk {
    pub id: u16,
    pub size: u16,
    pub flags: u16,
    pub payload: Vec<u8>,
}

/// Bytes-backed RoQ stream.
pub struct RoqStream {
    data: Vec<u8>,
    position: usize,
    played: usize,
    header: Option<Vec<u8>>,
    next_header: Option<RoqChunkHeader>,
    invalid_lookahead: bool,
    retained_eof: bool,
    reset_header: bool,
    in_memory: u16,
    buffered_next: bool,
    chunk_offset: usize,
    buffer_offset: usize,
    buffered_length: usize,
    pending: Option<PendingChunk>,
    buffer: Vec<u8>,
    closed: bool,
    end_policy: EndPolicy,
}

#[derive(Clone, Copy)]
struct PendingChunk {
    header: RoqChunkHeader,
    offset: usize,
    buffered: bool,
}

impl RoqStream {
    /// New stream over in-memory bytes.
    pub fn from_bytes(data: Vec<u8>, end_policy: EndPolicy) -> Self {
        RoqStream {
            position: 0,
            played: 24,
            header: None,
            next_header: None,
            invalid_lookahead: false,
            retained_eof: false,
            reset_header: false,
            in_memory: 0,
            buffered_next: false,
            chunk_offset: 0,
            buffer_offset: 0,
            buffered_length: 0,
            pending: None,
            buffer: vec![0u8; 65536 + 8],
            closed: false,
            data,
            end_policy,
        }
    }

    /// End policy.
    pub fn end_policy(&self) -> EndPolicy {
        self.end_policy
    }

    /// Whether reset initialized the header.
    pub fn initialized_by_reset(&self) -> bool {
        self.reset_header
    }

    /// Whether the next lookahead is invalid.
    pub fn has_invalid_lookahead(&self) -> bool {
        self.invalid_lookahead
    }

    /// Whether the next dispatch reads from the buffer.
    pub fn in_packet(&self) -> bool {
        self.buffered_next
    }

    /// Reads the 8-byte file header.
    pub fn initialize(&mut self) -> Result<Vec<u8>, String> {
        if let Some(header) = &self.header {
            return Ok(header.clone());
        }
        let count = self.read(16)?;
        if count != 16 && !(count == 8 && self.data_len() == 8) {
            return Err("Truncated RoQ header".to_string());
        }
        self.buffer_offset = self.position - count;
        self.buffered_length = count;
        self.header = Some(self.buffer[..8].to_vec());
        self.next_header = if count == 8 { None } else { Some(self.parse_header(8)?) };
        if self.next_header.map(|header| header.size > 0).unwrap_or(false) && false {
            return Err("RoQ chunk exceeds 65536 bytes".to_string());
        }
        Ok(self.header.clone().unwrap())
    }

    /// Resumes playback after its menu callback.
    pub fn begin_playback(&mut self) -> Result<(), String> {
        self.header = None;
        self.reset_header = false;
        self.played = 24;
        self.invalid_lookahead = false;
        self.retained_eof = false;
        self.buffered_next = false;
        self.pending = None;
        self.initialize()?;
        Ok(())
    }

    /// Returns the next chunk, or None at the end of stream.
    pub fn next_chunk(&mut self) -> Result<Option<RoqStreamChunk>, String> {
        if self.pending.is_some() {
            return Err("RoQ chunk dispatch has not completed".to_string());
        }
        if self.invalid_lookahead {
            return Ok(None);
        }
        if self.header.is_none() {
            return Err("RoQ stream has not been initialized".to_string());
        }
        let Some(header) = self.next_header else {
            return Ok(None);
        };
        if !self.buffered_next {
            let offset = self.position;
            let count = self.read(header.size as usize + 8)?;
            if matches!(self.end_policy, EndPolicy::CinematicLookahead) && self.played >= self.data_len() {
                return Ok(None);
            }
            if matches!(self.end_policy, EndPolicy::Complete) {
                if count < header.size as usize {
                    return Err("Truncated RoQ payload".to_string());
                }
                self.buffered_length = count;
            } else {
                if count < header.size as usize + 8 {
                    if count == header.size as usize && self.position == self.data_len() {
                        self.retained_eof = true;
                    } else if count != 0 || !self.retained_eof {
                        return Err("Truncated RoQ payload or lookahead header".to_string());
                    }
                }
                if count == header.size as usize + 8 && self.position == self.data_len() {
                    self.retained_eof = true;
                }
                self.buffered_length = header.size as usize + 8;
            }
            self.buffer_offset = offset;
            self.chunk_offset = 0;
        }
        let offset = self.chunk_offset;
        let decoded_size = if header.id == 0x1030 || header.id == 0x1013 { 0 } else { header.size as usize };
        let limit = if self.buffered_next { self.buffer.len().min(65536) } else { self.buffered_length };
        if offset + decoded_size > limit {
            return Err("RoQ packet payload exceeds source scratch buffer".to_string());
        }
        self.pending = Some(PendingChunk { header, offset, buffered: self.buffered_next });
        let end = if header.id == 0x1002 && matches!(self.end_policy, EndPolicy::CinematicLookahead) {
            self.buffer.len().min(65536)
        } else {
            offset + decoded_size
        };
        Ok(Some(RoqStreamChunk {
            id: header.id,
            size: header.size,
            flags: header.flags,
            payload: self.buffer[offset..end].to_vec(),
        }))
    }

    /// Finishes the reached dispatch before selecting the next header.
    pub fn complete_chunk(&mut self, ended: bool) -> Result<(), String> {
        let pending = self.pending.take().ok_or_else(|| "RoQ has no pending chunk dispatch".to_string())?;
        let (header, offset) = (pending.header, pending.offset);
        if header.id == 0x1030 {
            self.in_memory = header.flags;
        }
        let following = offset + if header.id == 0x1030 || header.id == 0x1013 { 0 } else { header.size as usize };
        if matches!(self.end_policy, EndPolicy::Complete) && following == self.buffered_length && self.in_memory == 0 {
            self.next_header = None;
            self.buffered_next = false;
            return Ok(());
        }
        let limit = if pending.buffered { self.buffer.len().min(65536) } else { self.buffered_length };
        if following + 8 > limit {
            return Err("Truncated RoQ packet or lookahead header".to_string());
        }
        let next = self.parse_header(following)?;
        self.invalid_lookahead = next.size > 0 && (next.size as usize > 65536 || next.id == 0x1084);
        self.buffered_next = false;
        if self.invalid_lookahead {
            self.next_header = Some(next);
            return Ok(());
        }
        if self.in_memory > 0 && !ended {
            self.in_memory -= 1;
            self.chunk_offset = following + 8;
            self.buffered_next = true;
        } else {
            self.played += next.size as usize + 8;
        }
        self.next_header = Some(next);
        Ok(())
    }

    /// Resets to the file start.
    pub fn rewind(&mut self) -> Result<(), String> {
        if self.closed {
            return Err("Cannot reset a closed RoQ file".to_string());
        }
        self.position = 0;
        self.played = 24;
        self.invalid_lookahead = false;
        self.retained_eof = false;
        self.buffered_next = false;
        self.pending = None;
        let count = self.read(16)?;
        self.buffer_offset = 0;
        self.buffered_length = 16;
        self.header = Some(self.buffer[..8].to_vec());
        self.next_header = if count == 8 && self.data_len() == 8 { None } else { Some(self.parse_header(8)?) };
        self.reset_header = true;
        Ok(())
    }

    /// Closes the stream.
    pub fn close(&mut self) {
        self.closed = true;
    }

    /// Retires the stream without closing inputs.
    pub fn retire(&mut self) {
        self.closed = true;
    }

    fn data_len(&self) -> usize {
        self.data.len()
    }

    fn parse_header(&self, offset: usize) -> Result<RoqChunkHeader, String> {
        let bytes = self.buffer.get(offset..offset + 6).ok_or_else(|| "Truncated RoQ packet or lookahead header".to_string())?;
        Ok(RoqChunkHeader {
            id: u16::from_le_bytes([bytes[0], bytes[1]]),
            size: u16::from_le_bytes([bytes[2], bytes[3]]),
            flags: u16::from_le_bytes([bytes[4], bytes[5]]),
        })
    }

    fn read(&mut self, length: usize) -> Result<usize, String> {
        if self.closed {
            return Err("RoQ file is closed".to_string());
        }
        if length > self.buffer.len() {
            return Err("RoQ chunk exceeds source scratch buffer".to_string());
        }
        let remaining = self.data.len().saturating_sub(self.position).min(length);
        self.buffer[..remaining].copy_from_slice(&self.data[self.position..self.position + remaining]);
        self.position += remaining;
        Ok(remaining)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file() -> Vec<u8> {
        let mut data = vec![0u8; 8];
        data[0..2].copy_from_slice(&0x1084u16.to_le_bytes());
        data.extend_from_slice(&0x1001u16.to_le_bytes());
        data.extend_from_slice(&8u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&64u16.to_le_bytes());
        data.extend_from_slice(&48u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&0x1013u16.to_le_bytes());
        data.extend_from_slice(&8u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&[0u8; 8]);
        data
    }

    #[test]
    fn initialize_and_chunk() {
        let mut stream = RoqStream::from_bytes(file(), EndPolicy::Complete);
        let header = stream.initialize().unwrap();
        assert_eq!(header.len(), 8);
        let chunk = stream.next_chunk().unwrap().unwrap();
        assert_eq!(chunk.id, 0x1001);
        assert_eq!(chunk.payload.len(), 8);
        stream.complete_chunk(false).unwrap();
        assert!(!stream.in_packet());
    }

    #[test]
    fn truncations_fail() {
        let mut stream = RoqStream::from_bytes(vec![0x84, 0x10], EndPolicy::Complete);
        assert!(stream.initialize().is_err());
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 demo framing.
//! Pure core of `src/network/q3/demo.ts`: `CL_ReadDemoMessage` /
//! `CL_WriteDemoMessage` framing (sequence + length + payload,
//! `-1` terminator). Playback stays host-side.

use crate::q3_message::MAX_MESSAGE_LENGTH;

/// One demo message.
#[derive(Clone, Debug, PartialEq)]
pub struct DemoMessage {
    pub sequence: i32,
    pub payload: Vec<u8>,
}

/// End-of-stream reasons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DemoEndKind {
    Terminator,
    Eof,
    TruncatedHeader,
    TruncatedPayload,
}

/// One step of the reader.
#[derive(Clone, Debug, PartialEq)]
pub enum DemoStep {
    Message(DemoMessage),
    End(DemoEndKind, usize),
}

/// Streaming demo reader.
pub struct DemoReader<'a> {
    bytes: &'a [u8],
    position: usize,
    ended: Option<DemoStep>,
}

impl<'a> DemoReader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            position: 0,
            ended: None,
        }
    }

    pub fn offset(&self) -> usize {
        self.position
    }

    /// Next message or end marker; publishes the sequence word first.
    pub fn next(&mut self, on_sequence: &mut dyn FnMut(i32)) -> Result<DemoStep, String> {
        if let Some(end) = &self.ended {
            return Ok(end.clone());
        }
        let start = self.position;
        let remaining = self.bytes.len() - start;
        if remaining == 0 {
            return Ok(self.end(DemoEndKind::Eof, start));
        }
        if remaining < 4 {
            self.position = self.bytes.len();
            return Ok(self.end(DemoEndKind::TruncatedHeader, start));
        }
        let sequence = i32::from_le_bytes(self.bytes[start..start + 4].try_into().unwrap());
        self.position += 4;
        on_sequence(sequence);
        if remaining < 8 {
            self.position = self.bytes.len();
            return Ok(self.end(DemoEndKind::TruncatedHeader, start));
        }
        let length = i32::from_le_bytes(self.bytes[start + 4..start + 8].try_into().unwrap());
        self.position += 4;
        if length == -1 {
            return Ok(self.end(DemoEndKind::Terminator, start));
        }
        if length < 0 || length as usize > MAX_MESSAGE_LENGTH {
            return Err(format!("Invalid demo message length {length}"));
        }
        if length as usize > self.bytes.len() - self.position {
            self.position = self.bytes.len();
            return Ok(self.end(DemoEndKind::TruncatedPayload, start));
        }
        let payload = self.bytes[self.position..self.position + length as usize].to_vec();
        self.position += length as usize;
        Ok(DemoStep::Message(DemoMessage { sequence, payload }))
    }

    fn end(&mut self, reason: DemoEndKind, offset: usize) -> DemoStep {
        let step = DemoStep::End(reason, offset);
        self.ended = Some(step.clone());
        step
    }
}

/// `encodeDemo`: frames messages and appends the `-1` terminator.
pub fn encode_demo(messages: &[DemoMessage]) -> Result<Vec<u8>, String> {
    let mut length: usize = 8;
    for message in messages {
        if message.payload.len() > MAX_MESSAGE_LENGTH {
            return Err("Demo message exceeds MAX_MSGLEN".to_string());
        }
        length = length
            .checked_add(8 + message.payload.len())
            .ok_or_else(|| "Demo size exceeds safe integer range".to_string())?;
    }
    let mut output = vec![0u8; length];
    let mut offset: usize = 0;
    for message in messages {
        output[offset..offset + 4].copy_from_slice(&message.sequence.to_le_bytes());
        output[offset + 4..offset + 8]
            .copy_from_slice(&(message.payload.len() as i32).to_le_bytes());
        output[offset + 8..offset + 8 + message.payload.len()].copy_from_slice(&message.payload);
        offset += 8 + message.payload.len();
    }
    output[offset..offset + 4].copy_from_slice(&(-1i32).to_le_bytes());
    output[offset + 4..offset + 8].copy_from_slice(&(-1i32).to_le_bytes());
    Ok(output)
}

/// `encodeDemoMessage`: one message without the terminator.
pub fn encode_demo_message(message: &DemoMessage) -> Result<Vec<u8>, String> {
    let framed = encode_demo(std::slice::from_ref(message))?;
    Ok(framed[..framed.len() - 8].to_vec())
}

/// `finishDemo`: the terminator alone.
pub fn finish_demo() -> Vec<u8> {
    vec![0xff; 8]
}

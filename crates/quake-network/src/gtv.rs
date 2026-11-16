// SPDX-License-Identifier: GPL-2.0-or-later
//! GTV client requests and the zlib stream leg.
//! Pure core of `readGtvRequest` + `GtvCompression` in
//! `src/network/q2/gtv.ts`: hello/ping/stream/stringcmd parsing with
//! the GTV protocol-version gate and trailing-byte rejection, plus the
//! single-stream `GTF_DEFLATE` codec (flate2, matching node:zlib
//! `createDeflate`/`createInflate` with `Z_SYNC_FLUSH` per push).
//! Streams stay host-side.

use crate::coord::MessageReader;
use crate::mvd::{GTV_PROTOCOL_VERSION, MVD_MAX_MESSAGE};

/// GTV flags.
pub const GTF_DEFLATE: i64 = 1;
pub const GTF_STRINGCMDS: i64 = 2;

/// Max client message length.
pub const MAX_GTC_MSGLEN: usize = 256;

/// GTV client opcodes.
pub const GTC_HELLO: u8 = 0;
pub const GTC_PING: u8 = 1;
pub const GTC_STREAM_START: u8 = 2;
pub const GTC_STREAM_STOP: u8 = 3;
pub const GTC_STRINGCMD: u8 = 4;

/// Client identity from a hello.
#[derive(Clone, Debug, PartialEq)]
pub struct GtvHello {
    pub flags: i32,
    pub username: String,
    pub password: String,
    pub version: String,
}

/// Parsed client request.
#[derive(Clone, Debug, PartialEq)]
pub enum GtvRequest {
    Hello(GtvHello),
    Start(u16),
    Ping,
    Stop,
    Command(String),
}

/// `readGtvRequest`.
pub fn read_gtv_request(bytes: &[u8]) -> Result<GtvRequest, String> {
    if bytes.is_empty() || bytes.len() > MAX_GTC_MSGLEN {
        return Err("Invalid GTV client message length".to_string());
    }
    let mut reader = MessageReader::new(bytes);
    let request = match reader.byte() {
        GTC_HELLO => {
            if reader.short() as u16 as i64 != GTV_PROTOCOL_VERSION {
                return Err("Unsupported GTV protocol".to_string());
            }
            let flags = reader.long();
            let _unused = reader.long();
            let username = reader.string(64);
            let password = reader.string(64);
            let version = reader.string(64);
            GtvRequest::Hello(GtvHello {
                flags,
                username,
                password,
                version,
            })
        }
        GTC_PING => GtvRequest::Ping,
        GTC_STREAM_START => GtvRequest::Start(reader.short() as u16),
        GTC_STREAM_STOP => GtvRequest::Stop,
        GTC_STRINGCMD => GtvRequest::Command(reader.string(240)),
        _ => return Err("Unknown GTV client opcode".to_string()),
    };
    if reader.badread {
        return Err("GTV request overread".to_string());
    }
    if reader.offset != bytes.len() {
        return Err("Trailing GTV request bytes".to_string());
    }
    Ok(request)
}

/// The negotiated flag set (deflate + stringcmds).
pub fn gtv_flags() -> i32 {
    (GTF_DEFLATE | GTF_STRINGCMDS) as i32
}

/// A single zlib stream survives every GTV packet and sync flush
/// (`GtvCompression` in `network/q2/gtv.ts`). One flate2
/// `Compress`/`Decompress` per direction; `push` writes the input and
/// sync-flushes (encode), so concatenated outputs decode back to the
/// concatenated inputs in order. A decode push breaching
/// `MVD_MAX_MESSAGE * 64` fails with the TS output-limit error and
/// poisons the stream, as the TS `destroy` does.
pub struct GtvCompression {
    encode: bool,
    compressor: Option<flate2::Compress>,
    decompressor: Option<flate2::Decompress>,
    pending: Vec<u8>,
    failure: Option<String>,
}

impl GtvCompression {
    /// Server encode direction (`new GtvCompression(true)`).
    pub fn encoder() -> GtvCompression {
        GtvCompression {
            encode: true,
            compressor: Some(flate2::Compress::new(flate2::Compression::default(), true)),
            decompressor: None,
            pending: Vec::new(),
            failure: None,
        }
    }

    /// Client decode direction (`new GtvCompression(false)`).
    pub fn decoder() -> GtvCompression {
        GtvCompression {
            encode: false,
            compressor: None,
            decompressor: Some(flate2::Decompress::new(true)),
            pending: Vec::new(),
            failure: None,
        }
    }

    /// True for the encode (`createDeflate`) direction.
    pub fn is_encode(&self) -> bool {
        self.encode
    }

    /// Feed bytes; returns this push's output (possibly empty).
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<u8>, String> {
        if let Some(failure) = &self.failure {
            return Err(failure.clone());
        }
        if self.encode {
            self.push_encode(bytes)
        } else {
            self.push_decode(bytes)
        }
    }

    fn push_encode(&mut self, bytes: &[u8]) -> Result<Vec<u8>, String> {
        let Some(compressor) = self.compressor.as_mut() else {
            let error = "GTV compression direction mismatch".to_string();
            self.failure = Some(error.clone());
            return Err(error);
        };
        let mut output = Vec::new();
        let mut offset = 0usize;
        // A sync flush emits its boundary marker even for empty input,
        // so encode terminates on "last input consumed with spare output
        // room left" rather than on no-progress.
        loop {
            let before_in = compressor.total_in();
            let before_out = output.len();
            output.reserve(8192);
            let status = compressor
                .compress_vec(&bytes[offset..], &mut output, flate2::FlushCompress::Sync)
                .map_err(|error| error.to_string())?;
            offset += (compressor.total_in() - before_in) as usize;
            if status == flate2::Status::StreamEnd {
                let error = "GTV compression stream ended".to_string();
                self.failure = Some(error.clone());
                return Err(error);
            }
            if offset >= bytes.len() && output.capacity() - output.len() > 0 {
                break;
            }
            if compressor.total_in() == before_in && output.len() == before_out {
                let error = "GTV compression stalled".to_string();
                self.failure = Some(error.clone());
                return Err(error);
            }
        }
        if offset < bytes.len() {
            let error = "GTV compression stalled".to_string();
            self.failure = Some(error.clone());
            return Err(error);
        }
        Ok(output)
    }

    fn push_decode(&mut self, bytes: &[u8]) -> Result<Vec<u8>, String> {
        let Some(decompressor) = self.decompressor.as_mut() else {
            let error = "GTV compression direction mismatch".to_string();
            self.failure = Some(error.clone());
            return Err(error);
        };
        let mut input = std::mem::take(&mut self.pending);
        input.extend_from_slice(bytes);
        let mut output = Vec::new();
        let mut offset = 0usize;
        loop {
            let before_in = decompressor.total_in();
            let before_out = decompressor.total_out();
            output.reserve(8192);
            let status = decompressor
                .decompress_vec(&input[offset..], &mut output, flate2::FlushDecompress::Sync)
                .map_err(|error| error.to_string())?;
            let consumed = (decompressor.total_in() - before_in) as usize;
            offset += consumed;
            let produced = (decompressor.total_out() - before_out) as usize;
            if output.len() > MVD_MAX_MESSAGE * 64 {
                let error = "GTV decompression output limit exceeded".to_string();
                self.failure = Some(error.clone());
                return Err(error);
            }
            if status == flate2::Status::StreamEnd {
                let error = "GTV compression stream ended".to_string();
                self.failure = Some(error.clone());
                return Err(error);
            }
            if consumed == 0 && produced == 0 {
                break;
            }
        }
        self.pending = input[offset..].to_vec();
        Ok(output)
    }
}

#[cfg(test)]
mod gtv_tests {
    use super::*;

    fn hello(username: &str) -> Vec<u8> {
        let mut bytes = vec![GTC_HELLO];
        bytes.extend_from_slice(&(GTV_PROTOCOL_VERSION as i16).to_le_bytes());
        bytes.extend_from_slice(&7i32.to_le_bytes());
        bytes.extend_from_slice(&0i32.to_le_bytes());
        bytes.extend_from_slice(username.as_bytes());
        bytes.push(0);
        bytes.push(0);
        bytes.extend_from_slice(b"1.0\0");
        bytes
    }

    #[test]
    fn hello_parses() {
        let request = read_gtv_request(&hello("alice")).unwrap();
        match request {
            GtvRequest::Hello(identity) => {
                assert_eq!(identity.username, "alice");
                assert_eq!(identity.flags, 7);
                assert_eq!(identity.version, "1.0");
            }
            other => panic!("wrong request: {other:?}"),
        }
        assert!(read_gtv_request(&[]).is_err());
        assert!(read_gtv_request(&vec![0u8; MAX_GTC_MSGLEN + 1]).is_err());
        let mut trailing = hello("bob");
        trailing.push(1);
        assert!(read_gtv_request(&trailing).is_err());
        let mut bad_version = hello("bob");
        bad_version[1] = 0x42;
        assert!(read_gtv_request(&bad_version).is_err());
    }

    #[test]
    fn other_ops() {
        assert_eq!(read_gtv_request(&[GTC_PING]).unwrap(), GtvRequest::Ping);
        assert_eq!(read_gtv_request(&[GTC_STREAM_STOP]).unwrap(), GtvRequest::Stop);
        let mut start = vec![GTC_STREAM_START];
        start.extend_from_slice(&9u16.to_le_bytes());
        assert_eq!(read_gtv_request(&start).unwrap(), GtvRequest::Start(9));
        let mut command = vec![GTC_STRINGCMD];
        command.extend_from_slice(b"quit\0");
        assert_eq!(
            read_gtv_request(&command).unwrap(),
            GtvRequest::Command("quit".to_string())
        );
        assert!(read_gtv_request(&[99]).is_err());
        assert_eq!(gtv_flags(), 3);
    }
}

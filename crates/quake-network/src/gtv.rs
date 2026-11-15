// SPDX-License-Identifier: GPL-2.0-or-later
//! GTV client requests.
//! Pure core of `readGtvRequest` in `src/network/q2/gtv.ts`:
//! hello/ping/stream/stringcmd parsing with the GTV protocol-version
//! gate and trailing-byte rejection. Streams and compression
//! stay host-side.

use crate::coord::MessageReader;
use crate::mvd::GTV_PROTOCOL_VERSION;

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

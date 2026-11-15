// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 classic/rerelease server data + demo header.
//! Port of `readServerData` (`network/q2/codecs/vanilla.ts`) and
//! `readQ2DemoHeader` (`network/q2/demo.ts`).

use crate::q2_message::{check_message_read, load_message, msg_read_byte, msg_read_long, msg_read_short, msg_read_string, msg_read_word, Q2SzBuf};
use crate::q2_demo::{read_q2_demo, recorded_protocol};

/// `ServerDataReadResultT` (classic shape).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ServerData {
    pub server_count: i64,
    pub attract_loop: bool,
    pub game_dir: String,
    pub client_num: i16,
    pub level_name: String,
    pub server_state: i64,
}

/// `readServerData` (vanilla/classic).
pub fn read_q2_server_data(buf: &mut Q2SzBuf) -> Result<Q2ServerData, String> {
    let server_count = msg_read_long(buf) as i64;
    let attract_loop = msg_read_byte(buf) != 0;
    let game_dir = msg_read_string(buf);
    let client_num = msg_read_short(buf) as i16;
    let level_name = msg_read_string(buf);
    Ok(Q2ServerData {
        server_count,
        attract_loop,
        game_dir,
        client_num,
        level_name,
        server_state: 0,
    })
}

/// `Q2DemoHeader`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2DemoHeader {
    pub recorded_version: i64,
    pub protocol_kind: String,
    pub protocol_version: i64,
    pub revision: i64,
    pub data: Q2ServerData,
}

/// `recordedProtocol`: reads the revision word after the classic
/// serverdata prefix for enhanced protocols (versions 35/36).
fn recorded_protocol_from(message: &mut Q2SzBuf, version: i64) -> Result<(String, i64, i64), String> {
    if version != 35 && version != 36 {
        return recorded_protocol(version, None);
    }
    let body = message.readcount;
    let _ = read_q2_server_data(message)?;
    if version == 35 {
        msg_read_byte(message);
    }
    let revision = msg_read_word(message) as i64;
    check_message_read(message).map_err(|_| "Truncated Quake II message".to_string())?;
    message.readcount = body;
    recorded_protocol(version, Some(revision))
}

/// `readQ2DemoHeader`.
pub fn read_q2_demo_header(bytes: &[u8]) -> Result<Q2DemoHeader, String> {
    let records = read_q2_demo(bytes)?;
    for record in records {
        let record_bytes = record.bytes.clone();
        let mut message = load_message(record_bytes.clone());
        while message.readcount < message.cursize {
            let opcode = msg_read_byte(&mut message);
            match opcode {
                6 => {}
                10 => {
                    msg_read_byte(&mut message);
                    msg_read_string(&mut message);
                }
                11 | 15 => {
                    msg_read_string(&mut message);
                }
                12 => {
                    let recorded_version = msg_read_long(&mut message) as i64;
                    check_message_read(&message).map_err(|_| "Truncated Quake II message".to_string())?;
                    let body = message.readcount;
                    let (protocol_kind, protocol_version, revision) =
                        recorded_protocol_from(&mut message, recorded_version)?;
                    let data = read_q2_server_data(&mut message)?;
                    if recorded_version == 34 && record_bytes.get(body + 4).copied().unwrap_or(0) == 2 {
                        return Err("Native serverrecord footage has no player view; use the Q2 server-demo reader, not ordinary demo playback".to_string());
                    }
                    check_message_read(&message).map_err(|_| "Truncated Quake II message".to_string())?;
                    return Ok(Q2DemoHeader {
                        recorded_version,
                        protocol_kind,
                        protocol_version,
                        revision,
                        data,
                    });
                }
                other => {
                    return Err(format!("Q2 demo preamble opcode {other} requires serverdata first"));
                }
            }
            check_message_read(&message).map_err(|_| "Truncated Quake II message".to_string())?;
        }
    }
    Err("Q2 demo has no serverdata".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::q2_demo::{write_q2_demo_record, finish_q2_demo};
    use crate::q2_message::{create_message, msg_write_byte, msg_write_long, msg_write_short, msg_write_string};

    fn server_data_bytes() -> Vec<u8> {
        let mut buf = create_message(4096);
        msg_write_byte(&mut buf, 12).unwrap();
        msg_write_long(&mut buf, 34).unwrap();
        msg_write_long(&mut buf, 900).unwrap();
        msg_write_byte(&mut buf, 0).unwrap();
        msg_write_string(&mut buf, Some("baseq2")).unwrap();
        msg_write_short(&mut buf, 1).unwrap();
        msg_write_string(&mut buf, Some("q2dm1")).unwrap();
        crate::q2_message::message_bytes(&buf)
    }

    #[test]
    fn server_data_round_trip() {
        let bytes = server_data_bytes();
        let mut message = load_message(bytes.clone());
        // Skip opcode + recorded version.
        msg_read_byte(&mut message);
        let recorded = msg_read_long(&mut message);
        assert_eq!(recorded, 34);
        let data = read_q2_server_data(&mut message).unwrap();
        assert_eq!(data.server_count, 900);
        assert_eq!(data.game_dir, "baseq2");
        assert_eq!(data.client_num, 1);
        assert_eq!(data.level_name, "q2dm1");
    }

    #[test]
    fn demo_header_decodes() {
        let payload = server_data_bytes();
        let mut demo = write_q2_demo_record(&payload);
        demo.extend_from_slice(&finish_q2_demo());
        let header = read_q2_demo_header(&demo).unwrap();
        assert_eq!(header.recorded_version, 34);
        assert_eq!(header.protocol_kind, "q2-classic");
        assert_eq!(header.data.level_name, "q2dm1");
        assert!(read_q2_demo_header(&finish_q2_demo()).is_err());
    }
}
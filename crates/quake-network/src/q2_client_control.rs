// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 client control packets.
//! Pure core of `encodeQ2ClientControl` in
//! `src/network/q2/client-messages.ts`: nop/userinfo/command/
//! setting/userinfo-delta messages, classic and KEX flavors.
//! Move and batch-move events stay with the move codecs.

use crate::coord::SizeBuf;

/// Client control event (non-move arms).
#[derive(Clone, Debug, PartialEq)]
pub enum Q2ClientControl {
    Nop,
    Userinfo(String),
    Command(String),
    Setting { index: i16, value: i16 },
    UserinfoDelta { name: String, value: String },
}

/// `encodeQ2ClientControl`.
pub fn encode_q2_client_control(event: &Q2ClientControl, kex: bool) -> Vec<u8> {
    let mut buf = SizeBuf::new(1024);
    match event {
        Q2ClientControl::Nop => buf.write_byte(1),
        Q2ClientControl::Userinfo(text) => {
            buf.write_byte(3);
            write_text(&mut buf, text, kex);
        }
        Q2ClientControl::Command(text) => {
            buf.write_byte(4);
            if kex {
                buf.write_byte(1);
            }
            write_text(&mut buf, text, kex);
        }
        Q2ClientControl::Setting { index, value } => {
            buf.write_byte(5);
            buf.write_short(*index);
            buf.write_short(*value);
        }
        Q2ClientControl::UserinfoDelta { name, value } => {
            buf.write_byte(12);
            write_text(&mut buf, name, false);
            write_text(&mut buf, value, false);
        }
    }
    buf.data[..buf.offset].to_vec()
}

fn write_text(buf: &mut SizeBuf, text: &str, kex: bool) {
    if kex {
        for byte in text.as_bytes() {
            buf.write_byte(*byte);
        }
        buf.write_byte(0);
    } else {
        buf.write_string(Some(text));
    }
}

/// `readKexControlString`: NUL-terminated UTF-8 from the wire.
pub fn read_kex_control_string(
    reader: &mut crate::coord::MessageReader<'_>,
) -> Result<String, String> {
    let mut bytes = Vec::new();
    loop {
        let byte = reader.byte();
        if byte == 0 {
            break;
        }
        bytes.push(byte);
    }
    String::from_utf8(bytes).map_err(|_| "Truncated KEX control string".to_string())
}

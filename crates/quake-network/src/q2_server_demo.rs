// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 server demo encodes (classic protocol).
//! Port of `encodeQ2ServerDemoSignon` and `encodeQ2ServerDemoFrame`
//! from `src/network/q2/server-demo.ts`.

use crate::coord::SizeBuf;
use crate::q2_vanilla::{
    write_delta_entity, write_packet_entities_end, Q2EntityState, Q2_SVC_PACKETENTITIES,
};

/// Classic configstring ceiling for demo signons.
pub const Q2_DEMO_CONFIG_LIMIT: i64 = 2080;

/// `encodeQ2ServerDemoSignon`: signon + sorted configstrings.
pub fn encode_q2_server_demo_signon(
    server_count: i64,
    game_dir: &str,
    config_strings: &[(i64, String)],
) -> Vec<u8> {
    let mut buf = SizeBuf::new(32768);
    buf.write_byte(12);
    buf.write_long(34);
    buf.write_long(server_count as i32);
    buf.write_byte(2);
    buf.write_string(Some(game_dir));
    buf.write_short(-1);
    let level = config_strings
        .iter()
        .find(|(index, _)| *index == 0)
        .map(|(_, value)| value.as_str())
        .unwrap_or("");
    buf.write_string(Some(level));
    let mut sorted = config_strings.to_vec();
    sorted.sort_by_key(|(index, _)| *index);
    for (index, value) in &sorted {
        if *index < 0 || *index >= Q2_DEMO_CONFIG_LIMIT {
            panic!("Classic server demo configstring outside range");
        }
        if value.is_empty() {
            continue;
        }
        buf.write_byte(13);
        buf.write_short(*index as i16);
        buf.write_string(Some(value));
    }
    buf.data[..buf.offset].to_vec()
}

/// `encodeQ2ServerDemoFrame`: one frame plus trailing multicasts.
pub fn encode_q2_server_demo_frame(
    server_frame: i64,
    entities: &[Q2EntityState],
    multicasts: &[Vec<u8>],
) -> Result<Vec<u8>, String> {
    if !(0..=0x7fff_ffff).contains(&server_frame) {
        panic!("Invalid server demo frame");
    }
    let zero = Q2EntityState::default();
    let mut ordered = true;
    {
        let mut previous = 0usize;
        for entity in entities {
            if entity.number <= previous || entity.number >= 1024 {
                ordered = false;
                break;
            }
            previous = entity.number;
        }
    }
    if !ordered {
        panic!("Classic server demo entities must be ordered and unique");
    }
    let mut buf = SizeBuf::new(32768);
    buf.write_byte(20);
    buf.write_long(server_frame as i32);
    buf.write_byte(Q2_SVC_PACKETENTITIES);
    for entity in entities {
        if entity.modelindex != 0 || entity.effects != 0 || entity.sound != 0 || entity.event != 0 {
            write_delta_entity(&zero, entity, &mut buf, false, true)
                .map_err(|error| error.to_string())?;
        }
    }
    write_packet_entities_end(&mut buf);
    for bytes in multicasts {
        for byte in bytes {
            buf.write_byte(*byte);
        }
    }
    Ok(buf.data[..buf.offset].to_vec())
}

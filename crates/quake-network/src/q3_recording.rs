// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 demo recording head.
//! Port of `q3DemoGamestate` (plus `Q3DemoRecording::write`) from
//! `src/network/q3/recording.ts`: the seed is the current gamestate
//! re-encoded as a server message with `messageNumber` one below the
//! client sequence. The `Q3DemoRecording` class (sink ownership,
//! `demoWaiting` gate, terminator) stays host-side.

use crate::q3_server_message::{encode_server_message, Gamestate, ServerMessageContext, ServerOperation};
use crate::q3_state::{EntityState, Product};

/// `q3DemoGamestate` seed.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3DemoGamestateSeed {
    pub sequence: i32,
    pub message: Vec<u8>,
}

/// `q3DemoGamestate` for a copied client gamestate.
/// `baseline` replaces `client.baselines[number] ?? null`;
/// history is always empty (TS `history: () => null`).
pub fn q3_demo_gamestate(
    gamestate: &Gamestate,
    product: Product,
    reliable_sequence: i32,
    server_command_sequence: i32,
    server_message_sequence: i32,
    baseline: &dyn Fn(i32) -> Option<EntityState>,
) -> Result<Q3DemoGamestateSeed, String> {
    let sequence = server_message_sequence - 1;
    let no_history = |_: i32| -> Option<crate::q3_server_message::SnapshotHistoryEntry> { None };
    let context = ServerMessageContext {
        product,
        message_number: sequence,
        reliable_sequence,
        server_command_sequence,
        parse_entities_number: 0,
        baseline,
        history: &no_history,
    };
    let message = encode_server_message(
        reliable_sequence,
        &[ServerOperation::Gamestate(gamestate.clone())],
        &context,
    )?;
    Ok(Q3DemoGamestateSeed {
        sequence,
        message,
    })
}

/// `Q3DemoRecording::write`: 8-byte little-endian frame header
/// (sequence, length) followed by the payload.
pub fn encode_q3_demo_frame(sequence: i32, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + bytes.len());
    out.extend_from_slice(&sequence.to_le_bytes());
    out.extend_from_slice(&(bytes.len() as i32).to_le_bytes());
    out.extend_from_slice(bytes);
    out
}

#[cfg(test)]
mod q3_recording_tests {
    use super::*;
    use crate::q3_server_message::GamestateEntry;

    fn gamestate() -> Gamestate {
        Gamestate {
            command_sequence: 42,
            entries: vec![GamestateEntry::Configstring { index: 0, value: "hi".to_string() }],
            client_number: 3,
            checksum_feed: 0,
        }
    }

    #[test]
    fn seed_and_frame() {
        let no_baseline = |_: i32| None;
        let seed = q3_demo_gamestate(&gamestate(), Product::Baseq3, 10, 5, 100, &no_baseline).unwrap();
        assert_eq!(seed.sequence, 99);
        // Matches a direct encode with message_number = 99.
        let no_history = |_: i32| None;
        let context = ServerMessageContext {
            product: Product::Baseq3,
            message_number: 99,
            reliable_sequence: 10,
            server_command_sequence: 5,
            parse_entities_number: 0,
            baseline: &no_baseline,
            history: &no_history,
        };
        let direct = encode_server_message(10, &[ServerOperation::Gamestate(gamestate())], &context).unwrap();
        assert_eq!(seed.message, direct);
        let frame = encode_q3_demo_frame(7, &[1, 2, 3]);
        assert_eq!(frame, [7, 0, 0, 0, 3, 0, 0, 0, 1, 2, 3]);
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Recorded demo seed sources (NetQuake and QuakeWorld).
//! The `observe`/`seed` state machines from
//! `network/q1/recording.ts` (`NetQuakeRecordingState`) and the seed
//! record assembly from `network/q1/qw-recording.ts`
//! (`QuakeWorldRecordingState::seed`). Complements the partial ports in
//! `crate::nq_recording` (string-kind core only, missing the full field
//! key map) and `crate::qw_recording` (field retention without seed
//! assembly): this module owns the exact per-kind field keys, the seed
//! emission order, and the QW packet-record framing.

use std::collections::BTreeMap;

/// NetQuake retained seed message.
#[derive(Clone, Debug, PartialEq)]
pub struct NetQuakeSeedMessage {
    pub kind: &'static str,
    pub key: String,
}

/// NetQuake recording state with exact field keys from
/// `network/q1/recording.ts`.
#[derive(Clone, Debug, Default)]
pub struct NetQuakeRecordingState {
    has_info: bool,
    statics: Vec<NetQuakeSeedMessage>,
    fields: BTreeMap<String, NetQuakeSeedMessage>,
}

impl NetQuakeRecordingState {
    pub fn new() -> Self {
        Self::default()
    }

    /// `observe` in `network/q1/recording.ts`.
    pub fn observe(&mut self, kind: &str, discriminator: i64) -> Result<(), String> {
        match kind {
            "server-info" => {
                self.has_info = true;
                self.statics.clear();
                self.fields.clear();
            }
            "static" | "static-sound" => {
                if self.statics.len() >= 4096 {
                    return Err("Too many static entities".to_string());
                }
                self.statics.push(NetQuakeSeedMessage {
                    kind: "static".into(),
                    key: String::new(),
                });
            }
            "baseline" => self.retain(format!("baseline:{discriminator}"), "baseline"),
            "name" => self.retain(format!("name:{discriminator}"), "name"),
            "social" => self.retain(format!("social:{discriminator}"), "social"),
            "player-info" => self.retain(format!("player-info:{discriminator}"), "player-info"),
            "frags" => self.retain(format!("frags:{discriminator}"), "frags"),
            "colors" => self.retain(format!("colors:{discriminator}"), "colors"),
            "ping" => self.retain(format!("ping:{discriminator}"), "ping"),
            "stat" => self.retain(format!("stat:{discriminator}"), "stat"),
            "light-style" => self.retain(format!("light-style:{discriminator}"), "light-style"),
            "set-view" => self.retain(kind.to_string(), "set-view"),
            "set-angle" => self.retain(kind.to_string(), "set-angle"),
            "client-data" => self.retain(kind.to_string(), "client-data"),
            "cd-track" => self.retain(kind.to_string(), "cd-track"),
            "time" => self.retain(kind.to_string(), "time"),
            "skybox" => self.retain(kind.to_string(), "skybox"),
            "finale" => self.retain(kind.to_string(), "finale"),
            "cutscene" => self.retain(kind.to_string(), "cutscene"),
            "intermission" => self.retain(kind.to_string(), "intermission"),
            _ => {}
        }
        Ok(())
    }

    fn retain(&mut self, key: String, kind: &'static str) {
        self.fields
            .insert(key.clone(), NetQuakeSeedMessage { kind, key });
    }

    pub fn has_info(&self) -> bool {
        self.has_info
    }

    pub fn check_seedable(&self) -> Result<(), String> {
        if self.has_info {
            Ok(())
        } else {
            Err("NetQuake recording has no server info".to_string())
        }
    }

    /// Seed message kinds in emission order: server-info, signon stage 1,
    /// statics, retained fields, signon stage 2, signon stage 3.
    pub fn seed_kinds(&self) -> Vec<String> {
        self.check_seedable().unwrap();
        let mut kinds = vec!["server-info".to_string(), "signon".to_string()];
        for message in &self.statics {
            kinds.push(message.kind.to_string());
        }
        for message in self.fields.values() {
            kinds.push(message.kind.to_string());
        }
        kinds.push("signon".to_string());
        kinds.push("signon".to_string());
        kinds
    }

    pub fn seed_count(&self) -> usize {
        1 + 1 + self.statics.len() + self.fields.len() + 2
    }

    pub fn statics_len(&self) -> usize {
        self.statics.len()
    }

    pub fn fields_len(&self) -> usize {
        self.fields.len()
    }
}

// ---------------------------------------------------------------------------
// QuakeWorld seed record assembly (`qw-recording.ts` `seed`).
// ---------------------------------------------------------------------------

/// One QW seed record (`QuakeWorldDemoRecord` in `network/q1/demos.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum QuakeWorldSeedRecord {
    Packet {
        seconds: f64,
        message: Vec<u8>,
    },
    Sequences {
        seconds: f64,
        outgoing: i64,
        incoming: i64,
    },
}

/// QW message to be written (`WriteQuakeWorldMessage` payload).
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeWorldSeedMessage {
    pub kind: &'static str,
    pub first: i64,
    pub names: Vec<String>,
    pub next: i64,
    pub payload: Vec<u8>,
}

/// Model/sound list chunking from `qw-recording.ts`: one message per
/// name, `next` pointing at the following index (0 at the end, an empty
/// list emits one empty message).
pub fn seed_list_messages(kind: &'static str, names: &[String]) -> Vec<QuakeWorldSeedMessage> {
    let mut messages = Vec::new();
    if names.is_empty() {
        messages.push(QuakeWorldSeedMessage {
            kind,
            first: 0,
            names: Vec::new(),
            next: 0,
            payload: Vec::new(),
        });
        return messages;
    }
    for (first, name) in names.iter().enumerate() {
        messages.push(QuakeWorldSeedMessage {
            kind,
            first: first as i64,
            names: vec![name.clone()],
            next: if first + 1 == names.len() {
                0
            } else {
                (first + 1) as i64
            },
            payload: Vec::new(),
        });
    }
    messages
}

/// QW packet record framing from `qw-recording.ts`: 8-byte header
/// `(sequence index + 1, outgoing - 1)` followed by the written message.
pub fn seed_packet_record(
    index: i64,
    payload: &[u8],
    seconds: f64,
    outgoing: i64,
) -> QuakeWorldSeedRecord {
    // TS qw-recording uses 4-byte int32 header.
    let mut bytes = Vec::with_capacity(8 + payload.len());
    bytes.extend_from_slice(&((index + 1) as i32).to_le_bytes());
    bytes.extend_from_slice(&((outgoing - 1) as i32).to_le_bytes());
    bytes.extend_from_slice(payload);
    QuakeWorldSeedRecord::Packet {
        seconds,
        message: bytes,
    }
}

/// Full QW seed assembly: `server-data`, model list, sound list, statics,
/// retained rows, then the `sequences` terminator record.
pub fn assemble_qw_seed(
    server_data_payload: &[u8],
    models: &[String],
    sounds: &[String],
    statics: &[Vec<u8>],
    rows: &[Vec<u8>],
    seconds: f64,
    outgoing: i64,
    incoming: i64,
    write_message: &mut dyn FnMut(&QuakeWorldSeedMessage) -> Vec<u8>,
) -> Vec<QuakeWorldSeedRecord> {
    let mut records = Vec::new();
    let mut index: i64 = 0;
    let mut emit = |payload: Vec<u8>, records: &mut Vec<QuakeWorldSeedRecord>, index: &mut i64| {
        records.push(seed_packet_record(*index, &payload, seconds, outgoing));
        *index += 1;
    };
    emit(server_data_payload.to_vec(), &mut records, &mut index);
    for kind in ["model-list", "sound-list"] {
        let names = if kind == "model-list" { models } else { sounds };
        for message in seed_list_messages(kind, names) {
            let payload = write_message(&message);
            emit(payload, &mut records, &mut index);
        }
    }
    for payload in statics.iter().chain(rows.iter()) {
        emit(payload.clone(), &mut records, &mut index);
    }
    records.push(QuakeWorldSeedRecord::Sequences {
        seconds,
        outgoing,
        incoming,
    });
    records
}

#[cfg(test)]
mod recorded_source_tests {
    use super::*;

    #[test]
    fn nq_field_keys() {
        let mut state = NetQuakeRecordingState::new();
        assert!(state.check_seedable().is_err());
        state.observe("server-info", 0).unwrap();
        state.observe("baseline", 12).unwrap();
        state.observe("frags", 3).unwrap();
        state.observe("stat", 5).unwrap();
        state.observe("time", 0).unwrap();
        state.observe("entity", 9).unwrap();
        assert_eq!(state.fields_len(), 4);
        assert_eq!(state.seed_count(), 1 + 1 + 0 + 4 + 2);
        let kinds = state.seed_kinds();
        assert_eq!(kinds.first().unwrap(), "server-info");
        assert_eq!(kinds.last().unwrap(), "signon");
    }

    #[test]
    fn nq_static_cap_and_reset() {
        let mut state = NetQuakeRecordingState::new();
        state.observe("server-info", 0).unwrap();
        for _ in 0..4096 {
            state.observe("static", 0).unwrap();
        }
        assert!(state.observe("static", 0).is_err());
        state.observe("server-info", 0).unwrap();
        assert_eq!(state.statics_len(), 0);
    }

    #[test]
    fn qw_seed_assembly() {
        let models = vec!["a.mdl".to_string(), "b.mdl".to_string()];
        let mut records = assemble_qw_seed(
            &[1, 2],
            &models,
            &[],
            &[vec![9]],
            &[vec![8, 8]],
            3.0,
            10,
            4,
            &mut |message| {
                let mut out = message.kind.as_bytes().to_vec();
                out.extend(
                    message
                        .names
                        .iter()
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .join(",")
                        .into_bytes(),
                );
                out
            },
        );
        // server-data + 2 models + 1 empty sound-list + static + row + sequences
        assert_eq!(records.len(), 7);
        assert!(matches!(
            records.last().unwrap(),
            QuakeWorldSeedRecord::Sequences {
                outgoing: 10,
                incoming: 4,
                ..
            }
        ));
        // First packet header is (1, 9) little-endian.
        if let QuakeWorldSeedRecord::Packet { message, .. } = &records[0] {
            assert_eq!(i32::from_le_bytes(message[0..4].try_into().unwrap()), 1);
            assert_eq!(i32::from_le_bytes(message[4..8].try_into().unwrap()), 9);
            assert_eq!(&message[8..], &[1, 2]);
        } else {
            panic!("first record must be a packet");
        }
    }

    #[test]
    fn qw_list_chunking() {
        let messages = seed_list_messages("model-list", &[]);
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].next, 0);
        let messages = seed_list_messages("model-list", &["x".to_string(), "y".to_string()]);
        assert_eq!(messages[0].next, 1);
        assert_eq!(messages[1].next, 0);
    }
}

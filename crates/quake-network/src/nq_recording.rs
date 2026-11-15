// SPDX-License-Identifier: GPL-2.0-or-later
//! NetQuake recording state.
//! Port of `NetQuakeRecordingState` in
//! `src/network/q1/recording.ts`: retained map signon and
//! persistent client fields, never a packet history.
//! Seed serialization stays host-side (it needs the
//! NetQuake message writer).

use std::collections::BTreeMap;

/// Observed seed message tag.
#[derive(Clone, Debug, PartialEq)]
pub struct SeedMessage {
    pub kind: &'static str,
    pub key: String,
}

/// `NetQuakeRecordingState`.
#[derive(Clone, Debug, Default)]
pub struct NetQuakeRecordingState {
    has_info: bool,
    statics: Vec<SeedMessage>,
    fields: BTreeMap<String, SeedMessage>,
}

impl NetQuakeRecordingState {
    pub fn new() -> Self {
        Self::default()
    }

    /// `observe` one message.
    pub fn observe(&mut self, kind: &str) -> Result<(), String> {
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
                self.statics.push(SeedMessage {
                    kind: "static",
                    key: String::new(),
                });
            }
            _ => {}
        }
        Ok(())
    }

    /// `observe` with a keyed field.
    pub fn observe_field(&mut self, key: String, message: SeedMessage) {
        self.fields.insert(key, message);
    }

    /// `seed` message kinds in emission order.
    pub fn seed_kinds(&self) -> Vec<&'static str> {
        let mut kinds = Vec::new();
        kinds.push("server-info");
        kinds.push("signon");
        for message in &self.statics {
            kinds.push(message.kind);
        }
        for message in self.fields.values() {
            kinds.push(message.kind);
        }
        kinds.push("signon");
        kinds.push("signon");
        kinds
    }

    pub fn seed_count(&self) -> usize {
        1 + 1 + self.statics.len() + self.fields.len() + 2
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
}

#[cfg(test)]
mod nq_recording_tests {
    use super::*;

    #[test]
    fn retention() {
        let mut state = NetQuakeRecordingState::new();
        assert!(state.check_seedable().is_err());
        state.observe("server-info").unwrap();
        assert!(state.check_seedable().is_ok());
        state.observe("static").unwrap();
        state.observe_field("frags:1".to_string(), SeedMessage {
            kind: "frags",
            key: "frags:1".to_string(),
        });
        state.observe_field("stat:3".to_string(), SeedMessage {
            kind: "stat",
            key: "stat:3".to_string(),
        });
        assert_eq!(state.seed_count(), 1 + 1 + 1 + 2 + 2);
        let kinds = state.seed_kinds();
        assert_eq!(kinds.first(), Some(&"server-info"));
        assert_eq!(kinds.last(), Some(&"signon"));
        // New server info resets.
        state.observe("server-info").unwrap();
        assert_eq!(state.seed_count(), 4);
    }
}

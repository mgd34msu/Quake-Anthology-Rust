// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld recording state.
//! Pure core of `QuakeWorldRecordingState` in
//! `src/network/q1/qw-recording.ts`: first-admission-order
//! field retention by (category, discriminator), set-info
//! pair interning, and userinfo eviction of set-info.

use std::collections::HashMap;

/// Field categories.
pub const FIELD_BASELINE: u32 = 0;
pub const FIELD_LIGHT_STYLE: u32 = 1;
pub const FIELD_STAT: u32 = 2;
pub const FIELD_USERINFO: u32 = 3;
pub const FIELD_SET_INFO: u32 = 4;
pub const FIELD_SERVER_INFO: u32 = 5;
pub const FIELD_FRAGS: u32 = 6;
pub const FIELD_PING: u32 = 7;
pub const FIELD_ENTER_TIME: u32 = 8;
pub const FIELD_PACKET_LOSS: u32 = 9;
pub const FIELD_SET_ANGLE: u32 = 10;
pub const FIELD_SET_VIEW: u32 = 11;
pub const FIELD_PAUSE: u32 = 12;
pub const FIELD_INTERMISSION: u32 = 13;
pub const FIELD_FINALE: u32 = 14;
pub const FIELD_CD_TRACK: u32 = 15;
pub const FIELD_MAX_SPEED: u32 = 16;
pub const FIELD_ENTITY_GRAVITY: u32 = 17;

/// Observed seed message.
#[derive(Clone, Debug, PartialEq)]
pub struct SeedMessage {
    pub kind: &'static str,
    pub payload: Vec<u8>,
}

/// `QuakeWorldRecordingState`.
#[derive(Clone, Debug, Default)]
pub struct QuakeWorldRecordingState {
    keys: HashMap<String, u32>,
    fields: HashMap<(u32, u32), usize>,
    rows: Vec<Option<SeedMessage>>,
    pairs: HashMap<(u32, u32), usize>,
    pair_slots: Vec<u32>,
    statics: Vec<SeedMessage>,
}

impl QuakeWorldRecordingState {
    pub fn new() -> Self {
        Self::default()
    }

    fn intern_key(&mut self, key: &str) -> u32 {
        let next = self.keys.len() as u32;
        *self.keys.entry(key.to_string()).or_insert(next)
    }

    /// `observe` one message by kind and discriminator.
    pub fn observe(&mut self, kind: &str, discriminator: u32, message: SeedMessage) -> Result<(), String> {
        let (category, disc, _) = self.categorize(kind, discriminator)?;
        if category != u32::MAX {
            self.set_field(category, disc, message);
        }
        Ok(())
    }

    fn set_field(&mut self, category: u32, discriminator: u32, message: SeedMessage) {
        if let Some(row) = self.fields.get(&(category, discriminator)) {
            self.rows[*row] = Some(message);
            return;
        }
        self.fields
            .insert((category, discriminator), self.rows.len());
        self.rows.push(Some(message));
    }

    fn categorize(&mut self, kind: &str, discriminator: u32) -> Result<(u32, u32, ()), String> {
        let (category, disc) = match kind {
            "baseline" => (FIELD_BASELINE, discriminator),
            "light-style" => (FIELD_LIGHT_STYLE, discriminator),
            "stat" => (FIELD_STAT, discriminator),
            "userinfo" => (FIELD_USERINFO, discriminator),
            "set-info" => (FIELD_SET_INFO, discriminator),
            "server-info" => (FIELD_SERVER_INFO, discriminator),
            "frags" => (FIELD_FRAGS, discriminator),
            "ping" => (FIELD_PING, discriminator),
            "enter-time" => (FIELD_ENTER_TIME, discriminator),
            "packet-loss" => (FIELD_PACKET_LOSS, discriminator),
            "set-angle" => (FIELD_SET_ANGLE, 0),
            "set-view" => (FIELD_SET_VIEW, 0),
            "pause" => (FIELD_PAUSE, 0),
            "intermission" => (FIELD_INTERMISSION, 0),
            "finale" => (FIELD_FINALE, 0),
            "cd-track" => (FIELD_CD_TRACK, 0),
            "max-speed" => (FIELD_MAX_SPEED, 0),
            "entity-gravity" => (FIELD_ENTITY_GRAVITY, 0),
            "server-data" => {
                self.fields.clear();
                self.rows.clear();
                self.statics.clear();
                return Ok((u32::MAX, 0, ()));
            }
            "static" | "static-sound" => {
                return Ok((0, 0, ()));
            }
            _ => return Ok((0, 0, ())),
        };
        Ok((category, disc, ()))
    }

    /// `observe` with set-info pair interning and limits.
    pub fn observe_set_info(
        &mut self,
        slot: u32,
        key: &str,
        value_len: usize,
        message: SeedMessage,
    ) -> Result<(), String> {
        if key.len() > 63 || value_len > 511 || self.pair_slots.len() >= 4096 {
            return Err("QuakeWorld info exceeds its limits".to_string());
        }
        let pair = self.pair_id(slot, key);
        self.set_field(FIELD_SET_INFO, pair, message);
        Ok(())
    }

    fn pair_id(&mut self, slot: u32, key: &str) -> u32 {
        let key_id = self.intern_key(key);
        if let Some(pair) = self.pairs.get(&(key_id, slot)) {
            return *pair as u32;
        }
        let pair = self.pair_slots.len();
        self.pairs.insert((key_id, slot), pair);
        self.pair_slots.push(slot);
        pair as u32
    }

    /// `observe` with userinfo evicting that slot's set-info.
    pub fn observe_userinfo(&mut self, slot: u32, message: SeedMessage) {
        self.delete_set_info(slot);
        self.set_field(FIELD_USERINFO, slot, message);
    }

    fn delete_set_info(&mut self, slot: u32) {
        for (pair, owner) in self.pair_slots.iter().enumerate() {
            if *owner != slot {
                continue;
            }
            if let Some(row) = self.fields.get(&(FIELD_SET_INFO, pair as u32)) {
                self.rows[*row] = None;
            }
            self.fields.remove(&(FIELD_SET_INFO, pair as u32));
        }
    }

    /// Retained rows in first-admission order.
    pub fn rows(&self) -> Vec<SeedMessage> {
        self.rows
            .iter()
            .filter_map(|row| row.clone())
            .collect()
    }

    pub fn statics(&self) -> &[SeedMessage] {
        &self.statics
    }

    pub fn push_static(&mut self, message: SeedMessage) -> Result<(), String> {
        if self.statics.len() >= 4096 {
            return Err("Too many static entities".to_string());
        }
        self.statics.push(message);
        Ok(())
    }
}

#[cfg(test)]
mod qw_recording_tests {
    use super::*;

    fn message(kind: &'static str, payload: &[u8]) -> SeedMessage {
        SeedMessage {
            kind,
            payload: payload.to_vec(),
        }
    }

    #[test]
    fn admission_order() {
        let mut state = QuakeWorldRecordingState::new();
        state.observe("stat", 1, message("stat", b"a")).unwrap();
        state.observe("stat", 2, message("stat", b"b")).unwrap();
        state.observe("stat", 1, message("stat", b"c")).unwrap();
        let rows = state.rows();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].payload, b"c");
        assert_eq!(rows[1].payload, b"b");
    }

    #[test]
    fn set_info_eviction() {
        let mut state = QuakeWorldRecordingState::new();
        state.observe_set_info(0, "name", 2, message("set-info", b"x")).unwrap();
        state.observe_set_info(0, "name", 2, message("set-info", b"y")).unwrap();
        state.observe_set_info(0, "skin", 1, message("set-info", b"z")).unwrap();
        assert_eq!(state.rows().len(), 2);
        state.observe_userinfo(0, message("userinfo", b"u"));
        let rows = state.rows();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].kind, "userinfo");
        assert!(state
            .observe_set_info(0, &"k".repeat(64), 0, message("set-info", b""))
            .is_err());
    }

    #[test]
    fn server_data_resets() {
        let mut state = QuakeWorldRecordingState::new();
        state.observe("stat", 1, message("stat", b"a")).unwrap();
        state.push_static(message("static", b"s")).unwrap();
        state.observe("server-data", 0, message("server-data", b"")).unwrap();
        assert!(state.rows().is_empty());
        assert!(state.statics().is_empty());
    }
}

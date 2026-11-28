// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease sound events.
//! Port of `src/compat/q2/rerelease/sounds.ts`
//! (`RereleaseSoundEvent`): sound argument layouts.

/// Sound import names.
pub const SOUND_IMPORTS: &[&str] = &["sound", "positioned_sound", "local_sound"];

/// `RereleaseSoundEvent` data.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseSoundEvent {
    pub entity_slot: Option<usize>,
    pub origin: Option<[f32; 3]>,
    pub channel: i64,
    pub sound_index: i64,
    pub volume: f64,
    pub attenuation: f64,
    pub time_offset: f64,
    pub audience: SoundAudience,
}

/// Sound audience.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundAudience {
    World,
    Client { client_slot: usize, dupe_key: i64 },
}

/// Argument offset per import (entity/origin slots).
pub fn sound_argument_offset(name: &str) -> Option<usize> {
    match name {
        "sound" => Some(0),
        "positioned_sound" => Some(1),
        "local_sound" => Some(2),
        _ => None,
    }
}

/// Local sounds target one client.
pub fn is_local_sound(name: &str) -> bool {
    name == "local_sound"
}

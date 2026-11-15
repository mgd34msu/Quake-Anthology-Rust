// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared foundation primitives: the lowest layer (see `docs/architecture.md`).
//! Port of `src/foundation/`.
//!
//! The rules the primitives follow:
//! - One definition per shared capability. Game and protocol differences
//!   stay at their boundaries as numeric rules or field adapters.
//! - Storage is sized when the structure is constructed and then reused.
//! - Identities are integers in hot code. Text is resolved once at
//!   admission, and text, never ids, is what gets saved or sent.
//! - Events are admitted once into one ring. Consumers advance
//!   independent cursors in admission order, retirement frees only the
//!   prefix every cursor has passed, and leases pin records.

pub mod biguint;
mod binary;
mod contained;
mod bounded_queue;
mod cleanup;
pub mod deque;
mod event_ring;
mod id_index;
pub mod reader;
mod sha256;
mod stamp;
mod strings;

pub use binary::{
    float32_bits, float32_from_bits, float64_bits, float64_from_bits, load_f32_le, load_f64_le,
    load_i32_le, load_u16_le, load_u32_le, store_f32_le, store_f64_le, store_u16_le, store_u32_le,
};
pub use bounded_queue::BoundedQueue;
pub use contained::contained_file_parts;
pub use cleanup::{Cleanup, CleanupStack};
pub use event_ring::{EventCursor, EventRing, EventRingStats};
pub use id_index::{IdIndex, IdIndexCursor};
pub use sha256::{sha256, sha256_hex};
pub use stamp::StampSet;
pub use strings::{
    quake_name_flags, StringTable, NAME_BRUSH_PATH, NAME_FUNC, NAME_INFO_FLAG, NAME_ITEM_FLAG,
    NAME_MONSTER, NAME_PLAYER_START, NAME_Q1_AMMO, NAME_SEXED_SOUND, NAME_TEAM_BLUE_ALIAS,
    NAME_TEAM_BLUE_EXACT, NAME_TEAM_COLOR_NAMESPACE, NAME_TEAM_RED_ALIAS, NAME_TEAM_RED_EXACT,
    STRING_NONE,
};

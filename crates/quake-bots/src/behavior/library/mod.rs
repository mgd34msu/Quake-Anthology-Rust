// SPDX-License-Identifier: GPL-2.0-or-later
//! Botlib L* data layers. Port of `bots/behavior/library/`.
//!
//! Staged out: brains (actions/call-steps/goals/weapons/weights
//! themselves are separate data rows), genetic/chat/map codecs.

pub mod actions;
pub mod bsp_entities;
pub mod call_steps;
pub mod character;
pub mod chat;
pub mod chat_data;
pub mod genetic;
pub mod goals;
pub mod libvars;
pub mod log;
pub mod memory;
pub mod script_sources;
pub mod structure;
pub mod weapons;
pub mod weights;

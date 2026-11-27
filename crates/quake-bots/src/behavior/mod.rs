// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot behavior families (pure planning logic).
//! Port of `src/bots/behavior/`.
//!
//! Staged out (needs world providers / asset decoders): the brains
//! proper, movement/routing, and chat sinks.

pub mod asset_files;
pub mod assets;
pub use asset_files::load_mounted_bot_asset_files;
pub mod director;
pub mod library;
pub mod orders;
pub mod population;
pub mod prediction;
pub mod q3;
pub mod rerelease;

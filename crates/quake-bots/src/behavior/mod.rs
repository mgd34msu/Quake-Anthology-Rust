// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot behavior families (pure planning logic).
//! Port of `src/bots/behavior/`.
//!
//! Staged out (needs world providers / asset decoders): the brains
//! proper, movement/routing, and chat sinks.

pub mod assets;
pub mod asset_files;
pub mod director;
pub mod library;
pub mod orders;
pub mod population;
pub mod prediction;
pub mod q3;
pub mod rerelease;

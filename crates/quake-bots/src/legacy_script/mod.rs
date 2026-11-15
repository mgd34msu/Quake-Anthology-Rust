// SPDX-License-Identifier: GPL-2.0-or-later
//! Legacy botlib script storage and lexical parser.
//! Port of `src/content/legacy-script/`.
//!
//! Staged out: the preprocessor (`l_precomp.c`) proper, in a later
//! phase with weights.

pub mod lexer;
pub mod memory;
pub mod preprocessor;
pub mod source_memory;
pub mod token_memory;

// SPDX-License-Identifier: GPL-2.0-or-later
//! Botlib L* data layers. Port of `bots/behavior/library/`.
//!
//! Staged out: brains (actions/call-steps/goals/weapons/weights
//! themselves are separate data rows), genetic/chat/map codecs.

use std::ops::Deref;
use std::rc::Rc;

/// Borrowed reference or reference-counted handle to a dynamically sized host
/// callback or sink. Lets short-lived callers pass borrowed stack closures
/// while long-lived compositions (like [`crate::behavior::q3::library::BotLibrary`])
/// transfer owned `Rc` handles cleanly without leaking memory.
pub enum SharedOrBorrowed<'a, T: ?Sized + 'a> {
    Borrowed(&'a T),
    Shared(Rc<T>),
}

impl<'a, T: ?Sized + 'a> Clone for SharedOrBorrowed<'a, T> {
    fn clone(&self) -> Self {
        match self {
            Self::Borrowed(reference) => Self::Borrowed(*reference),
            Self::Shared(shared) => Self::Shared(Rc::clone(shared)),
        }
    }
}

impl<'a, T: ?Sized + 'a> Deref for SharedOrBorrowed<'a, T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        match self {
            Self::Borrowed(reference) => reference,
            Self::Shared(shared) => shared.as_ref(),
        }
    }
}

impl<'a, T: ?Sized + 'a> From<&'a T> for SharedOrBorrowed<'a, T> {
    fn from(reference: &'a T) -> Self {
        Self::Borrowed(reference)
    }
}

impl<'a, T: ?Sized + 'a> From<Rc<T>> for SharedOrBorrowed<'a, T> {
    fn from(shared: Rc<T>) -> Self {
        Self::Shared(shared)
    }
}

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

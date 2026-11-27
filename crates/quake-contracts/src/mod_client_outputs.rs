// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod client output contracts.
//! Port of `src/contracts/mod-client-outputs.ts`.

use crate::math::{Bounds, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModClientMovementMode {
    Normal,
    Noclip,
    Freeze,
}

/// Semantic outputs; each source explicitly maps its own private encodings.
#[derive(Clone, Debug, PartialEq)]
pub enum ModClientOutput {
    ViewOffset { value: Vec3 },
    MovementMode { value: ModClientMovementMode },
    Stance { value: bool },
    BodyShape { value: Bounds },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModClientOutputChannel {
    ViewOffset,
    MovementMode,
    Stance,
    BodyShape,
}

impl ModClientOutputChannel {
    pub fn kind(&self) -> &'static str {
        match self {
            ModClientOutputChannel::ViewOffset => "view-offset",
            ModClientOutputChannel::MovementMode => "movement-mode",
            ModClientOutputChannel::Stance => "stance",
            ModClientOutputChannel::BodyShape => "body-shape",
        }
    }
}

impl ModClientOutput {
    pub fn channel(&self) -> ModClientOutputChannel {
        match self {
            ModClientOutput::ViewOffset { .. } => ModClientOutputChannel::ViewOffset,
            ModClientOutput::MovementMode { .. } => ModClientOutputChannel::MovementMode,
            ModClientOutput::Stance { .. } => ModClientOutputChannel::Stance,
            ModClientOutput::BodyShape { .. } => ModClientOutputChannel::BodyShape,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MovementModeValue {
    pub value: f64,
    pub mode: ModClientMovementMode,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StanceValue {
    pub value: f64,
    pub crouched: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ModClientOutputDeclaration<S, V> {
    BodyShape {
        min: V,
        max: V,
    },
    ViewOffset {
        field: V,
    },
    ViewOffsetHeight {
        height: S,
    },
    MovementMode {
        field: S,
        mask: Option<f64>,
        values: Vec<MovementModeValue>,
    },
    Stance {
        field: S,
        mask: Option<f64>,
        values: Vec<StanceValue>,
    },
}

impl<S, V> ModClientOutputDeclaration<S, V> {
    pub fn channel(&self) -> ModClientOutputChannel {
        match self {
            ModClientOutputDeclaration::BodyShape { .. } => ModClientOutputChannel::BodyShape,
            ModClientOutputDeclaration::ViewOffset { .. }
            | ModClientOutputDeclaration::ViewOffsetHeight { .. } => {
                ModClientOutputChannel::ViewOffset
            }
            ModClientOutputDeclaration::MovementMode { .. } => ModClientOutputChannel::MovementMode,
            ModClientOutputDeclaration::Stance { .. } => ModClientOutputChannel::Stance,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModClientMovementOutputs {
    pub view_offset: Option<Vec3>,
    pub mode: Option<ModClientMovementMode>,
    pub stance: Option<bool>,
    pub body_bounds: Option<Bounds>,
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels_match_ts_kinds() {
        // `ModClientOutputChannel` in `contracts/mod-client-outputs.ts`:
        // view-offset, movement-mode, stance, body-shape.
        assert_eq!(ModClientOutputChannel::ViewOffset.kind(), "view-offset");
        assert_eq!(
            ModClientOutputChannel::MovementMode.kind(),
            "movement-mode"
        );
        assert_eq!(ModClientOutputChannel::Stance.kind(), "stance");
        assert_eq!(ModClientOutputChannel::BodyShape.kind(), "body-shape");
    }

    #[test]
    fn output_maps_to_its_channel() {
        // Each `ModClientOutput` variant projects onto exactly one channel,
        // matching the TS `channel` discriminant.
        let output = ModClientOutput::MovementMode {
            value: ModClientMovementMode::Noclip,
        };
        assert_eq!(output.channel(), ModClientOutputChannel::MovementMode);
        let stance = ModClientOutput::Stance { value: true };
        assert_eq!(stance.channel(), ModClientOutputChannel::Stance);
        let bounds = ModClientOutput::BodyShape {
            value: Bounds {
                min: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                max: Vec3 { x: 1.0, y: 1.0, z: 1.0 },
            },
        };
        assert_eq!(bounds.channel(), ModClientOutputChannel::BodyShape);
    }

    #[test]
    fn declaration_channel_agrees_with_output() {
        // `ModClientOutputDeclaration::channel` in the TS contract routes
        // both view-offset declarations to the view-offset channel.
        let height: ModClientOutputDeclaration<String, String> =
            ModClientOutputDeclaration::ViewOffsetHeight {
                height: "height".to_string(),
            };
        assert_eq!(height.channel(), ModClientOutputChannel::ViewOffset);
        let body: ModClientOutputDeclaration<String, String> =
            ModClientOutputDeclaration::BodyShape {
                min: "min".to_string(),
                max: "max".to_string(),
            };
        assert_eq!(body.channel(), ModClientOutputChannel::BodyShape);
    }

    #[test]
    fn default_outputs_are_empty() {
        // `ModClientMovementOutputs` starts empty; each field is set only
        // when the mod declares that output.
        let outputs = ModClientMovementOutputs::default();
        assert!(outputs.view_offset.is_none());
        assert!(outputs.mode.is_none());
        assert!(outputs.stance.is_none());
        assert!(outputs.body_bounds.is_none());
    }
}

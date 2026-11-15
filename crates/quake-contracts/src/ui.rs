// SPDX-License-Identifier: GPL-2.0-or-later
//! Client input/binding contracts.
//! Port of `src/contracts/ui.ts` (input subset).

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InputAction {
    Attack,
    Jump,
    Forward,
    Back,
    MoveLeft,
    MoveRight,
    MoveUp,
    MoveDown,
    Use,
    Crouch,
    Walk,
    Scores,
    NextWeapon,
    PreviousWeapon,
    Menu,
}

impl InputAction {
    pub fn name(self) -> &'static str {
        match self {
            InputAction::Attack => "attack",
            InputAction::Jump => "jump",
            InputAction::Forward => "forward",
            InputAction::Back => "back",
            InputAction::MoveLeft => "move-left",
            InputAction::MoveRight => "move-right",
            InputAction::MoveUp => "move-up",
            InputAction::MoveDown => "move-down",
            InputAction::Use => "use",
            InputAction::Crouch => "crouch",
            InputAction::Walk => "walk",
            InputAction::Scores => "scores",
            InputAction::NextWeapon => "next-weapon",
            InputAction::PreviousWeapon => "previous-weapon",
            InputAction::Menu => "menu",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ControllerAxis {
    LeftX,
    LeftY,
    RightX,
    RightY,
    LeftTrigger,
    RightTrigger,
}

impl ControllerAxis {
    pub fn name(self) -> &'static str {
        match self {
            ControllerAxis::LeftX => "left-x",
            ControllerAxis::LeftY => "left-y",
            ControllerAxis::RightX => "right-x",
            ControllerAxis::RightY => "right-y",
            ControllerAxis::LeftTrigger => "left-trigger",
            ControllerAxis::RightTrigger => "right-trigger",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxisDirection {
    Positive,
    Negative,
}

impl AxisDirection {
    pub fn name(self) -> &'static str {
        match self {
            AxisDirection::Positive => "positive",
            AxisDirection::Negative => "negative",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhysicalInput {
    Key {
        code: u32,
    },
    MouseButton {
        button: u32,
    },
    ControllerButton {
        device: u32,
        button: u32,
    },
    ControllerAxis {
        device: u32,
        axis: ControllerAxis,
        direction: AxisDirection,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum InputBindingTarget {
    Action { action: InputAction },
    Command { text: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct InputBinding {
    pub input: PhysicalInput,
    pub target: InputBindingTarget,
}

/// `Rect` in `src/contracts/render.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// `UiDrawCommand` image variant in `src/contracts/ui.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct UiImageDrawCommand {
    pub resource: String,
    pub rect: Rect,
    pub tex_coords: [crate::math::Vec2; 2],
    pub color: crate::math::Vec4,
}

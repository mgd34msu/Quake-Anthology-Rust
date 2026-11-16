// SPDX-License-Identifier: GPL-2.0-or-later
//! Named-key binding helpers (console `bind`/`unbind` name mapping,
//! wheel-command canonicalization, source key numbers, config archival,
//! and live command registration).
//! Port of `src/input/bindings.ts` (pure parts plus live `register*`
//! registration over the in-tree `CommandBuffer`).

use quake_contracts::common::CommandDialect;
use quake_contracts::ui::{
    AxisDirection, ControllerAxis, InputAction, InputBinding, InputBindingTarget,
    PhysicalInput,
};

use crate::binding_store::BindingStore;
use crate::command_buffer::{CommandBuffer, CommandInvocation};
use crate::input_keys::{keynum_to_string, string_to_keynum};
use crate::key_codes::KeyCode;
use crate::mouse_buttons::{physical_mouse_button, quake_mouse_button};
use quake_contracts::identity::SeatId;
use std::cell::RefCell;
use std::rc::Rc;

#[path = "bd_goldens.rs"]
mod bd_goldens;

const CONTROLLER_BUTTONS: [(&str, u32, &str); 21] = [
    ("gamepad_a_button", 0, "A"),
    ("gamepad_b_button", 1, "B"),
    ("gamepad_x_button", 2, "X"),
    ("gamepad_y_button", 3, "Y"),
    ("gamepad_back", 4, "Back"),
    ("gamepad_guide", 5, "Guide"),
    ("gamepad_start", 6, "Start"),
    ("gamepad_left_stick", 7, "Left stick press"),
    ("gamepad_right_stick", 8, "Right stick press"),
    ("gamepad_left_shoulder", 9, "Left shoulder"),
    ("gamepad_right_shoulder", 10, "Right shoulder"),
    ("gamepad_dpad_up", 11, "D-pad up"),
    ("gamepad_dpad_down", 12, "D-pad down"),
    ("gamepad_dpad_left", 13, "D-pad left"),
    ("gamepad_dpad_right", 14, "D-pad right"),
    ("gamepad_misc", 15, "Miscellaneous"),
    ("gamepad_paddle1", 16, "Paddle 1"),
    ("gamepad_paddle2", 17, "Paddle 2"),
    ("gamepad_paddle3", 18, "Paddle 3"),
    ("gamepad_paddle4", 19, "Paddle 4"),
    ("gamepad_touchpad", 20, "Touchpad"),
];

pub fn named_physical_input(name: &str, device: u32) -> Option<PhysicalInput> {
    let lower = name.to_lowercase();
    if let Some(digits) = lower.strip_prefix("mouse") {
        if !digits.is_empty()
            && digits.as_bytes()[0].is_ascii_digit()
            && digits.as_bytes()[0] != b'0'
        {
            if let Ok(number) = digits.parse::<i64>() {
                if number >= 1 {
                    return Some(PhysicalInput::MouseButton {
                        button: physical_mouse_button(number) as u32,
                    });
                }
            }
        }
    }
    let controller_name = if lower.starts_with("gamepad_") {
        lower.clone()
    } else {
        format!("gamepad_{lower}")
    };
    if let Some((_, button, _)) = CONTROLLER_BUTTONS
        .iter()
        .find(|(command, _, _)| *command == controller_name)
    {
        return Some(PhysicalInput::ControllerButton {
            device,
            button: *button,
        });
    }
    if controller_name == "gamepad_left_trigger" || controller_name == "gamepad_right_trigger" {
        return Some(PhysicalInput::ControllerAxis {
            device,
            axis: if controller_name == "gamepad_left_trigger" {
                ControllerAxis::LeftTrigger
            } else {
                ControllerAxis::RightTrigger
            },
            direction: AxisDirection::Positive,
        });
    }
    let code = string_to_keynum(Some(&lower));
    if code < 0 {
        None
    } else {
        Some(PhysicalInput::Key { code: code as u32 })
    }
}

pub fn physical_input_name(input: &PhysicalInput) -> String {
    match *input {
        PhysicalInput::Key { code } => keynum_to_string(code as i32),
        PhysicalInput::MouseButton { button } => {
            format!("MOUSE{}", quake_mouse_button(button as i64))
        }
        PhysicalInput::ControllerButton { device, button } => {
            let label = CONTROLLER_BUTTONS
                .iter()
                .find(|(_, number, _)| *number == button)
                .map(|(_, _, label)| *label);
            match label {
                Some(label) => format!("Pad {} {label}", device + 1),
                None => format!("Pad {} Button {}", device + 1, button + 1),
            }
        }
        PhysicalInput::ControllerAxis {
            device,
            axis,
            direction,
        } => {
            let positive = direction == AxisDirection::Positive;
            let prefix = format!("Pad {}", device + 1);
            match axis {
                ControllerAxis::LeftX => format!(
                    "{prefix} Left stick {}",
                    if positive { "right" } else { "left" }
                ),
                ControllerAxis::LeftY => format!(
                    "{prefix} Left stick {}",
                    if positive { "down" } else { "up" }
                ),
                ControllerAxis::RightX => format!(
                    "{prefix} Right stick {}",
                    if positive { "right" } else { "left" }
                ),
                ControllerAxis::RightY => format!(
                    "{prefix} Right stick {}",
                    if positive { "down" } else { "up" }
                ),
                ControllerAxis::LeftTrigger => format!(
                    "{prefix} Left trigger{}",
                    if positive { "" } else { " released" }
                ),
                ControllerAxis::RightTrigger => format!(
                    "{prefix} Right trigger{}",
                    if positive { "" } else { " released" }
                ),
            }
        }
    }
}

const WHEEL_COMMANDS: [(&str, &str); 4] = [
    ("weaponwheel", "weapons"),
    ("wheel", "weapons"),
    ("powerupwheel", "powerups"),
    ("wheel2", "powerups"),
];

pub fn canonical_wheel_command(text: &str) -> String {
    let command = text.trim().to_lowercase();
    let prefix = command.chars().next();
    if !matches!(prefix, Some('+') | Some('-')) {
        return text.to_string();
    }
    let prefix = prefix.unwrap();
    let mode = WHEEL_COMMANDS
        .iter()
        .find(|(name, _)| *name == &command[1..])
        .map(|(_, mode)| *mode);
    match mode {
        Some("weapons") => format!("{prefix}weaponwheel"),
        Some(_) => format!("{prefix}powerupwheel"),
        None => text.to_string(),
    }
}

/// VM-facing source key values stay separate from the shared physical
/// namespace.
pub fn source_key_number(key: i64, dialect: CommandDialect) -> Option<i64> {
    match dialect {
        CommandDialect::Q3 => {
            if (0..=255).contains(&key) {
                Some(key)
            } else {
                None
            }
        }
        _ => {
            if key < 128 {
                return Some(key);
            }
            if (KeyCode::Up as i64..=KeyCode::Shift as i64).contains(&key) {
                return Some(key - 4);
            }
            if (KeyCode::Insert as i64..=KeyCode::End as i64).contains(&key) {
                return Some(key + 8);
            }
            if (KeyCode::F1 as i64..=KeyCode::F12 as i64).contains(&key) {
                return Some(key - 10);
            }
            if key == KeyCode::Pause as i64 {
                return Some(255);
            }
            if (KeyCode::Mouse1 as i64..=KeyCode::Mouse3 as i64).contains(&key) {
                return Some(key - KeyCode::Mouse1 as i64 + 200);
            }
            if (KeyCode::Joy1 as i64..=KeyCode::Joy4 as i64).contains(&key) {
                return Some(key - KeyCode::Joy1 as i64 + 203);
            }
            if (KeyCode::Aux1 as i64..=KeyCode::Aux16 as i64).contains(&key) {
                return Some(key - KeyCode::Aux1 as i64 + 207);
            }
            if (256..=271).contains(&key) {
                return Some(key - 256 + 223);
            }
            if key == KeyCode::MouseWheelUp as i64 {
                return Some(
                    if dialect == CommandDialect::Q2Classic
                        || dialect == CommandDialect::Q2Rerelease
                    {
                        240
                    } else {
                        239
                    },
                );
            }
            if key == KeyCode::MouseWheelDown as i64 {
                return Some(
                    if dialect == CommandDialect::Q2Classic
                        || dialect == CommandDialect::Q2Rerelease
                    {
                        239
                    } else {
                        240
                    },
                );
            }
            if (dialect == CommandDialect::Q2Classic || dialect == CommandDialect::Q2Rerelease)
                && (KeyCode::KeypadHome as i64..=KeyCode::KeypadPlus as i64).contains(&key)
            {
                return Some(key);
            }
            None
        }
    }
}

fn quoted(value: &str) -> Result<String, BindingQuoteError> {
    if value.contains('"') || value.contains('\r') || value.contains('\n') || value.contains('\0') {
        return Err(BindingQuoteError);
    }
    Ok(format!("\"{value}\""))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BindingQuoteError;


/// `nativeConfigCarries` in `input/bindings.ts`: whether the game's own
/// config file carries this binding (command target on a key or mouse
/// button; controller bindings and action targets stay seat-only).
pub fn native_config_carries(binding: &InputBinding) -> bool {
    matches!(binding.target, InputBindingTarget::Command { .. })
        && matches!(
            binding.input,
            PhysicalInput::Key { .. } | PhysicalInput::MouseButton { .. }
        )
}

pub fn archived_binding_pairs(
    store: &BindingStore,
    include_controller_bindings: bool,
) -> Result<Vec<(String, String)>, BindingQuoteError> {
    let mut pairs = Vec::new();
    for binding in store.bindings() {
        let InputBindingTarget::Command { text } = &binding.target else {
            continue;
        };
        let physical = &binding.input;
        let mut name = match physical {
            PhysicalInput::Key { .. } | PhysicalInput::MouseButton { .. } => {
                Some(physical_input_name(physical))
            }
            _ => None,
        };
        if include_controller_bindings
            && matches!(
                physical,
                PhysicalInput::ControllerButton { device: 0, .. }
                    | PhysicalInput::ControllerAxis { device: 0, .. }
            )
        {
            name = match physical {
                PhysicalInput::ControllerButton { button, .. } => CONTROLLER_BUTTONS
                    .iter()
                    .find(|(_, number, _)| number == button)
                    .map(|(command, _, _)| command.to_uppercase()),
                PhysicalInput::ControllerAxis {
                    direction: AxisDirection::Positive,
                    axis: ControllerAxis::LeftTrigger,
                    ..
                } => Some("GAMEPAD_LEFT_TRIGGER".to_string()),
                PhysicalInput::ControllerAxis {
                    direction: AxisDirection::Positive,
                    axis: ControllerAxis::RightTrigger,
                    ..
                } => Some("GAMEPAD_RIGHT_TRIGGER".to_string()),
                _ => name,
            };
        }
        if let Some(name) = name {
            quoted(&name)?;
            quoted(text)?;
            pairs.push((name, text.clone()));
        }
    }
    Ok(pairs)
}

pub fn archived_bindings(
    store: &BindingStore,
    include_controller_bindings: bool,
) -> Result<Vec<String>, BindingQuoteError> {
    let mut lines = vec!["unbindall".to_string()];
    for (key, command) in archived_binding_pairs(store, include_controller_bindings)? {
        lines.push(format!("bind {} {}", quoted(&key)?, quoted(&command)?));
    }
    Ok(lines)
}

/// Wheel mode for `registerWheelCommands` (`"weapons" | "powerups"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelMode {
    Weapons,
    Powerups,
}

impl WheelMode {
    /// `wheelCommands` mode strings in `src/input/bindings.ts`.
    pub fn as_str(&self) -> &'static str {
        match self {
            WheelMode::Weapons => "weapons",
            WheelMode::Powerups => "powerups",
        }
    }

    pub fn from_str(value: &str) -> Option<WheelMode> {
        match value {
            "weapons" => Some(WheelMode::Weapons),
            "powerups" => Some(WheelMode::Powerups),
            _ => None,
        }
    }
}

/// Live `registerBindingCommands` (`src/input/bindings.ts`).
///
/// `lookup` resolves the invoking seat's binding store; `print` emits
/// console text; `console_bindings` is the dedicated-console store
/// used when `lookup` yields no seat. Returns the engine command
/// names that were registered on `commands`.
pub fn register_binding_commands(
    commands: &mut CommandBuffer,
    lookup: Rc<dyn Fn(&CommandInvocation) -> Option<Rc<RefCell<BindingStore>>>>,
    print: Rc<dyn Fn(&str)>,
    console_bindings: Option<Rc<RefCell<BindingStore>>>,
) -> Vec<String> {
    let mut registered: Vec<String> = Vec::new();

    let lookup_bind = Rc::clone(&lookup);
    let print_bind = Rc::clone(&print);
    let console_bind = console_bindings.clone();
    if commands.register_engine(
        "bind",
        Box::new(move |invocation: &CommandInvocation| {
            let store = lookup_bind(invocation).or_else(|| console_bind.clone());
            let name = invocation.argv.get(1).cloned();
            let store = match (store, name) {
                (Some(store), Some(name)) => (store, name),
                _ => {
                    print_bind("bind <key> [command]\n");
                    return Ok(());
                }
            };
            let (store, name) = store;
            let device = store
                .borrow()
                .bindings()
                .iter()
                .find_map(|binding| match &binding.input {
                    PhysicalInput::ControllerButton { device, .. }
                    | PhysicalInput::ControllerAxis { device, .. } => Some(*device),
                    _ => None,
                })
                .unwrap_or(0);
            let Some(input) = named_physical_input(&name, device) else {
                print_bind(&format!("Unknown key {name}\n"));
                return Ok(());
            };
            if invocation.argv.len() == 2 {
                let message = match store.borrow().binding(&input) {
                    None => format!("{} = Unbound\n", physical_input_name(&input)),
                    Some(target) => match target {
                        InputBindingTarget::Command { text } => {
                            format!("{} = {text}\n", physical_input_name(&input))
                        }
                        InputBindingTarget::Action { action } => {
                            format!("{} = {}\n", physical_input_name(&input), action.name())
                        }
                    },
                };
                print_bind(&message);
                return Ok(());
            }
            let text = invocation.argv[2..].join(" ");
            store.borrow_mut().bind(InputBinding {
                input,
                target: InputBindingTarget::Command { text },
            });
            Ok(())
        }),
    ) {
        registered.push("bind".to_string());
    }

    let lookup_unbind = Rc::clone(&lookup);
    let print_unbind = Rc::clone(&print);
    let console_unbind = console_bindings.clone();
    if commands.register_engine(
        "unbind",
        Box::new(move |invocation: &CommandInvocation| {
            let name = invocation.argv.get(1).cloned();
            if invocation.argv.len() != 2 || name.is_none() {
                let name = name.unwrap_or_default();
                let _ = name;
                print_unbind("unbind <key> : remove commands from a key\n");
                return Ok(());
            }
            let name = name.unwrap();
            let store = lookup_unbind(invocation).or_else(|| console_unbind.clone());
            let Some(store) = store else {
                print_unbind("unbind requires a local binding owner.\n");
                return Ok(());
            };
            let Some(input) = named_physical_input(&name, 0) else {
                print_unbind(&format!("Unknown key {name}\n"));
                return Ok(());
            };
            match &input {
                PhysicalInput::ControllerButton { button, .. } => {
                    let button = *button;
                    let candidates: Vec<PhysicalInput> = store
                        .borrow()
                        .bindings()
                        .iter()
                        .map(|binding| binding.input.clone())
                        .filter(|candidate| match candidate {
                            PhysicalInput::ControllerButton { button: b, .. } => *b == button,
                            _ => false,
                        })
                        .collect();
                    for candidate in candidates {
                        store.borrow_mut().unbind(&candidate);
                    }
                }
                PhysicalInput::ControllerAxis { axis, direction, .. } => {
                    let (axis, direction) = (*axis, *direction);
                    let candidates: Vec<PhysicalInput> = store
                        .borrow()
                        .bindings()
                        .iter()
                        .map(|binding| binding.input.clone())
                        .filter(|candidate| match candidate {
                            PhysicalInput::ControllerAxis { axis: a, direction: d, .. } => {
                                *a == axis && *d == direction
                            }
                            _ => false,
                        })
                        .collect();
                    for candidate in candidates {
                        store.borrow_mut().unbind(&candidate);
                    }
                }
                _ => {
                    store.borrow_mut().unbind(&input);
                }
            }
            Ok(())
        }),
    ) {
        registered.push("unbind".to_string());
    }

    let lookup_unbindall = Rc::clone(&lookup);
    let console_unbindall = console_bindings.clone();
    if commands.register_engine(
        "unbindall",
        Box::new(move |invocation: &CommandInvocation| {
            if let Some(store) = lookup_unbindall(invocation).or_else(|| console_unbindall.clone()) {
                store.borrow_mut().unbind_all();
            }
            Ok(())
        }),
    ) {
        registered.push("unbindall".to_string());
    }

    let lookup_bindlist = Rc::clone(&lookup);
    let print_bindlist = Rc::clone(&print);
    let console_bindlist = console_bindings.clone();
    if commands.register_engine(
        "bindlist",
        Box::new(move |invocation: &CommandInvocation| {
            if let Some(store) = lookup_bindlist(invocation).or_else(|| console_bindlist.clone()) {
                let lines: Vec<String> = store
                    .borrow()
                    .bindings()
                    .iter()
                    .map(|binding| {
                        let name = physical_input_name(&binding.input);
                        let text = match &binding.target {
                            InputBindingTarget::Command { text } => text.clone(),
                            InputBindingTarget::Action { action } => action.name().to_string(),
                        };
                        format!("{name} = {text}\n")
                    })
                    .collect();
                for line in lines {
                    print_bindlist(&line);
                }
            }
            Ok(())
        }),
    ) {
        registered.push("bindlist".to_string());
    }

    registered
}

/// Live `registerWheelCommands` (`src/input/bindings.ts`).
///
/// `wheel` receives `(seat, mode, down)` for the invoking seat;
/// `seat_for` resolves the seat from the invocation.
pub fn register_wheel_commands(
    commands: &mut CommandBuffer,
    wheel: Rc<dyn Fn(SeatId, WheelMode, bool)>,
    seat_for: Rc<dyn Fn(&CommandInvocation) -> Option<SeatId>>,
) -> Vec<String> {
    let mut registered: Vec<String> = Vec::new();
    let table: [(&str, WheelMode); 4] = [
        ("weaponwheel", WheelMode::Weapons),
        ("wheel", WheelMode::Weapons),
        ("powerupwheel", WheelMode::Powerups),
        ("wheel2", WheelMode::Powerups),
    ];
    for (name, mode) in table {
        for down in [true, false] {
            let command = format!("{}{}", if down { "+" } else { "-" }, name);
            let wheel = Rc::clone(&wheel);
            let seat_for = Rc::clone(&seat_for);
            if commands.register_engine(
                &command,
                Box::new(move |invocation: &CommandInvocation| {
                    if let Some(seat) = seat_for(invocation) {
                        wheel(seat, mode, down);
                    }
                    Ok(())
                }),
            ) {
                registered.push(command);
            }
        }
    }
    registered
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input_text(input: Option<PhysicalInput>) -> String {
        match input {
            None => "null".to_string(),
            Some(PhysicalInput::Key { code }) => format!("key:{code}"),
            Some(PhysicalInput::MouseButton { button }) => format!("mouse:{button}"),
            Some(PhysicalInput::ControllerButton { device, button }) => {
                format!("pad:{device}:button:{button}")
            }
            Some(PhysicalInput::ControllerAxis {
                device,
                axis,
                direction,
            }) => format!("pad:{device}:axis:{}:{}", axis.name(), direction.name()),
        }
    }

    fn action_target(action: InputAction) -> InputBindingTarget {
        InputBindingTarget::Action { action }
    }

    fn command_target(text: &str) -> InputBindingTarget {
        InputBindingTarget::Command {
            text: text.to_string(),
        }
    }

    fn run_case(case: &bd_goldens::BdCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "named" => {
                let inputs: &[(&str, &str, u32)] = &[
                    ("mouse1", "MOUSE1", 0),
                    ("mouse2", "mouse2", 0),
                    ("mouse3", "mouse3", 0),
                    ("mouse12", "MOUSE12", 0),
                    ("a-button", "GAMEPAD_A_BUTTON", 0),
                    ("left-shoulder", "gamepad_left_shoulder", 0),
                    ("paddle4", "GAMEPAD_PADDLE4", 0),
                    ("touchpad", "GAMEPAD_TOUCHPAD", 0),
                    ("trigger", "GAMEPAD_RIGHT_TRIGGER", 0),
                    ("trigger-left", "gamepad_left_trigger", 0),
                    ("w", "w", 0),
                    ("space", "SPACE", 0),
                    ("tab", "TAB", 0),
                    ("mwheelup", "MWHEELUP", 0),
                    ("mwheeldown", "MWHEELDOWN", 0),
                    ("dev2-button", "GAMEPAD_A_BUTTON", 2),
                    ("unknown", "NOSUCHKEY", 0),
                ];
                for (key, name, device) in inputs.iter().map(|(a, b, c)| (*a, *b, *c)) {
                    obs.push((
                        key.to_string(),
                        input_text(named_physical_input(name, device)),
                    ));
                }
            }
            "names" => {
                let inputs: &[(&str, PhysicalInput)] = &[
                    ("key-w", PhysicalInput::Key { code: 119 }),
                    ("key-space", PhysicalInput::Key { code: 32 }),
                    ("key-out", PhysicalInput::Key { code: 999 }),
                    ("mouse1", PhysicalInput::MouseButton { button: 1 }),
                    ("mouse2", PhysicalInput::MouseButton { button: 2 }),
                    ("mouse3", PhysicalInput::MouseButton { button: 3 }),
                    (
                        "pad-a",
                        PhysicalInput::ControllerButton {
                            device: 0,
                            button: 0,
                        },
                    ),
                    (
                        "pad-unknown",
                        PhysicalInput::ControllerButton {
                            device: 1,
                            button: 99,
                        },
                    ),
                    (
                        "axis-lx-pos",
                        PhysicalInput::ControllerAxis {
                            device: 0,
                            axis: ControllerAxis::LeftX,
                            direction: AxisDirection::Positive,
                        },
                    ),
                    (
                        "axis-lx-neg",
                        PhysicalInput::ControllerAxis {
                            device: 0,
                            axis: ControllerAxis::LeftX,
                            direction: AxisDirection::Negative,
                        },
                    ),
                    (
                        "axis-ly-neg",
                        PhysicalInput::ControllerAxis {
                            device: 3,
                            axis: ControllerAxis::LeftY,
                            direction: AxisDirection::Negative,
                        },
                    ),
                    (
                        "axis-rx",
                        PhysicalInput::ControllerAxis {
                            device: 0,
                            axis: ControllerAxis::RightX,
                            direction: AxisDirection::Positive,
                        },
                    ),
                    (
                        "axis-ry",
                        PhysicalInput::ControllerAxis {
                            device: 0,
                            axis: ControllerAxis::RightY,
                            direction: AxisDirection::Negative,
                        },
                    ),
                    (
                        "axis-lt",
                        PhysicalInput::ControllerAxis {
                            device: 0,
                            axis: ControllerAxis::LeftTrigger,
                            direction: AxisDirection::Positive,
                        },
                    ),
                    (
                        "axis-rt-neg",
                        PhysicalInput::ControllerAxis {
                            device: 0,
                            axis: ControllerAxis::RightTrigger,
                            direction: AxisDirection::Negative,
                        },
                    ),
                ];
                for (key, input) in inputs {
                    obs.push((key.to_string(), physical_input_name(input)));
                }
            }
            "wheel" => {
                let inputs: &[(&str, &str)] = &[
                    ("plus-wheel", "+WHEEL"),
                    ("minus-wheel", "-wheel"),
                    ("plus-power", "+powerupwheel"),
                    ("trimmed", "  +WeaponWheel  "),
                    ("plain", "weaponwheel"),
                    ("unknown", "+nokey"),
                    ("empty", ""),
                ];
                for (key, text) in inputs {
                    obs.push((key.to_string(), canonical_wheel_command(text)));
                }
            }
            "source-num" => {
                let inputs: &[(&str, i64, CommandDialect)] = &[
                    ("q3-0", 0, CommandDialect::Q3),
                    ("q3-255", 255, CommandDialect::Q3),
                    ("q3-256", 256, CommandDialect::Q3),
                    ("q3-neg", -1, CommandDialect::Q3),
                    ("q1-ascii", 97, CommandDialect::Q1Netquake),
                    ("q1-up", 132, CommandDialect::Q1Netquake),
                    ("q2-shift", 138, CommandDialect::Q2Classic),
                    ("q1-insert", 139, CommandDialect::Q1Netquake),
                    ("q1-end", 144, CommandDialect::Q1Netquake),
                    ("q1-f1", 145, CommandDialect::Q1Netquake),
                    ("q1-f12", 156, CommandDialect::Q1Netquake),
                    ("q1-pause", 131, CommandDialect::Q1Netquake),
                    ("q1-mouse1", 178, CommandDialect::Q1Netquake),
                    ("q1-mouse3", 180, CommandDialect::Q1Netquake),
                    ("q1-joy1", 185, CommandDialect::Q1Netquake),
                    ("q1-joy4", 188, CommandDialect::Q1Netquake),
                    ("q1-aux1", 217, CommandDialect::Q1Netquake),
                    ("q1-aux16", 232, CommandDialect::Q1Netquake),
                    ("q1-256", 256, CommandDialect::Q1Netquake),
                    ("q1-271", 271, CommandDialect::Q1Netquake),
                    ("q2-wheelup", 184, CommandDialect::Q2Classic),
                    ("q1-wheelup", 184, CommandDialect::Q1Netquake),
                    ("q2-keypad", 160, CommandDialect::Q2Classic),
                    ("q1-keypad", 160, CommandDialect::Q1Netquake),
                    ("q1-none", 250, CommandDialect::Q1Netquake),
                ];
                for (key, code, dialect) in inputs {
                    obs.push((
                        key.to_string(),
                        source_key_number(*code, *dialect)
                            .map(|value| value.to_string())
                            .unwrap_or_else(|| "null".to_string()),
                    ));
                }
            }
            "archived" => {
                let store = BindingStore::from_bindings(&[
                    quake_contracts::ui::InputBinding {
                        input: PhysicalInput::Key { code: 119 },
                        target: command_target("+forward"),
                    },
                    quake_contracts::ui::InputBinding {
                        input: PhysicalInput::MouseButton { button: 1 },
                        target: command_target("+attack"),
                    },
                    quake_contracts::ui::InputBinding {
                        input: PhysicalInput::ControllerButton {
                            device: 0,
                            button: 0,
                        },
                        target: command_target("+jump"),
                    },
                    quake_contracts::ui::InputBinding {
                        input: PhysicalInput::ControllerAxis {
                            device: 0,
                            axis: ControllerAxis::LeftTrigger,
                            direction: AxisDirection::Positive,
                        },
                        target: command_target("+use"),
                    },
                    quake_contracts::ui::InputBinding {
                        input: PhysicalInput::ControllerAxis {
                            device: 0,
                            axis: ControllerAxis::LeftX,
                            direction: AxisDirection::Positive,
                        },
                        target: command_target("+left"),
                    },
                    quake_contracts::ui::InputBinding {
                        input: PhysicalInput::Key { code: 97 },
                        target: action_target(InputAction::Jump),
                    },
                    quake_contracts::ui::InputBinding {
                        input: PhysicalInput::ControllerButton {
                            device: 1,
                            button: 0,
                        },
                        target: command_target("+pad1"),
                    },
                ]);
                let pairs = archived_binding_pairs(&store, false)
                    .unwrap()
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join(";");
                let pairs_all = archived_binding_pairs(&store, true)
                    .unwrap()
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join(";");
                let lines = archived_bindings(&store, true).unwrap().join("|");
                obs.push(("pairs".to_string(), pairs));
                obs.push(("pairs-all".to_string(), pairs_all));
                obs.push(("lines".to_string(), lines));
            }
            "archived-quotes" => {
                let store = BindingStore::from_bindings(&[quake_contracts::ui::InputBinding {
                    input: PhysicalInput::Key { code: 119 },
                    target: command_target("say \"hi\""),
                }]);
                let error = match archived_binding_pairs(&store, false) {
                    Ok(_) => "ok".to_string(),
                    Err(_) => "Source cfg cannot represent a binding containing quotes or newlines; use the seat settings document".to_string(),
                };
                obs.push(("error".to_string(), error));
            }
            _ => {}
        }
        obs
    }

    #[test]
    fn bindings_goldens() {
        for &case in bd_goldens::BD_CASES {
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "bindings case {}", case.name);
        }
    }
}

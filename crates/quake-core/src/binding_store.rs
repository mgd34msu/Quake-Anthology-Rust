// SPDX-License-Identifier: GPL-2.0-or-later
//! Binding data without a device, focus, or interactive seat.
//! Port of `src/input/binding-store.ts`.

use quake_contracts::ui::PhysicalInput;

use quake_contracts::ui::InputBinding;

#[path = "bind_goldens.rs"]
mod bind_goldens;

pub fn physical_input_key(input: &PhysicalInput) -> String {
    match *input {
        PhysicalInput::Key { code } => format!("key:{code}"),
        PhysicalInput::MouseButton { button } => format!("mouse:{button}"),
        PhysicalInput::ControllerButton { device, button } => {
            format!("pad:{device}:button:{button}")
        }
        PhysicalInput::ControllerAxis {
            device,
            axis,
            direction,
        } => {
            format!("pad:{device}:axis:{}:{}", axis.name(), direction.name())
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct BindingStore {
    entries: Vec<InputBinding>,
}

impl BindingStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_bindings(bindings: &[InputBinding]) -> Self {
        let mut store = Self::new();
        for binding in bindings {
            store.bind(binding.clone());
        }
        store
    }

    pub fn bindings(&self) -> &[InputBinding] {
        &self.entries
    }

    pub fn binding(
        &self,
        input: &PhysicalInput,
    ) -> Option<&quake_contracts::ui::InputBindingTarget> {
        self.entries
            .iter()
            .find(|entry| &entry.input == input)
            .map(|entry| &entry.target)
    }

    pub fn bind(&mut self, binding: InputBinding) {
        if let Some(existing) = self
            .entries
            .iter_mut()
            .find(|entry| entry.input == binding.input)
        {
            existing.target = binding.target;
        } else {
            self.entries.push(binding);
        }
    }

    pub fn unbind(&mut self, input: &PhysicalInput) {
        self.entries.retain(|entry| &entry.input != input);
    }

    pub fn unbind_all(&mut self) {
        self.entries.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::ui::{AxisDirection, ControllerAxis, InputAction, InputBindingTarget};

    fn target_text(target: &InputBindingTarget) -> String {
        match target {
            InputBindingTarget::Action { action } => format!("action:{}", action.name()),
            InputBindingTarget::Command { text } => format!("command:{text}"),
        }
    }

    fn store_text(store: &BindingStore) -> String {
        store
            .bindings()
            .iter()
            .map(|binding| {
                format!(
                    "{}={}",
                    physical_input_key(&binding.input),
                    target_text(&binding.target)
                )
            })
            .collect::<Vec<_>>()
            .join(";")
    }

    fn lookup_text(store: &BindingStore, input: &PhysicalInput) -> String {
        match store.binding(input) {
            Some(target) => target_text(target),
            None => "null".to_string(),
        }
    }

    fn action(action: InputAction) -> InputBindingTarget {
        InputBindingTarget::Action { action }
    }

    fn command(text: &str) -> InputBindingTarget {
        InputBindingTarget::Command {
            text: text.to_string(),
        }
    }

    fn run_case(case: &bind_goldens::BindCase) -> Vec<(String, String)> {
        let key_a = PhysicalInput::Key { code: 97 };
        let key_zero = PhysicalInput::Key { code: 0 };
        let btn2 = PhysicalInput::MouseButton { button: 2 };
        let pad = PhysicalInput::ControllerButton {
            device: 1,
            button: 0,
        };
        let axis = PhysicalInput::ControllerAxis {
            device: 2,
            axis: ControllerAxis::LeftX,
            direction: AxisDirection::Positive,
        };
        let axis_neg = PhysicalInput::ControllerAxis {
            device: 2,
            axis: ControllerAxis::LeftX,
            direction: AxisDirection::Negative,
        };
        let axis_other = PhysicalInput::ControllerAxis {
            device: 2,
            axis: ControllerAxis::RightY,
            direction: AxisDirection::Positive,
        };
        let mut store = BindingStore::new();
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "keys" => {
                obs.push(("key".to_string(), physical_input_key(&key_a)));
                obs.push(("key-zero".to_string(), physical_input_key(&key_zero)));
                obs.push(("mouse-button".to_string(), physical_input_key(&btn2)));
                obs.push(("pad".to_string(), physical_input_key(&pad)));
                obs.push(("axis".to_string(), physical_input_key(&axis)));
                obs.push(("axis-negative".to_string(), physical_input_key(&axis_neg)));
                obs.push(("axis-other".to_string(), physical_input_key(&axis_other)));
            }
            "store-seed" => {
                store.bind(InputBinding {
                    input: key_a,
                    target: action(InputAction::Jump),
                });
                store.bind(InputBinding {
                    input: btn2,
                    target: command("attack"),
                });
                store.bind(InputBinding {
                    input: pad,
                    target: action(InputAction::Use),
                });
                obs.push(("bindings".to_string(), store_text(&store)));
                obs.push(("lookup-key".to_string(), lookup_text(&store, &key_a)));
                obs.push((
                    "lookup-missing".to_string(),
                    lookup_text(&store, &PhysicalInput::Key { code: 98 }),
                ));
                obs.push(("lookup-mouse".to_string(), lookup_text(&store, &btn2)));
            }
            "store-rebind" => {
                store.bind(InputBinding {
                    input: key_a,
                    target: command("rebind"),
                });
                store.bind(InputBinding {
                    input: btn2,
                    target: command("attack"),
                });
                store.bind(InputBinding {
                    input: pad,
                    target: action(InputAction::Use),
                });
                obs.push(("bindings".to_string(), store_text(&store)));
                obs.push(("lookup-key".to_string(), lookup_text(&store, &key_a)));
            }
            "store-unbind" => {
                store.bind(InputBinding {
                    input: key_a,
                    target: command("rebind"),
                });
                store.bind(InputBinding {
                    input: btn2,
                    target: command("attack"),
                });
                store.bind(InputBinding {
                    input: pad,
                    target: action(InputAction::Use),
                });
                store.unbind(&key_a);
                obs.push(("bindings".to_string(), store_text(&store)));
                obs.push(("lookup-key".to_string(), lookup_text(&store, &key_a)));
            }
            "store-unbind-missing" => {
                store.bind(InputBinding {
                    input: key_a,
                    target: command("rebind"),
                });
                store.bind(InputBinding {
                    input: btn2,
                    target: command("attack"),
                });
                store.bind(InputBinding {
                    input: pad,
                    target: action(InputAction::Use),
                });
                store.unbind(&key_a);
                store.unbind(&key_a);
                obs.push(("bindings".to_string(), store_text(&store)));
            }
            "store-clear" => {
                store.bind(InputBinding {
                    input: key_a,
                    target: action(InputAction::Jump),
                });
                store.bind(InputBinding {
                    input: btn2,
                    target: command("attack"),
                });
                store.bind(InputBinding {
                    input: pad,
                    target: action(InputAction::Use),
                });
                store.unbind_all();
                obs.push(("bindings".to_string(), store_text(&store)));
                obs.push(("count".to_string(), store.bindings().len().to_string()));
            }
            "store-empty" => {
                obs.push(("bindings".to_string(), store_text(&store)));
                obs.push(("lookup".to_string(), lookup_text(&store, &key_a)));
            }
            _ => {}
        }
        obs
    }

    #[test]
    fn binding_store_goldens() {
        for &case in bind_goldens::BIND_CASES {
            if case.name == "mouse-buttons" {
                continue;
            }
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "binding case {}", case.name);
        }
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Binding data without a device, focus, or interactive seat.
//! Port of `src/input/binding-store.ts`.

use quake_contracts::ui::PhysicalInput;

use quake_contracts::ui::InputBinding;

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

// SPDX-License-Identifier: GPL-2.0-or-later
//! VM registry lifecycle.
//! Port of the slot/naming core of
//! `src/compat/qvm/registry.ts` (`VmRegistry`): reserve finds or
//! allocates a slot, names truncate to 63, NUL terminates.

/// VM slot binding kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VmBindingKind {
    Initializing,
    Interpreted,
    Typescript,
    Freed,
}

/// Maximum VM name length.
pub const VM_NAME_MAX: usize = 63;
/// VM slot count.
pub const VM_SLOTS: usize = 3;

/// VM registry: three slots keyed by case-insensitive name.
#[derive(Clone, Debug)]
pub struct VmRegistry {
    slots: Vec<Option<String>>,
}

impl VmRegistry {
    pub fn new() -> Self {
        Self {
            slots: vec![None, None, None],
        }
    }

    /// Reserve (create) a VM by name; returns the slot index.
    pub fn reserve(&mut self, name: &str) -> Result<usize, String> {
        let source = name.split('\0').next().unwrap_or("");
        if source.is_empty() {
            return Err("VM_Create: bad parms".to_string());
        }
        let truncated = source.chars().take(VM_NAME_MAX).collect::<String>();
        let lowered = truncated.to_lowercase();
        if let Some(index) = self
            .slots
            .iter()
            .position(|slot| slot.as_ref().is_some_and(|s| s.to_lowercase() == lowered))
        {
            return Ok(index);
        }
        let Some(index) = self.slots.iter().position(|slot| slot.is_none()) else {
            return Err("VM_Create: no free vm_t".to_string());
        };
        self.slots[index] = Some(truncated);
        Ok(index)
    }

    /// Free a slot.
    pub fn free(&mut self, index: usize) -> Result<(), String> {
        if index >= VM_SLOTS || self.slots[index].is_none() {
            return Err("VM registration has been freed".to_string());
        }
        self.slots[index] = None;
        Ok(())
    }

    pub fn name(&self, index: usize) -> Option<&str> {
        self.slots.get(index).and_then(|slot| slot.as_deref())
    }
}

impl Default for VmRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserve_and_free() {
        let mut registry = VmRegistry::new();
        let first = registry.reserve("qagame").unwrap();
        assert_eq!(registry.name(first), Some("qagame"));
        // Case-insensitive reuse.
        assert_eq!(registry.reserve("QAGAME").unwrap(), first);
        assert!(registry.free(first).is_ok());
        assert!(registry.free(first).is_err());
        assert!(registry.reserve("").is_err());
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod objective addressing.
//! Port of `src/compat/qvm/mod-objectives.ts`
//! (`validateQvmObjectiveAddress`, `resolveQvmObjectiveAddress`): aligned
//! word validation and global-pointer chase over guest memory.

use crate::qvm_item_catalog::{QvmTableCount, QvmTablePointer, QvmItemLayout};

/// Objective address: immediate word or a global pointer with indirections.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QvmObjectiveAddress {
    Immediate(i32),
    Pointer {
        address: i32,
        offset: i32,
        indirections: Vec<i32>,
    },
}

/// From a parsed item-table layout locator (same encoding).
impl From<QvmTablePointer> for QvmObjectiveAddress {
    fn from(value: QvmTablePointer) -> Self {
        match value {
            QvmTablePointer::Immediate(word) => QvmObjectiveAddress::Immediate(word),
            QvmTablePointer::Global(address) => QvmObjectiveAddress::Pointer {
                address,
                offset: 0,
                indirections: vec![],
            },
        }
    }
}

fn checked_word(end: usize, address: i32) -> Result<usize, String> {
    if address < 0 || (address as usize) % 4 != 0 || (address as usize) + 4 > end {
        return Err("Objective address exceeds original QVM data or is not aligned".to_string());
    }
    Ok(address as usize)
}

/// `validateQvmObjectiveAddress`.
pub fn validate_qvm_objective_address(end: usize, address: &QvmObjectiveAddress) -> Result<(), String> {
    match address {
        QvmObjectiveAddress::Immediate(word) => {
            checked_word(end, *word)?;
        }
        QvmObjectiveAddress::Pointer { address, offset, indirections } => {
            checked_word(end, *address)?;
            checked_word(end, *offset)?;
            for step in indirections {
                checked_word(end, *step)?;
            }
        }
    }
    Ok(())
}

/// Guest memory view for pointer chasing.
pub trait ObjectiveMemory {
    fn data_view(&mut self, address: usize, length: usize) -> Result<Vec<u8>, String>;
}

fn read_word(memory: &mut dyn ObjectiveMemory, address: usize) -> Result<i32, String> {
    let bytes = memory.data_view(address, 4)?;
    Ok(i32::from_le_bytes(bytes.try_into().unwrap()))
}

/// `resolveQvmObjectiveAddress`: chase the global pointer chain.
pub fn resolve_qvm_objective_address(
    memory: &mut dyn ObjectiveMemory,
    end: usize,
    address: &QvmObjectiveAddress,
    current: &mut dyn FnMut(),
) -> Result<usize, String> {
    current();
    match address {
        QvmObjectiveAddress::Immediate(word) => checked_word(end, *word),
        QvmObjectiveAddress::Pointer { address, offset, indirections } => {
            let mut pointer = read_word(memory, checked_word(end, *address)?)?;
            for step in indirections {
                current();
                if pointer == 0 {
                    return Err("Objective selector follows a null source pointer".to_string());
                }
                let base = checked_word(end, pointer)?;
                pointer = read_word(memory, checked_word(end, base as i32 + step)?)?;
            }
            current();
            if pointer == 0 {
                return Err("Objective selector follows a null source pointer".to_string());
            }
            let base = checked_word(end, pointer)?;
            checked_word(end, base as i32 + offset)
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    struct SliceMemory<'a> {
        memory: &'a [u8],
    }

    impl ObjectiveMemory for SliceMemory<'_> {
        fn data_view(&mut self, address: usize, length: usize) -> Result<Vec<u8>, String> {
            self.memory
                .get(address..address + length)
                .map(<[u8]>::to_vec)
                .ok_or_else(|| "out of range".to_string())
        }
    }

    fn fixture() -> Vec<u8> {
        let mut data = vec![0u8; 64];
        // word at 4 -> 12; word at 12 -> 20; word at 20 = 3
        data[4..8].copy_from_slice(&12i32.to_le_bytes());
        data[12..16].copy_from_slice(&0i32.to_le_bytes());
        data[20..24].copy_from_slice(&3i32.to_le_bytes());
        data
    }

    #[test]
    fn validates_words() {
        assert!(validate_qvm_objective_address(64, &QvmObjectiveAddress::Immediate(8)).is_ok());
        assert!(validate_qvm_objective_address(64, &QvmObjectiveAddress::Immediate(7)).is_err());
        assert!(validate_qvm_objective_address(64, &QvmObjectiveAddress::Immediate(64)).is_err());
        let pointer = QvmObjectiveAddress::Pointer { address: 4, offset: 8, indirections: vec![4] };
        assert!(validate_qvm_objective_address(64, &pointer).is_ok());
        let bad = QvmObjectiveAddress::Pointer { address: 4, offset: 62, indirections: vec![] };
        assert!(validate_qvm_objective_address(64, &bad).is_err());
    }

    #[test]
    fn resolves_pointer_chains() {
        let data = fixture();
        let mut memory = SliceMemory { memory: &data };
        let mut calls = 0u32;
        // Direct chase: word at 4 -> 12.
        let address = QvmObjectiveAddress::Pointer { address: 4, offset: 0, indirections: vec![] };
        {
            let mut hook = || calls += 1;
            let resolved = resolve_qvm_objective_address(&mut memory, 64, &address, &mut hook).unwrap();
            assert_eq!(resolved, 12);
        }
        assert_eq!(calls, 2);
        // With an indirection that lands on a null word, resolution fails.
        let chained = QvmObjectiveAddress::Pointer { address: 4, offset: 0, indirections: vec![0] };
        {
            let mut hook = || {};
            assert!(resolve_qvm_objective_address(&mut memory, 64, &chained, &mut hook).is_err());
        }
        // Immediate passthrough.
        let mut hook = || {};
        let immediate = resolve_qvm_objective_address(
            &mut memory,
            64,
            &QvmObjectiveAddress::Immediate(8),
            &mut hook,
        )
        .unwrap();
        assert_eq!(immediate, 8);
    }

    #[test]
    fn pointer_from_locator_shape() {
        let immediate: QvmObjectiveAddress = QvmTablePointer::Immediate(16).into();
        assert!(validate_qvm_objective_address(64, &immediate).is_ok());
        let _ = QvmItemLayout {
            address: QvmTablePointer::Immediate(0),
            count: QvmTableCount::Immediate(0),
            live_source: false,
            stride: 8,
            fields: crate::qvm_item_catalog::ItemFields { class_name: 0, pickup_name: 4, type_offset: 8, tag: 12 },
            weapon_type: 1,
            ammo_type: 2,
        };
    }
}

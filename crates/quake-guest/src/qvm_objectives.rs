// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod objective addressing.
//! Port of `src/compat/qvm/mod-objectives.ts`
//! (`validateQvmObjectiveAddress`, `resolveQvmObjectiveAddress`): aligned
//! word validation and global-pointer chase over guest memory.

use crate::qvm_item_catalog::QvmTablePointer;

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
    if address < 0 || !(address as usize).is_multiple_of(4) || (address as usize) + 4 > end {
        return Err("Objective address exceeds original QVM data or is not aligned".to_string());
    }
    Ok(address as usize)
}

/// `validateQvmObjectiveAddress`.
pub fn validate_qvm_objective_address(
    end: usize,
    address: &QvmObjectiveAddress,
) -> Result<(), String> {
    match address {
        QvmObjectiveAddress::Immediate(word) => {
            checked_word(end, *word)?;
        }
        QvmObjectiveAddress::Pointer {
            address,
            offset,
            indirections,
        } => {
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
        QvmObjectiveAddress::Pointer {
            address,
            offset,
            indirections,
        } => {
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

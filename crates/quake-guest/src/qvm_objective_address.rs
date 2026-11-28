// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM objective address validation.
//! Port of `src/compat/qvm/mod-objectives.ts`
//! (`validateQvmObjectiveAddress` and its `word` check).

/// A QVM objective address: a plain word or a structured pointer chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QvmObjectiveAddress {
    Word(i64),
    Pointer {
        address: i64,
        offset: i64,
        indirections: Vec<i64>,
    },
}

/// `word`: the address must be a safe, 4-aligned word inside data end.
pub fn objective_word(end: i64, address: i64) -> Result<i64, String> {
    if address < 0 || address % 4 != 0 || address + 4 > end {
        return Err("Objective address exceeds original QVM data or is not aligned".to_string());
    }
    Ok(address)
}

/// `validateQvmObjectiveAddress`: every component must pass `word`.
pub fn validate_qvm_objective_address(
    end: i64,
    address: &QvmObjectiveAddress,
) -> Result<(), String> {
    match address {
        QvmObjectiveAddress::Word(word) => {
            objective_word(end, *word)?;
        }
        QvmObjectiveAddress::Pointer {
            address,
            offset,
            indirections,
        } => {
            objective_word(end, *address)?;
            objective_word(end, *offset)?;
            for offset in indirections {
                objective_word(end, *offset)?;
            }
        }
    }
    Ok(())
}

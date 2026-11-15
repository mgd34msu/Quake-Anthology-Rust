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
pub fn validate_qvm_objective_address(end: i64, address: &QvmObjectiveAddress) -> Result<(), String> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_aligned_in_range_words() {
        assert_eq!(objective_word(100, 0), Ok(0));
        assert_eq!(objective_word(100, 96), Ok(96));
    }

    #[test]
    fn rejects_out_of_range_and_unaligned() {
        assert!(objective_word(100, -4).is_err());
        assert!(objective_word(100, 2).is_err());
        assert!(objective_word(100, 100).is_err());
        assert!(objective_word(100, 104).is_err());
    }

    #[test]
    fn validates_plain_word_address() {
        assert!(validate_qvm_objective_address(64, &QvmObjectiveAddress::Word(8)).is_ok());
        assert!(validate_qvm_objective_address(64, &QvmObjectiveAddress::Word(10)).is_err());
    }

    #[test]
    fn validates_pointer_chains() {
        let address = QvmObjectiveAddress::Pointer {
            address: 0,
            offset: 4,
            indirections: vec![8, 12],
        };
        assert!(validate_qvm_objective_address(64, &address).is_ok());
        let bad = QvmObjectiveAddress::Pointer {
            address: 0,
            offset: 4,
            indirections: vec![8, 62],
        };
        assert!(validate_qvm_objective_address(64, &bad).is_err());
    }
}

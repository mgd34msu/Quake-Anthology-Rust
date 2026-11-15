// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM interpreter limits.
//! Constants from `src/compat/qvm/interpreter.ts`: the instruction
//! budget and the return-record capacity for the compiled-semantics
//! profile (two words per call).

/// Instructions allowed per invocation.
pub const QVM_INSTRUCTION_BUDGET: i64 = 100_000_000;
/// Return records capacity in words (2 * 65536 calls).
pub const QVM_MAX_RETURN_WORDS: usize = 131_072;
/// Return addresses push two words each.
pub const WORDS_PER_CALL: usize = 2;

/// Call-depth limit derived from the return-record capacity.
pub fn qvm_max_call_depth() -> usize {
    QVM_MAX_RETURN_WORDS / WORDS_PER_CALL
}

/// True when the return stack holds one more call.
pub fn has_return_capacity(current_words: usize) -> bool {
    current_words + WORDS_PER_CALL <= QVM_MAX_RETURN_WORDS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_constants_match_source() {
        assert_eq!(QVM_INSTRUCTION_BUDGET, 100_000_000);
        assert_eq!(QVM_MAX_RETURN_WORDS, 131_072);
    }

    #[test]
    fn call_depth_derives_from_capacity() {
        assert_eq!(qvm_max_call_depth(), 65_536);
        assert!(has_return_capacity(0));
        assert!(has_return_capacity(QVM_MAX_RETURN_WORDS - 2));
        assert!(!has_return_capacity(QVM_MAX_RETURN_WORDS));
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Rogue hint pathing.
//! Port of `src/content/q2/missionpacks/monsters/hints.ts`
//! (`monstersHintPathInitData`): hint chain constants and
//! next-node checks.

/// Hint endpoint marker.
pub const HINT_ENDPOINT: i64 = 1;

/// Maximum hint chains.
pub const MAX_HINT_CHAINS: i64 = 100;

/// Hold-forever timestamp (BigInt max / 1000).
pub fn hold_forever() -> f64 {
    9223372036854775.0
}

/// Hint chain entry.
#[derive(Clone, Debug, PartialEq)]
pub struct HintNode {
    pub chain: i64,
    pub next: Option<(u32, u32)>,
}

/// `monstersHintPathInitData` chain lookup: the chain at `index`
/// must have an entry and no endpoint shortcut.
pub fn hint_chain(steps: &[HintNode], index: usize) -> Option<i64> {
    steps.get(index).map(|node| node.chain)
}

/// Hint step maximum.
pub fn check_step(step: i64) -> Result<i64, String> {
    if !(0..MAX_HINT_CHAINS).contains(&step) {
        return Err("invalid hint step".to_string());
    }
    Ok(step)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hint_pathing() {
        assert_eq!(HINT_ENDPOINT, 1);
        assert_eq!(MAX_HINT_CHAINS, 100);
        assert_eq!(hold_forever(), 9223372036854775.0);
        let steps = vec![HintNode { chain: 3, next: Some((1, 0)) }];
        assert_eq!(hint_chain(&steps, 0), Some(3));
        assert_eq!(hint_chain(&steps, 5), None);
        assert_eq!(check_step(99).unwrap(), 99);
        assert!(check_step(100).is_err());
    }
}

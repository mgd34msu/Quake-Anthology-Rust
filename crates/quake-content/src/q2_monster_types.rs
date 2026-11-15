// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 monster type helpers.
//! Port of `recordAt` from `src/content/q2/foundation/monsters/types.ts`.
//! (The state/frame records themselves stay host-side; this is the
//! checked table index used by the monster source tables.)

/// `recordAt`: `values[index]`, erroring outside the table.
pub fn record_at<T>(values: &[T], index: usize) -> Result<&T, String> {
    values
        .get(index)
        .ok_or_else(|| format!("Monster source table index {index} outside {}", values.len()))
}

#[cfg(test)]
mod q2_monster_types_tests {
    use super::*;

    #[test]
    fn checked_index() {
        let table = ["a", "b", "c"];
        assert_eq!(record_at(&table, 1), Ok(&"b"));
        assert_eq!(record_at(&table, 3), Err("Monster source table index 3 outside 3".to_string()));
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 save-level kernels. Pure core of
//! `src/content/q3/base/game/save-module-values.ts`,
//! `save-level.ts`.

/// Module entity slot limit: 1024.
pub const MODULE_SLOT_LIMIT: i32 = 1024;
/// Cvar capture field count.
pub const CVAR_FIELDS: usize = 9;
/// Team votes count.
pub const TEAM_VOTES: usize = 2;
/// Voting clients count.
pub const VOTING_CLIENTS: usize = 2;
/// Vote fields.
pub const VOTE_FIELDS: [&str; 6] = [
    "time",
    "yes",
    "no",
    "string",
    "displayString",
    "executeTime",
];

/// Slot valid.
pub fn slot_valid(slot: i32) -> bool {
    (0..=1023).contains(&slot)
}
/// Module slot error message.
pub fn slot_error(slot: i32) -> String {
    if slot > 1023 {
        "module source entity slot exceeds table extent".to_string()
    } else {
        "module references an absent source entity slot".to_string()
    }
}
/// Vote valid: yes+no accounted.
pub fn vote_valid(yes: usize, no: usize, total: usize) -> bool {
    yes + no <= total
}
/// Table lengths valid: scores/voting/sorted/votes match level sizes.
pub fn tables_valid(
    scores: usize,
    want_scores: usize,
    voting: usize,
    sorted: usize,
    want_sorted: usize,
    votes: usize,
) -> bool {
    scores == want_scores
        && voting == VOTING_CLIENTS
        && sorted == want_sorted
        && votes == TEAM_VOTES
}

#[cfg(test)]
mod q3_save_level_tests {
    use super::*;

    #[test]
    fn slots() {
        assert_eq!(MODULE_SLOT_LIMIT, 1024);
        assert!(slot_valid(0));
        assert!(slot_valid(1023));
        assert!(!slot_valid(1024));
        assert!(!slot_valid(-1));
        assert_eq!(
            slot_error(2000),
            "module source entity slot exceeds table extent"
        );
        assert_eq!(
            slot_error(5),
            "module references an absent source entity slot"
        );
        assert_eq!(CVAR_FIELDS, 9);
    }

    #[test]
    fn level() {
        assert_eq!(TEAM_VOTES, 2);
        assert_eq!(VOTING_CLIENTS, 2);
        assert_eq!(VOTE_FIELDS.len(), 6);
        assert_eq!(VOTE_FIELDS[0], "time");
        assert!(vote_valid(2, 1, 3));
        assert!(!vote_valid(2, 2, 3));
        assert!(tables_valid(2, 2, 2, 4, 4, 2));
        assert!(!tables_valid(2, 2, 2, 4, 4, 1));
        assert!(!tables_valid(3, 2, 2, 4, 4, 2));
    }
}

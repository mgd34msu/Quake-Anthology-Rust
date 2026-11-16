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

// ---------------------------------------------------------------------------
// SaveReader decode/validation. Port of `captureQ3Level`/`restoreQ3Level`
// in `src/content/q3/base/game/save-level.ts`. TS decodes through
// `SaveReader(value, "q3.level")` from persistence; content cannot
// depend on persistence, so these bodies decode the same JSON envelope
// via `serde_json::Value` (as in `crate::q3_save_reader`), reusing
// `game_state::read_level_values` for the `values` half and the
// `tables_valid` length kernel above. Errors carry the `q3.level`
// reader path, mirroring `SaveFormatError` rendering (`{path}: {msg}`)
// and the exact `reader.fail` messages from TS.

use crate::game_state::{GameLevel, Q3LevelRecord, TeamVoteState, VoteState};
use serde_json::Value;

/// Team-vote fields (`teamVotes[]` entries in `save-level.ts`).
pub const TEAM_VOTE_FIELDS: [&str; 4] = ["time", "yes", "no", "string"];

fn level_field<'a>(value: &'a Value, path: &str, name: &str) -> Result<&'a Value, String> {
    value
        .get(name)
        .ok_or_else(|| format!("{path}.{name}: missing field"))
}

fn level_number(value: &Value, path: &str) -> Result<i32, String> {
    value
        .as_i64()
        .map(|value| value as i32)
        .ok_or_else(|| format!("{path}: expected a number"))
}

fn level_number_field(value: &Value, path: &str, name: &str) -> Result<i32, String> {
    level_number(level_field(value, path, name)?, &format!("{path}.{name}"))
}

fn level_string_field(value: &Value, path: &str, name: &str) -> Result<String, String> {
    level_field(value, path, name)?
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| format!("{path}.{name}: expected a string"))
}

/// `reader.field(name).list(value => value.number())`.
fn level_number_list(value: &Value, name: &str) -> Result<Vec<i32>, String> {
    let path = format!("q3.level.{name}");
    let list = level_field(value, "q3.level", name)?
        .as_array()
        .ok_or_else(|| format!("{path}: expected an array"))?;
    list.iter()
        .enumerate()
        .map(|(index, entry)| level_number(entry, &format!("{path}[{index}]")))
        .collect()
}

fn read_vote_at(value: &Value, path: &str) -> Result<VoteState, String> {
    Ok(VoteState {
        time: level_number_field(value, path, "time")?,
        yes: level_number_field(value, path, "yes")?,
        no: level_number_field(value, path, "no")?,
        string: level_string_field(value, path, "string")?,
        display_string: level_string_field(value, path, "displayString")?,
        execute_time: level_number_field(value, path, "executeTime")?,
    })
}

/// The `vote` table (`reader.field("vote")` in `restoreQ3Level`):
/// `time`/`yes`/`no`/`string`/`displayString`/`executeTime`.
pub fn read_vote_state(value: &Value) -> Result<VoteState, String> {
    read_vote_at(value, "q3.level.vote")
}

fn read_team_vote_at(value: &Value, path: &str) -> Result<TeamVoteState, String> {
    Ok(TeamVoteState {
        time: level_number_field(value, path, "time")?,
        yes: level_number_field(value, path, "yes")?,
        no: level_number_field(value, path, "no")?,
        string: level_string_field(value, path, "string")?,
    })
}

/// One `teamVotes[]` entry: `time`/`yes`/`no`/`string`.
pub fn read_team_vote_state(value: &Value) -> Result<TeamVoteState, String> {
    read_team_vote_at(value, "q3.level.teamVotes")
}

/// `reader.field("teamVotes").list(...)`.
fn read_team_votes(value: &Value) -> Result<Vec<TeamVoteState>, String> {
    let list = level_field(value, "q3.level", "teamVotes")?
        .as_array()
        .ok_or_else(|| "q3.level.teamVotes: expected an array".to_string())?;
    list.iter()
        .enumerate()
        .map(|(index, entry)| read_team_vote_at(entry, &format!("q3.level.teamVotes[{index}]")))
        .collect()
}

/// Table length check (`scores`/`voting`/`sorted`/`teams` in
/// `restoreQ3Level`): scores and sorted clients must match the live
/// table extents, voting clients and team votes must both be 2.
fn check_table_lengths(
    scores: &[i32],
    want_scores: usize,
    voting: &[i32],
    sorted: &[i32],
    want_sorted: usize,
    teams: &[TeamVoteState],
) -> Result<(), String> {
    if tables_valid(
        scores.len(),
        want_scores,
        voting.len(),
        sorted.len(),
        want_sorted,
        teams.len(),
    ) {
        Ok(())
    } else {
        Err("q3.level: Q3 level table length mismatch".to_string())
    }
}

/// The `first`/`second`/`red`/`blue` presence guard in
/// `restoreQ3Level` (defensive in TS after the length check).
fn team_tables(
    voting: &[i32],
    teams: &[TeamVoteState],
) -> Result<(i32, i32, TeamVoteState, TeamVoteState), String> {
    match (voting.first(), voting.get(1), teams.first(), teams.get(1)) {
        (Some(first), Some(second), Some(red), Some(blue)) => {
            Ok((*first, *second, red.clone(), blue.clone()))
        }
        _ => Err("q3.level: Q3 level team table missing".to_string()),
    }
}

/// `captureQ3Level` (struct form; delegates to the `game_state`
/// live-struct half).
pub fn capture_q3_level(level: &GameLevel) -> Q3LevelRecord {
    crate::game_state::capture_q3_level(level)
}

/// SaveReader decode form of `restoreQ3Level`: decode and validate the
/// captured level record without applying it. `team_scores_len` and
/// `sorted_clients_len` are the live table extents the TS length check
/// compares against (`level.teamScores.length`,
/// `level.sortedClients.length`); the `vote` table is read after the
/// length and team-table checks, matching TS error precedence.
pub fn read_q3_level(
    value: &Value,
    team_scores_len: usize,
    sorted_clients_len: usize,
) -> Result<Q3LevelRecord, String> {
    let values = crate::game_state::read_level_values(level_field(value, "q3.level", "values")?)?;
    let scores = level_number_list(value, "teamScores")?;
    let voting = level_number_list(value, "numTeamVotingClients")?;
    let sorted = level_number_list(value, "sortedClients")?;
    let teams = read_team_votes(value)?;
    check_table_lengths(
        &scores,
        team_scores_len,
        &voting,
        &sorted,
        sorted_clients_len,
        &teams,
    )?;
    let (first, second, red, blue) = team_tables(&voting, &teams)?;
    let vote = read_vote_at(level_field(value, "q3.level", "vote")?, "q3.level.vote")?;
    Ok(Q3LevelRecord {
        values,
        team_scores: scores,
        num_team_voting_clients: [first, second],
        sorted_clients: sorted,
        vote,
        team_votes: [red, blue],
    })
}

/// `restoreQ3Level` (SaveReader form): decode `value` and apply it to
/// `level` in TS order — level values first, then the table length
/// check, team scores, voting clients, sorted clients, the `vote`
/// fields, and finally the two team votes.
pub fn restore_q3_level(level: &mut GameLevel, value: &Value) -> Result<(), String> {
    let values = crate::game_state::read_level_values(level_field(value, "q3.level", "values")?)?;
    crate::game_state::restore_level_values(&mut level.values, &values);
    let scores = level_number_list(value, "teamScores")?;
    let voting = level_number_list(value, "numTeamVotingClients")?;
    let sorted = level_number_list(value, "sortedClients")?;
    let teams = read_team_votes(value)?;
    check_table_lengths(
        &scores,
        level.team_scores.len(),
        &voting,
        &sorted,
        level.sorted_clients.len(),
        &teams,
    )?;
    scores
        .iter()
        .enumerate()
        .for_each(|(index, score)| level.team_scores.set(index, *score));
    let (first, second, red, blue) = team_tables(&voting, &teams)?;
    level.num_team_voting_clients[0] = first;
    level.num_team_voting_clients[1] = second;
    sorted.iter().enumerate().for_each(|(index, slot)| {
        level.sorted_clients[index] = *slot;
    });
    let vote = level_field(value, "q3.level", "vote")?;
    level.vote.time = level_number_field(vote, "q3.level.vote", "time")?;
    level.vote.yes = level_number_field(vote, "q3.level.vote", "yes")?;
    level.vote.no = level_number_field(vote, "q3.level.vote", "no")?;
    level.vote.string = level_string_field(vote, "q3.level.vote", "string")?;
    level.vote.display_string = level_string_field(vote, "q3.level.vote", "displayString")?;
    level.vote.execute_time = level_number_field(vote, "q3.level.vote", "executeTime")?;
    level.team_votes[0] = red;
    level.team_votes[1] = blue;
    Ok(())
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

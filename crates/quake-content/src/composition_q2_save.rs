// NEEDS-LIB-REGISTRATION
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 composition save sub-state decode matrix.
//! Port of the decode side of `src/content/composition/q2/save.ts`
//! (`restoreQ2Product`): the ordered schema plane, the exact-once
//! version-1 record validation, the composition selection choices, and
//! the per-kind sub-state branch selection. Per-module codecs
//! (foundation/items/movers/monsters/weapons/players/base-entities/
//! missionpacks/rerelease) stay in their foundation modules; this
//! module carries the matrix every one of them shares.

/// Core schemas in capture order (`captureQ2Product`).
pub const CORE_SCHEMAS: [&str; 8] = [
    "q2:composition",
    "q2:foundation",
    "q2:items",
    "q2:movers",
    "q2:monsters",
    "q2:weapons",
    "q2:players",
    "q2:base-entities",
];

/// Checkpoint version for every record.
pub const SAVE_VERSION: i32 = 1;

/// One checkpoint record header (provider already filtered by caller).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2SaveRecord {
    pub schema: String,
    pub version: i32,
}

/// Sub-state decoded behind one schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2SubState {
    Composition,
    Foundation,
    Items,
    Movers,
    Monsters,
    Weapons,
    Players,
    BaseEntities,
    MissionPackItems,
    ExpansionMonsters,
    ExpansionEntities,
    RereleasePlayers,
    RereleaseEntities,
    Match,
}

/// Sub-state for an exact schema, or the expansion pattern.
pub fn sub_state(schema: &str) -> Option<Q2SubState> {
    match schema {
        "q2:composition" => Some(Q2SubState::Composition),
        "q2:foundation" => Some(Q2SubState::Foundation),
        "q2:items" => Some(Q2SubState::Items),
        "q2:movers" => Some(Q2SubState::Movers),
        "q2:monsters" => Some(Q2SubState::Monsters),
        "q2:weapons" => Some(Q2SubState::Weapons),
        "q2:players" => Some(Q2SubState::Players),
        "q2:base-entities" => Some(Q2SubState::BaseEntities),
        "q2:missionpack-items" => Some(Q2SubState::MissionPackItems),
        "q2:rerelease-players" => Some(Q2SubState::RereleasePlayers),
        "q2:rerelease-entities" => Some(Q2SubState::RereleaseEntities),
        "q2:match" => Some(Q2SubState::Match),
        _ if schema.ends_with("-monsters") && schema.starts_with("q2:") => {
            Some(Q2SubState::ExpansionMonsters)
        }
        _ if schema.ends_with("-entities") && schema.starts_with("q2:") => {
            Some(Q2SubState::ExpansionEntities)
        }
        _ => None,
    }
}

/// Match sub-state branch selected by `match.selection.kind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2MatchBranch {
    None,
    Tag,
    DeathBall,
    Horde,
    Ctf,
    Lmctf,
}

/// Match branch for a selection kind.
pub fn match_branch(kind: &str) -> Q2MatchBranch {
    match kind {
        "tag" => Q2MatchBranch::Tag,
        "deathball" => Q2MatchBranch::DeathBall,
        "horde" => Q2MatchBranch::Horde,
        "ctf" => Q2MatchBranch::Ctf,
        "lmctf" => Q2MatchBranch::Lmctf,
        _ => Q2MatchBranch::None,
    }
}

/// Allowed composition choices, in `restoreQ2Product` order.
pub const EDITIONS: [&str; 2] = ["classic", "rerelease"];
pub const PROGRAMS: [&str; 5] = ["baseq2", "xatrix", "rogue", "mg2", "n64"];
pub const MATCH_KINDS: [&str; 6] = ["standard", "tag", "deathball", "ctf", "lmctf", "horde"];

/// Required schemas for the assembled runtime, in capture order.
pub fn required_schemas(
    has_armory: bool,
    expansion_packs: &[&str],
    has_rerelease: bool,
    has_match: bool,
) -> Vec<String> {
    let mut schemas: Vec<String> = CORE_SCHEMAS.iter().map(|s| s.to_string()).collect();
    if has_armory {
        schemas.push("q2:missionpack-items".to_string());
    }
    for pack in expansion_packs {
        schemas.push(format!("q2:{pack}-monsters"));
        schemas.push(format!("q2:{pack}-entities"));
    }
    if has_rerelease {
        schemas.push("q2:rerelease-players".to_string());
        schemas.push("q2:rerelease-entities".to_string());
    }
    if has_match {
        schemas.push("q2:match".to_string());
    }
    schemas
}

/// Expected record count for the assembled runtime.
pub fn expected_record_count(
    has_armory: bool,
    expansions: usize,
    has_rerelease: bool,
    has_match: bool,
) -> usize {
    required_schemas(
        has_armory,
        &vec!["pack"; expansions],
        has_rerelease,
        has_match,
    )
    .len()
}

/// One record per required schema, version 1, no unknown schema
/// (`Missing or incompatible Q2 source checkpoint {schema}` in TS).
pub fn validate_record_matrix(records: &[Q2SaveRecord], required: &[String]) -> Result<(), String> {
    for schema in required {
        let mut matches = 0usize;
        for record in records {
            if &record.schema == schema {
                matches += 1;
                if record.version != SAVE_VERSION {
                    return Err(format!(
                        "Missing or incompatible Q2 source checkpoint {schema}"
                    ));
                }
            }
        }
        if matches != 1 {
            return Err(format!(
                "Missing or incompatible Q2 source checkpoint {schema}"
            ));
        }
    }
    Ok(())
}

/// Is `schema` one of the required schemas?
pub fn schema_required(schema: &str, required: &[String]) -> bool {
    required.iter().any(|s| s == schema)
}

/// Composition selection product check.
pub fn check_selection(
    edition: &str,
    program: &str,
    match_kind: &str,
    expected_edition: &str,
    expected_program: &str,
    expected_kind: &str,
) -> Result<(), String> {
    if !EDITIONS.contains(&edition) || edition != expected_edition {
        return Err("Q2 checkpoint belongs to a different source product".to_string());
    }
    if !PROGRAMS.contains(&program) || program != expected_program {
        return Err("Q2 checkpoint belongs to a different source product".to_string());
    }
    if !MATCH_KINDS.contains(&match_kind) || match_kind != expected_kind {
        return Err("Q2 checkpoint belongs to a different source match mode".to_string());
    }
    Ok(())
}

/// DeathBall rule check (`team1Skin`/`team2Skin`/`goalLimit`).
pub fn check_deathball_rules(
    match_kind: &str,
    team1_skin: &str,
    team2_skin: &str,
    goal_limit: f64,
    expected_team1: &str,
    expected_team2: &str,
    expected_goal: f64,
) -> Result<(), String> {
    if match_kind == "deathball"
        && (team1_skin != expected_team1
            || team2_skin != expected_team2
            || goal_limit != expected_goal)
    {
        return Err("Q2 checkpoint belongs to different DeathBall rules".to_string());
    }
    Ok(())
}

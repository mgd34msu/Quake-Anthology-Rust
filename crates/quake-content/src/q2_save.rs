// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 composition save schemas. Pure core of
//! `src/content/composition/q2/save.ts` plus live checkpoint codec.
//!
//! The TS `captureQ2Product`/`restoreQ2Product` codec serializes the
//! composition selection (`edition`/`program`/`match`/`deathmatchFlags`)
//! as `q2:composition` and validates every record's provider/schema/version
//! before attempting to decode sub-state. This module implements the same
//! validation and the composition-field encode/decode over the kernels above.

/// Core save schemas (always present).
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
/// Checkpoint version.
pub const SAVE_VERSION: i32 = 1;
/// Composition schema.
pub const COMPOSITION_SCHEMA: &str = "q2:composition";
/// Match schema.
pub const MATCH_SCHEMA: &str = "q2:match";
/// Expansion schema kinds: monsters + entities per pack.
pub const EXPANSION_KINDS: i32 = 2;

/// Core schema count.
pub fn core_count() -> usize {
    CORE_SCHEMAS.len()
}
/// Schema valid.
pub fn schema_valid(schema: &str) -> bool {
    CORE_SCHEMAS.contains(&schema) || schema == MATCH_SCHEMA
}
/// Expansion schema name.
pub fn expansion_schema(pack: &str, kind: &str) -> String {
    format!("q2:{pack}-{kind}")
}
/// Expected records: core + expansions*2 + optionals.
pub fn record_count(
    expansions: usize,
    missionpack_items: bool,
    rerelease: bool,
    match_present: bool,
) -> usize {
    let mut count = CORE_SCHEMAS.len() + expansions * EXPANSION_KINDS as usize;
    if missionpack_items {
        count += 1;
    }
    if rerelease {
        count += 2;
    }
    if match_present {
        count += 1;
    }
    count
}

// ---------------------------------------------------------------------------
// Live checkpoint codec (save.ts `captureQ2Product`/`restoreQ2Product`)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Q2Checkpoint {
    pub schema: String,
    pub version: i32,
    pub payload: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q2CompositionCheckpoint {
    pub edition: String,
    pub program: String,
    pub match_kind: String,
    pub team1_skin: String,
    pub team2_skin: String,
    pub goal_limit: f64,
    pub deathmatch_flags: i32,
}

pub fn encode_composition_checkpoint(cp: &Q2CompositionCheckpoint) -> String {
    format!(
        "{{\"edition\":\"{}\",\"program\":\"{}\",\"match\":{{\"kind\":\"{}\",\"team1Skin\":\"{}\",\"team2Skin\":\"{}\",\"goalLimit\":{}}},\"deathmatchFlags\":{}}}",
        cp.edition,
        cp.program,
        cp.match_kind,
        cp.team1_skin,
        cp.team2_skin,
        cp.goal_limit,
        cp.deathmatch_flags
    )
}

pub fn decode_composition_checkpoint(payload: &str) -> Result<Q2CompositionCheckpoint, String> {
    let edition = extract_string_field(payload, "edition").ok_or("missing edition")?;
    let program = extract_string_field(payload, "program").ok_or("missing program")?;
    let match_kind = extract_nested_string(payload, "match", "kind").ok_or("missing match kind")?;
    let team1 = extract_nested_string(payload, "match", "team1Skin").unwrap_or_default();
    let team2 = extract_nested_string(payload, "match", "team2Skin").unwrap_or_default();
    let goal = extract_nested_number(payload, "match", "goalLimit").unwrap_or(0.0);
    let deathmatch = extract_int_field(payload, "deathmatchFlags").unwrap_or(0);
    Ok(Q2CompositionCheckpoint {
        edition,
        program,
        match_kind,
        team1_skin: team1,
        team2_skin: team2,
        goal_limit: goal,
        deathmatch_flags: deathmatch,
    })
}

fn extract_string_field(s: &str, key: &str) -> Option<String> {
    let pat = format!("\"{}\":\"", key);
    let idx = s.find(&pat)?;
    let rest = &s[idx + pat.len()..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn extract_nested_string(s: &str, outer: &str, inner: &str) -> Option<String> {
    let outer_pat = format!("\"{}\":", outer);
    let outer_idx = s.find(outer_pat.as_str())?;
    let after = &s[outer_idx..];
    extract_string_field(after, inner)
}

fn extract_nested_number(s: &str, outer: &str, inner: &str) -> Option<f64> {
    let outer_pat = format!("\"{}\":", outer);
    let outer_idx = s.find(outer_pat.as_str())?;
    let after = &s[outer_idx..];
    let pat = format!("\"{}\":", inner);
    let idx = after.find(pat.as_str())?;
    let tail = after[idx + pat.len()..].trim_start();
    let mut end = 0;
    for (i, c) in tail.char_indices() {
        if c == ',' || c == '}' || c == ']' || c == '"' {
            end = i;
            break;
        }
    }
    if end == 0 {
        return None;
    }
    tail[..end].parse::<f64>().ok()
}

fn extract_int_field(s: &str, key: &str) -> Option<i32> {
    let pat = format!("\"{}\":", key);
    let idx = s.find(&pat)?;
    let tail = &s[idx + pat.len()..];
    let tail = tail.trim_start();
    let mut end = 0;
    for (i, c) in tail.char_indices() {
        if c == ',' || c == '}' || c == ']' || c == '"' {
            end = i;
            break;
        }
        if c == '-' || c.is_ascii_digit() {
            continue;
        } else {
            end = i;
            break;
        }
    }
    if end == 0 { return None; }
    tail[..end].parse::<i32>().ok()
}

/// `captureQ2Product` composition record plane: produces the composition
/// record plus the expected core records (opaque payloads for subsystems
/// whose capture lives in their foundation modules).
pub fn capture_q2_composition(
    edition: &str,
    program: &str,
    match_kind: &str,
    team1_skin: &str,
    team2_skin: &str,
    goal_limit: f64,
    deathmatch_flags: i32,
) -> Vec<Q2Checkpoint> {
    let cp = Q2CompositionCheckpoint {
        edition: edition.to_string(),
        program: program.to_string(),
        match_kind: match_kind.to_string(),
        team1_skin: team1_skin.to_string(),
        team2_skin: team2_skin.to_string(),
        goal_limit,
        deathmatch_flags,
    };
    let comp = Q2Checkpoint {
        schema: "q2:composition".to_string(),
        version: SAVE_VERSION,
        payload: encode_composition_checkpoint(&cp),
    };
    let mut out = vec![comp];
    for schema in CORE_SCHEMAS.iter().skip(1) {
        out.push(Q2Checkpoint {
            schema: schema.to_string(),
            version: SAVE_VERSION,
            payload: "{}".to_string(),
        });
    }
    out
}

/// `restoreQ2Product` read validation: exactly one record per schema,
/// version 1, composition fields match the assembled runtime.
pub fn validate_q2_records(
    records: &[Q2Checkpoint],
    edition: &str,
    program: &str,
    match_kind: &str,
    team1_skin: &str,
    team2_skin: &str,
    goal_limit: f64,
) -> Result<Q2CompositionCheckpoint, String> {
    // composition
    let comp_records: Vec<&Q2Checkpoint> = records
        .iter()
        .filter(|r| r.schema == "q2:composition")
        .collect();
    if comp_records.len() != 1 || comp_records[0].version != SAVE_VERSION {
        return Err("Missing or incompatible Q2 source checkpoint q2:composition".to_string());
    }
    let decoded = decode_composition_checkpoint(&comp_records[0].payload)?;
    if decoded.edition != edition || decoded.program != program {
        return Err("Q2 checkpoint belongs to a different source product".to_string());
    }
    if decoded.match_kind != match_kind {
        return Err("Q2 checkpoint belongs to a different source match mode".to_string());
    }
    if match_kind == "deathball"
        && (decoded.team1_skin != team1_skin
            || decoded.team2_skin != team2_skin
            || (decoded.goal_limit - goal_limit).abs() > f64::EPSILON)
    {
        return Err("Q2 checkpoint belongs to different DeathBall rules".to_string());
    }
    // every core schema must be present exactly once
    for schema in CORE_SCHEMAS.iter().skip(1) {
        let count = records.iter().filter(|r| &r.schema == schema).count();
        let versions_ok = records
            .iter()
            .filter(|r| &r.schema == schema)
            .all(|r| r.version == SAVE_VERSION);
        if count != 1 || !versions_ok {
            return Err(format!("Missing or incompatible Q2 source checkpoint {schema}"));
        }
    }
    Ok(decoded)
}

#[cfg(test)]
mod q2_save_tests {
    use super::*;

    #[test]
    fn schemas() {
        assert_eq!(CORE_SCHEMAS.len(), 8);
        assert_eq!(core_count(), 8);
        assert!(schema_valid("q2:weapons"));
        assert!(schema_valid("q2:match"));
        assert!(!schema_valid("q2:missing"));
        assert_eq!(COMPOSITION_SCHEMA, "q2:composition");
        assert_eq!(SAVE_VERSION, 1);
    }

    #[test]
    fn expansions() {
        assert_eq!(expansion_schema("xatrix", "monsters"), "q2:xatrix-monsters");
        assert_eq!(record_count(0, false, false, false), 8);
        assert_eq!(record_count(2, true, true, true), 16);
        assert_eq!(EXPANSION_KINDS, 2);
    }

    #[test]
    fn codec_roundtrip() {
        let cp = Q2CompositionCheckpoint {
            edition: "classic".to_string(),
            program: "baseq2".to_string(),
            match_kind: "standard".to_string(),
            team1_skin: "".to_string(),
            team2_skin: "".to_string(),
            goal_limit: 0.0,
            deathmatch_flags: 0x123,
        };
        let encoded = encode_composition_checkpoint(&cp);
        let decoded = decode_composition_checkpoint(&encoded).unwrap();
        assert_eq!(decoded, cp);
        // capture/validate roundtrip
        let records = capture_q2_composition("classic", "baseq2", "standard", "", "", 0.0, 0x123);
        assert_eq!(records.len(), 8);
        let validated = validate_q2_records(&records, "classic", "baseq2", "standard", "", "", 0.0).unwrap();
        assert_eq!(validated.deathmatch_flags, 0x123);
        // product mismatch
        assert!(validate_q2_records(&records, "rerelease", "baseq2", "standard", "", "", 0.0).is_err());
        assert!(validate_q2_records(&records, "classic", "xatrix", "standard", "", "", 0.0).is_err());
        // match mismatch
        assert!(validate_q2_records(&records, "classic", "baseq2", "ctf", "", "", 0.0).is_err());
        // missing schema
        let mut incomplete = records.clone();
        incomplete.retain(|r| r.schema != "q2:weapons");
        assert!(validate_q2_records(&incomplete, "classic", "baseq2", "standard", "", "", 0.0).is_err());
        // duplicate composition
        let mut dup = records.clone();
        dup.push(records[0].clone());
        assert!(validate_q2_records(&dup, "classic", "baseq2", "standard", "", "", 0.0).is_err());
        // version mismatch
        let mut badver = records.clone();
        badver[0].version = 99;
        assert!(validate_q2_records(&badver, "classic", "baseq2", "standard", "", "", 0.0).is_err());
        // deathball rules
        let db = capture_q2_composition("classic", "baseq2", "deathball", "a", "b", 5.0, 0);
        assert!(validate_q2_records(&db, "classic", "baseq2", "deathball", "a", "b", 5.0).is_ok());
        assert!(validate_q2_records(&db, "classic", "baseq2", "deathball", "a", "c", 5.0).is_err());
        assert!(validate_q2_records(&db, "classic", "baseq2", "deathball", "a", "b", 6.0).is_err());
    }
}

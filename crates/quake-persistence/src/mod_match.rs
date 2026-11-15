// SPDX-License-Identifier: GPL-2.0-or-later
//! Source match declarations.
//! Port of `src/content/mods/match.ts` (`readSourceTeamValues`,
//! `readSourceTeamAliases`, `readSourcePrimaryMatch`,
//! `readSourceObjectives`).

use quake_contracts::source_match::{
    SourceObjectiveDeclaration, SourceObjectiveRole, SourceObjectiveValue, SourceTeamAlias,
    SourceTeamValue,
};
use crate::save_value::{namespaced, SaveFormatError, SaveReader};

/// One team alias row.
pub type SourceTeamAliasRow = SourceTeamAlias;

/// One primary-match team row.
#[derive(Clone, Debug, PartialEq)]
pub struct SourcePrimaryTeam {
    pub source: Option<String>,
    pub team: Option<String>,
    pub arguments: Vec<String>,
}

/// Source primary match: score offset plus teams.
#[derive(Clone, Debug, PartialEq)]
pub struct SourcePrimaryMatch {
    pub score: i64,
    pub teams: Vec<SourcePrimaryTeam>,
}

/// Read source team values, validated as a team projection.
pub fn read_source_team_values(reader: &SaveReader<'_>) -> Result<Vec<SourceTeamValue>, SaveFormatError> {
    let values = reader.list(|entry| {
        Ok(SourceTeamValue {
            value: entry.field("value")?.finite()?,
            team: entry.field("team")?.nullable(|v| v.string())?,
        })
    })?;
    quake_contracts::source_match::validate_source_match_field(
        &quake_contracts::source_match::SourceMatchField::Team { values: values.clone() },
    )
    .map_err(|message| SaveFormatError {
        path: String::new(),
        message,
    })?;
    Ok(values)
}

/// Read source team aliases (distinct original and shared identities).
pub fn read_source_team_aliases(reader: &SaveReader<'_>) -> Result<Vec<SourceTeamAlias>, SaveFormatError> {
    let values = reader.list(|value| {
        Ok(SourceTeamAlias {
            source: value.field("source")?.nullable(|v| v.string())?,
            team: value.field("team")?.nullable(|v| v.string())?,
        })
    })?;
    let mut sources = std::collections::HashSet::new();
    let mut teams = std::collections::HashSet::new();
    for alias in &values {
        if !sources.insert(&alias.source) || !teams.insert(&alias.team) ||
            alias.source.as_deref() == Some("") || alias.team.as_deref() == Some("")
        {
            return reader.fail("team aliases require distinct original and shared identities");
        }
    }
    Ok(values)
}

/// Read a source primary match against a client record size in bytes.
pub fn read_source_primary_match(
    reader: &SaveReader<'_>,
    client_bytes: i64,
) -> Result<SourcePrimaryMatch, SaveFormatError> {
    let score_reader = reader.field("score")?;
    let score = score_reader.integer(0)?;
    let teams_reader = reader.field("teams")?;
    if score % 4 != 0 || score + 4 > client_bytes {
        return score_reader.fail("score is outside the original client record");
    }
    let teams = teams_reader.list(|value| {
        Ok(SourcePrimaryTeam {
            source: value.field("source")?.nullable(|v| v.string())?,
            team: value.field("team")?.nullable(|v| v.string())?,
            arguments: value.field("arguments")?.list(|argument| argument.string())?,
        })
    })?;
    let mut sources = std::collections::HashSet::new();
    let mut teams_seen = std::collections::HashSet::new();
    for team in &teams {
        if !sources.insert(&team.source)
            || !teams_seen.insert(&team.team)
            || team.arguments.is_empty()
            || team.arguments.iter().any(|argument| {
                argument.is_empty() || argument.contains(['\0', '\r', '\n'])
            })
        {
            return teams_reader.fail(
                "team changes require distinct identities and complete original command arguments",
            );
        }
    }
    Ok(SourcePrimaryMatch { score, teams })
}

/// Read source objective declarations. `scalar` reads a state storage
/// value, `reference` a carrier/target reference and `call` a change call.
pub fn read_source_objectives<Scalar, Reference, Call>(
    reader: &SaveReader<'_>,
    scalar: impl Fn(&SaveReader<'_>) -> Result<Scalar, SaveFormatError>,
    reference: impl Fn(&SaveReader<'_>) -> Result<Reference, SaveFormatError>,
    call: impl Fn(&SaveReader<'_>) -> Result<Call, SaveFormatError>,
) -> Result<Vec<SourceObjectiveDeclaration<Scalar, Reference, Call>>, SaveFormatError> {
    let declarations = reader.list(|value| {
        let state = value.field("state")?;
        let values = state.field("values")?.list(|entry| {
            Ok(SourceObjectiveValue {
                value: entry.field("value")?.finite()?,
                stage: entry.field("stage")?.string()?,
                complete: entry.field("complete")?.boolean()?,
            })
        })?;
        let mut seen_values = std::collections::HashSet::new();
        let mut seen_stages = std::collections::HashSet::new();
        if values.is_empty()
            || values.iter().any(|row| !seen_values.insert(row.value.to_bits()))
            || values.iter().any(|row| !seen_stages.insert(&row.stage))
            || values.iter().any(|row| row.stage.is_empty())
        {
            return state.fail("objective stages require distinct source values and shared names");
        }
        let common_id = namespaced(&value.field("id")?)?;
        let storage = scalar(&state.field("storage")?)?;
        let carrier = value.field("carrier")?.nullable(|entry| reference(&entry))?;
        let target = value.field("target")?.nullable(|entry| reference(&entry))?;
        let role = value
            .field("role")?
            .choice(&["owned", "borrowed"])?;
        let declaration = if role == "owned" {
            SourceObjectiveDeclaration {
                id: common_id,
                state_storage: storage,
                state_values: values,
                carrier,
                target,
                role: SourceObjectiveRole::Owned,
                change: value.field("change")?.nullable(|entry| call(&entry))?,
                campaign_gate: value.field("campaignGate")?.boolean()?,
                bot_goal: value.field("botGoal")?.boolean()?,
                writable: false,
            }
        } else {
            SourceObjectiveDeclaration {
                id: common_id,
                state_storage: storage,
                state_values: values,
                carrier,
                target,
                role: SourceObjectiveRole::Borrowed,
                change: None,
                campaign_gate: false,
                bot_goal: false,
                writable: value.field("writable")?.boolean()?,
            }
        };
        Ok(declaration)
    })?;
    let mut seen = std::collections::HashSet::new();
    if declarations.iter().any(|declaration| !seen.insert(declaration.id.clone())) {
        return reader.fail("duplicate objective channel");
    }
    Ok(declarations)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn team_values_and_aliases() {
        let values = json!([{"value": 1.0, "team": "red"}, {"value": 2.0, "team": null}]);
        let parsed = read_source_team_values(&SaveReader::with_path(&values, "t")).unwrap();
        assert_eq!(parsed.len(), 2);
        let bad = json!([{"value": 1.0, "team": "red"}, {"value": 1.0, "team": "blue"}]);
        assert!(read_source_team_values(&SaveReader::with_path(&bad, "t")).is_err());
        let aliases = json!([{"source": "a", "team": "x"}, {"source": null, "team": null}]);
        assert_eq!(read_source_team_aliases(&SaveReader::with_path(&aliases, "a")).unwrap().len(), 2);
    }

    #[test]
    fn primary_match() {
        let value = json!({
            "score": 24,
            "teams": [{"source": "a", "team": "x", "arguments": ["arg1"]}],
        });
        let parsed = read_source_primary_match(&SaveReader::with_path(&value, "m"), 100).unwrap();
        assert_eq!(parsed.score, 24);
        let bad = json!({"score": 25, "teams": []});
        assert!(read_source_primary_match(&SaveReader::with_path(&bad, "m"), 100).is_err());
    }

    #[test]
    fn objectives() {
        let value = json!([{
            "id": "obj:test",
            "state": {
                "storage": "field:count",
                "values": [{"value": 1.0, "stage": "start", "complete": false}],
            },
            "carrier": null,
            "target": null,
            "role": "owned",
            "campaignGate": false,
            "botGoal": false,
            "change": null,
        }]);
        let parsed = read_source_objectives(
            &SaveReader::with_path(&value, "o"),
            |reader| reader.string(),
            |reader| reader.string(),
            |reader| reader.string(),
        )
        .unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].role, SourceObjectiveRole::Owned);
        let bad = json!([{
            "id": "obj:test",
            "state": {
                "storage": "field:count",
                "values": [
                    {"value": 1.0, "stage": "start", "complete": false},
                    {"value": 1.0, "stage": "stop", "complete": true},
                ],
            },
            "carrier": null, "target": null, "role": "owned",
            "campaignGate": false, "botGoal": false, "change": null,
        }]);
        assert!(read_source_objectives(
            &SaveReader::with_path(&bad, "o"),
            |reader| reader.string(),
            |reader| reader.string(),
            |reader| reader.string(),
        )
        .is_err());
    }
}

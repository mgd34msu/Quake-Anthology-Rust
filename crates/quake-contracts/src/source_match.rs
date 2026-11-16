// SPDX-License-Identifier: GPL-2.0-or-later
//! Source match projection contracts.
//! Port of `src/contracts/source-match.ts`.

use crate::gameplay::MissionGate;
use crate::gameplay::ObjectiveId;
use crate::identity::{ActorId, ProviderId};

#[derive(Clone, Debug, PartialEq)]
pub struct SourceTeamValue {
    pub value: f64,
    pub team: Option<String>,
}

pub trait SourceMatchPlayer {
    fn owner(&self) -> &ProviderId;
    fn team(&self) -> Option<String>;
    fn score(&self) -> f64;
    fn set_team(&mut self, team: Option<String>);
    fn set_score(&mut self, score: f64);
}

#[derive(Clone, Debug, PartialEq)]
pub struct SourceObjectiveState {
    pub stage: String,
    pub complete: bool,
    pub carrier: Option<ActorId>,
    pub target: Option<ActorId>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SourceObjectiveChange {
    pub stage: String,
    pub carrier: Option<ActorId>,
    pub target: Option<ActorId>,
}

pub trait SourceObjectiveBinding {
    fn owner(&self) -> &ProviderId;
    fn id(&self) -> &ObjectiveId;
    fn campaign_gate(&self) -> bool;
    fn bot_goal(&self) -> bool;
    fn read(&self) -> SourceObjectiveState;
    fn change(&mut self, request: SourceObjectiveChange);
}

/// One original value/stage pair of a declared objective.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceObjectiveValue {
    pub value: f64,
    pub stage: String,
    pub complete: bool,
}

/// Whether an objective projects the original owner or borrows another owner's channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceObjectiveRole {
    Owned,
    Borrowed,
}

/// `SourceObjectiveDeclaration<Scalar, Reference, Call>` in `src/contracts/source-match.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceObjectiveDeclaration<Scalar, Reference, Call> {
    pub id: ObjectiveId,
    pub state_storage: Scalar,
    pub state_values: Vec<SourceObjectiveValue>,
    pub carrier: Option<Reference>,
    pub target: Option<Reference>,
    pub role: SourceObjectiveRole,
    /// Borrowed declarations never invoke; owned declarations may be null.
    pub change: Option<Call>,
    pub campaign_gate: bool,
    pub bot_goal: bool,
    pub writable: bool,
}

pub struct ObjectiveRow {
    pub id: ObjectiveId,
    pub state: SourceObjectiveState,
    pub bot_goal: bool,
}

pub fn source_team(values: &[SourceTeamValue], value: f64) -> Result<Option<String>, String> {
    match values.iter().find(|entry| entry.value == value) {
        Some(entry) => Ok(entry.team.clone()),
        None => Err(format!(
            "Original team value {} has no declared shared identity",
            if value == 0.0 { 0.0_f64 } else { value }
        )),
    }
}

pub fn original_team(values: &[SourceTeamValue], team: &Option<String>) -> Result<f64, String> {
    match values.iter().find(|entry| &entry.team == team) {
        Some(entry) => Ok(entry.value),
        None => Err(format!(
            "Shared team {} has no declared original value",
            team.as_deref().unwrap_or("unassigned")
        )),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SourceMatchField {
    Score,
    Team { values: Vec<SourceTeamValue> },
}

pub fn validate_source_match_field(field: &SourceMatchField) -> Result<(), String> {
    let SourceMatchField::Team { values } = field else {
        return Ok(());
    };
    if values.is_empty()
        || (0..values.len()).any(|i| (0..i).any(|j| values[i].value == values[j].value))
        || (0..values.len()).any(|i| (0..i).any(|j| values[i].team == values[j].team))
        || values
            .iter()
            .any(|v| !v.value.is_finite() || v.team.as_deref() == Some(""))
    {
        return Err(
            "Team projection requires distinct original values and shared identities".to_string(),
        );
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub struct SourceTeamAlias {
    pub source: Option<String>,
    pub team: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SourceTeamCommand {
    pub source: Option<String>,
    pub team: Option<String>,
    pub arguments: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SourcePrimaryMatch {
    pub score: f64,
    pub teams: Vec<SourceTeamCommand>,
}

pub fn source_team_command(
    profile: &SourcePrimaryMatch,
    team: &Option<String>,
) -> Result<Vec<String>, String> {
    match profile.teams.iter().find(|value| &value.team == team) {
        Some(command) => Ok(command.arguments.clone()),
        None => Err(format!(
            "The original source has no declared command for team {}",
            team.as_deref().unwrap_or("unassigned")
        )),
    }
}

pub fn source_score(value: f64) -> Result<f64, String> {
    if value.fract() != 0.0 || value < -0x8000_0000_i64 as f64 || value > 0x7fff_ffff_i64 as f64 {
        return Err("Original score requires an int32 value".to_string());
    }
    Ok(value)
}

pub fn read_source_match_field<S: SourceMatchServices>(
    match_: &mut Option<S>,
    actor: &ActorId,
    field: &SourceMatchField,
) -> Result<f64, String> {
    let Some(services) = match_.as_mut() else {
        return Err("Component match fields require destination match services".to_string());
    };
    let player = services.player(actor)?;
    match field {
        SourceMatchField::Score => Ok(player.map(|p| p.score()).unwrap_or(0.0)),
        SourceMatchField::Team { values } => original_team(values, &player.and_then(|p| p.team())),
    }
}

pub fn write_source_match_field<S: SourceMatchServices>(
    match_: &mut Option<S>,
    actor: &ActorId,
    field: &SourceMatchField,
    value: f64,
) -> Result<(), String> {
    let Some(services) = match_.as_mut() else {
        return Err("Component match mutation requires an admitted destination player".to_string());
    };
    let mut player = services.player(actor)?;
    let Some(player) = player.as_mut() else {
        return Err("Component match mutation requires an admitted destination player".to_string());
    };
    match field {
        SourceMatchField::Score => player.set_score(value),
        SourceMatchField::Team { values } => player.set_team(source_team(values, value)?),
    }
    Ok(())
}

/// `SourceMatchServices` surface (`player`/`objective`/`objectives`/`gates` + bindings).
pub trait SourceMatchServices {
    fn player(&mut self, actor: &ActorId) -> Result<Option<Box<dyn SourceMatchPlayer>>, String>;
    fn bind_objective(&mut self, binding: Box<dyn SourceObjectiveBinding>) -> Result<u64, String>;
    fn unbind_objective(&mut self, token: u64) -> bool;
    fn objective(&mut self, id: &str) -> Option<SourceObjectiveState>;
    fn change_objective(
        &mut self,
        id: &str,
        request: SourceObjectiveChange,
    ) -> Result<Option<SourceObjectiveState>, String>;
    fn objectives(&mut self) -> Vec<ObjectiveRow>;
    fn gates(&mut self) -> Vec<MissionGate>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn team_values() -> Vec<SourceTeamValue> {
        vec![
            SourceTeamValue {
                value: 0.0,
                team: None,
            },
            SourceTeamValue {
                value: 1.0,
                team: Some("red".to_string()),
            },
            SourceTeamValue {
                value: 2.0,
                team: Some("blue".to_string()),
            },
        ]
    }

    struct FakePlayer {
        team: Option<String>,
        score: f64,
    }

    impl SourceMatchPlayer for FakePlayer {
        fn owner(&self) -> &ProviderId {
            static OWNER: ProviderId = String::new();
            &OWNER
        }
        fn team(&self) -> Option<String> {
            self.team.clone()
        }
        fn score(&self) -> f64 {
            self.score
        }
        fn set_team(&mut self, team: Option<String>) {
            self.team = team;
        }
        fn set_score(&mut self, score: f64) {
            self.score = score;
        }
    }

    struct FakeServices {
        team: Option<String>,
        score: f64,
    }

    impl SourceMatchServices for FakeServices {
        fn player(&mut self, _actor: &ActorId) -> Result<Option<Box<dyn SourceMatchPlayer>>, String> {
            Ok(Some(Box::new(FakePlayer {
                team: self.team.clone(),
                score: self.score,
            })))
        }
        fn bind_objective(&mut self, _b: Box<dyn SourceObjectiveBinding>) -> Result<u64, String> {
            Err("not used".to_string())
        }
        fn unbind_objective(&mut self, _t: u64) -> bool {
            false
        }
        fn objective(&mut self, _id: &str) -> Option<SourceObjectiveState> {
            None
        }
        fn change_objective(
            &mut self,
            _id: &str,
            _r: SourceObjectiveChange,
        ) -> Result<Option<SourceObjectiveState>, String> {
            Ok(None)
        }
        fn objectives(&mut self) -> Vec<ObjectiveRow> {
            Vec::new()
        }
        fn gates(&mut self) -> Vec<MissionGate> {
            Vec::new()
        }
    }

    #[test]
    fn team_round_trip_matches_ts() {
        // `sourceTeam`/`originalTeam` in `contracts/source-match.ts` map
        // the declared original values to shared team identities.
        let values = team_values();
        assert_eq!(source_team(&values, 1.0).unwrap(), Some("red".to_string()));
        assert_eq!(source_team(&values, 0.0).unwrap(), None);
        assert_eq!(original_team(&values, &Some("blue".to_string())).unwrap(), 2.0);
        assert!(source_team(&values, 9.0).is_err());
        assert!(original_team(&values, &Some("green".to_string())).is_err());
    }

    #[test]
    fn field_validation_matches_ts() {
        // `validateSourceMatchField` requires distinct values and
        // identities; empty teams are rejected.
        assert!(validate_source_match_field(&SourceMatchField::Score).is_ok());
        assert!(validate_source_match_field(&SourceMatchField::Team {
            values: team_values()
        })
        .is_ok());
        assert!(validate_source_match_field(&SourceMatchField::Team { values: vec![] }).is_err());
        let dup = vec![
            SourceTeamValue {
                value: 1.0,
                team: Some("red".to_string()),
            },
            SourceTeamValue {
                value: 1.0,
                team: Some("blue".to_string()),
            },
        ];
        assert!(validate_source_match_field(&SourceMatchField::Team { values: dup }).is_err());
    }

    #[test]
    fn score_requires_int32() {
        // `sourceScore` in `contracts/source-match.ts`.
        assert_eq!(source_score(42.0).unwrap(), 42.0);
        assert!(source_score(1.5).is_err());
    }

    #[test]
    fn score_field_reads_player_score() {
        let mut services = Some(FakeServices {
            team: None,
            score: 7.0,
        });
        let owner = crate::identity::create_identity_owner("test");
        let actor = owner.actor(1, 1);
        assert_eq!(
            read_source_match_field(&mut services, &actor, &SourceMatchField::Score).unwrap(),
            7.0
        );
        write_source_match_field(&mut services, &actor, &SourceMatchField::Score, 3.0).unwrap();
    }

    #[test]
    fn services_required_error_matches_ts() {
        // `readSourceMatchField` without destination services throws
        // "Component match fields require destination match services".
        let mut none: Option<FakeServices> = None;
        let owner = crate::identity::create_identity_owner("test");
        let actor = owner.actor(1, 1);
        let err = read_source_match_field(&mut none, &actor, &SourceMatchField::Score)
            .unwrap_err();
        assert_eq!(
            err,
            "Component match fields require destination match services"
        );
    }
}

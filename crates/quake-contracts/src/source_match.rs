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

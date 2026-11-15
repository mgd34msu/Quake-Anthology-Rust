// SPDX-License-Identifier: GPL-2.0-or-later
//! Team Arena override checkpoints.
//! Port of `src/app/bootstrap/team-arena-overrides.ts`
//! (`captureTeamArenaOverrides`, `decodeTeamArenaOverrides`,
//! `saveTeamArenaOverrides`, `applyTeamArenaOverrides`,
//! `releaseTeamArenaOverrides`, `teamArenaArchiveEntries`;
//! `readTeamArenaOverrides` and the `SaveImage` assembly stay host-side
//! with the simulation save plumbing).

use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
use quake_core::cvars::{CvarFlag, CvarRegistry};
use quake_contracts::identity::create_identity_owner;
use quake_persistence::save_value::{encode_checkpoint_value, SaveFormatError, SaveReader};
use serde_json::{json, Value as JsonValue};

/// `OverrideSeat`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverrideSeat {
    pub seat: i64,
    pub client: i64,
}

/// One saved override row: the seat's `ui_drawTimer` baseline and the
/// effective `cg_drawTimer`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverrideSeatRow {
    pub seat: i64,
    pub client: i64,
    pub baseline: String,
    pub effective: String,
}

/// `TeamArenaOverrides`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamArenaOverrides {
    pub phase: String,
    pub seats: Vec<OverrideSeatRow>,
}

/// `OverrideRegistry`: a seat pair bound to its cvar registry.
pub struct OverrideRegistry {
    pub seat: i64,
    pub client: i64,
    pub registry: CvarRegistry,
}

/// `teamArenaServerOverrides` in `team-arena-skirmish.ts`.
pub const TEAM_ARENA_SERVER_OVERRIDES: [(&str, &str); 6] = [
    ("capturelimit", "ui_saveCaptureLimit"),
    ("fraglimit", "ui_saveFragLimit"),
    ("g_doWarmup", "ui_doWarmup"),
    ("g_warmup", "ui_Warmup"),
    ("sv_pure", "ui_pure"),
    ("g_friendlyFire", "ui_friendlyFire"),
];

const SCHEMA: &str = "world:team-arena-overrides";

fn require_seats(state: &TeamArenaOverrides, expected: &[OverrideSeat]) -> Result<(), String> {
    let seats_ok = state.seats.len() == expected.len()
        && state.seats.iter().map(|row| row.seat).collect::<std::collections::HashSet<_>>().len() == state.seats.len()
        && state.seats.iter().map(|row| row.client).collect::<std::collections::HashSet<_>>().len() == state.seats.len()
        && state.seats.iter().all(|row| expected.iter().any(|seat| seat.seat == row.seat && seat.client == row.client));
    if seats_ok {
        Ok(())
    } else {
        Err("Saved Team Arena override seats do not match local clients".to_string())
    }
}

/// `captureTeamArenaOverrides`.
pub fn capture_team_arena_overrides(seats: &[OverrideRegistry]) -> Result<TeamArenaOverrides, String> {
    let mut rows = Vec::new();
    for row in seats {
        let baseline = row
            .registry
            .get("ui_drawTimer")
            .ok_or_else(|| "Team Arena timer baseline is missing".to_string())?;
        let effective = row.registry.get("cg_drawTimer").map(|read| read.value).unwrap_or_default();
        rows.push(OverrideSeatRow { seat: row.seat, client: row.client, baseline: baseline.value, effective });
    }
    let state = TeamArenaOverrides { phase: "active".to_string(), seats: rows };
    let expected: Vec<OverrideSeat> = seats.iter().map(|row| OverrideSeat { seat: row.seat, client: row.client }).collect();
    require_seats(&state, &expected)?;
    Ok(state)
}

/// `decodeTeamArenaOverrides`.
pub fn decode_team_arena_overrides(value: &JsonValue, seats: &[OverrideSeat]) -> Result<TeamArenaOverrides, SaveFormatError> {
    let reader = SaveReader::with_path(value, "Team Arena overrides");
    let phase = reader.field("phase")?.string()?;
    if phase != "active" && phase != "released" {
        return reader.fail("invalid override phase");
    }
    let state = TeamArenaOverrides {
        phase,
        seats: reader.field("seats")?.list(|row| {
            Ok(OverrideSeatRow {
                seat: row.field("seat")?.integer(0)?,
                client: row.field("client")?.integer(0)?,
                baseline: row.field("baseline")?.string()?,
                effective: row.field("effective")?.string()?,
            })
        })?,
    };
    require_seats(&state, seats).map_err(|message| SaveFormatError { path: "Team Arena overrides".to_string(), message })?;
    Ok(state)
}

/// `saveTeamArenaOverrides` core: the checkpoint bytes for `state`.
pub fn encode_team_arena_overrides(state: &TeamArenaOverrides, seats: &[OverrideRegistry]) -> Result<Vec<u8>, SaveFormatError> {
    let expected: Vec<OverrideSeat> = seats.iter().map(|row| OverrideSeat { seat: row.seat, client: row.client }).collect();
    require_seats(state, &expected).map_err(|message| SaveFormatError { path: "Team Arena overrides".to_string(), message })?;
    let saved = json!({
        "phase": state.phase,
        "seats": state
            .seats
            .iter()
            .map(|row| {
                let seat = seats.iter().find(|seat| seat.seat == row.seat && seat.client == row.client).unwrap_or_else(|| {
                    panic!("Missing saved override seat");
                });
                json!({
                    "seat": row.seat,
                    "client": row.client,
                    "baseline": row.baseline,
                    "effective": seat.registry.get("cg_drawTimer").map(|read| read.value).unwrap_or_default(),
                })
            })
            .collect::<Vec<_>>(),
    });
    encode_checkpoint_value(&saved)
}

/// `applyTeamArenaOverrides`.
pub fn apply_team_arena_overrides(state: Option<&TeamArenaOverrides>, seats: &mut [OverrideRegistry]) -> Result<(), String> {
    let Some(state) = state else { return Ok(()) };
    let expected: Vec<OverrideSeat> = seats.iter().map(|row| OverrideSeat { seat: row.seat, client: row.client }).collect();
    require_seats(state, &expected)?;
    if state.phase == "released" {
        return Ok(());
    }
    for row in &state.seats {
        let seat = seats.iter_mut().find(|seat| seat.seat == row.seat && seat.client == row.client).ok_or_else(|| "Missing override seat".to_string())?;
        seat.registry.set("ui_drawTimer", &row.baseline);
        seat.registry.set("cg_drawTimer", &row.effective);
    }
    Ok(())
}

/// `releaseTeamArenaOverrides`.
pub fn release_team_arena_overrides(state: Option<&TeamArenaOverrides>, seats: &mut [OverrideRegistry]) -> Result<Option<TeamArenaOverrides>, String> {
    let Some(state) = state else { return Ok(None) };
    if state.phase == "released" {
        return Ok(Some(state.clone()));
    }
    let expected: Vec<OverrideSeat> = seats.iter().map(|row| OverrideSeat { seat: row.seat, client: row.client }).collect();
    require_seats(state, &expected)?;
    for row in &state.seats {
        let seat = seats.iter_mut().find(|seat| seat.seat == row.seat && seat.client == row.client).ok_or_else(|| "Missing override seat".to_string())?;
        seat.registry.set("cg_drawTimer", &row.baseline);
    }
    Ok(Some(TeamArenaOverrides { phase: "released".to_string(), seats: state.seats.clone() }))
}

/// `teamArenaArchiveEntries`.
pub fn team_arena_archive_entries(
    registry: &CvarRegistry,
    state: Option<&TeamArenaOverrides>,
    seat: Option<i64>,
) -> Result<Vec<(String, String)>, String> {
    let entries = registry.archive_entries();
    let Some(state) = state.filter(|state| state.phase == "active") else { return Ok(entries) };
    let mut out = Vec::new();
    for (name, value) in entries {
        if let Some(seat_number) = seat {
            let saved = state.seats.iter().find(|row| row.seat == seat_number);
            let value = if name.to_lowercase() == "cg_drawtimer" {
                saved.map(|row| row.baseline.clone()).unwrap_or(value)
            } else {
                value
            };
            out.push((name, value));
            continue;
        }
        let setting = TEAM_ARENA_SERVER_OVERRIDES.iter().find(|(setting, _)| setting.to_lowercase() == name.to_lowercase());
        match setting {
            Some((_, saved)) => {
                let saved = registry.get(saved).ok_or_else(|| "Team Arena source archive baseline is missing".to_string())?;
                out.push((name, saved.value));
            }
            None => out.push((name, value)),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seat(seat: i64, client: i64, baseline: &str, effective: &str) -> OverrideRegistry {
        let owner = create_identity_owner("overrides");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: CommandOrigin::LocalConsole,
            producer: None,
        };
        let mut registry = CvarRegistry::new(CommandDialect::Q3, ctx);
        registry.register("ui_drawTimer", baseline, CvarFlag::Archive.as_u32());
        registry.register("cg_drawTimer", effective, CvarFlag::Archive.as_u32());
        registry.register("capturelimit", "7", CvarFlag::Archive.as_u32());
        OverrideRegistry { seat, client, registry }
    }

    fn expected(seats: &[OverrideRegistry]) -> Vec<OverrideSeat> {
        seats.iter().map(|row| OverrideSeat { seat: row.seat, client: row.client }).collect()
    }

    #[test]
    fn round_trips() {
        let mut seats = vec![seat(0, 0, "1", "0")];
        let state = capture_team_arena_overrides(&seats).unwrap();
        assert_eq!(state.phase, "active");
        assert_eq!(state.seats[0].baseline, "1");
        // Encode, then decode through the SaveReader path.
        let bytes = encode_team_arena_overrides(&state, &seats).unwrap();
        let value = quake_persistence::save_value::decode_checkpoint_value(&bytes).unwrap();
        assert_eq!(decode_team_arena_overrides(&value, &expected(&seats)).unwrap(), state);
        // Apply writes both timers; release restores cg from the baseline.
        seats[0].registry.set("ui_drawTimer", "9");
        seats[0].registry.set("cg_drawTimer", "9");
        apply_team_arena_overrides(Some(&state), &mut seats).unwrap();
        assert_eq!(seats[0].registry.get("ui_drawTimer").unwrap().value, "1");
        assert_eq!(seats[0].registry.get("cg_drawTimer").unwrap().value, "0");
        let released = release_team_arena_overrides(Some(&state), &mut seats).unwrap().unwrap();
        assert_eq!(released.phase, "released");
        assert_eq!(seats[0].registry.get("cg_drawTimer").unwrap().value, "1");
    }

    #[test]
    fn mismatches_are_refused() {
        let seats = vec![seat(0, 0, "1", "0")];
        let wrong = vec![OverrideSeat { seat: 0, client: 1 }];
        let bytes = br#"{"phase":"active","seats":[{"seat":0,"client":0,"baseline":"1","effective":"0"}]}"#;
        let value: JsonValue = serde_json::from_slice(bytes).unwrap();
        assert!(decode_team_arena_overrides(&value, &wrong).is_err());
        let bad_phase: JsonValue = serde_json::from_slice(br#"{"phase":"paused","seats":[]}"#).unwrap();
        assert!(decode_team_arena_overrides(&bad_phase, &[]).is_err());
        let state = capture_team_arena_overrides(&seats).unwrap();
        assert!(apply_team_arena_overrides(Some(&state), &mut vec![seat(0, 1, "1", "0")]).is_err());
        assert!(apply_team_arena_overrides(None, &mut vec![seat(0, 1, "1", "0")]).is_ok());
        // Archive entries expose the saved baseline for the server setting.
        let mut with_sector = seat(0, 0, "1", "0");
        with_sector.registry.register("ui_saveCaptureLimit", "3", CvarFlag::Archive.as_u32());
        let archived = team_arena_archive_entries(&with_sector.registry, Some(&state), Some(0)).unwrap();
        assert!(archived.iter().any(|(name, _)| name == "capturelimit"));
    }
}

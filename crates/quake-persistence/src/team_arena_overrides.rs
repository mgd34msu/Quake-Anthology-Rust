// SPDX-License-Identifier: GPL-2.0-or-later
//! Team Arena override checkpoints.
//! Port of `src/app/bootstrap/team-arena-overrides.ts`
//! (`readTeamArenaOverrides`, `decodeTeamArenaOverrides`,
//! `saveTeamArenaOverrides`, `captureTeamArenaOverrides`,
//! `applyTeamArenaOverrides`, `releaseTeamArenaOverrides`,
//! `teamArenaArchiveEntries`).

use serde_json::Value;

use crate::save_image::SaveImage;
use crate::save_value::{decode_checkpoint_value, encode_checkpoint_value, SaveReader};

/// Team Arena overrides schema.
pub const TEAM_ARENA_OVERRIDES_SCHEMA: &str = "world:team-arena-overrides";

/// A seat/client pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverrideSeat {
    pub seat: i64,
    pub client: i64,
}

/// One saved override row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverrideRow {
    pub seat: i64,
    pub client: i64,
    pub baseline: String,
    pub effective: String,
}

/// Saved Team Arena override state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamArenaOverrides {
    pub phase: String,
    pub seats: Vec<OverrideRow>,
}

/// A timer assignment to apply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimerAssignment {
    pub seat: i64,
    pub client: i64,
    pub cvar: &'static str,
    pub value: String,
}

/// `requireSeats`: rows must match the expected seats exactly, once each.
pub fn require_seats(state: &TeamArenaOverrides, expected: &[OverrideSeat]) -> Result<(), String> {
    use std::collections::HashSet;
    let seats: HashSet<i64> = state.seats.iter().map(|row| row.seat).collect();
    let clients: HashSet<i64> = state.seats.iter().map(|row| row.client).collect();
    let mismatched = state.seats.len() != expected.len()
        || seats.len() != state.seats.len()
        || clients.len() != state.seats.len()
        || state
            .seats
            .iter()
            .any(|row| !expected.iter().any(|seat| seat.seat == row.seat && seat.client == row.client));
    if mismatched {
        return Err("Saved Team Arena override seats do not match local clients".to_string());
    }
    Ok(())
}

/// `decodeTeamArenaOverrides`.
pub fn decode_team_arena_overrides(value: &Value, seats: &[OverrideSeat]) -> Result<TeamArenaOverrides, String> {
    let reader = SaveReader::with_path(value, "Team Arena overrides");
    let phase = reader.field("phase").and_then(|r| r.string()).map_err(|e| e.to_string())?;
    if phase != "active" && phase != "released" {
        return Err(reader.fail::<()>("invalid override phase").err().unwrap().to_string());
    }
    let seats_obj = value.get("seats").and_then(|v| v.as_array()).ok_or("missing seats".to_string())?;
    let mut seats_out = Vec::new();
    for row in seats_obj {
        let get_i64 = |key: &str| -> Result<i64, String> {
            row.get(key)
                .and_then(|v| v.as_i64())
                .ok_or_else(|| format!("missing integer {key}"))
        };
        let get_string = |key: &str| -> Result<String, String> {
            row.get(key)
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .ok_or_else(|| format!("missing string {key}"))
        };
        seats_out.push(OverrideRow {
            seat: get_i64("seat")?,
            client: get_i64("client")?,
            baseline: get_string("baseline")?,
            effective: get_string("effective")?,
        });
    }
    let state = TeamArenaOverrides { phase, seats: seats_out };
    require_seats(&state, seats)?;
    Ok(state)
}

/// `captureTeamArenaOverrides`.
pub fn capture_team_arena_overrides(
    seats: &[OverrideSeat],
    baselines: &[String],
    effectives: &[String],
) -> Result<TeamArenaOverrides, String> {
    if baselines.len() != seats.len() || effectives.len() != seats.len() {
        return Err("Team Arena override inputs differ".to_string());
    }
    let state = TeamArenaOverrides {
        phase: "active".to_string(),
        seats: seats
            .iter()
            .zip(baselines)
            .zip(effectives)
            .map(|((seat, baseline), effective)| OverrideRow {
                seat: seat.seat,
                client: seat.client,
                baseline: baseline.clone(),
                effective: effective.clone(),
            })
            .collect(),
    };
    require_seats(&state, seats)?;
    Ok(state)
}

/// `readTeamArenaOverrides`: schema row plus native Q3 owner gate.
pub fn read_team_arena_overrides(
    image: &SaveImage,
    seats: &[OverrideSeat],
    has_native_q3_owner: bool,
) -> Result<Option<TeamArenaOverrides>, String> {
    if !image.providers.iter().any(|row| row.schema == TEAM_ARENA_OVERRIDES_SCHEMA) {
        return Ok(None);
    }
    if !has_native_q3_owner {
        return Err("Team Arena override checkpoint has no native Q3 owner".to_string());
    }
    let row = image
        .providers
        .iter()
        .find(|row| row.schema == TEAM_ARENA_OVERRIDES_SCHEMA)
        .unwrap();
    let value = decode_checkpoint_value(&row.bytes).map_err(|e| e.to_string())?;
    decode_team_arena_overrides(&value, seats).map(Some)
}

/// `saveTeamArenaOverrides`: attach the checkpoint row to the image.
pub fn save_team_arena_overrides(
    image: &mut SaveImage,
    state: &TeamArenaOverrides,
    seats: &[OverrideSeat],
    effective_now: &[String],
) -> Result<(), String> {
    require_seats(state, seats)?;
    let mut saved_rows = Vec::new();
    for row in &state.seats {
        let index = seats
            .iter()
            .position(|seat| seat.seat == row.seat && seat.client == row.client)
            .ok_or("Missing saved override seat".to_string())?;
        saved_rows.push(serde_json::json!({
            "seat": row.seat,
            "client": row.client,
            "baseline": row.baseline,
            "effective": effective_now[index],
        }));
    }
    let saved = serde_json::json!({ "phase": state.phase, "seats": saved_rows });
    image.providers.push(crate::save_image::ProviderCheckpoint {
        provider: "world:team-arena-overrides".to_string(),
        schema: TEAM_ARENA_OVERRIDES_SCHEMA.to_string(),
        version: 1,
        bytes: encode_checkpoint_value(&saved).map_err(|e| e.to_string())?,
    });
    Ok(())
}

/// `applyTeamArenaOverrides`: timer assignments for an active state.
pub fn apply_team_arena_overrides(state: &TeamArenaOverrides, seats: &[OverrideSeat]) -> Result<Vec<TimerAssignment>, String> {
    require_seats(state, seats)?;
    if state.phase == "released" {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for row in &state.seats {
        if !seats.iter().any(|seat| seat.seat == row.seat && seat.client == row.client) {
            return Err("Missing override seat".to_string());
        }
        out.push(TimerAssignment {
            seat: row.seat,
            client: row.client,
            cvar: "ui_drawTimer",
            value: row.baseline.clone(),
        });
        out.push(TimerAssignment {
            seat: row.seat,
            client: row.client,
            cvar: "cg_drawTimer",
            value: row.effective.clone(),
        });
    }
    Ok(out)
}

/// `releaseTeamArenaOverrides`: restore baselines, mark released.
pub fn release_team_arena_overrides(
    state: &TeamArenaOverrides,
    seats: &[OverrideSeat],
) -> Result<(Vec<TimerAssignment>, TeamArenaOverrides), String> {
    if state.phase == "released" {
        return Ok((Vec::new(), state.clone()));
    }
    require_seats(state, seats)?;
    let mut out = Vec::new();
    for row in &state.seats {
        if !seats.iter().any(|seat| seat.seat == row.seat && seat.client == row.client) {
            return Err("Missing override seat".to_string());
        }
        out.push(TimerAssignment {
            seat: row.seat,
            client: row.client,
            cvar: "cg_drawTimer",
            value: row.baseline.clone(),
        });
    }
    let mut released = state.clone();
    released.phase = "released".to_string();
    Ok((out, released))
}

/// `teamArenaArchiveEntries` (per-seat baseline rule): only `cg_drawTimer`
/// entries are rebased to the saved baseline for the given seat.
pub fn arena_archive_value(entry_name: &str, seat: Option<i64>, state: Option<&TeamArenaOverrides>) -> Option<String> {
    if state.map(|s| s.phase.as_str()) != Some("active") {
        return None;
    }
    if entry_name.to_lowercase() != "cg_drawtimer" {
        return None;
    }
    let seat = seat?;
    let state = state.unwrap();
    state
        .seats
        .iter()
        .find(|row| row.seat == seat)
        .map(|row| row.baseline.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seats() -> Vec<OverrideSeat> {
        vec![
            OverrideSeat { seat: 0, client: 0 },
            OverrideSeat { seat: 1, client: 2 },
        ]
    }

    fn state() -> TeamArenaOverrides {
        TeamArenaOverrides {
            phase: "active".to_string(),
            seats: vec![
                OverrideRow {
                    seat: 0,
                    client: 0,
                    baseline: "0".to_string(),
                    effective: "1".to_string(),
                },
                OverrideRow {
                    seat: 1,
                    client: 2,
                    baseline: "2".to_string(),
                    effective: "3".to_string(),
                },
            ],
        }
    }

    fn image() -> SaveImage {
        SaveImage {
            schema_version: 1,
            legacy_armor_layout: false,
            next_event_sequence: 0,
            actors: Vec::new(),
            providers: Vec::new(),
            bodies: Vec::new(),
            combat: Vec::new(),
            inventories: Vec::new(),
            thinks: Vec::new(),
            raw: Value::Null,
        }
    }

    #[test]
    fn decode_round_trips_through_checkpoint_codec() {
        let mut image = image();
        let st = state();
        save_team_arena_overrides(
            &mut image,
            &st,
            &seats(),
            &["1".to_string(), "3".to_string()],
        )
        .unwrap();
        let decoded = read_team_arena_overrides(&image, &seats(), true).unwrap().unwrap();
        assert_eq!(decoded, st);
    }

    #[test]
    fn missing_schema_returns_none_without_native_gate() {
        let image = image();
        assert!(read_team_arena_overrides(&image, &seats(), false).unwrap().is_none());
    }

    #[test]
    fn seat_mismatch_is_rejected() {
        let st = state();
        let wrong = vec![OverrideSeat { seat: 9, client: 9 }];
        assert!(require_seats(&st, &wrong).is_err());
        let mut dup = state();
        dup.seats.push(dup.seats[0].clone());
        assert!(require_seats(&dup, &seats()).is_err());
    }

    #[test]
    fn apply_emits_timer_pairs_and_release_restores() {
        let st = state();
        let assignments = apply_team_arena_overrides(&st, &seats()).unwrap();
        assert_eq!(assignments.len(), 4);
        assert_eq!(assignments[0].cvar, "ui_drawTimer");
        assert_eq!(assignments[1].cvar, "cg_drawTimer");
        let (released_assignments, released) = release_team_arena_overrides(&st, &seats()).unwrap();
        assert_eq!(released_assignments.len(), 2);
        assert_eq!(released.phase, "released");
        assert!(apply_team_arena_overrides(&released, &seats()).unwrap().is_empty());
    }

    #[test]
    fn archive_entries_rebase_only_cg_draw_timer() {
        let st = state();
        assert_eq!(
            arena_archive_value("cg_drawTimer", Some(1), Some(&st)),
            Some("2".to_string())
        );
        assert_eq!(arena_archive_value("ui_drawTimer", Some(1), Some(&st)), None);
        assert_eq!(arena_archive_value("cg_drawTimer", Some(9), Some(&st)), None);
    }
}

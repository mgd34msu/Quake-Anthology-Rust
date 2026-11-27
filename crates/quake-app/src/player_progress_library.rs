// SPDX-License-Identifier: GPL-2.0-or-later
//! Player progress library entries.
//! Port of `src/app/bootstrap/player-progress-library.ts` entry mapping
//! (`PlayerProgressLibrary.entry` and status strings).

/// A player progress event.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerProgressEvent {
    pub kind: String,
    pub source: String,
    pub participant: String,
    pub event: String,
    pub award: Option<String>,
    pub map: Option<String>,
    pub score: Option<i64>,
}

/// A library menu entry.
#[derive(Clone, Debug, PartialEq)]
pub struct LibraryEntry {
    pub id: String,
    pub label: String,
    pub detail: String,
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

/// `entry`: map an event to a library row.
pub fn progress_entry(event: &PlayerProgressEvent) -> LibraryEntry {
    let id = format!(
        "[{}, {}, {}]",
        json_string(&event.source),
        json_string(&event.participant),
        json_string(&event.event)
    );
    let family = event.source.to_uppercase();
    match event.kind.as_str() {
        "achievement" => LibraryEntry {
            id,
            label: event.award.clone().unwrap_or_default(),
            detail: format!("{family} · Achievement earned"),
        },
        "level-completed" => LibraryEntry {
            id,
            label: event.map.clone().unwrap_or_default(),
            detail: format!("{family} · Level completed"),
        },
        _ => LibraryEntry {
            id,
            label: event.map.clone().unwrap_or_default(),
            detail: format!(
                "{family} · Match completed · Score {}",
                event.score.unwrap_or(0)
            ),
        },
    }
}

/// Status for a loaded set of rows.
pub fn progress_status(rows: &[LibraryEntry]) -> String {
    if rows.is_empty() {
        "No recorded achievements or completed levels for this player.".to_string()
    } else {
        format!("{} progress records", rows.len())
    }
}

/// Activation message for a row id.
pub fn progress_activation(rows: &[LibraryEntry], id: &str) -> Option<String> {
    rows.iter()
        .find(|row| row.id == id)
        .map(|row| format!("{}: {}", row.label, row.detail))
}

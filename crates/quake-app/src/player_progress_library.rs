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
            detail: format!("{family} · Match completed · Score {}", event.score.unwrap_or(0)),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn event(kind: &str) -> PlayerProgressEvent {
        PlayerProgressEvent {
            kind: kind.to_string(),
            source: "q2".to_string(),
            participant: "alice".to_string(),
            event: "evt".to_string(),
            award: Some("Gold Star".to_string()),
            map: Some("q2dm1".to_string()),
            score: Some(42),
        }
    }

    #[test]
    fn maps_kinds() {
        let achievement = progress_entry(&event("achievement"));
        assert_eq!(achievement.label, "Gold Star");
        assert_eq!(achievement.detail, "Q2 · Achievement earned");
        let level = progress_entry(&event("level-completed"));
        assert_eq!(level.label, "q2dm1");
        assert_eq!(level.detail, "Q2 · Level completed");
        let match_completed = progress_entry(&event("match-completed"));
        assert_eq!(match_completed.detail, "Q2 · Match completed · Score 42");
    }

    #[test]
    fn id_is_triple_key() {
        let entry = progress_entry(&event("achievement"));
        assert_eq!(entry.id, "[\"q2\", \"alice\", \"evt\"]");
    }

    #[test]
    fn status_and_activation() {
        let rows = vec![progress_entry(&event("achievement"))];
        assert_eq!(progress_status(&rows), "1 progress records");
        assert_eq!(progress_status(&[]), "No recorded achievements or completed levels for this player.");
        let id = rows[0].id.clone();
        assert_eq!(
            progress_activation(&rows, &id),
            Some("Gold Star: Q2 · Achievement earned".to_string())
        );
        assert_eq!(progress_activation(&rows, "missing"), None);
    }
}

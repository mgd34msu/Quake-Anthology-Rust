// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 session actions.
//! Port of `src/app/bootstrap/q1-session-actions.ts`
//! (`sourceLevelCompletion`, `q1SessionDepartures`).

/// A simulation presentation event, narrowed to the fields the session
/// actions read.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionEvent {
    pub kind: String,
    pub event_kind: String,
    /// Recipient actor, when the event is addressed to one seat.
    pub recipient: Option<String>,
}

/// The game whose level completed, if any.
pub fn source_level_completion(event: &SessionEvent) -> Option<&str> {
    if (event.kind == "q1" && event.event_kind == "intermission")
        || (event.kind == "q1-session" && event.event_kind == "level-completed")
    {
        return Some("q1");
    }
    if event.kind == "q2-rerelease" && event.event_kind == "end-of-unit" {
        return Some("q2");
    }
    None
}

/// Seats whose actors received a back-to-lobby event (or a broadcast one).
pub fn q1_session_departures(events: &[SessionEvent], seats: &[(String, String)]) -> Vec<String> {
    seats
        .iter()
        .filter(|(actor, _)| {
            events.iter().any(|source| {
                source.kind == "q1-session"
                    && source.event_kind == "back-to-lobby"
                    && source.recipient.as_deref().is_none_or(|r| r == actor)
            })
        })
        .map(|(_, seat)| seat.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(kind: &str, event_kind: &str) -> SessionEvent {
        SessionEvent {
            kind: kind.to_string(),
            event_kind: event_kind.to_string(),
            recipient: None,
        }
    }

    #[test]
    fn completion_kinds() {
        assert_eq!(source_level_completion(&ev("q1", "intermission")), Some("q1"));
        assert_eq!(source_level_completion(&ev("q1-session", "level-completed")), Some("q1"));
        assert_eq!(source_level_completion(&ev("q2-rerelease", "end-of-unit")), Some("q2"));
        assert_eq!(source_level_completion(&ev("q2-rerelease", "level-completed")), None);
        assert_eq!(source_level_completion(&ev("q1", "level-completed")), None);
    }

    #[test]
    fn broadcast_and_addressed_departures() {
        let events = vec![
            SessionEvent {
                kind: "q1-session".to_string(),
                event_kind: "back-to-lobby".to_string(),
                recipient: None,
            },
            SessionEvent {
                kind: "q1-session".to_string(),
                event_kind: "back-to-lobby".to_string(),
                recipient: Some("actor-b".to_string()),
            },
            SessionEvent {
                kind: "q1".to_string(),
                event_kind: "back-to-lobby".to_string(),
                recipient: None,
            },
        ];
        let seats = vec![
            ("actor-a".to_string(), "seat-a".to_string()),
            ("actor-b".to_string(), "seat-b".to_string()),
            ("actor-c".to_string(), "seat-c".to_string()),
        ];
        // The broadcast event (no recipient) departs every seat; the
        // addressed one adds actor-b (already departing).
        assert_eq!(q1_session_departures(&events, &seats), vec!["seat-a", "seat-b", "seat-c"]);
    }

    #[test]
    fn addressed_only_departures() {
        let events = vec![SessionEvent {
            kind: "q1-session".to_string(),
            event_kind: "back-to-lobby".to_string(),
            recipient: Some("actor-b".to_string()),
        }];
        let seats = vec![
            ("actor-a".to_string(), "seat-a".to_string()),
            ("actor-b".to_string(), "seat-b".to_string()),
        ];
        assert_eq!(q1_session_departures(&events, &seats), vec!["seat-b"]);
    }
}

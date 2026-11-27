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

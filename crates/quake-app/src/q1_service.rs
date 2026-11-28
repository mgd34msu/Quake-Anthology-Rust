// ---------------------------------------------------------------------------
// Q1 service presentation rows
// ---------------------------------------------------------------------------
//
// Port of `updateQ1ClientMetadata` (`app/bootstrap/q1-service-presentation.ts`):
// scoreboard client rows keyed by source slot (not engine actor).

use std::collections::HashMap;

/// Scoreboard client row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q1ClientRow {
    pub slot: i64,
    pub name: String,
    pub colors: i64,
    pub frags: i64,
    pub ping: Option<i64>,
    pub social: Option<String>,
    pub player_info: Option<String>,
}

/// Metadata event for one slot.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1ClientEvent {
    Name(String),
    Colors(i64),
    Frags(i64),
    Ping(i64),
    Social(String),
    PlayerInfo(String),
}

/// `updateQ1ClientMetadata`: create-on-first-event, merge per kind.
pub fn update_q1_client_metadata(
    table: &mut HashMap<i64, Q1ClientRow>,
    slot: i64,
    event: &Q1ClientEvent,
) {
    let row = table.entry(slot).or_insert(Q1ClientRow {
        slot,
        ..Default::default()
    });
    match event {
        Q1ClientEvent::Name(value) => row.name = value.clone(),
        Q1ClientEvent::Colors(value) => row.colors = *value,
        Q1ClientEvent::Frags(value) => row.frags = *value,
        Q1ClientEvent::Ping(value) => row.ping = Some(*value),
        Q1ClientEvent::Social(value) => row.social = Some(value.clone()),
        Q1ClientEvent::PlayerInfo(value) => row.player_info = Some(value.clone()),
    }
}

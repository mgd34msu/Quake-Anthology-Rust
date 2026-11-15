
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
pub fn update_q1_client_metadata(table: &mut HashMap<i64, Q1ClientRow>, slot: i64, event: &Q1ClientEvent) {
    let row = table.entry(slot).or_insert(Q1ClientRow { slot, ..Default::default() });
    match event {
        Q1ClientEvent::Name(value) => row.name = value.clone(),
        Q1ClientEvent::Colors(value) => row.colors = *value,
        Q1ClientEvent::Frags(value) => row.frags = *value,
        Q1ClientEvent::Ping(value) => row.ping = Some(*value),
        Q1ClientEvent::Social(value) => row.social = Some(value.clone()),
        Q1ClientEvent::PlayerInfo(value) => row.player_info = Some(value.clone()),
    }
}

#[cfg(test)]
mod tests_q1sp {
    use super::*;

    #[test]
    fn row_merge() {
        let mut table = HashMap::new();
        update_q1_client_metadata(&mut table, 3, &Q1ClientEvent::Name("id".into()));
        update_q1_client_metadata(&mut table, 3, &Q1ClientEvent::Frags(12));
        update_q1_client_metadata(&mut table, 3, &Q1ClientEvent::Ping(40));
        let row = table.get(&3).unwrap();
        assert_eq!(row.name, "id");
        assert_eq!(row.frags, 12);
        assert_eq!(row.ping, Some(40));
        assert_eq!(row.social, None);
    }

    #[test]
    fn separate_slots() {
        let mut table = HashMap::new();
        update_q1_client_metadata(&mut table, 1, &Q1ClientEvent::Colors(0x21));
        update_q1_client_metadata(&mut table, 2, &Q1ClientEvent::Social("gold".into()));
        assert_eq!(table.len(), 2);
        assert_eq!(table.get(&1).unwrap().colors, 0x21);
        assert_eq!(table.get(&2).unwrap().social.as_deref(), Some("gold"));
    }
}

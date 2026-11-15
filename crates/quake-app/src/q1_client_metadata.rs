// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 client metadata rows.
//! Port of `src/app/bootstrap/q1-service-presentation.ts`
//! (`updateQ1ClientMetadata`).

use std::collections::HashMap;

/// One scoreboard row.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1ClientRow {
    pub slot: i64,
    pub name: String,
    pub colors: i64,
    pub frags: i64,
    pub ping: Option<i64>,
    pub social: Option<String>,
    pub player_info: Option<String>,
}

impl Default for Q1ClientRow {
    fn default() -> Self {
        Self {
            slot: 0,
            name: String::new(),
            colors: 0,
            frags: 0,
            ping: None,
            social: None,
            player_info: None,
        }
    }
}

/// A client metadata event.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1ClientMetadataEvent {
    Name { slot: i64, value: String },
    Colors { slot: i64, value: i64 },
    Frags { slot: i64, value: i64 },
    Ping { slot: i64, value: i64 },
    Social { slot: i64, value: String },
    PlayerInfo { slot: i64, value: String },
}

impl Q1ClientMetadataEvent {
    fn slot(&self) -> i64 {
        match self {
            Q1ClientMetadataEvent::Name { slot, .. } => *slot,
            Q1ClientMetadataEvent::Colors { slot, .. } => *slot,
            Q1ClientMetadataEvent::Frags { slot, .. } => *slot,
            Q1ClientMetadataEvent::Ping { slot, .. } => *slot,
            Q1ClientMetadataEvent::Social { slot, .. } => *slot,
            Q1ClientMetadataEvent::PlayerInfo { slot, .. } => *slot,
        }
    }
}

/// `updateQ1ClientMetadata`: fold an event into the slot table.
pub fn update_q1_client_metadata(table: &mut HashMap<i64, Q1ClientRow>, event: &Q1ClientMetadataEvent) {
    let slot = event.slot();
    let mut row = table.get(&slot).cloned().unwrap_or_default();
    row.slot = slot;
    match event {
        Q1ClientMetadataEvent::Name { value, .. } => row.name = value.clone(),
        Q1ClientMetadataEvent::Colors { value, .. } => row.colors = *value,
        Q1ClientMetadataEvent::Frags { value, .. } => row.frags = *value,
        Q1ClientMetadataEvent::Ping { value, .. } => row.ping = Some(*value),
        Q1ClientMetadataEvent::Social { value, .. } => row.social = Some(value.clone()),
        Q1ClientMetadataEvent::PlayerInfo { value, .. } => row.player_info = Some(value.clone()),
    }
    table.insert(slot, row);
}

/// Rows sorted by slot for display.
pub fn q1_client_rows(table: &HashMap<i64, Q1ClientRow>) -> Vec<Q1ClientRow> {
    let mut rows: Vec<Q1ClientRow> = table.values().cloned().collect();
    rows.sort_by_key(|row| row.slot);
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_each_event_kind() {
        let mut table = HashMap::new();
        update_q1_client_metadata(&mut table, &Q1ClientMetadataEvent::Name { slot: 1, value: "alice".to_string() });
        update_q1_client_metadata(&mut table, &Q1ClientMetadataEvent::Colors { slot: 1, value: 3 });
        update_q1_client_metadata(&mut table, &Q1ClientMetadataEvent::Frags { slot: 1, value: 5 });
        update_q1_client_metadata(&mut table, &Q1ClientMetadataEvent::Ping { slot: 1, value: 42 });
        update_q1_client_metadata(&mut table, &Q1ClientMetadataEvent::Social { slot: 1, value: "friends".to_string() });
        update_q1_client_metadata(&mut table, &Q1ClientMetadataEvent::PlayerInfo { slot: 1, value: "info".to_string() });
        let row = &table[&1];
        assert_eq!(row.name, "alice");
        assert_eq!(row.colors, 3);
        assert_eq!(row.frags, 5);
        assert_eq!(row.ping, Some(42));
        assert_eq!(row.social.as_deref(), Some("friends"));
        assert_eq!(row.player_info.as_deref(), Some("info"));
    }

    #[test]
    fn rows_sorted_by_slot() {
        let mut table = HashMap::new();
        update_q1_client_metadata(&mut table, &Q1ClientMetadataEvent::Name { slot: 9, value: "z".to_string() });
        update_q1_client_metadata(&mut table, &Q1ClientMetadataEvent::Name { slot: 2, value: "a".to_string() });
        let rows = q1_client_rows(&table);
        assert_eq!(rows[0].slot, 2);
        assert_eq!(rows[1].slot, 9);
    }
}

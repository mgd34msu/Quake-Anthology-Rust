// SPDX-License-Identifier: GPL-2.0-or-later
//! Remote seat identity planning.
//! Port of `src/app/bootstrap/remote-seat-identities.ts`
//! (`prepareRemoteSeatIdentities` planning rules).
//!
//! Each native server independently assigns its wire player number; this
//! covers the pure decisions: the 1-4 count rule, retained slicing, and
//! first-free client slot / seat index allocation.

/// A remote seat identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteSeatIdentity {
    pub client_slot: usize,
    pub seat_index: usize,
}

/// Validated count of local players for remote play.
pub fn remote_seat_count(count: i64) -> Result<usize, String> {
    if !(1..=4).contains(&count) {
        return Err("Remote play requires one to four local players".to_string());
    }
    Ok(count as usize)
}

/// Plan the identities: take retained first, then allocate free slots.
pub fn plan_remote_seat_identities(
    retained: &[RemoteSeatIdentity],
    occupied_client_slots: &[bool],
    count: i64,
) -> Result<Vec<RemoteSeatIdentity>, String> {
    let count = remote_seat_count(count)?;
    let mut selected: Vec<RemoteSeatIdentity> = retained.iter().take(count).cloned().collect();
    let mut added: Vec<RemoteSeatIdentity> = Vec::new();
    while selected.len() < count {
        let mut slot = 0;
        while slot < occupied_client_slots.len() && occupied_client_slots[slot] {
            slot += 1;
        }
        if slot >= occupied_client_slots.len() {
            return Err("The server has no free player slots".to_string());
        }
        let mut index = 0;
        while retained.iter().any(|entry| entry.seat_index == index)
            || added.iter().any(|entry| entry.seat_index == index)
        {
            index += 1;
        }
        let entry = RemoteSeatIdentity {
            client_slot: slot,
            seat_index: index,
        };
        added.push(entry.clone());
        selected.push(entry);
    }
    Ok(selected)
}

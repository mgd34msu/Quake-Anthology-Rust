// SPDX-License-Identifier: GPL-2.0-or-later
//! Local seat change planning.
//! Port of `src/app/bootstrap/local-seat-change.ts`
//! (`prepareLocalSeatChange` planning rules).
//!
//! The session plumbing (client/seat preparation and publication) is not
//! ported; this covers the pure decisions: the first free seat index, the
//! first free client slot, and the sorted next seat list.

/// A local seat identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalSeatIdentity {
    pub client_index: usize,
    pub seat_index: usize,
}

/// A local seat change request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocalSeatRequest {
    Join,
    Drop { seat_index: usize },
}

/// A prepared seat change plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedLocalSeatChange {
    pub added: Option<LocalSeatIdentity>,
    pub removed: Option<LocalSeatIdentity>,
    pub next: Vec<LocalSeatIdentity>,
    /// Reserved client slot, when joining.
    pub client_slot: Option<usize>,
}

/// First free seat index, or an error when all local seats are occupied.
pub fn first_free_seat_index(current: &[LocalSeatIdentity], capacity: usize) -> Result<usize, String> {
    let mut index = 0;
    while current.iter().any(|local| local.seat_index == index) {
        index += 1;
    }
    if index >= capacity {
        return Err("All local player slots are occupied".to_string());
    }
    Ok(index)
}

/// First free client slot, or an error when the server has none.
pub fn first_free_client_slot(occupied: &[bool]) -> Result<usize, String> {
    let mut slot = 0;
    while slot < occupied.len() && occupied[slot] {
        slot += 1;
    }
    if slot >= occupied.len() {
        return Err("The server has no free player slots".to_string());
    }
    Ok(slot)
}

/// Plan a seat change over the current seats.
pub fn plan_local_seat_change(
    current: &[LocalSeatIdentity],
    request: &LocalSeatRequest,
    local_seats_capacity: usize,
    client_occupied: &[bool],
) -> Result<PreparedLocalSeatChange, String> {
    match request {
        LocalSeatRequest::Join => {
            let seat_index = first_free_seat_index(current, local_seats_capacity)?;
            let client_slot = first_free_client_slot(client_occupied)?;
            let added = LocalSeatIdentity {
                client_index: client_slot,
                seat_index,
            };
            let mut next: Vec<LocalSeatIdentity> = current.to_vec();
            next.push(added.clone());
            next.sort_by_key(|local| local.seat_index);
            Ok(PreparedLocalSeatChange {
                added: Some(added),
                removed: None,
                next,
                client_slot: Some(client_slot),
            })
        }
        LocalSeatRequest::Drop { seat_index } => {
            let removed = current
                .iter()
                .find(|local| local.seat_index == *seat_index)
                .cloned()
                .ok_or("Local player is no longer active".to_string())?;
            let next: Vec<LocalSeatIdentity> = current
                .iter()
                .filter(|local| local.seat_index != *seat_index)
                .cloned()
                .collect();
            Ok(PreparedLocalSeatChange {
                added: None,
                removed: Some(removed),
                next,
                client_slot: None,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seat(index: usize) -> LocalSeatIdentity {
        LocalSeatIdentity {
            client_index: index,
            seat_index: index,
        }
    }

    #[test]
    fn join_takes_first_free_indexes() {
        let current = vec![seat(0), seat(2)];
        let plan = plan_local_seat_change(&current, &LocalSeatRequest::Join, 4, &[true, false]).unwrap();
        assert_eq!(plan.added, Some(seat(1)));
        assert_eq!(plan.client_slot, Some(1));
        assert_eq!(
            plan.next,
            vec![seat(0), seat(1), seat(2)]
        );
    }

    #[test]
    fn join_rejects_full_capacity() {
        let current = vec![seat(0), seat(1)];
        assert_eq!(
            plan_local_seat_change(&current, &LocalSeatRequest::Join, 2, &[false]).unwrap_err(),
            "All local player slots are occupied"
        );
        let current = vec![seat(0)];
        assert_eq!(
            plan_local_seat_change(&current, &LocalSeatRequest::Join, 4, &[true, true]).unwrap_err(),
            "The server has no free player slots"
        );
    }

    #[test]
    fn drop_removes_and_rejects_unknown() {
        let current = vec![seat(0), seat(1)];
        let plan = plan_local_seat_change(&current, &LocalSeatRequest::Drop { seat_index: 0 }, 4, &[]).unwrap();
        assert_eq!(plan.removed, Some(seat(0)));
        assert_eq!(plan.next, vec![seat(1)]);
        assert_eq!(
            plan_local_seat_change(&current, &LocalSeatRequest::Drop { seat_index: 9 }, 4, &[]).unwrap_err(),
            "Local player is no longer active"
        );
    }
}

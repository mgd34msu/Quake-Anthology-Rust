// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod host checkpoint validation.
//! Port of the structural decode in
//! `src/compat/qvm/mod-checkpoint.ts` (`decodeQvmModHostState`)
//! plus the format check in `hostImage`: allocation cursors,
//! projection slot/actor uniqueness, client mapping, profile
//! cursor agreement, actor templates, and configstrings.

/// Client-slot limit.
pub const CLIENT_RESERVED_MAX: usize = 64;

/// Configstring count.
pub const CONFIGSTRING_MAX: usize = 1024;

/// A saved actor projection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedProjection {
    pub actor_slot: u32,
    pub actor_generation: u32,
    pub slot: usize,
    pub owned: bool,
    pub event: Option<String>,
}

/// A saved client slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedClientSlot {
    pub actor_slot: u32,
    pub actor_generation: u32,
    pub slot: usize,
    pub admitted: bool,
}

/// `decodeQvmModHostState` projection + client checks.
pub fn check_projections_and_clients(
    projections: &[SavedProjection],
    client_slots: &[SavedClientSlot],
    next_slot: usize,
    capacity: usize,
    entity_capacity: usize,
    reserved: usize,
) -> Result<(), String> {
    if next_slot > capacity {
        return Err("Invalid QVM projection allocation cursor".to_string());
    }
    let mut slots: Vec<usize> = Vec::new();
    let mut actors: Vec<(u32, u32)> = Vec::new();
    for projection in projections {
        let invalid = if projection.owned {
            projection.slot >= entity_capacity
        } else {
            projection.slot >= next_slot
        };
        if invalid || slots.contains(&projection.slot) || actors.contains(&(
            projection.actor_slot,
            projection.actor_generation,
        )) {
            return Err("Invalid saved QVM actor projection".to_string());
        }
        slots.push(projection.slot);
        actors.push((projection.actor_slot, projection.actor_generation));
    }
    let mut occupied: Vec<usize> = Vec::new();
    for entry in client_slots {
        let matched = projections.iter().any(|projection| {
            !projection.owned
                && projection.slot == entry.slot
                && projection.actor_slot == entry.actor_slot
                && projection.actor_generation == entry.actor_generation
        });
        if entry.slot >= reserved || occupied.contains(&entry.slot) || !matched {
            return Err("Invalid QVM saved source client mapping".to_string());
        }
        occupied.push(entry.slot);
    }
    if projections.iter().any(|entry| entry.slot < reserved && !occupied.contains(&entry.slot)) {
        return Err("QVM saved actor occupies a reserved client row".to_string());
    }
    Ok(())
}

/// Player-event cursor agreement with client slots.
pub fn check_player_events(player_clients: Option<usize>, client_slots: usize) -> Result<(), String> {
    if let Some(clients) = player_clients {
        if clients != client_slots {
            return Err(
                "Saved QVM player event cursors differ from source clients".to_string(),
            );
        }
    }
    Ok(())
}

/// Actor template sizes: one per record, `stride * capacity` bytes.
pub fn check_defaults(defaults: &[usize], strides: &[usize], capacities: &[usize]) -> Result<(), String> {
    if defaults.len() != strides.len() {
        return Err("Missing QVM actor templates".to_string());
    }
    for (index, bytes) in defaults.iter().enumerate() {
        if *bytes != strides[index] * capacities[index] {
            return Err("QVM actor template differs from its source layout".to_string());
        }
    }
    Ok(())
}

/// Configstring indexes: unique and below 1024.
pub fn check_configstrings(indexes: &[i64]) -> Result<(), String> {
    let mut seen: Vec<i64> = Vec::new();
    for index in indexes {
        if *index < 0 || (*index as usize) >= CONFIGSTRING_MAX || seen.contains(index) {
            return Err("Invalid QVM configstrings".to_string());
        }
        seen.push(*index);
    }
    Ok(())
}

/// `hostImage` format check.
pub fn check_host_format(format: &str, random_len: usize, callbacks_len: usize) -> Result<(), String> {
    if format != "qvm:mod-host-v1" || random_len != 0 || callbacks_len != 0 {
        return Err("Invalid QVM mod host checkpoint".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkpoint_checks() {
        let projections = vec![SavedProjection {
            actor_slot: 1,
            actor_generation: 0,
            slot: 3,
            owned: false,
            event: None,
        }];
        let clients = vec![SavedClientSlot {
            actor_slot: 1,
            actor_generation: 0,
            slot: 3,
            admitted: true,
        }];
        assert!(check_projections_and_clients(&projections, &clients, 5, 8, 10, 4).is_ok());
        assert!(check_projections_and_clients(&projections, &clients, 5, 8, 10, 0)
            .is_err());
        let duplicate = vec![projections[0].clone(), projections[0].clone()];
        assert!(check_projections_and_clients(&duplicate, &clients, 5, 8, 10, 4).is_err());
        assert!(check_player_events(Some(1), 1).is_ok());
        assert!(check_player_events(Some(1), 0).is_err());
        assert!(check_defaults(&[256], &[64], &[4]).is_ok());
        assert!(check_defaults(&[255], &[64], &[4]).is_err());
        assert!(check_configstrings(&[0, 5]).is_ok());
        assert!(check_configstrings(&[0, 0]).is_err());
        assert!(check_configstrings(&[1024]).is_err());
        assert!(check_host_format("qvm:mod-host-v1", 0, 0).is_ok());
        assert!(check_host_format("qvm:mod-host-v1", 1, 0).is_err());
    }
}

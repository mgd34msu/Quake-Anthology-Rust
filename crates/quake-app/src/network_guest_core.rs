// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 guest network host core.
//! Port of `src/app/bootstrap/simulation/network-q2-guest-core.ts`
//! (`createQ2GuestHostCore` subset): audience, slot, command gates.

use quake_contracts::math::Vec3;

/// `Q2GuestAudience`.
#[derive(Clone, Debug, PartialEq)]
pub enum GuestAudience {
    Unicast { slot: usize },
    Multicast { origin: Vec3, scope: String },
}

/// Free slot below `max_clients`.
pub fn free_slot(occupied: &[usize], max_clients: usize) -> Option<usize> {
    let set: std::collections::HashSet<usize> = occupied.iter().copied().collect();
    (0..max_clients).find(|slot| !set.contains(slot))
}

/// Whether a guest message reaches this player.
pub fn audience_includes(
    player_slot: usize,
    audience: &GuestAudience,
    scoping: &dyn Fn(&Vec3, &str) -> bool,
) -> bool {
    match audience {
        GuestAudience::Unicast { slot } => *slot == player_slot,
        GuestAudience::Multicast { origin, scope } => {
            if scope == "all" {
                return true;
            }
            if scope != "phs" && scope != "pvs" {
                return false;
            }
            scoping(origin, scope)
        }
    }
}

/// Guest command gate: non-empty argv is required.
pub fn command_valid(argv_len: usize) -> bool {
    argv_len != 0
}

/// Guest disconnect gate: retired players reject.
pub fn disconnect_valid(retired: bool) -> Result<(), String> {
    if retired {
        Err("Q2 guest network player is retired".to_string())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audience_slots_and_command() {
        assert_eq!(free_slot(&[0, 1], 3), Some(2));
        assert_eq!(free_slot(&[0, 1], 2), None);
        let always = |_: &Vec3, _: &str| true;
        assert!(audience_includes(1, &GuestAudience::Unicast { slot: 1 }, &always));
        assert!(!audience_includes(1, &GuestAudience::Unicast { slot: 2 }, &always));
        let origin = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        assert!(audience_includes(1, &GuestAudience::Multicast {
            origin,
            scope: "all".to_string()
        }, &always));
        assert!(command_valid(1));
        assert!(!command_valid(0));
        assert!(disconnect_valid(true).is_err());
        assert!(disconnect_valid(false).is_ok());
    }
}

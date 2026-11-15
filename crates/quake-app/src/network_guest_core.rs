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

// ---------------------------------------------------------------------------
// Guest callback boundary. Port of `q2GameCallback` / `Q2GameCallbackError`
// in `src/app/bootstrap/network/types.ts`: every guest host entry point
// funnels through this so a game-side fault surfaces as one wrapped
// error instead of raw text.

/// `Q2GameCallbackError` in `src/app/bootstrap/network/types.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2GameCallbackError {
    pub cause: String,
}

impl std::fmt::Display for Q2GameCallbackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Q2 game callback failed: {}", self.cause)
    }
}

impl std::error::Error for Q2GameCallbackError {}

/// `q2GameCallback` in `src/app/bootstrap/network/types.ts`.
pub fn q2_game_callback<T>(callback: impl FnOnce() -> Result<T, String>) -> Result<T, Q2GameCallbackError> {
    callback().map_err(|cause| Q2GameCallbackError { cause })
}

/// The full guest host core (`createQ2GuestHostCore`) lives in
/// `crate::q2_guest_host::Q2GuestHostCore`; this module keeps the
/// simulation-independent kernels plus the callback boundary both
/// native editions share.
pub use crate::q2_guest_host::{Q2ApplicationPlayer, Q2GuestHostCore, Q2GuestScene, Q2GuestWorld};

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

    #[test]
    fn callback_wraps_faults_once() {
        let ok = q2_game_callback(|| Ok(7));
        assert_eq!(ok, Ok(7));
        let err = q2_game_callback::<i32>(|| Err("boom".to_string())).unwrap_err();
        assert_eq!(err.to_string(), "Q2 game callback failed: boom");
    }
}

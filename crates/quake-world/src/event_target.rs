// SPDX-License-Identifier: GPL-2.0-or-later
//! Simulation event audience routing.
//! Pure core of `eventTargetsSeat` from `src/world/session/session.ts`:
//! world events reach every seat, seat events reach their seat, and
//! client events reach their client.

/// Event audience.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audience {
    World,
    Seat { seat: u64 },
    Client { client: u64 },
}

/// `eventTargetsSeat`.
pub fn event_targets_seat(audience: &Audience, seat: u64, client: u64) -> bool {
    match *audience {
        Audience::World => true,
        Audience::Seat { seat: target } => target == seat,
        Audience::Client { client: target } => target == client,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_reaches_every_seat() {
        assert!(event_targets_seat(&Audience::World, 0, 0));
        assert!(event_targets_seat(&Audience::World, 9, 9));
    }

    #[test]
    fn seat_and_client_match_exactly() {
        assert!(event_targets_seat(&Audience::Seat { seat: 3 }, 3, 0));
        assert!(!event_targets_seat(&Audience::Seat { seat: 3 }, 4, 0));
        assert!(event_targets_seat(&Audience::Client { client: 7 }, 0, 7));
        assert!(!event_targets_seat(&Audience::Client { client: 7 }, 7, 0));
    }
}

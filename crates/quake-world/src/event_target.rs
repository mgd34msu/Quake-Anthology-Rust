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

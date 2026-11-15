// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 client visibility.
//! Port of `src/world/gameplay/q1-client-visibility.ts`
//! (`Q1ClientVisibility`): round-robin client checking with a
//! 0.1-second cadence. Scene queries stay host-bound.

/// `Q1ClientVisibilityState` in
/// `src/world/gameplay/q1-client-visibility.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Q1ClientVisibilityState {
    pub last_check_slot: i32,
    pub last_check_time: f64,
    pub checked_cluster: Option<i32>,
}

/// Round-robin client visibility.
#[derive(Clone, Debug)]
pub struct Q1ClientVisibility {
    pub max_clients: i32,
    pub state: Q1ClientVisibilityState,
}

impl Q1ClientVisibility {
    pub fn new(max_clients: i32) -> Result<Self, String> {
        if max_clients < 1 {
            return Err("Q1 visibility requires reserved client slots".to_string());
        }
        Ok(Self { max_clients, state: Q1ClientVisibilityState::default() })
    }

    /// Slot advance: after a 0.1-second cadence, move to the
    /// next reserved slot (wrapping to 1).
    pub fn advance_slot(&mut self, time_seconds: f64) -> Option<i32> {
        if time_seconds - self.state.last_check_time < 0.1 {
            return None;
        }
        let previous = self.state.last_check_slot.clamp(1, self.max_clients);
        let slot = if previous == self.max_clients { 1 } else { previous + 1 };
        self.state.last_check_slot = slot;
        self.state.last_check_time = time_seconds;
        Some(slot)
    }

    pub fn capture(&self) -> Q1ClientVisibilityState {
        self.state
    }

    pub fn restore(&mut self, state: Q1ClientVisibilityState) {
        self.state = state;
    }

    /// Whether the next check must advance the slot.
    pub fn next_check_due(&self, time_seconds: f64) -> bool {
        time_seconds - self.state.last_check_time >= 0.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visibility() {
        assert!(Q1ClientVisibility::new(0).is_err());
        let mut visibility = Q1ClientVisibility::new(4).unwrap();
        assert!(!visibility.next_check_due(0.0));
        assert!(visibility.next_check_due(0.1));
        assert_eq!(visibility.advance_slot(0.1), Some(2));
        assert_eq!(visibility.advance_slot(0.05), None);
        assert_eq!(visibility.advance_slot(0.2), Some(3));
        visibility.state.last_check_slot = 4;
        visibility.state.last_check_time = 0.0;
        assert_eq!(visibility.advance_slot(1.0), Some(1));
        let captured = visibility.capture();
        let mut other = Q1ClientVisibility::new(4).unwrap();
        other.restore(captured);
        assert_eq!(other.state.last_check_slot, 1);
    }
}

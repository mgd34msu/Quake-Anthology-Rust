// SPDX-License-Identifier: GPL-2.0-or-later
//! Native guest travel stage driving.
//! Port of `src/app/bootstrap/simulation/native-guest-travel.ts`
//! (`driveTravel`): the synchronous entry point runs stages in order and
//! throws into the cleanup on failure. The async loading variant differs
//! only in awaiting each stage and behaves identically here.

use std::collections::VecDeque;

/// Native Q2 travel client phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TravelClientPhase {
    Connected,
    Active,
}

impl TravelClientPhase {
    pub fn name(self) -> &'static str {
        match self {
            TravelClientPhase::Connected => "connected",
            TravelClientPhase::Active => "active",
        }
    }
}

/// Native Q2 travel edition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeTravelEdition {
    Classic,
    Rerelease,
}

/// Travel clients validation: non-empty spawn point required.
pub fn travel_spawn_valid(spawn_point: &str) -> bool {
    !spawn_point.is_empty()
}

/// Travel client slot uniqueness.
pub fn travel_slots_unique(slots: &[usize]) -> bool {
    slots.iter().collect::<std::collections::HashSet<_>>().len() == slots.len()
}

/// One travel stage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TravelStage {
    Load,
    Commit,
    Cleanup,
}

/// Run travel stages synchronously.
///
/// Executes each stage in order. On failure the cleanup stage runs (the
/// generator's cleanup) and the error is returned.
pub fn drive_travel(
    stages: Vec<TravelStage>,
    execute: &mut dyn FnMut(&TravelStage) -> Result<(), String>,
) -> Result<(), String> {
    let mut pending: VecDeque<TravelStage> = stages.into();
    while let Some(stage) = pending.pop_front() {
        if let Err(error) = execute(&stage) {
            // Cleanup runs before the error propagates.
            let _ = execute(&TravelStage::Cleanup);
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn runs_stages_in_order() {
        let log = RefCell::new(Vec::new());
        let result = drive_travel(
            vec![TravelStage::Load, TravelStage::Commit],
            &mut |stage| {
                log.borrow_mut().push(stage.clone());
                Ok(())
            },
        );
        assert_eq!(result, Ok(()));
        assert_eq!(*log.borrow(), vec![TravelStage::Load, TravelStage::Commit]);
    }

    #[test]
    fn failure_runs_cleanup_and_returns_error() {
        let log = RefCell::new(Vec::new());
        let result = drive_travel(
            vec![TravelStage::Load, TravelStage::Commit],
            &mut |stage| {
                log.borrow_mut().push(stage.clone());
                if *stage == TravelStage::Commit {
                    Err("boom".to_string())
                } else {
                    Ok(())
                }
            },
        );
        assert_eq!(result, Err("boom".to_string()));
        // Cleanup ran after the failing stage; remaining stages did not.
        assert_eq!(
            *log.borrow(),
            vec![TravelStage::Load, TravelStage::Commit, TravelStage::Cleanup]
        );
    }

    #[test]
    fn travel_clients_validate() {
        assert_eq!(TravelClientPhase::Connected.name(), "connected");
        assert_eq!(TravelClientPhase::Active.name(), "active");
        assert!(travel_spawn_valid("base1"));
        assert!(!travel_spawn_valid(""));
        assert!(travel_slots_unique(&[0, 1]));
        assert!(!travel_slots_unique(&[0, 0]));
    }
}

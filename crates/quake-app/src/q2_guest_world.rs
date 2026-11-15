// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 guest world shells.
//! Port of `classic-guest-world.ts`/`rerelease-guest-world.ts`
//! (`ClassicGuestWorld` phase subset).

/// Guest world phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestWorldPhase {
    Created,
    Initialized,
    Running,
    Transferred,
    Closed,
}

impl GuestWorldPhase {
    pub fn name(self) -> &'static str {
        match self {
            GuestWorldPhase::Created => "created",
            GuestWorldPhase::Initialized => "initialized",
            GuestWorldPhase::Running => "running",
            GuestWorldPhase::Transferred => "transferred",
            GuestWorldPhase::Closed => "closed",
        }
    }
}

/// Classic guest world phase shell.
#[derive(Clone, Debug)]
pub struct ClassicGuestWorld {
    phase: GuestWorldPhase,
    clients: usize,
}

impl ClassicGuestWorld {
    pub fn new() -> Self {
        Self {
            phase: GuestWorldPhase::Created,
            clients: 0,
        }
    }

    pub fn phase(&self) -> GuestWorldPhase {
        self.phase
    }

    pub fn is_retired(&self) -> bool {
        matches!(self.phase, GuestWorldPhase::Transferred | GuestWorldPhase::Closed)
    }

    pub fn initialize(&mut self, map: &str) -> Result<(), String> {
        if self.phase != GuestWorldPhase::Created {
            return Err("Q2 guest world is not created".to_string());
        }
        if map.is_empty() {
            return Err("Q2 guest world requires a map".to_string());
        }
        self.phase = GuestWorldPhase::Initialized;
        Ok(())
    }

    pub fn run(&mut self) -> Result<(), String> {
        if self.phase != GuestWorldPhase::Initialized {
            return Err("Q2 guest world is not initialized".to_string());
        }
        self.phase = GuestWorldPhase::Running;
        Ok(())
    }

    pub fn admit_client(&mut self) -> Result<usize, String> {
        if self.phase != GuestWorldPhase::Running {
            return Err("Q2 guest world is not running".to_string());
        }
        let slot = self.clients;
        self.clients += 1;
        Ok(slot)
    }

    pub fn transfer(&mut self) -> Result<(), String> {
        if self.phase == GuestWorldPhase::Transferred {
            return Err("Native world ownership was transferred".to_string());
        }
        self.phase = GuestWorldPhase::Transferred;
        Ok(())
    }

    pub fn close(&mut self) -> Result<(), String> {
        if self.phase == GuestWorldPhase::Closed {
            return Err("Native world ownership was transferred".to_string());
        }
        self.phase = GuestWorldPhase::Closed;
        Ok(())
    }
}

impl Default for ClassicGuestWorld {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_lifecycle() {
        let mut world = ClassicGuestWorld::new();
        assert!(!world.is_retired());
        assert!(world.run().is_err());
        assert!(world.initialize("base1").is_ok());
        assert!(world.run().is_ok());
        assert_eq!(world.admit_client().unwrap(), 0);
        assert!(world.transfer().is_ok());
        assert!(world.is_retired());
        assert!(world.transfer().is_err());
        let mut other = ClassicGuestWorld::new();
        assert!(other.close().is_ok());
        assert!(other.is_retired());
    }
}

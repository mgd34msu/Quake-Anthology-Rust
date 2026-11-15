// SPDX-License-Identifier: GPL-2.0-or-later
//! QC presentation host.
//! Port of `QcFinaleAcknowledgement` from
//! `src/compat/qc/presentation-host.ts`.

use std::collections::HashMap;

/// `QcFinaleAcknowledgement`: finale polling ignores held attack
/// on entry and latches a subsequent press.
#[derive(Clone, Debug, Default)]
pub struct QcFinaleAcknowledgement {
    held: HashMap<u32, bool>,
    last_poll: Option<f64>,
    acknowledged: bool,
}

impl QcFinaleAcknowledgement {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.last_poll = None;
        self.acknowledged = false;
        self.held.clear();
    }

    pub fn poll(&mut self, seconds: f64, buttons: &HashMap<u32, bool>) -> bool {
        if self.last_poll.is_none_or(|last| seconds < last || seconds - last > 1.0) {
            self.acknowledged = false;
            self.held.clear();
            for (actor, down) in buttons {
                self.held.insert(*actor, *down);
            }
        }
        self.last_poll = Some(seconds);
        self.held.retain(|actor, _| buttons.contains_key(actor));
        for (actor, down) in buttons {
            let previous = self.held.get(actor);
            if *down && previous != Some(&true) {
                self.acknowledged = true;
            }
            self.held.insert(*actor, *down);
        }
        self.acknowledged
    }

    pub fn dismiss(&mut self, seconds: f64) {
        self.last_poll = Some(seconds);
        self.acknowledged = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finale_latches_press() {
        let mut finale = QcFinaleAcknowledgement::new();
        let buttons: HashMap<u32, bool> = HashMap::from([(1, true)]);
        assert!(!finale.poll(0.0, &buttons));
        let buttons: HashMap<u32, bool> = HashMap::from([(1, false), (1, true)]);
        let mut second: HashMap<u32, bool> = buttons;
        second.insert(2, true);
        assert!(finale.poll(0.5, &second));
        finale.reset();
        assert!(!finale.poll(0.5, &HashMap::from([(1, true)])));
        finale.dismiss(1.0);
        assert!(finale.poll(1.1, &HashMap::from([(1, true)])));
    }
}

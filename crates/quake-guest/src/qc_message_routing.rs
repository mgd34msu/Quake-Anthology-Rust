// SPDX-License-Identifier: GPL-2.0-or-later
//! QC message routing.
//! Port of `src/compat/qc/message-routing.ts`
//! (`receivesQuakeWorldMessage`): destination-kind gate plus the
//! PHS distance fallback (1024).

/// Message destination kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageDestinationKind {
    Client,
    Signon,
    Broadcast,
}

/// PHS distance gate in squared units.
pub const PHS_DISTANCE_SQ: f64 = 1024.0 * 1024.0;

/// Destination-kind gate: client matches its actor, signon never
/// receives, broadcast always receives.
pub fn destination_receives(kind: MessageDestinationKind, is_client_actor: bool) -> bool {
    match kind {
        MessageDestinationKind::Client => is_client_actor,
        MessageDestinationKind::Signon => false,
        MessageDestinationKind::Broadcast => true,
    }
}

/// PHS proximity gate.
pub fn phs_in_range(delta_sq: f64) -> bool {
    delta_sq <= PHS_DISTANCE_SQ
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gates() {
        assert!(destination_receives(MessageDestinationKind::Broadcast, false));
        assert!(!destination_receives(MessageDestinationKind::Signon, true));
        assert!(destination_receives(MessageDestinationKind::Client, true));
        assert!(phs_in_range(100.0));
        assert!(!phs_in_range(PHS_DISTANCE_SQ + 1.0));
    }
}

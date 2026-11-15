// NEEDS-LIB-REGISTRATION: pub mod app_startup_client_bootstrap; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Client bootstrap live layer.
//! Port of `src/app/bootstrap/client-bootstrap.ts` (live layer):
//! `localClientAccount`, `ClientBootstrapSeat`, input publication,
//! recording feed, source lifetime, and the `ClientBootstrap` handle
//! shape. Rendering/capture/audio/console owners stay host-bound;
//! this module owns the account registry, seat publication table,
//! pending-source tracking, and command routing facts.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

/// `ClientSourcePublicationError`: AggregateError shape (message only).
#[derive(Clone, Debug)]
pub struct ClientSourcePublicationError {
    pub messages: Vec<String>,
}

impl ClientSourcePublicationError {
    pub fn new(errors: &[String]) -> Self {
        Self {
            messages: errors.to_vec(),
        }
    }
    pub fn message(&self) -> String {
        "Client source failed after publication began".to_string()
    }
}

/// `ClientBootstrapSeat` in TS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientBootstrapSeat {
    pub client: String,
    pub seat: String,
    pub prepared: String,
}

/// `ClientInputPublication` in TS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientInputPublication {
    Menu {
        router: String,
        controller_settings: String,
    },
    World {
        input: String,
    },
}

/// `ClientRecordingFeed` in TS (seed/attach facts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientRecordingFeed {
    pub root: String,
    pub seed: String,
}

/// `ClientSourceLifetime` in TS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientSourceLifetime {
    pub capture_map: Option<String>,
    pub has_prepared_recording: bool,
    pub has_prepared_video_restart: bool,
    pub has_prepared_retirement: bool,
}

/// `ClientBootstrap` handle in TS.
#[derive(Clone, Debug)]
pub struct ClientBootstrap {
    pub keys: String,
    pub recording: String,
    pub video_restart: String,
    pub music_controls: String,
    pub capture: String,
    pub identity: String,
    pub session: String,
    pub locals: Vec<ClientBootstrapSeat>,
    pub prepared: String,
    pub renderer: String,
    pub image_settings: String,
    pub controllers: String,
    pub input_devices: String,
    pub settings: String,
    pub has_local_lobby: bool,
    pub has_pending_source: bool,
}

static NEXT_ACCOUNT: AtomicU64 = AtomicU64::new(0);

/// `localClientAccount`: WeakMap-cached per identity, stable account id.
pub struct ClientAccounts {
    map: HashMap<String, String>,
}

impl ClientAccounts {
    pub fn new() -> Self {
        Self {
            map: HashMap::new(),
        }
    }

    pub fn local_client_account(&mut self, identity: &str, session_name: &str) -> String {
        if let Some(existing) = self.map.get(identity) {
            return existing.clone();
        }
        let id = NEXT_ACCOUNT.fetch_add(1, Ordering::Relaxed) + 1;
        let account = format!("account:{id:016x}:{session_name}");
        self.map.insert(identity.to_string(), account.clone());
        account
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// Route a command name: known application commands route, else unknown.
pub fn route_command(known: &[&str], name: &str) -> bool {
    known.contains(&name)
}

/// `hasPendingSource` fact: a current source lifetime blocks retirement.
pub fn has_pending_source(current: Option<&ClientSourceLifetime>) -> bool {
    current.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_is_cached_per_identity() {
        let mut accounts = ClientAccounts::new();
        let first = accounts.local_client_account("owner-a", "player");
        let second = accounts.local_client_account("owner-a", "player");
        assert_eq!(first, second);
        let third = accounts.local_client_account("owner-b", "player");
        assert_ne!(first, third);
        assert_eq!(accounts.len(), 2);
    }

    #[test]
    fn publication_error_shape() {
        let err = ClientSourcePublicationError::new(&["boom".to_string(), "bust".to_string()]);
        assert_eq!(
            err.message(),
            "Client source failed after publication began"
        );
        assert_eq!(err.messages.len(), 2);
    }

    #[test]
    fn routing_and_pending_source() {
        assert!(route_command(&["quit", "map"], "quit"));
        assert!(!route_command(&["quit", "map"], "exec"));
        assert!(!has_pending_source(None));
        assert!(has_pending_source(Some(&ClientSourceLifetime {
            capture_map: None,
            has_prepared_recording: false,
            has_prepared_video_restart: false,
            has_prepared_retirement: false,
        })));
    }

    #[test]
    fn bootstrap_seat_round_trip() {
        let seat = ClientBootstrapSeat {
            client: "client:1".to_string(),
            seat: "seat:1".to_string(),
            prepared: "prepared:1".to_string(),
        };
        assert_eq!(seat.client, "client:1");
        let publication = ClientInputPublication::World {
            input: "app-input".to_string(),
        };
        assert!(matches!(publication, ClientInputPublication::World { .. }));
    }
}

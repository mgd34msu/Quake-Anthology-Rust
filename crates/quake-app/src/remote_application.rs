// SPDX-License-Identifier: GPL-2.0-or-later
//! Remote application lifecycle.
//! Port of `src/app/bootstrap/remote-application.ts` (state subset).
//! Connection performs fail-closed validation until transport is wired.

use crate::app_options::ApplicationOptions;

/// Remote application state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteState {
    Idle,
    Connecting,
    Connected,
    Failed,
}

/// Remote application shell.
#[derive(Clone, Debug)]
pub struct RemoteApplication {
    pub options: ApplicationOptions,
    state: RemoteState,
}

impl RemoteApplication {
    pub fn new(options: ApplicationOptions) -> Self {
        Self {
            options,
            state: RemoteState::Idle,
        }
    }

    pub fn state(&self) -> RemoteState {
        self.state
    }

    /// Begin connecting; empty product/map fails closed.
    pub fn connect(&mut self) -> Result<(), String> {
        if self.options.product.is_empty() || self.options.map.is_empty() {
            self.state = RemoteState::Failed;
            return Err("Remote application requires a product and map".to_string());
        }
        self.state = RemoteState::Connecting;
        Ok(())
    }

    /// Mark connected after transport handshake (staged).
    pub fn mark_connected(&mut self) -> Result<(), String> {
        if self.state != RemoteState::Connecting {
            return Err("Remote application is not connecting".to_string());
        }
        self.state = RemoteState::Connected;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifecycle_fails_closed() {
        let mut remote = RemoteApplication::new(ApplicationOptions {
            product: String::new(),
            map: String::new(),
            ..Default::default()
        });
        assert!(remote.connect().is_err());
        assert_eq!(remote.state(), RemoteState::Failed);
        let mut remote = RemoteApplication::new(ApplicationOptions::default());
        assert!(remote.connect().is_ok());
        assert_eq!(remote.state(), RemoteState::Connecting);
        assert!(remote.mark_connected().is_ok());
        assert_eq!(remote.state(), RemoteState::Connected);
        assert!(remote.mark_connected().is_err());
    }
}

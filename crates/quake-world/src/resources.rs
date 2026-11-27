// SPDX-License-Identifier: GPL-2.0-or-later
//! Session resource scope.
//! Port of `src/world/session/resources.ts`.

use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub struct CloseError {
    pub scope: String,
    pub errors: Vec<String>,
}

impl fmt::Display for CloseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.errors.is_empty() {
            write!(f, "Failed to close {}", self.scope)
        } else {
            write!(
                f,
                "Failed to close {}: {}",
                self.scope,
                self.errors.join("; ")
            )
        }
    }
}

impl std::error::Error for CloseError {}

pub trait SessionResource {
    fn close(&mut self) -> Result<(), String>;
}

type Cleanup = Box<dyn FnMut() -> Result<(), String>>;

/// Reverse acquisition order follows the Q3 host's deferred resource cleanup.
pub struct ResourceScope {
    name: String,
    cleanups: Vec<Cleanup>,
    closed: bool,
}

impl ResourceScope {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            cleanups: Vec::new(),
            closed: false,
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn assert_open(&self) -> Result<(), String> {
        if self.closed {
            return Err(format!("{} is closed", self.name));
        }
        Ok(())
    }

    pub fn defer(
        &mut self,
        cleanup: impl FnMut() -> Result<(), String> + 'static,
    ) -> Result<(), String> {
        self.assert_open()?;
        self.cleanups.push(Box::new(cleanup));
        Ok(())
    }

    /// Registers the resource for deferred close; callers keep their own
    /// handle when they need it after ownership transfer.
    pub fn own(&mut self, resource: impl SessionResource + 'static) -> Result<(), String> {
        self.assert_open()?;
        let mut resource = Box::new(resource);
        self.cleanups.push(Box::new(move || resource.close()));
        Ok(())
    }

    pub fn close(&mut self) -> Result<(), CloseError> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        let mut errors: Vec<String> = Vec::new();
        while let Some(mut cleanup) = self.cleanups.pop() {
            if let Err(error) = cleanup() {
                errors.push(error);
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(CloseError {
                scope: self.name.clone(),
                errors,
            })
        }
    }
}

impl Drop for ResourceScope {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

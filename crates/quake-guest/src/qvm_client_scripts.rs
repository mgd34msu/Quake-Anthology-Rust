// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM client script source handles.
//! Port of the handle/ownership core of
//! `src/compat/qvm/client-script-syscalls.ts` (`QvmClientScripts`):
//! 63 source handles, pending set, operation counting, and source
//! filename bounds.

/// Maximum client script sources (handles 1..=63).
pub const MAX_CLIENT_SCRIPTS: usize = 64;

/// PC source path buffer bytes.
pub const MAX_SCRIPT_PATH: usize = 32_000;

/// Printed path width.
pub const PATH_WIDTH: usize = 64;

/// `QvmClientScripts` handle ownership.
#[derive(Clone, Debug, Default)]
pub struct ClientScriptHandles {
    readers: Vec<bool>,
    pending: Vec<bool>,
    operations: usize,
    closed: bool,
}

impl ClientScriptHandles {
    pub fn new() -> Self {
        Self {
            readers: vec![false; MAX_CLIENT_SCRIPTS],
            pending: vec![false; MAX_CLIENT_SCRIPTS],
            operations: 0,
            closed: false,
        }
    }

    /// `assertCurrent` (closed check).
    pub fn assert_current(&self) -> Result<(), String> {
        if self.closed {
            return Err("QVM client scripts have been closed".to_string());
        }
        Ok(())
    }

    pub fn close_all(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.readers.iter_mut().for_each(|reader| *reader = false);
        self.pending.iter_mut().for_each(|pending| *pending = false);
    }

    /// Lowest free handle in 1..=63, or 0 when full.
    pub fn alloc_handle(&mut self) -> usize {
        for handle in 1..MAX_CLIENT_SCRIPTS {
            if !self.readers[handle] && !self.pending[handle] {
                return handle;
            }
        }
        0
    }

    pub fn mark_pending(&mut self, handle: usize) {
        if handle < MAX_CLIENT_SCRIPTS {
            self.pending[handle] = true;
            self.operations += 1;
        }
    }

    pub fn complete(&mut self, handle: usize) {
        if handle < MAX_CLIENT_SCRIPTS {
            self.pending[handle] = false;
            self.operations = self.operations.saturating_sub(1);
        }
    }

    pub fn register_reader(&mut self, handle: usize) {
        if handle < MAX_CLIENT_SCRIPTS && handle != 0 {
            self.readers[handle] = true;
        }
    }

    pub fn free(&mut self, handle: usize) -> bool {
        if handle >= MAX_CLIENT_SCRIPTS || !self.readers[handle] {
            return false;
        }
        self.readers[handle] = false;
        true
    }

    pub fn has_reader(&self, handle: usize) -> bool {
        handle < MAX_CLIENT_SCRIPTS && self.readers[handle]
    }

    pub fn operations(&self) -> usize {
        self.operations
    }

    pub fn idle(&self) -> bool {
        self.operations == 0 && self.pending.iter().all(|pending| !*pending)
    }

    /// Source filename bounds (`source`): 32000-byte cap, 64-byte
    /// print path handling.
    pub fn check_filename(filename: &str) -> Result<FilenameCheck, String> {
        if filename.len() >= MAX_SCRIPT_PATH {
            return Err("Com_sprintf formatted bot path exceeds its 32000-byte source buffer"
                .to_string());
        }
        if filename.len() >= PATH_WIDTH {
            return Ok(FilenameCheck::Overflow {
                message: format!("Com_sprintf: overflow of {} in 64\n", filename.len()),
                truncated: filename[..PATH_WIDTH - 1].to_string(),
            });
        }
        Ok(FilenameCheck::Ok)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilenameCheck {
    Ok,
    Overflow { message: String, truncated: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles() {
        let mut handles = ClientScriptHandles::new();
        assert_eq!(handles.alloc_handle(), 1);
        handles.mark_pending(1);
        assert_eq!(handles.alloc_handle(), 2);
        assert!(!handles.idle());
        handles.complete(1);
        handles.register_reader(1);
        assert!(handles.idle());
        assert!(handles.has_reader(1));
        assert!(handles.free(1));
        assert!(!handles.free(1));
        assert_eq!(handles.alloc_handle(), 1);
        handles.close_all();
        assert!(handles.assert_current().is_err());
    }

    #[test]
    fn filename_bounds() {
        assert_eq!(ClientScriptHandles::check_filename("a.cfg").unwrap(), FilenameCheck::Ok);
        assert!(ClientScriptHandles::check_filename(&"x".repeat(32_000)).is_err());
        let long = "y".repeat(64);
        match ClientScriptHandles::check_filename(&long).unwrap() {
            FilenameCheck::Overflow { truncated, .. } => assert_eq!(truncated.len(), 63),
            _ => unreachable!(),
        }
    }
}

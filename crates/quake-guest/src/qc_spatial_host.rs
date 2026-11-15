// SPDX-License-Identifier: GPL-2.0-or-later
//! QC spatial host.
//! Port of `src/compat/qc/spatial-host.ts`
//! (`createQcSpatialBindings` builtin set).

use std::collections::HashSet;

/// Spatial builtin names.
pub const SPATIAL_BUILTINS: &[&str] = &["setorigin", "setsize", "setmodel", "pointcontents", "traceline"];

/// Builtin registry shell.
#[derive(Clone, Debug, Default)]
pub struct QcSpatialHost {
    builtins: HashSet<String>,
}

impl QcSpatialHost {
    pub fn install_all(&mut self) {
        for builtin in SPATIAL_BUILTINS {
            self.builtins.insert((*builtin).to_string());
        }
    }

    pub fn registered(&self) -> usize {
        self.builtins.len()
    }

    /// Install gate: world mismatch fails the builtin.
    pub fn install(&mut self, name: &str, same_world: bool) -> Result<(), String> {
        if !same_world {
            return Err("world builtin belongs to another QC machine".to_string());
        }
        self.builtins.insert(name.to_string());
        Ok(())
    }

    pub fn has(&self, name: &str) -> bool {
        self.builtins.contains(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_set() {
        let mut host = QcSpatialHost::default();
        host.install_all();
        assert_eq!(host.registered(), 5);
        assert!(host.has("setorigin"));
        assert!(host.install("extra", false).is_err());
        assert!(host.install("extra", true).is_ok());
    }
}

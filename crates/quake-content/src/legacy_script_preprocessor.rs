// SPDX-License-Identifier: GPL-2.0-or-later
//! Legacy script preprocessor subset.
//! Port of `src/content/legacy-script/preprocessor.ts` (source
//! position and global defines subset).

use std::collections::HashMap;

/// Source position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptSourcePosition {
    pub line: usize,
    pub column: usize,
}

/// Valid source position: 1-based.
pub fn position_valid(position: &ScriptSourcePosition) -> bool {
    position.line >= 1 && position.column >= 1
}

/// Global defines registry subset.
#[derive(Clone, Debug, Default)]
pub struct ScriptGlobalDefines {
    defines: HashMap<String, String>,
}

impl ScriptGlobalDefines {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn define(&mut self, name: String, value: String) -> Result<(), String> {
        if name.is_empty() {
            return Err("Script define name is required".to_string());
        }
        self.defines.insert(name, value);
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.defines.get(name).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defines_and_position() {
        let mut defines = ScriptGlobalDefines::new();
        assert!(defines.define("MAX".to_string(), "1".to_string()).is_ok());
        assert!(defines.define(String::new(), "1".to_string()).is_err());
        assert_eq!(defines.get("MAX"), Some("1"));
        assert!(position_valid(&ScriptSourcePosition { line: 1, column: 1 }));
        assert!(!position_valid(&ScriptSourcePosition { line: 0, column: 1 }));
    }
}

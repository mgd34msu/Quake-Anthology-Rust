// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 game-DLL host surface.
//! Port of `src/compat/q2/` (Acquire/Unload task typing).

pub const GAME_ACQUIRE: &str = "Acquire";
pub const GAME_UNLOAD: &str = "Unload";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DllImport {
    pub library: String,
    pub symbol: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DllTask {
    Acquire { attempt: u32 },
    Unload { reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DllHost {
    /// Fails closed: the production host's unsupported-deficit path.
    Suspended {
        task: DllTask,
    },
    Ready {
        imports: Vec<DllImport>,
    },
    Down,
}

impl DllHost {
    pub fn new(imports: Vec<DllImport>) -> Self {
        Self::Ready { imports }
    }

    pub fn suspended(task: DllTask) -> Self {
        Self::Suspended { task }
    }

    pub fn resolve_import(&self, library: &str, symbol: &str) -> bool {
        match self {
            DllHost::Ready { imports } => imports
                .iter()
                .any(|import| import.library == library && import.symbol == symbol),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_known_imports() {
        let host = DllHost::new(vec![DllImport {
            library: "game.dll".to_string(),
            symbol: "GetGameAPI".to_string(),
        }]);
        assert!(host.resolve_import("game.dll", "GetGameAPI"));
        assert!(!host.resolve_import("game.dll", "Missing"));
    }

    #[test]
    fn suspended_and_down_fail_closed() {
        // The Q2 Acquire/Unload host stays shut until imports are known.
        let suspended = DllHost::suspended(DllTask::Acquire { attempt: 1 });
        assert!(!suspended.resolve_import("game.dll", "GetGameAPI"));
        assert!(!DllHost::Down.resolve_import("game.dll", "GetGameAPI"));
        assert_eq!(GAME_ACQUIRE, "Acquire");
        assert_eq!(GAME_UNLOAD, "Unload");
    }
}

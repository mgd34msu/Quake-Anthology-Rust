// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 server command execution.
//! Port of `src/network/q3/client-server-command.ts`
//! (`Q3ServerCommandExecutor`): big-configstring assembly and
//! server command routing (`disconnect`/`map_restart`/`clientLevelShot`
//! dispatch through bindings). Handler execution stays host-bound.

/// `BIG_INFO_STRING-1` slice bound.
pub const BCS_LIMIT: usize = 8191;

/// `Q3ServerCommandExecutor` buffer.
#[derive(Clone, Debug, Default)]
pub struct ServerCommandExecutor {
    pub big_config_string: String,
}

impl ServerCommandExecutor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.big_config_string.clear();
    }

    /// `bcs0`: `cs <index> "<value>"`, truncated to 8191.
    pub fn bcs0(&mut self, index: &str, value: &str) {
        let text = format!("cs {index} \"{value}");
        self.big_config_string = text.chars().take(BCS_LIMIT).collect();
    }

    /// `bcs1`/`bcs2`: append, bounded by 8192 total.
    pub fn bcs_append(&mut self, suffix: &str, last: bool) -> Result<(), String> {
        if self.big_config_string.len() + suffix.len() + if last { 1 } else { 0 } >= 8192 {
            return Err("bcs exceeded BIG_INFO_STRING".to_string());
        }
        self.big_config_string += suffix;
        if last {
            self.big_config_string += "\"";
        }
        Ok(())
    }

    /// `cs`: index/value pair.
    pub fn cs(&self, index_str: &str, value: &str) -> (usize, String) {
        (quake_core::numeric::native_atoi(index_str) as usize, value.to_string())
    }

    /// `disconnect` text.
    pub fn disconnect_text(reason: Option<&str>) -> String {
        match reason {
            Some(reason) => format!("Server Disconnected - {reason}"),
            None => "Server disconnected\n".to_string(),
        }
    }
}

/// `Q3ServerCommandBindings` in `client-server-command.ts`.
pub trait Q3ServerCommandBindings {
    fn assert_current(&self) -> Result<(), String>;
    fn system_info(&mut self) -> Result<(), String>;
    fn map_restart(&mut self);
    fn local_server_running(&self) -> bool;
    fn level_shot(&mut self);
}

/// Server command execution dispatch (`Q3ServerCommandExecutor::execute`).
///
/// Port of `src/network/q3/client-server-command.ts`:
/// `disconnect` throws `server-disconnect`, `bcs0` truncates to 8191 and
/// returns `None`, `bcs1`/`bcs2` appends under the 8192 bound (re-tokenizes
/// on `bcs2`), `cs` modifies the game state (and on `index == 1` awaits
/// `systemInfo` + `assertCurrent`), `map_restart` and `clientLevelShot`
/// dispatch through bindings (the latter returns `None` when the local
/// server is not running). Returns the argv or `None` for pending/confirmed
/// big-configstring fragments.
impl ServerCommandExecutor {
    /// `execute` in `client-server-command.ts` (synchronous form; `systemInfo`
    /// is awaited in TS and is synchronous here).
    pub fn execute(
        &mut self,
        command: &str,
        game_state: &mut crate::q3_client::ClientGameStateStorage,
        bindings: &mut dyn Q3ServerCommandBindings,
    ) -> Result<Option<Vec<String>>, String> {
        use crate::q3_tokenize::tokenize_command;
        use quake_core::common_parse::{CommonError, CommonErrorCode};

        let mut text = command.to_string();
        let mut argv = tokenize_command(&text)
            .map_err(|e: String| e)?
            .argv;
        let mut name = argv.first().cloned().unwrap_or_default();

        if name == "disconnect" {
            let reason = if argv.len() >= 2 {
                format!("Server Disconnected - {}", argv[1])
            } else {
                "Server disconnected\n".to_string()
            };
            std::panic::panic_any(CommonError::new(
                CommonErrorCode::ServerDisconnect,
                &reason,
            ));
        }

        if name == "bcs0" {
            let index = argv.get(1).cloned().unwrap_or_default();
            let value = argv.get(2).cloned().unwrap_or_default();
            let built = format!("cs {index} \"{value}");
            self.big_config_string = built.chars().take(BCS_LIMIT).collect();
            return Ok(None);
        }

        if name == "bcs1" || name == "bcs2" {
            let suffix = argv.get(2).cloned().unwrap_or_default();
            let last = name == "bcs2";
            if self.big_config_string.len() + suffix.len() + if last { 1 } else { 0 } >= 8192 {
                std::panic::panic_any(CommonError::new(
                    CommonErrorCode::Drop,
                    "bcs exceeded BIG_INFO_STRING",
                ));
            }
            self.big_config_string += &suffix;
            if !last {
                return Ok(None);
            }
            self.big_config_string += "\"";
            text = self.big_config_string.clone();
            argv = tokenize_command(&text)
                .map_err(|e: String| e)?
                .argv;
            name = argv.first().cloned().unwrap_or_default();
        }

        if name == "cs" {
            let index = quake_core::numeric::native_atoi(argv.get(1).map(String::as_str).unwrap_or(""));
            let joined = argv.iter().skip(2).cloned().collect::<Vec<_>>().join(" ");
            if game_state.modify(index, &joined)? && index == 1 {
                bindings.system_info()?;
                bindings.assert_current()?;
            }
            argv = tokenize_command(&text)
                .map_err(|e: String| e)?
                .argv;
        } else if name == "map_restart" {
            bindings.map_restart();
        } else if name == "clientLevelShot" {
            if !bindings.local_server_running() {
                return Ok(None);
            }
            bindings.level_shot();
        }
        Ok(Some(argv))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_buffer() {
        let mut executor = ServerCommandExecutor::new();
        executor.bcs0("5", "value");
        assert_eq!(executor.big_config_string, "cs 5 \"value");
        let mut big = ServerCommandExecutor::new();
        big.big_config_string = "x".repeat(8190);
        assert!(big.bcs_append("y", true).is_err());
        let mut executor = ServerCommandExecutor::new();
        executor.bcs_append("abc", false).unwrap();
        executor.bcs_append("def", true).unwrap();
        assert_eq!(executor.big_config_string, "abcdef\"");
        let (index, value) = executor.cs("12", "v");
        assert_eq!(index, 12);
        assert_eq!(value, "v");
        assert_eq!(ServerCommandExecutor::disconnect_text(None), "Server disconnected\n");
        executor.clear();
        assert!(executor.big_config_string.is_empty());
    }
}

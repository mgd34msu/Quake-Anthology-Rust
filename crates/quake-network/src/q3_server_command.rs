// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 server command execution.
//! Port of the buffer model in
//! `src/network/q3/client-server-command.ts`
//! (`Q3ServerCommandExecutor`): big-configstring assembly and
//! server command routing. Handler execution stays host-bound.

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

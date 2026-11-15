// SPDX-License-Identifier: GPL-2.0-or-later
//! Command buffer.
//! Port of `src/core/commands/index.ts` (`CommandBuffer` subset).

use std::collections::HashMap;

/// Command invocation.
#[derive(Clone, Debug)]
pub struct CommandInvocation {
    pub dialect: String,
    pub argv: Vec<String>,
    pub args_text: String,
    pub raw: String,
}

/// Registered handler.
pub type CommandHandler = Box<dyn Fn(&CommandInvocation) -> Result<(), String>>;

/// `LOCAL_FORMS` from `index.ts`.
pub fn local_form(command: &str) -> Option<&'static str> {
    match command {
        "bind" => Some("bind"),
        "unbind" => Some("unbind"),
        "set" | "seta" | "setu" | "sets" => Some("set"),
        _ => None,
    }
}

/// `CommandBuffer` shell: registry, alias, dispatch.
pub struct CommandBuffer {
    handlers: HashMap<String, CommandHandler>,
    aliases: HashMap<String, String>,
    pub max_buffer_length: usize,
}

impl CommandBuffer {
    pub fn new(max_buffer_length: usize) -> Self {
        Self {
            handlers: HashMap::new(),
            aliases: HashMap::new(),
            max_buffer_length,
        }
    }

    pub fn register(&mut self, name: &str, handler: CommandHandler) {
        self.handlers.insert(name.to_string(), handler);
    }

    pub fn alias(&mut self, name: String, value: String) {
        self.aliases.insert(name, value);
    }

    /// Validate a buffer text length.
    pub fn check_buffer(&self, text: &str) -> Result<(), String> {
        if text.len() > self.max_buffer_length {
            return Err("Command buffer overflow".to_string());
        }
        Ok(())
    }

    /// Dispatch one tokenized line; aliases resolve once.
    pub fn dispatch(&self, argv: &[String]) -> Result<Option<String>, String> {
        if argv.is_empty() {
            return Ok(None);
        }
        let name = &argv[0];
        if let Some(alias) = self.aliases.get(name) {
            return Ok(Some(alias.clone()));
        }
        if let Some(handler) = self.handlers.get(name) {
            let invocation = CommandInvocation {
                dialect: "q3".to_string(),
                argv: argv.to_vec(),
                args_text: argv[1..].join(" "),
                raw: argv.join(" "),
            };
            handler(&invocation)?;
            Ok(Some(name.clone()))
        } else {
            Err(format!("Unknown command: {name}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_dispatch_alias() {
        let mut buffer = CommandBuffer::new(10);
        assert!(buffer.check_buffer("01234567890").is_err());
        buffer.register("quit", Box::new(|_| Ok(())));
        assert_eq!(
            buffer.dispatch(&["quit".to_string()]).unwrap(),
            Some("quit".to_string())
        );
        buffer.alias("q".to_string(), "quit".to_string());
        assert_eq!(
            buffer.dispatch(&["q".to_string()]).unwrap(),
            Some("quit".to_string())
        );
        assert!(buffer.dispatch(&["missing".to_string()]).is_err());
        assert_eq!(local_form("seta"), Some("set"));
        assert_eq!(local_form("unknown"), None);
    }
}

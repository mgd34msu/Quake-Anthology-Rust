// SPDX-License-Identifier: GPL-2.0-or-later
//! Command buffer.
//! Port of `src/core/commands/index.ts` (`CommandBuffer` subset).

use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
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

/// `LocalForm` in `src/core/commands/index.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct LocalForm {
    pub command: String,
    pub args: Vec<String>,
    pub source: String,
}

/// Parse `-local` form (`bind -local`, `unbind -local`, `set[a u s] -local`).
/// Returns the local form kind and args without `-local` when present.
pub fn parse_local_form(argv: &[String]) -> Option<LocalForm> {
    if argv.is_empty() {
        return None;
    }
    let kind = local_form(&argv[0])?;
    if argv.len() >= 2 && argv[1] == "-local" {
        Some(LocalForm {
            command: kind.to_string(),
            args: argv[2..].to_vec(),
            source: argv.join(" "),
        })
    } else {
        None
    }
}

pub fn is_local_command(argv: &[String]) -> bool {
    parse_local_form(argv).is_some()
}

/// Strip `-local` from argv in place (TS: command then runs as plain form).
pub fn strip_local_flag(argv: &[String]) -> Vec<String> {
    if let Some(form) = parse_local_form(argv) {
        let mut out = vec![form.command];
        out.extend(form.args);
        out
    } else {
        argv.to_vec()
    }
}

/// `sameOrigin` / `copyOrigin` helpers from `src/core/commands/index.ts`.
pub fn same_origin(left: &CommandOrigin, right: &CommandOrigin) -> bool {
    match (left, right) {
        (CommandOrigin::LocalConsole, CommandOrigin::LocalConsole) => true,
        (CommandOrigin::ServerConsole, CommandOrigin::ServerConsole) => true,
        (
            CommandOrigin::LocalSeat {
                seat: a,
                client: ca,
            },
            CommandOrigin::LocalSeat {
                seat: b,
                client: cb,
            },
        ) => a == b && ca == cb,
        (CommandOrigin::RemoteClient { client: a }, CommandOrigin::RemoteClient { client: b }) => {
            a == b
        }
        (CommandOrigin::Script { name: a }, CommandOrigin::Script { name: b }) => a == b,
        _ => false,
    }
}

/// Positive integer validation (`positiveInteger`).
pub fn positive_integer(value: usize, label: &str) -> Result<usize, String> {
    if value == 0 {
        return Err(format!("{label} must be a positive integer"));
    }
    Ok(value)
}

/// `CommandBuffer` shell: registry, alias, dispatch.
pub struct CommandBuffer {
    handlers: HashMap<String, CommandHandler>,
    aliases: HashMap<String, String>,
    pub max_buffer_length: usize,
    pub max_command_length: usize,
    pub dialect: CommandDialect,
}

impl CommandBuffer {
    pub fn new(max_buffer_length: usize) -> Self {
        Self {
            handlers: HashMap::new(),
            aliases: HashMap::new(),
            max_buffer_length,
            max_command_length: 1024,
            dialect: CommandDialect::Q3,
        }
    }
    pub fn with_limits(
        max_buffer_length: usize,
        max_command_length: usize,
        dialect: CommandDialect,
    ) -> Self {
        Self {
            handlers: HashMap::new(),
            aliases: HashMap::new(),
            max_buffer_length,
            max_command_length,
            dialect,
        }
    }
    pub fn register(&mut self, name: &str, handler: CommandHandler) {
        self.handlers.insert(name.to_string(), handler);
    }
    pub fn alias(&mut self, name: String, value: String) {
        self.aliases.insert(name, value);
    }
    pub fn check_buffer(&self, text: &str) -> Result<(), String> {
        if text.len() > self.max_buffer_length {
            return Err("Command buffer overflow".to_string());
        }
        Ok(())
    }
    pub fn check_command(&self, text: &str) -> Result<(), String> {
        if text.len() > self.max_command_length {
            return Err("Command length overflow".to_string());
        }
        Ok(())
    }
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
                dialect: dialect_name(self.dialect).to_string(),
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
    /// Resolve `name` via alias chain (single step like TS dispatch).
    pub fn resolve_alias(&self, name: &str) -> Option<String> {
        self.aliases.get(name).cloned()
    }
}

pub fn dialect_name(dialect: CommandDialect) -> &'static str {
    match dialect {
        CommandDialect::Q1Netquake => "q1-netquake",
        CommandDialect::Q1Quakeworld => "q1-quakeworld",
        CommandDialect::Q2Classic => "q2-classic",
        CommandDialect::Q2Rerelease => "q2-rerelease",
        CommandDialect::Q3 => "q3",
    }
}

/// Filter integration: re-export source filter for command buffer call sites.
pub use crate::command_text::source_filter;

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

    #[test]
    fn local_form_parsing() {
        let argv = vec![
            "bind".to_string(),
            "-local".to_string(),
            "x".to_string(),
            "y".to_string(),
        ];
        assert!(is_local_command(&argv));
        let form = parse_local_form(&argv).unwrap();
        assert_eq!(form.command, "bind");
        assert_eq!(form.args, vec!["x".to_string(), "y".to_string()]);
        assert_eq!(
            strip_local_flag(&argv),
            vec!["bind".to_string(), "x".to_string(), "y".to_string()]
        );
        let plain = vec!["set".to_string(), "x".to_string()];
        assert!(!is_local_command(&plain));
        assert_eq!(
            positive_integer(0, "count"),
            Err("count must be a positive integer".to_string())
        );
        assert_eq!(positive_integer(5, "count"), Ok(5));
    }

    #[test]
    fn dialect_and_buffer_limits() {
        let buffer = CommandBuffer::with_limits(100, 50, CommandDialect::Q2Classic);
        assert!(buffer.check_buffer(&"x".repeat(101)).is_err());
        assert!(buffer.check_command(&"x".repeat(51)).is_err());
        assert_eq!(dialect_name(CommandDialect::Q2Classic), "q2-classic");
    }

    #[test]
    fn same_origin_cases() {
        assert!(same_origin(
            &CommandOrigin::LocalConsole,
            &CommandOrigin::LocalConsole
        ));
        assert!(!same_origin(
            &CommandOrigin::LocalConsole,
            &CommandOrigin::ServerConsole
        ));
        assert!(!same_origin(
            &CommandOrigin::Script {
                name: "a".to_string()
            },
            &CommandOrigin::Script {
                name: "b".to_string()
            }
        ));
        assert!(same_origin(
            &CommandOrigin::Script {
                name: "a".to_string()
            },
            &CommandOrigin::Script {
                name: "a".to_string()
            }
        ));
    }

    #[test]
    fn filter_via_buffer() {
        assert!(source_filter("a*c", "AbC", false));
        assert!(!source_filter("*xyz", "ab", false));
    }
}

/// `CommandCvarRouting` in `src/core/commands/index.ts`.
pub trait CommandCvarRouting {
    fn owner(&self, name: &str, source: &CommandContext) -> Option<crate::cvars::CvarRegistry>;
    fn visible(&self, source: &CommandContext) -> Vec<String>;
}

/// `ScriptCompletion` in `src/core/commands/index.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ScriptCompletion {
    Completed,
    Missing,
    Failed(String),
}

/// `CommandProducerServices` in `src/core/commands/index.ts`.
pub trait CommandProducerServices {
    fn cvars(&self, source: &CommandContext) -> crate::cvars::CvarRegistry;
    fn read_script(&self, name: &str, source: &CommandContext) -> Option<String>;
    fn engine_command(&self, name: &str) -> bool;
}

/// `CommandBufferOptions` hub fields from `index.ts`.
#[derive(Clone, Debug)]
pub struct CommandBufferOptions {
    pub dialect: CommandDialect,
    pub max_buffer_length: usize,
    pub max_command_length: usize,
}

impl Default for CommandBufferOptions {
    fn default() -> Self {
        Self {
            dialect: CommandDialect::Q3,
            max_buffer_length: 16384,
            max_command_length: 1024,
        }
    }
}

impl CommandBufferOptions {
    /// Defaults follow `new CommandBuffer`: q3 16384 else 8192, command 1024.
    pub fn for_dialect(dialect: CommandDialect) -> Self {
        let max_buffer_length = if dialect == CommandDialect::Q3 {
            16384
        } else {
            8192
        };
        Self {
            dialect,
            max_buffer_length,
            max_command_length: 1024,
        }
    }
}

/// Hub helper: dispatch name resolution honours aliases like TS.
pub fn resolve_command_name(aliases: &HashMap<String, String>, name: &str) -> String {
    aliases
        .get(name)
        .cloned()
        .unwrap_or_else(|| name.to_string())
}

#[cfg(test)]
mod hub_types_tests {
    use super::*;

    #[test]
    fn options_defaults_by_dialect() {
        assert_eq!(CommandBufferOptions::default().max_buffer_length, 16384);
        assert_eq!(
            CommandBufferOptions::for_dialect(CommandDialect::Q2Classic).max_buffer_length,
            8192
        );
        assert_eq!(
            CommandBufferOptions::for_dialect(CommandDialect::Q3).max_command_length,
            1024
        );
    }

    #[test]
    fn script_completion_shapes() {
        assert_eq!(ScriptCompletion::Completed, ScriptCompletion::Completed);
        assert_eq!(ScriptCompletion::Missing, ScriptCompletion::Missing);
        assert_ne!(ScriptCompletion::Completed, ScriptCompletion::Missing);
        assert_eq!(
            ScriptCompletion::Failed("boom".to_string()),
            ScriptCompletion::Failed("boom".to_string())
        );
    }

    #[test]
    fn resolve_alias_chain() {
        let mut aliases = HashMap::new();
        aliases.insert("q".to_string(), "quit".to_string());
        assert_eq!(resolve_command_name(&aliases, "q"), "quit");
        assert_eq!(resolve_command_name(&aliases, "quit"), "quit");
    }
}

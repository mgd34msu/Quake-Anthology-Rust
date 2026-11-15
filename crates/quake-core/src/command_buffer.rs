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

/// `CommandBuffer` shell: registry, alias, dispatch, plus the
/// `exists` / `registerEngine` / `forwardToServer` / `executeBatch`
/// dispatch extensions from `src/core/commands/index.ts`.
/// `Host remainder`: producer (`CommandProducerServices`) routing,
/// script (`exec`) reads, defer/wait queues, and cvar-owned fallbacks
/// stay caller-provided; `dispatch` errors on unknown names instead
/// of TS `fallback`, so callers route unknowns through
/// [`CommandBuffer::forward_to_server`] explicitly.
pub struct CommandBuffer {
    handlers: HashMap<String, CommandHandler>,
    engine: std::collections::HashSet<String>,
    forward_to_server: Option<CommandHandler>,
    aliases: HashMap<String, String>,
    pub max_buffer_length: usize,
    pub max_command_length: usize,
    pub dialect: CommandDialect,
}

impl CommandBuffer {
    pub fn new(max_buffer_length: usize) -> Self {
        Self {
            handlers: HashMap::new(),
            engine: std::collections::HashSet::new(),
            forward_to_server: None,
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
            engine: std::collections::HashSet::new(),
            forward_to_server: None,
            aliases: HashMap::new(),
            max_buffer_length,
            max_command_length,
            dialect,
        }
    }
    pub fn register(&mut self, name: &str, handler: CommandHandler) {
        self.handlers.insert(name.to_string(), handler);
    }
    /// `registerEngine` in `src/core/commands/index.ts`: registers
    /// only when the name is still free, marks the entry engine-owned
    /// (producer routing bypasses engine entries in TS), and reports
    /// whether the registration happened.
    pub fn register_engine(&mut self, name: &str, handler: CommandHandler) -> bool {
        if self.exists(name) {
            return false;
        }
        self.handlers.insert(name.to_string(), handler);
        self.engine.insert(name.to_string());
        true
    }
    /// Whether `name` is engine-owned (registered via
    /// [`CommandBuffer::register_engine`]).
    pub fn is_engine(&self, name: &str) -> bool {
        self.engine.contains(name)
    }
    /// `exists` in `src/core/commands/index.ts`: source-text
    /// normalized exact-name lookup over the handler registry.
    pub fn exists(&self, name: &str) -> bool {
        let normalized = name.split('\0').next().unwrap_or("");
        if normalized.chars().any(|c| (c as u32) > 255) {
            return false;
        }
        self.handlers.contains_key(normalized)
    }
    /// Registered command names (registration order is unspecified;
    /// the TS linked-list order is host-local).
    pub fn registered_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.handlers.keys().cloned().collect();
        names.sort();
        names
    }
    /// Installs the `forwardToServer` host hook (`CommandBufferOptions.forwardToServer`).
    pub fn set_forward_to_server(&mut self, handler: Option<CommandHandler>) {
        self.forward_to_server = handler;
    }
    /// `forwardToServer` in `src/core/commands/index.ts`: runs the
    /// installed server-forward hook for one invocation, or reports
    /// that no hook is installed instead of guessing a transport.
    pub fn forward_to_server(
        &self,
        invocation: &CommandInvocation,
    ) -> Result<Option<String>, String> {
        match &self.forward_to_server {
            Some(handler) => {
                handler(invocation)?;
                Ok(invocation.argv.first().cloned())
            }
            None => Ok(None),
        }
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
    /// `executeBatch` in `src/core/commands/index.ts`: executes one
    /// bounded batch (`;` / newline separated, quote-aware) without
    /// draining another seat's pending input. Enforces the TS
    /// `beginBatch` limits (buffer/line caps, 128-command budget) and
    /// reports the dispatched count. Unknown commands surface the
    /// dispatch error so callers can route them through
    /// [`CommandBuffer::forward_to_server`].
    pub fn execute_batch(&self, text: &str) -> Result<usize, String> {
        self.execute_batch_with_cancel(text, None)
    }
    /// `executeBatch` with an optional cancellation flag
    /// (`AbortSignal`); checked before every dispatch.
    pub fn execute_batch_with_cancel(
        &self,
        text: &str,
        cancelled: Option<&std::sync::atomic::AtomicBool>,
    ) -> Result<usize, String> {
        let value = split_at_nul(text);
        if value.len() >= self.max_buffer_length || value != text {
            return Err("Command batch exceeds the engine buffer limit.".to_string());
        }
        validate_batch_lines(&value, self.dialect, self.max_command_length)?;
        let lines = split_batch_lines(&value, self.dialect);
        let mut count = 0usize;
        for line in lines {
            if line.trim().is_empty() {
                continue;
            }
            if let Some(flag) = cancelled {
                if flag.load(std::sync::atomic::Ordering::SeqCst) {
                    return Err("Command batch cancelled; remaining batch discarded.".to_string());
                }
            }
            if count >= 128 {
                return Err(
                    "Command batch exceeded 128 dispatched commands; remaining batch discarded."
                        .to_string(),
                );
            }
            let tokens = crate::command_text::tokenize_command(
                &line,
                self.dialect,
                crate::command_text::CommandTextMode::Source,
            );
            if tokens.argv.is_empty() {
                continue;
            }
            self.dispatch(&tokens.argv)?;
            count += 1;
        }
        Ok(count)
    }
}

/// Text up to the first NUL (mirrors `sourceCommandText` push
/// semantics without panicking on wide characters).
fn split_at_nul(text: &str) -> &str {
    match text.find('\0') {
        Some(index) => &text[..index],
        None => text,
    }
}

/// Quote-aware `beginBatch` line-length validation
/// (`executeBatch` in `src/core/commands/index.ts`).
fn validate_batch_lines(text: &str, dialect: CommandDialect, max_command_length: usize) -> Result<(), String> {
    let mut quoted = false;
    let mut length = 0usize;
    for ch in text.chars() {
        if ch == '"' {
            quoted = !quoted;
        }
        if (!quoted && ch == ';') || ch == '\n' || (dialect == CommandDialect::Q3 && ch == '\r') {
            length = 0;
        } else {
            length += 1;
            if length >= max_command_length {
                return Err("Command batch line exceeds the engine line limit.".to_string());
            }
        }
    }
    Ok(())
}

/// Splits a batch into lines at `;` / newline (and `\r` for Q3),
/// respecting quotes via [`crate::command_text::command_separator_offset`].
fn split_batch_lines(text: &str, dialect: CommandDialect) -> Vec<String> {
    let mut lines = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let offset = crate::command_text::command_separator_offset(rest, dialect);
        if offset >= rest.len() {
            lines.push(rest.to_string());
            break;
        }
        lines.push(rest[..offset].to_string());
        rest = &rest[offset + 1..];
    }
    lines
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

    #[test]
    fn exists_and_register_engine() {
        let mut buffer = CommandBuffer::new(8192);
        assert!(!buffer.exists("echo"));
        assert!(buffer.register_engine("echo", Box::new(|_| Ok(()))));
        assert!(buffer.exists("echo"));
        assert!(buffer.is_engine("echo"));
        // Second engine registration for the same name is refused (TS `register`).
        assert!(!buffer.register_engine("echo", Box::new(|_| Ok(()))));
        buffer.register("quit", Box::new(|_| Ok(())));
        assert!(buffer.exists("quit"));
        assert!(!buffer.is_engine("quit"));
        assert!(!buffer.exists("missing"));
        assert!(buffer.registered_names().contains(&"echo".to_string()));
        // NUL truncates like `sourceCommandText`.
        assert!(buffer.exists("echo\0trailing"));
        // Wide characters never match a source-byte name.
        assert!(!buffer.exists("ec\u{100}ho"));
    }

    #[test]
    fn forward_to_server_hook() {
        let mut buffer = CommandBuffer::new(8192);
        let invocation = CommandInvocation {
            dialect: "q3".to_string(),
            argv: vec!["cmd".to_string(), "quit".to_string()],
            args_text: "quit".to_string(),
            raw: "cmd quit".to_string(),
        };
        assert_eq!(buffer.forward_to_server(&invocation).unwrap(), None);
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let capture = seen.clone();
        buffer.set_forward_to_server(Some(Box::new(move |inv: &CommandInvocation| {
            capture.borrow_mut().push(inv.argv.join(" "));
            Ok(())
        })));
        assert_eq!(
            buffer.forward_to_server(&invocation).unwrap(),
            Some("cmd".to_string())
        );
        assert_eq!(*seen.borrow(), vec!["cmd quit"]);
    }

    #[test]
    fn execute_batch_counts_and_limits() {
        let mut buffer = CommandBuffer::with_limits(8192, 1024, CommandDialect::Q3);
        buffer.register("echo", Box::new(|_| Ok(())));
        buffer.register("quit", Box::new(|_| Ok(())));
        // `;` and newline separators both split; quotes protect `;`.
        assert_eq!(buffer.execute_batch("echo hi; quit").unwrap(), 2);
        assert_eq!(buffer.execute_batch("echo \"a;b\"\nquit").unwrap(), 2);
        assert_eq!(buffer.execute_batch(";; \n ").unwrap(), 0);
        // Buffer cap (`value.length >= maxBufferLength`).
        let tight = CommandBuffer::with_limits(8, 1024, CommandDialect::Q3);
        assert!(tight.execute_batch("012345678").is_err());
        // Line cap.
        let short_line = CommandBuffer::with_limits(8192, 4, CommandDialect::Q3);
        assert!(short_line.execute_batch("abcd").is_err());
        // Unknown commands surface (callers forward them explicitly).
        assert!(buffer.execute_batch("missing").is_err());
        // Cancellation stops before the next dispatch.
        let cancelled = std::sync::atomic::AtomicBool::new(true);
        assert!(buffer
            .execute_batch_with_cancel("echo hi", Some(&cancelled))
            .is_err());
        // 128-command budget.
        let many = (0..129).map(|_| "echo").collect::<Vec<_>>().join(";");
        assert!(buffer.execute_batch(&many).is_err());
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

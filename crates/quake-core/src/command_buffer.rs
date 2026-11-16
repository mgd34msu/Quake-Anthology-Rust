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
/// `CommandDocumentation` in `src/core/commands/documentation.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct CommandDocumentation {
    pub summary: String,
    pub usage: String,
    pub examples: Vec<String>,
}

/// One pending text chunk (`TextChunk` in `src/core/commands/index.ts`).
#[derive(Clone, Debug)]
struct PendingText {
    text: String,
    dialect: CommandDialect,
}

/// Builtin command kinds installed by `registerBuiltins` in
/// `src/core/commands/index.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BuiltinKind {
    Wait,
    Echo,
    Cmd,
    Exec,
    Alias,
    Stuffcmds,
    Set,
    Cmdlist,
    Cvarlist,
    Inc,
    Dec,
    Resetall,
    Vstr,
    Seta,
    Setu,
    Sets,
    Serverinfo,
    Localinfo,
    Toggle,
    Reset,
    CvarRestart,
}

pub struct CommandBuffer {
    handlers: HashMap<String, CommandHandler>,
    engine: std::collections::HashSet<String>,
    forward_to_server: Option<CommandHandler>,
    aliases: std::cell::RefCell<HashMap<String, String>>,
    pub max_buffer_length: usize,
    pub max_command_length: usize,
    pub dialect: CommandDialect,
    pending: std::cell::RefCell<std::collections::VecDeque<PendingText>>,
    deferred: std::cell::RefCell<std::collections::VecDeque<PendingText>>,
    wait_frames: std::cell::RefCell<i32>,
    wait_dialect: std::cell::RefCell<Option<CommandDialect>>,
    output: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
    builtins: HashMap<String, BuiltinKind>,
    builtin_cvars:
        std::cell::RefCell<Option<std::rc::Rc<std::cell::RefCell<crate::cvars::CvarRegistry>>>>,
    script_reader: std::cell::RefCell<
        Option<std::rc::Rc<dyn Fn(&str) -> Option<String>>>,
    >,
    command_line: Vec<String>,
    documents: HashMap<String, CommandDocumentation>,
    program_revision: std::cell::Cell<u64>,
    alias_count: std::cell::Cell<u32>,
    local_form: std::cell::RefCell<Option<std::rc::Rc<dyn Fn(&LocalForm)>>>,
}

impl CommandBuffer {
    pub fn new(max_buffer_length: usize) -> Self {
        Self {
            handlers: HashMap::new(),
            engine: std::collections::HashSet::new(),
            forward_to_server: None,
            aliases: std::cell::RefCell::new(HashMap::new()),
            max_buffer_length,
            max_command_length: 1024,
            dialect: CommandDialect::Q3,
            pending: std::cell::RefCell::new(std::collections::VecDeque::new()),
            deferred: std::cell::RefCell::new(std::collections::VecDeque::new()),
            wait_frames: std::cell::RefCell::new(0),
            wait_dialect: std::cell::RefCell::new(None),
            output: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
            builtins: HashMap::new(),
            builtin_cvars: std::cell::RefCell::new(None),
            script_reader: std::cell::RefCell::new(None),
            command_line: Vec::new(),
            documents: HashMap::new(),
            program_revision: std::cell::Cell::new(0),
            alias_count: std::cell::Cell::new(0),
            local_form: std::cell::RefCell::new(None),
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
            aliases: std::cell::RefCell::new(HashMap::new()),
            max_buffer_length,
            max_command_length,
            dialect,
            pending: std::cell::RefCell::new(std::collections::VecDeque::new()),
            deferred: std::cell::RefCell::new(std::collections::VecDeque::new()),
            wait_frames: std::cell::RefCell::new(0),
            wait_dialect: std::cell::RefCell::new(None),
            output: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
            builtins: HashMap::new(),
            builtin_cvars: std::cell::RefCell::new(None),
            script_reader: std::cell::RefCell::new(None),
            command_line: Vec::new(),
            documents: HashMap::new(),
            program_revision: std::cell::Cell::new(0),
            alias_count: std::cell::Cell::new(0),
            local_form: std::cell::RefCell::new(None),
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
    /// Installs the `localForm` hook (`CommandBufferOptions.localForm`): told of
    /// `bind -local`, `unbind -local` and `set -local` after the flag is removed.
    pub fn set_local_form_handler(
        &self,
        handler: Option<std::rc::Rc<dyn Fn(&LocalForm)>>,
    ) {
        *self.local_form.borrow_mut() = handler;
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
        self.aliases.borrow_mut().insert(name, value);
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
    /// `exists` including installed builtins (TS registers builtins into
    /// the same registry as world handlers).
    pub fn exists_including_builtins(&self, name: &str) -> bool {
        self.exists(name) || self.builtins.contains_key(name)
    }

    /// `unregister` in `src/core/commands/index.ts`.
    pub fn unregister(&mut self, name: &str) -> bool {
        let normalized = name.split('\0').next().unwrap_or("");
        let removed_handler = self.handlers.remove(normalized).is_some();
        let removed_builtin = self.builtins.remove(normalized).is_some();
        let removed_engine = self.engine.remove(normalized);
        removed_handler || removed_builtin || removed_engine
    }

    /// `commandDocumentation` in `src/core/commands/index.ts`.
    pub fn command_documentation(&self, name: &str) -> Option<CommandDocumentation> {
        self.documents.get(name).cloned()
    }

    /// `register` with documentation (`register` in
    /// `src/core/commands/index.ts`).
    pub fn register_documented(
        &mut self,
        name: &str,
        handler: CommandHandler,
        documentation: Option<CommandDocumentation>,
    ) -> bool {
        if self.exists_including_builtins(name) {
            return false;
        }
        self.handlers.insert(name.to_string(), handler);
        if let Some(documentation) = documentation {
            self.documents.insert(name.to_string(), documentation);
        }
        true
    }

    /// `aliasNames` in `src/core/commands/index.ts` (Q3 uses `vstr`).
    pub fn alias_names(&self) -> Vec<String> {
        if self.dialect == CommandDialect::Q3 {
            Vec::new()
        } else {
            let mut names: Vec<String> = self.aliases.borrow().keys().cloned().collect();
            names.sort();
            names
        }
    }

    /// `defineAlias` in `src/core/commands/index.ts`.
    pub fn define_alias(&mut self, name: &str, text: &str) -> bool {
        if self.dialect == CommandDialect::Q3 {
            panic!("Quake III uses vstr instead of console aliases");
        }
        if name.len() >= 32 {
            self.print_line("Alias name is too long\n");
            return false;
        }
        self.aliases.borrow_mut().insert(name.to_string(), text.to_string());
        true
    }

    /// `aliasValue` in `src/core/commands/index.ts`.
    pub fn alias_value(&self, name: &str) -> Option<String> {
        self.aliases.borrow().get(name).cloned()
    }

    /// `complete` in `src/core/commands/index.ts`.
    pub fn complete(&self, partial: &str) -> Option<String> {
        if partial.is_empty() {
            return None;
        }
        let mut names = self.registered_names();
        names.extend(self.alias_names());
        if self.dialect != CommandDialect::Q1Netquake {
            if let Some(exact) = names.iter().find(|name| **name == partial) {
                return Some(exact.clone());
            }
        }
        names
            .iter()
            .find(|name| name.starts_with(partial))
            .cloned()
    }

    /// Buffer print sink (`bindOutput` in `src/core/commands/index.ts`):
    /// hosts drain the accumulated lines with `take_output`.
    pub fn print_line(&self, text: &str) {
        self.output.borrow_mut().push(text.to_string());
    }

    pub fn take_output(&self) -> Vec<String> {
        std::mem::take(&mut *self.output.borrow_mut())
    }

    /// `programRevision` in `src/core/commands/index.ts`.
    pub fn program_revision(&self) -> u64 {
        self.program_revision.get()
    }

    fn bump_revision(&self) {
        self.program_revision
            .set(self.program_revision.get() + 1);
    }

    pub fn dispatch(&self, argv: &[String]) -> Result<Option<String>, String> {
        if argv.is_empty() {
            return Ok(None);
        }
        let name = &argv[0];
        if let Some(alias) = self.aliases.borrow().get(name).cloned() {
            return Ok(Some(alias));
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
        } else if let Some(kind) = self.builtins.get(name) {
            let kind = *kind;
            self.run_builtin(kind, argv)?;
            Ok(Some(name.clone()))
        } else {
            Err(format!("Unknown command: {name}"))
        }
    }
    /// Resolve `name` via alias chain (single step like TS dispatch).
    pub fn resolve_alias(&self, name: &str) -> Option<String> {
        self.aliases.borrow().get(name).cloned()
    }

    /// `fallback` in `src/core/commands/index.ts`: unknown names fall
    /// through to cvar lookup (print/set), then Q3/Q2 forwarding,
    /// then Q1 unknown printing (gated by `cl_warncmd`/`developer`
    /// for QuakeWorld). The plain [`CommandBuffer::dispatch`] keeps
    /// its error contract for host-driven routing; call
    /// [`CommandBuffer::dispatch_with_fallback`] for TS semantics.
    pub fn fallback(&self, argv: &[String]) -> Result<Option<String>, String> {
        if argv.is_empty() {
            return Ok(None);
        }
        let name = &argv[0];
        if let Some(cvars) = self.builtin_cvars() {
            let variable_opt = cvars.borrow().find(name);
            if let Some(variable) = variable_opt {
                let value = argv.get(1);
                if value.is_none() {
                    if self.dialect == CommandDialect::Q3 {
                        self.print_line(&format!(
                            "\"{}\" is:\"{}\" default:\"{}\" \n",
                            variable.name, variable.value, variable.reset_value
                        ));
                        if let Some(latched) = &variable.latched_value {
                            self.print_line(&format!("latched: \"{}\"\n", latched));
                        }
                    } else {
                        self.print_line(&format!("\"{}\" is \"{}\"\n", variable.name, variable.value));
                    }
                    return Ok(Some(name.clone()));
                } else {
                    let target = variable.name.clone();
                    let new_value = value.unwrap().clone();
                    cvars.borrow_mut().set(&target, &new_value);
                    return Ok(Some(name.clone()));
                }
            }
        }
        // Q3/Q2 forward unknown commands to the server host.
        if matches!(
            self.dialect,
            CommandDialect::Q3 | CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
        ) {
            let invocation = CommandInvocation {
                dialect: dialect_name(self.dialect).to_string(),
                argv: argv.to_vec(),
                args_text: argv[1..].join(" "),
                raw: argv.join(" "),
            };
            self.forward_to_server(&invocation)?;
            return Ok(Some(name.clone()));
        }
        // Q1 unknown handling (QuakeWorld gated by cl_warncmd/developer).
        let should_print = match self.dialect {
            CommandDialect::Q1Quakeworld => {
                if let Some(cvars) = self.builtin_cvars() {
                    let borrowed = cvars.borrow();
                    let warn = borrowed
                        .find("cl_warncmd")
                        .map(|variable| variable.numeric_value != 0.0)
                        .unwrap_or(false);
                    let dev = borrowed
                        .find("developer")
                        .map(|variable| variable.numeric_value != 0.0)
                        .unwrap_or(false);
                    warn || dev
                } else {
                    true
                }
            }
            _ => true,
        };
        if should_print {
            self.print_line(&format!("Unknown command \"{}\"\n", name));
        }
        Ok(Some(name.clone()))
    }

    /// TS `dispatch` fallback wrapper: tries [`CommandBuffer::dispatch`]
    /// and, on unknown, runs [`CommandBuffer::fallback`].
    pub fn dispatch_with_fallback(
        &self,
        argv: &[String],
    ) -> Result<Option<String>, String> {
        match self.dispatch(argv) {
            Ok(result) => Ok(result),
            Err(_) => self.fallback(argv),
        }
    }

    /// Expands Q2 macros for one raw line (`expandCommandMacros` with
    /// Private filtering): Private cvars expand to empty.
    pub fn expand_q2_macros(&self, raw: &str) -> Option<String> {
        if !matches!(
            self.dialect,
            CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
        ) {
            return Some(raw.to_string());
        }
        let cvars = self.builtin_cvars();
        let mut printed: Vec<String> = Vec::new();
        let expanded = crate::command_text::expand_command_macros(
            raw,
            |name: &str| {
                if let Some(cvars) = &cvars {
                    let borrowed = cvars.borrow();
                    if let Some(variable) = borrowed.find(name) {
                        if (variable.flags & (crate::cvars::Q2CvarFlag::Private as u32)) != 0 {
                            return String::new();
                        }
                        return variable.value.clone();
                    }
                }
                String::new()
            },
            &mut |line: String| printed.push(line),
            crate::command_text::CommandTextMode::Source,
        );
        for line in printed {
            self.print_line(&line);
        }
        expanded
    }

    /// Raw-line dispatch (`dispatch(raw, ...)` in TS): Q2 macro
    /// expansion, tokenization, `-local` stripping with the
    /// `localForm` hook, then [`CommandBuffer::dispatch_with_fallback`].
    /// Returns `None` for an empty command.
    pub fn dispatch_line(&self, raw: &str) -> Result<Option<String>, String> {
        let expanded_owned;
        let raw_expanded: &str = if matches!(
            self.dialect,
            CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
        ) {
            expanded_owned = self
                .expand_q2_macros(raw)
                .unwrap_or_else(|| raw.to_string());
            &expanded_owned
        } else {
            raw
        };
        let source = split_at_nul(raw_expanded);
        let tokens = crate::command_text::tokenize_command(
            source,
            self.dialect,
            crate::command_text::CommandTextMode::Source,
        );
        if tokens.argv.is_empty() {
            return Ok(None);
        }
        let mut argv = tokens.argv.clone();
        if is_local_command(&argv) {
            if let Some(form) = parse_local_form(&argv) {
                if let Some(handler) = self.local_form.borrow().clone() {
                    handler(&form);
                }
                argv = strip_local_flag(&tokens.argv);
            }
        }
        if argv.is_empty() {
            return Ok(None);
        }
        self.dispatch_with_fallback(&argv)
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

    /// `append` in `src/core/commands/index.ts`: queue text at the tail.
    pub fn append(&self, text: &str) {
        let value = split_at_nul(text).to_string();
        if self.pending_text().len() + value.len() >= self.max_buffer_length {
            self.print_line("Cbuf_AddText: overflow\n");
            return;
        }
        if !value.is_empty() {
            self.pending.borrow_mut().push_back(PendingText {
                text: value,
                dialect: self.dialect,
            });
            self.bump_revision();
        }
    }

    /// `insert` in `src/core/commands/index.ts`: queue text at the head.
    pub fn insert(&self, text: &str) {
        let body = split_at_nul(text).to_string();
        let value = if matches!(
            self.dialect,
            CommandDialect::Q1Quakeworld | CommandDialect::Q3
        ) {
            format!("{body}\n")
        } else {
            body
        };
        if self.dialect == CommandDialect::Q3 {
            if self.pending_text().len() + value.len() > self.max_buffer_length {
                self.print_line("Cbuf_InsertText overflowed\n");
                return;
            }
        } else if value.len() >= self.max_buffer_length {
            self.print_line("Cbuf_AddText: overflow\n");
            return;
        } else if self.pending_text().len() + value.len() > self.max_buffer_length {
            self.print_line("Cbuf_InsertText overflowed\n");
            return;
        }
        if !value.is_empty() {
            self.pending.borrow_mut().push_front(PendingText {
                text: value,
                dialect: self.dialect,
            });
            self.bump_revision();
        }
    }

    /// `pendingText` in `src/core/commands/index.ts`.
    pub fn pending_text(&self) -> String {
        self.pending
            .borrow()
            .iter()
            .map(|chunk| chunk.text.clone())
            .collect::<Vec<_>>()
            .concat()
    }

    /// `deferredText` in `src/core/commands/index.ts`.
    pub fn deferred_text(&self) -> String {
        self.deferred
            .borrow()
            .iter()
            .map(|chunk| chunk.text.clone())
            .collect::<Vec<_>>()
            .concat()
    }

    /// `hasPendingCommands` in `src/core/commands/index.ts`.
    pub fn has_pending_commands(&self) -> bool {
        !self.pending.borrow().is_empty()
    }

    /// `copyToDefer` in `src/core/commands/index.ts` (Q2 only).
    pub fn copy_to_defer(&self) -> Result<(), String> {
        if !matches!(
            self.dialect,
            CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
        ) {
            return Err("Deferred command buffers belong to Quake II".to_string());
        }
        let mut pending = self.pending.borrow_mut();
        let mut deferred = self.deferred.borrow_mut();
        *deferred = std::mem::take(&mut *pending);
        self.bump_revision();
        Ok(())
    }

    /// `insertFromDefer` in `src/core/commands/index.ts` (Q2 only).
    pub fn insert_from_defer(&self) -> Result<(), String> {
        if !matches!(
            self.dialect,
            CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
        ) {
            return Err("Deferred command buffers belong to Quake II".to_string());
        }
        if self.pending_text().len() + self.deferred_text().len() > self.max_buffer_length {
            self.print_line("Cbuf_InsertText overflowed\n");
            return Ok(());
        }
        let mut pending = self.pending.borrow_mut();
        let mut deferred = self.deferred.borrow_mut();
        for chunk in deferred.drain(..) {
            pending.push_front(chunk);
        }
        self.bump_revision();
        Ok(())
    }

    /// One program frame (`advanceProgramFrame` in
    /// `src/core/commands/index.ts`): deferred work becomes pending,
    /// then a bounded drain runs until the buffer or the wait ends.
    pub fn advance_program_frame(&self) -> Result<usize, String> {
        if !self.deferred.borrow().is_empty() {
            self.insert_from_defer()?;
        }
        if self.pending.borrow().is_empty() && *self.wait_frames.borrow() != 0 {
            self.bump_revision();
            *self.wait_frames.borrow_mut() -= 1;
            return Ok(0);
        }
        self.execute_pending()
    }

    /// `execute` in `src/core/commands/index.ts`: drains pending lines,
    /// expanding aliases and honoring `wait` frames. Unknown commands
    /// surface the dispatch error.
    pub fn execute_pending(&self) -> Result<usize, String> {
        let mut executed = 0usize;
        let mut budget = 65536usize;
        self.alias_count.set(0);
        loop {
            // Q3 `wait` decrements once per drain at the line boundary.
            if *self.wait_dialect.borrow() == Some(CommandDialect::Q3)
                && *self.wait_frames.borrow() != 0
            {
                self.bump_revision();
                *self.wait_frames.borrow_mut() -= 1;
                break;
            }
            let Some(chunk) = self.pending.borrow().front().cloned() else {
                break;
            };
            let buffer = chunk.text.clone();
            let mut offset = crate::command_text::command_separator_offset(&buffer, chunk.dialect);
            if offset >= self.max_command_length {
                if chunk.dialect != CommandDialect::Q3 {
                    self.print_line("Command line overflows the line buffer; line discarded\n");
                    let consumed = if offset >= buffer.len() {
                        offset
                    } else {
                        offset + 1
                    };
                    self.consume_pending(consumed);
                    continue;
                }
                offset = self.max_command_length - 1;
            }
            let line = buffer[..offset].to_string();
            let consumed = if offset >= buffer.len() {
                offset
            } else {
                offset + 1
            };
            self.consume_pending(consumed);
            let tokens = crate::command_text::tokenize_command(
                &line,
                chunk.dialect,
                crate::command_text::CommandTextMode::Source,
            );
            if tokens.argv.is_empty() {
                continue;
            }
            // Q3 never expands aliases (`vstr` instead).
            let alias = if chunk.dialect == CommandDialect::Q3 {
                None
            } else {
                self.aliases.borrow().get(&tokens.argv[0]).cloned()
            };
            if let Some(alias) = alias {
                if chunk.dialect == CommandDialect::Q2Classic
                    || chunk.dialect == CommandDialect::Q2Rerelease
                {
                    let count = self.alias_count.get() + 1;
                    self.alias_count.set(count);
                    if count == 16 {
                        self.print_line("ALIAS_LOOP_COUNT\n");
                        executed += 1;
                        continue;
                    }
                }
                self.insert_at_head(&alias, chunk.dialect);
                executed += 1;
                if budget == 0 {
                    self.print_line(
                        "Command buffer exceeded its dispatch budget; pending commands discarded\n",
                    );
                    self.pending.borrow_mut().clear();
                    break;
                }
                budget -= 1;
                continue;
            }
            self.dispatch(&tokens.argv)?;
            executed += 1;
            if budget == 0 {
                self.print_line(
                    "Command buffer exceeded its dispatch budget; pending commands discarded\n",
                );
                self.pending.borrow_mut().clear();
                break;
            }
            budget -= 1;
            if *self.wait_dialect.borrow() != Some(CommandDialect::Q3)
                && *self.wait_frames.borrow() != 0
            {
                self.bump_revision();
                *self.wait_frames.borrow_mut() = 0;
                break;
            }
        }
        Ok(executed)
    }

    fn consume_pending(&self, count: usize) {
        if count == 0 {
            return;
        }
        self.bump_revision();
        let mut remaining = count;
        let mut pending = self.pending.borrow_mut();
        while remaining > 0 {
            let Some(chunk) = pending.front().cloned() else {
                return;
            };
            if chunk.text.len() > remaining {
                pending[0].text = chunk.text[remaining..].to_string();
                return;
            }
            pending.pop_front();
            remaining -= chunk.text.len();
        }
    }

    fn insert_at_head(&self, text: &str, dialect: CommandDialect) {
        self.pending.borrow_mut().push_front(PendingText {
            text: text.to_string(),
            dialect,
        });
        self.bump_revision();
    }

    /// `executeNow` in `src/core/commands/index.ts`: empty text drains
    /// pending work; otherwise one command dispatches immediately, with
    /// alias expansion like TS `dispatch`.
    pub fn execute_now(&self, text: &str) -> Result<usize, String> {
        let value = split_at_nul(text);
        if value.is_empty() {
            self.execute_pending()
        } else {
            let tokens = crate::command_text::tokenize_command(
                value,
                self.dialect,
                crate::command_text::CommandTextMode::Source,
            );
            if tokens.argv.is_empty() {
                Ok(0)
            } else if self.dialect != CommandDialect::Q3
                && self.aliases.borrow().get(&tokens.argv[0]).is_some()
            {
                let alias = self.aliases.borrow().get(&tokens.argv[0]).cloned().unwrap();
                self.insert_at_head(&alias, self.dialect);
                self.execute_pending()
            } else {
                self.dispatch(&tokens.argv)?;
                Ok(1)
            }
        }
    }

    /// `hasPreparationPrefix`-style completion state: queue, deferred
    /// and wait all drained (`preparationComplete` in TS).
    pub fn preparation_complete(&self) -> bool {
        self.pending.borrow().is_empty()
            && self.deferred.borrow().is_empty()
            && *self.wait_frames.borrow() == 0
    }

    /// Installs the TS `readScript` host seam (`CommandBufferOptions.readScript`).
    pub fn set_script_reader(
        &self,
        reader: Option<std::rc::Rc<dyn Fn(&str) -> Option<String>>>,
    ) {
        *self.script_reader.borrow_mut() = reader;
    }

    pub fn set_command_line(&mut self, args: Vec<String>) {
        self.command_line = args;
    }

    /// `registerBuiltins` in `src/core/commands/index.ts`: installs the
    /// source command set for this buffer's dialect. The cvar registry
    /// (`options.cvars`) is attached for the `set`-family builtins;
    /// `None` leaves them registered but unable to resolve variables.
    pub fn install_builtins(
        &mut self,
        cvars: Option<std::rc::Rc<std::cell::RefCell<crate::cvars::CvarRegistry>>>,
    ) {
        *self.builtin_cvars.borrow_mut() = cvars;
        let dialect = self.dialect;
        let mut names: Vec<(&str, BuiltinKind)> = vec![
            ("wait", BuiltinKind::Wait),
            ("echo", BuiltinKind::Echo),
            ("cmd", BuiltinKind::Cmd),
            ("exec", BuiltinKind::Exec),
            ("set", BuiltinKind::Set),
            ("cmdlist", BuiltinKind::Cmdlist),
            ("cvarlist", BuiltinKind::Cvarlist),
            ("vstr", BuiltinKind::Vstr),
            ("inc", BuiltinKind::Inc),
            ("dec", BuiltinKind::Dec),
            ("resetall", BuiltinKind::Resetall),
            ("seta", BuiltinKind::Seta),
            ("setu", BuiltinKind::Setu),
            ("sets", BuiltinKind::Sets),
            ("toggle", BuiltinKind::Toggle),
            ("reset", BuiltinKind::Reset),
        ];
        if dialect != CommandDialect::Q3 {
            names.push(("alias", BuiltinKind::Alias));
        }
        if matches!(
            dialect,
            CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
        ) {
            names.push(("stuffcmds", BuiltinKind::Stuffcmds));
        }
        if dialect == CommandDialect::Q3 {
            names.push(("cvar_restart", BuiltinKind::CvarRestart));
        }
        if dialect == CommandDialect::Q1Quakeworld {
            names.push(("serverinfo", BuiltinKind::Serverinfo));
            names.push(("localinfo", BuiltinKind::Localinfo));
        }
        for (name, kind) in names {
            if !self.exists_including_builtins(name) {
                self.builtins.insert(name.to_string(), kind);
            }
        }
        self.documents.entry("echo".to_string()).or_insert(CommandDocumentation {
            summary: "Print text to the console.".to_string(),
            usage: "echo <text>".to_string(),
            examples: vec!["echo hello".to_string()],
        });
        self.documents.entry("set".to_string()).or_insert(CommandDocumentation {
            summary: "Set a console variable.".to_string(),
            usage: "set <variable> <value>".to_string(),
            examples: vec!["set name \"Player\"".to_string()],
        });
        self.documents.entry("cmdlist".to_string()).or_insert(CommandDocumentation {
            summary: "List registered console commands.".to_string(),
            usage: "cmdlist".to_string(),
            examples: vec!["cmdlist".to_string()],
        });
        self.documents.entry("cvarlist".to_string()).or_insert(CommandDocumentation {
            summary: "List visible console variables and their current values.".to_string(),
            usage: "cvarlist".to_string(),
            examples: vec!["cvarlist".to_string()],
        });
        self.documents.entry("vstr".to_string()).or_insert(CommandDocumentation {
            summary: "Execute the invoking owner's variable as commands in this command buffer.".to_string(),
            usage: "vstr <variablename>".to_string(),
            examples: vec!["vstr nextmap".to_string()],
        });
    }

    fn run_builtin(&self, kind: BuiltinKind, argv: &[String]) -> Result<(), String> {
        match kind {
            BuiltinKind::Wait => {
                self.bump_revision();
                *self.wait_dialect.borrow_mut() = Some(self.dialect);
                *self.wait_frames.borrow_mut() = if self.dialect == CommandDialect::Q3
                    && argv.len() == 2
                {
                    crate::numeric::native_atoi(&argv[1])
                } else {
                    1
                };
                Ok(())
            }
            BuiltinKind::Echo => {
                let args = &argv[1..];
                let line = format!("{}{}", args.join(" "), if args.is_empty() { "" } else { " " });
                self.print_line(&format!("{line}\n"));
                Ok(())
            }
            BuiltinKind::Cmd => {
                let invocation = CommandInvocation {
                    dialect: dialect_name(self.dialect).to_string(),
                    argv: argv.to_vec(),
                    args_text: argv[1..].join(" "),
                    raw: argv.join(" "),
                };
                self.forward_to_server(&invocation)?;
                Ok(())
            }
            BuiltinKind::Exec => {
                if argv.len() != 2 {
                    self.print_line("exec <filename> : execute a script file\n");
                    return Ok(());
                }
                let requested = argv[1].clone();
                let filename = if self.dialect == CommandDialect::Q3
                    && !requested
                        .rsplit('/')
                        .next()
                        .unwrap_or("")
                        .contains('.')
                {
                    format!("{requested}.cfg")
                } else {
                    requested
                };
                let reader = self.script_reader.borrow().clone();
                let file = reader.and_then(|reader| reader(&filename));
                match file {
                    None => self.print_line(&format!("couldn't exec {filename}\n")),
                    Some(text) => {
                        self.print_line(&format!("execing {filename}\n"));
                        let mut body = text;
                        if matches!(
                            self.dialect,
                            CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
                        ) && !body.ends_with('\n')
                        {
                            body.push('\n');
                        }
                        self.insert(&body);
                    }
                }
                Ok(())
            }
            BuiltinKind::Alias => {
                if let Some(name) = argv.get(1) {
                    let args = &argv[2..];
                    let mut text = args.join(" ");
                    if matches!(
                        self.dialect,
                        CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
                    ) && !args.is_empty()
                    {
                        text.push(' ');
                    }
                    text.push('\n');
                    if text.len() >= 1024 {
                        return Err("Alias body overflows source cmd[1024]".to_string());
                    }
                    self.define_alias_interior(&name.clone(), &text);
                    Ok(())
                } else {
                    self.print_line("Current alias commands:\n");
                    let listing: Vec<(String, String)> = {
                        let aliases = self.aliases.borrow();
                        let mut names: Vec<String> = aliases.keys().cloned().collect();
                        names.sort();
                        names
                            .into_iter()
                            .map(|name| {
                                let value = aliases.get(&name).cloned().unwrap_or_default();
                                (name, value)
                            })
                            .collect()
                    };
                    for (name, value) in listing {
                        self.print_line(&format!("{name} : {value}
"));
                    }
                    Ok(())
                }
            }
            BuiltinKind::Stuffcmds => {
                if self.dialect == CommandDialect::Q1Netquake && argv.len() != 1 {
                    self.print_line("stuffcmds : execute command line parameters\n");
                    return Ok(());
                }
                let text = self.command_line.get(1..).unwrap_or(&[]).join(" ");
                let mut script = String::new();
                let mut offset = 0usize;
                let bytes: Vec<char> = text.chars().collect();
                while offset < bytes.len() {
                    if bytes[offset] != '+' {
                        offset += 1;
                        continue;
                    }
                    offset += 1;
                    let start = offset;
                    while offset < bytes.len() && bytes[offset] != '+' && bytes[offset] != '-' {
                        offset += 1;
                    }
                    script.extend(&bytes[start..offset]);
                    script.push('\n');
                }
                if !script.is_empty() {
                    self.insert(&script);
                }
                Ok(())
            }
            BuiltinKind::Set => self.builtin_set(argv, 0),
            BuiltinKind::Seta => self.builtin_set_flagged(argv, 1),
            BuiltinKind::Setu => self.builtin_set_flagged(argv, 2),
            BuiltinKind::Sets => self.builtin_set_flagged(argv, 4),
            BuiltinKind::Cmdlist => {
                let pattern = if self.dialect == CommandDialect::Q3 {
                    argv.get(1)
                } else {
                    None
                };
                let names = self.registered_names();
                let mut count = 0usize;
                for name in names {
                    if let Some(pattern) = pattern {
                        if !crate::command_text::source_filter(pattern, &name, false) {
                            continue;
                        }
                    }
                    self.print_line(&format!("{name}\n"));
                    count += 1;
                }
                self.print_line(&format!("{count} commands\n"));
                Ok(())
            }
            BuiltinKind::Cvarlist => self.builtin_cvarlist(argv),
            BuiltinKind::Inc => self.builtin_inc_dec(argv, false),
            BuiltinKind::Dec => self.builtin_inc_dec(argv, true),
            BuiltinKind::Resetall => {
                let Some(cvars) = self.builtin_cvars() else {
                    return Ok(());
                };
                let snapshots = cvars.borrow().snapshots(0);
                for read in snapshots {
                    let canonical = read.name.clone();
                    {
                        let borrowed = cvars.borrow();
                        if borrowed.canonical_name(&canonical) != canonical {
                            continue;
                        }
                    }
                    cvars.borrow_mut().reset_console(&canonical, true);
                }
                Ok(())
            }
            BuiltinKind::Vstr => {
                if argv.len() != 2 {
                    self.print_line("vstr <variablename> : execute a variable command\n");
                    return Ok(());
                }
                let value = self
                    .builtin_cvars()
                    .and_then(|cvars| cvars.borrow().find(&argv[1]).map(|read| read.value))
                    .unwrap_or_default();
                self.insert(&format!("{value}\n"));
                Ok(())
            }
            BuiltinKind::Toggle => self.builtin_toggle(argv),
            BuiltinKind::Reset => {
                if argv.len() < 2
                    || (self.dialect == CommandDialect::Q3 && argv.len() != 2)
                {
                    self.print_line("reset <variable> : reset a cvar\n");
                    return Ok(());
                }
                if let Some(cvars) = self.builtin_cvars() {
                    cvars.borrow_mut().reset_console(&argv[1], false);
                }
                Ok(())
            }
            BuiltinKind::CvarRestart => {
                if let Some(cvars) = self.builtin_cvars() {
                    let _ = cvars.borrow_mut().reset_all();
                }
                Ok(())
            }
            BuiltinKind::Serverinfo | BuiltinKind::Localinfo => {
                self.builtin_info_command(argv, kind == BuiltinKind::Localinfo)
            }
        }
    }

    /// `defineAlias` from dispatch time (`-local` alias creation
    /// happens inside `alias` builtin execution).
    fn define_alias_interior(&self, name: &str, text: &str) {
        if name.len() >= 32 {
            self.print_line("Alias name is too long\n");
            return;
        }
        self.aliases.borrow_mut().insert(name.to_string(), text.to_string());
    }

    fn builtin_cvars(
        &self,
    ) -> Option<std::rc::Rc<std::cell::RefCell<crate::cvars::CvarRegistry>>> {
        self.builtin_cvars.borrow().clone()
    }

    fn builtin_set(&self, argv: &[String], flags: u32) -> Result<(), String> {
        let Some(name) = argv.get(1) else {
            self.print_line("set <variable> <value>\n");
            return Ok(());
        };
        if argv.len() < 3
            || (matches!(
                self.dialect,
                CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
            ) && argv.len() > 4)
            || (flags != 0 && argv.len() != 3)
        {
            self.print_line("set <variable> <value>\n");
            return Ok(());
        }
        let Some(cvars) = self.builtin_cvars() else {
            return Ok(());
        };
        if matches!(
            self.dialect,
            CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
        ) && argv.len() == 4
        {
            let requested = &argv[3];
            if requested != "u" && requested != "s" {
                self.print_line("flags can only be 'u' or 's'\n");
                return Ok(());
            }
            cvars.borrow_mut().full_set(
                name,
                &argv[2],
                if requested == "u" {
                    crate::cvars::CvarFlag::UserInfo.as_u32()
                } else {
                    crate::cvars::CvarFlag::ServerInfo.as_u32()
                },
            );
            return Ok(());
        }
        let mut combined = argv[2].clone();
        if self.dialect == CommandDialect::Q3 {
            combined = String::new();
            let mut length = 0usize;
            for index in 2..argv.len() {
                let argument = &argv[index];
                let source_length = argument.len().saturating_sub(1);
                if length + source_length >= 1022 {
                    break;
                }
                combined.push_str(argument);
                if index != argv.len() - 1 {
                    combined.push(' ');
                }
                if combined.len() >= 1024 {
                    return Err("Cvar_Set overflows source combined buffer".to_string());
                }
                length += source_length;
            }
        }
        if cvars.borrow_mut().set(name, &combined).is_some() {
            cvars.borrow_mut().add_flags(name, flags);
        }
        Ok(())
    }

    fn builtin_set_flagged(&self, argv: &[String], flag: u32) -> Result<(), String> {
        let Some(variable) = argv.get(1) else {
            let label = argv[0].clone();
            self.print_line(&format!("Usage: {label} <variable> <value>\n"));
            return Ok(());
        };
        if argv.len() < 3 || (self.dialect == CommandDialect::Q3 && argv.len() != 3) {
            let label = argv[0].clone();
            self.print_line(&format!("Usage: {label} <variable> <value>\n"));
            return Ok(());
        }
        let Some(cvars) = self.builtin_cvars() else {
            return Ok(());
        };
        if cvars.borrow().dialect == CommandDialect::Q3 {
            return self.builtin_set_flagged_q3(argv, flag);
        }
        let kind = argv[0].as_str();
        let kind = match kind {
            "seta" => "archive",
            "setu" => "userinfo",
            _ => "serverinfo",
        };
        self.set_command_flags_dispatch(cvars, variable, &argv[2..].join(" "), kind);
        Ok(())
    }

    fn builtin_set_flagged_q3(&self, argv: &[String], flag: u32) -> Result<(), String> {
        let Some(name) = argv.get(1) else {
            self.print_line("set <variable> <value>\n");
            return Ok(());
        };
        let Some(cvars) = self.builtin_cvars() else {
            return Ok(());
        };
        if cvars.borrow_mut().set(name, &argv[2]).is_some() {
            cvars.borrow_mut().add_flags(name, flag);
        }
        Ok(())
    }

    fn set_command_flags_dispatch(
        &self,
        cvars: std::rc::Rc<std::cell::RefCell<crate::cvars::CvarRegistry>>,
        name: &str,
        value: &str,
        kind: &str,
    ) {
        cvars.borrow_mut().set_command_flags(name, value, kind);
    }

    fn builtin_cvarlist(&self, argv: &[String]) -> Result<(), String> {
        let Some(cvars) = self.builtin_cvars() else {
            self.print_line("0 cvars\n");
            return Ok(());
        };
        let pattern = if self.dialect == CommandDialect::Q3 {
            argv.get(1)
        } else {
            None
        };
        let variables = cvars.borrow().snapshots(0);
        let mut printed = 0usize;
        for variable in &variables {
            if let Some(pattern) = pattern {
                if !crate::command_text::source_filter(pattern, &variable.name, false) {
                    continue;
                }
            }
            let flag = |mask: u32, marker: char| -> char {
                if (variable.flags & mask) != 0 {
                    marker
                } else {
                    ' '
                }
            };
            let markers = if self.dialect == CommandDialect::Q3 {
                format!(
                    "{}{}{}{}{}{}{}",
                    flag(4, 'S'),
                    flag(2, 'U'),
                    flag(64, 'R'),
                    flag(16, 'I'),
                    flag(1, 'A'),
                    flag(32, 'L'),
                    flag(512, 'C')
                )
            } else {
                format!(
                    "{}{}{}{}",
                    flag(1, '*'),
                    flag(2, 'U'),
                    flag(4, 'S'),
                    if (variable.flags & 8) != 0 {
                        '-'
                    } else {
                        flag(16, 'L')
                    }
                )
            };
            self.print_line(&format!("{markers} {} \"{}\"\n", variable.name, variable.value));
            printed += 1;
        }
        let indexes = cvars.borrow().index_count();
        if self.dialect == CommandDialect::Q3 {
            self.print_line(&format!("\n{printed} total cvars\n{indexes} cvar indexes\n"));
        } else {
            self.print_line(&format!("{printed} cvars\n"));
        }
        Ok(())
    }

    fn builtin_inc_dec(&self, argv: &[String], dec: bool) -> Result<(), String> {
        let label = argv[0].clone();
        let Some(variable_name) = argv.get(1) else {
            self.print_line(&format!("Usage: {label} <variable> [value]\n"));
            return Ok(());
        };
        let Some(cvars) = self.builtin_cvars() else {
            return Ok(());
        };
        let Some(variable) = cvars.borrow().find(variable_name) else {
            self.print_line(&format!("{variable_name} is not a variable\n"));
            return Ok(());
        };
        // TS: `/^-?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]*)$/u`.
        let is_number = {
            let value = variable.value.trim_start_matches('-');
            let (int_part, frac_part) = match value.find('.') {
                Some(index) => (&value[..index], Some(&value[index + 1..])),
                None => (value, None),
            };
            if int_part.is_empty() {
                frac_part.is_some_and(|frac| frac.chars().all(|c| c.is_ascii_digit()))
            } else {
                int_part.chars().all(|c| c.is_ascii_digit())
                    && frac_part.is_none_or(|frac| frac.chars().all(|c| c.is_ascii_digit()))
            }
        };
        if !is_number {
            self.print_line(&format!(
                "\"{}\" is \"{}\", can't {}\n",
                variable.name,
                variable.value,
                if dec { "dec" } else { "inc" }
            ));
            return Ok(());
        }
        let amount = if argv.len() >= 3 {
            crate::numeric::native_atof(&argv[2]) as f32 as f64
        } else {
            1.0
        };
        let base = variable.numeric_value as f64;
        let value = (base + if dec { -amount } else { amount }) as f32 as f64;
        let text = if value == base {
            variable.value.clone()
        } else if !value.is_finite() {
            if value.is_nan() {
                "nan".to_string()
            } else if value < 0.0 {
                "-inf".to_string()
            } else {
                "inf".to_string()
            }
        } else if ((value - value.floor()) as f32 as f64) < (1e-6f32 as f64) {
            format!("{:.0}", value)
        } else {
            crate::cvars::cvar_value_text(value as f32, false)
        };
        let truncated: String = text.chars().take(31).collect();
        cvars.borrow_mut().set_console(&variable.name, &truncated);
        Ok(())
    }

    fn builtin_toggle(&self, argv: &[String]) -> Result<(), String> {
        let Some(name) = argv.get(1) else {
            self.print_line("Usage: toggle <variable> [values]\n");
            return Ok(());
        };
        let Some(cvars) = self.builtin_cvars() else {
            return Ok(());
        };
        if self.dialect == CommandDialect::Q3 && argv.len() == 2 {
            let current = cvars.borrow().variable_value(name);
            cvars
                .borrow_mut()
                .set(name, if current.trunc() == 0.0 { "1" } else { "0" });
            return Ok(());
        }
        let Some(variable) = cvars.borrow().find(name) else {
            self.print_line(&format!("{name} is not a variable\n"));
            return Ok(());
        };
        let values = &argv[2..];
        if values.is_empty() {
            if variable.value == "0" || variable.value == "1" {
                cvars
                    .borrow_mut()
                    .set_console(name, if variable.value == "0" { "1" } else { "0" });
            } else {
                self.print_line(&format!(
                    "\"{name}\" is \"{}\", can't toggle\n",
                    variable.value
                ));
            }
        } else {
            let index = values.iter().position(|value| {
                crate::command_text::ascii_fold(value)
                    == crate::command_text::ascii_fold(&variable.value)
            });
            match index {
                None => self.print_line(&format!(
                    "\"{name}\" is \"{}\", can't cycle\n",
                    variable.value
                )),
                Some(index) => {
                    let next = values[(index + 1) % values.len()].clone();
                    cvars.borrow_mut().set_console(name, &next);
                }
            }
        }
        Ok(())
    }

    fn builtin_info_command(&self, argv: &[String], local: bool) -> Result<(), String> {
        let label = argv[0].clone();
        let Some(cvars) = self.builtin_cvars() else {
            return Ok(());
        };
        if argv.len() == 1 {
            let entries: Vec<(String, String)> = if local {
                let borrowed = cvars.borrow();
                borrowed
                    .local_info
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect()
            } else {
                let info = cvars
                    .borrow_mut()
                    .info_string(crate::cvars::CvarFlag::ServerInfo.as_u32(), None);
                info.split('\\')
                    .skip(1)
                    .collect::<Vec<_>>()
                    .chunks(2)
                    .map(|pair| {
                        (
                            pair[0].to_string(),
                            pair.get(1).unwrap_or(&"").to_string(),
                        )
                    })
                    .collect()
            };
            for (key, value) in entries {
                self.print_line(&format!("{:<20}{value}\n", key));
            }
            return Ok(());
        }
        let key = argv[1].clone();
        let Some(value) = argv.get(2) else {
            self.print_line(&format!("usage: {label} [ <key> <value> ]\n"));
            return Ok(());
        };
        if argv.len() != 3 {
            self.print_line(&format!("usage: {label} [ <key> <value> ]\n"));
            return Ok(());
        }
        if key.starts_with('*') {
            self.print_line("Can't set * keys\n");
            return Ok(());
        }
        if key.chars().any(|c| matches!(c, '\\' | '"' | '\n' | '\r' | ';'))
            || value.chars().any(|c| matches!(c, '\\' | '"' | '\n' | '\r'))
            || key.len() > 63
            || value.len() > 63
        {
            self.print_line("Invalid info key or value\n");
            return Ok(());
        }
        if local {
            let mut borrowed = cvars.borrow_mut();
            if value.is_empty() {
                borrowed.local_info.remove(&key);
            } else {
                borrowed.local_info.insert(key, value.clone());
            }
        } else {
            cvars
                .borrow_mut()
                .set_command_flags(&key, value, "serverinfo");
        }
        Ok(())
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

#[cfg(test)]
mod live_layer_tests {
    use super::*;
    use crate::cvars::{CvarFlag, CvarRegistry};
    use quake_contracts::common::{CommandContext, CommandOrigin};
    use quake_contracts::identity::create_identity_owner;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn cvars(dialect: CommandDialect) -> Rc<RefCell<CvarRegistry>> {
        let owner = create_identity_owner("live");
        let ctx = CommandContext {
            session: owner.session().clone(),
            origin: CommandOrigin::LocalConsole,
            producer: None,
        };
        Rc::new(RefCell::new(CvarRegistry::new(dialect, ctx)))
    }

    #[test]
    fn pending_drain_dispatches_lines() {
        // `append`/`insert`/`execute` in `src/core/commands/index.ts`:
        // queued lines dispatch in order.
        let mut buffer = CommandBuffer::with_limits(8192, 1024, CommandDialect::Q3);
        let seen = Rc::new(RefCell::new(Vec::new()));
        let capture = seen.clone();
        buffer.register(
            "echo",
            Box::new(move |inv: &CommandInvocation| {
                capture.borrow_mut().push(inv.args_text.clone());
                Ok(())
            }),
        );
        buffer.append("echo first\necho second\n");
        assert!(buffer.has_pending_commands());
        assert_eq!(buffer.execute_pending().unwrap(), 2);
        assert_eq!(*seen.borrow(), vec!["first", "second"]);
        assert!(!buffer.has_pending_commands());
    }

    #[test]
    fn deferred_round_trips_for_q2() {
        // `copyToDefer`/`insertFromDefer` in `src/core/commands/index.ts`.
        let mut buffer = CommandBuffer::with_limits(8192, 1024, CommandDialect::Q2Classic);
        buffer.register("quit", Box::new(|_| Ok(())));
        buffer.append("quit");
        buffer.copy_to_defer().unwrap();
        assert_eq!(buffer.deferred_text(), "quit");
        assert!(buffer.pending_text().is_empty());
        buffer.insert_from_defer().unwrap();
        assert_eq!(buffer.execute_pending().unwrap(), 1);
        let q3 = CommandBuffer::with_limits(8192, 1024, CommandDialect::Q3);
        q3.append("quit");
        assert!(q3.copy_to_defer().is_err());
    }

    #[test]
    fn wait_frames_pause_the_drain() {
        // `wait` in `src/core/commands/index.ts`: the drain stops until
        // the frames elapse.
        let mut buffer = CommandBuffer::with_limits(8192, 1024, CommandDialect::Q3);
        buffer.install_builtins(None);
        buffer.append("wait 2\necho after");
        assert_eq!(buffer.execute_pending().unwrap(), 1);
        assert!(buffer.has_pending_commands());
        // The initial drain consumed one wait boundary; one frame
        // elapses the last frame, then the echo runs (TS `drain`).
        assert_eq!(buffer.advance_program_frame().unwrap(), 0);
        assert_eq!(buffer.advance_program_frame().unwrap(), 1);
    }

    #[test]
    fn builtins_echo_and_set_round_trip() {
        // `registerBuiltins` set-family in `src/core/commands/index.ts`.
        let registry = cvars(CommandDialect::Q3);
        registry.borrow_mut().register("sv_gravity", "800", 0);
        let mut buffer = CommandBuffer::with_limits(8192, 1024, CommandDialect::Q3);
        buffer.install_builtins(Some(registry.clone()));
        assert!(buffer.exists_including_builtins("echo"));
        assert_eq!(buffer.execute_now("echo hello world").unwrap(), 1);
        assert_eq!(buffer.take_output(), vec!["hello world \n"]);
        assert_eq!(buffer.execute_now("set sv_gravity 900").unwrap(), 1);
        assert_eq!(registry.borrow().get("sv_gravity").unwrap().value, "900");
        assert_eq!(buffer.execute_now("seta sv_gravity 700").unwrap(), 1);
        let read = registry.borrow().get("sv_gravity").unwrap();
        assert_eq!(read.value, "700");
        assert_ne!(read.flags & CvarFlag::Archive.as_u32(), 0);
        assert_eq!(buffer.execute_now("vstr sv_gravity").unwrap(), 1);
        assert!(!buffer.pending_text().is_empty());
    }

    #[test]
    fn builtin_alias_and_completion() {
        // `alias`/`aliasNames`/`complete` in `src/core/commands/index.ts`.
        let mut buffer = CommandBuffer::with_limits(8192, 1024, CommandDialect::Q2Classic);
        buffer.install_builtins(None);
        assert_eq!(
            buffer.execute_now("alias greet echo hello").unwrap(),
            1
        );
        assert_eq!(buffer.alias_names(), vec!["greet".to_string()]);
        assert_eq!(buffer.complete("gre"), Some("greet".to_string()));
        // `executeNow` expands the alias and drains it in one call.
        assert_eq!(buffer.execute_now("greet").unwrap(), 1);
        assert!(!buffer.has_pending_commands());
        assert_eq!(buffer.take_output(), vec!["hello \n"]);
    }

    #[test]
    fn documentation_and_unregister_follow_ts() {
        // `commandDocumentation`/`unregister` in
        // `src/core/commands/index.ts`.
        let mut buffer = CommandBuffer::with_limits(8192, 1024, CommandDialect::Q3);
        buffer.install_builtins(None);
        let doc = buffer.command_documentation("echo").unwrap();
        assert_eq!(doc.summary, "Print text to the console.");
        assert!(buffer.unregister("echo"));
        assert!(!buffer.exists_including_builtins("echo"));
        assert!(!buffer.unregister("echo"));
    }

    #[test]
    fn exec_uses_script_reader() {
        // `exec`/`insertScript` in `src/core/commands/index.ts`: the
        // reader supplies the file; Q3 appends `.cfg`.
        let mut buffer = CommandBuffer::with_limits(8192, 1024, CommandDialect::Q3);
        buffer.install_builtins(None);
        let seen = Rc::new(RefCell::new(Vec::new()));
        let capture = seen.clone();
        buffer.register(
            "echo",
            Box::new(move |inv: &CommandInvocation| {
                capture.borrow_mut().push(inv.args_text.clone());
                Ok(())
            }),
        );
        buffer.set_script_reader(Some(Rc::new(move |name: &str| {
            if name == "default.cfg" {
                Some("echo fromcfg".to_string())
            } else {
                None
            }
        })));
        assert_eq!(buffer.execute_now("exec default").unwrap(), 1);
        assert_eq!(buffer.take_output(), vec!["execing default.cfg\n"]);
        assert_eq!(buffer.execute_pending().unwrap(), 1);
        assert_eq!(*seen.borrow(), vec!["fromcfg"]);
        assert_eq!(buffer.execute_now("exec missing").unwrap(), 1);
        assert_eq!(buffer.take_output(), vec!["couldn't exec missing.cfg\n"]);
    }
}

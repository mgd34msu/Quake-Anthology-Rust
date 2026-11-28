// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod command routing.
//! Port of `src/world/session/mod-commands.ts` (`readModCommand`,
//! `ModCommandBinding`, `ModCommands` registry, `ModCommandPort`).

use quake_contracts::common::{CommandContext, CommandDialect};
use quake_contracts::mods::{mod_selection_key, read_mod_selection, ModSelection, ModuleIdentity};

use crate::resources::{ResourceScope, SessionResource};
use quake_core::command_buffer::CommandBuffer;
use quake_foundation::{EventCursor, EventRing};
use std::cell::{Cell, Ref, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use quake_core::command_buffer::CommandInvocation;
use quake_core::command_text::command_text_tail;
use quake_core::cvars::CvarRegistry;
use quake_core::{tokenize_command, CommandTextMode};

/// `invoke` half of `ModCommandBinding` in
/// `src/world/session/mod-commands.ts`: called only for this
/// producer's original console entry or declared command, returning
/// whether the command was handled.
pub type ModCommandInvokeHandler = Box<dyn Fn(&CommandInvocation) -> bool>;

/// `readScript` half of `ModCommandBinding` in
/// `src/world/session/mod-commands.ts`: the TS
/// `string | undefined | Promise<...>` surface collapses to the
/// synchronous `None`-for-missing form, matching the sync ports
/// elsewhere in this repository.
pub type ModCommandReadScriptHandler = Box<dyn Fn(&str) -> Option<String>>;

/// `ModCommandBinding` in `src/world/session/mod-commands.ts` (Rust
/// port): the owned cvar registry stands in for the TS shared
/// registry reference, and the two callbacks are boxed closures
/// over the Rust `CommandInvocation` kernel.
pub struct ModCommandBinding {
    pub selection: ModSelection,
    pub module: ModuleIdentity,
    pub cvars: CvarRegistry,
    pub names: Option<Vec<String>>,
    pub invoke: ModCommandInvokeHandler,
    pub read_script: Option<ModCommandReadScriptHandler>,
}

impl ModCommandBinding {
    /// `modSelectionKey(binding.selection)` for this binding.
    pub fn selection_key(&self) -> Result<String, String> {
        quake_contracts::mods::mod_selection_key(&self.selection)
    }

    /// `modInstanceProvider(binding.selection)` for this binding.
    pub fn provider(&self) -> Result<String, String> {
        quake_contracts::mods::mod_instance_provider(&self.selection)
    }

    /// `ModCommands.handles` binding half: case-insensitive check of
    /// `name` against the declared `names`, false when undeclared
    /// (mirrors `names?.some(...) ?? false`).
    pub fn handles(&self, name: &str) -> bool {
        let lowered = name.to_lowercase();
        self.names.as_ref().is_some_and(|names| {
            names
                .iter()
                .any(|declared| declared.to_lowercase() == lowered)
        })
    }

    /// The `bind`-time checks from `ModCommands.bind` that depend
    /// only on this binding and the registry context: the module
    /// must be the component's own, and the cvars must belong to
    /// the registry session.
    pub fn validate_for_context(&self, registry_context: &CommandContext) -> Result<(), String> {
        if self.module.id != self.provider()? {
            return Err("Mod commands require their component's module identity".to_string());
        }
        if self.cvars.context.session != registry_context.session {
            return Err("Mod command cvars belong to another session".to_string());
        }
        Ok(())
    }
}

pub fn read_mod_command(raw: &str) -> Result<(ModSelection, String), String> {
    let selected = tokenize_command(raw, CommandDialect::Q3, CommandTextMode::Source)
        .argv
        .get(1)
        .cloned();
    let text = command_text_tail(raw, CommandDialect::Q3, 2);
    let Some(selected) = selected else {
        return Err("Usage: modcmd PRODUCT/COMPONENT_ID <command>".to_string());
    };
    if text.is_empty() {
        return Err("Usage: modcmd PRODUCT/COMPONENT_ID <command>".to_string());
    }
    Ok((read_mod_selection(&selected)?, text))
}

// ---------------------------------------------------------------------------
// `ModCommands` registry and `ModCommandPort` in
// `src/world/session/mod-commands.ts` (producer-aware `CommandBuffer`
// support now exists in `quake-core/src/command_buffer.rs`:
// `bind_producer`/`discard_producer`/`producer_pending`/
// `append_with_source`/`insert_with_source`/`dispatch_with_source`).

/// One staged pending command (`PendingCommand` in TS).
#[derive(Clone)]
struct PendingCommand {
    kind: PendingKind,
    text: String,
    source: CommandContext,
    dialect: CommandDialect,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PendingKind {
    Append,
    Insert,
}

/// Shared registry state behind the `ModCommands`/`ModCommandPort`
/// split: ports live with their `ResourceScope` while the registry
/// retains the bindings, so both sides share this interior state.
struct ModCommandsInner {
    /// `entries` (`Map<symbol, Entry>` in TS): producer instance id
    /// to the bound binding. Rust `CommandContext.producer` carries
    /// the instance id string that TS carries as `symbol`.
    entries: HashMap<String, ModCommandBinding>,
    /// `selections` (`Map<string, Entry>` in TS): selection key to
    /// producer instance id.
    selections: HashMap<String, String>,
    /// `pending` (`EventRing<PendingCommand>(4096)` in TS).
    pending: EventRing<PendingCommand>,
    /// `pendingCursor` in TS: the registry's own cursor, opened at
    /// the oldest live record (`open_cursor(false)`).
    pending_cursor: EventCursor,
    /// Every buffer seen through a port `current()` call (the
    /// per-port `buffers` set in TS `bind`, united here): close
    /// retires the producer on all of them.
    buffers: Vec<Rc<CommandBuffer>>,
    /// Monotonic counter for fresh producer instance ids (`Symbol(key)`
    /// in TS is a fresh symbol per bind, so rebind-after-close works).
    next_instance: u64,
}

/// `ModCommands` in `src/world/session/mod-commands.ts`: the
/// per-world registry of bound mod command ports. Application
/// supplies the staged-or-published buffer through the `commands`
/// seam (`() => CommandBuffer | null` in TS; `Rc<CommandBuffer>`
/// because the Rust buffer is shared by interior mutability).
pub struct ModCommands {
    context: CommandContext,
    commands: Rc<dyn Fn() -> Option<Rc<CommandBuffer>>>,
    inner: Rc<RefCell<ModCommandsInner>>,
}

/// `ModCommandPort` in `src/world/session/mod-commands.ts`: the
/// per-binding command port. Appends/inserts stage a source stamped
/// with this port's producer instance (`{ kind: "game-module",
/// module, instance }` in TS; `CommandContext.producer` carries the
/// instance id string in Rust).
pub struct ModCommandPort {
    inner: Rc<RefCell<ModCommandsInner>>,
    commands: Rc<dyn Fn() -> Option<Rc<CommandBuffer>>>,
    context: CommandContext,
    instance: String,
    key: String,
    dialect: CommandDialect,
    /// Shared with the `ResourceScope` cleanup registered by `bind`
    /// (TS closes over the same `closed` flag, so scope close and
    /// explicit port close observe one flag).
    closed: Rc<Cell<bool>>,
}

/// `submit` in TS `ModCommands`: session check, stage when the
/// prepared buffer is absent, otherwise flush first and push to the
/// buffer with the stamped source.
fn submit_staged(
    inner: &Rc<RefCell<ModCommandsInner>>,
    commands: &Rc<dyn Fn() -> Option<Rc<CommandBuffer>>>,
    context: &CommandContext,
    buffer: Option<Rc<CommandBuffer>>,
    kind: PendingKind,
    text: &str,
    source: &CommandContext,
    dialect: CommandDialect,
) -> Result<(), String> {
    if source.session != context.session {
        return Err("Staged command belongs to another session".to_string());
    }
    let Some(buffer) = buffer else {
        // `EventRing::admit` panics when full, like the TS `RangeError`.
        inner.borrow_mut().pending.admit(PendingCommand {
            kind,
            text: text.to_string(),
            source: source.clone(),
            dialect,
        });
        return Ok(());
    };
    flush_staged(inner, commands)?;
    match kind {
        PendingKind::Append => buffer.append_with_source(text, Some(source), Some(dialect)),
        PendingKind::Insert => buffer.insert_with_source(text, Some(source), Some(dialect)),
    }
}

/// `flush` in TS `ModCommands`: deliver staged pending commands to
/// the prepared buffer in admission order.
fn flush_staged(
    inner: &Rc<RefCell<ModCommandsInner>>,
    commands: &Rc<dyn Fn() -> Option<Rc<CommandBuffer>>>,
) -> Result<(), String> {
    let count = {
        let guard = inner.borrow();
        guard.pending.pending(&guard.pending_cursor)
    };
    if count == 0 {
        return Ok(());
    }
    let Some(buffer) = commands() else {
        return Err("Source commands require the candidate's prepared command buffer".to_string());
    };
    let pending = {
        let mut guard = inner.borrow_mut();
        let mut cursor = guard.pending_cursor;
        let taken = guard.pending.take(&mut cursor);
        guard.pending_cursor = cursor;
        guard.pending.retire();
        taken
    };
    for entry in &pending {
        match entry.kind {
            PendingKind::Append => {
                buffer.append_with_source(&entry.text, Some(&entry.source), Some(entry.dialect))?;
            }
            PendingKind::Insert => {
                buffer.insert_with_source(&entry.text, Some(&entry.source), Some(entry.dialect))?;
            }
        }
    }
    Ok(())
}

/// Track one buffer for close-time retirement (`buffers.add(buffer)`
/// in TS `bind`).
fn track_buffer(inner: &Rc<RefCell<ModCommandsInner>>, buffer: &Rc<CommandBuffer>) {
    let mut guard = inner.borrow_mut();
    if !guard.buffers.iter().any(|seen| Rc::ptr_eq(seen, buffer)) {
        guard.buffers.push(buffer.clone());
    }
}

/// `port.close` body in TS `bind`: unregister the binding, drop
/// this producer's staged pending work, and retire it on every
/// tracked buffer plus the current one. Idempotent: a second close
/// finds no entry and returns.
fn close_instance(
    inner: &Rc<RefCell<ModCommandsInner>>,
    commands: &Rc<dyn Fn() -> Option<Rc<CommandBuffer>>>,
    instance: &str,
    key: &str,
) {
    let mut seen = {
        let mut guard = inner.borrow_mut();
        if guard.entries.remove(instance).is_none() {
            return;
        }
        if matches!(guard.selections.get(key), Some(bound) if bound == instance) {
            guard.selections.remove(key);
        }
        // `pending.filterLive` half of TS port `close`: drop staged
        // pending work owned by `instance`.
        guard
            .pending
            .filter_live(|entry| entry.source.producer.as_deref() != Some(instance));
        std::mem::take(&mut guard.buffers)
    };
    if let Some(current) = commands() {
        if !seen.iter().any(|buffer| Rc::ptr_eq(buffer, &current)) {
            seen.push(current);
        }
    }
    for buffer in &seen {
        buffer.discard_producer(instance);
    }
}

/// Immediate dispatch body shared by TS `port.executeNow` and
/// `ModCommands.execute`. The Rust buffer `execute_now` carries no
/// source/dialect, so the stamped source is validated by the
/// callers above and the text dispatches source-less (producer
/// routing for game-module commands lives in the host's `invoke`
/// hook, not in buffer dispatch).
fn execute_now_staged(
    inner: &Rc<RefCell<ModCommandsInner>>,
    commands: &Rc<dyn Fn() -> Option<Rc<CommandBuffer>>>,
    text: Option<&str>,
) -> Result<usize, String> {
    let buffer = commands();
    let Some(buffer) = buffer else {
        return Err(
            "Immediate mod commands require the candidate's prepared command buffer".to_string(),
        );
    };
    flush_staged(inner, commands)?;
    buffer.execute_now(text.unwrap_or(""))
}

/// `source` half of TS `bind`: caller session validation, then the
/// staged context carries this port's producer instance.
/// `buffer.executionContext` has no Rust counterpart (the Rust
/// buffer carries no execution context), so the fallback is the
/// registry context, matching the TS fallback chain minus that
/// middle link.
fn source_with_producer(
    registry_context: &CommandContext,
    caller: Option<&CommandContext>,
    instance: &str,
) -> Result<CommandContext, String> {
    let context = caller.cloned().unwrap_or_else(|| registry_context.clone());
    if context.session != registry_context.session {
        return Err("Mod command caller belongs to another session".to_string());
    }
    Ok(CommandContext {
        session: context.session,
        origin: context.origin,
        producer: Some(instance.to_string()),
    })
}

impl ModCommandPort {
    /// `port.producer` (the instance half; Rust `CommandContext.producer`
    /// is the instance id string).
    pub fn producer(&self) -> &str {
        &self.instance
    }

    /// `modSelectionKey(binding.selection)` for this port.
    pub fn selection_key(&self) -> &str {
        &self.key
    }

    /// The binding cvar dialect stamped on staged commands.
    pub fn dialect(&self) -> CommandDialect {
        self.dialect
    }

    /// `current` in TS `bind`: closed check, buffer fetch, and every
    /// seen buffer is tracked for close-time retirement.
    /// `resources.assertOpen()` in TS runs here; the scope-close
    /// cleanup registered by `bind` runs the same shared close, so a
    /// closed scope always observes the port closed. The TS
    /// `buffer.context.session` check has no Rust counterpart (the
    /// Rust buffer carries no context); session enforcement lives in
    /// the source stamping below.
    fn current(&self) -> Result<Option<Rc<CommandBuffer>>, String> {
        if self.closed.get() {
            return Err(format!("Mod commands are closed: {}", self.key));
        }
        let buffer = (self.commands)();
        if let Some(buffer) = &buffer {
            track_buffer(&self.inner, buffer);
        }
        Ok(buffer)
    }

    /// `port.append` in `src/world/session/mod-commands.ts`.
    pub fn append(&self, text: &str, caller: Option<&CommandContext>) -> Result<(), String> {
        let buffer = self.current()?;
        let source = source_with_producer(&self.context, caller, &self.instance)?;
        submit_staged(
            &self.inner,
            &self.commands,
            &self.context,
            buffer,
            PendingKind::Append,
            text,
            &source,
            self.dialect,
        )
    }

    /// `port.insert` in `src/world/session/mod-commands.ts`.
    pub fn insert(&self, text: &str, caller: Option<&CommandContext>) -> Result<(), String> {
        let buffer = self.current()?;
        let source = source_with_producer(&self.context, caller, &self.instance)?;
        submit_staged(
            &self.inner,
            &self.commands,
            &self.context,
            buffer,
            PendingKind::Insert,
            text,
            &source,
            self.dialect,
        )
    }

    /// `port.executeNow` in `src/world/session/mod-commands.ts`
    /// (`text: string | null` is `Option<&str>` here).
    pub fn execute_now(
        &self,
        text: Option<&str>,
        caller: Option<&CommandContext>,
    ) -> Result<usize, String> {
        if self.closed.get() {
            return Err(format!("Mod commands are closed: {}", self.key));
        }
        let _source = source_with_producer(&self.context, caller, &self.instance)?;
        let _buffer = self.current()?;
        execute_now_staged(&self.inner, &self.commands, text)
    }

    /// `close` in TS `bind`: idempotent producer retirement.
    fn close_shared(&self) {
        self.closed.set(true);
        close_instance(&self.inner, &self.commands, &self.instance, &self.key);
    }
}

impl SessionResource for ModCommandPort {
    fn close(&mut self) -> Result<(), String> {
        self.close_shared();
        Ok(())
    }
}

impl ModCommands {
    /// `new ModCommands({ context, commands })` in TS.
    pub fn new(
        context: CommandContext,
        commands: impl Fn() -> Option<Rc<CommandBuffer>> + 'static,
    ) -> Self {
        let mut pending = EventRing::new(4096);
        let pending_cursor = pending.open_cursor(false);
        Self {
            context,
            commands: Rc::new(commands),
            inner: Rc::new(RefCell::new(ModCommandsInner {
                entries: HashMap::new(),
                selections: HashMap::new(),
                pending,
                pending_cursor,
                buffers: Vec::new(),
                next_instance: 1,
            })),
        }
    }

    /// `append(text, source, dialect)` in TS.
    pub fn append(
        &self,
        text: &str,
        source: &CommandContext,
        dialect: CommandDialect,
    ) -> Result<(), String> {
        submit_staged(
            &self.inner,
            &self.commands,
            &self.context,
            (self.commands)(),
            PendingKind::Append,
            text,
            source,
            dialect,
        )
    }

    /// `insert(text, source, dialect)` in TS.
    pub fn insert(
        &self,
        text: &str,
        source: &CommandContext,
        dialect: CommandDialect,
    ) -> Result<(), String> {
        submit_staged(
            &self.inner,
            &self.commands,
            &self.context,
            (self.commands)(),
            PendingKind::Insert,
            text,
            source,
            dialect,
        )
    }

    /// `flush()` in TS.
    pub fn flush(&self) -> Result<(), String> {
        flush_staged(&self.inner, &self.commands)
    }

    /// `bind(binding, resources)` in TS: validate, mint a fresh
    /// producer instance, register the binding, and hand the port to
    /// the scope for close. Rust `ResourceScope::own` consumes the
    /// resource, so the scope close is registered as deferred
    /// cleanup sharing the port's closed flag and the port itself is
    /// returned to the caller (TS returns `resources.own(port)`,
    /// i.e. the same object).
    pub fn bind(
        &self,
        binding: ModCommandBinding,
        resources: &mut ResourceScope,
    ) -> Result<ModCommandPort, String> {
        resources.assert_open()?;
        binding.validate_for_context(&self.context)?;
        let key = binding.selection_key()?;
        let (instance, dialect) = {
            let mut inner = self.inner.borrow_mut();
            if inner.selections.contains_key(&key) {
                return Err(format!("Mod commands are already bound: {key}"));
            }
            // `Symbol(key)` in TS: a fresh identity per bind.
            let instance = format!("{key}#{}", inner.next_instance);
            inner.next_instance += 1;
            let dialect = binding.cvars.dialect;
            inner.selections.insert(key.clone(), instance.clone());
            inner.entries.insert(instance.clone(), binding);
            (instance, dialect)
        };
        let port = ModCommandPort {
            inner: self.inner.clone(),
            commands: self.commands.clone(),
            context: self.context.clone(),
            instance: instance.clone(),
            key: key.clone(),
            dialect,
            closed: Rc::new(Cell::new(false)),
        };
        let defer_inner = self.inner.clone();
        let defer_commands = self.commands.clone();
        let defer_closed = port.closed.clone();
        resources.defer(move || {
            defer_closed.set(true);
            close_instance(&defer_inner, &defer_commands, &instance, &key);
            Ok(())
        })?;
        Ok(port)
    }

    /// Instance and admission check shared by the lookup half of the
    /// TS `entry(source)` helper: anonymous sources carry no
    /// instance, and foreign sessions are rejected.
    fn checked_instance(&self, source: &CommandContext) -> Result<Option<String>, String> {
        let Some(instance) = source.producer.as_deref() else {
            return Ok(None);
        };
        if source.session != self.context.session {
            return Err("Mod command source belongs to another session".to_string());
        }
        Ok(Some(instance.to_string()))
    }

    /// `entry(source)` in TS. The TS module-identity comparison has
    /// no Rust counterpart: the Rust source context carries only the
    /// instance id, so the instance lookup itself is the identity
    /// check ("producer is no longer bound" when unknown).
    fn entry(&self, source: &CommandContext) -> Result<Option<Ref<'_, ModCommandBinding>>, String> {
        let Some(instance) = self.checked_instance(source)? else {
            return Ok(None);
        };
        let guard = self.inner.borrow();
        if !guard.entries.contains_key(&instance) {
            return Err("Mod command producer is no longer bound to this world".to_string());
        }
        Ok(Some(Ref::map(guard, |inner| &inner.entries[&instance])))
    }

    /// `cvars(source)` in TS: the bound binding's cvar registry, or
    /// none for an anonymous source. The `Ref` keeps the registry
    /// borrow alive for the caller (the TS shared reference).
    pub fn cvars(&self, source: &CommandContext) -> Result<Option<Ref<'_, CvarRegistry>>, String> {
        let Some(instance) = self.checked_instance(source)? else {
            return Ok(None);
        };
        let guard = self.inner.borrow();
        if !guard.entries.contains_key(&instance) {
            return Err("Mod command producer is no longer bound to this world".to_string());
        }
        Ok(Some(Ref::map(guard, |inner| {
            &inner.entries[&instance].cvars
        })))
    }

    /// `active(source)` in TS.
    pub fn active(&self, source: &CommandContext) -> Result<bool, String> {
        let Some(instance) = source.producer.as_deref() else {
            return Ok(false);
        };
        if !self.inner.borrow().entries.contains_key(instance) {
            return Ok(false);
        }
        Ok(self.entry(source)?.is_some())
    }

    /// `handles(name, source)` in TS: case-insensitive match against
    /// the binding's declared `names`.
    pub fn handles(&self, name: &str, source: &CommandContext) -> Result<bool, String> {
        Ok(self
            .entry(source)?
            .map(|entry| entry.handles(name))
            .unwrap_or(false))
    }

    /// `readScript(name, source)` in TS (sync collapse, matching the
    /// existing `ModCommandReadScriptHandler` alias).
    pub fn read_script(
        &self,
        name: &str,
        source: &CommandContext,
    ) -> Result<Option<String>, String> {
        let Some(entry) = self.entry(source)? else {
            return Ok(None);
        };
        Ok(entry.read_script.as_ref().and_then(|read| read(name)))
    }

    /// `invoke(command)` in TS: only this producer's own console entry
    /// or declared command reaches `binding.invoke`. The Rust
    /// `CommandInvocation` carries no source and `assertActive` has
    /// no Rust counterpart, so the caller passes the dispatch source
    /// beside the invocation.
    pub fn invoke(
        &self,
        source: &CommandContext,
        command: &CommandInvocation,
    ) -> Result<bool, String> {
        let Some(entry) = self.entry(source)? else {
            return Ok(false);
        };
        Ok((entry.invoke)(command))
    }

    /// `execute(selection, text, caller)` in TS: routes through the
    /// selection's port `executeNow`.
    pub fn execute(
        &self,
        selection: &ModSelection,
        text: &str,
        caller: &CommandContext,
    ) -> Result<usize, String> {
        let key = mod_selection_key(selection)?;
        let instance = {
            let inner = self.inner.borrow();
            inner
                .selections
                .get(&key)
                .cloned()
                .ok_or_else(|| format!("Mod commands are unavailable: {key}"))?
        };
        let _source = source_with_producer(&self.context, Some(caller), &instance)?;
        execute_now_staged(&self.inner, &self.commands, Some(text))
    }
}

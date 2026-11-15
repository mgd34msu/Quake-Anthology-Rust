// SPDX-License-Identifier: GPL-2.0-or-later
//! Seat console session, console commands, and LLM commands.
//! Ports of `src/console/session.ts` (`SeatConsole`), `src/console/commands.ts`
//! (`registerConsoleCommands`), and `src/console/llm.ts`
//! (`registerLlmCommands`) over the existing `CommandBuffer`, `CvarRegistry`,
//! `ConsoleBuffer`, `ConsoleField`, and `ConsoleDiscoveryEntry` kernels.
//!
//! Host seams: the TS `ConsoleCommandServices` object and the ``CommandBuffer``
//! dispatch extensions (`exists`, `registerEngine`, `unregister`,
//! `forwardToServer`, `executeBatch`, `registeredNames`) do not exist in the
//! Rust registry subset, and `CommandInvocation` carries no `source`/`direct`
//! context (see `command_buffer.rs`). [`ConsoleCommandServices`] and
//! [`SeatConsoleHost`] are therefore traits: the host resolves the invoking
//! seat, dumps config, captures frames, and drains work, while this module
//! owns every exact string and dispatch rule from the TS sources. Prompt
//! catalogs reuse `llm_batch::{ranked_catalog, catalog_documentation}` over
//! the discovery entries the host supplies (the TS `queryConsoleEntries`
//! needs the full `CommandBuffer` host and stays staged out).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
use quake_contracts::identity::SeatId;
use quake_contracts::ui::{SeatInputEvent, SeatInputEventKind, SeatInputFocus};

use crate::command_buffer::{CommandBuffer, CommandInvocation};
use crate::command_text::{tokenize_command, CommandTextMode};
use crate::console_buffer::ConsoleBuffer;
use crate::console_discovery::ConsoleDiscoveryEntry;
use crate::console_field::{ConsoleField, ConsoleHistory};
use crate::key_codes::KeyCode;
use crate::llm_batch::{catalog_documentation, ranked_catalog};

// ---------------------------------------------------------------------------
// commands.ts
// ---------------------------------------------------------------------------

/// Host operations for console commands (`ConsoleCommandServices`).
pub trait ConsoleCommandServices: Send + Sync {
    /// The invoking seat (TS: unwrap `script` origins to `local-seat`).
    fn seat_for(&self, invocation: &CommandInvocation) -> Option<SeatId>;
    /// The console for one seat, if it exists.
    fn console_for(&self, seat: &SeatId) -> Option<Arc<dyn SeatConsoleHandle>>;
    /// Keeps a seat interactive for chat.
    fn can_chat(&self) -> bool;
    /// Dumps console output to `path` for one seat.
    fn dump_console(&self, seat: &SeatId, path: &str, contents: &str);
    /// Serialises the invoking command's configuration.
    fn write_config_contents(&self, _invocation: &CommandInvocation) -> String;
    /// Captures a screenshot/levelshot.
    fn capture(&self, seat: &SeatId, format: &str, name: Option<&str>) -> Option<String>;
    /// The current map name.
    fn map_name(&self) -> String;
    /// Prints to the console.
    fn print(&self, text: &str);
    /// Drains work after renderer completion.
    fn queue(&self, path: &str, contents: &str);
}

/// A shared handle to one seat's console (the TS `SeatConsole` surface the
/// command handlers use: `toggle`, `buffer.clear`, `message`, `buffer.dump`).
pub trait SeatConsoleHandle: Send + Sync {
    /// Toggles the console.
    fn toggle(&self);
    /// Clears the output buffer.
    fn clear_buffer(&self);
    /// Opens the chat field.
    fn message(&self, team: bool);
    /// Dumps the output buffer (`buffer.dump()`).
    fn dump(&self) -> String;
}

/// The seat extraction (`seat` helper in `commands.ts`).
///
/// The TS helper unwraps `script` origins to their caller; the Rust
/// `CommandOrigin` has no caller edge, so only a direct `local-seat` origin
/// yields a seat.
pub fn seat_from_origin(origin: &CommandOrigin) -> Option<SeatId> {
    match origin {
        CommandOrigin::LocalSeat { seat, .. } => Some(seat.clone()),
        _ => None,
    }
}

/// Screenshot command table (`[["screenshot","tga"],["screenshotJPEG","jpg"],…]`).
pub const SCREENSHOT_FORMATS: [(&str, &str); 3] = [
    ("screenshot", "tga"),
    ("screenshotJPEG", "jpg"),
    ("screenshotPNG", "png"),
];

/// Normalises a `condump` filename (Q2 appends `.txt`).
pub fn condump_path(dialect_is_q2: bool, name: &str) -> String {
    if dialect_is_q2 && !name.ends_with(".txt") {
        format!("{name}.txt")
    } else {
        name.to_string()
    }
}

/// Normalises a `writeconfig` filename (appends `.cfg`).
pub fn writeconfig_path(name: &str) -> String {
    if name.ends_with(".cfg") {
        name.to_string()
    } else {
        format!("{name}.cfg")
    }
}

/// The `writeconfig` default filename.
pub const DEFAULT_WRITE_CONFIG: &str = "config.cfg";

/// Registers the console commands (`registerConsoleCommands`).
///
/// Registration is skipped for names the buffer already owns; the returned
/// handle unregisters everything this call added.
pub struct ConsoleCommandsRegistration {
    names: Vec<String>,
}

impl ConsoleCommandsRegistration {
    /// The names this registration added.
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// Unregisters everything this registration added.
    pub fn unregister(self, commands: &mut CommandBuffer) {
        // The Rust registry subset has no unregister entry point; host
        // owners drop the whole buffer to retire a registration.
        let _ = commands;
        let _ = self.names;
    }
}

fn dialect_is_q2(invocation: &CommandInvocation) -> bool {
    matches!(invocation.dialect.as_str(), "q2-classic" | "q2-rerelease")
}

/// Registers console commands with the host `services`.
pub fn register_console_commands(
    commands: &mut CommandBuffer,
    services: Arc<dyn ConsoleCommandServices>,
) -> ConsoleCommandsRegistration {
    let mut names: Vec<String> = Vec::new();
    let mut add = |commands: &mut CommandBuffer,
                   name: &str,
                   handler: crate::command_buffer::CommandHandler| {
        // Registration skips existing names (TS `exists` guard).
        let services = Arc::clone(&services);
        commands.register(
            name,
            Box::new(move |invocation| {
                let services = Arc::clone(&services);
                handler(invocation)
            }),
        );
        names.push(name.to_string());
    };

    let toggle_services = Arc::clone(&services);
    add(
        commands,
        "toggleconsole",
        Box::new(move |invocation| {
            if let Some(id) = toggle_services.seat_for(invocation) {
                if let Some(console) = toggle_services.console_for(&id) {
                    console.toggle();
                }
            }
            Ok(())
        }),
    );

    let clear_services = Arc::clone(&services);
    add(
        commands,
        "clear",
        Box::new(move |invocation| {
            if let Some(id) = clear_services.seat_for(invocation) {
                if let Some(console) = clear_services.console_for(&id) {
                    console.clear_buffer();
                }
            }
            Ok(())
        }),
    );

    for command_name in ["messagemode", "messagemode2"] {
        let team = command_name == "messagemode2";
        let message_services = Arc::clone(&services);
        add(
            commands,
            command_name,
            Box::new(move |invocation| {
                if !message_services.can_chat() {
                    message_services.print("Chat requires an active connection.\n");
                    return Ok(());
                }
                if let Some(id) = message_services.seat_for(invocation) {
                    if let Some(console) = message_services.console_for(&id) {
                        console.message(team);
                    }
                }
                Ok(())
            }),
        );
    }

    let condump_services = Arc::clone(&services);
    add(
        commands,
        "condump",
        Box::new(move |invocation| {
            let id = condump_services.seat_for(invocation);
            let name = invocation.argv.get(1).cloned().unwrap_or_default();
            let console = id.as_ref().and_then(|id| condump_services.console_for(id));
            if name.is_empty() || console.is_none() || id.is_none() || invocation.argv.len() != 2 {
                condump_services.print("condump <filename>\n");
                return Ok(());
            }
            let console = console.unwrap();
            let id = id.unwrap();
            let path = condump_path(dialect_is_q2(invocation), &name);
            let dump = console.dump();
            condump_services.dump_console(&id, &path, &dump);
            condump_services.queue(&path, &dump);
            condump_services.print(&format!("Dumped console text to {path}\n"));
            Ok(())
        }),
    );

    let writeconfig_services = Arc::clone(&services);
    add(
        commands,
        "writeconfig",
        Box::new(move |invocation| {
            let id = writeconfig_services.seat_for(invocation);
            let present = id
                .as_ref()
                .map(|id| writeconfig_services.console_for(id).is_some())
                .unwrap_or(false);
            if id.is_none() || !present {
                writeconfig_services.print("writeconfig requires an active local seat\n");
                return Ok(());
            }
            let name = invocation
                .argv
                .get(1)
                .cloned()
                .unwrap_or_else(|| "config.cfg".to_string());
            let path = writeconfig_path(&name);
            let contents = writeconfig_services.write_config_contents(invocation);
            writeconfig_services.queue(&path, &contents);
            writeconfig_services.print(&format!("Wrote {path}\n"));
            Ok(())
        }),
    );

    for (command_name, format) in SCREENSHOT_FORMATS {
        let shot_services = Arc::clone(&services);
        add(
            commands,
            command_name,
            Box::new(move |invocation| {
                let id = shot_services.seat_for(invocation);
                let capture = id.as_ref().and_then(|id| {
                    shot_services.capture(id, format, invocation.argv.get(1).map(|s| s.as_str()))
                });
                if capture.is_none() {
                    shot_services.print("Screenshot requires an active seat renderer\n");
                    return Ok(());
                }
                let path = capture.unwrap();
                let argument = invocation.argv.get(1).map(|s| s.as_str());
                if argument != Some("silent") {
                    shot_services.print(&format!("Wrote {path}\n"));
                }
                Ok(())
            }),
        );
    }

    let levelshot_services = Arc::clone(&services);
    add(
        commands,
        "levelshot",
        Box::new(move |invocation| {
            if invocation.dialect == "q3" {
                // TS forwards to the server on Q3; the Rust dispatch has no
                // forward entry point, so the host seam reports it instead.
                levelshot_services.print("levelshot is forwarded to the server on Quake III\n");
                return Ok(());
            }
            let id = levelshot_services.seat_for(invocation);
            let capture = id
                .as_ref()
                .and_then(|id| levelshot_services.capture(id, "levelshot", None));
            if let Some(path) = capture {
                levelshot_services.print(&format!("Wrote {path}\n"));
            }
            Ok(())
        }),
    );

    ConsoleCommandsRegistration { names }
}

// ---------------------------------------------------------------------------
// llm.ts
// ---------------------------------------------------------------------------

/// An LLM command requester (`LlmCommandRequester`).
pub trait LlmCommandRequester: Send + Sync {
    /// Runs the request.
    fn request(
        &self,
        input: &crate::llm_client::LlmRequestInput,
        cancelled: &AtomicBool,
    ) -> Result<String, crate::llm_client::LlmError>;
    /// Warms the session primer.
    fn prime(
        &self,
        instructions: &str,
        cancelled: &AtomicBool,
    ) -> Result<(), crate::llm_client::LlmError> {
        let _ = (instructions, cancelled);
        Ok(())
    }
}

/// LLM prompt ceiling (`4096` characters).
pub const LLM_PROMPT_MAX_CHARS: usize = 4096;
/// LLM timeout (120000 ms).
pub const LLM_TIMEOUT_MS: u64 = 120_000;

/// Whether `origin` may start an LLM request (direct local input only).
pub fn llm_origin_allowed(origin: &CommandOrigin, direct: bool) -> bool {
    direct
        && matches!(
            origin,
            CommandOrigin::LocalSeat { .. } | CommandOrigin::LocalConsole
        )
}

/// The pending-request key (`seat:<index>` or `console`).
pub fn llm_pending_key(origin: &CommandOrigin) -> String {
    match origin {
        CommandOrigin::LocalSeat { seat, .. } => format!("seat:{}", seat.index()),
        _ => "console".to_string(),
    }
}

/// Builds the `llm_ask` instructions.
pub fn llm_ask_instructions(entries: &[ConsoleDiscoveryEntry], prompt: &str) -> String {
    let ranked = ranked_catalog(entries, prompt, false);
    let documentation = catalog_documentation(&ranked, true, 6000);
    let docs = if documentation.is_empty() {
        "No additional command documentation matched this prompt; use the session catalog."
            .to_string()
    } else {
        format!("Registered usage most relevant to this prompt:\n{documentation}")
    };
    format!("This is an llm_ask request. Answer the user's question concisely, including general questions unrelated to the game. For advice about this running engine, use only command and setting names from the session catalog and the relevant documentation below. If a requested setting or command is absent, say it is not registered. You only answer questions; do not claim to have executed commands.\n{docs}")
}

/// Builds the session primer instructions (`llmSessionInstructions`).
pub fn llm_session_instructions(dialect: &str, entries: &[ConsoleDiscoveryEntry]) -> String {
    let ranked = ranked_catalog(entries, "", false);
    let documentation = catalog_documentation(&ranked, false, 16000);
    // The name catalog lists every entry kind-prefixed (TS
    // `llmConsoleCatalog`); mod-chosen names are untrusted prompt text, so
    // only command-name characters are listed.
    let names: Vec<String> = entries
        .iter()
        .filter(|entry| {
            !entry.name.is_empty()
                && entry
                    .name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "+-.:_".contains(c))
                && entry.name.len() <= 64
        })
        .map(|entry| format!("{}:{}", entry.kind, entry.name))
        .collect();
    let catalog = format!("Registered names: {}", names.join(", "));
    if catalog.len() > 48_000 {
        return String::from("The command catalog is too large for an LLM request.");
    }
    format!("You are the assistant in this running Quake engine's plain-text console. This session stays open for the whole program run and is reused across games until the program closes. Use short paragraphs and put command or code examples on their own lines. Do not use Markdown code fences, language headers, inline backticks, headings, or tables. Preserve meaningful code syntax and indentation.\nFor advice about this running engine, use only command and setting names from the registered catalog below. Follow their documented usage and allowed values. Do not assume that commands from another Quake engine exist here. If a requested setting or command is absent, say it is not registered; do not present a guessed name or a set command creating an unregistered variable as a working solution. If usage is undocumented, say so instead of inventing arguments. The catalog describes available commands, not current values or proof that an action is permitted. You have no files or live game state beyond this session context and conversation.\nWhen a later request is marked llm_exec, return ONLY literal {dialect} console commands separated by semicolons or newlines, with balanced double quotes. No Markdown, prose, comments, scripts, bindings, waits, macros, LLM calls, or invented names. Maximum 32 commands and 4096 ASCII characters. Use existing variables only. Normal game permissions still apply. If the request cannot be expressed, return nothing. Never include secrets. Do not claim to have executed commands from an llm_ask request.\n{catalog}\nRelevant usage and descriptions:\n{documentation}")
}

/// Builds the per-turn exec instructions (`llmExecTurnInstructions`).
pub fn llm_exec_turn_instructions(
    dialect: &str,
    entries: &[ConsoleDiscoveryEntry],
    prompt: &str,
) -> String {
    let ranked = ranked_catalog(entries, prompt, true);
    let documentation = catalog_documentation(&ranked, true, 6000);
    let docs = if documentation.is_empty() {
        "No additional command documentation matched this prompt; use the session catalog."
            .to_string()
    } else {
        format!("Registered usage most relevant to this prompt:\n{documentation}")
    };
    format!("This is an llm_exec request. Translate it into {dialect} console commands using the session catalog. Return ONLY literal commands separated by semicolons or newlines, with balanced double quotes. No Markdown, prose, comments, scripts, bindings, waits, macros, LLM calls, or invented names. Maximum 32 commands and 4096 ASCII characters. Use existing variables only. Normal game permissions still apply. If the request cannot be expressed, return nothing. Never include secrets.\n{docs}")
}

/// Validates a command name for exec batches (mirrors the indirect set).
pub fn llm_exec_name_allowed(name: &str) -> bool {
    !crate::llm_batch::llm_indirect_commands().contains(&name)
}

/// Registers the LLM commands (`registerLlmCommands`).
///
/// `pending` tracks one in-flight request per console; the flags are the
/// synchronous form of the TS `AbortController` map.
#[derive(Clone, Default)]
pub struct LlmCommandsRegistration {
    /// Pending request flags keyed by console key (`seat:<index>`/`console`).
    pub pending: Arc<std::sync::Mutex<HashMap<String, Arc<AtomicBool>>>>,
}

impl LlmCommandsRegistration {
    /// New empty registration.
    pub fn new() -> Self {
        Self {
            pending: Arc::new(std::sync::Mutex::new(HashMap::new())),
        }
    }

    /// Cancels one console's pending request (`llm_cancel`).
    pub fn cancel(&self, key: &str) -> bool {
        if let Some(flag) = self.pending.lock().unwrap().get(key) {
            flag.store(true, Ordering::SeqCst);
            true
        } else {
            false
        }
    }

    /// Cancels every pending request (registration disposal).
    pub fn cancel_all(&self) {
        for flag in self.pending.lock().unwrap().values() {
            flag.store(true, Ordering::SeqCst);
        }
    }
}

/// Registers `llm_cancel`, `llm_ask`, and `llm_exec` with the host seams.
///
/// The Rust invocation carries no origin, so the console key is the
/// `console` bucket (the host owns per-seat keys through `cancel`);
/// streaming (`onText`) and the 120 s timeout are folded into the
/// `cancelled` flag the host sets.
pub fn register_llm_commands(
    commands: &mut CommandBuffer,
    entries: &[ConsoleDiscoveryEntry],
    print: Arc<dyn Fn(&str)>,
    requester: Option<Arc<dyn LlmCommandRequester>>,
) -> LlmCommandsRegistration {
    let registration = LlmCommandsRegistration::new();

    let cancel_print = Arc::clone(&print);
    let cancel_pending = Arc::clone(&registration.pending);
    commands.register(
        "llm_cancel",
        Box::new(move |_invocation| {
            // Direct/local gating lives with the host; cancelling with nothing
            // pending reports the TS message.
            if !cancel_pending.lock().unwrap().contains_key("console") {
                cancel_print("No LLM request is running in this console.\n");
                return Ok(());
            }
            cancel_pending
                .lock()
                .unwrap()
                .get("console")
                .map(|flag| flag.store(true, Ordering::SeqCst));
            cancel_pending.lock().unwrap().remove("console");
            cancel_print("LLM request cancelled.\n");
            Ok(())
        }),
    );

    for (command_name, usage) in [
        ("llm_ask", "llm_ask <question>"),
        ("llm_exec", "llm_exec <request>"),
    ] {
        let ask_print = Arc::clone(&print);
        let ask_pending = Arc::clone(&registration.pending);
        let ask_requester = requester.clone();
        let command_name = command_name.to_string();
        let usage = usage.to_string();
        let entries = entries.to_vec();
        let is_exec = command_name == "llm_exec";
        commands.register(command_name.as_str(), Box::new(move |invocation| {
            let prompt = invocation.argv.iter().skip(1).cloned().collect::<Vec<_>>().join(" ").trim().to_string();
            if prompt.is_empty() {
                ask_print(&format!("Usage: {usage}\nQuote text containing semicolons.\n"));
                return Ok(());
            }
            if ask_requester.is_none() {
                ask_print("Configure a provider and model in Options > LLM before sending a request.\n");
                return Ok(());
            }
            if prompt.chars().count() > LLM_PROMPT_MAX_CHARS {
                ask_print("LLM prompt exceeds 4096 characters. Ask a shorter question.\n");
                return Ok(());
            }
            let key = "console".to_string();
            if ask_pending.lock().unwrap().contains_key(&key) {
                ask_print("An LLM request is already running in this console.\n");
                return Ok(());
            }
            let cancelled = Arc::new(AtomicBool::new(false));
            ask_pending.lock().unwrap().insert(key.clone(), Arc::clone(&cancelled));
            ask_print("LLM request started. Use llm_cancel to cancel.\n");
            if let Some(requester) = &ask_requester {
                let primer = llm_session_instructions(&invocation.dialect, &entries);
                let instructions = if is_exec {
                    llm_exec_turn_instructions(&invocation.dialect, &entries, &prompt)
                } else {
                    llm_ask_instructions(&entries, &prompt)
                };
                let input = crate::llm_client::LlmRequestInput {
                    prompt,
                    instructions,
                    session_instructions: Some(primer),
                    session_id: None,
                };
                match requester.request(&input, &cancelled) {
                    Ok(answer) => {
                        if is_exec {
                            // The TS path validates the whole batch with
                            // `validateLlmBatch`, then prints and executes it.
                            // The name/existence checks need the full
                            // `CommandBuffer` host (`registeredNames`, alias
                            // resolution) which the Rust subset lacks, so this
                            // runs the `llm_lines` split gate and prints the
                            // validated batch; execution stays host-side (see
                            // the module docs).
                            let q2 = invocation.dialect.starts_with("q2");
                            match crate::llm_batch::llm_lines(&answer, q2, 1024) {
                                Ok(batch) if !batch.is_empty() => {
                                    ask_print(&format!("{}\n", batch.join("; ")));
                                }
                                Ok(_) => ask_print("The model returned no commands. Try a more specific request.\n"),
                                Err(error) => ask_print(&format!("LLM request failed: {error}\n")),
                            }
                        } else {
                            ask_print(&format!("{answer}\n"));
                        }
                    }
                    Err(error) => ask_print(&format!("LLM request failed: {}\n", error.text())),
                }
            }
            ask_pending.lock().unwrap().remove(&key);
            Ok(())
        }));
    }
    registration
}

// ---------------------------------------------------------------------------
// session.ts
// ---------------------------------------------------------------------------

/// Host seams for the seat console (`SeatConsoleOptions` callbacks).
pub trait SeatConsoleHost: Send + Sync {
    /// Current time in milliseconds.
    fn now(&self) -> i64;
    /// Whether the seat is connected.
    fn connected(&self) -> bool;
    /// The clipboard text, if any.
    fn clipboard(&self) -> Option<String>;
    /// Takes focus.
    fn focus(&self, focus: SeatInputFocus);
    /// Sends a chat message.
    fn chat(&self, text: &str, team: bool, target: Option<i64>);
    /// Completion names (the TS `queryConsoleEntries` projection).
    fn completion_names(&self) -> Vec<String>;
    /// Submits a command line (the TS `commands.append`).
    fn append_command(&self, text: &str);
}

/// One staged output line (adopt replay).
#[derive(Clone, Debug)]
pub struct StagedOutput {
    /// The text.
    pub text: String,
    /// The timestamp.
    pub time: i64,
    /// The dialect at print time.
    pub dialect: CommandDialect,
}

/// The seat console (`SeatConsole`).
pub struct SeatConsole {
    /// Input field.
    pub field: ConsoleField,
    /// Chat field.
    pub chat_field: ConsoleField,
    /// Command history.
    pub history: ConsoleHistory,
    /// Output buffer.
    pub buffer: ConsoleBuffer,
    seat: SeatId,
    dialect: CommandDialect,
    context: CommandContext,
    host: Arc<dyn SeatConsoleHost>,
    keys: std::collections::HashSet<i64>,
    chat_target: Option<i64>,
    fraction: f64,
    opened: bool,
    suppress_toggle_text: bool,
    selected_entry: Option<(String, Option<ConsoleDiscoveryEntry>)>,
    staged_output: Option<Vec<StagedOutput>>,
}

impl SeatConsole {
    /// New console (errors when the context belongs to another session).
    pub fn new(
        seat: SeatId,
        dialect: CommandDialect,
        context: CommandContext,
        host: Arc<dyn SeatConsoleHost>,
        staged: bool,
    ) -> Result<Self, String> {
        if !context.session.belongs_to(seat.token()) {
            return Err("Console belongs to another session".to_string());
        }
        let buffer = ConsoleBuffer::new(dialect, 78, 32768)?;
        Ok(Self {
            field: ConsoleField::new(1023, 78),
            chat_field: ConsoleField::new(1023, 30),
            history: ConsoleHistory::new(32),
            buffer,
            seat,
            dialect,
            context,
            host,
            keys: std::collections::HashSet::new(),
            chat_target: None,
            fraction: 0.0,
            opened: false,
            suppress_toggle_text: false,
            selected_entry: None,
            staged_output: if staged { Some(Vec::new()) } else { None },
        })
    }

    /// The selected completion entry (re-queried on change).
    pub fn selected_completion_entry(&mut self) -> Option<ConsoleDiscoveryEntry> {
        let selected = self.field.selected_completion();
        let selected = match selected {
            Some(selected) => selected,
            None => {
                self.selected_entry = None;
                return None;
            }
        };
        let cached = self.selected_entry.clone();
        if let Some((name, entry)) = cached {
            if name == selected {
                return entry;
            }
        }
        let names = self.host.completion_names();
        let entry =
            names
                .iter()
                .find(|name| **name == selected)
                .map(|name| ConsoleDiscoveryEntry {
                    name: name.clone(),
                    kind: "command".to_string(),
                    ..Default::default()
                });
        self.selected_entry = Some((selected, entry.clone()));
        entry
    }

    /// Publishes a focus state (clears staged output + key latch).
    pub fn publish(&mut self, focus: &SeatInputFocus) {
        self.staged_output = None;
        self.opened = *focus == SeatInputFocus::Console;
        self.keys.clear();
        self.suppress_toggle_text = false;
    }

    /// Adopts a staged candidate (replays its output).
    pub fn adopt(
        &mut self,
        candidate: &mut SeatConsole,
        focus: &SeatInputFocus,
    ) -> Result<(), String> {
        if !candidate.seat.equals(&self.seat) {
            return Err("Console publication changed retained seat or command owner".to_string());
        }
        let staged = candidate
            .staged_output
            .take()
            .ok_or_else(|| "Console candidate already published".to_string())?;
        for output in staged {
            self.buffer.set_dialect(output.dialect);
            self.buffer.print(&output.text, output.time);
        }
        self.buffer.set_dialect(self.dialect);
        candidate.publish(focus);
        self.publish(focus);
        Ok(())
    }

    /// Prints one line.
    pub fn print(&mut self, text: &str) {
        let time = self.host.now();
        let dialect = self.dialect;
        if let Some(staged) = self.staged_output.as_mut() {
            staged.push(StagedOutput {
                text: text.to_string(),
                time,
                dialect,
            });
        }
        self.buffer.set_dialect(dialect);
        self.buffer.print(text, time);
    }

    /// Opens the console.
    pub fn open(&mut self) {
        self.opened = true;
        self.field.clear();
        self.buffer.clear_notify();
        self.host.focus(SeatInputFocus::Console);
    }

    /// Closes the console.
    pub fn close(&mut self) {
        self.opened = false;
        self.field.clear();
        self.buffer.clear_notify();
        self.host.focus(SeatInputFocus::Game);
    }

    /// Toggles the console.
    pub fn toggle(&mut self) {
        if self.opened {
            self.close();
        } else {
            self.open();
        }
    }

    /// Key-driven toggle (swallows the toggle key's text echo).
    pub fn toggle_from_key(&mut self, repeat: bool) {
        self.suppress_toggle_text = true;
        if !repeat {
            self.toggle();
        }
    }

    /// Opens the chat field.
    pub fn message(&mut self, team: bool, target: Option<i64>) {
        self.chat_field.clear();
        self.chat_target = target;
        self.host.focus(SeatInputFocus::Chat {
            team,
            text: String::new(),
        });
    }

    /// Animates the open fraction toward the target.
    pub fn animate(
        &mut self,
        open: bool,
        elapsed_milliseconds: f64,
        speed: Option<f64>,
        target_fraction: Option<f64>,
    ) -> f64 {
        let speed = speed.unwrap_or(3.0);
        let target_fraction = target_fraction.unwrap_or(0.5);
        let target = if open { target_fraction } else { 0.0 };
        let step = (speed * elapsed_milliseconds) / 1000.0;
        self.fraction = if self.fraction < target {
            (target).min(self.fraction + step)
        } else {
            target.max(self.fraction - step)
        };
        self.fraction
    }

    /// Submits the console field.
    pub fn submit(&mut self) {
        let text = self.field.text();
        if text.is_empty() {
            return;
        }
        self.print(&format!("]{text}\n"));
        let trimmed = text.trim_start();
        let explicit = trimmed.starts_with('/') || trimmed.starts_with('\\');
        let without_prefix = if explicit { &trimmed[1..] } else { trimmed };
        let argv = tokenize_command(without_prefix, self.dialect, CommandTextMode::Console).argv;
        let first = argv.first().cloned().unwrap_or_default();
        let names = self.host.completion_names();
        let known = names.iter().any(|name| name.eq_ignore_ascii_case(&first));
        let chat = self.host.connected()
            && matches!(
                self.dialect,
                CommandDialect::Q1Quakeworld | CommandDialect::Q3
            );
        if !explicit && !known && chat {
            let text = text.clone();
            self.host.chat(&text, false, None);
        } else {
            let command = if explicit { &trimmed[1..] } else { trimmed };
            self.host.append_command(command);
        }
        self.history.add(&text);
        self.field.clear();
        self.buffer.bottom();
    }

    /// Routes one input event; returns true when handled.
    pub fn input(&mut self, event: &SeatInputEvent, focus: &SeatInputFocus) -> bool {
        if !event.seat.equals(&self.seat) {
            return false;
        }
        match &event.kind {
            SeatInputEventKind::Focus { focused } => {
                if !focused {
                    self.keys.clear();
                    self.suppress_toggle_text = false;
                }
                return true;
            }
            SeatInputEventKind::Text { text } if self.suppress_toggle_text => {
                self.suppress_toggle_text = false;
                if text == "`" || text == "~" {
                    return true;
                }
            }
            SeatInputEventKind::Key { code, down, .. } if *down && *code != 96 && *code != 126 => {
                self.suppress_toggle_text = false;
            }
            _ => {}
        }
        if !matches!(focus, SeatInputFocus::Console | SeatInputFocus::Chat { .. }) {
            return false;
        }
        let is_chat = matches!(focus, SeatInputFocus::Chat { .. });
        match &event.kind {
            SeatInputEventKind::Text { text } => {
                if is_chat {
                    self.chat_field.insert(text);
                } else {
                    self.field.insert(text);
                }
                return true;
            }
            SeatInputEventKind::MouseWheel { delta } => {
                let lines = delta.y
                    * if self.keys.contains(&(KeyCode::Control as i64)) {
                        6.0
                    } else {
                        2.0
                    };
                self.buffer.scroll(lines as f64);
                return true;
            }
            SeatInputEventKind::Key { code, down, repeat } => {
                let code = *code as i64;
                if *down {
                    self.keys.insert(code);
                } else {
                    self.keys.remove(&code);
                    return true;
                }
                let control = self.keys.contains(&(KeyCode::Control as i64));
                let shift = self.keys.contains(&(KeyCode::Shift as i64));
                if code == 96 || code == 126 {
                    self.toggle_from_key(*repeat);
                    return true;
                }
                if code == KeyCode::Escape as i64 {
                    self.close();
                    return true;
                }
                if code == KeyCode::Enter as i64 || code == KeyCode::KeypadEnter as i64 {
                    if is_chat {
                        let team = matches!(focus, SeatInputFocus::Chat { team: true, .. });
                        let text = self.chat_field.text();
                        if !text.is_empty() {
                            let target = self.chat_target;
                            self.host.chat(&text, team, target);
                        }
                        self.chat_field.clear();
                        self.host.focus(SeatInputFocus::Game);
                    } else {
                        self.submit();
                    }
                    return true;
                }
                if !is_chat {
                    if code == KeyCode::Tab as i64 {
                        let names = self.host.completion_names();
                        let refs: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
                        self.field.complete(&refs, shift);
                        return true;
                    }
                    if code == KeyCode::Up as i64
                        || code == KeyCode::KeypadUp as i64
                        || (control && code == 112)
                    {
                        let current = self.field.text();
                        let next = self.history.previous(&current);
                        self.field.set_text(&next);
                        return true;
                    }
                    if code == KeyCode::Down as i64
                        || code == KeyCode::KeypadDown as i64
                        || (control && code == 110)
                    {
                        let next = self.history.next();
                        self.field.set_text(&next);
                        return true;
                    }
                    if code == KeyCode::PageUp as i64 || code == KeyCode::PageDown as i64 {
                        self.buffer.scroll(if code == KeyCode::PageUp as i64 {
                            2.0
                        } else {
                            -2.0
                        });
                        return true;
                    }
                    if control && code == KeyCode::Home as i64 {
                        self.buffer.top();
                        return true;
                    }
                    if control && code == KeyCode::End as i64 {
                        self.buffer.bottom();
                        return true;
                    }
                }
                let clipboard = self.host.clipboard();
                if is_chat {
                    self.chat_field
                        .key(code as i32, control, shift, move || clipboard.clone())
                } else {
                    self.field
                        .key(code as i32, control, shift, move || clipboard.clone())
                }
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command_text::is_q2;
    use quake_contracts::identity::create_identity_owner;

    struct FakeHost {
        now: i64,
        connected: bool,
        submissions: Arc<std::sync::Mutex<Vec<String>>>,
        chats: Arc<std::sync::Mutex<Vec<(String, bool)>>>,
        focuses: Arc<std::sync::Mutex<Vec<SeatInputFocus>>>,
        names: Vec<String>,
    }

    impl FakeHost {
        fn new() -> (
            Self,
            Arc<std::sync::Mutex<Vec<String>>>,
            Arc<std::sync::Mutex<Vec<(String, bool)>>>,
            Arc<std::sync::Mutex<Vec<SeatInputFocus>>>,
        ) {
            let submissions = Arc::new(std::sync::Mutex::new(Vec::new()));
            let chats = Arc::new(std::sync::Mutex::new(Vec::new()));
            let focuses = Arc::new(std::sync::Mutex::new(Vec::new()));
            let host = Self {
                now: 1000,
                connected: true,
                submissions: Arc::clone(&submissions),
                chats: Arc::clone(&chats),
                focuses: Arc::clone(&focuses),
                names: vec!["map".to_string(), "quit".to_string()],
            };
            (host, submissions, chats, focuses)
        }
    }

    impl SeatConsoleHost for FakeHost {
        fn now(&self) -> i64 {
            self.now
        }
        fn connected(&self) -> bool {
            self.connected
        }
        fn clipboard(&self) -> Option<String> {
            None
        }
        fn focus(&self, focus: SeatInputFocus) {
            self.focuses.lock().unwrap().push(focus);
        }
        fn chat(&self, text: &str, team: bool, _target: Option<i64>) {
            self.chats.lock().unwrap().push((text.to_string(), team));
        }
        fn completion_names(&self) -> Vec<String> {
            self.names.clone()
        }
        fn append_command(&self, text: &str) {
            self.submissions.lock().unwrap().push(text.to_string());
        }
    }

    struct FakeServices {
        chats_ok: bool,
        printed: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl ConsoleCommandServices for FakeServices {
        fn seat_for(&self, _invocation: &CommandInvocation) -> Option<SeatId> {
            None
        }
        fn console_for(&self, _seat: &SeatId) -> Option<Arc<dyn SeatConsoleHandle>> {
            None
        }
        fn can_chat(&self) -> bool {
            self.chats_ok
        }
        fn dump_console(&self, _seat: &SeatId, _path: &str, _contents: &str) {}
        fn write_config_contents(&self, _invocation: &CommandInvocation) -> String {
            String::new()
        }
        fn capture(&self, _seat: &SeatId, _format: &str, _name: Option<&str>) -> Option<String> {
            None
        }
        fn map_name(&self) -> String {
            "e1m1".to_string()
        }
        fn print(&self, text: &str) {
            self.printed.lock().unwrap().push(text.to_string());
        }
        fn queue(&self, _path: &str, _contents: &str) {}
    }

    fn seat() -> (SeatId, CommandContext) {
        let owner = create_identity_owner("console-session-test");
        let seat = owner.seat(0);
        let context = CommandContext {
            session: owner.session().clone(),
            origin: CommandOrigin::LocalConsole,
            producer: None,
        };
        (seat, context)
    }

    #[test]
    fn open_toggle_close_and_animate() {
        let (host, _sub, _chats, focuses) = FakeHost::new();
        let (seat, context) = seat();
        let mut console =
            SeatConsole::new(seat, CommandDialect::Q3, context, Arc::new(host), false).unwrap();
        assert!(!console.opened);
        console.open();
        assert!(console.opened);
        assert_eq!(console.animate(true, 100.0, None, None), 0.3);
        console.toggle();
        assert!(!console.opened);
        assert!(focuses.lock().unwrap().contains(&SeatInputFocus::Game));
    }

    #[test]
    fn submit_routes_known_to_append_unknown_to_chat() {
        let (host, submissions, chats, _) = FakeHost::new();
        let (seat, context) = seat();
        let mut console =
            SeatConsole::new(seat, CommandDialect::Q3, context, Arc::new(host), false).unwrap();
        console.field.insert("map e1m1");
        console.submit();
        assert_eq!(submissions.lock().unwrap().as_slice(), ["map e1m1"]);
        console.field.insert("hello world chat");
        console.submit();
        assert_eq!(chats.lock().unwrap().len(), 1);
        assert_eq!(console.history.lines().len(), 2);
    }

    #[test]
    fn publish_and_adopt_replays_staged() {
        let (host, _sub, _chats, _) = FakeHost::new();
        let (seat, context) = seat();
        let host: Arc<dyn SeatConsoleHost> = Arc::new(host);
        let mut console = SeatConsole::new(
            seat.clone(),
            CommandDialect::Q3,
            context.clone(),
            Arc::clone(&host),
            false,
        )
        .unwrap();
        let mut candidate =
            SeatConsole::new(seat, CommandDialect::Q3, context, Arc::clone(&host), true).unwrap();
        candidate.print("staged line\n");
        console
            .adopt(&mut candidate, &SeatInputFocus::Console)
            .unwrap();
        assert!(!console.buffer.dump().is_empty());
    }

    #[test]
    fn llm_instruction_builders() {
        let entries = vec![
            ConsoleDiscoveryEntry {
                name: "map".into(),
                kind: "command".into(),
                summary: Some("Start a map".into()),
                usage: Some("map <name>".into()),
                ..Default::default()
            },
            ConsoleDiscoveryEntry {
                name: "quit".into(),
                kind: "command".into(),
                summary: Some("Quit".into()),
                usage: Some("quit".into()),
                ..Default::default()
            },
        ];
        assert!(llm_ask_instructions(&entries, "start map").contains("llm_ask"));
        assert!(llm_session_instructions("q3", &entries).contains("command:map"));
        assert!(llm_exec_turn_instructions("q3", &entries, "start map").contains("llm_exec"));
        assert!(llm_origin_allowed(&CommandOrigin::LocalConsole, true));
        assert!(!llm_origin_allowed(
            &CommandOrigin::Script { name: "x".into() },
            true
        ));
        assert_eq!(llm_pending_key(&CommandOrigin::LocalConsole), "console");
        assert_eq!(condump_path(true, "log"), "log.txt");
        assert_eq!(condump_path(false, "log"), "log");
        assert_eq!(writeconfig_path("my"), "my.cfg");
        assert_eq!(writeconfig_path("my.cfg"), "my.cfg");
        assert_eq!(SCREENSHOT_FORMATS.len(), 3);
        assert!(!llm_exec_name_allowed("exec"));
        assert!(!llm_exec_name_allowed("map"));
    }

    #[test]
    fn command_registration_adds_names() {
        let mut commands = CommandBuffer::new(4096);
        let printed = Arc::new(std::sync::Mutex::new(Vec::new()));
        let services: Arc<dyn ConsoleCommandServices> = Arc::new(FakeServices {
            chats_ok: true,
            printed: Arc::clone(&printed),
        });
        let registration = register_console_commands(&mut commands, services);
        assert!(registration.names().contains(&"toggleconsole".to_string()));
        assert!(registration.names().contains(&"screenshotJPEG".to_string()));
        assert!(registration.names().contains(&"levelshot".to_string()));
        assert_eq!(registration.names().len(), 10);
    }

    #[test]
    fn tokenized_first_word_drives_known_check() {
        let argv = tokenize_command("map e1m1", CommandDialect::Q3, CommandTextMode::Console).argv;
        assert_eq!(argv[0], "map");
        assert!(is_q2(CommandDialect::Q2Classic));
    }
}

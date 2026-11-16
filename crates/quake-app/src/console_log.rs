// SPDX-License-Identifier: GPL-2.0-or-later
//! Console log cvar registration.
//! Port of `src/app/bootstrap/console-log.ts` (`registerConsoleLogCvar`).
//!
//! Quake II and Quake III keep the `logfile` variable; Q1 dialects and
//! registries that already have it are untouched.

use quake_contracts::common::CommandDialect;
use quake_core::cvars::{CvarFlag, CvarRegistry};
use quake_core::user_file_store::{UserFileStore, WritableBinaryFile, WritableFileMode};

/// `registerConsoleLogCvar`.
/// `consoleLogMode` in `console-log.ts`: 0 none, 1 append, 2 append and
/// flush every write. Q2/Q3 read the `logfile` variable; Q1 (WinQuake)
/// asks with the `-condebug` launch flag, which flushes each line.
pub fn console_log_mode(cvars: Option<&CvarRegistry>, console_debug: bool) -> i32 {
    if let Some(cvars) = cvars {
        if let Some(variable) = cvars.get("logfile") {
            return variable.integer_value;
        }
    }
    if console_debug {
        match cvars {
            None => 2,
            Some(cvars) if matches!(
                cvars.dialect,
                CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
            ) =>
            {
                2
            }
            _ => 0,
        }
    } else {
        0
    }
}

/// One append-only log file kept open between writes and reopened when
/// its name or sync mode changes (`AppendLog` in `console-log.ts`).
/// The engine's console log (`qconsole.log`) and the game's log
/// (`games.log`) are both instances; the owner supplies the folder.
pub struct AppendLog {
    open: Option<WritableBinaryFile>,
    name: Option<String>,
    sync: bool,
}

impl AppendLog {
    /// New log with no file open.
    pub fn new() -> Self {
        Self {
            open: None,
            name: None,
            sync: false,
        }
    }

    /// Appends `text` to `name` in `root`; `false` when the file could
    /// not be opened.
    pub fn write(&mut self, root: &str, name: &str, sync: bool, text: &str) -> bool {
        let reopen = match (&self.open, &self.name) {
            (Some(_), Some(open_name)) => open_name != name || self.sync != sync,
            _ => true,
        };
        if reopen {
            self.close();
            let mode = if sync {
                WritableFileMode::AppendSync
            } else {
                WritableFileMode::Append
            };
            let store = UserFileStore::new(root.to_string());
            match store.open(name, mode, |_| {}) {
                Ok(Some(file)) => {
                    self.open = Some(file);
                    self.name = Some(name.to_string());
                    self.sync = sync;
                }
                Ok(None) => return false,
                Err(_) => return false,
            }
        }
        if let Some(file) = self.open.as_mut() {
            let _ = file.write(text.as_bytes());
        }
        true
    }

    /// Closes the open file, if any (idempotent).
    pub fn close(&mut self) {
        if let Some(mut file) = self.open.take() {
            file.close();
        }
        self.name = None;
    }

    /// Whether a file is currently open.
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }
}

impl Default for AppendLog {
    fn default() -> Self {
        Self::new()
    }
}

/// The console log shared by every application type: the owner supplies
/// its mode and its game folder (`ConsoleLog` in `console-log.ts`).
pub struct ConsoleLog<M: FnMut() -> i32, R: FnMut() -> String> {
    log: AppendLog,
    mode: M,
    root: R,
}

impl<M: FnMut() -> i32, R: FnMut() -> String> ConsoleLog<M, R> {
    /// New log with owner-supplied mode and folder closures.
    pub fn new(mode: M, root: R) -> Self {
        Self {
            log: AppendLog::new(),
            mode,
            root,
        }
    }

    /// Writes to `qconsole.log` in the owner folder; mode `0` closes
    /// the log and writes nothing.
    pub fn write(&mut self, text: &str) {
        let mode = (self.mode)();
        if mode == 0 {
            self.log.close();
        } else {
            let root = (self.root)();
            self.log.write(&root, "qconsole.log", mode >= 2, text);
        }
    }

    /// Closes the underlying log file.
    pub fn close(&mut self) {
        self.log.close();
    }
}

/// Minimal print surface for console-log host wrapping
/// (`ApplicationHost` in TS `application.ts`; `hostWithConsoleLog`
/// only touches `print`).
pub trait PrintHost {
    /// Prints console text.
    fn print(&mut self, text: &str);
}

/// `ApplicationHost` wrapper that fans every `print` out to a log
/// callback before the wrapped host (`hostWithConsoleLog` in
/// `console-log.ts`).
pub struct HostWithConsoleLog<H: PrintHost, F: FnMut(&str)> {
    host: H,
    log: F,
}

impl<H: PrintHost, F: FnMut(&str)> HostWithConsoleLog<H, F> {
    /// Wraps `host` so each `print` also goes to `log` first.
    pub fn new(host: H, log: F) -> Self {
        Self { host, log }
    }

    /// The wrapped host.
    pub fn inner(&self) -> &H {
        &self.host
    }

    /// The wrapped host mutably.
    pub fn inner_mut(&mut self) -> &mut H {
        &mut self.host
    }
}

impl<H: PrintHost, F: FnMut(&str)> PrintHost for HostWithConsoleLog<H, F> {
    fn print(&mut self, text: &str) {
        (self.log)(text);
        self.host.print(text);
    }
}

/// `hostWithConsoleLog` in `console-log.ts`.
pub fn host_with_console_log<H: PrintHost, F: FnMut(&str)>(host: H, log: F) -> HostWithConsoleLog<H, F> {
    HostWithConsoleLog::new(host, log)
}

pub fn register_console_log_cvar(cvars: &mut CvarRegistry) {
    let is_q1 = matches!(
        cvars.dialect,
        CommandDialect::Q1Netquake | CommandDialect::Q1Quakeworld
    );
    if is_q1 || cvars.get("logfile").is_some() {
        return;
    }
    let is_q2 = matches!(
        cvars.dialect,
        CommandDialect::Q2Classic | CommandDialect::Q2Rerelease
    );
    cvars.register("logfile", "0", if is_q2 { 0 } else { CvarFlag::Temporary.as_u32() });
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::common::{CommandContext, CommandOrigin};
    use quake_contracts::identity::create_identity_owner;

    fn registry(dialect: CommandDialect) -> CvarRegistry {
        let owner = create_identity_owner("test");
        CvarRegistry::new(
            dialect,
            CommandContext {
                session: owner.session().clone(),
                origin: CommandOrigin::LocalConsole,
                producer: None,
            },
        )
    }

    #[test]
    fn skips_q1_dialects() {
        let mut cvars = registry(CommandDialect::Q1Netquake);
        register_console_log_cvar(&mut cvars);
        assert!(cvars.get("logfile").is_none());
        let mut cvars = registry(CommandDialect::Q1Quakeworld);
        register_console_log_cvar(&mut cvars);
        assert!(cvars.get("logfile").is_none());
    }

    #[test]
    fn registers_for_q2_and_q3() {
        let mut cvars = registry(CommandDialect::Q2Classic);
        register_console_log_cvar(&mut cvars);
        assert_eq!(cvars.get("logfile").map(|c| c.value), Some("0".to_string()));
        let mut cvars = registry(CommandDialect::Q3);
        register_console_log_cvar(&mut cvars);
        assert_eq!(cvars.get("logfile").map(|c| c.value), Some("0".to_string()));
    }

    #[test]
    fn keeps_existing_logfile() {
        let mut cvars = registry(CommandDialect::Q3);
        cvars.register("logfile", "2", 0);
        register_console_log_cvar(&mut cvars);
        assert_eq!(cvars.get("logfile").map(|c| c.value), Some("2".to_string()));
    }
}

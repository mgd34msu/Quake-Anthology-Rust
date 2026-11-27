// SPDX-License-Identifier: GPL-2.0-or-later
//! One linked library's logger, independent of its setup and
//! map allocations. Port of `bots/behavior/library/log.ts`
//! (ported from `code/botlib/l_log.c`).

use std::cell::RefCell;
use std::rc::Rc;

use quake_persistence::save_value::SaveReader;

use super::libvars::BotLibVars;
use super::SharedOrBorrowed;

fn f(value: f64) -> f64 {
    value as f32 as f64
}

#[allow(dead_code)]
fn f32_value(value: f64) -> f64 {
    if !value.is_finite() {
        panic!("Bot observation time must be finite");
    }
    value as f32 as f64
}

/// Staged log stream (host file).
pub trait BotLogStream {
    fn write(&mut self, bytes: &[u8]) -> Result<(), String>;
    fn flush(&mut self) -> Result<(), String>;
    fn close(&mut self) -> Result<(), String>;
    fn checkpoint(&self) -> Option<i64> {
        None
    }
}

/// Outcome of a single bot log I/O operation.
/// Port of `BotLogIoResult` (`{ kind: "ok" } | { kind: "failed"; error }`).
#[derive(Clone, Debug, PartialEq)]
pub enum BotLogIoResult {
    Ok,
    Failed(String),
}

impl BotLogIoResult {
    pub fn ok() -> Self {
        BotLogIoResult::Ok
    }

    pub fn failed(error: String) -> Self {
        BotLogIoResult::Failed(error)
    }

    pub fn is_ok(&self) -> bool {
        matches!(self, BotLogIoResult::Ok)
    }

    pub fn into_result(self) -> Result<(), String> {
        match self {
            BotLogIoResult::Ok => Ok(()),
            BotLogIoResult::Failed(error) => Err(error),
        }
    }

    pub fn from_result(result: Result<(), String>) -> Self {
        match result {
            Ok(()) => BotLogIoResult::Ok,
            Err(error) => BotLogIoResult::Failed(error),
        }
    }
}

/// Outcome of opening a bot log file.
/// Port of `BotLogOpenResult`
/// (`{ kind: "opened"; stream } | { kind: "failed"; error }`).
pub enum BotLogOpenResult {
    Opened(Box<dyn BotLogStream>),
    Failed(String),
}

impl BotLogOpenResult {
    pub fn opened(stream: Box<dyn BotLogStream>) -> Self {
        BotLogOpenResult::Opened(stream)
    }

    pub fn failed(error: String) -> Self {
        BotLogOpenResult::Failed(error)
    }

    pub fn into_result(self) -> Result<Box<dyn BotLogStream>, String> {
        match self {
            BotLogOpenResult::Opened(stream) => Ok(stream),
            BotLogOpenResult::Failed(error) => Err(error),
        }
    }

    pub fn from_result(result: Result<Box<dyn BotLogStream>, String>) -> Self {
        match result {
            Ok(stream) => BotLogOpenResult::Opened(stream),
            Err(error) => BotLogOpenResult::Failed(error),
        }
    }
}

/// Shared globals the logger reads. Port of `BotLogGlobals`. `BotLog`
/// flattens the same `time` into its options for host convenience; this
/// struct keeps the TS grouping available to hosts that keep globals
/// separate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BotLogGlobals {
    pub time: f64,
}

impl BotLogGlobals {
    pub fn new(time: f64) -> Self {
        BotLogGlobals { time }
    }
}

/// Write handle for the open log file (`Log_Write`-style). Port of
/// `BotLogFile` (`write(formatted: string): number | void`); `write`
/// returns the formatted length on success and -1 on stream failure.
pub trait BotLogFile {
    fn write(&mut self, formatted: &str) -> i64;
}

/// Live `BotLogFile` borrow over an open log entry. [`BotLog::file_pointer`]
/// hands this out; writing through it after the entry closed panics, like
/// the TS source FILE pointer retained by a closed log.
pub struct BotLogFileRef<'a> {
    entry: &'a mut OpenLog,
}

impl BotLogFile for BotLogFileRef<'_> {
    fn write(&mut self, formatted: &str) -> i64 {
        let bytes =
            output_bytes(formatted).expect("Bot log output requires byte-valued characters");
        match live_stream(self.entry).write(&bytes) {
            Ok(()) => formatted.chars().count() as i64,
            Err(_) => -1,
        }
    }
}

pub struct BotLogOptions<'a> {
    /// Shared library variables. BotLibrary composes BotLog with the
    /// same handle the move-state store and goal options read
    /// through, mirroring the TS source where one BotLibVars
    /// instance is shared with every reader.
    pub variables: Rc<RefCell<BotLibVars<'static>>>,
    pub time: f64,
    pub print: SharedOrBorrowed<'a, dyn Fn(u8, &str) + 'a>,
    pub open_file:
        SharedOrBorrowed<'a, dyn Fn(&str) -> Result<Box<dyn BotLogStream + 'static>, String> + 'a>,
    pub resume_file: Option<
        SharedOrBorrowed<
            'a,
            dyn Fn(&str, i64) -> Result<Box<dyn BotLogStream + 'static>, String> + 'a,
        >,
    >,
}

impl<'a> BotLogOptions<'a> {
    /// The `globals.time` half of these options as a [`BotLogGlobals`].
    pub fn globals(&self) -> BotLogGlobals {
        BotLogGlobals { time: self.time }
    }

    /// Builder: set the time from a [`BotLogGlobals`].
    pub fn with_globals(mut self, globals: BotLogGlobals) -> Self {
        self.time = globals.time;
        self
    }
}

struct OpenLog {
    stream: Option<Box<dyn BotLogStream>>,
    file_present: bool,
}

pub struct BotLog<'a> {
    options_variables: Rc<RefCell<BotLibVars<'static>>>,
    time: f64,
    print: SharedOrBorrowed<'a, dyn Fn(u8, &str) + 'a>,
    open_file:
        SharedOrBorrowed<'a, dyn Fn(&str) -> Result<Box<dyn BotLogStream + 'static>, String> + 'a>,
    resume_file: Option<
        SharedOrBorrowed<
            'a,
            dyn Fn(&str, i64) -> Result<Box<dyn BotLogStream + 'static>, String> + 'a,
        >,
    >,
    current: Option<OpenLog>,
    filename: String,
    opened_filename: String,
    numwrites: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BotLogSaveState {
    Closed,
    ClosedRetained,
    Open { position: i64 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct BotLogCheckpoint {
    pub filename: String,
    pub opened_filename: String,
    pub numwrites: i64,
    pub state: BotLogSaveState,
}

fn live_stream(entry: &mut OpenLog) -> &mut Box<dyn BotLogStream> {
    entry
        .stream
        .as_mut()
        .expect("Bot log source FILE is closed but its pointer is retained")
}

fn output_bytes(formatted: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::with_capacity(formatted.len());
    for (index, character) in formatted.chars().enumerate() {
        let byte = character as u32;
        if byte > 255 {
            return Err("Bot log output requires byte-valued characters".to_string());
        }
        bytes.push(byte as u8);
        let _ = index;
    }
    Ok(bytes)
}

fn filename_string(filename: &str) -> Result<String, String> {
    let nul = filename.find('\0');
    let name = match nul {
        Some(index) => &filename[..index],
        None => filename,
    };
    for character in name.chars() {
        if character as u32 > 255 {
            return Err("Bot log filename requires byte-valued characters before NUL".to_string());
        }
    }
    Ok(name.to_string())
}

fn source_integer(value: f64) -> Result<i32, String> {
    let integer = value.trunc();
    if !integer.is_finite() || integer < -2147483648.0 || integer > 2147483647.0 {
        return Err(
            "Log_WriteTimeStamped: source float-to-int conversion is undefined".to_string(),
        );
    }
    Ok(integer as i32)
}

fn checked_integer_arithmetic(value: i64) -> Result<i32, String> {
    if !(-2147483648..=2147483647).contains(&value) {
        return Err("Log_WriteTimeStamped: source signed arithmetic would overflow".to_string());
    }
    Ok(value as i32)
}

fn two_digits(value: i32) -> String {
    if value < 0 {
        format!("-{}", -value)
    } else {
        format!("{:02}", value)
    }
}

impl<'a> BotLog<'a> {
    pub fn new(options: BotLogOptions<'a>) -> Self {
        BotLog {
            options_variables: options.variables,
            time: options.time,
            print: options.print,
            open_file: options.open_file,
            resume_file: options.resume_file,
            current: None,
            filename: String::new(),
            opened_filename: String::new(),
            numwrites: 0,
        }
    }

    pub fn capture_save_state(&mut self) -> Result<BotLogCheckpoint, String> {
        let entry = self.current.as_mut();
        match entry {
            None => Ok(BotLogCheckpoint {
                filename: self.filename.clone(),
                opened_filename: self.opened_filename.clone(),
                numwrites: self.numwrites,
                state: BotLogSaveState::Closed,
            }),
            Some(entry) if entry.stream.is_none() => Ok(BotLogCheckpoint {
                filename: self.filename.clone(),
                opened_filename: self.opened_filename.clone(),
                numwrites: self.numwrites,
                state: BotLogSaveState::ClosedRetained,
            }),
            Some(entry) => {
                let stream = entry.stream.as_mut().expect("open stream");
                let Some(position) = stream.checkpoint() else {
                    return Err(
                        "Active bot log stream does not support continuation checkpoints"
                            .to_string(),
                    );
                };
                if position < 0 {
                    return Err("Bot log stream returned an invalid byte position".to_string());
                }
                Ok(BotLogCheckpoint {
                    filename: self.filename.clone(),
                    opened_filename: self.opened_filename.clone(),
                    numwrites: self.numwrites,
                    state: BotLogSaveState::Open { position },
                })
            }
        }
    }

    pub fn restore_save_state(&mut self, value: &serde_json::Value) -> Result<(), String> {
        if self.current.is_some() {
            return Err("Log restore requires an empty owner".to_string());
        }
        fn err<T>(
            result: Result<T, quake_persistence::save_value::SaveFormatError>,
        ) -> Result<T, String> {
            result.map_err(|error| error.to_string())
        }
        let reader = SaveReader::with_path(value, "bot.log");
        let state = err(reader.field("state"))?;
        let kind = err(state
            .field("kind")
            .and_then(|field| field.choice(&["closed", "closed-retained", "open"])))?;
        let filename = err(reader.field("filename")).and_then(|field| err(field.string()))?;
        let opened_filename =
            err(reader.field("openedFilename")).and_then(|field| err(field.string()))?;
        let numwrites = err(reader.field("numwrites")).and_then(|field| err(field.integer(0)))?;
        if filename.len() > 1024
            || filename_string(&filename)
                .map(|s| s != filename)
                .unwrap_or(true)
            || filename_string(&opened_filename)
                .map(|s| s != opened_filename)
                .unwrap_or(true)
            || numwrites > 2147483647
        {
            return Err("bot.log: invalid log state".to_string());
        }
        let mut entry: Option<OpenLog> = None;
        match kind.as_str() {
            "closed-retained" => {
                entry = Some(OpenLog {
                    stream: None,
                    file_present: true,
                });
            }
            "open" => {
                let position =
                    err(state.field("position")).and_then(|field| err(field.integer(0)))?;
                if opened_filename.is_empty()
                    || filename != opened_filename.chars().take(1024).collect::<String>()
                {
                    return Err("bot.log: invalid active log filename".to_string());
                }
                let Some(resume) = self.resume_file.as_ref() else {
                    return Err(
                        "bot.log: active log continuation requires a resumable file host"
                            .to_string(),
                    );
                };
                let stream = resume(&opened_filename, position)?;
                entry = Some(OpenLog {
                    stream: Some(stream),
                    file_present: true,
                });
            }
            _ => {}
        }
        self.current = entry;
        self.filename = filename;
        self.opened_filename = opened_filename;
        self.numwrites = numwrites;
        Ok(())
    }

    fn create_entry(stream: Option<Box<dyn BotLogStream>>) -> OpenLog {
        OpenLog {
            stream,
            file_present: true,
        }
    }

    pub fn open(&mut self, filename: Option<&str>) -> Result<(), String> {
        if self.options_variables.borrow_mut().value("log", "0") == 0.0 {
            return Ok(());
        }
        let name = match filename {
            None => String::new(),
            Some(name) => filename_string(name)?,
        };
        if name.is_empty() {
            (self.print)(1, "openlog <filename>\n");
            return Ok(());
        }
        if self.current.is_some() {
            (self.print)(
                3,
                &format!("log file {} is already opened\n", self.stored_filename()?),
            );
            return Ok(());
        }
        let opened = (self.open_file)(&name);
        let stream = match opened {
            Ok(stream) => stream,
            Err(error) => {
                return self.print_outcome(
                    3,
                    &format!("can't open the log file {}\n", name),
                    Err(error),
                );
            }
        };
        self.current = Some(Self::create_entry(Some(stream)));
        self.filename = name.chars().take(1024).collect();
        self.opened_filename = name.clone();
        // The source has already opened/truncated and copied its
        // fixed name buffer.
        (self.print)(1, &format!("Opened log {}\n", self.stored_filename()?));
        Ok(())
    }

    pub fn close(&mut self) -> Result<(), String> {
        let Some(entry) = self.current.as_mut() else {
            return Ok(());
        };
        if entry.stream.is_none() {
            panic!("Bot log source FILE is closed but its pointer is retained");
        }
        let result = live_stream(entry).close();
        let stream = self.current.as_mut().expect("open log").stream.take();
        drop(stream);
        let ok = result.is_ok();
        if ok {
            self.current = None;
        }
        // Failed close retains the entry like the source.
        let name_result = self.stored_filename();
        match (result, name_result) {
            (Ok(()), Ok(name)) => {
                (self.print)(1, &format!("Closed log {}\n", name));
                Ok(())
            }
            (Ok(()), Err(error)) => Err(error),
            (Err(close_error), Ok(name)) => {
                let printed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    (self.print)(3, &format!("can't close log file {}\n", name));
                }));
                match printed {
                    Ok(()) => Err(close_error),
                    Err(_) => Err("Bot log close and diagnostic failed".to_string()),
                }
            }
            (Err(_), Err(_)) => Err("Bot log close and diagnostic failed".to_string()),
        }
    }

    pub fn set_time(&mut self, time: f64) {
        self.time = time;
    }

    pub fn time(&self) -> f64 {
        self.time
    }

    pub fn shutdown(&mut self) -> Result<(), String> {
        self.close()
    }

    pub fn dispose_resources(&mut self) -> Result<(), String> {
        let Some(mut entry) = self.current.take() else {
            return Ok(());
        };
        entry.file_present = false;
        match entry.stream.take() {
            Some(mut stream) => stream.close(),
            None => Ok(()),
        }
    }

    pub fn write(&mut self, formatted: &str) {
        if self.current.is_none() {
            return;
        }
        let bytes = output_bytes(formatted).expect("Bot log output bytes");
        let entry = self.current.as_mut().expect("open log");
        live_stream(entry).write(&bytes).expect("log write");
        live_stream(entry).flush().expect("log flush");
    }

    pub fn write_time_stamped(&mut self, formatted: &str) {
        if self.current.is_none() {
            return;
        }
        let time = f(self.time);
        let hours = source_integer(f(f(time / 60.0) / 60.0)).expect("hours");
        let minutes = source_integer(f(time / 60.0)).expect("minutes");
        let seconds = source_integer(time).expect("seconds");
        let centiseconds = source_integer(f(time * 100.0)).expect("centiseconds");
        let whole_centiseconds = checked_integer_arithmetic(seconds as i64 * 100).expect("whole");
        let fraction = checked_integer_arithmetic(centiseconds as i64 - whole_centiseconds as i64)
            .expect("fraction");
        let prefix = format!(
            "{}   {}:{}:{}:{}   ",
            self.numwrites,
            two_digits(hours),
            two_digits(minutes),
            two_digits(seconds),
            two_digits(fraction)
        );
        {
            let entry = self.current.as_mut().expect("open log");
            let prefix_bytes = output_bytes(&prefix).expect("prefix bytes");
            live_stream(entry)
                .write(&prefix_bytes)
                .expect("prefix write");
        }
        {
            let entry = self.current.as_mut().expect("open log");
            let formatted_bytes = output_bytes(formatted).expect("formatted bytes");
            live_stream(entry)
                .write(&formatted_bytes)
                .expect("formatted write");
        }
        {
            let entry = self.current.as_mut().expect("open log");
            live_stream(entry).write(&[13, 10]).expect("crlf write");
        }
        if self.numwrites == 2147483647 {
            panic!("Log_WriteTimeStamped: source numwrites increment would overflow");
        }
        self.numwrites += 1;
        {
            let entry = self.current.as_mut().expect("open log");
            live_stream(entry).flush().expect("log flush");
        }
    }

    /// Port of `filePointer()`: the live `BotLogFile` for the open log,
    /// or `None` when no log entry is current.
    pub fn file_pointer(&mut self) -> Option<BotLogFileRef<'_>> {
        let entry = self.current.as_mut()?;
        Some(BotLogFileRef { entry })
    }

    /// The logger's current globals (`time`).
    pub fn globals(&self) -> BotLogGlobals {
        BotLogGlobals { time: self.time }
    }

    pub fn set_globals(&mut self, globals: BotLogGlobals) {
        self.time = globals.time;
    }

    pub fn file_present(&self) -> bool {
        self.current
            .as_ref()
            .map(|entry| entry.file_present)
            .unwrap_or(false)
    }

    pub fn flush(&mut self) {
        if let Some(entry) = self.current.as_mut() {
            live_stream(entry).flush().expect("log flush");
        }
    }

    fn stored_filename(&self) -> Result<String, String> {
        if self.filename.len() == 1024 {
            return Err("Log_Open: source stored filename is not NUL-terminated".to_string());
        }
        Ok(self.filename.clone())
    }

    fn print_outcome(
        &self,
        severity: u8,
        text: &str,
        result: Result<(), String>,
    ) -> Result<(), String> {
        let printed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            (self.print)(severity, text);
        }));
        match printed {
            Ok(()) => result,
            Err(payload) => match result {
                Err(_) => Err("Bot log I/O and diagnostic failed".to_string()),
                Ok(()) => std::panic::resume_unwind(payload),
            },
        }
    }
}

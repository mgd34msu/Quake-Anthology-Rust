// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot source loading from id Software's `botlib/l_script.c` and
//! `l_precomp.c`. Port of `bots/behavior/library/script-sources.ts`
//! (ported from `code/botlib/l_script.c`).
//!
//! Reader engines keep a reader-local session arena for their
//! heap so the handle table never aliases the shared storage
//! memory; save-state capture/restore is ported (each entry
//! embeds its own arena image; the TS shares one arena).

use std::cell::RefCell;
use std::rc::Rc;

use quake_persistence::save_value::SaveReader;

use crate::behavior::library::memory::{
    image_from_json, image_to_json, BotMemory, BotMemoryOptions,
};
use crate::legacy_script::lexer::{allocate_script_source, ScriptDiagnostic};
use crate::legacy_script::memory::ScriptMemoryAllocation;
use crate::legacy_script::preprocessor::{
    IncludeRequest, IncludeResolver, PreprocessorOptions, ScriptGlobalDefines, ScriptSource,
    ScriptSourceReader,
};
use crate::legacy_script::token_memory::ScriptTokenRecord;

pub const MAX_SOURCE_FILES: usize = 64;
pub const MAX_SOURCE_PATH: usize = 64;

/// What weight/character stores need from script sources
/// (`BotScriptReader` in the TypeScript source).
pub trait BotScriptReader {
    fn globals(&self) -> &ScriptGlobalDefines;
    fn debug_eval(&self) -> Option<Rc<dyn Fn(&str)>>;
    fn resolve_root(&mut self, path: &str) -> Option<ScriptSource>;
    fn resolve(&self, request: &IncludeRequest) -> Option<ScriptSource>;
}

fn source_string(text: &str) -> String {
    let value = match text.find('\0') {
        Some(index) => &text[..index],
        None => text,
    };
    for character in value.chars() {
        if character as u32 > 255 {
            panic!("bot source filenames must contain source bytes");
        }
    }
    value.to_string()
}

struct Shared {
    assets: Rc<dyn Fn(&str) -> Option<Vec<u8>>>,
    print: Rc<dyn Fn(i32, &str)>,
    common_print: Rc<dyn Fn(&str)>,
    debug_eval: Option<Rc<dyn Fn(&str)>>,
    memory: BotMemory<'static>,
    base_folder: String,
    terminal: bool,
}

#[derive(Clone)]
pub struct BotScriptResolver {
    shared: Rc<RefCell<Shared>>,
}

impl BotScriptResolver {
    fn require_live(shared: &Shared) {
        if shared.terminal {
            panic!("Bot script source resources have been disposed");
        }
    }

    fn bounded_path(shared: &Shared, text: &str) -> String {
        if text.len() >= 32000 {
            panic!("Com_sprintf formatted bot path exceeds its 32000-byte source buffer");
        }
        if text.len() >= MAX_SOURCE_PATH {
            (shared.common_print)(&format!(
                "Com_sprintf: overflow of {} in {}\n",
                text.len(),
                MAX_SOURCE_PATH
            ));
            Self::require_live(shared);
        }
        text.chars().take(MAX_SOURCE_PATH - 1).collect()
    }

    fn read_file(shared: &mut Shared, path: &str) -> Option<ScriptSource> {
        Self::require_live(shared);
        let filename = source_string(path);
        let joined = if shared.base_folder.is_empty() {
            filename.clone()
        } else {
            format!("{}/{}", shared.base_folder, filename)
        };
        let asset_path = Self::bounded_path(shared, &joined);
        let opened = (shared.assets)(&asset_path);
        Self::require_live(shared);
        let opened = opened?;
        let mut storage = match allocate_script_source(opened.len(), &filename, &mut shared.memory)
        {
            Ok(storage) => storage,
            Err(failure) => panic!("{failure}"),
        };
        storage.set_buffer(&opened);
        // The terminal flag cannot change while the storage
        // borrow is live; the mid-fill requireLive collapses.
        storage.compress();
        Some(ScriptSource {
            path: storage.path(),
            text: storage.text(),
        })
    }
}

impl IncludeResolver for BotScriptResolver {
    fn resolve(&self, request: &IncludeRequest) -> Option<ScriptSource> {
        let mut shared = self.shared.borrow_mut();
        Self::require_live(&shared);
        let (requested_path, include_path, system) = match request {
            IncludeRequest::Quoted {
                requested_path,
                include_path,
                ..
            } => (requested_path.clone(), include_path.clone(), false),
            IncludeRequest::System { requested_path, .. } => (requested_path.clone(), None, true),
        };
        let raw = source_string(&requested_path);
        if system && raw.len() >= MAX_SOURCE_PATH {
            panic!("PC_Directive_include system filename exceeds its 64-byte source path");
        }
        let filename: String = {
            let mut result = String::new();
            let mut previous = '\0';
            for character in raw.chars() {
                let separator = character == '\\' || character == '/';
                if separator && previous == '/' {
                    continue;
                }
                result.push(if separator { '/' } else { character });
                previous = result.chars().last().unwrap_or('\0');
            }
            result
        };
        let source = Self::read_file(&mut shared, &filename);
        if source.is_some() || system {
            return source;
        }
        let retry = source_string(include_path.as_deref().unwrap_or("")) + &filename;
        if retry.len() >= MAX_SOURCE_PATH {
            panic!("PC_Directive_include quoted retry exceeds its 64-byte source path");
        }
        Self::read_file(&mut shared, &retry)
    }
}

type StoredReader = ScriptSourceReader<'static, BotScriptResolver>;

pub struct BotScriptSources {
    shared: Rc<RefCell<Shared>>,
    globals: ScriptGlobalDefines,
    readers: Vec<Option<StoredReader>>,
    /// Count of engine diagnostics already forwarded to the
    /// host `print` callback, per handle (`report` in the
    /// TypeScript source). Restored readers initialize it past
    /// the saved entries, which were reported before the save.
    printed: Vec<usize>,
}

impl BotScriptSources {
    pub fn new(
        assets: Rc<dyn Fn(&str) -> Option<Vec<u8>>>,
        globals: ScriptGlobalDefines,
        print: Rc<dyn Fn(i32, &str)>,
        common_print: Rc<dyn Fn(&str)>,
        memory: BotMemory<'static>,
        debug_eval: Option<Rc<dyn Fn(&str)>>,
    ) -> BotScriptSources {
        BotScriptSources {
            shared: Rc::new(RefCell::new(Shared {
                assets,
                print,
                common_print,
                debug_eval,
                memory,
                base_folder: String::new(),
                terminal: false,
            })),
            globals,
            readers: (0..MAX_SOURCE_FILES).map(|_| None).collect(),
            printed: (0..MAX_SOURCE_FILES).map(|_| 0).collect(),
        }
    }

    /// Shared global defines (`readonly globals` in the TypeScript
    /// source): read access without requiring the `BotScriptReader`
    /// trait import.
    pub fn globals(&self) -> &ScriptGlobalDefines {
        &self.globals
    }

    /// Mutable access to the shared global defines so cross-crate
    /// consumers can register defines (TS `sources.globals.add(...)`
    /// mutates through the shared reference). `ScriptGlobalDefines`
    /// `add`/`remove`/`clear` take `&mut self`, which the
    /// `BotScriptReader::globals` `&self` accessor cannot provide.
    pub fn globals_mut(&mut self) -> &mut ScriptGlobalDefines {
        &mut self.globals
    }

    /// The `debugEval` callback (`readonly debugEval` in the
    /// TypeScript source), cloned without requiring the trait import.
    pub fn debug_eval(&self) -> Option<Rc<dyn Fn(&str)>> {
        self.shared.borrow().debug_eval.clone()
    }

    pub fn resolve_root(&mut self, path: &str) -> Option<ScriptSource> {
        self.set_base_folder("botfiles");
        let mut shared = self.shared.borrow_mut();
        BotScriptResolver::read_file(&mut shared, path)
    }

    pub fn set_base_folder(&mut self, path: &str) {
        let mut shared = self.shared.borrow_mut();
        BotScriptResolver::require_live(&shared);
        let source = source_string(path);
        let mut folder = String::new();
        let characters: Vec<char> = source.chars().collect();
        let mut index = 0;
        while index < characters.len() {
            let character = characters[index];
            if character == '%' {
                if characters.get(index + 1) != Some(&'%') {
                    panic!("PC_SetBaseFolder format conversion requires absent source arguments");
                }
                index += 1;
            }
            folder.push(character);
            index += 1;
        }
        let bounded = BotScriptResolver::bounded_path(&shared, &folder);
        shared.base_folder = bounded;
    }

    pub fn resolver(&self) -> BotScriptResolver {
        BotScriptResolver {
            shared: Rc::clone(&self.shared),
        }
    }

    pub fn open_reader(
        &self,
        root: ScriptSource,
        options: PreprocessorOptions<'_>,
    ) -> Result<ScriptSourceReader<'static, BotScriptResolver>, String> {
        // Stored readers outlive every call that could hold a memory
        // borrow. `open` leaks a reader-local arena when no memory is
        // given, so strip caller memory for the stored reader; the
        // globals are installed into the engine at open.
        let clean = PreprocessorOptions {
            memory: None,
            globals: None,
            initial_defines: options.initial_defines,
            install_builtins: options.install_builtins,
            now_unix: options.now_unix,
            max_include_depth: options.max_include_depth,
            max_macro_expansions: options.max_macro_expansions,
            max_queued_tokens: options.max_queued_tokens,
            max_output_tokens: options.max_output_tokens,
            max_source_tokens: options.max_source_tokens,
            max_defines: options.max_defines,
            max_expression_tokens: options.max_expression_tokens,
            define_string_mode: options.define_string_mode,
            debug_eval: self.debug_eval(),
        };
        ScriptSourceReader::open_with_globals(root, self.resolver(), clean, Some(&self.globals))
    }

    pub fn load_source_handle(&mut self, filename: &str) -> usize {
        let filename = filename.to_string();
        self.load_source_handle_with(move || filename)
    }

    /// TS `loadSourceHandle(filename: string | (() => string))`:
    /// a thunk is evaluated after the handle is allocated and the
    /// base folder is reset, matching the TypeScript order.
    pub fn load_source_handle_with<F: FnOnce() -> String>(&mut self, filename: F) -> usize {
        let shared = self.shared.borrow();
        BotScriptResolver::require_live(&shared);
        drop(shared);
        let mut handle = 1;
        while handle < MAX_SOURCE_FILES {
            if self.readers[handle].is_none() {
                break;
            }
            handle += 1;
        }
        if handle == MAX_SOURCE_FILES {
            return 0;
        }
        // setBaseFolder("") then read; globals are published to the
        // engine through options, whose borrow ends at open().
        let mut shared = self.shared.borrow_mut();
        BotScriptResolver::require_live(&shared);
        shared.base_folder.clear();
        let root = match BotScriptResolver::read_file(&mut shared, &filename()) {
            Some(root) => root,
            None => return 0,
        };
        drop(shared);
        let resolver = BotScriptResolver {
            shared: Rc::clone(&self.shared),
        };
        let options = PreprocessorOptions::new();
        let reader =
            ScriptSourceReader::open_with_globals(root, resolver, options, Some(&self.globals));
        match reader {
            Ok(reader) => {
                self.readers[handle] = Some(reader);
                self.forward_handle_diagnostics(handle);
                handle
            }
            Err(failure) => panic!("{failure}"),
        }
    }

    /// Forward newly accumulated preprocessor diagnostics to the
    /// host `print` callback, matching the TypeScript `report`
    /// closure (severity 2 for warnings, 3 otherwise, each print
    /// bracketed by live checks). The Rust engine stages
    /// diagnostics in its `reported` list, so the handle's
    /// `printed` cursor skips entries already forwarded.
    fn forward_handle_diagnostics(&mut self, handle: usize) {
        if handle >= MAX_SOURCE_FILES {
            return;
        }
        let print = Rc::clone(&self.shared.borrow().print);
        let fresh: Vec<ScriptDiagnostic> = {
            let Some(reader) = self.readers[handle].as_ref() else {
                return;
            };
            let diagnostics = reader.diagnostics();
            let fresh = diagnostics[self.printed[handle]..].to_vec();
            self.printed[handle] = diagnostics.len();
            fresh
        };
        for diagnostic in &fresh {
            {
                let shared = self.shared.borrow();
                BotScriptResolver::require_live(&shared);
            }
            print(
                if diagnostic.severity == "warning" {
                    2
                } else {
                    3
                },
                &format!(
                    "file {}, line {}: {}\n",
                    diagnostic.path, diagnostic.line, diagnostic.message
                ),
            );
            {
                let shared = self.shared.borrow();
                BotScriptResolver::require_live(&shared);
            }
        }
    }

    pub fn free_source_handle(&mut self, handle: usize) -> bool {
        let shared = self.shared.borrow();
        BotScriptResolver::require_live(&shared);
        drop(shared);
        if !(1..MAX_SOURCE_FILES).contains(&handle) {
            return false;
        }
        let Some(mut reader) = self.readers[handle].take() else {
            return false;
        };
        reader.dispose();
        true
    }

    pub fn read_token_handle(&mut self, handle: usize) -> Option<ScriptTokenRecord> {
        let result = self.read_token_handle_result(handle);
        result.and_then(|(read, record)| if read { record } else { None })
    }

    pub fn read_token_handle_result(
        &mut self,
        handle: usize,
    ) -> Option<(bool, Option<ScriptTokenRecord>)> {
        let shared = self.shared.borrow();
        BotScriptResolver::require_live(&shared);
        drop(shared);
        if !(1..MAX_SOURCE_FILES).contains(&handle) {
            return None;
        }
        let (read, record) = {
            let reader = self.readers[handle].as_mut()?;
            match reader.next() {
                Ok(Some(record)) => (true, Some(record)),
                // `rawToken` is present on every read in the
                // TypeScript source, including at end of input.
                Ok(None) => (false, Some(reader.current_record())),
                Err(failure) => {
                    if reader.is_source_failure(&failure) {
                        (false, Some(reader.current_record()))
                    } else {
                        panic!("{}", failure.diagnostic.message);
                    }
                }
            }
        };
        self.forward_handle_diagnostics(handle);
        if read && self.readers[handle].is_none() {
            panic!("script handle retired during a completed read");
        }
        Some((read, record))
    }

    pub fn source_file_and_line(&mut self, handle: usize) -> Option<(String, i32)> {
        let shared = self.shared.borrow();
        BotScriptResolver::require_live(&shared);
        drop(shared);
        if !(1..MAX_SOURCE_FILES).contains(&handle) {
            return None;
        }
        let reader = self.readers[handle].as_ref()?;
        let (filename, line) = reader.position();
        Some((filename.chars().take(MAX_SOURCE_PATH).collect(), line))
    }

    pub fn check_open_source_handles(&mut self) {
        let shared = self.shared.borrow();
        BotScriptResolver::require_live(&shared);
        let print = Rc::clone(&shared.print);
        drop(shared);
        for handle in 1..MAX_SOURCE_FILES {
            if let Some(reader) = &self.readers[handle] {
                print(
                    3,
                    &format!(
                        "file {} still open in precompiler\n",
                        reader.current_script_filename()
                    ),
                );
                let shared = self.shared.borrow();
                BotScriptResolver::require_live(&shared);
            }
        }
    }

    pub fn dispose_resources(&mut self) {
        {
            let mut shared = self.shared.borrow_mut();
            if shared.terminal {
                return;
            }
            shared.terminal = true;
        }
        for slot in self.readers.iter_mut() {
            if let Some(mut reader) = slot.take() {
                reader.dispose();
            }
        }
    }

    pub fn capture_save_state(&self) -> Result<serde_json::Value, String> {
        // The TypeScript `captureSaveState` takes no live-check, so
        // capturing a disposed table still succeeds (`terminal`
        // true, empty handle table).
        // Globals read through their own arena capture; stored
        // readers keep separate arenas in this port (TS shares one),
        // so each entry embeds its arena image.
        let globals_capture = self.globals.memory_ref().checkpoint()?;
        let globals = self
            .globals
            .capture_save_state(&|allocation: ScriptMemoryAllocation| {
                globals_capture.reference(allocation.0)
            })?;
        let mut source_files = Vec::with_capacity(self.readers.len());
        for slot in &self.readers {
            match slot {
                None => source_files.push(serde_json::Value::Null),
                Some(reader) => {
                    let (capture, state) = reader.capture_own_save_state()?;
                    source_files.push(serde_json::json!({
                        "memory": image_to_json(&capture.image),
                        "state": state,
                    }));
                }
            }
        }
        let shared = self.shared.borrow();
        Ok(serde_json::json!({
            "baseFolder": shared.base_folder,
            "terminal": shared.terminal,
            "globals": {
                "memory": image_to_json(&globals_capture.image),
                "state": globals,
            },
            "sourceFiles": source_files,
        }))
    }

    pub fn restore_save_state(&mut self, value: &serde_json::Value) -> Result<(), String> {
        if self.readers.iter().any(|slot| slot.is_some()) {
            return Err("Script restore requires an empty handle owner".to_string());
        }
        let reader = SaveReader::with_path(value, "bot.sources");
        let err = |e: quake_persistence::save_value::SaveFormatError| e.to_string();
        let folder = reader
            .field("baseFolder")
            .map_err(err)?
            .string()
            .map_err(err)?;
        let terminal = reader
            .field("terminal")
            .map_err(err)?
            .boolean()
            .map_err(err)?;
        if folder.len() >= MAX_SOURCE_PATH || source_string(&folder) != folder {
            return Err("invalid script base folder".to_string());
        }
        // Handles: slot 0 is never assigned; terminal tables
        // hold no readers.
        let files_field = reader.field("sourceFiles").map_err(err)?;
        let files = files_field
            .raw()
            .cloned()
            .ok_or_else(|| "bot.sources: missing sourceFiles".to_string())?;
        let files = files
            .as_array()
            .ok_or_else(|| "bot.sources: sourceFiles is not a list".to_string())?;
        if files.len() != MAX_SOURCE_FILES
            || !files[0].is_null()
            || (terminal && files.iter().any(|entry| !entry.is_null()))
        {
            return Err("invalid script handle table".to_string());
        }
        let globals_field = reader.field("globals").map_err(err)?;
        let globals_json = globals_field
            .raw()
            .cloned()
            .ok_or_else(|| "bot.sources: missing globals".to_string())?;
        let globals_memory = globals_json
            .get("memory")
            .cloned()
            .ok_or_else(|| "bot.sources: missing globals memory".to_string())?;
        let globals_state = globals_json
            .get("state")
            .cloned()
            .ok_or_else(|| "bot.sources: missing globals state".to_string())?;
        // Globals map through the shared restore handle; their
        // arena was restored by the save system (image embedded
        // here for the Rust-owned arena layout).
        let globals_image = image_from_json(&globals_memory)?;
        let globals_handle = self.globals.restore_memory_image(&globals_image)?;
        self.globals
            .restore_save_state(&globals_state, &|reference| {
                globals_handle
                    .allocation(reference)
                    .map(ScriptMemoryAllocation)
            })?;
        for (handle, saved) in files.iter().enumerate().skip(1) {
            if saved.is_null() {
                continue;
            }
            let memory_json = saved
                .get("memory")
                .cloned()
                .ok_or_else(|| "bot.sources: missing reader memory".to_string())?;
            let state_json = saved
                .get("state")
                .cloned()
                .ok_or_else(|| "bot.sources: missing reader state".to_string())?;
            let image = image_from_json(&memory_json)?;
            let mut arena = Box::new(BotMemory::new(BotMemoryOptions {
                host: None,
                debug: None,
            }));
            let arena_restore = arena.restore(&image)?;
            let options: PreprocessorOptions<'static> = PreprocessorOptions::new();
            let restored = ScriptSourceReader::restore_save_state_with_owned_memory(
                &state_json,
                self.resolver(),
                options,
                arena,
                &arena_restore,
            )?;
            // Saved diagnostics were already reported before
            // the save; the cursor skips them.
            self.printed[handle] = restored.diagnostics().len();
            self.readers[handle] = Some(restored);
        }
        self.shared.borrow_mut().base_folder = folder;
        self.shared.borrow_mut().terminal = terminal;
        Ok(())
    }
}

impl BotScriptReader for BotScriptSources {
    fn globals(&self) -> &ScriptGlobalDefines {
        &self.globals
    }

    fn debug_eval(&self) -> Option<Rc<dyn Fn(&str)>> {
        self.shared.borrow().debug_eval.clone()
    }

    fn resolve_root(&mut self, path: &str) -> Option<ScriptSource> {
        self.resolve_root(path)
    }

    fn resolve(&self, request: &IncludeRequest) -> Option<ScriptSource> {
        BotScriptResolver {
            shared: Rc::clone(&self.shared),
        }
        .resolve(request)
    }
}

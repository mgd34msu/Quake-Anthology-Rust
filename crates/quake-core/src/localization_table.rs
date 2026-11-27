// SPDX-License-Identifier: GPL-2.0-or-later
//! Localization table storage.
//! Pure core of `LocalizationTable`/`LocalizationCatalog` in
//! `src/text/localization.ts`: base-stripped debug pointers,
//! put/replace/get, and base moves. File loading stays host-side.

use std::collections::HashMap;

/// One localization entry.
#[derive(Clone, Debug)]
pub struct LocEntry {
    pub key: u32,
    pub base: String,
    pub format: String,
    pub comment: String,
    pub debug_pointer: String,
}

/// Case-insensitive key hash (`locKey`).
pub fn loc_key(key: &str) -> u32 {
    let mut hash: u32 = 0;
    for &byte in key.to_lowercase().as_bytes() {
        hash = hash.wrapping_mul(31).wrapping_add(byte as u32);
    }
    hash
}

/// Strip the provisional base from a debug pointer.
pub fn strip_debug_pointer(headers: &HashMap<u32, String>, base: u32) -> String {
    match headers.get(&base) {
        Some(pointer) => {
            let trimmed = pointer.trim();
            if trimmed == "?" {
                String::new()
            } else {
                trimmed.to_string()
            }
        }
        None => String::new(),
    }
}

/// Table core: entries, headers, guard, current base.
#[derive(Default)]
pub struct LocalizationTable {
    pub entries: HashMap<u32, LocEntry>,
    pub headers: HashMap<u32, String>,
    pub guard: String,
    pub base: u32,
}

impl LocalizationTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// `put`: insert (replacing) an entry at a key.
    pub fn put(&mut self, base: u32, key: u32, format: String, comment: String) {
        let debug_pointer = strip_debug_pointer(&self.headers, base);
        let _ = self.guard.clone();
        self.entries.insert(
            key,
            LocEntry {
                key,
                base: base.to_string(),
                format,
                comment,
                debug_pointer,
            },
        );
        self.base = base;
    }

    /// Get an entry by key.
    pub fn get(&self, key: &str) -> Option<&LocEntry> {
        self.entries.get(&loc_key(key))
    }

    /// Get a format by key.
    pub fn get_format(&self, key: &str) -> Option<String> {
        self.get(key).map(|e| e.format.clone())
    }
}

/// Catalog: tiered tables with a working/override/active chain.
pub struct LocalizationCatalog {
    pub working: LocalizationTable,
    pub override_tier: LocalizationTable,
    pub active: LocalizationTable,
    pub base: u32,
}

impl LocalizationCatalog {
    pub fn new(base: u32) -> Self {
        LocalizationCatalog {
            working: LocalizationTable::new(),
            override_tier: LocalizationTable::new(),
            active: LocalizationTable::new(),
            base,
        }
    }

    /// Catalog `put` moves the entry to the override tier.
    pub fn put(&mut self, key: &str, format: String, comment: String) {
        let base = self.base;
        let key_hash = loc_key(key);
        let debug_pointer = strip_debug_pointer(&self.override_tier.headers, base);
        self.override_tier.entries.insert(
            key_hash,
            LocEntry {
                key: key_hash,
                base: base.to_string(),
                format,
                comment,
                debug_pointer,
            },
        );
    }

    /// Catalog `get` walks override then working.
    pub fn get(&self, key: &str) -> Option<&LocEntry> {
        let key_hash = loc_key(key);
        self.override_tier
            .entries
            .get(&key_hash)
            .or_else(|| self.working.entries.get(&key_hash))
    }
}

// --- String-keyed live table: `reload`/`merge`/`loadOrdered` ---

pub const MAX_LOC_KEY: usize = 64;
pub const MAX_LOC_FORMAT: usize = 1024;

/// One parsed localization string (`LocString` in
/// `src/text/localization.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct LocString {
    pub format: String,
    pub arguments: Vec<crate::localization_args::LocArg>,
}

/// `LocReloadOptions` in `src/text/localization.ts`.
#[derive(Clone, Debug, Default)]
pub struct LocReloadOptions {
    pub platform: Option<String>,
    /// `duplicateKeys: "last"` (q2-rerelease profile); default is first.
    pub duplicate_last: bool,
}

/// `Loc_ParseInto` report (count plus host log lines).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LocParseReport {
    pub num_locs: usize,
    pub warnings: Vec<String>,
    pub infos: Vec<String>,
}

struct TokenState {
    chars: Vec<char>,
    index: usize,
}

impl TokenState {
    fn cc(&self) -> Option<char> {
        self.chars.get(self.index).copied()
    }

    fn cc_at(&self, offset: usize) -> Option<char> {
        self.chars.get(self.index + offset).copied()
    }
}

fn parse_escape_sequence(state: &mut TokenState) -> Option<char> {
    let code = state.cc()?;
    state.index += 1;
    Some(match code {
        'n' => '\n',
        't' => '\t',
        'r' => '\r',
        other => other,
    })
}

/// `comParseToken` in `src/text/localization.ts` over characters.
fn com_parse_token(state: &mut TokenState, size: usize, escape: bool) -> String {
    loop {
        let Some(c) = state.cc() else {
            return String::new();
        };
        if c > ' ' {
            break;
        }
        state.index += 1;
    }
    loop {
        let Some(c) = state.cc() else {
            return String::new();
        };
        if c == '/' && state.cc_at(1) == Some('/') {
            state.index += 2;
            while state.cc().is_some_and(|c| c != '\n') {
                state.index += 1;
            }
            continue;
        }
        if c == '/' && state.cc_at(1) == Some('*') {
            state.index += 2;
            while state.cc().is_some() {
                if state.cc() == Some('*') && state.cc_at(1) == Some('/') {
                    state.index += 2;
                    break;
                }
                state.index += 1;
            }
            continue;
        }
        break;
    }
    let Some(mut c) = state.cc() else {
        return String::new();
    };
    if c == '=' {
        state.index += 1;
        return "=".to_string();
    }
    let mut result = String::new();
    let mut length = 0usize;
    if c == '"' {
        state.index += 1;
        while let Some(current) = state.cc() {
            state.index += 1;
            if current == '"' {
                break;
            }
            let mut current = current;
            if current == '\\' && escape {
                match parse_escape_sequence(state) {
                    None => break,
                    Some(escaped) => current = escaped,
                }
            }
            if length + 1 < size {
                result.push(current);
            }
            length += 1;
        }
        return result;
    }
    loop {
        let mut consumed = false;
        if c == '\\' && escape {
            state.index += 1;
            match parse_escape_sequence(state) {
                None => break,
                Some(escaped) => {
                    c = escaped;
                    consumed = true;
                }
            }
        }
        if length + 1 < size {
            result.push(c);
        }
        length += 1;
        if !consumed {
            state.index += 1;
        }
        let Some(next) = state.cc() else {
            break;
        };
        c = next;
        if c <= ' ' || c == '=' {
            break;
        }
    }
    result
}

fn strip_platform_tag(token: &str) -> String {
    let mut stripped = token;
    if stripped.starts_with('<') {
        stripped = &stripped[1..];
    }
    if stripped.ends_with('>') {
        stripped = &stripped[..stripped.len() - 1];
    }
    stripped.to_lowercase()
}

/// `Loc_ParseInto` in `src/text/localization.ts`: parses `<key> = "format"`
/// entries (with optional platform tags) from the file text.
pub fn loc_parse_into(
    text: &str,
    options: &LocReloadOptions,
    seen: &mut std::collections::HashSet<String>,
    set: &mut dyn FnMut(String, LocString),
) -> LocParseReport {
    let platform = options.platform.as_deref().map(str::to_lowercase);
    let mut state = TokenState {
        chars: text.chars().collect(),
        index: 0,
    };
    let mut report = LocParseReport::default();
    loop {
        let key = com_parse_token(&mut state, MAX_LOC_KEY, false);
        if key.is_empty() {
            break;
        }
        let mut equals = com_parse_token(&mut state, MAX_LOC_FORMAT, false);
        if equals.is_empty() {
            break;
        }
        let mut has_platform_spec = false;
        let mut platform_tags: Vec<String> = Vec::new();
        if equals.starts_with('<') {
            has_platform_spec = true;
            while !equals.is_empty() && !equals.ends_with('>') {
                platform_tags.push(strip_platform_tag(&equals));
                equals = com_parse_token(&mut state, MAX_LOC_FORMAT, false);
            }
            if !equals.is_empty() {
                platform_tags.push(strip_platform_tag(&equals));
            }
            equals = com_parse_token(&mut state, MAX_LOC_FORMAT, false);
        }
        if equals != "=" {
            report.warnings.push(format!(
                "loc parse error ({key}): expected \"=\", rest of file ignored"
            ));
            break;
        }
        let format = com_parse_token(&mut state, MAX_LOC_FORMAT, true);
        let arguments = match crate::localization_args::loc_parse(&format) {
            crate::localization_args::LocParse::Ok(arguments) => arguments,
            crate::localization_args::LocParse::Err(error) => {
                report
                    .warnings
                    .push(format!("loc parse error ({key}): {error}"));
                continue;
            }
        };
        let value = LocString { format, arguments };
        if has_platform_spec {
            if let Some(platform) = &platform {
                if platform_tags.contains(platform) {
                    set(key, value);
                    report.num_locs += 1;
                }
            }
            continue;
        }
        if options.duplicate_last || !seen.contains(&key) {
            seen.insert(key.clone());
            set(key, value);
            report.num_locs += 1;
        }
    }
    report
}

/// String-keyed live table (`LocalizationTable` in
/// `src/text/localization.ts`).
#[derive(Default)]
pub struct LocTable {
    entries: std::collections::HashMap<String, LocString>,
    duplicate_last: bool,
}

impl LocTable {
    pub fn new(duplicate_last: bool) -> Self {
        Self {
            entries: std::collections::HashMap::new(),
            duplicate_last,
        }
    }

    /// `clear` + `Loc_ParseInto` (`reload` in `src/text/localization.ts`).
    pub fn reload(&mut self, text: Option<&str>, options: &LocReloadOptions) -> LocParseReport {
        self.entries.clear();
        match text {
            None => LocParseReport::default(),
            Some(text) => {
                let mut seen = std::collections::HashSet::new();
                let mut options = options.clone();
                options.duplicate_last = options.duplicate_last || self.duplicate_last;
                let mut report = loc_parse_into(text, &options, &mut seen, &mut |key, value| {
                    self.entries.insert(key, value);
                });
                report
                    .infos
                    .push(format!("Loaded {} localization strings", report.num_locs));
                report
            }
        }
    }

    /// `merge` in `src/text/localization.ts`: overlays one file without
    /// clearing; later files win over earlier ones.
    pub fn merge(&mut self, text: Option<&str>, options: &LocReloadOptions) -> LocParseReport {
        match text {
            None => LocParseReport::default(),
            Some(text) => {
                let mut seen = std::collections::HashSet::new();
                let mut options = options.clone();
                options.duplicate_last = options.duplicate_last || self.duplicate_last;
                let mut report = loc_parse_into(text, &options, &mut seen, &mut |key, value| {
                    self.entries.insert(key, value);
                });
                report
                    .infos
                    .push(format!("Merged {} localization strings", report.num_locs));
                report
            }
        }
    }

    /// `loadOrdered` in `src/text/localization.ts`: the primary tier when
    /// its base exists, else the fallback; mods merge in order.
    pub fn load_ordered(
        &mut self,
        primary_base: Option<&str>,
        primary_mods: &[&str],
        fallback_base: Option<&str>,
        fallback_mods: &[&str],
        options: &LocReloadOptions,
    ) -> usize {
        let (base, mods) = match primary_base {
            Some(_) => (primary_base, primary_mods),
            None => (fallback_base, fallback_mods),
        };
        self.reload(base, options);
        for modu in mods {
            self.merge(Some(modu), options);
        }
        self.entries.len()
    }

    /// `find` in `src/text/localization.ts`.
    pub fn find(&self, key: &str) -> Option<&LocString> {
        self.entries.get(key)
    }

    /// `size` in `src/text/localization.ts`.
    pub fn size(&self) -> usize {
        self.entries.len()
    }
}

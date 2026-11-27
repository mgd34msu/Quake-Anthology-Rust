// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM symbol lookup and profiling.
//! Port of the lookup core of `src/compat/qvm/symbols.ts`
//! (`parseHex`, symbol resolution, `VM_VmProfile_f` printing)
//! from `qcommon/vm.c`. Copyright (C) 1999-2005 Id Software,
//! Inc. GPL-2.0-or-later.
//!
//! The `.map` file loading path is host IO and is not ported.

/// One resolved symbol.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmSymbol {
    pub value: i32,
    pub name: String,
    pub profile_count: i32,
}

/// `ParseHex`.
pub fn parse_hex(text: &str) -> i32 {
    let mut value: i32 = 0;
    for byte in text.bytes() {
        value = match byte {
            b'0'..=b'9' => value.wrapping_mul(16).wrapping_add((byte - b'0') as i32),
            b'a'..=b'f' => value
                .wrapping_mul(16)
                .wrapping_add((byte - b'a' + 10) as i32),
            b'A'..=b'F' => value
                .wrapping_mul(16)
                .wrapping_add((byte - b'A' + 10) as i32),
            _ => continue,
        };
    }
    value
}

/// Ordered symbol table with profile counters.
pub struct QvmSymbols {
    records: Vec<QvmSymbol>,
    parsed_count: usize,
}

impl QvmSymbols {
    pub fn new(records: Vec<QvmSymbol>) -> Self {
        let parsed_count = records.len();
        Self {
            records,
            parsed_count,
        }
    }

    pub fn count(&self) -> usize {
        self.parsed_count
    }

    pub fn entries(&self) -> &[QvmSymbol] {
        &self.records
    }

    pub fn value_to_function_symbol(&self, value: i32) -> QvmSymbol {
        let mut symbol = self.records.first().cloned().unwrap_or(QvmSymbol {
            value: 0,
            name: String::new(),
            profile_count: 0,
        });
        for next in self.records.iter().skip(1) {
            if next.value > value {
                break;
            }
            symbol = next.clone();
        }
        symbol
    }

    pub fn value_to_symbol(&self, value: i32) -> String {
        if self.records.is_empty() {
            return "NO SYMBOLS".to_string();
        }
        let symbol = self.value_to_function_symbol(value);
        if value == symbol.value {
            return symbol.name;
        }
        format!("{}+{}", symbol.name, value - symbol.value)
    }

    pub fn symbol_to_value(&self, name: &str) -> i32 {
        let symbol_name = name.split('\0').next().unwrap_or("");
        self.records
            .iter()
            .find(|symbol| symbol.name == symbol_name)
            .map(|symbol| symbol.value)
            .unwrap_or(0)
    }

    /// `VM_VmProfile_f` report (sorted by count, then reset).
    pub fn print_profile(&mut self, print: &mut dyn FnMut(&str), debug_enabled: bool) {
        if self.parsed_count == 0 {
            return;
        }
        let mut sorted: Vec<usize> = (0..self.parsed_count).collect();
        let total: i32 = sorted
            .iter()
            .map(|index| self.records[*index].profile_count)
            .sum();
        sorted.sort_by_key(|index| self.records[*index].profile_count);
        if total == 0 {
            print(if debug_enabled {
                "vmprofile: percentages are undefined with zero total instructions.\n"
            } else {
                "vmprofile: percentages are undefined with zero total instructions; DEBUG_VM is disabled.\n"
            });
        }
        for index in &sorted {
            let count = self.records[*index].profile_count;
            let prefix = if total == 0 {
                "    ".to_string()
            } else {
                format!("{:>2}% ", ((100.0 * count as f32) / total as f32) as i32)
            };
            print(&format!(
                "{}{:>9} {}\n",
                prefix, count, self.records[*index].name
            ));
            self.records[*index].profile_count = 0;
        }
        print(&format!("{:>13} total\n", total));
    }
}

// -----------------------------------------------------------------
// LIVE LAYER: QvmSymbols .map file loading (compat/qvm/symbols.ts load)
// Host seams are file IO (readFileRetainedSync/freeFile) and the print
// sink — genuinely host-shaped. Parse from caller-supplied bytes +
// file read helper is live: path derivation, truncation/overflow,
// token parse, instruction-pointer resolution, warning handling.
// -----------------------------------------------------------------

/// Symbol file seam (host IO).
pub trait QvmSymbolFilesTrait {
    fn read_file_retained_sync(&mut self, path: &str) -> Option<Vec<u8>>;
    fn free_file(&mut self, bytes: Vec<u8>);
}

/// Derive `vm/<base>.map` path (symbols.ts load).
pub fn symbol_file_path(name: &str, mut print: impl FnMut(&str)) -> String {
    let nul = name.find('\0').unwrap_or(name.len());
    let source = &name[..nul];
    let dot = source.find('.').unwrap_or(source.len());
    let base = &source[..dot];
    let requested = format!("vm/{base}.map");
    if requested.len() >= 64 {
        print(&format!(
            "Com_sprintf: overflow of {} in 64\n",
            requested.len()
        ));
    }
    requested.chars().take(63).collect()
}

/// Tokenize like `COM_Parse` (`core/common-parse.ts`): whitespace
/// (bytes <= 32) delimits, `"` quotes preserve spaces, and
/// `//` / `/* */` comments are skipped before each token.
fn next_token<'a>(text: &'a str, cursor: &mut usize) -> Option<&'a str> {
    let bytes = text.as_bytes();
    loop {
        while *cursor < bytes.len() && bytes[*cursor] <= 32 {
            *cursor += 1;
        }
        if *cursor + 1 < bytes.len() && bytes[*cursor] == b'/' && bytes[*cursor + 1] == b'/' {
            *cursor += 2;
            while *cursor < bytes.len() && bytes[*cursor] != b'\n' {
                *cursor += 1;
            }
            continue;
        }
        if *cursor + 1 < bytes.len() && bytes[*cursor] == b'/' && bytes[*cursor + 1] == b'*' {
            *cursor += 2;
            while *cursor + 1 < bytes.len()
                && !(bytes[*cursor] == b'*' && bytes[*cursor + 1] == b'/')
            {
                *cursor += 1;
            }
            if *cursor + 1 < bytes.len() {
                *cursor += 2;
            } else {
                *cursor = bytes.len();
            }
            continue;
        }
        break;
    }
    if *cursor >= bytes.len() {
        return None;
    }
    let start = *cursor;
    if bytes[start] == b'"' {
        *cursor += 1;
        let qstart = *cursor;
        while *cursor < bytes.len() && bytes[*cursor] != b'"' {
            *cursor += 1;
        }
        let end = *cursor;
        if *cursor < bytes.len() {
            *cursor += 1;
        }
        return Some(&text[qstart..end]);
    }
    while *cursor < bytes.len() && bytes[*cursor] > 32 {
        *cursor += 1;
    }
    Some(&text[start..*cursor])
}

/// Live symbol table with .map loading.
pub struct QvmSymbolsLive {
    records: Vec<QvmSymbol>,
    parsed_count: usize,
}

impl QvmSymbolsLive {
    pub fn new() -> Self {
        Self {
            records: Vec::new(),
            parsed_count: 0,
        }
    }
    pub fn count(&self) -> usize {
        self.parsed_count
    }
    pub fn records(&self) -> &[QvmSymbol] {
        &self.records
    }
    /// Load `.map` for `name` using caller-supplied bytes map.
    /// `instruction_pointers` resolves index->pc when present.
    pub fn load(
        &mut self,
        name: &str,
        developer: i32,
        files: &mut impl QvmSymbolFilesTrait,
        mut print: impl FnMut(&str),
        instruction_pointers: &[i32],
    ) -> usize {
        if developer == 0 {
            return 0;
        }
        let path = symbol_file_path(name, &mut print);
        let Some(bytes) = files.read_file_retained_sync(&path) else {
            print(&format!("Couldn't load symbol file: {path}\n"));
            return 0;
        };
        // byteText: up to NUL
        let nul = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        let text = String::from_utf8_lossy(&bytes[..nul]).into_owned();
        let mut cursor = 0usize;
        let mut count = 0usize;
        let mut new_records: Vec<QvmSymbol> = Vec::new();
        while let Some(segment) = next_token(&text, &mut cursor) {
            if parse_hex(segment) != 0 {
                let _ = next_token(&text, &mut cursor);
                let _ = next_token(&text, &mut cursor);
                continue;
            }
            let Some(address) = next_token(&text, &mut cursor) else {
                print("WARNING: incomplete line at end of file\n");
                break;
            };
            let mut value = parse_hex(address);
            let Some(sym_name) = next_token(&text, &mut cursor) else {
                print("WARNING: incomplete line at end of file\n");
                break;
            };
            if value >= 0 && (value as usize) < instruction_pointers.len() {
                value = instruction_pointers[value as usize];
            }
            if count == 0 {
                new_records.clear();
            }
            new_records.push(QvmSymbol {
                value,
                name: sym_name.to_string(),
                profile_count: 0,
            });
            count += 1;
        }
        self.records = new_records;
        self.parsed_count = count;
        print(&format!("{count} symbols parsed from {path}\n"));
        // Free file after parse (host retains until free)
        files.free_file(bytes);
        count
    }
    pub fn value_to_function_symbol(&self, value: i32) -> QvmSymbol {
        let mut symbol = self.records.first().cloned().unwrap_or(QvmSymbol {
            value: 0,
            name: String::new(),
            profile_count: 0,
        });
        for next in self.records.iter().skip(1) {
            if next.value > value {
                break;
            }
            symbol = next.clone();
        }
        symbol
    }
    pub fn value_to_symbol(&self, value: i32, mut print: impl FnMut(&str)) -> String {
        if self.records.is_empty() {
            return "NO SYMBOLS".to_string();
        }
        let symbol = self.value_to_function_symbol(value);
        if value == symbol.value {
            return symbol.name;
        }
        let text = format!("{}+{}", symbol.name, value - symbol.value);
        if text.len() >= 1024 {
            print(&format!(
                "Com_sprintf: overflow of {} in 1024\n",
                text.len()
            ));
        }
        text.chars().take(1023).collect()
    }
    pub fn symbol_to_value(&self, name: &str) -> i32 {
        let n = name.split('\0').next().unwrap_or("");
        self.records
            .iter()
            .find(|s| s.name == n)
            .map(|s| s.value)
            .unwrap_or(0)
    }
}

// LIVE LAYER TESTS

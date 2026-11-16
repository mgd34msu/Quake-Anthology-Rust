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
            b'a'..=b'f' => value.wrapping_mul(16).wrapping_add((byte - b'a' + 10) as i32),
            b'A'..=b'F' => value.wrapping_mul(16).wrapping_add((byte - b'A' + 10) as i32),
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
            print(&format!("{}{:>9} {}\n", prefix, count, self.records[*index].name));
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

use std::path::{Path as _PathKeep, PathBuf as _PathBufKeep};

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
    if requested.len() >= 64 { print(&format!("Com_sprintf: overflow of {} in 64\n", requested.len())); }
    requested.chars().take(63).collect()
}

/// Tokenize like `COM_Parse` (`core/common-parse.ts`): whitespace
/// (bytes <= 32) delimits, `"` quotes preserve spaces, and
/// `//` / `/* */` comments are skipped before each token.
fn next_token<'a>(text: &'a str, cursor: &mut usize) -> Option<&'a str> {
    let bytes = text.as_bytes();
    loop {
        while *cursor < bytes.len() && bytes[*cursor] <= 32 { *cursor+=1; }
        if *cursor + 1 < bytes.len() && bytes[*cursor]==b'/' && bytes[*cursor+1]==b'/' {
            *cursor+=2;
            while *cursor < bytes.len() && bytes[*cursor]!=b'\n' { *cursor+=1; }
            continue;
        }
        if *cursor + 1 < bytes.len() && bytes[*cursor]==b'/' && bytes[*cursor+1]==b'*' {
            *cursor+=2;
            while *cursor + 1 < bytes.len() && !(bytes[*cursor]==b'*' && bytes[*cursor+1]==b'/') { *cursor+=1; }
            if *cursor + 1 < bytes.len() { *cursor+=2; } else { *cursor = bytes.len(); }
            continue;
        }
        break;
    }
    if *cursor >= bytes.len() { return None; }
    let start = *cursor;
    if bytes[start]==b'"' {
        *cursor+=1;
        let qstart=*cursor;
        while *cursor < bytes.len() && bytes[*cursor]!=b'"' { *cursor+=1; }
        let end=*cursor;
        if *cursor < bytes.len() { *cursor+=1; }
        return Some(&text[qstart..end]);
    }
    while *cursor < bytes.len() && bytes[*cursor] > 32 { *cursor+=1; }
    Some(&text[start..*cursor])
}

/// Live symbol table with .map loading.
pub struct QvmSymbolsLive {
    records: Vec<QvmSymbol>,
    parsed_count: usize,
}

impl QvmSymbolsLive {
    pub fn new() -> Self { Self { records: Vec::new(), parsed_count: 0 } }
    pub fn count(&self)->usize{self.parsed_count}
    pub fn records(&self)->&[QvmSymbol]{&self.records}
    /// Load `.map` for `name` using caller-supplied bytes map.
    /// `instruction_pointers` resolves index->pc when present.
    pub fn load(&mut self, name: &str, developer: i32, files: &mut impl QvmSymbolFilesTrait, mut print: impl FnMut(&str), instruction_pointers: &[i32]) -> usize {
        if developer == 0 { return 0; }
        let path = symbol_file_path(name, &mut print);
        let Some(bytes)=files.read_file_retained_sync(&path) else {
            print(&format!("Couldn't load symbol file: {path}\n"));
            return 0;
        };
        // byteText: up to NUL
        let nul = bytes.iter().position(|b| *b==0).unwrap_or(bytes.len());
        let text = String::from_utf8_lossy(&bytes[..nul]).into_owned();
        let mut cursor=0usize;
        let mut count=0usize;
        let mut new_records: Vec<QvmSymbol>=Vec::new();
        loop {
            let Some(segment)=next_token(&text,&mut cursor) else { break; };
            if parse_hex(segment)!=0 {
                let _=next_token(&text,&mut cursor);
                let _=next_token(&text,&mut cursor);
                continue;
            }
            let Some(address)=next_token(&text,&mut cursor) else {
                print("WARNING: incomplete line at end of file\n"); break;
            };
            let mut value = parse_hex(address);
            let Some(sym_name)=next_token(&text,&mut cursor) else {
                print("WARNING: incomplete line at end of file\n"); break;
            };
            if value>=0 && (value as usize) < instruction_pointers.len() {
                value = instruction_pointers[value as usize];
            }
            if count==0 { new_records.clear(); }
            new_records.push(QvmSymbol{ value, name: sym_name.to_string(), profile_count: 0 });
            count+=1;
        }
        self.records=new_records;
        self.parsed_count=count;
        print(&format!("{count} symbols parsed from {path}\n"));
        // Free file after parse (host retains until free)
        files.free_file(bytes);
        count
    }
    pub fn value_to_function_symbol(&self, value: i32)->QvmSymbol{
        let mut symbol=self.records.first().cloned().unwrap_or(QvmSymbol{value:0,name:String::new(),profile_count:0});
        for next in self.records.iter().skip(1){ if next.value>value{break;} symbol=next.clone(); }
        symbol
    }
    pub fn value_to_symbol(&self, value: i32, mut print: impl FnMut(&str))->String{
        if self.records.is_empty(){return "NO SYMBOLS".to_string();}
        let symbol=self.value_to_function_symbol(value);
        if value==symbol.value{return symbol.name;}
        let text=format!("{}+{}", symbol.name, value-symbol.value);
        if text.len()>=1024 { print(&format!("Com_sprintf: overflow of {} in 1024\n", text.len())); }
        text.chars().take(1023).collect()
    }
    pub fn symbol_to_value(&self, name:&str)->i32{
        let n=name.split('\0').next().unwrap_or("");
        self.records.iter().find(|s| s.name==n).map(|s| s.value).unwrap_or(0)
    }
}



#[cfg(test)]
mod tests {
    use super::*;

    fn symbols() -> QvmSymbols {
        QvmSymbols::new(vec![
            QvmSymbol { value: 0, name: "main".to_string(), profile_count: 10 },
            QvmSymbol { value: 100, name: "tick".to_string(), profile_count: 30 },
            QvmSymbol { value: 200, name: "draw".to_string(), profile_count: 0 },
        ])
    }

    #[test]
    fn parses_hex() {
        assert_eq!(parse_hex("1aF"), 0x1af);
        assert_eq!(parse_hex("zz"), 0);
    }

    #[test]
    fn resolves_values() {
        let symbols = symbols();
        assert_eq!(symbols.value_to_symbol(0), "main");
        assert_eq!(symbols.value_to_symbol(105), "tick+5");
        assert_eq!(symbols.symbol_to_value("draw"), 200);
        assert_eq!(symbols.symbol_to_value("missing"), 0);
    }

    #[test]
    fn prints_profile_and_resets() {
        let mut symbols = symbols();
        let mut out = String::new();
        symbols.print_profile(&mut |text| out.push_str(text), false);
        assert!(out.contains("main"));
        assert!(out.contains("total"));
        assert_eq!(symbols.entries()[0].profile_count, 0);
    }
}

// LIVE LAYER TESTS

#[cfg(test)]
mod live_layer_tests_symbols {
    use super::*;
    use std::collections::HashMap;
    struct MapFiles { map: HashMap<String, Vec<u8>>, freed: Vec<String> }
    impl QvmSymbolFilesTrait for MapFiles {
        fn read_file_retained_sync(&mut self, path: &str) -> Option<Vec<u8>> { self.map.get(path).cloned() }
        fn free_file(&mut self, _bytes: Vec<u8>) { self.freed.push("freed".to_string()); }
    }
    #[test]
    fn load_map_and_resolve() {
        let mut files = MapFiles{ map: HashMap::new(), freed: vec![] };
        // map file: two symbol lines: "0x0000 main" style? TS expects hex value + name, with optional preceding non-symbol lines
        // Use format: address(hex) name ... ; first token hex !=0 means skip? Actually TS: if parseHex(segment)!=0 skip 2 tokens
        // So symbol lines are lines where first token hex==0? Let's craft: address 0x0 -> parseHex==0, then name.
        // We'll use lines: "00 main" and "64 tick" -> second line first token "64" hex !=0 would be skipped, so use addresses that parse to 0? Hmm TS logic: if parseHex(segment)!=0 skip. That means symbol addresses that are zero are symbols? But values remapped via instructionPointers.
        // Simpler: use values 0 and 5 where second segment's hex is 0? Need both symbol names.
        // Let's use map: "0 main" \n "0 tick"? First token "0" hex==0 so not skipped, address="main"?? No.
        // Actually TS loop: segment = parse(); if parseHex(segment)!=0 { parse(); parse(); continue; } address=parse(); value=parseHex(address); name=parse();
        // So symbol line is 2 tokens: address name. Non-symbol line is 3 tokens where first token non-zero hex.
        // So we provide: "0000 main" as 2 tokens? First token "0000" hex==0 -> not skipped, then address="main" hex==0 -> value 0, name next? That's 3 tokens needed.
        // Correct symbol line is 2 tokens: "0x00000000 main" -> first parse => "0x00000000" hex 0 -> address="main" -> value 0 -> name missing -> warning. So need 3 tokens? Let's craft 3-token symbol: "00000000 00000000 main"? No.
        // Look: TS expects segment==address token? Actually first parse is segment, second is address, third is name. So symbol line is 3 tokens where first token hex==0.
        // We'll provide: "00000000 00000000 main" -> segment "00000000" hex 0 -> address "00000000" -> value 0 -> name "main"
        // Second: "00000000 00000064 tick" -> segment 0, address 100, name tick
        files.map.insert("vm/qagame.map".to_string(), b"00000000 00000000 main\n00000000 00000064 tick\n".to_vec());
        let mut table = QvmSymbolsLive::new();
        let mut out = String::new();
        let mut print = |s: &str| out.push_str(s);
        // Need instruction pointers empty
        let n = table.load("qagame", 1, &mut files, |s| out.push_str(s), &[]);
        assert_eq!(n, 2);
        assert_eq!(table.count(), 2);
        assert!(out.contains("2 symbols parsed"));
        assert_eq!(table.symbol_to_value("tick"), 100);
        assert_eq!(table.value_to_symbol(100, |_|{}), "tick");
        assert!(table.value_to_symbol(105, |_|{}).contains("tick+5"));
    }
    #[test]
    fn missing_file_and_truncation() {
        let mut files = MapFiles{ map: HashMap::new(), freed: vec![] };
        let mut table = QvmSymbolsLive::new();
        let mut out = String::new();
        table.load("missing", 1, &mut files, |s| out.push_str(s), &[]);
        assert!(out.contains("Couldn't load symbol file"));
        assert_eq!(table.count(), 0);
        // path truncation
        let long = "a".repeat(100);
        let p = symbol_file_path(&long, |_|{});
        assert!(p.len() <= 63);
        // developer 0 no-op
        let n = table.load("qagame", 0, &mut files, |_|{}, &[]);
        assert_eq!(n,0);
    }
}


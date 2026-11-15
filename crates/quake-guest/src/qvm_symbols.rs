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

// SPDX-License-Identifier: GPL-2.0-or-later
//! Classic printf format scanning.
//! Pure core of `classicPrintfLayouts` in
//! `src/compat/q2/classic/printf.ts`: the conversion scanner,
//! wide/long sizes, and the value layout for each consumed
//! argument. Rendering itself stays host-side.

use quake_contracts::execution::{GuestStorage, GuestValueLayout};

/// One printf conversion.
#[derive(Clone, Debug, PartialEq)]
pub struct Conversion {
    pub flags: String,
    pub width: String,
    pub precision: Option<String>,
    pub size: String,
    pub kind: char,
}

fn conversions(format: &str) -> Vec<(usize, usize, Conversion)> {
    let bytes: Vec<char> = format.chars().collect();
    let mut out = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != '%' {
            index += 1;
            continue;
        }
        // Parse: % flags width .precision size type
        let mut pos = index + 1;
        let mut flags = String::new();
        while pos < bytes.len() && "-+ #0".contains(bytes[pos]) {
            flags.push(bytes[pos]);
            pos += 1;
        }
        let mut width = String::new();
        if pos < bytes.len() && bytes[pos] == '*' {
            width.push('*');
            pos += 1;
        } else {
            while pos < bytes.len() && bytes[pos].is_ascii_digit() {
                width.push(bytes[pos]);
                pos += 1;
            }
        }
        let mut precision = None;
        if pos < bytes.len() && bytes[pos] == '.' {
            pos += 1;
            if pos < bytes.len() && bytes[pos] == '*' {
                precision = Some("*".to_string());
                pos += 1;
            } else {
                let mut text = String::new();
                while pos < bytes.len() && bytes[pos].is_ascii_digit() {
                    text.push(bytes[pos]);
                    pos += 1;
                }
                precision = Some(text);
            }
        }
        let mut size = String::new();
        let rest: String = bytes[pos..(pos + 2).min(bytes.len())].iter().collect();
        if rest.starts_with("hh") {
            size = "hh".to_string();
            pos += 2;
        } else if rest.starts_with("ll") {
            size = "ll".to_string();
            pos += 2;
        } else if pos < bytes.len() && "hlIjuztw".contains(bytes[pos]) {
            size = String::from(bytes[pos]);
            // Handle I64/I32 two-letter sizes.
            if bytes[pos] == 'I' && pos + 1 < bytes.len() && (bytes[pos + 1] == '6' || bytes[pos + 1] == '3') {
                size.push(bytes[pos + 1]);
                pos += 2;
            } else {
                pos += 1;
            }
        }
        if pos < bytes.len() && "%diuoxXcspfeEgG".contains(bytes[pos]) {
            let kind = bytes[pos];
            out.push((index, pos + 1, Conversion { flags, width, precision, size, kind }));
            index = pos + 1;
        } else {
            index += 1;
        }
    }
    out
}

fn wide(entry: &Conversion) -> bool {
    "diuoxX".contains(entry.kind) && ["ll", "I64", "j"].contains(&entry.size.as_str())
}

/// `classicPrintfLayouts`: value layouts of consumed arguments.
pub fn classic_printf_layouts(format: &str) -> Vec<GuestValueLayout> {
    let mut result = Vec::new();
    for (_, _, entry) in conversions(format) {
        if entry.kind == '%' {
            continue;
        }
        if entry.width == "*" {
            result.push(GuestValueLayout::Scalar { storage: GuestStorage::Int32 });
        }
        if entry.precision.as_deref() == Some("*") {
            result.push(GuestValueLayout::Scalar { storage: GuestStorage::Int32 });
        }
        let storage = if "feEgG".contains(entry.kind) {
            GuestStorage::Float64
        } else if "sp".contains(entry.kind) {
            GuestStorage::Pointer
        } else if wide(&entry) {
            GuestStorage::Int64
        } else {
            GuestStorage::Int32
        };
        result.push(GuestValueLayout::Scalar { storage });
    }
    result
}

#[cfg(test)]
mod printf_tests {
    use super::*;

    fn scalar(storage: GuestStorage) -> GuestValueLayout {
        GuestValueLayout::Scalar { storage }
    }

    #[test]
    fn layouts() {
        assert_eq!(classic_printf_layouts("%d %s"), vec![scalar(GuestStorage::Int32), scalar(GuestStorage::Pointer)]);
        assert_eq!(classic_printf_layouts("%lld %f"), vec![scalar(GuestStorage::Int64), scalar(GuestStorage::Float64)]);
        assert_eq!(classic_printf_layouts("%*d"), vec![scalar(GuestStorage::Int32), scalar(GuestStorage::Int32)]);
        assert_eq!(classic_printf_layouts("%.*f"), vec![scalar(GuestStorage::Int32), scalar(GuestStorage::Float64)]);
        assert_eq!(classic_printf_layouts("100%% done"), Vec::<GuestValueLayout>::new());
    }
}

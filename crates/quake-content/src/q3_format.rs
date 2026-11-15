// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 format kernels. Pure core of
//! `src/content/q3/base/game/format.ts` (bg_lib.c) + Com_sprintf bounds:
//! vsprintf with %d/%i/%f/%s/%c and destination truncation.

pub const BIG_BUFFER_BYTES: usize = 32_000;
pub const LADJUST: i32 = 0x04;
pub const ZEROPAD: i32 = 0x80;
pub const FLOAT_MAX_PRECISION: i32 = 32;
pub const FLOAT_DEFAULT_PRECISION: i32 = 6;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

#[derive(Debug, Clone)]
pub enum FormatArg {
    Int(i32),
    Float(f64),
    Text(Option<String>),
}

/// Byte-length scan: counts up to a NUL or the limit.
pub fn byte_length(value: &str, limit: usize) -> usize {
    let end = value.len().min(limit);
    let mut index = 0usize;
    while index < end {
        if value.as_bytes()[index] == 0 {
            return index;
        }
        index += 1;
    }
    end
}

/// Reversed decimal digits for an integer (sign appended when negative).
pub fn reversed_int_bytes(value: i32) -> Vec<u8> {
    let signed = value;
    let mut remaining = if signed < 0 {
        signed.wrapping_neg()
    } else {
        signed
    };
    let mut bytes = Vec::new();
    loop {
        bytes.push((48 + (remaining % 10)) as u8);
        remaining /= 10;
        if remaining == 0 {
            break;
        }
    }
    if signed < 0 {
        bytes.push(45);
    }
    bytes
}

/// AddInt: padding (spaces or zeros) before or after per flags.
pub fn add_int(value: i32, width: i32, flags: i32) -> (String, bool) {
    // Returns (text, ok); ok is false on the negative-padding error.
    let reversed = reversed_int_bytes(value);
    let mut text = String::new();
    let pad_byte = if (flags & ZEROPAD) != 0 { b'0' } else { b' ' };
    if (flags & LADJUST) == 0 {
        let padding = (width - reversed.len() as i32).max(0);
        for _ in 0..padding {
            text.push(pad_byte as char);
        }
    }
    for byte in reversed.iter().rev() {
        text.push(*byte as char);
    }
    if (flags & LADJUST) != 0 {
        let remaining_width = width - reversed.len() as i32;
        if remaining_width < 0 {
            return (text, false);
        }
        for _ in 0..remaining_width {
            text.push(pad_byte as char);
        }
    }
    (text, true)
}

/// AddFloat: integer part, '.', fraction digits (precision, cap 32).
pub fn add_float(value: f64, width: i32, precision: i32) -> (String, bool) {
    let digits = if precision < 0 {
        FLOAT_DEFAULT_PRECISION
    } else {
        precision
    };
    if digits > FLOAT_MAX_PRECISION {
        return (String::new(), false);
    }
    let signed = value;
    let mut remaining = if signed < 0.0 { f(-signed) } else { value };
    let integer = remaining.trunc() as i32;
    let mut reversed = reversed_int_bytes(integer);
    if signed < 0.0 {
        reversed.push(45);
    }
    let mut text = String::new();
    let padding = (width - reversed.len() as i32).max(0);
    for _ in 0..padding {
        text.push(' ');
    }
    for byte in reversed.iter().rev() {
        text.push(*byte as char);
    }
    if digits == 0 {
        return (text, true);
    }
    text.push('.');
    for _ in 0..digits {
        remaining = f(remaining - f(remaining.trunc()));
        remaining = f(remaining * 10.0);
        text.push((48 + ((remaining.trunc() as i32) % 10)) as u8 as char);
    }
    (text, true)
}

/// AddString: null becomes "(null)" with no precision limit.
pub fn add_string(value: Option<&str>, width: i32, precision: i32) -> String {
    let text = value.unwrap_or("(null)");
    let length = byte_length(
        text,
        if precision < 0 {
            text.len()
        } else {
            precision as usize
        },
    );
    let mut result: String = text[..length].to_string();
    let padding = width - length as i32;
    if padding > 0 {
        for _ in 0..padding {
            result.push(' ');
        }
    }
    result
}

/// Destination truncation: cut at NUL, cap at max_bytes - 1.
pub fn finish(value: &str, max_bytes: usize) -> String {
    let nul = value.find('\0').unwrap_or(value.len());
    value[..nul].chars().take(max_bytes - 1).collect()
}

#[cfg(test)]
mod q3_format_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(BIG_BUFFER_BYTES, 32000);
        assert_eq!(LADJUST, 0x04);
        assert_eq!(ZEROPAD, 0x80);
        assert_eq!(FLOAT_MAX_PRECISION, 32);
        assert_eq!(FLOAT_DEFAULT_PRECISION, 6);
    }

    #[test]
    fn integers() {
        assert_eq!(reversed_int_bytes(123), vec![51, 50, 49]);
        assert_eq!(reversed_int_bytes(-7), vec![55, 45]);
        assert_eq!(reversed_int_bytes(0), vec![48]);
        assert_eq!(add_int(42, 5, 0), ("   42".to_string(), true));
        assert_eq!(add_int(42, 5, ZEROPAD), ("00042".to_string(), true));
        assert_eq!(add_int(42, 5, LADJUST), ("42   ".to_string(), true));
        assert_eq!(add_int(42, 2, LADJUST), ("42".to_string(), true));
        assert_eq!(add_int(42, 1, LADJUST).1, false);
        assert_eq!(finish("abc\0def", 32000), "abc");
        assert_eq!(finish("abcdef", 4), "abc");
    }

    #[test]
    fn floats_and_strings() {
        let (text, ok) = add_float(3.5, 0, 2);
        assert!(ok);
        assert_eq!(text, "3.50");
        let (text2, _) = add_float(-12.25, 0, 1);
        assert_eq!(text2, "-12.2");
        assert_eq!(add_string(None, 0, -1), "(null)");
        assert_eq!(add_string(Some("hi"), 5, -1), "hi   ");
        assert_eq!(add_string(Some("hello"), 0, 3), "hel");
        assert_eq!(byte_length("ab\0cd", 10), 2);
        assert_eq!(byte_length("abcdef", 3), 3);
    }
}

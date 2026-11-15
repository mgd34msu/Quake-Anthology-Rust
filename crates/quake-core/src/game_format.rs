// SPDX-License-Identifier: GPL-2.0-or-later
//! Game-side printf. Port of `content/q3/base/game/format.ts`:
//! `bg_lib.c` AddInt/AddFloat/AddString and vsprintf with
//! `Com_sprintf` destination bounds.

use crate::numeric::int32;

pub enum GameFormatArgument {
    Number(f64),
    Text(String),
    Null,
}

const BIG_BUFFER_BYTES: usize = 32_000;
const LADJUST: i32 = 0x04;
const ZEROPAD: i32 = 0x80;

struct FormatOutput {
    value: Vec<u8>,
}

impl FormatOutput {
    fn new() -> Self {
        FormatOutput { value: Vec::new() }
    }

    fn append_byte(&mut self, byte: u8) {
        self.reserve(1);
        self.value.push(byte);
    }

    fn append_bytes(&mut self, value: &[u8], length: usize) {
        self.reserve(length);
        self.value
            .extend_from_slice(&value[..length.min(value.len())]);
    }

    fn append_repeated(&mut self, byte: u8, count: i32) {
        if count < 0 {
            panic!("game format padding count is unsafe");
        }
        self.reserve(count as usize);
        for _ in 0..count {
            self.value.push(byte);
        }
    }

    fn finish(self, max_bytes: usize) -> String {
        let visible_len = self
            .value
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(self.value.len());
        String::from_utf8_lossy(&self.value[..visible_len.min(max_bytes - 1)]).into_owned()
    }

    fn reserve(&self, bytes: usize) {
        if self.value.len() + bytes >= BIG_BUFFER_BYTES {
            panic!("game format exceeds the 32000-byte Com_sprintf buffer");
        }
    }
}

fn byte_length(value: &str, limit: usize) -> usize {
    let end = value.len().min(limit);
    let mut index = 0;
    while index < end {
        let byte = value.as_bytes()[index];
        if byte == 0 {
            return index;
        }
        index += 1;
    }
    end
}

fn argument_at<'a>(
    args: &'a [GameFormatArgument],
    index: usize,
    specifier: char,
) -> &'a GameFormatArgument {
    match args.get(index) {
        Some(value) => value,
        None => panic!("missing argument {} for %{}", index, specifier),
    }
}

fn integer_argument(value: &GameFormatArgument, index: usize, specifier: char) -> i32 {
    match value {
        GameFormatArgument::Number(number) => {
            let truncated = int32(*number);
            if !number.is_finite() || *number != truncated as f64 {
                panic!(
                    "argument {} for %{} must be a signed 32-bit integer",
                    index, specifier
                );
            }
            truncated
        }
        _ => panic!("argument {} for %{} must be a number", index, specifier),
    }
}

fn float_argument(value: &GameFormatArgument, index: usize) -> f32 {
    match value {
        GameFormatArgument::Number(number) => {
            let stored = *number as f32;
            if !stored.is_finite() || stored.abs() > 2_147_483_647.0 {
                panic!(
                    "argument {} for %f is outside the source's safe int-cast range",
                    index
                );
            }
            stored
        }
        _ => panic!("argument {} for %f must be a number", index),
    }
}

fn reversed_integer_bytes(value: i32) -> Vec<u8> {
    let signed_value = value;
    let mut remaining: i64 = if value < 0 {
        (value as i64).unsigned_abs() as i64 * -1
    } else {
        value as i64
    };
    if value < 0 {
        remaining = -(value as i64);
    } else {
        remaining = value as i64;
    }
    let mut bytes: Vec<u8> = Vec::new();
    let mut left = remaining;
    loop {
        bytes.push((48 + (left % 10) as i32) as u8);
        left /= 10;
        if left == 0 {
            break;
        }
    }
    if signed_value < 0 {
        bytes.push(45);
    }
    bytes
}

fn add_int(output: &mut FormatOutput, value: i32, width: i32, flags: i32) {
    let reversed = reversed_integer_bytes(value);
    if flags & LADJUST == 0 {
        let padding = if width > reversed.len() as i32 {
            width - reversed.len() as i32
        } else {
            0
        };
        output.append_repeated(if flags & ZEROPAD != 0 { 48 } else { 32 }, padding);
    }
    for index in (0..reversed.len()).rev() {
        output.append_byte(reversed[index]);
    }
    if flags & LADJUST != 0 {
        let remaining_width = int32((width - reversed.len() as i32) as f64);
        if remaining_width < 0 {
            panic!("left-adjusted integer width would enter the source's negative padding loop");
        }
        output.append_repeated(if flags & ZEROPAD != 0 { 48 } else { 32 }, remaining_width);
    }
}

fn add_float(output: &mut FormatOutput, value: f32, width: i32, precision: i32) {
    let signed_value = value;
    let mut remaining = if value < 0.0 { -value } else { value };
    let integer = remaining.trunc() as i32;
    let mut reversed = reversed_integer_bytes(integer);
    if signed_value < 0.0 {
        reversed.push(45);
    }
    let padding = if width > reversed.len() as i32 {
        width - reversed.len() as i32
    } else {
        0
    };
    output.append_repeated(32, padding);
    for index in (0..reversed.len()).rev() {
        output.append_byte(reversed[index]);
    }
    let digits = if precision < 0 { 6 } else { precision };
    if digits > 32 {
        panic!("float precision would overflow AddFloat's 32-byte digit buffer");
    }
    if digits == 0 {
        return;
    }
    output.append_byte(46);
    for _ in 0..digits {
        remaining = remaining - remaining.trunc();
        remaining = remaining * 10.0;
        output.append_byte((48 + ((remaining.trunc() as i32) % 10)) as u8);
    }
}

fn add_string(output: &mut FormatOutput, value: &GameFormatArgument, width: i32, precision: i32) {
    let (text, effective_precision) = match value {
        GameFormatArgument::Null => ("(null)".to_string(), -1),
        GameFormatArgument::Text(text) => (text.clone(), precision),
        _ => panic!("%s requires a string or null"),
    };
    let length = byte_length(
        &text,
        if effective_precision < 0 {
            text.len()
        } else {
            effective_precision as usize
        },
    );
    output.append_bytes(text.as_bytes(), length);
    let padding = int32((width - length as i32) as f64);
    if padding > 0 {
        output.append_repeated(32, padding);
    }
}

fn format_byte(format: &[u8], index: usize) -> Option<u8> {
    match format.get(index) {
        Some(byte) if *byte != 0 => Some(*byte),
        _ => None,
    }
}

/// Formats byte strings with the QVM bg_lib.c rules, then applies Q_strncpyz bounds.
pub fn game_format(format: &str, args: &[GameFormatArgument], max_bytes: usize) -> String {
    if max_bytes < 1 {
        panic!("game format destination capacity must be a positive safe integer");
    }
    let format_bytes = format.as_bytes();
    let mut output = FormatOutput::new();
    let mut cursor: usize = 0;
    let mut argument_index: usize = 0;
    loop {
        let Some(literal) = format_byte(format_bytes, cursor) else {
            break;
        };
        if literal != 37 {
            output.append_byte(literal);
            cursor += 1;
            continue;
        }
        cursor += 1;
        let mut flags: i32 = 0;
        let mut width: i32 = 0;
        let mut precision: i32 = -1;
        loop {
            let Some(specifier_byte) = format_byte(format_bytes, cursor) else {
                panic!("unterminated game format specifier");
            };
            cursor += 1;
            if specifier_byte == 45 {
                flags |= LADJUST;
                continue;
            }
            if specifier_byte == 46 {
                let mut parsed: i32 = 0;
                while let Some(digit) = format_byte(format_bytes, cursor) {
                    if !(48..=57).contains(&digit) {
                        break;
                    }
                    parsed = int32((parsed.wrapping_mul(10) + (digit - 48) as i32) as f64);
                    cursor += 1;
                }
                precision = if parsed < 0 { -1 } else { parsed };
                continue;
            }
            if specifier_byte == 48 {
                flags |= ZEROPAD;
                continue;
            }
            if (49..=57).contains(&specifier_byte) {
                let mut parsed: i32 = 0;
                let mut digit = specifier_byte;
                while (48..=57).contains(&digit) {
                    parsed = int32((parsed.wrapping_mul(10) + (digit - 48) as i32) as f64);
                    let Some(next) = format_byte(format_bytes, cursor) else {
                        panic!("unterminated game format specifier");
                    };
                    cursor += 1;
                    digit = next;
                }
                width = parsed;
                cursor -= 1;
                continue;
            }
            let specifier = specifier_byte as char;
            if specifier_byte == 37 {
                output.append_byte(37);
                break;
            }
            let argument = argument_at(args, argument_index, specifier);
            if specifier_byte == 100 || specifier_byte == 105 {
                add_int(
                    &mut output,
                    integer_argument(argument, argument_index, specifier),
                    width,
                    flags,
                );
            } else if specifier_byte == 102 {
                add_float(
                    &mut output,
                    float_argument(argument, argument_index),
                    width,
                    precision,
                );
            } else if specifier_byte == 115 {
                match argument {
                    GameFormatArgument::Text(_) | GameFormatArgument::Null => {
                        add_string(&mut output, argument, width, precision);
                    }
                    _ => panic!(
                        "argument {} for %s must be a string or null",
                        argument_index
                    ),
                }
            } else {
                output.append_byte(integer_argument(argument, argument_index, specifier) as u8);
            }
            argument_index += 1;
            break;
        }
    }
    output.finish(max_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(value: f64) -> GameFormatArgument {
        GameFormatArgument::Number(value)
    }

    fn text(value: &str) -> GameFormatArgument {
        GameFormatArgument::Text(value.to_string())
    }

    #[test]
    fn matches_oracle() {
        let cases: Vec<(&str, Vec<GameFormatArgument>, &str)> = vec![
            ("%05d", vec![number(42.0)], "00042"),
            ("%-8d", vec![number(7.0)], "7       "),
            ("%10.3f", vec![number(1.23456)], "         1.234"),
            ("%1.2f", vec![number(3.14159)], "3.14"),
            ("%5.2f", vec![number(12.0)], "   12.00"),
            ("%s", vec![text("hello")], "hello"),
            ("%-16s|", vec![text("abc")], "abc             |"),
            ("%i", vec![number(-99.0)], "-99"),
            ("%05.2f", vec![number(3.5)], "    3.50"),
            ("%d/%d", vec![number(1.0), number(2.0)], "1/2"),
            ("100%%", vec![], "100%"),
            ("%2d", vec![number(7.0)], " 7"),
            ("%.0f", vec![number(2.7)], "2"),
            ("%04x", vec![number(65.0)], "A"),
            ("%-5s.", vec![text("xy")], "xy   ."),
            ("%08d", vec![number(-123.0)], "0000-123"),
            ("%1.0f", vec![number(0.5)], "0"),
            ("%.2f", vec![number(1.5)], "1.50"),
        ];
        for (format, args, expected) in cases {
            assert_eq!(
                game_format(format, &args, BIG_BUFFER_BYTES),
                expected,
                "{}",
                format
            );
        }
    }
}

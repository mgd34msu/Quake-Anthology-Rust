// SPDX-License-Identifier: GPL-2.0-or-later
//! C printf format-directive parser.
//! Port of `parse` in `src/guest/runtime/common/format.ts`.

/// Format dialect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatDialect {
    Windows,
    SystemV,
}

/// Format argument type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatArgumentType {
    Int,
    Int64,
    Pointer,
    Double,
    LongDouble,
}

/// One argument reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormatReference {
    pub arg_type: FormatArgumentType,
    pub index: usize,
}

/// Width/precision amount.
#[derive(Clone, Debug, PartialEq)]
pub enum FormatAmount {
    Literal { value: i32 },
    Argument { reference: FormatReference },
}

/// One conversion directive.
#[derive(Clone, Debug, PartialEq)]
pub struct FormatConversion {
    pub code: char,
    pub length: String,
    pub flags: String,
    pub width: FormatAmount,
    pub precision: Option<FormatAmount>,
    pub argument: FormatReference,
}

/// One format token.
#[derive(Clone, Debug, PartialEq)]
pub enum FormatToken {
    Literal { text: String },
    Conversion { conversion: FormatConversion },
}

/// Parsed printf format.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ParsedFormat {
    pub tokens: Vec<FormatToken>,
    pub positional: bool,
    pub references: Vec<FormatReference>,
}

/// Format failure with an errno.
#[derive(Clone, Debug, PartialEq)]
pub struct FormatParseError {
    pub errno: i32,
    pub message: String,
}

fn integer_bits(length: &str, dialect: FormatDialect, pointer_bytes: usize) -> usize {
    match length {
        "hh" => 8,
        "h" => 16,
        "ll" | "j" | "I64" | "q" => 64,
        "L" => match dialect {
            FormatDialect::SystemV => 64,
            FormatDialect::Windows => 32,
        },
        "l" => match dialect {
            FormatDialect::Windows => 32,
            FormatDialect::SystemV => pointer_bytes * 8,
        },
        "z" | "t" | "I" => pointer_bytes * 8,
        _ => 32,
    }
}

/// `parse` in `src/guest/runtime/common/format.ts`.
pub fn parse_format(
    text: &str,
    dialect: FormatDialect,
    pointer_bytes: usize,
) -> Result<ParsedFormat, FormatParseError> {
    let text: Vec<char> = text.chars().collect();
    let mut tokens: Vec<FormatToken> = Vec::new();
    let mut references: Vec<FormatReference> = Vec::new();
    let mut at = 0usize;
    let mut sequence = 0usize;
    let mut positional = false;
    let mut sequential = false;
    let invalid = || FormatParseError {
        errno: 22,
        message: "Invalid guest printf conversion".to_string(),
    };
    let width_errno = match dialect {
        FormatDialect::Windows => 132,
        FormatDialect::SystemV => 75,
    };
    let number = |at: &mut usize| -> Result<i32, FormatParseError> {
        let start = *at;
        while *at < text.len() && text[*at].is_ascii_digit() {
            *at += 1;
        }
        let value: i64 = text[start..*at]
            .iter()
            .collect::<String>()
            .parse()
            .unwrap_or(0);
        if value > 0x7fff_ffff {
            return Err(FormatParseError {
                errno: width_errno,
                message: "printf width exceeds INT_MAX".to_string(),
            });
        }
        Ok(value as i32)
    };
    while at < text.len() {
        let start = at;
        while at < text.len() && text[at] != '%' {
            at += 1;
        }
        if at > start {
            tokens.push(FormatToken::Literal {
                text: text[start..at].iter().collect(),
            });
        }
        if at == text.len() {
            break;
        }
        at += 1;
        if at < text.len() && text[at] == '%' {
            tokens.push(FormatToken::Literal {
                text: "%".to_string(),
            });
            at += 1;
            continue;
        }
        // Optional positional index: `N$` (System V only).
        let mut index: Option<usize> = None;
        {
            let saved = at;
            let value = number(&mut at)?;
            if at < text.len() && text[at] == '$' {
                if dialect == FormatDialect::Windows || value < 1 || value > 4096 {
                    return Err(invalid());
                }
                at += 1;
                index = Some((value - 1) as usize);
            } else {
                at = saved;
            }
        }
        let mut flags = String::new();
        while at < text.len() && "-+ #0'".contains(text[at]) {
            flags.push(text[at]);
            at += 1;
        }
        let width = if at < text.len() && text[at] == '*' {
            at += 1;
            FormatAmount::Argument {
                reference: index_ref(
                    &mut positional,
                    &mut sequential,
                    FormatArgumentType::Int,
                    index.take(),
                    &mut sequence,
                    &mut references,
                )?,
            }
        } else {
            FormatAmount::Literal {
                value: number(&mut at)?,
            }
        };
        let precision = if at < text.len() && text[at] == '.' {
            at += 1;
            if at < text.len() && text[at] == '*' {
                at += 1;
                Some(FormatAmount::Argument {
                    reference: index_ref(
                        &mut positional,
                        &mut sequential,
                        FormatArgumentType::Int,
                        index.take(),
                        &mut sequence,
                        &mut references,
                    )?,
                })
            } else {
                Some(FormatAmount::Literal {
                    value: number(&mut at)?,
                })
            }
        } else {
            None
        };
        let mut length = String::new();
        for candidate in [
            "I64", "I32", "hh", "ll", "h", "l", "L", "j", "z", "t", "I", "w", "q",
        ] {
            let remaining: String = text[at..].iter().take(candidate.chars().count()).collect();
            if remaining == candidate {
                length = candidate.to_string();
                at += candidate.chars().count();
                break;
            }
        }
        if at >= text.len() {
            return Err(invalid());
        }
        let code = text[at];
        at += 1;
        if !"diouxXfFeEgGaAcCsSpn".contains(code) {
            return Err(invalid());
        }
        if dialect == FormatDialect::SystemV && ["I", "I32", "I64", "w"].contains(&length.as_str())
        {
            return Err(invalid());
        }
        let arg_type = if "fFeEgGaA".contains(code) {
            if length == "L" {
                FormatArgumentType::LongDouble
            } else {
                FormatArgumentType::Double
            }
        } else if "sSpn".contains(code) {
            FormatArgumentType::Pointer
        } else if "cC".contains(code) {
            FormatArgumentType::Int
        } else if integer_bits(&length, dialect, pointer_bytes) == 64 {
            FormatArgumentType::Int64
        } else {
            FormatArgumentType::Int
        };
        let argument = index_ref(
            &mut positional,
            &mut sequential,
            arg_type,
            index,
            &mut sequence,
            &mut references,
        )?;
        tokens.push(FormatToken::Conversion {
            conversion: FormatConversion {
                code,
                length,
                flags,
                width,
                precision,
                argument,
            },
        });
    }
    Ok(ParsedFormat {
        tokens,
        positional,
        references,
    })
}

fn index_ref(
    positional: &mut bool,
    sequential: &mut bool,
    arg_type: FormatArgumentType,
    index: Option<usize>,
    sequence: &mut usize,
    references: &mut Vec<FormatReference>,
) -> Result<FormatReference, FormatParseError> {
    let invalid = || FormatParseError {
        errno: 22,
        message: "Invalid guest printf conversion".to_string(),
    };
    match index {
        None => *sequential = true,
        Some(_) => *positional = true,
    }
    if *positional && *sequential {
        return Err(invalid());
    }
    let resolved = index.unwrap_or(*sequence);
    if index.is_none() {
        *sequence += 1;
    }
    let reference = FormatReference {
        arg_type,
        index: resolved,
    };
    references.push(reference.clone());
    Ok(reference)
}

// ---------------------------------------------------------------------
// `formatGuestBuffer` orchestrator (`src/guest/runtime/common/format.ts`).
// ---------------------------------------------------------------------

use quake_foundation::biguint::BigUint;

use crate::floating::decode_binary;
use crate::qvm_float_format::{format_float, FormatRounding};

/// Buffer termination dialect (`GuestFormatRequest.termination`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatTermination {
    C99,
    Ucrt,
    UcrtLegacy,
}

/// Orchestrator options (`GuestFormatRequest` buffer leg).
#[derive(Clone, Debug)]
pub struct FormatBufferRequest {
    pub dialect: FormatDialect,
    pub pointer_bytes: usize,
    pub termination: FormatTermination,
    pub continue_count: bool,
    pub capacity: usize,
    pub buffer_present: bool,
    pub rounding: FormatRounding,
    pub exponent_digits: usize,
    pub fortify: bool,
}

/// One resolved format argument value.
#[derive(Clone, Debug, PartialEq)]
pub enum FormatValue {
    Int(i64),
    Uint(u64),
    Float(f64),
    Pointer(Option<i64>),
    String(String),
}

/// Orchestrator result (`GuestFormatResult`).
#[derive(Clone, Debug, PartialEq)]
pub struct FormatBufferResult {
    pub result: i64,
    pub errno: Option<i32>,
}

/// Orchestrator failure (`FormatFailure` / `GuestFormatFortifyFailure`).
#[derive(Clone, Debug, PartialEq)]
pub struct FormatBufferError {
    pub errno: i32,
    pub message: String,
}

struct Output {
    total: i64,
    used: usize,
    capacity: usize,
    buffer_present: bool,
    termination: FormatTermination,
    continue_count: bool,
    dialect: FormatDialect,
    buffer_full: bool,
}

impl Output {
    fn append(&mut self, text: &str, buffer: &mut [u8]) {
        if text.is_empty() {
            return;
        }
        let available = if self.buffer_present {
            self.capacity.saturating_sub(self.used)
        } else {
            0
        };
        let copied = available.min(text.len());
        if self.buffer_present && copied > 0 {
            buffer[self.used..self.used + copied].copy_from_slice(&text.as_bytes()[..copied]);
            self.used += copied;
        }
        if self.buffer_present
            && self.termination != FormatTermination::C99
            && !self.continue_count
            && copied < text.len()
        {
            self.buffer_full = true;
        }
        self.total += text.len() as i64;
    }

    fn repeat(&mut self, character: char, count: usize, buffer: &mut [u8]) {
        if count == 0 {
            return;
        }
        if self.buffer_present && self.termination != FormatTermination::C99 && !self.continue_count
        {
            let mut remaining = count;
            while remaining > 0 {
                let chunk = remaining.min(4096);
                let text = character.to_string().repeat(chunk);
                self.append(&text, buffer);
                remaining -= chunk;
            }
            return;
        }
        let available = if self.buffer_present {
            self.capacity.saturating_sub(self.used)
        } else {
            0
        };
        let copied = count.min(available);
        let mut at = 0;
        while at < copied {
            let chunk = (copied - at).min(4096);
            let text = character.to_string().repeat(chunk);
            self.append(&text, buffer);
            at += chunk;
        }
        self.total += (count - copied) as i64;
    }

    fn finish(&mut self, errno: Option<i32>, buffer: &mut [u8]) -> FormatBufferResult {
        if !self.buffer_present {
            let result = if errno.is_none() { self.total } else { -1 };
            return FormatBufferResult { result, errno };
        }
        match self.termination {
            FormatTermination::UcrtLegacy => {
                if (self.used as i64) < self.capacity as i64 {
                    buffer[self.used] = 0;
                }
                let result =
                    if errno.is_some() || self.buffer_full || self.total > self.capacity as i64 {
                        -1
                    } else {
                        self.total
                    };
                FormatBufferResult { result, errno }
            }
            FormatTermination::C99 | FormatTermination::Ucrt => {
                let at = if errno.is_some()
                    && self.dialect == FormatDialect::Windows
                    && self.termination == FormatTermination::C99
                {
                    0
                } else if self.used >= self.capacity {
                    self.capacity.saturating_sub(1)
                } else {
                    self.used
                };
                if self.capacity > 0 {
                    buffer[at] = 0;
                }
                if self.termination == FormatTermination::Ucrt
                    && (self.capacity == 0 || self.used == self.capacity)
                {
                    return FormatBufferResult {
                        result: if self.capacity == 0 { -1 } else { -2 },
                        errno,
                    };
                }
                FormatBufferResult {
                    result: if errno.is_none() { self.total } else { -1 },
                    errno,
                }
            }
        }
    }
}

fn integer_value(value: &FormatValue) -> Result<i128, FormatBufferError> {
    match value {
        FormatValue::Int(value) => Ok(*value as i128),
        FormatValue::Uint(value) => Ok(*value as i128),
        FormatValue::Pointer(value) => Ok(value.unwrap_or(0) as i128),
        _ => Err(FormatBufferError {
            errno: 22,
            message: "printf argument used with conflicting types".to_string(),
        }),
    }
}

fn truncate_bits(value: i128, bits: usize, signed: bool) -> i128 {
    let mask = if bits >= 128 {
        i128::MAX
    } else if bits == 0 {
        0
    } else {
        (1i128 << bits) - 1
    };
    let unsigned = (value as u128 & mask as u128) as i128;
    if signed {
        let sign = 1i128 << (bits - 1);
        if unsigned & sign != 0 {
            unsigned - (1i128 << bits)
        } else {
            unsigned
        }
    } else {
        unsigned
    }
}

/// Render `parsed` against `values` into `output` (exactly `capacity`
/// bytes when `buffer_present`). `get_string(pointer, precision)`
/// resolves `%s` guest pointers host-side; `write_count` receives the
/// running total for `%n`. Real rendering over `parse_format` outputs
/// and `qvm_float_format::format_float`.
pub fn render_format_buffer(
    parsed: &ParsedFormat,
    values: &[FormatValue],
    request: &FormatBufferRequest,
    get_string: &dyn Fn(i64, Option<usize>) -> String,
    write_count: &mut dyn FnMut(i64, usize, i64),
    output: &mut [u8],
) -> Result<FormatBufferResult, FormatBufferError> {
    let mut out = Output {
        total: 0,
        used: 0,
        capacity: request.capacity,
        buffer_present: request.buffer_present,
        termination: request.termination,
        continue_count: request.continue_count,
        dialect: request.dialect,
        buffer_full: false,
    };
    let read = |parsed: &ParsedFormat,
                reference: &FormatReference|
     -> Result<&FormatValue, FormatBufferError> {
        values.get(reference.index).ok_or(FormatBufferError {
            errno: 22,
            message: if parsed.positional {
                "Missing positional printf argument".to_string()
            } else {
                "Missing printf argument".to_string()
            },
        })
    };
    for token in &parsed.tokens {
        match token {
            FormatToken::Literal { text } => {
                out.append(text, output);
                if out.buffer_full {
                    return Ok(out.finish(None, output));
                }
            }
            FormatToken::Conversion { conversion } => {
                let width: i32 = match &conversion.width {
                    FormatAmount::Literal { value } => *value,
                    FormatAmount::Argument { reference } => {
                        integer_value(read(parsed, reference)?)? as i32
                    }
                };
                let precision: Option<i32> = match &conversion.precision {
                    None => None,
                    Some(FormatAmount::Literal { value }) => Some(*value),
                    Some(FormatAmount::Argument { reference }) => {
                        Some(integer_value(read(parsed, reference)?)? as i32)
                    }
                };
                let precision = precision.filter(|value| *value >= 0);
                let precision_usize = precision
                    .map(|value| {
                        if value > 1_048_576 {
                            return Err(FormatBufferError {
                                errno: 22,
                                message: "Guest printf precision exceeds runtime conversion limit"
                                    .to_string(),
                            });
                        }
                        Ok(value as usize)
                    })
                    .transpose()?;
                let left = conversion.flags.contains('-') || width < 0;
                let width = (width as i64).abs() as usize;
                let alternate = conversion.flags.contains('#');
                let plus = conversion.flags.contains('+');
                let blank = conversion.flags.contains(' ');
                let mut zero = conversion.flags.contains('0') && !left;
                let value = read(parsed, &conversion.argument)?;
                let code = conversion.code;
                let (mut prefix, mut body): (String, String) = match code {
                    'd' | 'i' | 'o' | 'u' | 'x' | 'X' => {
                        let signed = code == 'd' || code == 'i';
                        let bits = integer_bits(
                            &conversion.length,
                            request.dialect,
                            request.pointer_bytes,
                        );
                        let number = truncate_bits(integer_value(value)?, bits, signed);
                        let magnitude = (if number < 0 { -number } else { number }) as u128;
                        let radix = match code {
                            'o' => 8,
                            'x' | 'X' => 16,
                            _ => 10,
                        };
                        let mut body = if precision == Some(0) && magnitude == 0 {
                            String::new()
                        } else {
                            to_radix(magnitude, radix)
                        };
                        if code == 'X' {
                            body = body.to_uppercase();
                        }
                        let min = precision_usize.unwrap_or(1);
                        if body.len() < min {
                            body = "0".repeat(min - body.len()) + &body;
                        }
                        if precision.is_some() {
                            zero = false;
                        }
                        let prefix = if signed {
                            if number < 0 {
                                "-".to_string()
                            } else if plus {
                                "+".to_string()
                            } else if blank {
                                " ".to_string()
                            } else {
                                String::new()
                            }
                        } else if alternate && radix == 16 && magnitude != 0 {
                            if code == 'X' {
                                "0X".to_string()
                            } else {
                                "0x".to_string()
                            }
                        } else if alternate && radix == 8 && !body.starts_with('0') {
                            "0".to_string()
                        } else {
                            String::new()
                        };
                        (prefix, body)
                    }
                    'f' | 'F' | 'e' | 'E' | 'g' | 'G' | 'a' | 'A' => {
                        if let FormatValue::Float(raw) = value {
                            let binary = decode_binary(&BigUint::from_u64(raw.to_bits()), 64);
                            let mut body = format_float(
                                &binary,
                                &code.to_string(),
                                precision_usize,
                                alternate,
                                request.rounding,
                                request.dialect == FormatDialect::Windows,
                                false,
                                request.exponent_digits,
                            )
                            .map_err(|message| FormatBufferError { errno: 22, message })?;
                            let mut prefix = if binary_sign(&binary) == 1 {
                                "-".to_string()
                            } else if plus {
                                "+".to_string()
                            } else if blank {
                                " ".to_string()
                            } else {
                                String::new()
                            };
                            if !matches!(binary, crate::floating::BinaryValue::Finite { .. }) {
                                zero = false;
                            }
                            if body.starts_with("0x") || body.starts_with("0X") {
                                prefix += &body[..2];
                                body.drain(..2);
                            }
                            (prefix, body)
                        } else {
                            return Err(FormatBufferError {
                                errno: 22,
                                message: "printf float argument required".to_string(),
                            });
                        }
                    }
                    'p' => {
                        let pointer = integer_value(value)? as u64;
                        if request.dialect == FormatDialect::Windows {
                            (
                                String::new(),
                                format!("{:0width$X}", pointer, width = request.pointer_bytes * 2),
                            )
                        } else if pointer == 0 {
                            zero = false;
                            (String::new(), "(nil)".to_string())
                        } else {
                            (
                                String::new(),
                                "0x".to_string() + &to_radix(pointer as u128, 16),
                            )
                        }
                    }
                    's' | 'S' => {
                        zero = false;
                        let pointer = match value {
                            FormatValue::Pointer(pointer) => pointer.unwrap_or(0),
                            FormatValue::String(_) => 0,
                            _ => {
                                return Err(FormatBufferError {
                                    errno: 22,
                                    message: "printf argument used with conflicting types"
                                        .to_string(),
                                })
                            }
                        };
                        let text = match value {
                            FormatValue::String(text) => text.clone(),
                            _ => get_string(pointer, precision_usize),
                        };
                        (String::new(), text)
                    }
                    'c' | 'C' => {
                        zero = false;
                        let number = integer_value(value)? as u8;
                        (String::new(), (number as char).to_string())
                    }
                    'n' => {
                        if request.dialect == FormatDialect::Windows {
                            return Err(FormatBufferError {
                                errno: 22,
                                message: "UCRT printf count output is disabled".to_string(),
                            });
                        }
                        if request.fortify {
                            return Err(FormatBufferError {
                                errno: 75,
                                message: "glibc %n in writable format storage".to_string(),
                            });
                        }
                        let pointer = match value {
                            FormatValue::Pointer(pointer) => pointer.ok_or(FormatBufferError {
                                errno: 22,
                                message: "Null printf count pointer".to_string(),
                            })?,
                            _ => {
                                return Err(FormatBufferError {
                                    errno: 22,
                                    message: "printf argument used with conflicting types"
                                        .to_string(),
                                })
                            }
                        };
                        let bytes = (integer_bits(
                            &conversion.length,
                            request.dialect,
                            request.pointer_bytes,
                        ) / 8) as usize;
                        write_count(pointer, bytes, out.total);
                        continue;
                    }
                    _ => {
                        return Err(FormatBufferError {
                            errno: 22,
                            message: "Invalid guest printf conversion".to_string(),
                        });
                    }
                };
                let padding = width.saturating_sub(prefix.len() + body.len());
                if !left && !zero {
                    out.repeat(' ', padding, output);
                }
                out.append(&prefix, output);
                if zero {
                    out.repeat('0', padding, output);
                }
                out.append(&body, output);
                if left {
                    out.repeat(' ', padding, output);
                }
                let _ = std::mem::take(&mut body);
                let _ = std::mem::take(&mut prefix);
                if out.buffer_full {
                    return Ok(out.finish(None, output));
                }
            }
        }
    }
    Ok(out.finish(None, output))
}

fn to_radix(mut value: u128, radix: u32) -> String {
    if value == 0 {
        return "0".to_string();
    }
    let mut digits = Vec::new();
    while value > 0 {
        let digit = (value % radix as u128) as u32;
        digits.push(std::char::from_digit(digit, radix).unwrap_or('0'));
        value /= radix as u128;
    }
    digits.reverse();
    digits.into_iter().collect()
}

fn binary_sign(value: &crate::floating::BinaryValue) -> i32 {
    match value {
        crate::floating::BinaryValue::Finite { sign, .. }
        | crate::floating::BinaryValue::Infinity { sign }
        | crate::floating::BinaryValue::Nan { sign, .. }
        | crate::floating::BinaryValue::Unsupported { sign } => *sign as i32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_and_simple_conversions() {
        let parsed = parse_format("hello %d world %s", FormatDialect::Windows, 4).unwrap();
        assert_eq!(parsed.tokens.len(), 4);
        assert!(!parsed.positional);
        assert_eq!(parsed.references.len(), 2);
        assert_eq!(parsed.references[0].arg_type, FormatArgumentType::Int);
        assert_eq!(parsed.references[1].arg_type, FormatArgumentType::Pointer);
        assert_eq!(
            (parsed.references[0].index, parsed.references[1].index),
            (0, 1)
        );
    }

    #[test]
    fn positional_is_system_v_only() {
        let parsed = parse_format("%2$s %1$d", FormatDialect::SystemV, 8).unwrap();
        assert!(parsed.positional);
        assert_eq!(parsed.references[0].index, 1);
        assert_eq!(parsed.references[1].index, 0);
        assert!(parse_format("%1$d", FormatDialect::Windows, 4).is_err());
    }

    #[test]
    fn mixed_positional_sequential_rejected() {
        assert!(parse_format("%1$d %d", FormatDialect::SystemV, 8).is_err());
    }

    #[test]
    fn star_width_and_length_types() {
        let parsed = parse_format("%*d %lf %lld", FormatDialect::SystemV, 8).unwrap();
        assert_eq!(parsed.references[0].arg_type, FormatArgumentType::Int);
        assert_eq!(parsed.references[1].arg_type, FormatArgumentType::Int);
        assert_eq!(parsed.references[2].arg_type, FormatArgumentType::Double);
        assert_eq!(parsed.references[3].arg_type, FormatArgumentType::Int64);
    }

    fn buffer_request() -> FormatBufferRequest {
        FormatBufferRequest {
            dialect: FormatDialect::Windows,
            pointer_bytes: 4,
            termination: FormatTermination::C99,
            continue_count: false,
            capacity: 64,
            buffer_present: true,
            rounding: FormatRounding::Nearest,
            exponent_digits: 2,
            fortify: false,
        }
    }

    #[test]
    fn buffer_rendering_covers_integer_and_float() {
        let parsed =
            parse_format("val=%d hex=%#x float=%f end", FormatDialect::Windows, 4).unwrap();
        let values = vec![
            FormatValue::Int(-42),
            FormatValue::Int(255),
            FormatValue::Float(1.5),
        ];
        let mut output = vec![0u8; 64];
        let counts = std::cell::RefCell::new(Vec::new());
        let mut write_count = |_, _, _| {
            counts.borrow_mut().push(());
        };
        let result = render_format_buffer(
            &parsed,
            &values,
            &buffer_request(),
            &|_, _| String::new(),
            &mut write_count,
            &mut output,
        )
        .unwrap();
        let end = output.iter().position(|byte| *byte == 0).unwrap();
        let text = String::from_utf8_lossy(&output[..end]).to_string();
        assert!(text.starts_with("val=-42"), "unexpected {text}");
        assert!(text.contains("0xff"), "unexpected {text}");
        assert!(text.contains("1.500000"), "unexpected {text}");
        assert_eq!(result.result, end as i64);
        assert!(counts.borrow().is_empty());
    }

    #[test]
    fn buffer_rendering_honors_truncation_and_count_codes() {
        let parsed = parse_format("abcdefgh%n", FormatDialect::SystemV, 8).unwrap();
        let mut request = buffer_request();
        request.dialect = FormatDialect::SystemV;
        request.pointer_bytes = 8;
        request.termination = FormatTermination::Ucrt;
        request.capacity = 5;
        let values = vec![FormatValue::Pointer(Some(16))];
        let mut output = vec![0u8; 5];
        let written = std::cell::RefCell::new(Vec::new());
        let mut write_count = |address: i64, bytes: usize, total: i64| {
            written.borrow_mut().push((address, bytes, total));
        };
        let result = render_format_buffer(
            &parsed,
            &values,
            &request,
            &|_, _| String::new(),
            &mut write_count,
            &mut output,
        )
        .unwrap();
        // Buffer fills before `%n` runs, so no count write observes it.
        assert!(written.borrow().is_empty());
        assert_eq!(result.result, -2);
        let windows = parse_format("%n", FormatDialect::Windows, 4).unwrap();
        let mut output = vec![0u8; 64];
        let mut sink = |_, _, _| {};
        assert!(render_format_buffer(
            &windows,
            &[FormatValue::Pointer(Some(8))],
            &buffer_request(),
            &|_, _| String::new(),
            &mut sink,
            &mut output,
        )
        .is_err());
    }

    #[test]
    fn percent_escape_and_invalid() {
        let parsed = parse_format("100%% sure", FormatDialect::Windows, 4).unwrap();
        assert!(matches!(parsed.tokens[1], FormatToken::Literal { .. }));
        assert!(parse_format("%q", FormatDialect::Windows, 4).is_err());
        assert!(parse_format("%I", FormatDialect::SystemV, 8).is_err());
    }
}

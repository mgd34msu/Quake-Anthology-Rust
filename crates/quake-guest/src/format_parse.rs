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
            tokens.push(FormatToken::Literal { text: "%".to_string() });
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
            FormatAmount::Argument { reference: index_ref(&mut positional, &mut sequential, FormatArgumentType::Int, index.take(), &mut sequence, &mut references)? }
        } else {
            FormatAmount::Literal { value: number(&mut at)? }
        };
        let precision = if at < text.len() && text[at] == '.' {
            at += 1;
            if at < text.len() && text[at] == '*' {
                at += 1;
                Some(FormatAmount::Argument { reference: index_ref(&mut positional, &mut sequential, FormatArgumentType::Int, index.take(), &mut sequence, &mut references)? })
            } else {
                Some(FormatAmount::Literal { value: number(&mut at)? })
            }
        } else {
            None
        };
        let mut length = String::new();
        for candidate in ["I64", "I32", "hh", "ll", "h", "l", "L", "j", "z", "t", "I", "w", "q"] {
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
        if dialect == FormatDialect::SystemV && ["I", "I32", "I64", "w"].contains(&length.as_str()) {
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
        let argument = index_ref(&mut positional, &mut sequential, arg_type, index, &mut sequence, &mut references)?;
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
        assert_eq!((parsed.references[0].index, parsed.references[1].index), (0, 1));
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

    #[test]
    fn percent_escape_and_invalid() {
        let parsed = parse_format("100%% sure", FormatDialect::Windows, 4).unwrap();
        assert!(matches!(parsed.tokens[1], FormatToken::Literal { .. }));
        assert!(parse_format("%q", FormatDialect::Windows, 4).is_err());
        assert!(parse_format("%I", FormatDialect::SystemV, 8).is_err());
    }
}

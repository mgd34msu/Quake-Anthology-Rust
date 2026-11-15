// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle goldens for the lexer (`lexer.ts`).
//! Expected values captured from the TypeScript implementation
//! with Bun (`/tmp/oracles/lexer_golden2.ts`); comparisons exact.

use super::*;

fn drain(text: &str, flags: i32) -> (Vec<ScriptToken>, String, Vec<String>) {
    let mut lexer =
        ScriptLexer::new_text(text, "test.ls", flags, DEFAULT_SCRIPT_TOKEN_LIMIT).expect("lexer");
    let mut tokens = Vec::new();
    let mut error = String::new();
    loop {
        match lexer.next() {
            Ok(Some(record)) => tokens.push(record.token),
            Ok(None) => break,
            Err(failure) => {
                error = failure.diagnostic.message.clone();
                break;
            }
        }
    }
    let diagnostics = lexer
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.message.clone())
        .collect();
    (tokens, error, diagnostics)
}

fn kind_text(tokens: &[ScriptToken]) -> Vec<(String, String)> {
    tokens
        .iter()
        .map(|token| {
            let kind = match token {
                ScriptToken::Primitive { .. } => "primitive",
                ScriptToken::String { .. } => "string",
                ScriptToken::Literal { .. } => "literal",
                ScriptToken::Number { .. } => "number",
                ScriptToken::Name { .. } => "name",
                ScriptToken::Punctuation { .. } => "punctuation",
            };
            (kind.to_string(), token.read_text())
        })
        .collect()
}

impl ScriptToken {
    fn read_text(&self) -> String {
        match self {
            ScriptToken::Primitive { text, .. }
            | ScriptToken::String { text, .. }
            | ScriptToken::Literal { text, .. }
            | ScriptToken::Number { text, .. }
            | ScriptToken::Name { text, .. }
            | ScriptToken::Punctuation { text, .. } => text.clone(),
        }
    }
}

#[test]
fn names_golden() {
    let (tokens, error, diagnostics) = drain("hello world_1 _x", 0);
    assert!(error.is_empty());
    assert!(diagnostics.is_empty());
    assert_eq!(
        kind_text(&tokens),
        vec![
            ("name".to_string(), "hello".to_string()),
            ("name".to_string(), "world_1".to_string()),
            ("name".to_string(), "_x".to_string()),
        ]
    );
    let (tokens, error, _) = drain("a\nb  c", 0);
    assert!(error.is_empty());
    assert_eq!(tokens.len(), 3);
}

#[test]
fn numbers_golden() {
    let (tokens, error, _) = drain("0x1F 0XA 0xff", 0);
    assert!(error.is_empty());
    assert_eq!(
        kind_text(&tokens),
        vec![
            ("number".to_string(), "0x1".to_string()),
            ("name".to_string(), "F".to_string()),
            ("number".to_string(), "0XA".to_string()),
            ("number".to_string(), "0xff".to_string()),
        ]
    );
    let (tokens, _, _) = drain("010 09 08 0", 0);
    assert_eq!(
        kind_text(&tokens),
        vec![
            ("number".to_string(), "010".to_string()),
            ("number".to_string(), "09".to_string()),
            ("number".to_string(), "08".to_string()),
            ("number".to_string(), "0".to_string()),
        ]
    );
    let (tokens, _, _) = drain("42 3.14 1. .5 0.25", 0);
    assert_eq!(tokens.len(), 5);
    match &tokens[2] {
        ScriptToken::Number {
            integer_value,
            float_value,
            ..
        } => {
            assert_eq!(*integer_value, 4294967293u32);
            assert_eq!(*float_value, -3.8);
        }
        other => panic!("expected number, got {}", other.read_text()),
    }
    let (tokens, _, _) = drain("5UL 7L 9U 3.5F", 0);
    assert_eq!(
        kind_text(&tokens),
        vec![
            ("number".to_string(), "5".to_string()),
            ("number".to_string(), "7".to_string()),
            ("number".to_string(), "9".to_string()),
            ("number".to_string(), "3.5".to_string()),
            ("name".to_string(), "F".to_string()),
        ]
    );
    match &tokens[0] {
        ScriptToken::Number { flags, .. } => assert_eq!(*flags, 28680),
        _ => panic!("expected number"),
    }
    let (tokens, _, _) = drain("0b101 0B11", 0);
    assert_eq!(
        kind_text(&tokens),
        vec![
            ("number".to_string(), "0b101".to_string()),
            ("number".to_string(), "0B11".to_string()),
        ]
    );
    let (tokens, _, _) = drain("1.2.3 1..2 0b2 0x", 0);
    assert_eq!(tokens.len(), 5);
    match &tokens[0] {
        ScriptToken::Number {
            integer_value,
            float_value,
            ..
        } => {
            assert_eq!(*integer_value, 0);
            assert_eq!(*float_value, 1.2);
        }
        _ => panic!("expected number"),
    }
    match &tokens[1] {
        ScriptToken::Number { float_value, .. } => {
            assert_eq!(*float_value, 0.8200000000000001);
        }
        _ => panic!("expected number"),
    }
    let (tokens, _, _) = drain("0xCAFE 0xBEEF", 0);
    assert_eq!(
        kind_text(&tokens),
        vec![
            ("number".to_string(), "0x".to_string()),
            ("name".to_string(), "CAFE".to_string()),
            ("number".to_string(), "0x".to_string()),
            ("name".to_string(), "BEEF".to_string()),
        ]
    );
}

#[test]
fn strings_golden() {
    let (tokens, error, _) = drain("\"hello\" 'lit'", 0);
    assert!(error.is_empty());
    assert_eq!(
        kind_text(&tokens),
        vec![
            ("string".to_string(), "\"hello\"".to_string()),
            ("literal".to_string(), "'lit'".to_string()),
        ]
    );
    let (tokens, _, _) = drain("\"a\\nb\\x41\\101\\?c\"", 0);
    assert_eq!(tokens.len(), 1);
    match &tokens[0] {
        ScriptToken::String { value, .. } => assert_eq!(value, "a\nbAe?c"),
        _ => panic!("expected string"),
    }
    let (_, error, diagnostics) = drain("\"a\nb\"", 0);
    assert_eq!(error, "newline inside string \"a");
    assert_eq!(diagnostics, vec!["newline inside string \"a".to_string()]);
    let (_, error, diagnostics) = drain("\"abc", 0);
    assert_eq!(error, "missing trailing quote");
    assert_eq!(diagnostics, vec!["missing trailing quote".to_string()]);
    let (tokens, _, _) = drain("\"a\" \"b\" c", 0);
    assert_eq!(tokens.len(), 2);
    match &tokens[0] {
        ScriptToken::String { value, .. } => assert_eq!(value, "ab"),
        _ => panic!("expected string"),
    }
    let (tokens, _, _) = drain("\"a\" \"b\" c", LEXER_NO_STRING_CONCATENATION);
    assert_eq!(tokens.len(), 3);
    let (tokens, _, _) = drain("'a' '\\n'", 0);
    assert_eq!(tokens.len(), 1);
}

#[test]
fn comments_punctuation_golden() {
    let (tokens, error, _) = drain("a // x\nb /* y */ c /* multi\nline */ d", 0);
    assert!(error.is_empty());
    assert_eq!(
        kind_text(&tokens),
        vec![
            ("name".to_string(), "a".to_string()),
            ("name".to_string(), "b".to_string()),
            ("name".to_string(), "c".to_string()),
            ("name".to_string(), "d".to_string()),
        ]
    );
    let (tokens, error, _) = drain("a->b += c>>=3; d::e # f", 0);
    assert!(error.is_empty());
    assert_eq!(
        kind_text(&tokens),
        vec![
            ("name".to_string(), "a".to_string()),
            ("punctuation".to_string(), "->".to_string()),
            ("name".to_string(), "b".to_string()),
            ("punctuation".to_string(), "+=".to_string()),
            ("name".to_string(), "c".to_string()),
            ("punctuation".to_string(), ">>=".to_string()),
            ("number".to_string(), "3".to_string()),
            ("punctuation".to_string(), ";".to_string()),
            ("name".to_string(), "d".to_string()),
            ("punctuation".to_string(), "::".to_string()),
            ("name".to_string(), "e".to_string()),
            ("punctuation".to_string(), "#".to_string()),
            ("name".to_string(), "f".to_string()),
        ]
    );
    let (tokens, _, _) = drain("a##b", 0);
    assert_eq!(
        kind_text(&tokens),
        vec![
            ("name".to_string(), "a".to_string()),
            ("punctuation".to_string(), "##".to_string()),
            ("name".to_string(), "b".to_string()),
        ]
    );
    let (tokens, _, _) = drain("a>=b && c||d != e-- f++ ~g !h @", 0);
    assert_eq!(tokens.len(), 16);
}

#[test]
fn primitive_golden() {
    let (tokens, error, _) = drain("foo bar", LEXER_PRIMITIVE);
    assert!(error.is_empty());
    assert_eq!(
        kind_text(&tokens),
        vec![
            ("primitive".to_string(), "foo".to_string()),
            ("primitive".to_string(), "bar".to_string()),
        ]
    );
    let (tokens, _, _) = drain("foo bar", 0);
    assert_eq!(
        kind_text(&tokens),
        vec![
            ("name".to_string(), "foo".to_string()),
            ("name".to_string(), "bar".to_string()),
        ]
    );
    let (tokens, error, _) = drain("value\n   x -3.5UL\ny", 0);
    assert!(error.is_empty());
    assert_eq!(
        kind_text(&tokens),
        vec![
            ("name".to_string(), "value".to_string()),
            ("name".to_string(), "x".to_string()),
            ("punctuation".to_string(), "-".to_string()),
            ("number".to_string(), "3.5".to_string()),
            ("name".to_string(), "UL".to_string()),
            ("name".to_string(), "y".to_string()),
        ]
    );
}

#[test]
fn types_helpers_golden() {
    assert_eq!(script_token_type_name(1), "string");
    assert_eq!(script_token_type_name(5), "punctuation");
    assert_eq!(script_token_type_name(99), "");
    assert_eq!(
        script_number_subtype_name(NUMBER_DECIMAL | NUMBER_LONG).unwrap(),
        "decimal long"
    );
    assert_eq!(
        script_number_subtype_name(NUMBER_HEX | NUMBER_UNSIGNED | NUMBER_INTEGER).unwrap(),
        "hex unsigned integer"
    );
    assert!(script_number_subtype_name(0).is_err());
    assert_eq!(strip_double_quotes("\"abc\"").unwrap(), "abc");
    assert_eq!(strip_single_quotes("'abc'").unwrap(), "abc");
}

#[test]
fn locations_golden() {
    let mut lexer =
        ScriptLexer::new_text("a\nb  c", "test.ls", 0, DEFAULT_SCRIPT_TOKEN_LIMIT).expect("lexer");
    let first = lexer.next().unwrap().unwrap();
    assert_eq!(first.location_line, 1);
    assert_eq!(first.lines_crossed, 0);
    let second = lexer.next().unwrap().unwrap();
    assert_eq!(second.location_line, 2);
    assert_eq!(second.lines_crossed, 1);
    let third = lexer.next().unwrap().unwrap();
    assert_eq!(third.location_line, 2);
    assert_eq!(third.lines_crossed, 0);
    // columns: b at line 2 col 1, c at line 2 col 4
    assert_eq!(third.token.read_text(), "c");
    let (path, line, column) = lexer.location();
    assert_eq!((path.as_str(), line, column), ("test.ls", 2, 5));
}

#[test]
fn lexer_checkpoint_round_trip() {
    use crate::behavior::library::memory::{BotMemory, BotMemoryOptions};
    let mut lexer = ScriptLexer::new_text("FOO 3\nBAR", "test.ls", 0, DEFAULT_SCRIPT_TOKEN_LIMIT)
        .expect("lexer");
    let first = lexer.next().unwrap().unwrap();
    assert_eq!(first.token.read_text(), "FOO");
    let capture = {
        let memory = BotMemory::new(BotMemoryOptions {
            host: None,
            debug: None,
        });
        let capture = memory.checkpoint().expect("memory checkpoint");
        // Text lexers carry no memory allocations.
        capture
    };
    let saved = lexer.capture_save_state(&capture).expect("capture");
    assert_eq!(saved["source"]["kind"], "text");
    assert_eq!(saved["source"]["text"], "FOO 3\nBAR");
    assert_eq!(saved["diagnosticPath"], "test.ls");
    let image = capture.image.clone();
    let memory: &'static mut BotMemory<'static> =
        Box::leak(Box::new(BotMemory::new(BotMemoryOptions {
            host: None,
            debug: None,
        })));
    let restore_set = memory.restore(&image).expect("memory restore");
    let mut restored =
        ScriptLexer::restore_save_state(&saved, None, &restore_set).expect("restore");
    let second = restored.next().unwrap().unwrap();
    assert_eq!(second.token.read_text(), "3");
    let (path, _, _) = restored.location();
    assert_eq!(path.as_str(), "test.ls");
    // Tampered integers are rejected.
    let mut tampered = saved.clone();
    tampered["maxTokenLength"] = serde_json::json!(0);
    assert!(ScriptLexer::restore_save_state(&tampered, None, &restore_set).is_err());
}

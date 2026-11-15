// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle goldens for token storage (`token-memory.ts`).
//! Expected values captured from the TypeScript implementation
//! with Bun (`/tmp/oracles/mem_golden.ts`); comparisons exact.

use super::*;

#[test]
fn float_bytes_golden() {
    let mut token = SourceTokenMemory::new_zero();
    let cases: [(f64, [u8; 10]); 10] = [
        (0.0, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
        (-0.0, [0, 0, 0, 0, 0, 0, 0, 0, 0, 128]),
        (1.5, [0, 0, 0, 0, 0, 0, 0, 192, 255, 63]),
        (-2.75, [0, 0, 0, 0, 0, 0, 0, 176, 0, 192]),
        (1e300, [0, 224, 172, 3, 64, 228, 33, 191, 227, 67]),
        (5e-324, [0, 0, 0, 0, 0, 0, 0, 128, 205, 59]),
        (123456.789, [0, 72, 182, 243, 253, 100, 32, 241, 15, 64]),
        (
            std::f64::consts::PI,
            [0, 192, 104, 33, 162, 218, 15, 201, 0, 64],
        ),
        (-1e-300, [0, 200, 154, 199, 23, 254, 112, 171, 26, 188]),
        (0.1, [0, 208, 204, 204, 204, 204, 204, 204, 251, 63]),
    ];
    for (value, expected) in cases {
        token.set_float_value(value);
        let bytes = token.bytes();
        assert_eq!(
            bytes[1036..1046].to_vec(),
            expected.to_vec(),
            "value: {value}"
        );
        assert_eq!(token.float_value(), value);
    }
}

#[test]
fn write_string_golden() {
    let mut token = SourceTokenMemory::new_zero();
    token.write_string("hello");
    assert_eq!(token.string(), "hello");
    assert_eq!(token.type_id(), 0);
    assert_eq!(token.subtype(), 0);
    assert_eq!(token.text_extent, None);
    token.write_string("a\0b");
    assert_eq!(token.text_extent, Some(3));
    assert_eq!(token.string(), "a");
}

#[test]
fn read_record_kinds_golden() {
    let context = SourceTokenContext {
        path: "p".to_string(),
        column: 0,
        leading_whitespace: String::new(),
    };
    // primitive (type 0) — linesCrossed 3 carried from storage
    let mut token = SourceTokenMemory::new_zero();
    token.write_string("prim");
    token.set_type(0);
    token.set_subtype(0);
    token.set_line(1);
    token.set_lines_crossed(3);
    let record = token.read_record(context.clone(), None);
    match &record.token {
        ScriptToken::Primitive { text, kind } => {
            assert_eq!(text, "prim");
            assert_eq!(*kind, 0);
        }
        other => panic!("expected primitive, got {other:?}"),
    }
    assert_eq!(record.subtype, 0);
    assert_eq!(record.integer_value, 0);
    assert_eq!(record.float_value, 0.0);
    assert_eq!(record.location_line, 1);
    assert_eq!(record.lines_crossed, 3);
    // snapshot hit: second read of identical bytes/context returns same record
    let again = token.read_record(context.clone(), None);
    assert_eq!(again, record);

    // string (type 1)
    let mut token = SourceTokenMemory::new_zero();
    token.write_string("\"str\"");
    token.set_type(1);
    token.set_line(1);
    token.set_lines_crossed(3);
    let record = token.read_record(context.clone(), None);
    match &record.token {
        ScriptToken::String {
            value,
            length,
            text,
            ..
        } => {
            assert_eq!(value, "str");
            assert_eq!(*length, 5);
            assert_eq!(text, "\"str\"");
        }
        other => panic!("expected string, got {other:?}"),
    }
    // literal (type 2)
    let mut token = SourceTokenMemory::new_zero();
    token.write_string("'lit'");
    token.set_type(2);
    token.set_line(1);
    let record = token.read_record(context.clone(), None);
    match &record.token {
        ScriptToken::Literal { value, length, .. } => {
            assert_eq!(value, "lit");
            assert_eq!(*length, 5);
        }
        other => panic!("expected literal, got {other:?}"),
    }
    // number (type 3)
    let mut token = SourceTokenMemory::new_zero();
    token.write_string("3.5");
    token.set_type(3);
    token.set_subtype(0);
    token.set_integer_value(0x1234);
    token.set_float_value(2.5);
    token.set_line(1);
    token.set_lines_crossed(3);
    let record = token.read_record(context.clone(), None);
    match &record.token {
        ScriptToken::Number {
            integer_value,
            float_value,
            ..
        } => {
            assert_eq!(*integer_value, 0x1234);
            assert_eq!(*float_value, 2.5);
        }
        other => panic!("expected number, got {other:?}"),
    }
    assert_eq!(record.subtype, 0);
    // punctuation (type 5)
    let mut token = SourceTokenMemory::new_zero();
    token.write_string("==");
    token.set_type(5);
    token.set_subtype(77);
    token.set_line(1);
    let record = token.read_record(context.clone(), None);
    match &record.token {
        ScriptToken::Punctuation {
            punctuation, value, ..
        } => {
            assert_eq!(*punctuation, 77);
            assert_eq!(value, "==");
        }
        other => panic!("expected punctuation, got {other:?}"),
    }
    assert_eq!(record.subtype, 77);
    // name (type 4)
    let mut token = SourceTokenMemory::new_zero();
    token.write_string("hello");
    token.set_type(4);
    token.set_subtype(5);
    token.set_integer_value(42);
    token.set_float_value(0.1);
    token.set_line(7);
    token.set_lines_crossed(3);
    let record = token.read_record(
        SourceTokenContext {
            path: "p.ls".to_string(),
            column: 2,
            leading_whitespace: "  ".to_string(),
        },
        None,
    );
    match &record.token {
        ScriptToken::Name { value, length, .. } => {
            assert_eq!(value, "hello");
            assert_eq!(*length, 5);
        }
        other => panic!("expected name, got {other:?}"),
    }
    assert_eq!(record.subtype, 5);
    assert_eq!(record.integer_value, 42);
    assert_eq!(record.float_value, 0.1);
    // writeRecord after clear: snapshot must restore bytes then apply fields
    token.clear();
    token.write_record(&record);
    assert_eq!(token.string(), "hello");
    assert_eq!(token.type_id(), 4);
    assert_eq!(token.subtype(), 5);
    assert_eq!(token.integer_value(), 42);
    assert_eq!(token.float_value(), 0.1);
    assert_eq!(token.line(), 7);
    assert_eq!(token.lines_crossed(), 3);
}

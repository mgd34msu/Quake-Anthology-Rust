// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for the structure field reader/writer, generated
//! by the Bun oracle (`/tmp/oracles/structure_golden.ts`)
//! against the real TS sources.

use std::collections::VecDeque;

use super::*;
use crate::legacy_script::token_memory::{ScriptToken, ScriptTokenRecord};

struct Scripted {
    queue: VecDeque<ScriptTokenRecord>,
}

impl StructureTokenSource for Scripted {
    fn next(&mut self) -> Option<ScriptTokenRecord> {
        self.queue.pop_front()
    }

    fn unread(&mut self, record: &ScriptTokenRecord) {
        self.queue.push_front(record.clone());
    }
}

fn record(kind: u8, text: &str, value: Option<String>, flags: i32) -> ScriptTokenRecord {
    let token = match kind {
        1 => ScriptToken::Primitive {
            text: text.to_string(),
            kind,
        },
        2 => ScriptToken::String {
            value: value.expect("string value"),
            length: text.len(),
            text: text.to_string(),
            kind,
        },
        3 => ScriptToken::Number {
            flags,
            integer_value: text.trim_start_matches('-').parse::<i64>().unwrap_or(0) as u32,
            float_value: text.trim_start_matches('-').parse::<f64>().unwrap_or(0.0),
            text: text.to_string(),
            kind,
        },
        4 => ScriptToken::Name {
            value: text.to_string(),
            length: text.len(),
            text: text.to_string(),
            kind,
        },
        _ => ScriptToken::Punctuation {
            value: text.to_string(),
            punctuation: kind as i32,
            text: text.to_string(),
            kind,
        },
    };
    ScriptTokenRecord {
        token,
        subtype: 0,
        integer_value: 0,
        float_value: 0.0,
        location_line: 1,
        lines_crossed: 0,
        location_path: "s.ls".to_string(),
        location_column: 1,
    }
}

fn punct(text: &str) -> ScriptTokenRecord {
    let punctuation = match text {
        "{" => 46,
        "}" => 47,
        "," => 40,
        "-" => 30,
        _ => 0,
    };
    ScriptTokenRecord {
        token: ScriptToken::Punctuation {
            value: text.to_string(),
            punctuation,
            text: text.to_string(),
            kind: 5,
        },
        subtype: punctuation,
        integer_value: 0,
        float_value: 0.0,
        location_line: 1,
        lines_crossed: 0,
        location_path: "s.ls".to_string(),
        location_column: 1,
    }
}

fn field(name: &str, offset: usize, field_type: i32) -> StructureFieldDefinition {
    StructureFieldDefinition {
        name: name.to_string(),
        offset,
        field_type,
        maxarray: 1,
        floatmin: 0.0,
        floatmax: 0.0,
        substruct: None,
    }
}

#[test]
fn structure_reader_matches_oracle() {
    {
        let mut scripted = Scripted {
            queue: [
                record(4, "field", None, 0),
                record(3, "42", None, 0x1000),
                record(4, "other", None, 0),
                record(3, "2.5", None, 0x1800),
            ]
            .into(),
        };
        let mut reader = StructureReader::new(&mut scripted, "s.ls".to_string(), &[]);
        assert_eq!(reader.next_field().unwrap().name, "field");
        assert_eq!(reader.read_int(), 42);
        assert_eq!(reader.next_field().unwrap().name, "other");
        assert_eq!(reader.read_float(), 2.5);
    }
    {
        let mut scripted = Scripted {
            queue: [record(
                2,
                "\"hello world\"",
                Some("hello world".to_string()),
                0,
            )]
            .into(),
        };
        let mut reader = StructureReader::new(&mut scripted, "s.ls".to_string(), &[]);
        assert_eq!(reader.read_string(5), "hello");
        let eof = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| reader.read_string(79)));
        assert!(eof.is_err());
    }
    {
        let mut scripted = Scripted {
            queue: [record(3, "1.5", None, 0x1800)].into(),
        };
        let mut reader = StructureReader::new(&mut scripted, "s.ls".to_string(), &[]);
        let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| reader.read_int()));
        assert!(failure.is_err());
    }
}

#[test]
fn structure_roundtrip_matches_oracle() {
    let definition = StructureDefinition {
        size: 88,
        fields: vec![
            field("count", 0, field_type::INT),
            StructureFieldDefinition {
                floatmax: 1.0,
                floatmin: -1.0,
                ..field("ratio", 4, field_type::FLOAT)
            },
            field("tags", 8, field_type::STRING),
        ],
    };
    let mut scripted = Scripted {
        queue: [
            punct("{"),
            record(4, "count", None, 0),
            punct("-"),
            record(3, "7", None, 0x1000),
            record(4, "ratio", None, 0),
            record(3, "0.25", None, 0x1800),
            record(4, "tags", None, 0),
            record(2, "\"hi\"", Some("hi".to_string()), 0),
            punct("}"),
        ]
        .into(),
    };
    let mut reader = StructureReader::new(&mut scripted, "s.ls".to_string(), &[]);
    let mut bytes = vec![0u8; 88];
    assert!(reader.read_structure(&definition, &mut bytes, 0));
    assert_eq!(i32::from_le_bytes(bytes[0..4].try_into().unwrap()), -7);
    assert_eq!(f32::from_le_bytes(bytes[4..8].try_into().unwrap()), 0.25);
    assert_eq!(&bytes[8..10], b"hi");
    let mut text = String::new();
    let written = write_structure(
        &mut |chunk: &str| {
            text.push_str(chunk);
            chunk.len() as i32
        },
        &definition,
        &bytes,
    );
    assert!(written);
    assert_eq!(
        text,
        "{\r\n\tcount\t-7\r\n\tratio\t0.25\r\n\ttags\t\"hi\"\r\n}\r\n"
    );
    assert_eq!(
        find_structure_field(&definition.fields, "ratio").map(|found| found.offset),
        Some(4)
    );
    assert!(find_structure_field(&definition.fields, "nope").is_none());

    let mut array_scripted = Scripted {
        queue: [
            punct("{"),
            record(3, "1.5", None, 0x1800),
            punct(","),
            record(3, "2.5", None, 0x1800),
            punct("}"),
        ]
        .into(),
    };
    let mut array_reader = StructureReader::new(&mut array_scripted, "s.ls".to_string(), &[]);
    assert_eq!(array_reader.read_float_array(2), [1.5, 2.5]);
    let mut floats = String::new();
    assert!(write_float(
        &mut |chunk: &str| {
            floats.push_str(chunk);
            chunk.len() as i32
        },
        1.5
    ));
    assert_eq!(floats, "1.5");
}

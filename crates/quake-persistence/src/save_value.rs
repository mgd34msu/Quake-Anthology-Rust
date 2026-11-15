// SPDX-License-Identifier: GPL-2.0-or-later
//! Checkpoint value envelope.
//! Port of `src/core/save-value.ts`.
//!
//! Plain JSON data. Numbers JSON cannot carry (NaN, infinities, -0)
//! and bigints are `{"$qts":"number"|"bigint","value":"<text>"}`;
//! byte arrays are `{"$qts":"bytes","value":"<base64>"}` (canonical).
//! `$qts` is reserved.

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::Value;

#[path = "savereader_goldens.rs"]
mod savereader_goldens;

#[derive(Debug, Clone)]
pub struct SaveFormatError {
    pub path: String,
    pub message: String,
}

impl std::fmt::Display for SaveFormatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.path, self.message)
    }
}
impl std::error::Error for SaveFormatError {}

fn pack(value: &Value, path: &str) -> Result<Value, SaveFormatError> {
    match value {
        Value::Null | Value::Bool(_) | Value::String(_) => Ok(value.clone()),
        Value::Number(n) => {
            let f = n.as_f64().unwrap_or(0.0);
            if f.is_finite() && !(n.is_f64() && f == 0.0 && n.to_string() == "-0.0") {
                // -0 also needs tagging; serde_json prints -0.0, detect sign bit.
                if f == 0.0 && n.as_f64().map(|v| v.is_sign_negative()).unwrap_or(false) {
                    return Ok(Value::Object(serde_json::Map::from_iter([
                        ("$qts".into(), Value::String("number".into())),
                        ("value".into(), Value::String("-0".into())),
                    ])));
                }
                return Ok(value.clone());
            }
            let text = if f == 0.0 && f.is_sign_negative() {
                "-0".to_string()
            } else if f.is_nan() {
                "NaN".to_string()
            } else if f == f64::INFINITY {
                "Infinity".to_string()
            } else {
                "-Infinity".to_string()
            };
            Ok(Value::Object(serde_json::Map::from_iter([
                ("$qts".into(), Value::String("number".into())),
                ("value".into(), Value::String(text)),
            ])))
        }
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for (i, item) in items.iter().enumerate() {
                out.push(pack(item, &format!("{}[{}]", path, i))?);
            }
            Ok(Value::Array(out))
        }
        Value::Object(map) => {
            if map.contains_key("$qts") {
                return Err(SaveFormatError {
                    path: path.to_string(),
                    message: "$qts is reserved by the save envelope".to_string(),
                });
            }
            let mut out = serde_json::Map::new();
            for (key, item) in map {
                out.insert(key.clone(), pack(item, &format!("{}.{}", path, key))?);
            }
            Ok(Value::Object(out))
        }
    }
}

fn unpack(value: &Value, path: &str) -> Result<Value, SaveFormatError> {
    match value {
        Value::Null | Value::Bool(_) | Value::String(_) | Value::Number(_) => Ok(value.clone()),
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for (i, item) in items.iter().enumerate() {
                out.push(unpack(item, &format!("{}[{}]", path, i))?);
            }
            Ok(Value::Array(out))
        }
        Value::Object(map) => {
            if let Some(tag) = map.get("$qts") {
                if map.len() != 2 {
                    return Err(kind_err(path, "invalid tagged checkpoint value"));
                }
                let encoded = map.get("value").and_then(|v| v.as_str()).unwrap_or("");
                let tag = tag.as_str().unwrap_or("");
                match tag {
                    "number" => {
                        return Ok(match encoded {
                            "-0" => Value::Number(serde_json::Number::from_f64(-0.0).unwrap()),
                            "NaN" | "Infinity" | "-Infinity" => Value::Null,
                            _ => return Err(kind_err(path, "unknown tagged checkpoint value")),
                        });
                    }
                    "bytes" => {
                        if !canonical_base64(encoded) {
                            return Err(kind_err(path, "non-canonical base64"));
                        }
                        return Ok(Value::String(format!("bytes:{}", encoded)));
                    }
                    "bigint" => {
                        if !is_bigint_text(encoded) {
                            return Err(kind_err(path, "unknown tagged checkpoint value"));
                        }
                        return Ok(Value::String(format!("bigint:{}", encoded)));
                    }
                    _ => return Err(kind_err(path, "unknown tagged checkpoint value")),
                }
            }
            let mut out = serde_json::Map::new();
            for (key, item) in map {
                out.insert(key.clone(), unpack(item, &format!("{}.{}", path, key))?);
            }
            Ok(Value::Object(out))
        }
    }
}

fn kind_err(path: &str, message: &str) -> SaveFormatError {
    SaveFormatError {
        path: path.to_string(),
        message: message.to_string(),
    }
}

fn is_bigint_text(value: &str) -> bool {
    let digits = value.strip_prefix('-').unwrap_or(value);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    !(digits.len() > 1 && digits.as_bytes()[0] == b'0')
}

fn canonical_base64(value: &str) -> bool {
    if value.len() % 4 != 0 {
        return false;
    }
    let padding = if value.ends_with("==") {
        2
    } else if value.ends_with('=') {
        1
    } else {
        0
    };
    let end = value.len() - padding;
    let mut last_digit = 0u8;
    for code in value[..end].as_bytes() {
        let digit = match code {
            b'A'..=b'Z' => code - b'A',
            b'a'..=b'z' => code - b'a' + 26,
            b'0'..=b'9' => code - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return false,
        };
        last_digit = digit;
    }
    match padding {
        2 => (last_digit & 15) == 0,
        1 => (last_digit & 3) == 0,
        _ => true,
    }
}

/// Encodes a checkpoint value as UTF-8 JSON with the $qts envelope.
pub fn encode_checkpoint_value(value: &Value) -> Result<Vec<u8>, SaveFormatError> {
    let packed = pack(value, "checkpoint")?;
    Ok(serde_json::to_vec(&packed).map_err(|e| SaveFormatError {
        path: "checkpoint".to_string(),
        message: e.to_string(),
    })?)
}

pub fn decode_checkpoint_value(bytes: &[u8]) -> Result<Value, SaveFormatError> {
    let parsed: Value = serde_json::from_slice(bytes).map_err(|e| SaveFormatError {
        path: "checkpoint".to_string(),
        message: e.to_string(),
    })?;
    unpack(&parsed, "checkpoint")
}

/// Checkpoint bytes as the `bytes:{base64}` marker string.
pub fn bytes_json(bytes: &[u8]) -> Value {
    Value::String(format!("bytes:{}", STANDARD.encode(bytes)))
}

pub fn decode_bytes_value(encoded: &str) -> Result<Vec<u8>, SaveFormatError> {
    STANDARD.decode(encoded).map_err(|e| SaveFormatError {
        path: "checkpoint".to_string(),
        message: e.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_value_helpers() {
        let number = serde_json::json!(3.5);
        let reader = SaveReader::with_path(&number, "v");
        assert_eq!(non_negative(&reader).unwrap(), 3.5);
        assert_eq!(positive(&reader).unwrap(), 3.5);
        let neg_value = serde_json::json!(-1.0);
        let negative = SaveReader::with_path(&neg_value, "v");
        assert!(non_negative(&negative).is_err());
        assert!(positive(&negative).is_err());
        let zero_value = serde_json::json!(0.0);
        let zero = SaveReader::with_path(&zero_value, "v");
        assert_eq!(non_negative(&zero).unwrap(), 0.0);
        assert!(positive(&zero).is_err());
        assert!(finite_vectors(&reader, &[1.0, 2.0, 3.0]).is_ok());
        assert!(finite_vectors(&reader, &[1.0, f64::NAN]).is_err());
        let point_value = serde_json::json!({"x": 1.0, "y": 2.0, "z": 3.0});
        let point = SaveReader::with_path(&point_value, "p");
        assert_eq!(vector(&point).unwrap(), (1.0, 2.0, 3.0));
        let rgb_value = serde_json::json!({"x": 1.0, "y": 2.0, "z": 3.0, "w": 0.5});
        let rgb = SaveReader::with_path(&rgb_value, "c");
        assert_eq!(color(&rgb).unwrap(), (1.0, 2.0, 3.0, 0.5));
        let axes_value = serde_json::json!([
            {"x": 1.0, "y": 0.0, "z": 0.0},
            {"x": 0.0, "y": 1.0, "z": 0.0},
            {"x": 0.0, "y": 0.0, "z": 1.0}
        ]);
        let axes = SaveReader::with_path(&axes_value, "a");
        assert_eq!(axis(&axes).unwrap().len(), 3);
        let short_value = serde_json::json!([{"x": 1.0, "y": 0.0, "z": 0.0}]);
        let short = SaveReader::with_path(&short_value, "a");
        assert!(axis(&short).is_err());
    }

    #[test]
    fn round_trips_plain_json() {
        let value = serde_json::json!({"a": 1, "b": [true, null, "x"]});
        let bytes = encode_checkpoint_value(&value).unwrap();
        assert_eq!(decode_checkpoint_value(&bytes).unwrap(), value);
    }

    #[test]
    fn rejects_reserved_key() {
        let value = serde_json::json!({"$qts": "number", "value": "1"});
        assert!(encode_checkpoint_value(&value).is_err());
    }

    #[test]
    fn decodes_nonfinite_tags_without_panic() {
        assert_eq!(
            decode_checkpoint_value(br#"{"$qts":"number","value":"Infinity"}"#).unwrap(),
            Value::Null
        );
        assert_eq!(
            decode_checkpoint_value(br#"{"$qts":"number","value":"-Infinity"}"#).unwrap(),
            Value::Null
        );
        assert_eq!(
            decode_checkpoint_value(br#"{"$qts":"number","value":"NaN"}"#).unwrap(),
            Value::Null
        );
    }

    #[test]
    fn rejects_malformed_bigint_tags() {
        assert!(decode_checkpoint_value(br#"{"$qts":"bigint","value":"007"}"#).is_err());
        assert!(decode_checkpoint_value(br#"{"$qts":"bigint","value":"-abc"}"#).is_err());
        assert!(decode_checkpoint_value(br#"{"$qts":"bigint","value":""}"#).is_err());
        assert_eq!(
            decode_checkpoint_value(br#"{"$qts":"bigint","value":"-42"}"#).unwrap(),
            serde_json::json!("bigint:-42")
        );
        assert_eq!(
            decode_checkpoint_value(br#"{"$qts":"bigint","value":"0"}"#).unwrap(),
            serde_json::json!("bigint:0")
        );
    }

    fn error_or<T>(result: Result<T, SaveFormatError>, render: impl Fn(T) -> String) -> String {
        match result {
            Ok(value) => render(value),
            Err(error) => error.to_string(),
        }
    }

    fn num_str(value: f64) -> String {
        if value == 0.0 {
            return "0".to_string();
        }
        format!("{value}")
    }

    fn run_case(case: &super::savereader_goldens::SaveReaderCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "reader-basic" => {
                let value = serde_json::json!({"token": "abc", "line": 3, "name": "world", "flag": true, "ratio": 2.5, "big": 77, "neg": -2, "text": "x"});
                let root = SaveReader::with_path(&value, "common.parser");
                obs.push((
                    "token".to_string(),
                    root.field("token").and_then(|r| r.string()).unwrap(),
                ));
                obs.push((
                    "line".to_string(),
                    root.field("line")
                        .and_then(|r| r.integer(0))
                        .unwrap()
                        .to_string(),
                ));
                obs.push((
                    "name".to_string(),
                    root.field("name").and_then(|r| r.string()).unwrap(),
                ));
                obs.push((
                    "flag".to_string(),
                    root.field("flag")
                        .and_then(|r| r.boolean())
                        .unwrap()
                        .to_string(),
                ));
                obs.push((
                    "ratio".to_string(),
                    num_str(root.field("ratio").and_then(|r| r.number()).unwrap()),
                ));
                obs.push((
                    "ratio-finite".to_string(),
                    num_str(root.field("ratio").and_then(|r| r.finite()).unwrap()),
                ));
                obs.push((
                    "ratio-integer".to_string(),
                    error_or(root.field("ratio").and_then(|r| r.integer(0)), |v| {
                        v.to_string()
                    }),
                ));
                obs.push((
                    "big".to_string(),
                    root.field("big")
                        .and_then(|r| r.integer(-200))
                        .unwrap()
                        .to_string(),
                ));
            }
            "reader-errors" => {
                let value_a = serde_json::json!({"a": 5});
                let bad_string = SaveReader::with_path(&value_a, "p");
                obs.push((
                    "string-type".to_string(),
                    error_or(bad_string.field("a").and_then(|r| r.string()), |v| v),
                ));
                obs.push((
                    "field-record".to_string(),
                    error_or(
                        bad_string.field("a").and_then(|r| r.field("b")).map(|_| ()),
                        |_| "ok".to_string(),
                    ),
                ));
                let value_empty = serde_json::json!({});
                obs.push((
                    "field-missing".to_string(),
                    error_or(
                        SaveReader::with_path(&value_empty, "p")
                            .field("z")
                            .and_then(|r| r.string()),
                        |v| v,
                    ),
                ));
                let value_x = serde_json::json!({"a": "x"});
                let bad_str = SaveReader::with_path(&value_x, "p");
                obs.push((
                    "bool-type".to_string(),
                    error_or(bad_str.field("a").and_then(|r| r.boolean()), |v| {
                        v.to_string()
                    }),
                ));
                obs.push((
                    "number-type".to_string(),
                    error_or(bad_str.field("a").and_then(|r| r.number()), |v| num_str(v)),
                ));
                let value_frac = serde_json::json!({"a": 2.5});
                obs.push((
                    "integer-frac".to_string(),
                    error_or(
                        SaveReader::with_path(&value_frac, "p")
                            .field("a")
                            .and_then(|r| r.integer(0)),
                        |v| v.to_string(),
                    ),
                ));
                let value_one = serde_json::json!({"a": 1});
                obs.push((
                    "integer-below".to_string(),
                    error_or(
                        SaveReader::with_path(&value_one, "p")
                            .field("a")
                            .and_then(|r| r.integer(5)),
                        |v| v.to_string(),
                    ),
                ));
                let value_safe = serde_json::json!({"a": 9007199254740992u64});
                obs.push((
                    "integer-safe".to_string(),
                    error_or(
                        SaveReader::with_path(&value_safe, "p")
                            .field("a")
                            .and_then(|r| r.integer(0)),
                        |v| v.to_string(),
                    ),
                ));
            }
            "reader-selectors" => {
                let value_q = serde_json::json!({"a": "q"});
                let reader = SaveReader::with_path(&value_q, "p");
                obs.push((
                    "literal-ok".to_string(),
                    reader
                        .field("a")
                        .and_then(|r| r.literal_string("q"))
                        .unwrap(),
                ));
                obs.push((
                    "literal-bad".to_string(),
                    error_or(reader.field("a").and_then(|r| r.literal_string("z")), |v| v),
                ));
                let value_num = serde_json::json!({"a": 4});
                let numeric = SaveReader::with_path(&value_num, "p");
                obs.push((
                    "literal-num".to_string(),
                    numeric
                        .field("a")
                        .and_then(|r| r.literal_i64(4))
                        .unwrap()
                        .to_string(),
                ));
                obs.push((
                    "choice-ok".to_string(),
                    reader
                        .field("a")
                        .and_then(|r| r.choice(&["x", "q", "z"]))
                        .unwrap(),
                ));
                obs.push((
                    "choice-bad".to_string(),
                    error_or(reader.field("a").and_then(|r| r.choice(&["x", "z"])), |v| v),
                ));
                let value_null = serde_json::json!({"a": null});
                let null_reader = SaveReader::with_path(&value_null, "p");
                obs.push((
                    "nullable-null".to_string(),
                    null_reader
                        .field("a")
                        .and_then(|r| r.nullable(|inner| inner.string()))
                        .unwrap()
                        .map(|v| v)
                        .unwrap_or_else(|| "null".to_string()),
                ));
                let value_v = serde_json::json!({"a": "v"});
                let v_reader = SaveReader::with_path(&value_v, "p");
                obs.push((
                    "nullable-value".to_string(),
                    v_reader
                        .field("a")
                        .and_then(|r| r.nullable(|inner| inner.string()))
                        .unwrap()
                        .expect("present"),
                ));
                let value_list = serde_json::json!({"a": ["x", "y"]});
                let list_reader = SaveReader::with_path(&value_list, "p");
                obs.push((
                    "list".to_string(),
                    list_reader
                        .field("a")
                        .and_then(|r| r.list(|inner| inner.string()))
                        .unwrap()
                        .join(","),
                ));
                let value_list_int = serde_json::json!({"a": [1]});
                let list_path = SaveReader::with_path(&value_list_int, "p");
                obs.push((
                    "list-path".to_string(),
                    error_or(
                        list_path
                            .field("a")
                            .and_then(|r| r.list(|inner| inner.string())),
                        |v| v.join(","),
                    ),
                ));
                let value_obj = serde_json::json!({"a": {}});
                let list_type = SaveReader::with_path(&value_obj, "p");
                obs.push((
                    "list-type".to_string(),
                    error_or(
                        list_type
                            .field("a")
                            .and_then(|r| r.list(|inner| inner.string())),
                        |v| v.join(","),
                    ),
                ));
            }
            "reader-extended-types" => {
                let value_big = serde_json::json!({"a": "bigint:123456789012345678901234567890"});
                let big = SaveReader::with_path(&value_big, "p");
                obs.push((
                    "bigint".to_string(),
                    big.field("a").and_then(|r| r.bigint()).unwrap().to_string(),
                ));
                let value_x = serde_json::json!({"a": "x"});
                let bad_big = SaveReader::with_path(&value_x, "p");
                obs.push((
                    "bigint-type".to_string(),
                    error_or(bad_big.field("a").and_then(|r| r.bigint()), |v| {
                        v.to_string()
                    }),
                ));
                let value_bytes = serde_json::json!({"a": "bytes:AQL6"});
                let bytes = SaveReader::with_path(&value_bytes, "p");
                obs.push((
                    "bytes".to_string(),
                    bytes
                        .field("a")
                        .and_then(|r| r.bytes())
                        .unwrap()
                        .iter()
                        .map(|b| b.to_string())
                        .collect::<Vec<_>>()
                        .join(","),
                ));
                let value_arr = serde_json::json!({"a": [1, 2]});
                let bad_bytes = SaveReader::with_path(&value_arr, "p");
                obs.push((
                    "bytes-type".to_string(),
                    error_or(bad_bytes.field("a").and_then(|r| r.bytes()), |v| {
                        v.len().to_string()
                    }),
                ));
            }
            "reader-namespaced" => {
                let value_ok = serde_json::json!({"a": "ns:id"});
                let ok = SaveReader::with_path(&value_ok, "p");
                obs.push((
                    "ns-ok".to_string(),
                    ok.field("a").and_then(|r| namespaced(&r)).unwrap(),
                ));
                let value_nc = serde_json::json!({"a": "nocolon"});
                let no_colon = SaveReader::with_path(&value_nc, "p");
                obs.push((
                    "ns-no-colon".to_string(),
                    error_or(no_colon.field("a").and_then(|r| namespaced(&r)), |v| v),
                ));
                let value_lead = serde_json::json!({"a": ":id"});
                let leading = SaveReader::with_path(&value_lead, "p");
                obs.push((
                    "ns-leading".to_string(),
                    error_or(leading.field("a").and_then(|r| namespaced(&r)), |v| v),
                ));
                let value_trail = serde_json::json!({"a": "ns:"});
                let trailing = SaveReader::with_path(&value_trail, "p");
                obs.push((
                    "ns-trailing".to_string(),
                    error_or(trailing.field("a").and_then(|r| namespaced(&r)), |v| v),
                ));
                let value_typed = serde_json::json!({"a": 5});
                let typed = SaveReader::with_path(&value_typed, "p");
                obs.push((
                    "ns-type".to_string(),
                    error_or(typed.field("a").and_then(|r| namespaced(&r)), |v| v),
                ));
            }
            "parser-state-roundtrip" => {
                use quake_core::common_parse::CommonParseState;
                let mut state = CommonParseState::new();
                state.begin_session("world", &mut |_| {});
                state.overwrite_token("saved-token");
                let saved = state.capture_save_state();
                let mut restored = CommonParseState::new();
                let encoded = save_parse_state(&state);
                obs.push((
                    "capture".to_string(),
                    format!("{}|{}|{}", saved.token, saved.line, saved.name),
                ));
                let restored_ok = restore_parse_state(&mut restored, &encoded).is_ok();
                obs.push((
                    "restored".to_string(),
                    if restored_ok {
                        format!(
                            "{}|{}|{}",
                            restored.token(),
                            restored.line(),
                            restored.current_name()
                        )
                    } else {
                        "error".to_string()
                    },
                ));
                let bad_token = serde_json::json!({"token": 5, "line": 0, "name": "w"});
                obs.push((
                    "bad-token".to_string(),
                    error_or(
                        restore_parse_state(&mut CommonParseState::new(), &bad_token),
                        |_| "ok".to_string(),
                    ),
                ));
                let bad_line = serde_json::json!({"token": "t", "line": -1, "name": "w"});
                obs.push((
                    "bad-line".to_string(),
                    error_or(
                        restore_parse_state(&mut CommonParseState::new(), &bad_line),
                        |_| "ok".to_string(),
                    ),
                ));
                let bad_name = serde_json::json!({"token": "t", "line": 0, "name": null});
                obs.push((
                    "bad-name".to_string(),
                    error_or(
                        restore_parse_state(&mut CommonParseState::new(), &bad_name),
                        |_| "ok".to_string(),
                    ),
                ));
                let long_token =
                    serde_json::json!({"token": "x".repeat(1024), "line": 0, "name": "w"});
                obs.push((
                    "long".to_string(),
                    error_or(
                        restore_parse_state(&mut CommonParseState::new(), &long_token),
                        |_| "ok".to_string(),
                    ),
                ));
                let not_record = serde_json::json!(5);
                obs.push((
                    "not-record".to_string(),
                    error_or(
                        restore_parse_state(&mut CommonParseState::new(), &not_record),
                        |_| "ok".to_string(),
                    ),
                ));
            }
            _ => {}
        }
        obs
    }

    #[test]
    fn savereader_goldens() {
        for &case in super::savereader_goldens::SAVEREADER_CASES {
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "savereader case {}", case.name);
        }
    }
}

/// A small boundary reader over a decoded checkpoint value; every returned
/// type is constructed from checked fields. Port of the `SaveReader` class
/// in `src/core/save-value.ts`. A missing field reads as `None`, mirroring
/// the TS `undefined` member. `finite`'s non-finite branch is unreachable
/// against `serde_json::Value` (numbers are finite by construction);
/// `bigint` accepts the `i128` range.
pub struct SaveReader<'a> {
    value: Option<&'a Value>,
    path: String,
}

fn join_choices(choices: &[i64]) -> String {
    choices
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(" or ")
}

fn is_safe_integer(value: f64) -> bool {
    value.is_finite() && value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_991.0
}

impl<'a> SaveReader<'a> {
    pub fn new(value: &'a Value) -> Self {
        SaveReader::with_path(value, "save")
    }

    pub fn with_path(value: &'a Value, path: &str) -> Self {
        Self {
            value: Some(value),
            path: path.to_string(),
        }
    }

    pub fn fail<T>(&self, message: &str) -> Result<T, SaveFormatError> {
        Err(SaveFormatError {
            path: self.path.clone(),
            message: message.to_string(),
        })
    }

    pub fn raw(&self) -> Option<&Value> {
        self.value
    }

    pub fn field(&self, name: &str) -> Result<SaveReader<'a>, SaveFormatError> {
        let Some(Value::Object(map)) = self.value else {
            return self.fail("expected a record");
        };
        Ok(SaveReader {
            value: map.get(name),
            path: format!("{}.{}", self.path, name),
        })
    }

    pub fn string(&self) -> Result<String, SaveFormatError> {
        match self.value {
            Some(Value::String(text)) => Ok(text.clone()),
            _ => self.fail("expected a string"),
        }
    }

    pub fn boolean(&self) -> Result<bool, SaveFormatError> {
        match self.value {
            Some(Value::Bool(flag)) => Ok(*flag),
            _ => self.fail("expected a boolean"),
        }
    }

    pub fn number(&self) -> Result<f64, SaveFormatError> {
        match self.value {
            Some(Value::Number(number)) => Ok(number.as_f64().unwrap_or(0.0)),
            _ => self.fail("expected a number"),
        }
    }

    pub fn finite(&self) -> Result<f64, SaveFormatError> {
        let value = self.number()?;
        if !value.is_finite() {
            return self.fail("expected a finite number");
        }
        Ok(value)
    }

    pub fn integer(&self, minimum: i64) -> Result<i64, SaveFormatError> {
        let value = self.number()?;
        if !is_safe_integer(value) || value < minimum as f64 {
            return self.fail("expected an integer in range");
        }
        Ok(value as i64)
    }

    /// Arbitrary-precision integer held in the `bigint:{decimal}` marker
    /// encoding; bounded to `i128` range.
    pub fn bigint(&self) -> Result<i128, SaveFormatError> {
        match self.value {
            Some(Value::String(text)) => {
                match text
                    .strip_prefix("bigint:")
                    .and_then(|rest| rest.parse::<i128>().ok())
                {
                    Some(parsed) => Ok(parsed),
                    None => self.fail("expected a bigint"),
                }
            }
            _ => self.fail("expected a bigint"),
        }
    }

    /// Raw checkpoint bytes held in the `bytes:{base64}` marker encoding.
    pub fn bytes(&self) -> Result<Vec<u8>, SaveFormatError> {
        match self.value {
            Some(Value::String(text)) => match text.strip_prefix("bytes:") {
                Some(encoded) => match STANDARD.decode(encoded) {
                    Ok(decoded) => Ok(decoded),
                    Err(_) => self.fail("expected raw checkpoint bytes"),
                },
                None => self.fail("expected raw checkpoint bytes"),
            },
            _ => self.fail("expected raw checkpoint bytes"),
        }
    }

    pub fn literal_string(&self, expected: &str) -> Result<String, SaveFormatError> {
        match self.value {
            Some(Value::String(text)) if text == expected => Ok(text.clone()),
            _ => self.fail(&format!("expected {expected}")),
        }
    }

    pub fn literal_bool(&self, expected: bool) -> Result<bool, SaveFormatError> {
        match self.value {
            Some(Value::Bool(flag)) if *flag == expected => Ok(*flag),
            _ => self.fail(&format!("expected {expected}")),
        }
    }

    pub fn literal_i64(&self, expected: i64) -> Result<i64, SaveFormatError> {
        match self.value {
            Some(Value::Number(number)) if number.as_i64() == Some(expected) => Ok(expected),
            _ => self.fail(&format!("expected {expected}")),
        }
    }

    pub fn choice(&self, choices: &[&str]) -> Result<String, SaveFormatError> {
        match self.value {
            Some(Value::String(text)) if choices.contains(&text.as_str()) => Ok(text.clone()),
            _ => self.fail(&format!("expected {}", choices.join(" or "))),
        }
    }

    /// Numeric `choice` (TS `choice(1, 2)`): strict equality on the number,
    /// message joins with " or ". JSON `1.0` compares equal to `1`.
    pub fn choice_i64(&self, choices: &[i64]) -> Result<i64, SaveFormatError> {
        let fail = || self.fail(&format!("expected {}", join_choices(choices)));
        match self.value {
            Some(Value::Number(number)) => {
                let v = number.as_f64().unwrap_or(f64::NAN);
                match choices.iter().find(|choice| **choice as f64 == v) {
                    Some(choice) => Ok(*choice),
                    None => fail(),
                }
            }
            _ => fail(),
        }
    }

    pub fn list<T, F: Fn(SaveReader<'a>) -> Result<T, SaveFormatError>>(
        &self,
        read: F,
    ) -> Result<Vec<T>, SaveFormatError> {
        match self.value {
            Some(Value::Array(items)) => items
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    read(SaveReader {
                        value: Some(item),
                        path: format!("{}[{}]", self.path, index),
                    })
                })
                .collect(),
            _ => self.fail("expected an array"),
        }
    }

    pub fn nullable<T, F: Fn(SaveReader<'a>) -> Result<T, SaveFormatError>>(
        &self,
        read: F,
    ) -> Result<Option<T>, SaveFormatError> {
        match self.value {
            None | Some(Value::Null) => Ok(None),
            Some(value) => read(SaveReader {
                value: Some(value),
                path: self.path.clone(),
            })
            .map(Some),
        }
    }
}

/// `nonNegative` in `src/app/bootstrap/network/unified-frame-values.ts`.
pub fn non_negative(reader: &SaveReader<'_>) -> Result<f64, SaveFormatError> {
    let value = reader.finite()?;
    if value >= 0.0 {
        Ok(value)
    } else {
        reader.fail("expected a non-negative number")
    }
}

/// `positive` in `src/app/bootstrap/network/unified-frame-values.ts`.
pub fn positive(reader: &SaveReader<'_>) -> Result<f64, SaveFormatError> {
    let value = reader.finite()?;
    if value > 0.0 {
        Ok(value)
    } else {
        reader.fail("expected a positive number")
    }
}

/// `finiteVectors` in `src/app/bootstrap/network/unified-frame-values.ts`:
/// every component of the given flat triples must already be finite.
pub fn finite_vectors(reader: &SaveReader<'_>, components: &[f64]) -> Result<(), SaveFormatError> {
    for component in components {
        if !component.is_finite() {
            return reader.fail("nonfinite source player vector");
        }
    }
    Ok(())
}

/// `vector` in `src/app/bootstrap/network/unified-frame-values.ts`.
pub fn vector(reader: &SaveReader<'_>) -> Result<(f64, f64, f64), SaveFormatError> {
    Ok((
        reader.field("x")?.finite()?,
        reader.field("y")?.finite()?,
        reader.field("z")?.finite()?,
    ))
}

/// `color` in `src/app/bootstrap/network/unified-frame-values.ts`.
pub fn color(reader: &SaveReader<'_>) -> Result<(f64, f64, f64, f64), SaveFormatError> {
    let (x, y, z) = vector(reader)?;
    Ok((x, y, z, reader.field("w")?.finite()?))
}

/// `axis` in `src/app/bootstrap/network/unified-frame-values.ts`.
pub fn axis(reader: &SaveReader<'_>) -> Result<[(f64, f64, f64); 3], SaveFormatError> {
    let values = reader.list(|item| vector(&item))?;
    if values.len() != 3 {
        return reader.fail("expected three axes");
    }
    Ok([values[0], values[1], values[2]])
}

/// `namespaced` in `src/core/save-value.ts`.
pub fn namespaced(reader: &SaveReader<'_>) -> Result<String, SaveFormatError> {
    let value = reader.string()?;
    let Some(colon) = value.find(':') else {
        return reader.fail("expected a namespaced identity");
    };
    if colon == 0 || colon == value.len() - 1 {
        return reader.fail("expected a namespaced identity");
    }
    Ok(format!("{}:{}", &value[..colon], &value[colon + 1..]))
}

use quake_core::common_parse::{CommonParseState, ParserSaveState};

/// `CommonParseState.captureSaveState` checkpoint encoding.
pub fn save_parse_state(state: &CommonParseState) -> Value {
    let saved = state.capture_save_state();
    serde_json::json!({
        "token": saved.token,
        "line": saved.line,
        "name": saved.name,
    })
}

/// `CommonParseState.restoreSaveState` checkpoint decoding.
pub fn restore_parse_state(
    state: &mut CommonParseState,
    value: &Value,
) -> Result<(), SaveFormatError> {
    let reader = SaveReader::with_path(value, "common.parser");
    let token = reader.field("token")?.string()?;
    let line = reader.field("line")?.integer(0)?;
    let name = reader.field("name")?.string()?;
    if token.chars().count() >= 1024 || name.chars().count() >= 1024 {
        return reader.fail("parser string exceeds source storage");
    }
    state.restore_save_state(ParserSaveState { token, line, name });
    Ok(())
}

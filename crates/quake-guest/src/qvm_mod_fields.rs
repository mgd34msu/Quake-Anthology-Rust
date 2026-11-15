// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod fields.
//! Port of `src/compat/qvm/mod-fields.ts` (`fieldSize`, `shared`,
//! `scalar`, `seconds`, `clientRecord`).

/// A mod actor field binding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModActorField {
    pub binding: String,
    pub byte_length: usize,
}

/// Bindings whose shared record is 12 bytes (vectors).
const VECTOR_BINDINGS: [&str; 6] = [
    "origin",
    "velocity",
    "angles",
    "bounds-min",
    "bounds-max",
    "constant-vector",
];

/// `fieldSize`.
pub fn field_size(field: &ModActorField) -> usize {
    if field.binding == "private" {
        field.byte_length
    } else if VECTOR_BINDINGS.contains(&field.binding.as_str()) {
        12
    } else {
        4
    }
}

/// `shared`: whether a field binds to shared engine state.
pub fn shared(field: &ModActorField) -> bool {
    matches!(
        field.binding.as_str(),
        "team" | "score" | "health" | "inventory" | "origin" | "velocity" | "angles" | "bounds-min" | "bounds-max"
    )
}

/// A mod scalar encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModScalar {
    Float32,
    Int32,
}

/// `scalar`: convert a source value to its encoded word.
pub fn scalar(value: f64, encoding: ModScalar) -> Result<i32, String> {
    if !value.is_finite() {
        return Err(format!("Mod value exceeds {}", scalar_name(encoding)));
    }
    match encoding {
        ModScalar::Float32 => {
            let stored = value as f32 as f64;
            if !stored.is_finite() {
                return Err(format!("Mod value exceeds {}", scalar_name(encoding)));
            }
            Ok(quake_core::numeric::float32_to_bits(value as f32) as i32)
        }
        ModScalar::Int32 => {
            if value < -2147483648.0f64 || value > 2147483647.0f64 {
                return Err(format!("Mod value exceeds {}", scalar_name(encoding)));
            }
            Ok(value.trunc() as i32)
        }
    }
}

fn scalar_name(encoding: ModScalar) -> &'static str {
    match encoding {
        ModScalar::Float32 => "float32",
        ModScalar::Int32 => "int32",
    }
}

/// A clock value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModClock {
    pub kind: &'static str,
    pub value: f64,
}

/// `seconds`: normalize a clock reading to seconds.
pub fn seconds(time: &ModClock) -> f64 {
    if time.kind == "seconds" {
        time.value
    } else {
        time.value / 1000.0
    }
}

/// `clientRecord`: whether a declaration covers a client record.
pub fn client_record(declaration_records: Option<&[String]>, record: &str) -> bool {
    declaration_records.is_some_and(|records| records.iter().any(|id| id == record))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(binding: &str) -> ModActorField {
        ModActorField {
            binding: binding.to_string(),
            byte_length: 8,
        }
    }

    #[test]
    fn sizes_and_sharing() {
        assert_eq!(field_size(&field("private")), 8);
        assert_eq!(field_size(&field("origin")), 12);
        assert_eq!(field_size(&field("health")), 4);
        assert!(shared(&field("team")));
        assert!(shared(&field("bounds-max")));
        assert!(!shared(&field("private")));
        assert!(!shared(&field("constant-vector")));
    }

    #[test]
    fn scalar_encodings() {
        assert!(scalar(1.5, ModScalar::Float32).is_ok());
        assert_eq!(scalar(2.9, ModScalar::Int32).unwrap(), 2);
        assert_eq!(scalar(-2.9, ModScalar::Int32).unwrap(), -2);
        assert!(scalar(f64::NAN, ModScalar::Int32).is_err());
        assert!(scalar(1e40, ModScalar::Float32).is_err());
        assert!(scalar(2_147_483_648.0, ModScalar::Int32).is_err());
    }

    #[test]
    fn seconds_normalization() {
        assert_eq!(seconds(&ModClock { kind: "seconds", value: 3.0 }), 3.0);
        assert_eq!(seconds(&ModClock { kind: "milliseconds", value: 3000.0 }), 3.0);
    }

    #[test]
    fn client_record_lookup() {
        assert!(client_record(Some(&["a".to_string()]), "a"));
        assert!(!client_record(Some(&["a".to_string()]), "b"));
        assert!(!client_record(None, "a"));
    }
}

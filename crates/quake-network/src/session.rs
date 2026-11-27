// SPDX-License-Identifier: GPL-2.0-or-later
//! Session composition identity and unified wire admission.
//! Port of `src/network/common/session.ts`: canonical JSON (`canonical`),
//! SHA-256 composition digest, the `QTSU` offer frame, and the
//! supported/unsupported admission rules.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use quake_contracts::content::create_content_digest;
use quake_foundation::sha256_hex;

/// Canonical JSON value (the `structuredClone` product `canonical` walks).
#[derive(Debug, Clone, PartialEq)]
pub enum CanonicalValue {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    Array(Vec<CanonicalValue>),
    Record(BTreeMap<String, CanonicalValue>),
}

impl From<&str> for CanonicalValue {
    fn from(value: &str) -> Self {
        Self::Text(value.to_string())
    }
}

impl From<String> for CanonicalValue {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<bool> for CanonicalValue {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<i64> for CanonicalValue {
    fn from(value: i64) -> Self {
        Self::Number(value as f64)
    }
}

/// `canonical` errors (`RangeError`/`TypeError` in TS).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompositionError {
    /// A number was not finite.
    NonFiniteNumber,
    /// A value is not JSON-serializable.
    NonSerializable,
}

impl std::fmt::Display for CompositionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NonFiniteNumber => write!(f, "Composition identity contains a non-finite number"),
            Self::NonSerializable => {
                write!(f, "Composition identity contains a non-serializable value")
            }
        }
    }
}

impl std::error::Error for CompositionError {}

/// ECMAScript `String(number)` for finite doubles: plain shortest decimal,
/// exponential outside `[1e-6, 1e21)`, matching JS digit selection.
pub fn js_number(value: f64) -> String {
    let abs = value.abs();
    if abs >= 1e21 || (abs != 0.0 && abs < 1e-6) {
        let scientific = format!("{value:e}");
        if let Some((mantissa, exponent)) = scientific.split_once('e') {
            if exponent.starts_with('-') {
                format!("{mantissa}e{exponent}")
            } else {
                format!("{mantissa}e+{exponent}")
            }
        } else {
            scientific
        }
    } else {
        format!("{value}")
    }
}

/// `JSON.stringify` for a string (escapes the JSON set, keeps unicode raw).
pub fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000c}' => out.push_str("\\f"),
            other if (other as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", other as u32);
            }
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// Port of the internal `canonical` serializer (sorted record keys).
pub fn canonical(value: &CanonicalValue) -> Result<String, CompositionError> {
    Ok(match value {
        CanonicalValue::Null => "null".to_string(),
        CanonicalValue::Bool(flag) => flag.to_string(),
        CanonicalValue::Number(number) => {
            if !number.is_finite() {
                return Err(CompositionError::NonFiniteNumber);
            }
            if *number == 0.0 && number.is_sign_negative() {
                "-0".to_string()
            } else {
                js_number(*number)
            }
        }
        CanonicalValue::Text(text) => json_string(text),
        CanonicalValue::Array(items) => {
            let mut parts = Vec::with_capacity(items.len());
            for item in items {
                parts.push(canonical(item)?);
            }
            format!("[{}]", parts.join(","))
        }
        CanonicalValue::Record(fields) => {
            let mut parts = Vec::with_capacity(fields.len());
            for (key, field) in fields {
                parts.push(format!("{}:{}", json_string(key), canonical(field)?));
            }
            format!("{{{}}}", parts.join(","))
        }
    })
}

/// `compositionIdentity`: canonical text plus its SHA-256 content digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompositionIdentity {
    pub digest: String,
    pub canonical: String,
}

/// Port of `compositionIdentity` over the value model.
pub fn composition_identity(
    composition: &CanonicalValue,
) -> Result<CompositionIdentity, CompositionError> {
    let canonical = canonical(composition)?;
    let digest = create_content_digest(&sha256_hex(canonical.as_bytes()));
    Ok(CompositionIdentity { digest, canonical })
}

/// `encodeCompositionOffer`: `QTSU` + u16 version + u32 length + payload.
pub fn encode_composition_offer(identity: &CompositionIdentity) -> Vec<u8> {
    let payload = identity.canonical.as_bytes();
    let mut bytes = vec![0u8; payload.len() + 10];
    bytes[0..4].copy_from_slice(b"QTSU");
    bytes[4..6].copy_from_slice(&1u16.to_le_bytes());
    bytes[6..10].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    bytes[10..].copy_from_slice(payload);
    bytes
}

/// Wire admission (`WireAdmission` in TS).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireAdmission {
    Supported,
    Unsupported { reasons: Vec<String> },
}

impl WireAdmission {
    pub fn unsupported(reason: &str) -> Self {
        Self::Unsupported {
            reasons: vec![reason.to_string()],
        }
    }

    pub fn is_supported(&self) -> bool {
        matches!(self, Self::Supported)
    }
}

/// `admitCompositionOffer`: verify the frame and compare digests.
pub fn admit_composition_offer(local_digest: &str, bytes: &[u8]) -> WireAdmission {
    if bytes.len() < 10 || bytes[0..4] != *b"QTSU" {
        return WireAdmission::unsupported("Not a unified composition offer");
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    let declared = u32::from_le_bytes([bytes[6], bytes[7], bytes[8], bytes[9]]) as usize;
    if version != 1 || declared != bytes.len() - 10 {
        return WireAdmission::unsupported("Invalid unified composition version or length");
    }
    let digest = create_content_digest(&sha256_hex(&bytes[10..]));
    if digest == local_digest {
        WireAdmission::Supported
    } else {
        WireAdmission::unsupported(
            "Content, executable, numeric, actor or snapshot composition differs",
        )
    }
}

/// `WireSelection` (`unified` carries digest + schema; `source` delegates).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireSelection {
    Unified {
        composition: String,
        snapshot_schema: String,
    },
    Source,
}

/// `admitWire`: source selections delegate to the source capability.
pub fn admit_wire(
    local_digest: &str,
    local_snapshot_schema: &str,
    selection: &WireSelection,
    source_admission: &dyn Fn() -> WireAdmission,
) -> WireAdmission {
    match selection {
        WireSelection::Source => source_admission(),
        WireSelection::Unified {
            composition,
            snapshot_schema,
        } => {
            let mut reasons = Vec::new();
            if composition != local_digest {
                reasons.push("Session composition differs".to_string());
            }
            if snapshot_schema != local_snapshot_schema {
                reasons.push("Snapshot schema differs".to_string());
            }
            if reasons.is_empty() {
                WireAdmission::Supported
            } else {
                WireAdmission::Unsupported { reasons }
            }
        }
    }
}

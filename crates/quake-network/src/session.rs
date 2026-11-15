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

#[cfg(test)]
mod tests {
    use super::*;

    fn unhex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    fn oracle_composition() -> (CanonicalValue, CompositionIdentity, Vec<u8>) {
        let mut recipe = BTreeMap::new();
        recipe.insert(
            "mounts".to_string(),
            CanonicalValue::Array(vec![
                CanonicalValue::from("base.qpak"),
                CanonicalValue::from("maps.qpak"),
            ]),
        );
        recipe.insert(
            "flags".to_string(),
            CanonicalValue::Array(vec![
                CanonicalValue::Bool(true),
                CanonicalValue::Bool(false),
                CanonicalValue::Null,
            ]),
        );
        recipe.insert(
            "nums".to_string(),
            CanonicalValue::Array(vec![
                CanonicalValue::Number(-0.0),
                CanonicalValue::Number(0.0),
                CanonicalValue::Number(0.1),
                CanonicalValue::Number(1.0),
                CanonicalValue::Number(1e21),
                CanonicalValue::Number(1e-7),
                CanonicalValue::Number(123456789.0),
                CanonicalValue::Number(0.000001),
            ]),
        );
        let mut nested = BTreeMap::new();
        nested.insert("z".to_string(), CanonicalValue::Number(26.0));
        nested.insert("a".to_string(), CanonicalValue::Number(1.0));
        nested.insert(
            "m".to_string(),
            CanonicalValue::Array(vec![
                CanonicalValue::Number(3.0),
                CanonicalValue::Number(2.0),
                CanonicalValue::Number(1.0),
            ]),
        );
        recipe.insert("nested".to_string(), CanonicalValue::Record(nested));
        let mut config = BTreeMap::new();
        let mut name = BTreeMap::new();
        name.insert("name".to_string(), CanonicalValue::from("guard"));
        config.insert("configuration".to_string(), CanonicalValue::Record(name));
        config.insert("generation".to_string(), CanonicalValue::Number(2.0));
        config.insert("slot".to_string(), CanonicalValue::Number(0.0));
        let mut composition = BTreeMap::new();
        composition.insert("schemaVersion".to_string(), CanonicalValue::Number(1.0));
        composition.insert("snapshotSchema".to_string(), CanonicalValue::from("snap/1"));
        composition.insert("recipe".to_string(), CanonicalValue::Record(recipe));
        composition.insert(
            "actorConfigurations".to_string(),
            CanonicalValue::Array(vec![CanonicalValue::Record(config)]),
        );
        let value = CanonicalValue::Record(composition);
        let identity = composition_identity(&value).unwrap();
        let offer = encode_composition_offer(&identity);
        (value, identity, offer)
    }

    #[test]
    fn composition_identity_matches_oracle() {
        let (_, identity, _) = oracle_composition();
        assert_eq!(
            identity.digest,
            "sha256:95188fbe985c2dd8ba1c9837374efe313e1d82be7dffb13e9830fca0b4e5702b"
        );
        assert_eq!(
            identity.canonical,
            r#"{"actorConfigurations":[{"configuration":{"name":"guard"},"generation":2,"slot":0}],"recipe":{"flags":[true,false,null],"mounts":["base.qpak","maps.qpak"],"nested":{"a":1,"m":[3,2,1],"z":26},"nums":[-0,0,0.1,1,1e+21,1e-7,123456789,0.000001]},"schemaVersion":1,"snapshotSchema":"snap/1"}"#
        );
    }

    #[test]
    fn offer_frame_matches_oracle() {
        let (_, _, offer) = oracle_composition();
        assert_eq!(offer, unhex("5154535501001e0100007b226163746f72436f6e66696775726174696f6e73223a5b7b22636f6e66696775726174696f6e223a7b226e616d65223a226775617264227d2c2267656e65726174696f6e223a322c22736c6f74223a307d5d2c22726563697065223a7b22666c616773223a5b747275652c66616c73652c6e756c6c5d2c226d6f756e7473223a5b22626173652e7170616b222c226d6170732e7170616b225d2c226e6573746564223a7b2261223a312c226d223a5b332c322c315d2c227a223a32367d2c226e756d73223a5b2d302c302c302e312c312c31652b32312c31652d372c3132333435363738392c302e3030303030315d7d2c22736368656d6156657273696f6e223a312c22736e617073686f74536368656d61223a22736e61702f31227d"));
    }

    #[test]
    fn offer_admission_matches_oracle() {
        let (_, identity, offer) = oracle_composition();
        assert_eq!(
            admit_composition_offer(&identity.digest, &offer),
            WireAdmission::Supported
        );
        let mut tampered = offer.clone();
        *tampered.last_mut().unwrap() ^= 1;
        assert_eq!(
            admit_composition_offer(&identity.digest, &tampered),
            WireAdmission::unsupported(
                "Content, executable, numeric, actor or snapshot composition differs"
            )
        );
        let mut no_magic = offer.clone();
        no_magic[0] = 0;
        assert_eq!(
            admit_composition_offer(&identity.digest, &no_magic),
            WireAdmission::unsupported("Not a unified composition offer")
        );
        let mut bad_len = offer.clone();
        bad_len[6] += 1;
        assert_eq!(
            admit_composition_offer(&identity.digest, &bad_len),
            WireAdmission::unsupported("Invalid unified composition version or length")
        );
        assert_eq!(
            admit_composition_offer(&identity.digest, &offer[..8]),
            WireAdmission::unsupported("Not a unified composition offer")
        );
    }

    #[test]
    fn number_formatting_matches_js() {
        assert_eq!(js_number(1e21), "1e+21");
        assert_eq!(js_number(1.5e21), "1.5e+21");
        assert_eq!(js_number(-1e21), "-1e+21");
        assert_eq!(js_number(1e-7), "1e-7");
        assert_eq!(js_number(0.000001), "0.000001");
        assert_eq!(js_number(0.1), "0.1");
        assert_eq!(js_number(123456789.0), "123456789");
        assert_eq!(js_number(100.0), "100");
        assert_eq!(canonical(&CanonicalValue::Number(-0.0)).unwrap(), "-0");
        assert_eq!(
            canonical(&CanonicalValue::Number(f64::INFINITY)),
            Err(CompositionError::NonFiniteNumber)
        );
        assert_eq!(
            canonical(&CanonicalValue::Number(f64::NAN)),
            Err(CompositionError::NonFiniteNumber)
        );
    }

    #[test]
    fn wire_selection_dispatches() {
        let (_, identity, _) = oracle_composition();
        let unified = WireSelection::Unified {
            composition: identity.digest.clone(),
            snapshot_schema: "snap/1".to_string(),
        };
        assert_eq!(
            admit_wire(&identity.digest, "snap/1", &unified, &|| {
                WireAdmission::Supported
            }),
            WireAdmission::Supported
        );
        let wrong = WireSelection::Unified {
            composition: "sha256:".to_string(),
            snapshot_schema: "snap/2".to_string(),
        };
        assert_eq!(
            admit_wire(&identity.digest, "snap/1", &wrong, &|| {
                WireAdmission::Supported
            }),
            WireAdmission::Unsupported {
                reasons: vec![
                    "Session composition differs".to_string(),
                    "Snapshot schema differs".to_string()
                ],
            }
        );
        assert_eq!(
            admit_wire(&identity.digest, "snap/1", &WireSelection::Source, &|| {
                WireAdmission::unsupported("no vmod")
            }),
            WireAdmission::unsupported("no vmod")
        );
    }
}

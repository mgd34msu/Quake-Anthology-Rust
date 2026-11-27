// SPDX-License-Identifier: GPL-2.0-or-later
//! Source byte/string helpers and save-provider ownership.
//! Port of `src/persistence/source-bytes.ts` and
//! `src/persistence/provider-ownership.ts`.

use crate::save_image::ProviderCheckpoint;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SourceBytesError {
    ByteCharacters,
    InteriorNul,
    Fits { width: usize },
}

pub fn byte_text(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| *byte as char).collect()
}

pub fn text_bytes(text: &str) -> Result<Vec<u8>, SourceBytesError> {
    let mut bytes = Vec::new();
    for character in text.chars() {
        let code = character as u32;
        if code > 255 {
            return Err(SourceBytesError::ByteCharacters);
        }
        bytes.push(code as u8);
    }
    Ok(bytes)
}

pub fn read_cstring(bytes: &[u8]) -> String {
    let end = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    byte_text(&bytes[..end])
}

pub fn cstring_len(bytes: &[u8]) -> usize {
    bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len())
}

pub fn write_cstring(value: &str) -> Result<Vec<u8>, SourceBytesError> {
    if value.contains('\0') {
        return Err(SourceBytesError::InteriorNul);
    }
    let mut bytes = text_bytes(value)?;
    bytes.push(0);
    Ok(bytes)
}

pub fn read_fixed(bytes: &[u8], width: usize) -> String {
    let slice = &bytes[..width.min(bytes.len())];
    byte_text(
        &slice[..slice
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(slice.len())],
    )
}

pub fn write_fixed(value: &str, width: usize) -> Result<Vec<u8>, SourceBytesError> {
    if value.contains('\0') || value.len() >= width {
        return Err(SourceBytesError::Fits { width });
    }
    let mut bytes = vec![0u8; width];
    bytes[..value.len()].copy_from_slice(&text_bytes(value)?);
    Ok(bytes)
}

pub const CAMPAIGN_UNIT_CHECKPOINT: (&str, &str, i64) =
    ("session:campaign-unit", "session:campaign-unit", 1);
pub const NATIVE_Q2_ORIGINAL_VERSION: i64 = 2;

pub fn save_provider_version_supported(schema: &str, version: i64, current: i64) -> bool {
    version == current
        || ((schema == "q2:classic-native-original" || schema == "q2:rerelease-native-original")
            && version == 1)
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProviderContract {
    pub provider: String,
    pub schema: String,
    pub version: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProviderError {
    UnsupportedSession,
    DifferentOwner,
    UnsupportedVersion,
}

pub fn save_provider_contract(
    schema: &str,
    source: &str,
) -> Result<ProviderContract, ProviderError> {
    let contract = match schema {
        "world:source-slots" => ProviderContract {
            provider: "world:actors".to_string(),
            schema: schema.to_string(),
            version: 1,
        },
        "world:source-items" | "world:primary-protection" => ProviderContract {
            provider: "world:gameplay".to_string(),
            schema: schema.to_string(),
            version: 1,
        },
        "session:campaign-unit" => ProviderContract {
            provider: CAMPAIGN_UNIT_CHECKPOINT.0.to_string(),
            schema: CAMPAIGN_UNIT_CHECKPOINT.1.to_string(),
            version: CAMPAIGN_UNIT_CHECKPOINT.2,
        },
        "app:component-clients" => ProviderContract {
            provider: "app:component-clients".to_string(),
            schema: schema.to_string(),
            version: 1,
        },
        "q2:classic-native-original" | "q2:rerelease-native-original" => ProviderContract {
            provider: source.to_string(),
            schema: schema.to_string(),
            version: NATIVE_Q2_ORIGINAL_VERSION,
        },
        _ => {
            if schema.starts_with("session:") {
                return Err(ProviderError::UnsupportedSession);
            }
            ProviderContract {
                provider: source.to_string(),
                schema: schema.to_string(),
                version: if schema == "world:simulation" { 11 } else { 1 },
            }
        }
    };
    Ok(contract)
}

pub fn validate_save_provider_owner(
    record: &ProviderCheckpoint,
    source: &str,
) -> Result<(), ProviderError> {
    let expected = save_provider_contract(&record.schema, source)?;
    if record.provider != expected.provider {
        return Err(ProviderError::DifferentOwner);
    }
    if !save_provider_version_supported(&record.schema, record.version, expected.version) {
        return Err(ProviderError::UnsupportedVersion);
    }
    Ok(())
}

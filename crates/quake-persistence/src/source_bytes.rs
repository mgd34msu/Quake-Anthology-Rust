// SPDX-License-Identifier: GPL-2.0-or-later
//! Source byte/string helpers and save-provider ownership.
//! Port of `src/persistence/source-bytes.ts` and
//! `src/persistence/provider-ownership.ts`.

use crate::save_image::ProviderCheckpoint;

#[path = "sb_goldens.rs"]
#[allow(dead_code)]
mod sb_goldens;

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

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes_text(bytes: &[u8]) -> String {
        bytes
            .iter()
            .map(|byte| byte.to_string())
            .collect::<Vec<_>>()
            .join(",")
    }

    fn result_text<T>(
        result: &Result<T, SourceBytesError>,
        extract: &dyn Fn(&T) -> String,
    ) -> String {
        match result {
            Ok(value) => extract(value),
            Err(_) => "SaveFormatError".to_string(),
        }
    }

    fn error_or(result: &Result<(), ProviderError>, ok: &str) -> String {
        match result {
            Ok(()) => ok.to_string(),
            Err(ProviderError::UnsupportedSession) => {
                "Unsupported session checkpoint session:unknown".to_string()
            }
            Err(ProviderError::DifferentOwner) => {
                "Saved provider world:source-slots has a different owner".to_string()
            }
            Err(ProviderError::UnsupportedVersion) => {
                "Unsupported saved provider version world:source-slots".to_string()
            }
        }
    }

    fn run_case(case: &sb_goldens::SbCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "byte-text" => {
                obs.push((
                    "roundtrip".to_string(),
                    byte_text(&text_bytes("Hello, QUAKE! 123").unwrap()),
                ));
                obs.push(("empty".to_string(), byte_text(&text_bytes("").unwrap())));
                obs.push((
                    "empty-bytes".to_string(),
                    bytes_text(&text_bytes(&byte_text(&[65, 66, 0, 255])).unwrap()),
                ));
                obs.push((
                    "wide-error".to_string(),
                    result_text(&text_bytes("héllo"), &|_| "ok".to_string()),
                ));
                obs.push((
                    "charcode-255".to_string(),
                    bytes_text(&text_bytes("ÿ").unwrap()),
                ));
            }
            "cstring" => {
                obs.push(("read".to_string(), read_cstring(&[104, 105, 0, 120])));
                obs.push(("read-empty".to_string(), read_cstring(&[0])));
                obs.push((
                    "write".to_string(),
                    bytes_text(&write_cstring("hi").unwrap()),
                ));
                obs.push((
                    "write-nul".to_string(),
                    result_text(&write_cstring("a\0b"), &|_| "ok".to_string()),
                ));
            }
            "fixed" => {
                obs.push(("read".to_string(), read_fixed(&[65, 66, 0, 0, 67], 4)));
                obs.push(("read-no-nul".to_string(), read_fixed(&[65, 66, 67, 68], 4)));
                obs.push((
                    "write".to_string(),
                    bytes_text(&write_fixed("abc", 8).unwrap()),
                ));
                obs.push((
                    "write-too-long".to_string(),
                    result_text(&write_fixed("abcdefgh", 8), &|_| "ok".to_string()),
                ));
                obs.push((
                    "write-nul".to_string(),
                    result_text(&write_fixed("a\0b", 8), &|_| "ok".to_string()),
                ));
            }
            "contracts" => {
                let schemas = [
                    "world:source-slots",
                    "world:source-items",
                    "world:primary-protection",
                    "session:campaign-unit",
                    "app:component-clients",
                    "q2:classic-native-original",
                    "q2:rerelease-native-original",
                    "world:simulation",
                    "world:other",
                    "session:unknown",
                ];
                for schema in schemas {
                    obs.push((
                        schema.to_string(),
                        match save_provider_contract(schema, "source:host") {
                            Ok(contract) => format!("{}|{}", contract.provider, contract.version),
                            Err(ProviderError::UnsupportedSession) => {
                                "error:Unsupported session checkpoint session:unknown".to_string()
                            }
                            Err(_) => "error".to_string(),
                        },
                    ));
                }
            }
            "versions" => {
                obs.push((
                    "native-v1".to_string(),
                    save_provider_version_supported("q2:classic-native-original", 1, 2).to_string(),
                ));
                obs.push((
                    "native-v2".to_string(),
                    save_provider_version_supported("q2:classic-native-original", 2, 2).to_string(),
                ));
                obs.push((
                    "native-v3".to_string(),
                    save_provider_version_supported("q2:classic-native-original", 3, 2).to_string(),
                ));
                obs.push((
                    "other-v1".to_string(),
                    save_provider_version_supported("world:simulation", 1, 1).to_string(),
                ));
                obs.push((
                    "other-v2".to_string(),
                    save_provider_version_supported("world:simulation", 2, 1).to_string(),
                ));
                obs.push((
                    "current".to_string(),
                    NATIVE_Q2_ORIGINAL_VERSION.to_string(),
                ));
                obs.push((
                    "campaign".to_string(),
                    format!(
                        "{}|{}|{}",
                        CAMPAIGN_UNIT_CHECKPOINT.0,
                        CAMPAIGN_UNIT_CHECKPOINT.1,
                        CAMPAIGN_UNIT_CHECKPOINT.2
                    ),
                ));
            }
            "validate-owner" => {
                let checkpoint = |schema: &str, provider: &str, version: i64| ProviderCheckpoint {
                    provider: provider.to_string(),
                    schema: schema.to_string(),
                    version,
                    bytes: Vec::new(),
                };
                obs.push((
                    "ok".to_string(),
                    error_or(
                        &validate_save_provider_owner(
                            &checkpoint("world:source-slots", "world:actors", 1),
                            "source:host",
                        ),
                        "ok",
                    ),
                ));
                obs.push((
                    "wrong-provider".to_string(),
                    error_or(
                        &validate_save_provider_owner(
                            &checkpoint("world:source-slots", "other", 1),
                            "source:host",
                        ),
                        "ok",
                    ),
                ));
                obs.push((
                    "wrong-version".to_string(),
                    error_or(
                        &validate_save_provider_owner(
                            &checkpoint("world:source-slots", "world:actors", 2),
                            "source:host",
                        ),
                        "ok",
                    ),
                ));
                obs.push((
                    "native-v1-ok".to_string(),
                    error_or(
                        &validate_save_provider_owner(
                            &checkpoint("q2:classic-native-original", "source:host", 1),
                            "source:host",
                        ),
                        "ok",
                    ),
                ));
            }
            _ => {}
        }
        obs
    }

    #[test]
    fn source_bytes_goldens() {
        for &case in sb_goldens::SB_CASES {
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(run_case(case), expected, "source-bytes case {}", case.name);
        }
    }
}

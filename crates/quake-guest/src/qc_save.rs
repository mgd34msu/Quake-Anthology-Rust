// SPDX-License-Identifier: GPL-2.0-or-later
//! QC save pairs.
//! Port of `applyQcEntityPairs` from
//! `src/compat/qc/save.ts` (key normalization subset).

use quake_persistence::q1_save::QcTextPair;

/// Normalized key for an entity pair.
pub fn normalized_key(key: &str, api: &str) -> String {
    let mut key = if key == "angle" {
        "angles".to_string()
    } else if key == "light" {
        "light_lev".to_string()
    } else {
        key.to_string()
    };
    if api == "q1-netquake" {
        key = key.trim_end_matches(' ').to_string();
    }
    key
}

/// Entity parse result.
#[derive(Clone, Debug, PartialEq)]
pub struct QcEntityParseResult {
    pub empty: bool,
    pub unknown: Vec<QcTextPair>,
    pub retained: Vec<QcTextPair>,
}

/// `applyQcEntityPairs`: normalize keys, split unknown/retained.
/// `known` lists defined field names.
pub fn apply_qc_entity_pairs(pairs: &[QcTextPair], api: &str, known: &[&str]) -> QcEntityParseResult {
    let mut unknown = Vec::new();
    let mut retained = Vec::new();
    for pair in pairs {
        if pair.key.starts_with('_') {
            continue;
        }
        let key = normalized_key(&pair.key, api);
        let value = if pair.key == "angle" {
            format!("0 {} 0", pair.value)
        } else {
            pair.value.clone()
        };
        retained.push(QcTextPair {
            key: key.clone(),
            value,
        });
        if !known.contains(&key.as_str()) {
            unknown.push(QcTextPair {
                key,
                value: retained.last().unwrap().value.clone(),
            });
        }
    }
    QcEntityParseResult {
        empty: pairs.is_empty(),
        unknown,
        retained,
    }
}

/// `parseQcValue` dispatch gate by field type.
pub fn parse_value_supported(field_type: &str) -> Result<(), String> {
    match field_type {
        "string" | "float" | "vector" | "entity" | "function" | "field" | "void" => Ok(()),
        _ => Err(format!(
            "text parsing is unavailable for QC type {field_type}; restore raw state instead"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_normalize() {
        let pairs = vec![
            QcTextPair { key: "angle".to_string(), value: "90".to_string() },
            QcTextPair { key: "_hidden".to_string(), value: "1".to_string() },
            QcTextPair { key: "origin".to_string(), value: "1 2 3".to_string() },
        ];
        let result = apply_qc_entity_pairs(&pairs, "q1-netquake", &["angles", "origin"]);
        assert!(!result.empty);
        assert_eq!(result.retained.len(), 2);
        assert_eq!(result.retained[0].key, "angles");
        assert_eq!(result.unknown.len(), 0);
        let result = apply_qc_entity_pairs(&pairs, "q1-netquake", &["origin"]);
        assert_eq!(result.unknown.len(), 1);
        assert!(parse_value_supported("float").is_ok());
        assert!(parse_value_supported("pointer").is_err());
    }
}

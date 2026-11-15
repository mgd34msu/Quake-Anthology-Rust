
// ---------------------------------------------------------------------------
// QuakeC entity key normalization
// ---------------------------------------------------------------------------
//
// Port of the key handling in `applyQcEntityPairs`/`saveQcEntityPairs`
// (`compat/qc/save.ts`): `angle` becomes `angles` (the value is rewritten
// `0 <value> 0`), `light` becomes `light_lev`, the netquake API strips
// trailing spaces on keys, underscore keys are skipped on parse and a
// trailing `_` keeps a field out of saves, and entity saves skip zero
// fields.

/// Normalized entity key and its rewritten value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NormalizedKey {
    pub key: String,
    pub value: String,
}

/// Parse-side: normalize one `{key, value}` pair. Returns `None` for
/// skipped underscore keys. `netquake_api` applies the trailing-space
/// strip; otherwise keys pass through unchanged.
pub fn normalize_qc_entity_key(pair: &str, value: &str, netquake_api: bool) -> Option<NormalizedKey> {
    let angle = pair == "angle";
    let mut key = if angle {
        "angles".to_string()
    } else if pair == "light" {
        "light_lev".to_string()
    } else {
        pair.to_string()
    };
    if netquake_api {
        while key.ends_with(' ') {
            key.pop();
        }
    }
    if key.starts_with('_') {
        return None;
    }
    let value = if angle { format!("0 {value} 0") } else { value.to_string() };
    Some(NormalizedKey { key, value })
}

/// Parse-side pair list: drop underscore keys, normalize `angle`/`light`.
pub fn normalize_qc_entity_pairs(pairs: &[(&str, &str)], netquake_api: bool) -> Vec<NormalizedKey> {
    pairs
        .iter()
        .filter_map(|(key, value)| normalize_qc_entity_key(key, value, netquake_api))
        .collect()
}

/// Save-side field gate: skip fields whose name ends in `_`.
pub fn qc_field_saved(name: &str) -> bool {
    !name.ends_with('_')
}

/// Save-side nonzero gate: a field is saved when any component word is
/// nonzero (vectors test all three words).
pub fn qc_field_nonzero(words: &[i64]) -> bool {
    words.iter().any(|word| *word != 0)
}

/// Save-side save-type gate for globals (string/float/entity only).
pub fn qc_global_save_type(field_type: &str) -> bool {
    matches!(field_type, "string" | "float" | "entity")
}

#[cfg(test)]
mod tests_qckey {
    use super::*;

    #[test]
    fn key_normalization() {
        assert_eq!(
            normalize_qc_entity_key("angle", "90", false).unwrap(),
            NormalizedKey { key: "angles".into(), value: "0 90 0".into() }
        );
        assert_eq!(
            normalize_qc_entity_key("light", "55", false).unwrap().key,
            "light_lev"
        );
        assert_eq!(normalize_qc_entity_key("_map", "e1m1", false), None);
        assert_eq!(normalize_qc_entity_key("targetname  ", "x", true).unwrap().key, "targetname");
        assert_eq!(normalize_qc_entity_key("targetname  ", "x", false).unwrap().key, "targetname  ");
    }

    #[test]
    fn pair_list() {
        let pairs = normalize_qc_entity_pairs(&[("angle", "90"), ("_map", "e1"), ("health", "100")], false);
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs[0].key, "angles");
        assert_eq!(pairs[1].key, "health");
    }

    #[test]
    fn save_gates() {
        assert!(!qc_field_saved("skin_"));
        assert!(qc_field_saved("health"));
        assert!(qc_field_nonzero(&[0, 3, 0]));
        assert!(!qc_field_nonzero(&[0, 0, 0]));
        assert!(qc_global_save_type("string"));
        assert!(qc_global_save_type("entity"));
        assert!(!qc_global_save_type("vector"));
        assert!(!qc_global_save_type("function"));
    }
}

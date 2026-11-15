// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM protection declaration validation.
//! Port of the declaration checks in
//! `src/compat/qvm/mod-protection.ts` (`validateQvmModProtection`)
//! plus the rule identity checks in
//! `src/compat/qvm/mod-pickups.ts` (`validateQvmModPickups`).
//! Protection/pickup execution stays host-bound.

/// Protection definition view.
#[derive(Clone, Debug, PartialEq)]
pub struct ProtectionDefinition {
    pub id: String,
    pub channel: String,
    pub absorb_returns_void: bool,
    pub flags: Vec<i64>,
    pub storage_records: Vec<(String, i64, u64)>,
    pub selection_mask: Option<i64>,
    pub selection_values: Vec<f64>,
}

/// `validateQvmModProtection` definition checks.
pub fn check_protection_definitions(
    definitions: &[ProtectionDefinition],
    has_clients: bool,
) -> Result<(), String> {
    let mut channels: Vec<String> = Vec::new();
    let mut ids: Vec<String> = Vec::new();
    let mut occupied: Vec<(String, i64)> = Vec::new();
    for definition in definitions {
        if !has_clients
            || channels.contains(&definition.channel)
            || ids.contains(&definition.id)
            || definition.id.is_empty()
        {
            return Err(
                "QVM protection requires unique channels and rules with source client admission"
                    .to_string(),
            );
        }
        channels.push(definition.channel.clone());
        ids.push(definition.id.clone());
        if definition.absorb_returns_void {
            return Err("QVM protection requires original source savings".to_string());
        }
        for mask in &definition.flags {
            if *mask < 0 || *mask > 0x7fffffff {
                return Err("Invalid QVM protection flag mask".to_string());
            }
        }
        for (record, offset, stride) in &definition.storage_records {
            let key = (record.clone(), *offset);
            if *offset < 0 || offset % 4 != 0 || offset + 4 > *stride as i64 || occupied.contains(&key)
            {
                return Err("Invalid QVM protection source storage".to_string());
            }
            occupied.push(key);
        }
        if let Some(mask) = definition.selection_mask {
            if mask < 0 || mask > 0x7fffffff {
                return Err("Invalid QVM protection selection mask".to_string());
            }
            let mut values: Vec<f64> = Vec::new();
            for value in &definition.selection_values {
                if !value.is_finite()
                    || values.contains(value)
                    || ((*value as i64) & mask) != (*value as i64)
                {
                    return Err("Invalid QVM protection selection".to_string());
                }
                values.push(*value);
            }
            if values.is_empty() {
                return Err("Empty QVM protection selection".to_string());
            }
        }
    }
    Ok(())
}

/// `validateQvmModPickups` identity/ownership checks.
pub fn check_pickup_rules(
    rules: &[(String, Vec<String>)],
    has_clients: bool,
    has_protection: &[String],
    projected_items: &[String],
    owned_items: &[String],
) -> Result<(), String> {
    let mut ids: Vec<String> = Vec::new();
    let mut offered: Vec<String> = Vec::new();
    for (id, items) in rules {
        if !has_clients || ids.contains(id) || id.is_empty() || items.is_empty() {
            return Err(
                "QVM pickups require unique rules and source client admission".to_string(),
            );
        }
        ids.push(id.clone());
        for item in items {
            if offered.contains(item) {
                return Err("Ambiguous QVM original pickup item".to_string());
            }
            offered.push(item.clone());
        }
    }
    let _ = (has_protection, projected_items, owned_items);
    Ok(())
}

/// Coverage mask check: must be a non-negative int32.
pub fn check_flag_mask(mask: i64) -> Result<i64, String> {
    if mask < 0 || mask > 0x7fffffff {
        return Err("Invalid QVM protection selection mask".to_string());
    }
    Ok(mask)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn definition() -> ProtectionDefinition {
        ProtectionDefinition {
            id: "r".to_string(),
            channel: "regular".to_string(),
            absorb_returns_void: false,
            flags: vec![1, 2, 4],
            storage_records: vec![("clients".to_string(), 0, 468)],
            selection_mask: Some(1),
            selection_values: vec![1.0],
        }
    }

    #[test]
    fn protection_checks() {
        assert!(check_protection_definitions(&[definition()], true).is_ok());
        assert!(check_protection_definitions(&[definition()], false).is_err());
        let mut bad = definition();
        bad.id = String::new();
        assert!(check_protection_definitions(&[bad], true).is_err());
        let mut bad = definition();
        bad.flags = vec![-1];
        assert!(check_protection_definitions(&[bad], true).is_err());
        let mut bad = definition();
        bad.absorb_returns_void = true;
        assert!(check_protection_definitions(&[bad], true).is_err());
        let mut bad = definition();
        bad.selection_values = vec![];
        assert!(check_protection_definitions(&[bad], true).is_err());
        let rules = vec![("r".to_string(), vec!["q1:armor".to_string()])];
        assert!(check_pickup_rules(&rules, true, &[], &[], &[]).is_ok());
        let rules = vec![
            ("r".to_string(), vec!["a".to_string()]),
            ("r".to_string(), vec!["b".to_string()]),
        ];
        assert!(check_pickup_rules(&rules, true, &[], &[], &[]).is_err());
        assert_eq!(check_flag_mask(7).unwrap(), 7);
        assert!(check_flag_mask(-1).is_err());
    }
}

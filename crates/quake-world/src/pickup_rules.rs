// SPDX-License-Identifier: GPL-2.0-or-later
//! Original pickup rule capture.
//! Pure core of `captureOriginalPickupRules` from `src/world/gameplay/original-pickups.ts`:
//! unique rule ids, unique offered items, nonempty writes, and no
//! duplicate resource writes. A shared admission host owns execution.

use std::collections::HashSet;

/// Pickup write key.
pub fn pickup_write_key(is_protection: bool, channel_or_item: &str) -> String {
    if is_protection {
        format!("protection:{channel_or_item}")
    } else {
        format!("inventory:{channel_or_item}")
    }
}

/// Pickup rule declaration.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub id: String,
    pub offered: Vec<String>,
    /// Write keys (protection:<channel> or inventory:<item>).
    pub writes: Vec<String>,
}

/// Captured rule: identity and declared writes.
#[derive(Clone, Debug, PartialEq)]
pub struct CapturedRule {
    pub id: String,
    pub offered: Vec<String>,
    pub writes: Vec<String>,
}

/// `captureOriginalPickupRules`.
pub fn capture_original_pickup_rules(rules: &[Rule]) -> Result<Vec<CapturedRule>, String> {
    let mut ids: HashSet<&str> = HashSet::new();
    let mut offered: HashSet<&str> = HashSet::new();
    let mut captured = Vec::with_capacity(rules.len());
    for rule in rules {
        if rule.id.is_empty() || ids.contains(rule.id.as_str()) || rule.offered.is_empty() {
            return Err("Original pickup rules require unique IDs and offered items".to_string());
        }
        ids.insert(rule.id.as_str());
        for item in &rule.offered {
            if !offered.insert(item.as_str()) {
                return Err(format!("Ambiguous original pickup rule for {item}"));
            }
        }
        if rule.writes.is_empty() {
            return Err("Original pickup requires a nonempty write set".to_string());
        }
        let unique: HashSet<&str> = rule.writes.iter().map(String::as_str).collect();
        if unique.len() != rule.writes.len() {
            return Err("Original pickup has duplicate resource writes".to_string());
        }
        captured.push(CapturedRule {
            id: rule.id.clone(),
            offered: rule.offered.clone(),
            writes: rule.writes.clone(),
        });
    }
    Ok(captured)
}

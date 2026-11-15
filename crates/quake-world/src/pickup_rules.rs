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

#[cfg(test)]
mod tests {
    use super::*;

    fn make_rule(id: &str) -> Rule {
        let item = format!("item:{id}");
        Rule {
            id: id.to_string(),
            offered: vec![item.clone()],
            writes: vec![pickup_write_key(false, &item)],
        }
    }

    #[test]
    fn write_keys() {
        assert_eq!(pickup_write_key(true, "regular"), "protection:regular");
        assert_eq!(pickup_write_key(false, "a:cells"), "inventory:a:cells");
    }

    #[test]
    fn valid_rules_capture() {
        let rules = vec![make_rule("cells"), make_rule("armor")];
        let captured = capture_original_pickup_rules(&rules).unwrap();
        assert_eq!(captured.len(), 2);
        assert!(capture_original_pickup_rules(&[]).unwrap().is_empty());
    }

    #[test]
    fn identity_guards() {
        let rules = vec![make_rule("cells"), make_rule("cells")];
        assert_eq!(
            capture_original_pickup_rules(&rules).unwrap_err(),
            "Original pickup rules require unique IDs and offered items"
        );
        let mut ambiguous = vec![make_rule("cells"), make_rule("cells2")];
        ambiguous[1].offered = vec!["item:cells".to_string()];
        assert_eq!(
            capture_original_pickup_rules(&ambiguous).unwrap_err(),
            "Ambiguous original pickup rule for item:cells"
        );
    }

    #[test]
    fn write_set_guards() {
        let mut rule = make_rule("cells");
        rule.writes.clear();
        assert_eq!(capture_original_pickup_rules(&[rule]).unwrap_err(), "Original pickup requires a nonempty write set");
        let mut rule = make_rule("cells");
        rule.writes.push(pickup_write_key(false, "item:cells"));
        assert_eq!(capture_original_pickup_rules(&[rule]).unwrap_err(), "Original pickup has duplicate resource writes");
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Weapon binding defaults and selection resolution.
//! Pure core of `src/input/weapon-bindings.ts`:
//! `defaultWeaponBindings` and `resolveWeaponSelection`.
//!
//! Catalogs (Q1/Q2/Q3 weapon lists) are host-provided inputs.

/// One catalog entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingItem {
    pub id: String,
    pub label: String,
    pub is_weapon: bool,
}

/// `defaultWeaponBindings` core: Q1 numbered 1-8, hipnotic/mjolnir
/// 9/0, Q2 `slot % 10` with grenades on `g`, Q3 `weapon % 10`.
/// `q1_weapons`/`q2_items`/`q3_ids` carry catalog ids in order.
pub fn default_bindings(
    q1_weapons: &[&str],
    q2_item_ids: &[&str],
    q2_grenades_index: Option<usize>,
    q3: &[(i32, String)],
    expansion_ids: &[&str],
) -> Vec<(String, String)> {
    let mut result: Vec<(String, String)> = Vec::new();
    let mut known: Vec<String> = Vec::new();
    for weapon in q1_weapons {
        known.push(format!("q1:weapon/{weapon}"));
    }
    for item in q2_item_ids {
        known.push((*item).to_string());
    }
    for (_, item) in q3 {
        known.push(item.clone());
    }
    for id in expansion_ids {
        known.push((*id).to_string());
    }
    let mut append = |id: &str, key: &str| {
        if result.iter().any(|(assigned, _)| assigned == key) {
            return;
        }
        if known.contains(&id.to_string()) {
            result.push((key.to_string(), format!("use {id}")));
        }
    };
    for (index, weapon) in q1_weapons.iter().enumerate() {
        append(&format!("q1:weapon/{weapon}"), &format!("{}", index + 1));
    }
    // Hipnotic laser/mjolnir and MG3 laser slots.
    append("q1:weapon/hipnotic:laser", "9");
    append("q1:weapon/hipnotic:mjolnir", "0");
    append("q1:weapon/mg3:laser", "9");
    let mut slot = 1usize;
    for (index, item) in q2_item_ids.iter().enumerate() {
        if Some(index) == q2_grenades_index {
            append(item, "g");
        } else {
            append(item, &format!("{}", slot % 10));
            slot += 1;
        }
    }
    for (weapon, item) in q3 {
        if *weapon <= 10 {
            append(item, &format!("{}", weapon % 10));
        }
    }
    result
}

/// `resolveWeaponSelection` core: command gate + unsafe-arg rejection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    Unresolved,
    Resolved,
}

/// Whether an argument is unsafe (newlines, quotes, comment markers).
pub fn unsafe_argument(argument: &str) -> bool {
    argument.chars().any(|c| matches!(c, ';' | '\r' | '\n' | '"' | '\\'))
        || argument.contains("//")
        || argument.contains("/*")
}

/// Command gate: only `use`/`weapon`/`impulse`.
pub fn selection_command(command: &str) -> Option<String> {
    let name = command.to_lowercase();
    if name == "use" || name == "weapon" || name == "impulse" {
        Some(name)
    } else {
        None
    }
}

/// Numbered weapon/impulse argument: positive integer only.
pub fn numbered_argument(argument: &str) -> Option<i32> {
    if !argument.chars().all(|c| c.is_ascii_digit()) || argument.starts_with('0') {
        return None;
    }
    argument.parse::<i32>().ok()
}

/// `weapon` number to Q3 catalog index (1-based weapon numbers).
pub fn q3_weapon_index(number: i32) -> Option<usize> {
    if (1..=13).contains(&number) {
        Some((number - 1) as usize)
    } else {
        None
    }
}

/// `impulse` number to Q1 weapon list index (1-based, 8 weapons).
pub fn q1_weapon_index(number: i32) -> Option<usize> {
    if (1..=8).contains(&number) {
        Some((number - 1) as usize)
    } else {
        None
    }
}


/// `weaponBindingItem` gate in `input/weapon-bindings.ts`: parses one
/// simple `use|weapon|impulse` text line and returns `(command, argument)`,
/// or None for scripts/aliases. Resolution against the item catalog stays
/// host-side.
pub fn weapon_binding_item(text: &str) -> Option<(String, String)> {
    if text.contains(';')
        || text.contains('\r')
        || text.contains('\n')
        || text.contains('\\')
        || text.contains("//")
        || text.contains("/*")
    {
        return None;
    }
    let trimmed = text.trim();
    let command = ["use", "weapon", "impulse"]
        .into_iter()
        .find(|name| {
            trimmed
                .get(..name.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(name))
                && trimmed[name.len()..].starts_with(char::is_whitespace)
        })?;
    let rest = trimmed[command.len()..].trim();
    if rest.len() >= 2 && rest.starts_with('"') && rest.ends_with('"') {
        let argument = &rest[1..rest.len() - 1];
        if argument.is_empty() || argument.contains('"') {
            return None;
        }
        return Some((command.to_string(), argument.to_string()));
    }
    let argument = rest.trim_end();
    if argument.is_empty() || argument.contains('"') {
        return None;
    }
    Some((command.to_string(), argument.to_string()))
}

#[cfg(test)]
mod weapon_bindings_tests {
    use super::*;

    #[test]
    fn defaults_number_slots() {
        let q1 = ["axe", "shotgun", "nailgun", "grenadelauncher", "rocketlauncher", "lightning", "super-nailgun", "superrig"];
        let q2 = ["body:blaster", "body:shotgun", "body:grenades", "body:railgun"];
        let q3 = vec![(1, "q3:weapon/gauntlet".to_string()), (5, "q3:weapon/rocket".to_string())];
        let bindings = default_bindings(&q1, &q2, Some(2), &q3, &[]);
        assert!(bindings.iter().any(|(k, v)| k == "1" && v == "use q1:weapon/axe"));
        assert!(bindings.iter().any(|(k, v)| k == "g" && v.contains("grenades")));
        // Q1 takes keys 1-8 first, so Q3 numbers 5/1 collide and are skipped.
        assert!(!bindings.iter().any(|(_, v)| v == "use q3:weapon/rocket"));
    }

    #[test]
    fn selection_parsing() {
        assert_eq!(selection_command("USE"), Some("use".to_string()));
        assert_eq!(selection_command("say"), None);
        assert!(unsafe_argument("a;b"));
        assert!(unsafe_argument("a//b"));
        assert!(!unsafe_argument("rocket"));
        assert_eq!(numbered_argument("12"), Some(12));
        assert_eq!(numbered_argument("0"), None);
        assert_eq!(numbered_argument("-1"), None);
        assert_eq!(numbered_argument("abc"), None);
        assert_eq!(q3_weapon_index(5), Some(4));
        assert_eq!(q1_weapon_index(8), Some(7));
        assert_eq!(q1_weapon_index(9), None);
    }

    #[test]
    fn gate_parsing() {
        assert_eq!(
            weapon_binding_item("  USE rocket "),
            Some(("use".to_string(), "rocket".to_string()))
        );
        assert_eq!(
            weapon_binding_item("weapon 3"),
            Some(("weapon".to_string(), "3".to_string()))
        );
        assert_eq!(
            weapon_binding_item("impulse \"3\""),
            Some(("impulse".to_string(), "3".to_string()))
        );
        assert_eq!(weapon_binding_item("say hi"), None);
        assert_eq!(weapon_binding_item("use a;b"), None);
        assert_eq!(weapon_binding_item("use a//b"), None);
        assert_eq!(weapon_binding_item("use"), None);
        assert_eq!(weapon_binding_item(""), None);
    }
}

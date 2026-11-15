// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod callback input tables.
//! Pure core of `modCallbackInputs` from `src/world/session/mod-callback-inputs.ts`:
//! the named inputs a declared callback may read, by stage and operation.

/// `modCallbackInputs`: self+time always, result when observing, plus
/// the operation-specific inputs.
pub fn mod_callback_inputs(stage: &str, operation: &str) -> Vec<&'static str> {
    let mut available = vec!["self", "time"];
    if stage == "observe" {
        available.push("result");
    }
    let additional: &[&str] = match operation {
        "damage" => &["attacker", "inflictor", "amount", "knockback", "direction", "point", "normal"],
        "inventory.give" | "inventory.consume" => &["item", "amount"],
        "actor.use" => &["other", "activator"],
        "actor.touch" => &["other"],
        "actor.think" => &["elapsed"],
        "actor.pain" => &["attacker", "amount", "knockback"],
        _ => &["attacker", "inflictor", "amount", "knockback", "point"],
    };
    available.extend_from_slice(additional);
    available
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_inputs_always_present() {
        for stage in ["declare", "observe"] {
            let inputs = mod_callback_inputs(stage, "actor.think");
            assert!(inputs.contains(&"self"));
            assert!(inputs.contains(&"time"));
            assert_eq!(inputs.contains(&"result"), stage == "observe");
        }
    }

    #[test]
    fn operation_tables() {
        assert_eq!(
            mod_callback_inputs("declare", "damage"),
            vec!["self", "time", "attacker", "inflictor", "amount", "knockback", "direction", "point", "normal"]
        );
        assert_eq!(mod_callback_inputs("declare", "inventory.give"), vec!["self", "time", "item", "amount"]);
        assert_eq!(mod_callback_inputs("declare", "actor.use"), vec!["self", "time", "other", "activator"]);
        assert_eq!(mod_callback_inputs("declare", "actor.touch"), vec!["self", "time", "other"]);
        assert_eq!(mod_callback_inputs("declare", "actor.think"), vec!["self", "time", "elapsed"]);
        assert_eq!(mod_callback_inputs("declare", "actor.pain"), vec!["self", "time", "attacker", "amount", "knockback"]);
        // unknown operations fall back to the default row
        assert_eq!(mod_callback_inputs("declare", "something.else"), vec!["self", "time", "attacker", "inflictor", "amount", "knockback", "point"]);
    }
}

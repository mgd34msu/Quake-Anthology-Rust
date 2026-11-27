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
        "damage" => &[
            "attacker",
            "inflictor",
            "amount",
            "knockback",
            "direction",
            "point",
            "normal",
        ],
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

// SPDX-License-Identifier: GPL-2.0-or-later
//! Named inputs a declared callback may read.
//! Port of `src/world/session/mod-callback-inputs.ts`.

use quake_contracts::mod_callbacks::ModCallbackInput;

#[path = "callbackinputs_goldens.rs"]
mod callbackinputs_goldens;

/// The named inputs a declared callback may read: its common inputs plus
/// those its destination operation supplies. Insertion ordered, deduplicated
/// like the TS `Set`.
pub fn mod_callback_inputs(stage: &str, operation: &str) -> Vec<ModCallbackInput> {
    let mut available: Vec<ModCallbackInput> =
        vec![ModCallbackInput::SelfActor, ModCallbackInput::Time];
    let mut add = |inputs: &[ModCallbackInput]| {
        for input in inputs {
            if !available.contains(input) {
                available.push(*input);
            }
        }
    };
    if stage == "observe" {
        add(&[ModCallbackInput::Result]);
    }
    let additional: &[ModCallbackInput] = match operation {
        "damage" => &[
            ModCallbackInput::Attacker,
            ModCallbackInput::Inflictor,
            ModCallbackInput::Amount,
            ModCallbackInput::Knockback,
            ModCallbackInput::Direction,
            ModCallbackInput::Point,
            ModCallbackInput::Normal,
        ],
        "inventory.give" | "inventory.consume" => {
            &[ModCallbackInput::Item, ModCallbackInput::Amount]
        }
        "actor.use" => &[ModCallbackInput::Other, ModCallbackInput::Activator],
        "actor.touch" => &[ModCallbackInput::Other],
        "actor.think" => &[ModCallbackInput::Elapsed],
        "actor.pain" => &[
            ModCallbackInput::Attacker,
            ModCallbackInput::Amount,
            ModCallbackInput::Knockback,
        ],
        _ => &[
            ModCallbackInput::Attacker,
            ModCallbackInput::Inflictor,
            ModCallbackInput::Amount,
            ModCallbackInput::Knockback,
            ModCallbackInput::Point,
        ],
    };
    add(additional);
    available
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_case(case: &callbackinputs_goldens::CallbackInputsCase) -> Vec<(String, String)> {
        let inputs = mod_callback_inputs(case.stage, case.operation)
            .iter()
            .map(|input| input.name())
            .collect::<Vec<_>>()
            .join(",");
        vec![("inputs".to_string(), inputs)]
    }

    #[test]
    fn callbackinputs_goldens() {
        for &case in callbackinputs_goldens::CALLBACKINPUTS_CASES {
            let mut expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            expected.sort();
            assert_eq!(
                run_case(case),
                expected,
                "callbackinputs case {}",
                case.name
            );
        }
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod command routing.
//! Port of `src/world/session/mod-commands.ts` (`readModCommand` subset;
//! the `ModCommands` registry arrives with the `core/commands` port).

use quake_contracts::common::CommandDialect;
use quake_contracts::mods::{read_mod_selection, ModSelection};

#[path = "modsel_goldens.rs"]
mod modsel_goldens;
use quake_core::command_text::command_text_tail;
use quake_core::{tokenize_command, CommandTextMode};

pub fn read_mod_command(raw: &str) -> Result<(ModSelection, String), String> {
    let selected = tokenize_command(raw, CommandDialect::Q3, CommandTextMode::Source)
        .argv
        .get(1)
        .cloned();
    let text = command_text_tail(raw, CommandDialect::Q3, 2);
    let Some(selected) = selected else {
        return Err("Usage: modcmd PRODUCT/COMPONENT_ID <command>".to_string());
    };
    if text.is_empty() {
        return Err("Usage: modcmd PRODUCT/COMPONENT_ID <command>".to_string());
    }
    Ok((read_mod_selection(&selected)?, text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::mods::{mod_instance_provider, mod_selection_key};

    fn normalize(raw: &str) -> String {
        // Mirror the oracle's prefix strip (Error class prefixes).
        if let Some((head, rest)) = raw.split_once(": ") {
            if head
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.'))
            {
                return rest.to_string();
            }
        }
        raw.to_string()
    }

    fn wrapped_selection(result: Result<ModSelection, String>) -> String {
        match result {
            Ok(selection) => format!(
                "{{\"value\":{{\"product\":{}, \"id\":{}}}}}",
                selection.product, selection.id
            ),
            Err(error) => format!("{{\"error\":{}}}", normalize(&error)),
        }
    }

    fn wrapped_string(result: Result<String, String>) -> String {
        match result {
            Ok(value) => format!("{{\"value\":{}}}", value),
            Err(error) => format!("{{\"error\":{}}}", normalize(&error)),
        }
    }

    fn run_case(case: &modsel_goldens::ModSelCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "selection-key" => {
                obs.push((
                    "plain".to_string(),
                    wrapped_string(mod_selection_key(&ModSelection {
                        product: "products".to_string(),
                        id: "component".to_string(),
                    })),
                ));
                obs.push((
                    "dots".to_string(),
                    wrapped_string(mod_selection_key(&ModSelection {
                        product: "a.b_c+d-e".to_string(),
                        id: "x.y_z/w:q-r".to_string(),
                    })),
                ));
                obs.push((
                    "emptyProduct".to_string(),
                    wrapped_string(mod_selection_key(&ModSelection {
                        product: String::new(),
                        id: "c".to_string(),
                    })),
                ));
                obs.push((
                    "emptyId".to_string(),
                    wrapped_string(mod_selection_key(&ModSelection {
                        product: "p".to_string(),
                        id: String::new(),
                    })),
                ));
                obs.push((
                    "slashInProduct".to_string(),
                    wrapped_string(mod_selection_key(&ModSelection {
                        product: "p/q".to_string(),
                        id: "c".to_string(),
                    })),
                ));
                obs.push((
                    "spaceId".to_string(),
                    wrapped_string(mod_selection_key(&ModSelection {
                        product: "p".to_string(),
                        id: "c d".to_string(),
                    })),
                ));
                obs.push((
                    "leadingSlash".to_string(),
                    wrapped_selection(read_mod_selection("/component")),
                ));
                obs.push((
                    "noSlash".to_string(),
                    wrapped_selection(read_mod_selection("plain")),
                ));
                obs.push((
                    "nested".to_string(),
                    wrapped_selection(read_mod_selection("prod/a/b")),
                ));
                obs.push((
                    "badSecondPart".to_string(),
                    wrapped_selection(read_mod_selection("prod/c d")),
                ));
            }
            "instance-provider" => {
                obs.push((
                    "plain".to_string(),
                    wrapped_string(mod_instance_provider(&ModSelection {
                        product: "products".to_string(),
                        id: "component".to_string(),
                    })),
                ));
                obs.push((
                    "nested".to_string(),
                    wrapped_string(mod_instance_provider(&ModSelection {
                        product: "prod".to_string(),
                        id: "a/b".to_string(),
                    })),
                ));
                obs.push((
                    "unicode".to_string(),
                    wrapped_string(mod_instance_provider(&ModSelection {
                        product: "p".to_string(),
                        id: "ü".to_string(),
                    })),
                ));
            }
            "read-mod-command" => {
                fn rendered(result: Result<(ModSelection, String), String>) -> String {
                    match result {
                        Ok((selection, text)) => format!(
                            "{{\"value\":{{\"selection\":{{\"product\":{}, \"id\":{}}}, \"text\":{}}}}}",
                            selection.product, selection.id, text
                        ),
                        Err(error) => format!("{{\"error\":{}}}", normalize(&error)),
                    }
                }
                obs.push((
                    "basic".to_string(),
                    rendered(read_mod_command("modcmd products/component do_thing 1")),
                ));
                obs.push((
                    "quoted".to_string(),
                    rendered(read_mod_command("modcmd products/component \"say hello\"")),
                ));
                obs.push((
                    "missingText".to_string(),
                    rendered(read_mod_command("modcmd products/component")),
                ));
                obs.push((
                    "missingSelection".to_string(),
                    rendered(read_mod_command("modcmd only-one")),
                ));
                obs.push((
                    "badSelection".to_string(),
                    rendered(read_mod_command("modcmd notaselection command here")),
                ));
                obs.push((
                    "extraSpaces".to_string(),
                    rendered(read_mod_command("modcmd   products/component   do thing")),
                ));
            }
            _ => {}
        }
        obs.sort();
        obs
    }

    #[test]
    fn modsel_goldens() {
        for &case in modsel_goldens::MODSEL_CASES {
            let mut expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            expected.sort();
            assert_eq!(run_case(case), expected, "modsel case {}", case.name);
        }
    }
}

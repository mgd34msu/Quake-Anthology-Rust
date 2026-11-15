// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 match settings definitions.
//! Port of `src/settings/server/q1.ts` (`q1MatchSettings`).

/// Q1 program selecting the teamplay choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1MatchProgram {
    Standard,
    Rogue,
    Ctf,
}

/// A choice option.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChoiceOption {
    pub id: String,
    pub label: String,
}

/// A server setting definition (choice kind).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerSettingDefinition {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub target_name: &'static str,
    pub default_value: &'static str,
    pub apply_at: &'static str,
    pub choices: Vec<ChoiceOption>,
}

/// A server setting collection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerSettingCollection {
    pub id: &'static str,
    pub definitions: Vec<ServerSettingDefinition>,
}

/// Build the Q1 match settings for a program.
///
/// Quake menu.c GameOptions teamplay choices; Rogue adds its source
/// objective modes. CTF has no definitions.
pub fn q1_match_settings(program: Q1MatchProgram) -> ServerSettingCollection {
    let labels: Vec<&str> = match program {
        Q1MatchProgram::Ctf => return ServerSettingCollection {
            id: "q1:match",
            definitions: Vec::new(),
        },
        Q1MatchProgram::Standard => vec!["Off", "No friendly fire", "Friendly fire"],
        Q1MatchProgram::Rogue => vec![
            "Off",
            "No friendly fire",
            "Friendly fire",
            "Tag",
            "Capture the flag",
            "One flag CTF",
            "Three team CTF",
        ],
    };
    ServerSettingCollection {
        id: "q1:match",
        definitions: vec![ServerSettingDefinition {
            id: "server:q1.teamplay",
            label: "Quake teamplay",
            description: "Select source team rules for the next map. Rogue objective entities are initialized when the map starts.",
            target_name: "teamplay",
            default_value: "0",
            apply_at: "next-map",
            choices: labels
                .iter()
                .enumerate()
                .map(|(value, label)| ChoiceOption {
                    id: value.to_string(),
                    label: label.to_string(),
                })
                .collect(),
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctf_has_no_definitions() {
        let collection = q1_match_settings(Q1MatchProgram::Ctf);
        assert_eq!(collection.id, "q1:match");
        assert!(collection.definitions.is_empty());
    }

    #[test]
    fn standard_has_three_choices() {
        let collection = q1_match_settings(Q1MatchProgram::Standard);
        assert_eq!(collection.definitions.len(), 1);
        let definition = &collection.definitions[0];
        assert_eq!(definition.id, "server:q1.teamplay");
        assert_eq!(definition.target_name, "teamplay");
        assert_eq!(definition.default_value, "0");
        assert_eq!(definition.apply_at, "next-map");
        assert_eq!(definition.choices.len(), 3);
        assert_eq!(definition.choices[0].label, "Off");
        assert_eq!(definition.choices[2].label, "Friendly fire");
    }

    #[test]
    fn rogue_adds_objective_modes() {
        let collection = q1_match_settings(Q1MatchProgram::Rogue);
        let definition = &collection.definitions[0];
        assert_eq!(definition.choices.len(), 7);
        assert_eq!(definition.choices[3].label, "Tag");
        assert_eq!(definition.choices[4].label, "Capture the flag");
        assert_eq!(definition.choices[5].label, "One flag CTF");
        assert_eq!(definition.choices[6].label, "Three team CTF");
        assert_eq!(definition.choices[6].id, "6");
    }
}

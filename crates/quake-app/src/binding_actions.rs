// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared binding action catalog.
//! Port of `src/ui/settings/action-catalog.ts`
//! (`sharedBindingActions`).

/// Command dialect selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandDialect {
    Q1,
    Q2,
    Q3,
    Other,
}

/// Binding capabilities.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BindingCapabilities {
    pub chat: bool,
    pub score_command: Option<&'static str>,
    pub offhand_grapple: bool,
    pub offhand_grenades: bool,
}

/// A bindable item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BindableItem<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub kind: &'a str,
}

/// One binding action row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingAction {
    pub id: String,
    pub label: String,
    pub text: String,
}

/// Build the shared binding actions.
///
/// Movement syntax follows movement; item selection follows the selected
/// arsenal. The jump command is `+jump` for Q1 dialects, `+moveup` for
/// the rest.
pub fn shared_binding_actions(
    dialect: CommandDialect,
    items: &[BindableItem<'_>],
    capabilities: BindingCapabilities,
) -> Vec<BindingAction> {
    let jump_command = if dialect == CommandDialect::Q1 {
        "+jump"
    } else {
        "+moveup"
    };
    let rows: [(&str, &str, &str); 18] = [
        ("forward", "Move forward", "+forward"),
        ("back", "Move back", "+back"),
        ("left", "Strafe left", "+moveleft"),
        ("right", "Strafe right", "+moveright"),
        ("jump", "Jump / swim up", jump_command),
        ("down", "Crouch / swim down", "+movedown"),
        ("walk", "Walk / run modifier", "+speed"),
        ("turn-left", "Turn left", "+left"),
        ("turn-right", "Turn right", "+right"),
        ("look-up", "Look up", "+lookup"),
        ("look-down", "Look down", "+lookdown"),
        ("attack", "Fire primary weapon", "+attack"),
        ("use", "Use / activate", "+use"),
        ("next-weapon", "Next weapon", "weapnext"),
        ("previous-weapon", "Previous weapon", "weapprev"),
        ("weapon-wheel", "Weapon wheel", "+weaponwheel"),
        ("powerup-wheel", "Powerup wheel", "+powerupwheel"),
        ("console", "Toggle console", "toggleconsole"),
    ];
    let mut actions: Vec<BindingAction> = rows
        .iter()
        .map(|(id, label, text)| BindingAction {
            id: id.to_string(),
            label: label.to_string(),
            text: text.to_string(),
        })
        .collect();
    actions.push(BindingAction {
        id: "scores".to_string(),
        label: "Show scores".to_string(),
        text: capabilities.score_command.unwrap_or("+scores").to_string(),
    });
    if capabilities.chat {
        actions.push(BindingAction {
            id: "chat".to_string(),
            label: "Chat".to_string(),
            text: "messagemode".to_string(),
        });
        actions.push(BindingAction {
            id: "team-chat".to_string(),
            label: "Team chat".to_string(),
            text: "messagemode2".to_string(),
        });
    }
    if capabilities.offhand_grapple {
        actions.push(BindingAction {
            id: "grapple".to_string(),
            label: "Offhand grapple (hold)".to_string(),
            text: "+grapple".to_string(),
        });
    }
    if capabilities.offhand_grenades {
        actions.push(BindingAction {
            id: "grenade".to_string(),
            label: "Cook / throw offhand grenade".to_string(),
            text: "+grenade".to_string(),
        });
    }
    for item in items {
        let verb = if item.kind == "weapon" { "Select" } else { "Use" };
        actions.push(BindingAction {
            id: format!("item:{}", item.id),
            label: format!("{verb} {}", item.label),
            text: format!("use {}", item.id),
        });
    }
    actions
}

/// Scores action matching: `+scores` or `+showscores`.
pub fn scores_match(text: &str) -> bool {
    text == "+scores" || text == "+showscores"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn capabilities() -> BindingCapabilities {
        BindingCapabilities::default()
    }

    #[test]
    fn base_rows() {
        let actions = shared_binding_actions(CommandDialect::Q3, &[], capabilities());
        assert_eq!(actions.len(), 19);
        assert_eq!(actions[0].id, "forward");
        assert_eq!(actions[4].text, "+moveup");
        assert_eq!(actions[18].id, "scores");
    }

    #[test]
    fn q1_jump_command() {
        let actions = shared_binding_actions(CommandDialect::Q1, &[], capabilities());
        assert_eq!(actions[4].text, "+jump");
        let actions = shared_binding_actions(CommandDialect::Q2, &[], capabilities());
        assert_eq!(actions[4].text, "+moveup");
    }

    #[test]
    fn capabilities_gate_rows() {
        let actions = shared_binding_actions(
            CommandDialect::Q3,
            &[],
            BindingCapabilities {
                chat: true,
                score_command: Some("score"),
                offhand_grapple: true,
                offhand_grenades: false,
            },
        );
        assert_eq!(actions.len(), 22);
        assert!(actions.iter().any(|action| action.id == "chat"));
        assert!(actions.iter().any(|action| action.id == "grapple"));
        assert!(!actions.iter().any(|action| action.id == "grenade"));
        assert_eq!(actions[18].text, "score");
    }

    #[test]
    fn item_rows() {
        let items = [
            BindableItem {
                id: "shotgun",
                label: "Shotgun",
                kind: "weapon",
            },
            BindableItem {
                id: "quad",
                label: "Quad Damage",
                kind: "powerup",
            },
        ];
        let actions = shared_binding_actions(CommandDialect::Q3, &items, capabilities());
        assert_eq!(actions.len(), 21);
        assert_eq!(actions[19].id, "item:shotgun");
        assert_eq!(actions[19].label, "Select Shotgun");
        assert_eq!(actions[19].text, "use shotgun");
        assert_eq!(actions[20].label, "Use Quad Damage");
    }

    #[test]
    fn scores_matching() {
        assert!(scores_match("+scores"));
        assert!(scores_match("+showscores"));
        assert!(!scores_match("+score"));
    }
}

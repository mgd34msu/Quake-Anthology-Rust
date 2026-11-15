
// ---------------------------------------------------------------------------
// Shared binding actions
// ---------------------------------------------------------------------------
//
// Port of `sharedBindingActions` (`ui/settings/action-catalog.ts`) plus
// `canonicalWheelCommand` (`input/bindings.ts`): movement follows the
// dialect, item selection follows the arsenal. Item matches use
// `weapon_binding_item` (content crate) via the callback in the app crate.

use quake_content::weapon_binding_items::{weapon_binding_item, WeaponBindingItem};

/// `canonicalWheelCommand`: `wheel`/`wheel2` map to the canonical wheel
/// names under the same `+`/`-` prefix.
pub fn canonical_wheel_command(text: &str) -> String {
    let command = text.trim().to_lowercase();
    let mut chars = command.chars();
    let Some(prefix) = chars.next() else {
        return text.to_string();
    };
    if prefix != '+' && prefix != '-' {
        return text.to_string();
    }
    let mode = match chars.as_str() {
        "weaponwheel" | "wheel" => Some("weapons"),
        "powerupwheel" | "wheel2" => Some("powerups"),
        _ => None,
    };
    match mode {
        Some("weapons") => format!("{prefix}weaponwheel"),
        Some("powerups") => format!("{prefix}powerupwheel"),
        _ => text.to_string(),
    }
}

/// Binding capabilities.
#[derive(Clone, Debug, PartialEq)]
pub struct BindingCapabilities {
    pub chat: bool,
    pub score_command: Option<String>,
    pub offhand_grapple: bool,
    pub offhand_grenades: bool,
}

/// Binding action.
#[derive(Clone, Debug, PartialEq)]
pub struct BindingAction {
    pub id: String,
    pub label: String,
    pub command: String,
    /// Optional extra matcher for the action (wheel/scores).
    pub wheel_action: bool,
    pub scores: bool,
}

/// `sharedBindingActions`.
pub fn shared_binding_actions(
    dialect: &str,
    items: &[WeaponBindingItem],
    capabilities: &BindingCapabilities,
) -> Vec<BindingAction> {
    let jump = if dialect.starts_with("q1") { "+jump" } else { "+moveup" };
    let rows: Vec<(&str, &str, &str, bool)> = vec![
        ("forward", "Move forward", "+forward", false),
        ("back", "Move back", "+back", false),
        ("left", "Strafe left", "+moveleft", false),
        ("right", "Strafe right", "+moveright", false),
        ("jump", "Jump / swim up", jump, false),
        ("down", "Crouch / swim down", "+movedown", false),
        ("walk", "Walk / run modifier", "+speed", false),
        ("turn-left", "Turn left", "+left", false),
        ("turn-right", "Turn right", "+right", false),
        ("look-up", "Look up", "+lookup", false),
        ("look-down", "Look down", "+lookdown", false),
        ("attack", "Fire primary weapon", "+attack", false),
        ("use", "Use / activate", "+use", false),
        ("next-weapon", "Next weapon", "weapnext", false),
        ("previous-weapon", "Previous weapon", "weapprev", false),
        ("weapon-wheel", "Weapon wheel", "+weaponwheel", true),
        ("powerup-wheel", "Powerup wheel", "+powerupwheel", true),
        ("console", "Toggle console", "toggleconsole", false),
    ];
    let mut actions: Vec<BindingAction> = rows
        .into_iter()
        .map(|(id, label, text, wheel)| BindingAction {
            id: id.to_string(),
            label: label.to_string(),
            command: text.to_string(),
            wheel_action: wheel,
            scores: false,
        })
        .collect();
    actions.push(BindingAction {
        id: "scores".to_string(),
        label: "Show scores".to_string(),
        command: capabilities.score_command.clone().unwrap_or_else(|| "+scores".to_string()),
        wheel_action: false,
        scores: true,
    });
    if capabilities.chat {
        actions.push(BindingAction { id: "chat".into(), label: "Chat".into(), command: "messagemode".into(), wheel_action: false, scores: false });
        actions.push(BindingAction { id: "team-chat".into(), label: "Team chat".into(), command: "messagemode2".into(), wheel_action: false, scores: false });
    }
    if capabilities.offhand_grapple {
        actions.push(BindingAction { id: "grapple".into(), label: "Offhand grapple (hold)".into(), command: "+grapple".into(), wheel_action: false, scores: false });
    }
    if capabilities.offhand_grenades {
        actions.push(BindingAction { id: "grenade".into(), label: "Cook / throw offhand grenade".into(), command: "+grenade".into(), wheel_action: false, scores: false });
    }
    for item in items {
        actions.push(BindingAction {
            id: format!("item:{}", item.id),
            label: format!("{} {}", if item.kind == "weapon" { "Select" } else { "Use" }, item.label),
            command: format!("use {}", item.id),
            wheel_action: false,
            scores: false,
        });
    }
    actions
}

/// Action matcher for command targets (wheels, scores, items).
pub fn action_matches(action: &BindingAction, target_command: &str, items: &[WeaponBindingItem]) -> bool {
    if action.wheel_action {
        return canonical_wheel_command(target_command) == action.command;
    }
    if action.scores {
        return target_command == "+scores" || target_command == "+showscores";
    }
    if action.id.starts_with("item:") {
        return weapon_binding_item(target_command, items).as_deref() == Some(&action.id[5..]);
    }
    target_command == action.command
}

#[cfg(test)]
mod tests_sba {
    use super::*;

    fn caps() -> BindingCapabilities {
        BindingCapabilities {
            chat: false,
            score_command: None,
            offhand_grapple: false,
            offhand_grenades: false,
        }
    }

    #[test]
    fn canonical() {
        assert_eq!(canonical_wheel_command("+wheel"), "+weaponwheel");
        assert_eq!(canonical_wheel_command("-wheel"), "-weaponwheel");
        assert_eq!(canonical_wheel_command("+wheel2"), "+powerupwheel");
        assert_eq!(canonical_wheel_command("impulse"), "impulse");
    }

    #[test]
    fn actions() {
        let actions = shared_binding_actions("q1-netquake", &[], &caps());
        assert!(actions.iter().any(|a| a.id == "jump" && a.command == "+jump"));
        assert!(actions.iter().any(|a| a.id == "scores" && a.command == "+scores"));
        assert!(!actions.iter().any(|a| a.id == "chat"));
        let q3 = shared_binding_actions("q3", &[], &caps());
        assert!(q3.iter().any(|a| a.id == "jump" && a.command == "+moveup"));
    }

    #[test]
    fn capabilities() {
        let mut caps = caps();
        caps.chat = true;
        caps.offhand_grapple = true;
        caps.score_command = Some("score".into());
        let actions = shared_binding_actions("q2-classic", &[], &caps);
        assert!(actions.iter().any(|a| a.id == "chat"));
        assert!(actions.iter().any(|a| a.id == "grapple"));
        assert!(actions.iter().any(|a| a.id == "scores" && a.command == "score"));
        let scores = actions.iter().find(|a| a.scores).unwrap();
        assert!(action_matches(scores, "+scores", &[]));
        assert!(!action_matches(scores, "score", &[]));
    }

    #[test]
    fn items_match() {
        let items = quake_content::weapon_binding_items::base_weapon_binding_items("q1", "", "classic");
        let actions = shared_binding_actions("q1-netquake", &items, &caps());
        let axe = actions.iter().find(|a| a.id == "item:q1:weapon/axe").unwrap();
        assert!(action_matches(axe, "use q1:weapon/axe", &items));
        assert!(!action_matches(axe, "use q1:weapon/shotgun", &items));
    }
}

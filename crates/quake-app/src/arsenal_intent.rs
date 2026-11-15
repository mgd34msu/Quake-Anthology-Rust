// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 arsenal control resolution.
//! Pure core of `resolveQ3ArsenalControls` from
//! `src/app/bootstrap/simulation/arsenal-intent.ts`: native movement
//! fields and explicit selected-arsenal commands meet here.

use quake_content::q3_weapon_items::Q3_WEAPON_ITEMS;

/// Movement command shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MovementCommand {
    pub is_q3: bool,
    pub buttons: i64,
    pub weapon: i64,
}

/// Arsenal state subset.
#[derive(Clone, Debug, PartialEq)]
pub struct ArsenalState {
    pub provider: String,
    pub source_weapon: i64,
    pub is_q3: bool,
}

/// Arsenal intent.
#[derive(Clone, Debug, PartialEq)]
pub struct ArsenalIntent {
    pub provider: String,
    pub weapon: Option<String>,
    pub use_holdable: bool,
}

/// Resolved Q3 arsenal controls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3ArsenalControls {
    pub attack: bool,
    pub use_holdable: bool,
    pub requested_weapon: i64,
}

/// `resolveQ3ArsenalControls`.
pub fn resolve_q3_arsenal_controls(
    arsenal: &ArsenalState,
    intent: Option<&ArsenalIntent>,
    command: &MovementCommand,
    product: &str,
) -> Result<Q3ArsenalControls, String> {
    if !arsenal.is_q3 {
        return Err("Q3 controls require the selected Q3 arsenal".to_string());
    }
    let mut requested_weapon = if command.is_q3 { command.weapon } else { arsenal.source_weapon };
    let use_holdable: bool;
    if let Some(intent) = intent {
        if intent.provider != arsenal.provider {
            return Err("Arsenal command belongs to a different provider".to_string());
        }
        requested_weapon = arsenal.source_weapon;
        if let Some(weapon) = &intent.weapon {
            let item = Q3_WEAPON_ITEMS.iter().find(|entry| entry.item == weapon);
            if let Some(item) = item {
                if product != "baseq3" || item.weapon <= 10 {
                    requested_weapon = item.weapon as i64;
                }
            }
        }
        use_holdable = intent.use_holdable;
    } else {
        use_holdable = command.is_q3 && (command.buttons & 4) != 0;
    }
    Ok(Q3ArsenalControls {
        attack: (command.buttons & 1) != 0,
        use_holdable,
        requested_weapon,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arsenal() -> ArsenalState {
        ArsenalState { provider: "p1".to_string(), source_weapon: 2, is_q3: true }
    }

    fn command() -> MovementCommand {
        MovementCommand { is_q3: true, buttons: 5, weapon: 3 }
    }

    #[test]
    fn native_command_fields_drive_controls() {
        let controls = resolve_q3_arsenal_controls(&arsenal(), None, &command(), "missionpack").unwrap();
        assert!(controls.attack);
        assert!(controls.use_holdable);
        assert_eq!(controls.requested_weapon, 3);
        // non-q3 command falls back to the source weapon
        let fallback = MovementCommand { is_q3: false, buttons: 0, weapon: 9 };
        let controls = resolve_q3_arsenal_controls(&arsenal(), None, &fallback, "missionpack").unwrap();
        assert_eq!(controls.requested_weapon, 2);
        assert!(!controls.attack);
    }

    #[test]
    fn intent_overrides_weapon_and_holdable() {
        let intent = ArsenalIntent { provider: "p1".to_string(), weapon: Some("q3:weapon/railgun".to_string()), use_holdable: false };
        let controls = resolve_q3_arsenal_controls(&arsenal(), Some(&intent), &command(), "missionpack").unwrap();
        assert_eq!(controls.requested_weapon, 7);
        assert!(!controls.use_holdable);
        // provider mismatch
        let bad = ArsenalIntent { provider: "p2".to_string(), weapon: None, use_holdable: true };
        assert_eq!(
            resolve_q3_arsenal_controls(&arsenal(), Some(&bad), &command(), "missionpack").unwrap_err(),
            "Arsenal command belongs to a different provider"
        );
    }

    #[test]
    fn product_gates_mission_weapons() {
        let intent = ArsenalIntent { provider: "p1".to_string(), weapon: Some("q3:weapon/nailgun".to_string()), use_holdable: true };
        // nailgun is weapon 11: outside baseq3, so the request is ignored
        let controls = resolve_q3_arsenal_controls(&arsenal(), Some(&intent), &command(), "baseq3").unwrap();
        assert_eq!(controls.requested_weapon, 2);
        let controls = resolve_q3_arsenal_controls(&arsenal(), Some(&intent), &command(), "missionpack").unwrap();
        assert_eq!(controls.requested_weapon, 11);
        // unknown weapon is no request
        let unknown = ArsenalIntent { provider: "p1".to_string(), weapon: Some("q3:weapon/laser".to_string()), use_holdable: true };
        let controls = resolve_q3_arsenal_controls(&arsenal(), Some(&unknown), &command(), "missionpack").unwrap();
        assert_eq!(controls.requested_weapon, 2);
    }

    #[test]
    fn non_q3_arsenal_rejected() {
        let mut arsenal = arsenal();
        arsenal.is_q3 = false;
        assert_eq!(
            resolve_q3_arsenal_controls(&arsenal, None, &command(), "missionpack").unwrap_err(),
            "Q3 controls require the selected Q3 arsenal"
        );
    }
}

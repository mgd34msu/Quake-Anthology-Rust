// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 map launch policy application.
//! Port of `src/app/bootstrap/q3-map-command.ts` (`applyQ3MapLaunch` and
//! the policy gate in `q3MapLaunch`).

use quake_core::q3_product_policy::{q3_product_map_commands, Q3ProductPolicy};

/// `Q3MapLaunch` from `q3-map-command.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3MapLaunch {
    pub game_type: i32,
    pub kill_bots: bool,
    pub single_player: bool,
    pub max_clients: Option<i32>,
    pub cvars: Vec<(String, String)>,
}

/// `q3MapLaunch`: spdevmap follows the single-player branch.
pub fn q3_map_launch(
    policy: Q3ProductPolicy,
    command: &str,
    current_game_type: i32,
) -> Result<Q3MapLaunch, String> {
    q3_map_command_allowed(policy, command)?;
    let single_player = command.starts_with("sp");
    let game_type = if single_player {
        2
    } else if current_game_type == 2 {
        0
    } else {
        current_game_type
    };
    let mut cvars = vec![
        ("g_gametype".to_string(), game_type.to_string()),
        (
            "sv_cheats".to_string(),
            if command == "devmap" {
                "1".to_string()
            } else {
                "0".to_string()
            },
        ),
    ];
    if single_player {
        cvars.push(("g_doWarmup".to_string(), "0".to_string()));
        cvars.push(("sv_maxclients".to_string(), "8".to_string()));
    }
    Ok(Q3MapLaunch {
        game_type,
        kill_bots: single_player || command == "devmap",
        single_player,
        max_clients: if single_player { Some(8) } else { None },
        cvars,
    })
}

/// `q3MapLaunch` policy gate: the command must be allowed for the product.
pub fn q3_map_command_allowed(policy: Q3ProductPolicy, command: &str) -> Result<(), String> {
    if !q3_product_map_commands(policy).contains(&command) {
        return Err(format!("Unknown Q3 map command: {command}"));
    }
    Ok(())
}

/// `applyQ3MapLaunch` phase filtering: which settings a phase applies.
pub fn launch_phase_settings<'a>(
    launch_cvars: &'a [(String, String)],
    phase: &str,
) -> Vec<&'a (String, String)> {
    launch_cvars
        .iter()
        .filter(|(name, _)| match phase {
            "finish" => name == "sv_cheats",
            "spawn" => name != "sv_cheats",
            _ => true,
        })
        .collect()
}

/// Whether a phase applies latched cvars first ("all" and "spawn").
pub fn phase_applies_latched(phase: &str) -> bool {
    phase != "finish"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch() -> Vec<(String, String)> {
        vec![
            ("g_gametype".to_string(), "2".to_string()),
            ("sv_cheats".to_string(), "0".to_string()),
            ("g_doWarmup".to_string(), "0".to_string()),
            ("sv_maxclients".to_string(), "8".to_string()),
        ]
    }

    #[test]
    fn policy_gate() {
        assert!(q3_map_command_allowed(Q3ProductPolicy::Retail, "devmap").is_ok());
        assert!(q3_map_command_allowed(Q3ProductPolicy::Retail, "nonsense").is_err());
    }

    #[test]
    fn single_player_and_devmap_branches() {
        let sp = q3_map_launch(Q3ProductPolicy::Retail, "spdevmap", 0).unwrap();
        assert_eq!(sp.game_type, 2);
        assert!(sp.single_player && sp.kill_bots);
        assert_eq!(sp.max_clients, Some(8));
        assert_eq!(sp.cvars.len(), 4);
        let dm = q3_map_launch(Q3ProductPolicy::Retail, "devmap", 2).unwrap();
        assert_eq!(dm.game_type, 0);
        assert!(!dm.single_player && dm.kill_bots);
        assert_eq!(dm.cvars[1].1, "1");
        assert!(q3_map_launch(Q3ProductPolicy::Retail, "nonsense", 0).is_err());
    }

    #[test]
    fn finish_phase_only_applies_cheats() {
        let cvars = launch();
        let settings = launch_phase_settings(&cvars, "finish");
        assert_eq!(settings.len(), 1);
        assert_eq!(settings[0].0, "sv_cheats");
    }

    #[test]
    fn spawn_phase_skips_cheats() {
        let cvars = launch();
        let settings = launch_phase_settings(&cvars, "spawn");
        assert_eq!(settings.len(), 3);
        assert!(settings.iter().all(|(name, _)| name != "sv_cheats"));
    }

    #[test]
    fn all_phase_applies_everything() {
        let cvars = launch();
        let settings = launch_phase_settings(&cvars, "all");
        assert_eq!(settings.len(), 4);
    }

    #[test]
    fn latched_phases() {
        assert!(phase_applies_latched("all"));
        assert!(phase_applies_latched("spawn"));
        assert!(!phase_applies_latched("finish"));
    }
}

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

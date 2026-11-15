// SPDX-License-Identifier: GPL-2.0-or-later
//! Player simulation hosts.
//! NEEDS-LIB-REGISTRATION: pub mod sim_host_player; in crates/quake-app/src/lib.rs
//!
//! Ports the live registration/host/dispatch layer for the player
//! simulation hosts that had no Rust counterpart under
//! `src/app/bootstrap/simulation/`:
//! - `player-jump.ts` (`movementJumped`, `publishQ3CharacterMovementEvent`)
//! - `provider-frames.ts` (`providerFrame`)
//! - `quakec-character-animation.ts` (`quakeCCharacterAnimation`)
//! - `quakec-map.ts` (`quakeCMapEntities`)
//!
//! Jump acknowledgement and provider-frame projection are already
//! ported kernels (`quake-movement` and `quake-contracts`); this
//! module registers them as the application host half and owns
//! the QuakeC animation clip selection and the map spawn-role
//! projection, both pure over existing content kernels.

use quake_contracts::movement::{ActorAnimationState, AnimationState};
use quake_contracts::movement::{MovementResult, MovementState};
use quake_contracts::protocol::UserCommand;
use quake_contracts::scene_trace::TraceHit;
use quake_contracts::time::{ClockProfile, FrameContext};

// ---------------------------------------------------------------------------
// player-jump.ts
// ---------------------------------------------------------------------------
//
// `quake-movement::movement_jumped` already ports the full
// predicate set to `quake-contracts` types. These host wrappers
// register the app-level entry points so `SimulationRuntime`
// dispatches through this module.

/// `movementJumped` in `player-jump.ts`: source jump
/// acknowledgements, not a held jump button or an arbitrary upward
/// impulse.
pub fn movement_jumped_host(
    before: &MovementState,
    ground: &TraceHit,
    command: &UserCommand,
    result: &MovementResult,
) -> bool {
    quake_movement::movement_jumped::movement_jumped(before, ground, command, result)
}

/// `publishQ3CharacterMovementEvent` in `player-jump.ts`: native
/// Q3 cgame owns jump voice only for a Q3 character; foreign
/// characters use their shared source cue.
pub fn publish_q3_character_movement_event_host(character_family: &str, event: i32) -> bool {
    quake_movement::movement_jumped::publish_q3_character_movement_event(character_family, event)
}

// ---------------------------------------------------------------------------
// provider-frames.ts
// ---------------------------------------------------------------------------
//
// `quake-contracts::provider_frame::provider_frame` already ports
// `providerFrame`. This host wrapper registers the app-level
// entry point.

/// `providerFrame` in `provider-frames.ts`: projects the active
/// shared-world interval into a source callback's clock.
pub fn provider_frame_host(
    frame: &FrameContext,
    world_profile: &ClockProfile,
    provider_profile: &ClockProfile,
) -> FrameContext {
    quake_contracts::provider_frame::provider_frame(frame, world_profile, provider_profile)
}

// ---------------------------------------------------------------------------
// quakec-character-animation.ts
// ---------------------------------------------------------------------------

/// Source reaction selecting a visual clip
/// (`QuakeCCharacterReaction`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuakeCCharacterReaction {
    Attack,
    Pain,
    Death,
    Alive,
}

/// `quakeCCharacterAnimation` in `quakec-character-animation.ts`:
/// source events select visual clips only; no damage, sound or
/// life callback is owned here.
pub fn quake_c_character_animation(
    animation: &ActorAnimationState,
    reaction: QuakeCCharacterReaction,
    ducked: bool,
) -> ActorAnimationState {
    let AnimationState::Q2 {
        frame,
        end_frame,
        priority,
        duck,
        run,
    } = &animation.state
    else {
        return animation.clone();
    };
    match reaction {
        QuakeCCharacterReaction::Alive => {
            if *priority != 5 {
                return animation.clone();
            }
            ActorAnimationState {
                provider: animation.provider.clone(),
                state: AnimationState::Q2 {
                    frame: 0,
                    end_frame: 39,
                    priority: 0,
                    duck: false,
                    run: false,
                },
            }
        }
        _ => {
            if *priority == 5 || (reaction == QuakeCCharacterReaction::Pain && *priority >= 3) {
                return animation.clone();
            }
            let (first, last) = match reaction {
                QuakeCCharacterReaction::Attack => {
                    quake_content::q2_presentation_far::attack_frames(ducked, 1)
                }
                QuakeCCharacterReaction::Pain => {
                    quake_content::q2_view::q2_pain_animation_frames(ducked, 1)
                }
                QuakeCCharacterReaction::Death => {
                    quake_content::q2_view::q2_death_animation_frames(ducked, 1)
                }
                QuakeCCharacterReaction::Alive => unreachable!(),
            };
            let react_priority = match reaction {
                QuakeCCharacterReaction::Death => 5,
                QuakeCCharacterReaction::Pain => 3,
                _ => 4,
            };
            ActorAnimationState {
                provider: animation.provider.clone(),
                state: AnimationState::Q2 {
                    frame: first,
                    end_frame: last,
                    priority: react_priority,
                    duck: ducked,
                    run: *run,
                },
            }
        }
    }
}

// ---------------------------------------------------------------------------
// quakec-map.ts
// ---------------------------------------------------------------------------

/// QuakeC map spawn modes (`quakeCMapEntities` `mode` argument).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuakeCMapMode {
    Singleplayer,
    Coop,
    Deathmatch,
}

/// Spawn-classname candidate rows, in TS order.
pub const QUAKEC_MAP_CANDIDATES: [&str; 7] = [
    "info_player_start",
    "info_player_coop",
    "info_player_deathmatch",
    "team_CTF_redplayer",
    "team_CTF_blueplayer",
    "team_CTF_redspawn",
    "team_CTF_bluespawn",
];

fn quake_c_map_wanted(mode: QuakeCMapMode) -> &'static str {
    if mode == QuakeCMapMode::Deathmatch {
        "info_player_deathmatch"
    } else {
        "info_player_start"
    }
}

fn quote_entity_field(value: &str) -> Result<String, String> {
    if value.contains('"') || value.contains('\0') {
        return Err("QuakeC entity field cannot be quoted".to_string());
    }
    Ok(format!("\"{value}\""))
}

/// `quakeCMapEntities` in `quakec-map.ts`: keeps authored module
/// fields; only adds an equivalent missing player-start role.
///
/// `is_bsp` selects the `world.kind === "q1-bsp"` fast path (the
/// entity lump is returned untouched). Otherwise the Q1 entity
/// lump is parsed with `quake-formats`, missing `info_player_start`
/// (or `info_player_deathmatch` in deathmatch) roles are cloned
/// from the candidate classnames, and every entity is serialized
/// back in canonical `{\n"key" "value"\n}\n` form.
pub fn quake_c_map_entities(
    world_entities: &str,
    is_bsp: bool,
    mode: QuakeCMapMode,
) -> Result<String, String> {
    if is_bsp {
        return Ok(world_entities.to_string());
    }
    let mut entities =
        quake_formats::entities::parse_q1_entities(world_entities).map_err(|error| error)?;
    let wanted = quake_c_map_wanted(mode);
    let has_wanted = entities.iter().any(|entity| {
        quake_formats::entities::q1_entity_value(entity, "classname") == Some(wanted)
    });
    if !has_wanted {
        let candidates: Vec<&str> = match mode {
            QuakeCMapMode::Deathmatch => vec![
                "info_player_start",
                "info_player_coop",
                "team_CTF_redplayer",
                "team_CTF_blueplayer",
                "team_CTF_redspawn",
                "team_CTF_bluespawn",
            ],
            _ => vec![
                "info_player_deathmatch",
                "team_CTF_redplayer",
                "team_CTF_blueplayer",
            ],
        };
        let originals = entities.clone();
        for entity in &originals {
            let classname =
                quake_formats::entities::q1_entity_value(entity, "classname").unwrap_or("");
            if !candidates.iter().any(|candidate| *candidate == classname) {
                continue;
            }
            let mut replacement = entity.clone();
            for property in &mut replacement.properties {
                if property.key == "classname" {
                    property.value = wanted.to_string();
                }
            }
            entities.push(replacement);
        }
    }
    let mut output = String::new();
    for entity in &entities {
        output.push_str("{\n");
        for property in &entity.properties {
            output.push_str(&quote_entity_field(&property.key)?);
            output.push(' ');
            output.push_str(&quote_entity_field(&property.value)?);
            output.push('\n');
        }
        output.push_str("}\n");
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::math::Vec3 as V3;
    use quake_contracts::movement::QwMovementState;
    use quake_contracts::protocol::QwUserCommand;
    use quake_contracts::time::{FramePhase, SourceTime};

    #[test]
    fn jump_host_delegates_to_kernel() {
        let before = MovementState::Q1Quakeworld(QwMovementState {
            origin: V3::default(),
            velocity: V3::default(),
            angles: V3::default(),
            old_buttons: 0,
            water_jump_time_seconds: 0.0,
            dead: false,
            spectator: 0,
            ground: TraceHit::World { model: 0 },
        });
        let command = UserCommand::Q1Quakeworld(QwUserCommand {
            milliseconds: 0.0,
            angles: V3::default(),
            forward_move: 0.0,
            side_move: 0.0,
            up_move: 0.0,
            buttons: 0.0,
            impulse: 0.0,
        });
        // A non-active result acknowledges nothing.
        let owner = quake_contracts::identity::create_identity_owner("jump-test");
        let result =
            MovementResult::Q1Netquake(quake_contracts::movement::MovementOutcome::ActorRemoved {
                actor: owner.actor(1, 1),
                command_sequence: 1,
                effects: Vec::new(),
            });
        assert!(!movement_jumped_host(
            &before,
            &TraceHit::World { model: 0 },
            &command,
            &result
        ));
        assert!(publish_q3_character_movement_event_host("q3", 14));
        assert!(!publish_q3_character_movement_event_host("q1", 14));
        assert!(publish_q3_character_movement_event_host("q1", 30));
    }

    #[test]
    fn provider_frame_host_projects_clocks() {
        let frame = FrameContext {
            frame: 7,
            time: SourceTime::seconds(1.5),
            elapsed: SourceTime::seconds(0.1),
            phase: FramePhase::FrameEntry,
        };
        let projected = provider_frame_host(
            &frame,
            &ClockProfile::Q1Netquake {
                minimum_frame_seconds: 0.001,
                maximum_frame_seconds: 0.1,
                fixed_frame_seconds: None,
            },
            &ClockProfile::Q3 {
                server_frame_milliseconds: 50,
                fixed_movement_milliseconds: None,
                maximum_command_milliseconds: 200,
            },
        );
        // TS: world starts interval (q1) => start=1500, provider ends (q3) => start+elapsed=1600
        assert_eq!(projected.time, SourceTime::milliseconds(1600.0));
        assert_eq!(projected.elapsed, SourceTime::milliseconds(100.0));
        assert_eq!(projected.frame, 7);
    }

    fn q2_animation(frame: i32, priority: i32) -> ActorAnimationState {
        ActorAnimationState {
            provider: "q2:base".to_string(),
            state: AnimationState::Q2 {
                frame,
                end_frame: 60,
                priority,
                duck: false,
                run: true,
            },
        }
    }

    #[test]
    fn character_animation_clips() {
        let attack = quake_c_character_animation(
            &q2_animation(10, 0),
            QuakeCCharacterReaction::Attack,
            false,
        );
        assert_eq!(
            attack.state,
            AnimationState::Q2 {
                frame: 45,
                end_frame: 53,
                priority: 4,
                duck: false,
                run: true,
            }
        );
        let pain =
            quake_c_character_animation(&q2_animation(10, 0), QuakeCCharacterReaction::Pain, true);
        assert_eq!(
            pain.state,
            AnimationState::Q2 {
                frame: 168,
                end_frame: 172,
                priority: 3,
                duck: true,
                run: true,
            }
        );
        // Death clip outranks pain; a pain at priority 3 is kept.
        let death = quake_c_character_animation(
            &q2_animation(10, 3),
            QuakeCCharacterReaction::Death,
            false,
        );
        assert_eq!(
            death.state,
            AnimationState::Q2 {
                frame: 183,
                end_frame: 189,
                priority: 5,
                duck: false,
                run: true,
            }
        );
        let blocked =
            quake_c_character_animation(&q2_animation(10, 3), QuakeCCharacterReaction::Pain, false);
        assert_eq!(
            blocked.state,
            AnimationState::Q2 {
                frame: 10,
                end_frame: 60,
                priority: 3,
                duck: false,
                run: true,
            }
        );
        let alive =
            quake_c_character_animation(&q2_animation(10, 5), QuakeCCharacterReaction::Alive, true);
        assert_eq!(
            alive.state,
            AnimationState::Q2 {
                frame: 0,
                end_frame: 39,
                priority: 0,
                duck: false,
                run: false,
            }
        );
    }

    #[test]
    fn map_entities_add_spawn_role() {
        let lump = "{\n\"classname\" \"info_player_deathmatch\"\n\"origin\" \"0 0 0\"\n}\n";
        let out = quake_c_map_entities(lump, false, QuakeCMapMode::Singleplayer).unwrap();
        assert!(out.contains("\"classname\" \"info_player_start\""));
        assert!(out.contains("\"classname\" \"info_player_deathmatch\""));
        // BSP fast path returns the lump untouched.
        assert_eq!(
            quake_c_map_entities(lump, true, QuakeCMapMode::Deathmatch).unwrap(),
            lump
        );
        // Deathmatch with an authored start clones it in place.
        let start = "{\n\"classname\" \"info_player_start\"\n}\n";
        let out = quake_c_map_entities(start, false, QuakeCMapMode::Deathmatch).unwrap();
        assert!(out.contains("\"classname\" \"info_player_deathmatch\""));
        // Coop wants the plain start role.
        let coop = quake_c_map_entities(
            "{\n\"classname\" \"worldspawn\"\n}\n",
            false,
            QuakeCMapMode::Coop,
        )
        .unwrap();
        assert!(!coop.contains("info_player_start"));
    }
}

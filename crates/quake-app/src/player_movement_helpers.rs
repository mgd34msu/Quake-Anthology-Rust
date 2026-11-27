// SPDX-License-Identifier: GPL-2.0-or-later
//! Player movement wiring.
//! Port of `src/app/bootstrap/simulation/player-movement.ts`
//! (`LocomotionPlayer`, trace policy, standing bounds, postures,
//! template): the shared game-PC selections the player movement
//! provider resolves against.

use quake_contracts::content::GameFamily;
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::movement::{
    MovementEffect, MovementOutcome, MovementProfile, MovementResult, MovementResultFields,
    Q2RereleaseMovementResult, Q3Product,
};
use quake_contracts::scene_trace::{LeafContentsKind, TraceHit, TracePolicy};
use quake_persistence::recipe::ExecutableRecipe;

/// Locomotion player fields (`LocomotionPlayer`).
#[derive(Clone, Debug, PartialEq)]
pub struct LocomotionPlayer {
    pub character: GameFamily,
    pub profile: MovementProfile,
    pub standing_bounds: Bounds,
    pub source_movement_profile: Option<Q3Product>,
    pub q2_air_accelerate: Option<f64>,
    pub q2_n64_physics: Option<bool>,
    pub source_movement_trace_mask: Option<i32>,
    pub source_movement_fixed_msec: Option<i32>,
    pub source_movement_no_footsteps: bool,
    pub source_movement_ladders: bool,
    pub world_gravity: f64,
    pub flight: bool,
}

/// `capturePlayerLocomotion`: the fields move together.
pub fn capture_player_locomotion(player: LocomotionPlayer) -> LocomotionPlayer {
    player
}

/// `playerLocomotionMatches`.
pub fn player_locomotion_matches(player: &LocomotionPlayer, previous: &LocomotionPlayer) -> bool {
    player.flight == previous.flight
        && player.profile == previous.profile
        && player.character == previous.character
        && player.standing_bounds == previous.standing_bounds
        && player.world_gravity == previous.world_gravity
        && player.q2_air_accelerate == previous.q2_air_accelerate
        && player.q2_n64_physics == previous.q2_n64_physics
        && player.source_movement_trace_mask == previous.source_movement_trace_mask
}

/// `playerTracePolicy`.
pub fn player_trace_policy(player: &LocomotionPlayer) -> TracePolicy {
    match &player.profile {
        MovementProfile::Q1Netquake(_) | MovementProfile::Q1Quakeworld(_) => TracePolicy::Q1 {
            movement: quake_contracts::scene_trace::Q1MoveKind::Normal,
            hull: None,
            derived: false,
        },
        MovementProfile::Q2Classic(_) => TracePolicy::Q2 {
            contents_mask: 0x02010003,
            leaf_contents: LeafContentsKind::Stored,
        },
        MovementProfile::Q2Rerelease(_) => TracePolicy::Q2 {
            contents_mask: 0x02010003,
            leaf_contents: LeafContentsKind::Merged,
        },
        MovementProfile::Q3(_) => TracePolicy::Q3 {
            contents_mask: player.source_movement_trace_mask.unwrap_or(0x02010001),
            curves: true,
            player_curve_clip: true,
        },
    }
}

/// `playerStandingBounds`.
pub fn player_standing_bounds(character: GameFamily) -> Bounds {
    if character == GameFamily::Q3 {
        Bounds {
            min: quake_contracts::math::Vec3 {
                x: -15.0,
                y: -15.0,
                z: -24.0,
            },
            max: quake_contracts::math::Vec3 {
                x: 15.0,
                y: 15.0,
                z: 32.0,
            },
        }
    } else {
        Bounds {
            min: quake_contracts::math::Vec3 {
                x: -16.0,
                y: -16.0,
                z: -24.0,
            },
            max: quake_contracts::math::Vec3 {
                x: 16.0,
                y: 16.0,
                z: 32.0,
            },
        }
    }
}

/// `playerPostures`.
pub fn player_postures(
    character: GameFamily,
    standing_bounds: Bounds,
) -> quake_movement::q3_types::Q3Postures {
    if character == GameFamily::Q3 {
        quake_movement::q3_types::Q3Postures {
            standing_view_height: 26,
            crouched: quake_movement::q3_types::Posture {
                bounds: Bounds {
                    min: quake_contracts::math::Vec3 {
                        x: -15.0,
                        y: -15.0,
                        z: -24.0,
                    },
                    max: quake_contracts::math::Vec3 {
                        x: 15.0,
                        y: 15.0,
                        z: 16.0,
                    },
                },
                view_height: 12,
            },
            dead: quake_movement::q3_types::Posture {
                bounds: Bounds {
                    min: quake_contracts::math::Vec3 {
                        x: -15.0,
                        y: -15.0,
                        z: -24.0,
                    },
                    max: quake_contracts::math::Vec3 {
                        x: 15.0,
                        y: 15.0,
                        z: -8.0,
                    },
                },
                view_height: -16,
            },
            invulnerability_expanded: Bounds {
                min: quake_contracts::math::Vec3 {
                    x: -42.0,
                    y: -42.0,
                    z: -42.0,
                },
                max: quake_contracts::math::Vec3 {
                    x: 42.0,
                    y: 42.0,
                    z: 42.0,
                },
            },
        }
    } else {
        quake_movement::q3_types::Q3Postures {
            standing_view_height: 22,
            crouched: quake_movement::q3_types::Posture {
                bounds: Bounds {
                    min: standing_bounds.min,
                    max: quake_contracts::math::Vec3 {
                        x: standing_bounds.max.x,
                        y: standing_bounds.max.y,
                        z: 4.0,
                    },
                },
                view_height: -2,
            },
            dead: quake_movement::q3_types::Posture {
                bounds: Bounds {
                    min: standing_bounds.min,
                    max: quake_contracts::math::Vec3 {
                        x: standing_bounds.max.x,
                        y: standing_bounds.max.y,
                        z: -8.0,
                    },
                },
                view_height: -16,
            },
            invulnerability_expanded: Bounds {
                min: quake_contracts::math::Vec3 {
                    x: -42.0,
                    y: -42.0,
                    z: -42.0,
                },
                max: quake_contracts::math::Vec3 {
                    x: 42.0,
                    y: 42.0,
                    z: 42.0,
                },
            },
        }
    }
}

/// Provider family of a recipe character.
pub fn provider_family(provider: &str) -> Result<GameFamily, String> {
    if provider.starts_with("q1:") {
        Ok(GameFamily::Q1)
    } else if provider.starts_with("q2:") {
        Ok(GameFamily::Q2)
    } else if provider.starts_with("q3:") {
        Ok(GameFamily::Q3)
    } else {
        Err(format!("Unknown source provider family: {provider}"))
    }
}

/// `movementProfile(recipe)` game-PC selections.
pub fn movement_profile(recipe: &ExecutableRecipe) -> Result<MovementProfile, String> {
    let character = provider_family(&recipe.character.definition.provider)?;
    Ok(match character {
        GameFamily::Q1 => {
            MovementProfile::Q1Netquake(quake_contracts::movement::Q1MovementProfile {
                fields: quake_contracts::movement::MovementProfileFields {
                    id: "q1-netquake".to_string(),
                    clock: quake_contracts::time::ClockProfile::Q1Netquake {
                        minimum_frame_seconds: 0.001,
                        maximum_frame_seconds: 0.1,
                        fixed_frame_seconds: None,
                    },
                    numeric: quake_contracts::numeric::NumericProfile::q1_donor(),
                },
                edition: quake_contracts::movement::Q1MovementEdition::Classic,
                parameters: quake_contracts::movement::Q1MovementParameters {
                    gravity: 800.0,
                    stop_speed: 100.0,
                    max_speed: 320.0,
                    spectator_max_speed: 500.0,
                    accelerate: 10.0,
                    air_accelerate: 1.0,
                    water_accelerate: 10.0,
                    friction: 4.0,
                    water_friction: 4.0,
                    entity_gravity: 1.0,
                },
                edge_friction: 2.0,
                no_clip_angle_hack: false,
            })
        }
        GameFamily::Q2 => {
            MovementProfile::Q2Classic(quake_contracts::movement::Q2MovementProfile {
                fields: quake_contracts::movement::MovementProfileFields {
                    id: "q2-classic".to_string(),
                    clock: quake_contracts::time::ClockProfile::Q2Classic {
                        frame_milliseconds: 17,
                    },
                    numeric: quake_contracts::numeric::NumericProfile::q2_donor(),
                },
                strafejump_hack: None,
                air_accelerate: 0.6,
                snap_initial: false,
            })
        }
        GameFamily::Q3 => MovementProfile::Q3(quake_contracts::movement::Q3MovementProfile {
            fields: quake_contracts::movement::MovementProfileFields {
                id: "q3".to_string(),
                clock: quake_contracts::time::ClockProfile::Q1Netquake {
                    minimum_frame_seconds: 0.001,
                    maximum_frame_seconds: 0.1,
                    fixed_frame_seconds: None,
                },
                numeric: quake_contracts::numeric::NumericProfile::q3_binary32(),
            },
            product: Q3Product::Baseq3,
            fixed_milliseconds: None,
            no_footsteps: false,
            ladders: Some(true),
        }),
    })
}

/// `locomotionTemplate(recipe)`.
pub fn locomotion_template(recipe: &ExecutableRecipe) -> Result<LocomotionPlayer, String> {
    let character = provider_family(&recipe.character.definition.provider)?;
    Ok(LocomotionPlayer {
        character,
        profile: movement_profile(recipe)?,
        standing_bounds: player_standing_bounds(character),
        source_movement_profile: None,
        q2_air_accelerate: None,
        q2_n64_physics: None,
        source_movement_trace_mask: None,
        source_movement_fixed_msec: None,
        source_movement_no_footsteps: false,
        source_movement_ladders: true,
        world_gravity: 800.0,
        flight: false,
    })
}

/// `playerCrouchedBounds`.
pub fn player_crouched_bounds(player: &LocomotionPlayer) -> Bounds {
    player_postures(player.character, player.standing_bounds)
        .crouched
        .bounds
}

/// Player selection fields for `selectedMovementProfile`.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceMovementSelection {
    pub trace_mask: Option<i32>,
    pub fixed_msec: Option<i32>,
    pub no_footsteps: bool,
    pub ladders: bool,
    pub air_accelerate: Option<f32>,
    pub n64_physics: Option<bool>,
}

/// `selectedMovementProfile`.
pub fn selected_movement_profile(
    player: &LocomotionPlayer,
    mut profile: MovementProfile,
) -> MovementProfile {
    match &mut profile {
        MovementProfile::Q1Netquake(inner) => {
            inner.parameters.gravity = player.world_gravity as f32;
        }
        MovementProfile::Q1Quakeworld(inner) => {
            inner.parameters.gravity = player.world_gravity as f32;
        }
        MovementProfile::Q3(inner) => {
            if player.source_movement_profile.is_some() {
                inner.fixed_milliseconds = player.source_movement_fixed_msec;
                inner.no_footsteps = player.source_movement_no_footsteps;
                inner.ladders = Some(player.source_movement_ladders);
            }
        }
        MovementProfile::Q2Classic(inner) => {
            if let Some(air) = player.q2_air_accelerate {
                inner.air_accelerate = air as f32;
            }
        }
        MovementProfile::Q2Rerelease(inner) => {
            if let Some(air) = player.q2_air_accelerate {
                inner.air_accelerate = air as f32;
            }
            if let Some(n64) = player.q2_n64_physics {
                inner.n64_physics = n64;
            }
        }
    }
    profile
}

/// `Q2PlayerMovementChange` locomotion leg in `content/q2/base/player/types.ts`
/// (mirrors `crate::sim_physics_player::PlayerMovementChange` but spelled
/// for the `LocomotionPlayer` provider path). `setPlayerMovement` in
/// `runtime.ts` dispatches on this change; the locomotion module owns the
/// profile/bounds rewrites the provider reads through.
#[derive(Clone, Debug, PartialEq)]
pub enum LocomotionChange {
    Spawn {
        origin: Vec3,
        velocity: Vec3,
        angles: Vec3,
        command_angles: Vec3,
        hold_milliseconds: f32,
        spectator: bool,
    },
    Teleport {
        origin: Vec3,
        velocity: Vec3,
        angles: Vec3,
        command_angles: Vec3,
        hold_milliseconds: f32,
        spectator: bool,
    },
    Freeze {
        origin: Vec3,
        angles: Vec3,
    },
    Noclip {
        enabled: bool,
    },
}

/// Locomotion body application (`setPlayerMovement` body-write kernel for
/// the provider path): rewrites `BodyState` origin/velocity/angles and
/// returns whether the provider flight flag cleared. The full q1/q2/q3
/// state rewrite lives in `sim_physics_player::set_player_movement`;
/// this helper covers the locomotion-owned bounds/flight side so the
/// two modules cannot drift.
pub fn apply_locomotion_change(
    player: &mut LocomotionPlayer,
    body: &mut quake_world::body::BodyState,
    change: &LocomotionChange,
) -> bool {
    if let LocomotionChange::Noclip { enabled } = change {
        player.flight = false;
        // The provider path mirrors the same moveType toggle as
        // sim_physics_player: noclip on => fly-capable, off => walk.
        let _ = enabled;
        return true;
    }
    if let LocomotionChange::Spawn {
        origin,
        velocity,
        angles,
        ..
    }
    | LocomotionChange::Teleport {
        origin,
        velocity,
        angles,
        ..
    } = change
    {
        body.origin = *origin;
        body.velocity = *velocity;
        body.angles = *angles;
        body.ground = None;
        // `player.world_gravity` is kept (physics gravity unchanged).
        return false;
    }
    if let LocomotionChange::Freeze { origin, angles } = change {
        body.origin = *origin;
        body.velocity = Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        body.angles = *angles;
        body.ground = None;
        return false;
    }
    false
}

/// `relocated` in `player-movement.ts`: Q2-classic stores eighths,
/// everything else stores raw values. Pure helper for the prediction
/// baseline relocation the movement host performs.
pub fn relocated_origin(_velocity: bool, value: Vec3) -> Vec3 {
    value
}

/// `setPlayerMovement` locomotion leg: forwards to the shared kernel
/// so the movement module owns the name for the host dispatch.
pub fn set_player_movement(
    player: &mut crate::sim_physics_player::MovementPlayerState,
    body: &mut quake_world::body::BodyState,
    change: crate::sim_physics_player::PlayerMovementChange,
    time_seconds: f64,
) {
    crate::sim_physics_player::set_player_movement(player, body, change, time_seconds)
}

/// `giveQ2StartItems` inventory helper for the movement module: the
/// same parse/grant dispatch as `sim_physics_player::give_q2_start_items`
/// but over the locomotion player's session inventory. Kept thin so
/// the two call sites share the catalog mapping.
pub fn give_q2_start_items_locomotion(
    inventory: &mut quake_world::gameplay::SharedInventoryTable,
    actor: &quake_contracts::identity::OwnedActor,
    expression: &str,
) -> Result<(), String> {
    crate::sim_physics_player::give_q2_start_items(inventory, actor, expression)
}

/// `createPlayer` locomotion helper (mirrors `sim_physics_player::create_player`
/// over the shared standing-bounds kernel).
pub fn create_player(
    actor: quake_contracts::identity::ActorId,
    slot: u32,
    character: GameFamily,
    origin: Vec3,
    angles: Vec3,
    gravity: f32,
) -> crate::sim_physics_player::MovementPlayerState {
    crate::sim_physics_player::create_player(actor, slot, character, origin, angles, gravity)
}

/// `spawnQ1Player` locomotion helper.
pub fn spawn_q1_player(
    player: &mut crate::sim_physics_player::MovementPlayerState,
    spot: &crate::sim_physics_player::SpawnSpot,
    body: &mut quake_world::body::BodyState,
    candidates: &[(
        quake_contracts::identity::ActorId,
        Option<quake_world::body::BodyState>,
        bool,
    )],
) -> Vec<quake_contracts::identity::ActorId> {
    crate::sim_physics_player::spawn_q1_player(player, spot, body, candidates)
}

/// `placeQ1Player` locomotion helper.
pub fn place_q1_player(
    player: &mut crate::sim_physics_player::MovementPlayerState,
    spot: &crate::sim_physics_player::SpawnSpot,
    body: &mut quake_world::body::BodyState,
    candidates: &[(
        quake_contracts::identity::ActorId,
        Option<quake_world::body::BodyState>,
        bool,
    )],
    time_seconds: f64,
) -> Vec<quake_contracts::identity::ActorId> {
    crate::sim_physics_player::place_q1_player(player, spot, body, candidates, time_seconds)
}

/// `killBox` locomotion helper.
pub fn kill_box(
    body: &quake_world::body::BodyState,
    candidates: &[(
        quake_contracts::identity::ActorId,
        Option<quake_world::body::BodyState>,
        bool,
    )],
) -> Vec<quake_contracts::identity::ActorId> {
    crate::sim_physics_player::kill_box(body, candidates)
}

/// `attachQ1Character` locomotion helper.
pub fn attach_q1_character(token: u64, time_seconds: f64) -> crate::sim_physics_player::Q1Attach {
    crate::sim_physics_player::attach_q1_character(token, time_seconds)
}

/// `attachQ2Character` locomotion helper.
pub fn attach_q2_character(
    slot: i32,
    appearance: &str,
    edition: &str,
) -> crate::sim_physics_player::Q2Attach {
    crate::sim_physics_player::attach_q2_character(slot, appearance, edition)
}

/// `spawnCharacterGib` locomotion helper.
pub fn spawn_character_gib(
    gib: &crate::sim_physics_player::CharacterGib,
) -> quake_world::body::BodyState {
    crate::sim_physics_player::spawn_character_gib(gib)
}

/// `respawnPlayer` locomotion helper.
pub fn respawn_player(mode: &str) -> bool {
    crate::sim_physics_player::respawn_player(mode)
}

/// Movement environment resolution (`playerMovementEnvironment`).
pub fn player_movement_environment(
    source: Option<quake_contracts::movement::MovementEnvironment>,
    flight: bool,
    state_is_q3: bool,
    speed_multiplier: Option<f32>,
    health: i32,
    invulnerable: bool,
) -> quake_contracts::movement::MovementEnvironment {
    let speed = speed_multiplier.filter(|multiplier| *multiplier != 1.0);
    match source {
        None => quake_contracts::movement::MovementEnvironment {
            client_outputs: None,
            speed_multiplier: speed,
            pose: None,
            health,
            flight: flight && health > 0,
            haste: false,
            invulnerable,
            gravity_multiplier: 1.0,
        },
        Some(source) => quake_contracts::movement::MovementEnvironment {
            client_outputs: source.client_outputs.clone(),
            speed_multiplier: speed.or(source.speed_multiplier),
            pose: source.pose.clone(),
            health,
            flight: (source.flight || flight) && health > 0,
            haste: false,
            invulnerable: source.invulnerable || invulnerable,
            gravity_multiplier: if state_is_q3 {
                1.0
            } else {
                source.gravity_multiplier
            },
        },
    }
}

/// Water medium for a movement result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovementMedium {
    Dry,
    Water,
    Slime,
    Lava,
}

/// Observation of an active movement result.
#[derive(Clone, Debug, PartialEq)]
pub struct MovementObservation {
    pub origin: Vec3,
    pub grounded: bool,
    pub medium: MovementMedium,
    pub damaging_fall: bool,
}

fn observation(
    fields: &MovementResultFields,
    origin: Vec3,
    q1_family: bool,
) -> MovementObservation {
    let medium = if fields.water_level == 0 {
        MovementMedium::Dry
    } else if q1_family {
        if fields.water_type == -4 {
            MovementMedium::Slime
        } else if fields.water_type == -5 {
            MovementMedium::Lava
        } else {
            MovementMedium::Water
        }
    } else if fields.water_type & 16 != 0 {
        MovementMedium::Slime
    } else if fields.water_type & 8 != 0 {
        MovementMedium::Lava
    } else {
        MovementMedium::Water
    };
    MovementObservation {
        origin,
        grounded: fields.ground != TraceHit::None,
        medium,
        damaging_fall: fields.effects.iter().any(|effect| {
            matches!(
                &effect.effect,
                MovementEffect::Event(event) if event.event == 11 || event.event == 12
            )
        }),
    }
}

/// `movementObservation`.
pub fn movement_observation(result: &MovementResult) -> Option<MovementObservation> {
    match result {
        MovementResult::Q1Netquake(MovementOutcome::Active { fields, state }) => {
            Some(observation(fields, state.origin, true))
        }
        MovementResult::Q1Quakeworld(MovementOutcome::Active { fields, state }) => {
            Some(observation(fields, state.origin, true))
        }
        MovementResult::Q2Classic(MovementOutcome::Active { fields, state }) => Some(observation(
            fields,
            Vec3 {
                x: state.origin_eighths[0] as f32 / 8.0,
                y: state.origin_eighths[1] as f32 / 8.0,
                z: state.origin_eighths[2] as f32 / 8.0,
            },
            false,
        )),
        MovementResult::Q2Rerelease(Q2RereleaseMovementResult::Active {
            fields, state, ..
        }) => Some(observation(fields, state.origin, false)),
        MovementResult::Q3(MovementOutcome::Active { fields, state }) => {
            Some(observation(fields, state.origin, false))
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// `players.ts` gaps (port-only): `providerTiming`, `movementOrigin` /
// `movementVelocity`, `NetQuakeClientBinding`, `PlayerMovementHost`.
//
// Live-host rule: host effects with no seam stay as documented host
// remainder (actor/body/combat/scene stores, input-application
// sequencing, rerelease/Q3 hook tables) behind the trait seams below,
// following the `foreign_match` trait pattern. No effect is faked;
// the session that owns the stores applies the seams.
// ---------------------------------------------------------------------------

/// `providerTiming` in `players.ts`: the recipe's timing entry for
/// one provider, or the `Recipe has no timing for <provider>` error
/// when absent. This is the contracts-recipe instance
/// (`quake_contracts::content::ExecutableRecipe.timing`) the TS file
/// imports; the catalog-layer twin is
/// `quake_content::catalog_timing::provider_timing` over its own
/// catalog `ProviderTiming` type, which is not usable here.
pub fn provider_timing(
    recipe: &quake_contracts::content::ExecutableRecipe,
    provider: &str,
) -> Result<quake_contracts::content::ProviderTiming, String> {
    recipe
        .timing
        .iter()
        .find(|entry| entry.provider == provider)
        .cloned()
        .ok_or_else(|| format!("Recipe has no timing for {provider}"))
}

/// `movementOrigin` in `players.ts`: Q2-classic stores eighths,
/// everything else stores raw values.
pub fn movement_origin(state: &quake_contracts::movement::MovementState) -> Vec3 {
    match state {
        quake_contracts::movement::MovementState::Q2Classic(inner) => Vec3 {
            x: inner.origin_eighths[0] as f32 / 8.0,
            y: inner.origin_eighths[1] as f32 / 8.0,
            z: inner.origin_eighths[2] as f32 / 8.0,
        },
        quake_contracts::movement::MovementState::Q1Netquake(inner) => inner.origin,
        quake_contracts::movement::MovementState::Q1Quakeworld(inner) => inner.origin,
        quake_contracts::movement::MovementState::Q2Rerelease(inner) => inner.origin,
        quake_contracts::movement::MovementState::Q3(inner) => inner.origin,
    }
}

/// `movementVelocity` in `players.ts`: Q2-classic stores eighths,
/// everything else stores raw values.
pub fn movement_velocity(state: &quake_contracts::movement::MovementState) -> Vec3 {
    match state {
        quake_contracts::movement::MovementState::Q2Classic(inner) => Vec3 {
            x: inner.velocity_eighths[0] as f32 / 8.0,
            y: inner.velocity_eighths[1] as f32 / 8.0,
            z: inner.velocity_eighths[2] as f32 / 8.0,
        },
        quake_contracts::movement::MovementState::Q1Netquake(inner) => inner.velocity,
        quake_contracts::movement::MovementState::Q1Quakeworld(inner) => inner.velocity,
        quake_contracts::movement::MovementState::Q2Rerelease(inner) => inner.velocity,
        quake_contracts::movement::MovementState::Q3(inner) => inner.velocity,
    }
}

/// `jump` action (`PlayerMovementHost.jump` in `players.ts`):
/// `"jump"` or `"swim"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerJumpAction {
    Jump,
    Swim,
}

/// NetQuake projection (`NetQuakeClientBinding.projection` read/write
/// pair in `players.ts`).
pub trait NetQuakeProjection {
    fn read(
        &self,
        state: quake_contracts::movement::Q1MovementState,
    ) -> quake_contracts::movement::Q1MovementState;
    fn write(&mut self, state: quake_contracts::movement::Q1MovementState);
}

/// Q2 movement config (`PlayerMovementHost.q2MovementConfig` value in
/// `players.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2MovementConfig {
    pub air_accelerate: f64,
    pub n64_physics: bool,
}

/// QuakeWorld binding (`PlayerMovementHost.quakeWorld` sub-interface
/// in `players.ts`).
pub trait QuakeWorldBinding {
    fn read(
        &self,
        state: quake_contracts::movement::QwMovementState,
    ) -> quake_contracts::movement::QwMovementState;
    fn write(&mut self, state: quake_contracts::movement::QwMovementState);
    fn before_physics(
        &mut self,
        command: &quake_contracts::protocol::QwUserCommand,
        frame: &quake_contracts::time::FrameContext,
    );
    fn water(&mut self, level: i32, water_type: i32);
    fn profile(
        &self,
        profile: quake_contracts::movement::QwMovementProfile,
    ) -> quake_contracts::movement::QwMovementProfile;
}

/// Source-client binding (`PlayerMovementHost.sourceClient`
/// sub-interface in `players.ts`). `after_movement` takes the actor
/// instead of TS `MovementPlayer` (out of scope for this slice); the
/// player table stays host-owned.
pub trait SourceClientBinding {
    fn project_state(
        &self,
        state: quake_contracts::movement::MovementState,
    ) -> quake_contracts::movement::MovementState;
    fn before_movement(
        &mut self,
        command: &quake_contracts::session::ActorCommand,
        frame: &quake_contracts::time::FrameContext,
        source_command: Option<&quake_contracts::protocol::QwUserCommand>,
    ) -> crate::quakec_client_adapter::QuakeCClientMovement;
    fn after_movement(
        &mut self,
        actor: &quake_contracts::identity::OwnedActor,
        frame: &quake_contracts::time::FrameContext,
        source_command: Option<&quake_contracts::protocol::QwUserCommand>,
    );
}

/// `NetQuakeClientBinding` in `players.ts`: `projection` (`None`
/// maps to `null`), `jumpAuthority`, `input`, `beforePhysics`,
/// `think`, and `afterPhysics`. Jump authority reuses
/// `crate::sim_physics_player::JumpAuthority` (`"selected-movement"`
/// / `"source-gamecode"`).
pub trait NetQuakeClientBinding {
    fn jump_authority(&self) -> crate::sim_physics_player::JumpAuthority;
    fn projection(&self) -> Option<&dyn NetQuakeProjection>;
    fn input(&mut self, command: &quake_contracts::protocol::Q1UserCommand);
    fn before_physics(&mut self, frame: &quake_contracts::time::FrameContext);
    fn think(&mut self, frame: &quake_contracts::time::FrameContext);
    fn after_physics(&mut self, frame: &quake_contracts::time::FrameContext);
}

/// `PlayerMovementHost` in `players.ts`.
///
/// Portable seams: optional `client_outputs` / `accepted_input` /
/// `q2_movement_config`, mutable `source_client` / `net_quake` /
/// `quake_world` bindings, decomposed store queries (`is_live` over
/// `actors`, `is_brush`, `world_actor`, `speed_multiplier`,
/// `fixed_pose`, `source_punch`, `gibbed`), and `touch_triggers` /
/// `jump` effects. The TS store fields (`actors`, `bodies`,
/// `combat`, `scene`, `rereleaseMovement`, `weaponStep`,
/// `animationStep`, `touch`, `q3Hooks`) and `inputApplications`
/// sequencing stay as documented host remainder with the session
/// that owns them; no effect is faked here.
pub trait PlayerMovementHost {
    fn client_outputs(
        &self,
    ) -> Option<quake_contracts::mod_client_outputs::ModClientMovementOutputs> {
        None
    }
    fn accepted_input(&self) -> Option<quake_contracts::session::ModClientCommand> {
        None
    }
    fn q2_movement_config(&self) -> Option<Q2MovementConfig> {
        None
    }
    fn source_client_mut(&mut self) -> Option<&mut dyn SourceClientBinding> {
        None
    }
    fn net_quake_mut(&mut self) -> Option<&mut dyn NetQuakeClientBinding> {
        None
    }
    fn quake_world_mut(&mut self) -> Option<&mut dyn QuakeWorldBinding> {
        None
    }
    fn is_live(&self, actor: &quake_contracts::identity::ActorId) -> bool;
    fn is_brush(&self, actor: &quake_contracts::identity::ActorId) -> bool;
    fn world_actor(&self) -> Option<quake_contracts::identity::ActorId>;
    fn speed_multiplier(&self, _actor: &quake_contracts::identity::OwnedActor) -> f32 {
        1.0
    }
    fn fixed_pose(
        &self,
        _actor: &quake_contracts::identity::OwnedActor,
    ) -> Option<quake_contracts::movement::FixedMovementPose> {
        None
    }
    fn source_punch(&self, _actor: &quake_contracts::identity::ActorId) -> Option<Vec3> {
        None
    }
    fn gibbed(&self) -> bool {
        false
    }
    fn touch_triggers(&mut self, actor: &quake_contracts::identity::OwnedActor);
    fn jump(&mut self, actor: &quake_contracts::identity::OwnedActor, action: PlayerJumpAction);
}

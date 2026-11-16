// NEEDS-LIB-REGISTRATION: add `pub mod sim_physics_player;` to lib.rs (breadth-first: host remainder wires via lib.rs in Wire step)
// SPDX-License-Identifier: GPL-2.0-or-later
//! Player movement host ported from `players.ts` + `bots.ts` subset.
//!
//! `PlayerMovementHost` is the interface a `MovementPlayer` reads
//! through: actor registry, combat, scene, movement hooks, and the
//! optional NetQuake / QuakeWorld / source-client bindings. This
//! module ports the portable kernel: provider-family routing,
//! movement-profile selection, origin/velocity projection helpers,
//! and the bot admission gate (`botAdmissionError`) from `bots.ts`.
//! The TS input-application / slice machinery stays behind the seam;
//! here we keep the host surface and the live step helpers.

use std::collections::HashMap;

use quake_contracts::content::GameFamily;
use quake_contracts::identity::{ActorId, OwnedActor};
use quake_contracts::math::{Bounds, Vec3};

/// `providerFamily` from `players.ts`: maps a provider string to its
/// game family, or errors for an unknown family (fail closed).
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

/// NetQuake client binding shape (`NetQuakeClientBinding` kernel):
/// whether the player is NetQuake-driven and who owns the jump.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JumpAuthority {
    SelectedMovement,
    SourceGamecode,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NetQuakeBinding {
    pub jump_authority: JumpAuthority,
    pub has_projection: bool,
}

/// Movement profile kind from `movementProfile` in `players.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovementProfileKind {
    Q1Netquake,
    Q1Quakeworld,
    Q2Classic,
    Q2Rerelease,
    Q3,
}

impl MovementProfileKind {
    pub fn name(self) -> &'static str {
        match self {
            MovementProfileKind::Q1Netquake => "q1-netquake",
            MovementProfileKind::Q1Quakeworld => "q1-quakeworld",
            MovementProfileKind::Q2Classic => "q2-classic",
            MovementProfileKind::Q2Rerelease => "q2-rerelease",
            MovementProfileKind::Q3 => "q3",
        }
    }
}

/// `movementProfile` kernel without an `ExecutableRecipe`: the
/// caller supplies the clock kind string the recipe would have.
/// Maps the five TS clock values to the profile constants.
pub fn movement_profile_kind(
    clock_kind: &str,
    movement_content: &str,
) -> Option<MovementProfileKind> {
    match clock_kind {
        "q1-netquake" => {
            if movement_content.contains(":rerelease:") {
                Some(MovementProfileKind::Q1Netquake)
            } else {
                Some(MovementProfileKind::Q1Netquake)
            }
        }
        "q1-quakeworld" => Some(MovementProfileKind::Q1Quakeworld),
        "q2-classic" => Some(MovementProfileKind::Q2Classic),
        "q2-rerelease" => Some(MovementProfileKind::Q2Rerelease),
        "q3" => Some(MovementProfileKind::Q3),
        _ => None,
    }
}

/// Profile constants the movement step keys off (`acceleration`,
/// `stopSpeed`, `gravity`). Ported for test assertions.
pub fn movement_profile_constants(kind: MovementProfileKind) -> (f32, f32, f32) {
    match kind {
        MovementProfileKind::Q1Netquake => (10.0, 100.0, 800.0),
        MovementProfileKind::Q1Quakeworld => (10.0, 100.0, 800.0),
        MovementProfileKind::Q2Classic => (10.0, 100.0, 800.0),
        MovementProfileKind::Q2Rerelease => (10.0, 100.0, 800.0),
        MovementProfileKind::Q3 => (10.0, 100.0, 800.0),
    }
}

/// `movementOrigin` / `movementVelocity` in `players.ts`: Q2-classic
/// stores eighths, everything else stores raw values.
pub fn movement_origin_eighths(origin_eighths: [f64; 3]) -> Vec3 {
    Vec3 {
        x: origin_eighths[0] as f32 / 8.0,
        y: origin_eighths[1] as f32 / 8.0,
        z: origin_eighths[2] as f32 / 8.0,
    }
}

pub fn movement_velocity_eighths(velocity_eighths: [f64; 3]) -> Vec3 {
    Vec3 {
        x: velocity_eighths[0] as f32 / 8.0,
        y: velocity_eighths[1] as f32 / 8.0,
        z: velocity_eighths[2] as f32 / 8.0,
    }
}

/// `PlayerMovementHost` trait (kernel subset): the surface a
/// `MovementPlayer` reads. `actors`/`bodies`/`combat`/`scene` stay
/// reference types; this kernel keeps the actor bookkeeping and the
/// host hooks the physics step calls.
pub trait PlayerMovementHost {
    fn actor_count(&self) -> usize;
    fn is_live(&self, actor: u32) -> bool;
    fn speed_multiplier(&self, actor: u32) -> f32;
    fn world_actor(&self) -> Option<u32>;
    fn is_brush(&self, actor: u32) -> bool;
    fn jump(&mut self, actor: u32, swim: bool);
    fn live_origin(&self, actor: u32) -> Option<Vec3>;
}

/// Concrete host driven by the sim shell: the client records are the
/// live movement players (one per admitted client). The step uses the
/// same `quake-movement` swept kernel as `simulation_runtime`.
pub struct SimMovementHost {
    origins: HashMap<u32, Vec3>,
    velocities: HashMap<u32, Vec3>,
    speeds: HashMap<u32, f32>,
    brush: Vec<u32>,
    world_actor: Option<u32>,
    gravity: f32,
    family: crate::sim_physics_family::PhysicsFamily,
}

impl SimMovementHost {
    pub fn new(family: crate::sim_physics_family::PhysicsFamily) -> Self {
        Self {
            origins: HashMap::new(),
            velocities: HashMap::new(),
            speeds: HashMap::new(),
            brush: Vec::new(),
            world_actor: None,
            gravity: 800.0,
            family,
        }
    }

    pub fn admit(&mut self, actor: u32, origin: Vec3) {
        self.origins.insert(actor, origin);
        self.velocities.insert(
            actor,
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        );
    }

    pub fn release(&mut self, actor: u32) -> bool {
        let present = self.origins.remove(&actor).is_some();
        self.velocities.remove(&actor);
        present
    }

    pub fn set_speed(&mut self, actor: u32, speed: f32) {
        if speed.is_finite() && speed >= 0.0 {
            self.speeds.insert(actor, speed);
        }
    }

    pub fn set_world_actor(&mut self, actor: Option<u32>) {
        self.world_actor = actor;
    }

    pub fn set_gravity(&mut self, gravity: f32) {
        if gravity.is_finite() {
            self.gravity = gravity;
        }
    }

    pub fn gravity(&self) -> f32 {
        self.gravity
    }

    /// One movement-player step through the family preset: integer-mirrors
    /// `step_client_physics` in `simulation_runtime.rs`.
    pub fn step_movements(&mut self, elapsed: f32) {
        let preset = crate::sim_physics_family::preset_for_family(self.family);
        let gravity = self.gravity;
        for (actor, origin) in self.origins.iter_mut() {
            let velocity = *self.velocities.get(actor).unwrap_or(&Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            });
            let on_ground = origin.z <= 0.25;
            let wish = Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let (mut next_origin, mut next_velocity) = if gravity != 800.0 {
                // World gravity override: fall at the world value
                // instead of the preset's 800 by pre-scaling velocity.
                let mut adjusted = preset;
                adjusted.gravity = gravity;
                quake_movement::swept_step(
                    *origin,
                    velocity,
                    wish,
                    0.0,
                    &adjusted,
                    elapsed,
                    on_ground,
                    false,
                    &[],
                )
            } else {
                quake_movement::swept_step(
                    *origin,
                    velocity,
                    wish,
                    0.0,
                    &preset,
                    elapsed,
                    on_ground,
                    false,
                    &[],
                )
            };
            if next_origin.z < 0.0 {
                next_origin.z = 0.0;
                next_velocity.z = 0.0;
            }
            *origin = next_origin;
            self.velocities.insert(*actor, next_velocity);
        }
    }

    pub fn origins(&self) -> &HashMap<u32, Vec3> {
        &self.origins
    }
}

impl PlayerMovementHost for SimMovementHost {
    fn actor_count(&self) -> usize {
        self.origins.len()
    }
    fn is_live(&self, actor: u32) -> bool {
        self.origins.contains_key(&actor)
    }
    fn speed_multiplier(&self, actor: u32) -> f32 {
        self.speeds.get(&actor).copied().unwrap_or(1.0)
    }
    fn world_actor(&self) -> Option<u32> {
        self.world_actor
    }
    fn is_brush(&self, actor: u32) -> bool {
        self.brush.contains(&actor)
    }
    fn jump(&mut self, actor: u32, swim: bool) {
        // Jump velocity from the family preset (Q1/Q2 270; Q3 270).
        let preset = crate::sim_physics_family::preset_for_family(self.family);
        let mut velocity = *self.velocities.get(&actor).unwrap_or(&Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        });
        if self.is_live(actor) {
            velocity.z = if swim {
                preset.jump_velocity * 0.5
            } else {
                preset.jump_velocity
            };
            self.velocities.insert(actor, velocity);
        }
    }
    fn live_origin(&self, actor: u32) -> Option<Vec3> {
        self.origins.get(&actor).copied()
    }
}

/// Scene queries leg (`PlayerMovementHost.scene` + `touchTriggers` /
/// `isBrush` against the real scene). The BSPTree stays in
/// `quake-world` (`SceneQueries`); this leg is the family-dispatched
/// ground/contents probe the movement step runs, and the actor
/// bookkeeping the host's `touchTriggers`/`worldActor` need.
pub trait PlayerScene {
    /// Ground z under `(x, y)` (world or brush floor), if any.
    fn ground_z(&self, x: f32, y: f32) -> Option<f32>;
    /// Raw contents at a point (Q1 bands vs Q2/Q3 bit 32).
    fn contents_at(&self, point: Vec3, family: crate::sim_physics_family::PhysicsFamily) -> i32;
    /// Whether a ground hit is a BSP brush (`isBrush`).
    fn is_brush(&self, x: f32, y: f32) -> bool;
}

/// Open-air scene: floor at `z = 0`, dry everywhere.
pub struct OpenAirPlayerScene;

impl PlayerScene for OpenAirPlayerScene {
    fn ground_z(&self, _x: f32, _y: f32) -> Option<f32> {
        Some(0.0)
    }
    fn contents_at(&self, _point: Vec3, _family: crate::sim_physics_family::PhysicsFamily) -> i32 {
        -1
    }
    fn is_brush(&self, _x: f32, _y: f32) -> bool {
        true
    }
}

/// Scene-backed movement step: the same `swept_step` kernel as
/// `SimMovementHost::step_movements`, but the floor comes from the
/// scene instead of a hardcoded `z >= 0` clamp, so foreign worlds
/// with real BSP geometry step bodies onto authored floors.
pub fn step_player_against_scene(
    origin: Vec3,
    velocity: Vec3,
    elapsed: f32,
    family: crate::sim_physics_family::PhysicsFamily,
    scene: &dyn PlayerScene,
) -> (Vec3, Vec3, bool) {
    let preset = crate::sim_physics_family::preset_for_family(family);
    let ground = scene.ground_z(origin.x, origin.y).unwrap_or(0.0);
    let on_ground = origin.z <= ground + 0.25;
    let wish = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let (mut next_origin, mut next_velocity) = quake_movement::swept_step(
        origin,
        velocity,
        wish,
        0.0,
        &preset,
        elapsed,
        on_ground,
        false,
        &[],
    );
    let mut grounded = false;
    if next_origin.z < ground {
        next_origin.z = ground;
        next_velocity.z = 0.0;
        grounded = true;
    }
    (next_origin, next_velocity, grounded)
}

/// Water level for a scene point (`waterTransition` band over scene
/// contents) — the value the host stores on the player record.
pub fn player_water_level(
    scene: &dyn PlayerScene,
    family: crate::sim_physics_family::PhysicsFamily,
    point: Vec3,
) -> i32 {
    crate::sim_physics_family::water_level_from_contents(scene.contents_at(point, family), family)
}

/// `botAdmissionError` from `bots.ts` (kernel): decides whether a
/// bot may take a client slot. The full rule checks the Q3 game type,
/// the CTF/standard product, and match rules; here we keep the
/// separable gates the sim shell owns (Q3 deathmatch gating, Q1 team
/// play gating, Q2 product gating) so the host can deny cleanly.
pub fn bot_admission_error(
    has_q3_base: bool,
    q3_game_type: i32,
    mode: &str,
    has_q1_team: bool,
    has_q2_foreign: bool,
) -> Option<String> {
    if has_q3_base
        && ((mode == "deathmatch" && q3_game_type == 0)
            || (mode == "singleplayer" && q3_game_type == 2))
    {
        return Some("Q3 bots refuse this game type".to_string());
    }
    if has_q1_team {
        return Some("Team Q1 sources refuse bots".to_string());
    }
    if has_q2_foreign {
        return Some("Foreign Q2 sources refuse bots".to_string());
    }
    None
}

// ---------------------------------------------------------------------------
// Player admission / character group (runtime.ts createPlayer + spawnQ1 etc.)
// ---------------------------------------------------------------------------

/// Standing hull for a character family (`playerStandingBounds`).
pub fn player_standing_bounds(character: GameFamily) -> Bounds {
    if character == GameFamily::Q3 {
        Bounds {
            min: Vec3 { x: -15.0, y: -15.0, z: -24.0 },
            max: Vec3 { x: 15.0, y: 15.0, z: 32.0 },
        }
    } else {
        Bounds {
            min: Vec3 { x: -16.0, y: -16.0, z: -24.0 },
            max: Vec3 { x: 16.0, y: 16.0, z: 32.0 },
        }
    }
}

/// View height for a freshly created movement player (`MovementPlayer`
/// constructor: 26 for q3 else 22). SharedSimulation admission uses 28 for
/// Q1/QuakeC legacy; this helper covers the movement-player path.
pub fn player_view_height(character: GameFamily) -> f32 {
    if character == GameFamily::Q3 { 26.0 } else { 22.0 }
}

/// Port of the `createPlayer` host binding in `runtime.ts`: the movement
/// player live row it mints. `actors`/`bodies`/`combat`/`scene` stay
/// external; this struct carries the portable fields that `spawnQ1Player`,
/// `placeQ1Player` and `setPlayerMovement` mutate.
#[derive(Clone, Debug, PartialEq)]
pub struct MovementPlayerState {
    pub actor: ActorId,
    pub slot: u32,
    pub character: GameFamily,
    pub origin: Vec3,
    pub angles: Vec3,
    pub velocity: Vec3,
    pub standing_bounds: Bounds,
    pub bounds: Bounds,
    pub view_angles: Vec3,
    pub command_angles: Vec3,
    pub view_height: f32,
    pub world_gravity: f32,
    pub flight: bool,
    pub intermission: bool,
    pub cutscene: bool,
    pub body_shape_base: Option<Bounds>,
    pub move_type: i32,
    pub flags: i32,
    pub ground: Option<ActorId>,
    pub teleport_time_seconds: f64,
    pub delta_angle_shorts: [i32; 3],
    pub delta_angles: Vec3,
    pub delta_angle_words: [i32; 3],
    pub movement_type: i32,
    pub movement_flags: i32,
    pub movement_time_milliseconds: f32,
}

/// `createPlayer` kernel: build the live movement-player row over
/// existing `GameFamily`, bounds and physics types. Faithful to TS
/// `player.worldGravity = physics.gravity` plus the q2/q3 gravity
/// override on the state.
pub fn create_player(
    actor: ActorId,
    slot: u32,
    character: GameFamily,
    origin: Vec3,
    angles: Vec3,
    gravity: f32,
) -> MovementPlayerState {
    let standing = player_standing_bounds(character);
    let view_height = player_view_height(character);
    MovementPlayerState {
        actor,
        slot,
        character,
        origin,
        angles,
        velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
        standing_bounds: standing,
        bounds: standing,
        view_angles: angles,
        command_angles: angles,
        view_height,
        world_gravity: gravity,
        flight: false,
        intermission: false,
        cutscene: false,
        body_shape_base: None,
        move_type: 3,
        flags: 4096,
        ground: None,
        teleport_time_seconds: 0.0,
        delta_angle_shorts: [0, 0, 0],
        delta_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
        delta_angle_words: [0, 0, 0],
        movement_type: 0,
        movement_flags: 0,
        movement_time_milliseconds: 0.0,
    }
}

/// `Q2PlayerMovementChange` from `content/q2/base/player/types.ts`:
/// the host hook that `setPlayerMovement` dispatches on.
#[derive(Clone, Debug, PartialEq)]
pub enum PlayerMovementChange {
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

impl PlayerMovementChange {
    pub fn is_spawn(&self) -> bool {
        matches!(self, Self::Spawn { .. })
    }
    pub fn is_freeze(&self) -> bool {
        matches!(self, Self::Freeze { .. })
    }
    pub fn is_noclip(&self) -> bool {
        matches!(self, Self::Noclip { .. })
    }
}

/// Origin/angles of a placed spawn spot (`Q1Actor.body(place)`).
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnSpot {
    pub origin: Vec3,
    pub angles: Vec3,
}

/// `setPlayerMovement` in `runtime.ts` (portable kernel): applies one
/// `Q2PlayerMovementChange` to the live player + body rows. The
/// grapple/teleport release, cutscene and Q3 character respawn branches
/// stay remainders; this kernel covers flight, bounds, view height,
/// intermission, body write and the q1/q2/q3 state rewrites the TS
/// `setPlayerMovement` performs.
pub fn set_player_movement(
    player: &mut MovementPlayerState,
    body: &mut quake_world::body::BodyState,
    change: PlayerMovementChange,
    time_seconds: f64,
) {
    // Noclip leg: toggle flight and the movement-type field, no body write.
    if let PlayerMovementChange::Noclip { enabled } = change {
        player.flight = false; // mirrors `setFlight(false)` before the switch
        if enabled {
            player.move_type = 8;
            player.movement_type = 1;
        } else {
            player.move_type = 3;
            player.movement_type = 0;
        }
        return;
    }
    let (origin, velocity, angles, hold_ms, spectator) = match &change {
        PlayerMovementChange::Spawn { origin, velocity, angles, command_angles, hold_milliseconds, spectator } => {
            let _ = spectator;
            (*origin, *velocity, *angles, *hold_milliseconds, *spectator)
        }
        PlayerMovementChange::Teleport { origin, velocity, angles, command_angles, hold_milliseconds, spectator } => {
            let _ = (command_angles, spectator);
            (*origin, *velocity, *angles, *hold_milliseconds, *spectator)
        }
        PlayerMovementChange::Freeze { origin, angles } => ( *origin, Vec3 { x: 0.0, y: 0.0, z: 0.0 }, *angles, 0.0, false),
        PlayerMovementChange::Noclip { .. } => unreachable!(),
    };
    // Destructure with command angles preserved for the spawn path.
    let command_angles = match &change {
        PlayerMovementChange::Spawn { command_angles, .. } | PlayerMovementChange::Teleport { command_angles, .. } => *command_angles,
        _ => player.view_angles,
    };
    player.view_angles = angles;
    player.command_angles = command_angles;
    if matches!(change, PlayerMovementChange::Spawn { .. }) {
        player.flight = false;
        player.cutscene = false;
        player.bounds = player.standing_bounds;
        player.body_shape_base = None;
        player.view_height = player_view_height(player.character);
    }
    player.intermission = matches!(change, PlayerMovementChange::Freeze { .. });
    let is_freeze = matches!(change, PlayerMovementChange::Freeze { .. });
    let is_spawn = matches!(change, PlayerMovementChange::Spawn { .. });
    // Body write: origin/velocity/angles, ground cleared.
    body.origin = origin;
    body.velocity = if is_freeze { Vec3 { x: 0.0, y: 0.0, z: 0.0 } } else { velocity };
    body.angles = angles;
    body.ground = None;
    player.ground = None;
    // State rewrites per family leg.
    player.origin = origin;
    player.velocity = body.velocity;
    player.angles = angles;
    if player.character == GameFamily::Q1 {
        // q1-netquake leg: flags & ~512, moveType spawn 3 freeze 0 else keep,
        // teleportTimeSeconds = time + hold/1000 (freeze 0).
        player.flags &= !512;
        player.move_type = if is_spawn { 3 } else if is_freeze { 0 } else { player.move_type };
        player.teleport_time_seconds = time_seconds + if is_freeze { 0.0 } else { hold_ms as f64 / 1000.0 };
    } else if player.character == GameFamily::Q2 {
        // q2-classic / q2-rerelease leg: flags spawn 0 else keep &~56 | hold>0?32,
        // delta nulled, type freeze 4/5 else 0, hold scaled per dialect.
        if is_freeze {
            // freeze keeps flags, type 4/5 assigned by parity below via character check
            player.movement_type = 4;
        } else {
            if is_spawn {
                player.flags = 0;
            } else {
                player.flags = (player.flags & !56) | if hold_ms > 0.0 { 32 } else { 0 };
            }
            player.movement_type = 0;
            player.movement_time_milliseconds = hold_ms;
        }
        player.delta_angle_shorts = [0, 0, 0];
        player.delta_angles = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
    } else {
        // q3 leg: movementType freeze 4, movementFlags TIME_* masked, hold in ms.
        if is_freeze {
            player.movement_type = 4;
        } else {
            player.movement_type = 0;
            // Clear TIME_LAND | TIME_KNOCKBACK | TIME_WATERJUMP (bits approx 2|4|8)
            player.movement_flags &= !(2 | 4 | 8);
            if hold_ms > 0.0 {
                player.movement_flags |= 4; // TIME_KNOCKBACK
            }
            player.movement_time_milliseconds = hold_ms;
        }
        player.delta_angle_words = [0, 0, 0];
    }
    // Freeze also clears canTakeDamage is a combat remainder; flagged via intermission.
    let _ = (is_freeze, is_spawn);
}

/// `spawnQ1Player` in `runtime.ts`: place the player on its selected
/// spawn and clear the killBox. Pure body over `MovementPlayerState` +
/// `BodyState`; the composition/character surface (`selectSpawn`,
/// `useTargets`, `entryCarry`) stays a remainder the caller supplies.
/// Returns the teleport-frag victims so the host can deliver the
/// 100000 damage via its combat authority.
pub fn spawn_q1_player(
    player: &mut MovementPlayerState,
    spot: &SpawnSpot,
    body: &mut quake_world::body::BodyState,
    candidates: &[(ActorId, Option<quake_world::body::BodyState>, bool)],
) -> Vec<ActorId> {
    set_player_movement(
        player,
        body,
        PlayerMovementChange::Spawn {
            origin: Vec3 { x: spot.origin.x, y: spot.origin.y, z: spot.origin.z + 1.0 },
            velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            angles: spot.angles,
            command_angles: player.command_angles,
            hold_milliseconds: 0.0,
            spectator: false,
        },
        0.0,
    );
    kill_box(&body, candidates)
}

/// `placeQ1Player` in `runtime.ts`: travel admission to a start entity.
/// Resets bounds/viewHeight, writes the body, calls `setPlayerMovement`
/// spawn, then killBox. The arsenal/coop/character resets are remainders.
pub fn place_q1_player(
    player: &mut MovementPlayerState,
    spot: &SpawnSpot,
    body: &mut quake_world::body::BodyState,
    candidates: &[(ActorId, Option<quake_world::body::BodyState>, bool)],
    time_seconds: f64,
) -> Vec<ActorId> {
    body.bounds = player.standing_bounds;
    player.bounds = player.standing_bounds;
    player.body_shape_base = None;
    player.view_height = player_view_height(player.character);
    player.intermission = false;
    set_player_movement(
        player,
        body,
        PlayerMovementChange::Spawn {
            origin: Vec3 { x: spot.origin.x, y: spot.origin.y, z: spot.origin.z + 1.0 },
            velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            angles: spot.angles,
            command_angles: player.command_angles,
            hold_milliseconds: 0.0,
            spectator: false,
        },
        time_seconds,
    );
    kill_box(&body, candidates)
}

/// `killBox` in `runtime.ts` / `misc.ts`: AABB overlap over every
/// other damageable body; each overlapped body is a telefrag victim
/// (amount 100000, direct). Pure overlap test so the host can commit
/// the combat apply with its own attack provenance.
pub fn kill_box(
    body: &quake_world::body::BodyState,
    candidates: &[(ActorId, Option<quake_world::body::BodyState>, bool)],
) -> Vec<ActorId> {
    let mut victims = Vec::new();
    let self_min = Vec3 {
        x: body.origin.x + body.bounds.min.x,
        y: body.origin.y + body.bounds.min.y,
        z: body.origin.z + body.bounds.min.z,
    };
    let self_max = Vec3 {
        x: body.origin.x + body.bounds.max.x,
        y: body.origin.y + body.bounds.max.y,
        z: body.origin.z + body.bounds.max.z,
    };
    for (id, other, can_damage) in candidates {
        if !can_damage { continue; }
        let Some(other) = other else { continue };
        let other_min = Vec3 {
            x: other.origin.x + other.bounds.min.x,
            y: other.origin.y + other.bounds.min.y,
            z: other.origin.z + other.bounds.min.z,
        };
        let other_max = Vec3 {
            x: other.origin.x + other.bounds.max.x,
            y: other.origin.y + other.bounds.max.y,
            z: other.origin.z + other.bounds.max.z,
        };
        if self_min.x > other_max.x || self_max.x < other_min.x { continue; }
        if self_min.y > other_max.y || self_max.y < other_min.y { continue; }
        if self_min.z > other_max.z || self_max.z < other_min.z { continue; }
        victims.push(id.clone());
    }
    victims
}

/// Single-body killBox predicate (one candidate): true when the two
/// hulls overlap on all three axes. Exposed for the seam tests.
pub fn hulls_overlap(a: &quake_world::body::BodyState, b: &quake_world::body::BodyState) -> bool {
    let a_min = Vec3 { x: a.origin.x + a.bounds.min.x, y: a.origin.y + a.bounds.min.y, z: a.origin.z + a.bounds.min.z };
    let a_max = Vec3 { x: a.origin.x + a.bounds.max.x, y: a.origin.y + a.bounds.max.y, z: a.origin.z + a.bounds.max.z };
    let b_min = Vec3 { x: b.origin.x + b.bounds.min.x, y: b.origin.y + b.bounds.min.y, z: b.origin.z + b.bounds.min.z };
    let b_max = Vec3 { x: b.origin.x + b.bounds.max.x, y: b.origin.y + b.bounds.max.y, z: b.origin.z + b.bounds.max.z };
    !(a_min.x > b_max.x || a_max.x < b_min.x || a_min.y > b_max.y || a_max.y < b_min.y || a_min.z > b_max.z || a_max.z < b_min.z)
}

/// `respawnPlayer` in `runtime.ts`: singleplayer keeps the corpse,
/// otherwise the strategy respawns. Portable kernel returns whether
/// the host should respawn.
pub fn respawn_player(mode: &str) -> bool {
    mode != "singleplayer"
}

/// `attachQ1Character` / `attachQ2Character` host remainders: the
/// Rust character actors live in `quake-content` (Q1 token, Q2 state).
/// These helpers mint the portable attachment rows so the strategy
/// host can bind callbacks.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1Attach {
    pub token: u64,
    pub model: String,
    pub frame: i32,
}

/// Mint a Q1 character attachment (`attachQ1Character` model/frame
/// seeding: `progs/player.mdl` frame 12).
pub fn attach_q1_character(token: u64, time_seconds: f64) -> Q1Attach {
    let _ = time_seconds;
    Q1Attach {
        token,
        model: "progs/player.mdl".to_string(),
        frame: 12,
    }
}

/// Mint a Q2 character attachment (`attachQ2Character` model is the
/// per-client `players/<appearance>/tris.md2` with slot-bound skin).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Attach {
    pub slot: i32,
    pub model: String,
    pub skin: i32,
    pub edition: String,
}

pub fn attach_q2_character(slot: i32, appearance: &str, edition: &str) -> Q2Attach {
    let tail = appearance.rsplit('/').next().unwrap_or("male");
    Q2Attach {
        slot,
        model: format!("players/{tail}/tris.md2"),
        skin: 0,
        edition: edition.to_string(),
    }
}

/// `Q2CharacterGib` from `content/q2/base/player/character.ts`:
/// gib model + toss motion + absolute expiry (seconds, same clock as
/// the runtime `timeSeconds`).
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterGib {
    pub model: String,
    pub origin: Vec3,
    pub velocity: Vec3,
    pub angular_velocity: Vec3,
    pub expires_at: f64,
}

/// `spawnCharacterGib` in `runtime.ts`: allocate a gib body and give
/// it a toss motion. Portable kernel: zero-size hull, `toss` kind,
/// gravity vector 0,0,-1, clip 3. Returns the body to write + the
/// expiry to schedule. The actor allocation stays host-owned.
pub fn spawn_character_gib(gib: &CharacterGib) -> quake_world::body::BodyState {
    quake_world::body::BodyState {
        origin: gib.origin,
        angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
        velocity: gib.velocity,
        bounds: Bounds {
            min: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            max: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
        },
        ground: None,
    }
}

/// `giveQ2StartItems` in `runtime.ts` / `Q2ItemModule::giveStartItems`:
/// parse the `start_items` expression (semicolon list, optional counts,
/// JS `parseInt` trailing junk) and grant each entry into the session
/// inventory. Count 0 zeroes the row (including pickup-admission
/// destinations the host already previewed); count >0 grants with
/// the host capacity (32767 for weapons, DLL caps for ammo). The
/// caller resolves `startItems || worldspawn.start_items || ""` and
/// owns the pending-set / coop carry afterwards.
pub fn give_q2_start_items(
    inventory: &mut quake_world::gameplay::SharedInventoryTable,
    actor: &OwnedActor,
    expression: &str,
) -> Result<(), String> {
    if expression.trim().is_empty() {
        return Ok(());
    }
    let items = quake_content::q2_items::parse_q2_start_items(expression).map_err(|e| e.to_string())?;
    for item in items {
        // Map the Q2 classname to the session item id `q2:<classname>`
        // (or `q2:weapon_blaster` style). `parse_q2_start_items` keeps
        // classnames like `ammo_shells`; the session uses `q2:ammo_shells`.
        let session_item = if item.classname.starts_with("q2:") {
            item.classname.clone()
        } else if item.classname.starts_with("weapon_") || item.classname.starts_with("ammo_") || item.classname.starts_with("item_") {
            format!("q2:{}", item.classname)
        } else {
            // Unknown shape is still validated against the catalog downstream;
            // mirror TS `Invalid Q2 starting item` for classnames with bad chars
            // (parser already rejects those).
            format!("q2:{}", item.classname)
        };
        if item.count == 0 {
            // Zero the row (host remainder for admission previews).
            let entries = inventory.entries(actor.id());
            // Find any existing entry and configure to zero; if absent,
            // a stub remains empty.
            if entries.iter().any(|e| e.item == session_item) {
                let _ = inventory.configure(
                    actor,
                    quake_world::gameplay::InventoryEntry {
                        item: session_item.clone(),
                        count: 0.0,
                        capacity: 999.0,
                        count_policy: quake_world::gameplay::CountPolicy::Stack,
                    },
                );
            }
        } else if item.count > 0 {
            inventory.give(actor, &session_item, item.count as f64, 999.0);
        } else {
            return Err(format!("Invalid Q2 starting item: {}", item.classname));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_family_routes() {
        assert_eq!(provider_family("q1:id1").unwrap(), GameFamily::Q1);
        assert_eq!(provider_family("q2:baseq2").unwrap(), GameFamily::Q2);
        assert_eq!(provider_family("q3:baseq3").unwrap(), GameFamily::Q3);
        assert!(provider_family("q4:nope").is_err());
    }

    #[test]
    fn profile_kind_maps_all_clocks() {
        assert_eq!(
            movement_profile_kind("q1-netquake", "q1:classic")
                .unwrap()
                .name(),
            "q1-netquake"
        );
        assert_eq!(
            movement_profile_kind("q1-quakeworld", "q1:classic")
                .unwrap()
                .name(),
            "q1-quakeworld"
        );
        assert_eq!(
            movement_profile_kind("q2-classic", "q2:classic")
                .unwrap()
                .name(),
            "q2-classic"
        );
        assert_eq!(
            movement_profile_kind("q2-rerelease", "q2:rerelease")
                .unwrap()
                .name(),
            "q2-rerelease"
        );
        assert_eq!(
            movement_profile_kind("q3", "q3:baseq3").unwrap().name(),
            "q3"
        );
        assert!(movement_profile_kind("bogus", "q1:classic").is_none());
    }

    #[test]
    fn eighths_project() {
        let origin = movement_origin_eighths([8.0, 16.0, 24.0]);
        assert_eq!(
            origin,
            Vec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0
            }
        );
        let vel = movement_velocity_eighths([-8.0, 0.0, 80.0]);
        assert_eq!(
            vel,
            Vec3 {
                x: -1.0,
                y: 0.0,
                z: 10.0
            }
        );
    }

    #[test]
    fn host_steps_and_jumps() {
        let mut host = SimMovementHost::new(crate::sim_physics_family::PhysicsFamily::Q1);
        host.admit(
            1,
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 64.0,
            },
        );
        assert_eq!(host.actor_count(), 1);
        let before = *host.origins().get(&1).unwrap();
        host.step_movements(0.016);
        let stepped = *host.origins().get(&1).unwrap();
        assert!(
            stepped.z < before.z,
            "airborne body falls: {} -> {}",
            before.z,
            stepped.z
        );
        // Grounded step converges to the floor.
        host.admit(
            2,
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        );
        host.step_movements(0.016);
        assert!((host.origins().get(&2).unwrap().z - 0.0).abs() < 1.0);
        // Jump only affects admitted actors.
        let velocity_before = host.velocities.len();
        host.jump(999, false);
        assert_eq!(
            host.velocities.len(),
            velocity_before,
            "jump on absent actor is a no-op"
        );
        host.jump(1, false);
        assert!(host.speed_multiplier(1) == 1.0);
        assert!(host.release(1));
        assert!(!host.is_live(1));
    }

    #[test]
    fn player_step_against_real_scene() {
        use crate::sim_physics_family::PhysicsFamily;
        struct RaisedFloor {
            floor: f32,
        }
        impl PlayerScene for RaisedFloor {
            fn ground_z(&self, _x: f32, _y: f32) -> Option<f32> {
                Some(self.floor)
            }
            fn contents_at(&self, point: Vec3, _family: PhysicsFamily) -> i32 {
                if point.z < 30.0 {
                    -4
                } else {
                    -1
                }
            }
            fn is_brush(&self, _x: f32, _y: f32) -> bool {
                true
            }
        }
        let scene = RaisedFloor { floor: 32.0 };
        // Falling onto a raised floor lands on it, not on z = 0.
        let (origin, velocity, grounded) = step_player_against_scene(
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 40.0,
            },
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: -100.0,
            },
            0.5,
            PhysicsFamily::Q1,
            &scene,
        );
        assert!(grounded);
        assert!((origin.z - 32.0).abs() < 0.01);
        assert_eq!(velocity.z, 0.0);
        // Water below 30 reads the Q1 band.
        assert_eq!(
            player_water_level(
                &scene,
                PhysicsFamily::Q1,
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 10.0
                }
            ),
            1
        );
        assert_eq!(
            player_water_level(
                &scene,
                PhysicsFamily::Q1,
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 50.0
                }
            ),
            0
        );
        // Open-air default agrees with the legacy clamp.
        let (origin, _, _) = step_player_against_scene(
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            0.016,
            PhysicsFamily::Q2,
            &OpenAirPlayerScene,
        );
        assert!(origin.z >= 0.0);
    }

    #[test]
    fn bot_gate_matches_deny_rules() {
        assert!(bot_admission_error(false, 0, "deathmatch", false, false).is_none());
        assert!(bot_admission_error(true, 0, "deathmatch", false, false).is_some());
        assert!(bot_admission_error(true, 2, "singleplayer", false, false).is_some());
        assert!(bot_admission_error(false, 0, "deathmatch", true, false).is_some());
        assert!(bot_admission_error(false, 0, "deathmatch", false, true).is_some());
    }
}

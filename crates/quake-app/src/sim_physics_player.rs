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
use quake_contracts::math::Vec3;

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

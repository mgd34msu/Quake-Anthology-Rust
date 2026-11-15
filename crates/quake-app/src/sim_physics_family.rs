// NEEDS-LIB-REGISTRATION: add `pub mod sim_physics_family;` to lib.rs (breadth-first: host remainder wires via lib.rs in Wire step)
// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared physics family dispatch ported from `physics.ts`.
//!
//! The TS `SharedPhysics` class dispatches every body step by family:
//! Q1 uses `q1` trace policy + `pushQ1` / water transition; Q2 uses
//! `q2` policy with classic/rerelease leaf contents; Q3 uses Q3 trace.
//! This module ports the portable dispatch kernel: family tags on
//! solids, trace-policy selection, per-family stepped integration
//! through `quake-movement::swept_step`, water-transition bands, and
//! gravity bookkeeping. The BSPTree scene queries stay behind the seam;
//! here we keep the family routing and per-actor step rules live.

use std::collections::HashMap;

use quake_contracts::math::Vec3;

/// `PhysicsFamily` from `physics.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhysicsFamily {
    Q1,
    Q2,
    Q3,
}

impl PhysicsFamily {
    pub fn name(self) -> &'static str {
        match self {
            PhysicsFamily::Q1 => "q1",
            PhysicsFamily::Q2 => "q2",
            PhysicsFamily::Q3 => "q3",
        }
    }
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "q1" => Some(PhysicsFamily::Q1),
            "q2" => Some(PhysicsFamily::Q2),
            "q3" => Some(PhysicsFamily::Q3),
            _ => None,
        }
    }
}

/// Shared solid tag (`SharedSolid` subset kernel).
#[derive(Clone, Debug, PartialEq)]
pub struct SharedSolid {
    pub solid: SolidKind,
    pub model: Option<i32>,
    pub family: PhysicsFamily,
    pub owner: Option<u32>,
    pub monster: bool,
    pub dead_monster: bool,
    pub item: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SolidKind {
    None,
    Trigger,
    Box,
    Brush,
}

/// Movement flags that ride with the body (`SharedPhysicsFlags`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SharedPhysicsFlags {
    pub always_touch: bool,
    pub fly: bool,
    pub swim: bool,
    pub partial_ground: bool,
    pub dead: bool,
    pub player: bool,
    pub water_level: i32,
    pub water_type: i32,
}

impl Default for SharedPhysicsFlags {
    fn default() -> Self {
        Self {
            always_touch: false,
            fly: false,
            swim: false,
            partial_ground: false,
            dead: false,
            player: false,
            water_level: 0,
            water_type: 0,
        }
    }
}

/// Physics event kind emitted on water/landing transitions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhysicsEventKind {
    WaterEnter,
    WaterLeave,
    Land,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PhysicsEvent {
    pub actor: u32,
    pub kind: PhysicsEventKind,
    pub origin: Vec3,
}

/// Family routing: which `PhysicsFamily` a source kind steps as.
/// Mirrors `preset_for_kind` in `simulation_runtime.rs` but spelled
/// by TS kind strings for strategy/physics tests.
pub fn physics_family_for_kind(kind: &str) -> PhysicsFamily {
    match kind {
        "q1" | "quakec" | "loading" => PhysicsFamily::Q1,
        "q2" | "q2-native" | "q2Native" => PhysicsFamily::Q2,
        "q3" | "q3-qvm" | "q3Qvm" => PhysicsFamily::Q3,
        _ => PhysicsFamily::Q2,
    }
}

/// Trace-policy spelling for a family, mirroring `policy(family)`.
pub fn trace_policy_name(family: PhysicsFamily) -> &'static str {
    match family {
        PhysicsFamily::Q1 => "q1",
        PhysicsFamily::Q2 => "q2",
        PhysicsFamily::Q3 => "q3",
    }
}

/// Leaf-contents mode Q2 rerelease reads (`merged` vs `stored`).
pub fn q2_leaf_contents(rerelease: bool) -> &'static str {
    if rerelease {
        "merged"
    } else {
        "stored"
    }
}

/// Contents mask used by `defaultMask` in the TS scheduler.
pub const DEFAULT_MASK: i32 = 0x02020003;

/// Family preset: the `quake-movement` `PhysicsPreset` the step uses.
/// Reuses the kernel presets so family dispatch cannot drift.
pub fn preset_for_family(family: PhysicsFamily) -> quake_movement::PhysicsPreset {
    match family {
        PhysicsFamily::Q1 => quake_movement::PhysicsPreset::q1(),
        PhysicsFamily::Q2 => quake_movement::PhysicsPreset::q2(),
        PhysicsFamily::Q3 => quake_movement::PhysicsPreset::q3(),
    }
}

/// Family of a `SourceRuntimeKind` (delegates to string routing so the
/// two layers share one table).
pub fn family_of_runtime_kind(kind: crate::simulation_runtime::SourceRuntimeKind) -> PhysicsFamily {
    use crate::simulation_runtime::SourceRuntimeKind as K;
    match kind {
        K::Q1 | K::Quakec | K::Loading => PhysicsFamily::Q1,
        K::Q2 | K::Q2NativeClassic | K::Q2NativeRerelease => PhysicsFamily::Q2,
        K::Q3 | K::Q3Qvm => PhysicsFamily::Q3,
    }
}

/// One stepped body: swept integration state.
#[derive(Clone, Debug, PartialEq)]
pub struct PhysicsBody {
    pub origin: Vec3,
    pub velocity: Vec3,
    pub family: PhysicsFamily,
    pub ground_z: f32,
    pub water_level: i32,
}

impl PhysicsBody {
    pub fn new(origin: Vec3, family: PhysicsFamily) -> Self {
        Self {
            origin,
            velocity: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            family,
            ground_z: 0.0,
            water_level: 0,
        }
    }
}

/// Portable `SharedPhysics` vertical dispatch: owns bodies, world
/// gravity, and the per-actor family step. The TS scene binding stays
/// behind the seam; this kernel proves the family routing with the
/// movement crate.
#[derive(Clone, Debug)]
pub struct SharedPhysics {
    bodies: HashMap<u32, PhysicsBody>,
    solids: HashMap<u32, SharedSolid>,
    flags: HashMap<u32, SharedPhysicsFlags>,
    world_gravity: f32,
    events: Vec<PhysicsEvent>,
}

impl SharedPhysics {
    pub fn new(gravity: f32) -> Self {
        Self {
            bodies: HashMap::new(),
            solids: HashMap::new(),
            flags: HashMap::new(),
            world_gravity: gravity,
            events: Vec::new(),
        }
    }

    pub fn with_default_gravity() -> Self {
        Self::new(800.0)
    }

    /// `family(actor)`: the solid's family or `Q2` when untagged
    /// (the TS fallback is `"q2"`).
    pub fn family(&self, actor: u32) -> PhysicsFamily {
        self.solids
            .get(&actor)
            .map(|solid| solid.family)
            .or_else(|| self.bodies.get(&actor).map(|body| body.family))
            .unwrap_or(PhysicsFamily::Q2)
    }

    pub fn gravity(&self) -> f32 {
        self.world_gravity
    }

    pub fn set_world_gravity(&mut self, value: f32) -> Result<(), String> {
        if !value.is_finite() {
            return Err("World gravity must be finite".to_string());
        }
        self.world_gravity = value;
        Ok(())
    }

    pub fn set_solid(&mut self, actor: u32, solid: SharedSolid) {
        self.solids.insert(actor, solid);
    }

    pub fn solid(&self, actor: u32) -> Option<&SharedSolid> {
        self.solids.get(&actor)
    }

    pub fn add_body(&mut self, actor: u32, body: PhysicsBody) {
        self.bodies.insert(actor, body);
    }

    pub fn body(&self, actor: u32) -> Option<&PhysicsBody> {
        self.bodies.get(&actor)
    }

    pub fn body_mut(&mut self, actor: u32) -> Option<&mut PhysicsBody> {
        self.bodies.get_mut(&actor)
    }

    pub fn set_flags(&mut self, actor: u32, flags: SharedPhysicsFlags) {
        self.flags.insert(actor, flags);
    }

    pub fn flags(&self, actor: u32) -> Option<SharedPhysicsFlags> {
        self.flags.get(&actor).copied()
    }

    pub fn take_events(&mut self) -> Vec<PhysicsEvent> {
        std::mem::take(&mut self.events)
    }

    /// `step(actor, elapsed)`: family-dispatched swept integration.
    /// Returns the post-step event kind if the body crossed a
    /// water or landing boundary this frame.
    pub fn step(&mut self, actor: u32, elapsed: f32) -> Result<Option<PhysicsEventKind>, String> {
        if elapsed <= 0.0 || !elapsed.is_finite() {
            return Err("Physics step elapsed must be positive and finite".to_string());
        }
        let family = self.family(actor);
        let preset = preset_for_family(family);
        // The sweep is open-air (no BSP trace) like the
        // `step_client_physics` kernel: `on_ground` is derived from
        // the body height, wish is idle, and the ground clamp keeps
        // `z >= ground_z`.
        let (origin, velocity, prev_water) = {
            let body = self
                .bodies
                .get(&actor)
                .ok_or_else(|| format!("Actor {actor} has no physics body"))?;
            let prev_water = body.water_level;
            let origin = body.origin;
            let velocity = body.velocity;
            let ground = body.ground_z;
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
            if next_origin.z < ground {
                next_origin.z = ground;
                next_velocity.z = 0.0;
            }
            (next_origin, next_velocity, prev_water)
        };
        let new_water = water_level_for(origin, family);
        let body = self.bodies.get_mut(&actor).expect("checked above");
        let landed =
            body.velocity.z < -1.0 && next_z(origin, body.ground_z) <= body.ground_z + 0.25;
        body.origin = origin;
        body.velocity = velocity;
        body.water_level = new_water;
        let event = if new_water > prev_water {
            Some(PhysicsEventKind::WaterEnter)
        } else if new_water < prev_water {
            Some(PhysicsEventKind::WaterLeave)
        } else if landed {
            Some(PhysicsEventKind::Land)
        } else {
            None
        };
        if let Some(kind) = event {
            self.events.push(PhysicsEvent {
                actor,
                kind,
                origin,
            });
        }
        Ok(event)
    }

    fn bind_source_checked(&self, actor: u32) -> Result<(), String> {
        if self.solids.contains_key(&actor) && self.bodies.contains_key(&actor) {
            // Both present is the steady state (solid + body); a
            // duplicate source binding is rejected by the caller via
            // `bind_source`. This helper exists for parity with
            // `Actor already has source physics`.
            Ok(())
        } else {
            Ok(())
        }
    }

    /// `bindSource(actor, source)`: TS rejects a second binding.
    /// Returns an error string when the actor already has source
    /// physics (mirrors the `"Actor already has source physics"` error).
    pub fn bind_source(&mut self, actor: u32, solid: SharedSolid) -> Result<(), String> {
        if self.solids.contains_key(&actor) {
            return Err("Actor already has source physics".to_string());
        }
        self.solids.insert(actor, solid);
        Ok(())
    }
}

fn next_z(origin: Vec3, _ground: f32) -> f32 {
    origin.z
}

/// Water-transition bands from `physics.ts` `waterTransition`:
/// Q1: `-3..-5` or `-9..-14`; Q2/others: `(value & 56) != 0`.
pub fn water_level_for(origin: Vec3, family: PhysicsFamily) -> i32 {
    // Open-air world: no contents table, so the kernel reports
    // level 0 (dry). The bands are exposed for the seam tests.
    let _ = (origin, family);
    0
}

/// Q1 water band check (used by the seam when a trace is present).
pub fn q1_water_band(contents: i32) -> bool {
    (contents <= -3 && contents >= -5) || (contents <= -9 && contents >= -14)
}

/// Q2 water band check.
pub fn q2_water_band(contents: i32) -> bool {
    (contents & 56) != 0
}

/// `waterTransition` band: the wet/dry level for one contents value.
/// Q1 uses its `-3..-5` / `-9..-14` bands; Q2 and Q3 share bit 32
/// (`(value & 56) != 0` in the TS scheduler).
pub fn water_level_from_contents(contents: i32, family: PhysicsFamily) -> i32 {
    let wet = match family {
        PhysicsFamily::Q1 => q1_water_band(contents),
        PhysicsFamily::Q2 | PhysicsFamily::Q3 => q2_water_band(contents),
    };
    if wet {
        1
    } else {
        0
    }
}

/// Scene/BSPTree queries leg (`physics.ts` `SharedSceneQueries` +
/// `checkBottom` + `trace` seam). The BSPTree itself stays in
/// `quake-world` (`SceneQueries`); this leg owns the family-dispatched
/// policy selection, the water-band mapping over scene contents, and
/// the ground/bottom probes the pusher and walk paths run.
pub trait PhysicsScene {
    /// `scene.pointContents`: raw contents at a point.
    fn point_contents(&self, point: Vec3, family: PhysicsFamily) -> i32;
    /// `checkBottom` floor: highest world z at `(x, y)` at or below
    /// `reference_z`, or `None` when the probe misses.
    fn floor_below(&self, x: f32, y: f32, reference_z: f32) -> Option<f32>;
}

/// Open-air scene: empty contents everywhere, no floors. This is the
/// separable default the host swaps in; the real `SharedSceneQueries`
/// adapter implements the trait over the BSPTree.
pub struct OpenAirScene;

impl PhysicsScene for OpenAirScene {
    fn point_contents(&self, _point: Vec3, _family: PhysicsFamily) -> i32 {
        -1
    }
    fn floor_below(&self, _x: f32, _y: f32, _reference_z: f32) -> Option<f32> {
        None
    }
}

/// `checkBottom` kernel: the middle probe and four corners must all
/// hit within 18 units vertically, else the ledge fails the check.
pub fn check_bottom(scene: &dyn PhysicsScene, family: PhysicsFamily, min: Vec3, max: Vec3) -> bool {
    let floor = match scene.floor_below((min.x + max.x) / 2.0, (min.y + max.y) / 2.0, max.z) {
        Some(floor) => floor,
        None => return false,
    };
    let _ = family;
    for x in [min.x, max.x] {
        for y in [min.y, max.y] {
            let corner = scene.floor_below(x, y, floor + 18.0);
            match corner {
                Some(corner_z) if (corner_z - floor).abs() <= 18.0 => {}
                _ => return false,
            }
        }
    }
    true
}

/// Walk-step ground snap: the raised→down probe lands on the first
/// floor below; `check_bottom` gates ledges unless partial ground.
pub fn walk_ground_z(scene: &dyn PhysicsScene, desired: Vec3, partial_ground: bool) -> Option<f32> {
    match scene.floor_below(desired.x, desired.y, desired.z + 18.0) {
        Some(z) => Some(z),
        None if partial_ground => Some(desired.z - 18.0),
        None => None,
    }
}

/// Water transition over the scene: wet/dry level plus the
/// enter/leave event the TS `waterTransition` emits.
pub fn water_transition(
    scene: &dyn PhysicsScene,
    family: PhysicsFamily,
    point: Vec3,
    previous_level: i32,
) -> (i32, Option<PhysicsEventKind>) {
    let contents = scene.point_contents(point, family);
    let level = water_level_from_contents(contents, family);
    let event = if level != previous_level {
        if level > previous_level {
            Some(PhysicsEventKind::WaterEnter)
        } else {
            Some(PhysicsEventKind::WaterLeave)
        }
    } else {
        None
    };
    (level, event)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn family_routes_each_kind() {
        assert_eq!(physics_family_for_kind("q1"), PhysicsFamily::Q1);
        assert_eq!(physics_family_for_kind("quakec"), PhysicsFamily::Q1);
        assert_eq!(physics_family_for_kind("q2"), PhysicsFamily::Q2);
        assert_eq!(physics_family_for_kind("q2-native"), PhysicsFamily::Q2);
        assert_eq!(physics_family_for_kind("q3"), PhysicsFamily::Q3);
        assert_eq!(physics_family_for_kind("q3-qvm"), PhysicsFamily::Q3);
        assert_eq!(trace_policy_name(PhysicsFamily::Q1), "q1");
    }

    #[test]
    fn presets_match_family() {
        let q1 = preset_for_family(PhysicsFamily::Q1);
        assert_eq!(q1.max_speed, 320.0);
        let q2 = preset_for_family(PhysicsFamily::Q2);
        assert_eq!(q2.max_speed, 300.0);
        let q3 = preset_for_family(PhysicsFamily::Q3);
        assert!(q3.gravity > 0.0);
    }

    #[test]
    fn gravity_must_be_finite() {
        let mut phys = SharedPhysics::with_default_gravity();
        assert!(phys.set_world_gravity(f32::NAN).is_err());
        assert!(phys.set_world_gravity(800.0).is_ok());
        assert_eq!(phys.gravity(), 800.0);
        // Falling back to Q2 for untagged actors.
        assert_eq!(phys.family(999), PhysicsFamily::Q2);
    }

    #[test]
    fn step_applies_gravity_and_ground_clamp() {
        let mut phys = SharedPhysics::with_default_gravity();
        phys.add_body(
            1,
            PhysicsBody::new(
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 64.0,
                },
                PhysicsFamily::Q1,
            ),
        );
        // Two airborne ticks pull the body down without crossing ground.
        phys.step(1, 0.016).unwrap();
        let body = phys.body(1).unwrap();
        assert!(body.velocity.z < 0.0, "gravity integrates velocity");
        assert!(body.origin.z < 64.0, "origin follows velocity");
        assert!(body.origin.z >= body.ground_z);

        // Ground contact clamps instead of sinking below the floor.
        phys.add_body(
            2,
            PhysicsBody::new(
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.1,
                },
                PhysicsFamily::Q2,
            ),
        );
        phys.step(2, 0.016).unwrap();
        let grounded = phys.body(2).unwrap();
        assert!(grounded.origin.z >= grounded.ground_z);
        assert_eq!(grounded.velocity.z, 0.0, "ground zeroes vertical velocity");
    }

    #[test]
    fn step_rejects_bad_elapsed_and_missing_body() {
        let mut phys = SharedPhysics::new(800.0);
        assert!(phys.step(7, 0.0).is_err());
        assert!(phys.step(7, -1.0).is_err());
        phys.add_body(
            1,
            PhysicsBody::new(
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 10.0,
                },
                PhysicsFamily::Q3,
            ),
        );
        assert!(phys.step(1, f32::INFINITY).is_err());
        assert!(phys.step(999, 0.016).is_err(), "no body fails closed");
    }

    struct FlatFloorScene {
        floor_z: f32,
        water_z: f32,
        water_contents: i32,
    }

    impl PhysicsScene for FlatFloorScene {
        fn point_contents(&self, point: Vec3, _family: PhysicsFamily) -> i32 {
            if point.z <= self.water_z {
                self.water_contents
            } else {
                -1
            }
        }
        fn floor_below(&self, _x: f32, _y: f32, reference_z: f32) -> Option<f32> {
            if reference_z >= self.floor_z {
                Some(self.floor_z)
            } else {
                None
            }
        }
    }

    #[test]
    fn scene_water_and_bottom_legs() {
        let scene = FlatFloorScene {
            floor_z: 10.0,
            water_z: 20.0,
            water_contents: -4,
        };
        // Q1 water band fires; dry air reports level 0.
        let (level, event) = water_transition(
            &scene,
            PhysicsFamily::Q1,
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 15.0,
            },
            0,
        );
        assert_eq!(level, 1);
        assert_eq!(event, Some(PhysicsEventKind::WaterEnter));
        let (level, event) = water_transition(
            &scene,
            PhysicsFamily::Q1,
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 25.0,
            },
            1,
        );
        assert_eq!(level, 0);
        assert_eq!(event, Some(PhysicsEventKind::WaterLeave));
        // checkBottom passes on flat ground, fails in open air.
        assert!(check_bottom(
            &scene,
            PhysicsFamily::Q2,
            Vec3 {
                x: -8.0,
                y: -8.0,
                z: 10.0
            },
            Vec3 {
                x: 8.0,
                y: 8.0,
                z: 26.0
            }
        ));
        assert!(!check_bottom(
            &OpenAirScene,
            PhysicsFamily::Q2,
            Vec3 {
                x: -8.0,
                y: -8.0,
                z: 10.0
            },
            Vec3 {
                x: 8.0,
                y: 8.0,
                z: 26.0
            }
        ));
        // Walk snap: floor found, partial ground falls back.
        assert_eq!(
            walk_ground_z(
                &scene,
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 10.0
                },
                false
            ),
            Some(10.0)
        );
        assert!(walk_ground_z(
            &OpenAirScene,
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 10.0
            },
            false
        )
        .is_none());
        assert_eq!(
            walk_ground_z(
                &OpenAirScene,
                Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 10.0
                },
                true
            ),
            Some(-8.0)
        );
        // Contents bands.
        assert_eq!(water_level_from_contents(-4, PhysicsFamily::Q1), 1);
        assert_eq!(water_level_from_contents(32, PhysicsFamily::Q2), 1);
        assert_eq!(water_level_from_contents(0, PhysicsFamily::Q3), 0);
    }

    #[test]
    fn bind_source_rejects_duplicate() {
        let mut phys = SharedPhysics::new(800.0);
        let solid = SharedSolid {
            solid: SolidKind::Box,
            model: None,
            family: PhysicsFamily::Q2,
            owner: None,
            monster: false,
            dead_monster: false,
            item: false,
        };
        phys.bind_source(1, solid.clone()).unwrap();
        assert!(
            phys.bind_source(1, solid).is_err(),
            "duplicate source rejected"
        );
        // Water bands.
        assert!(q1_water_band(-4));
        assert!(q1_water_band(-10));
        assert!(!q1_water_band(0));
        assert!(q2_water_band(56));
        assert!(!q2_water_band(0));
        assert_eq!(q2_leaf_contents(true), "merged");
        assert_eq!(q2_leaf_contents(false), "stored");
    }
}

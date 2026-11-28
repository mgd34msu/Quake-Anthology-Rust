// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified parametric projectile, prox, trap, grapple, BFG, laser, and plasma
//! simulation kernel.
//!
//! Built directly on [`crate::physics::ballistic::step_ballistic`] and
//! [`crate::combat`]. Every projectile behavior is parameterized purely by
//! data structs (`ProjectileSpec` + `ProjectileBehavior`) so projectiles from
//! Q1, Hipnotic, Rogue, Q2 Classic/Rerelease, Xatrix, Q2-Rogue, CTF/LMCTF,
//! Q3, and Team Arena coexist and interact in the exact same world and tick.

use std::collections::BTreeMap;

use quake_core::math::{add3, angle_vectors, dot3, length3, normalize3_or_zero, scale3, sub3};

use crate::combat::{
    can_damage, evaluate_damage, evaluate_splash, CombatActor, DamageContext, DamageOutcome,
    KnockbackRule, QuadOrder, SplashDistanceMode, SplashEvalParams, SplashFalloffLaw, SplashHit,
    ViewKickRule,
};
use crate::contracts::{
    vec3, BallisticProfile, BallisticStopRule, ContentMask, DamageFlags, DamageSpec, EntityId,
    SpatialQuery, SplashSpec, TraceProfile, TraceShape, Vec3,
};
use crate::inventory::extra_damage_flags;
use crate::physics::ballistic::{step_ballistic, BallisticState};

/// Stable handle for a live projectile inside [`ProjectileWorld`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProjectileId(pub u32);

/// Behavior model attached per projectile instance (pure data, zero game-family enums).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProjectileBehavior {
    /// Explodes or deals direct damage immediately on first solid/actor impact.
    DirectImpact {
        /// Optional ignite/special tag (e.g. Lava Nail ignites zombies).
        ignites_zombies: bool,
    },
    /// Bouncing/tossed grenade detonating on fuse expiry (and optionally on direct actor hit).
    TimedGrenade {
        detonate_on_actor_hit: bool,
        direct_uses_radius_flag: bool,
    },
    /// Cluster grenade (e.g. Rogue Multi-GL): explodes for full `direct_damage` on
    /// living actor hit, otherwise splits silently at `split_after_secs` into `child_count`
    /// mini-grenades at evenly spaced yaws (`0, 72, 144, 216, 288`).
    ClusterGrenade {
        split_after_secs: f32,
        child_count: u8,
        child_splash_damage: f32,
        child_splash_radius: f32,
        child_fuse_secs: f32,
    },
    /// Homing missile (e.g. Rogue Multi-RL / Q2 Rogue Disruptor Tracker).
    HomingMissile {
        turn_rate_rad_per_sec: f32,
        explode_on_timeout: bool,
        /// Optional DoT pain daemon on hit (`ticks`, `interval_secs`, `dmg_per_tick`, `auto_gib`, `pop_z_vel`).
        pain_daemon: Option<PainDaemonSpec>,
    },
    /// Wall-reflecting laser/energy bolt (Hipnotic Laser Cannon & Xatrix Ion Ripper).
    WallBounceLaser {
        /// Fraction of damage dealt if hitting the same target again after a bounce (`0.5` for Hipnotic Laser).
        repeat_victim_scale: f32,
        /// Optional random early-stop probability per bounce (`0.15` for Hipnotic Laser, `0.0` for Ion Ripper).
        early_stop_chance: f32,
        stop_sound: Option<&'static str>,
    },
    /// Proximity mine (Hipnotic Prox Gun, Q2 Rogue Prox, Q3 TA Prox).
    ProximityMine {
        arm_delay_secs: f32,
        trigger_radius: f32,
        trigger_delay_secs: f32,
        require_los: bool,
        triggers_on_owner: bool,
        triggers_on_teammates: bool,
        sticks_to_actors: bool,
        actor_stick_fuse_secs: f32,
        juiced_fuse_secs: f32,
        detonate_in_lava_slime: bool,
        max_active_per_owner: Option<usize>,
        is_q3_prox: bool,
    },
    /// Plasma ball with launch acceleration + multi-target arc burst on impact (Rogue Plasma Gun).
    PlasmaArcBall {
        accel_delay_secs: f32,
        cruise_speed: f32,
        arc_radius: f32,
        arc_damage: f32,
        max_arc_targets: usize,
        include_direct_target: bool,
    },
    /// Q2 BFG10K plasma sphere: periodic piercing laser rays in flight + `200` direct +
    /// `100u` core splash + `+0.1s` delayed dual-LOS `bfg_explode`.
    Bfg10kBall {
        laser_interval_secs: f32,
        laser_scan_radius: f32,
        laser_ray_range: f32,
        laser_damage: f32,
        core_splash_damage: f32,
        core_splash_radius: f32,
        explode_delay_secs: f32,
        explode_damage: f32,
        explode_radius: f32,
        /// When `true` (Q2 Rerelease), slides along world wall normals instead of detonating on wall touch.
        slide_along_walls: bool,
    },
    /// Xatrix `weapon_trap`: floor-settling vortex suction -> kills targets with `mass < mass_limit`,
    /// chews for `chew_duration_secs`, and spawns a `foodcube` health pickup.
    VortexTrap {
        arm_delay_secs: f32,
        suction_radius: f32,
        capture_radius: f32,
        pull_speed: f32,
        mass_limit: f32,
        chew_duration_secs: f32,
        foodcube_mass_divisor: f32,
    },
    /// Q2 Rogue Tesla floor mine: detonates immediately underwater (`underwater_damage` / `200u`),
    /// otherwise arms on floor and periodically zaps nearby enemies.
    TeslaMine {
        arm_delay_secs: f32,
        zap_radius: f32,
        zap_interval_secs: f32,
        zap_damage: f32,
        underwater_damage: f32,
        underwater_radius: f32,
    },
    /// Grapple hook bolt (Q1 CTF/Rogue, Q2 CTF, LMCTF `59` HP + `<50u` zero-g hang, Q3 Hook).
    GrappleHook {
        pull_speed: f32,
        hang_distance: f32,
        zero_gravity_hang: bool,
        contact_damage: f32,
    },
}

/// DoT pain daemon configuration (Rogue Disruptor `tracker_pain_daemon`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PainDaemonSpec {
    pub ticks: u8,
    pub interval_secs: f32,
    pub damage_per_tick: f32,
    pub auto_gib_on_kill: bool,
    pub ground_pop_z_vel: f32,
}

/// Complete pure-data projectile spawn specification.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectileSpec {
    pub kind_name: &'static str,
    pub ballistic: BallisticProfile,
    pub behavior: ProjectileBehavior,
    pub direct_damage: f32,
    pub direct_knockback: f32,
    pub direct_flags: DamageFlags,
    pub splash: Option<SplashSpec>,
    pub quad_order: QuadOrder,
    pub splash_distance_mode: SplashDistanceMode,
    pub splash_falloff_law: SplashFalloffLaw,
    pub knockback_rule: KnockbackRule,
    pub view_kick_rule: ViewKickRule,
    pub lifetime_secs: f32,
    /// Optional shootable projectile health (`5` Hipnotic Prox, `20` Q2 Rogue Prox, `1` Q3 Prox, `59` LMCTF Hook).
    pub shootable_health: Option<f32>,
    pub means_of_death: u32,
}

/// Live projectile spawn request passed to [`ProjectileWorld::spawn`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectileSpawn {
    pub owner: EntityId,
    pub owner_team: Option<u8>,
    pub origin: Vec3,
    pub velocity: Vec3,
    pub angles: Vec3,
    pub avelocity: Vec3,
    pub attacker_damage_mult: f32,
    pub locked_target: Option<EntityId>,
    pub spec: ProjectileSpec,
}

/// Live projectile instance inside [`ProjectileWorld`].
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveProjectile {
    pub id: ProjectileId,
    pub entity_id: EntityId,
    pub owner: EntityId,
    pub owner_origin_snapshot: Vec3,
    pub owner_team: Option<u8>,
    pub state: BallisticState,
    pub spec: ProjectileSpec,
    pub attacker_damage_mult: f32,
    pub age_secs: f32,
    pub remaining_life: f32,
    pub health: Option<f32>,
    pub locked_target: Option<EntityId>,
    pub last_victim: Option<EntityId>,
    pub armed: bool,
    pub triggered: bool,
    pub trigger_countdown: f32,
    pub stuck_to_actor: Option<EntityId>,
    pub stuck_juiced: bool,
    pub bfg_explode_pending: bool,
    pub bfg_explode_timer: f32,
    pub periodic_accum: f32,
    pub trap_chewing_mass: Option<f32>,
    pub trap_chew_timer: f32,
    pub hook_anchored: bool,
    pub hook_anchor_actor: Option<EntityId>,
    pub alive: bool,
}

/// Active DoT pain daemon ticking on a victim (`tracker_pain_daemon`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActivePainDaemon {
    pub owner: EntityId,
    pub target: EntityId,
    pub remaining_ticks: u8,
    pub interval_secs: f32,
    pub accum_secs: f32,
    pub damage_per_tick: f32,
    pub auto_gib_on_kill: bool,
    pub flags: DamageFlags,
}

/// Spawned Xatrix `item_foodcube` pickup emitted after a Trap finishes chewing a victim.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FoodCubeSpawn {
    pub origin: Vec3,
    pub heal_amount: f32,
    pub sound: &'static str,
}

/// Grapple hook pull state reported for an anchored hook.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrapplePullUpdate {
    pub hook_id: ProjectileId,
    pub owner: EntityId,
    pub anchor_origin: Vec3,
    pub pull_velocity: Vec3,
    pub zero_gravity_hang: bool,
}

/// Summary returned by [`ProjectileWorld::step`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProjectileStepSummary {
    pub direct_hits: Vec<(ProjectileId, EntityId, DamageOutcome)>,
    pub splash_hits: Vec<(ProjectileId, SplashHit)>,
    pub spawned_children: Vec<ProjectileId>,
    pub foodcubes: Vec<FoodCubeSpawn>,
    pub grapple_pulls: Vec<GrapplePullUpdate>,
    pub sounds: Vec<&'static str>,
    pub pain_daemon_hits: Vec<(EntityId, DamageOutcome)>,
}

/// Unified simulation container stepping arbitrary cross-era projectiles together.
#[derive(Clone, Debug, Default)]
pub struct ProjectileWorld {
    next_id: u32,
    next_entity_id: u32,
    pub projectiles: BTreeMap<ProjectileId, ActiveProjectile>,
    pub pain_daemons: Vec<ActivePainDaemon>,
    rng_state: u32,
}

impl ProjectileWorld {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            next_entity_id: 50_000,
            projectiles: BTreeMap::new(),
            pain_daemons: Vec::new(),
            rng_state: 0x51A7_93E1,
        }
    }

    pub fn with_seed(seed: u32) -> Self {
        let mut w = Self::new();
        w.rng_state = seed.max(1);
        w
    }

    fn next_rand_01(&mut self) -> f32 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng_state = x;
        ((x >> 8) as f32) / ((1u32 << 24) as f32)
    }

    /// Spawns a projectile, enforcing any per-owner active mine cap (e.g. Hipnotic 15-mine cap).
    pub fn spawn(&mut self, req: ProjectileSpawn) -> ProjectileId {
        if let ProjectileBehavior::ProximityMine {
            max_active_per_owner: Some(cap),
            ..
        } = req.spec.behavior
        {
            let existing: Vec<ProjectileId> = self
                .projectiles
                .values()
                .filter(|p| {
                    p.alive
                        && p.owner == req.owner
                        && matches!(p.spec.behavior, ProjectileBehavior::ProximityMine { .. })
                })
                .map(|p| p.id)
                .collect();
            if existing.len() >= cap {
                if let Some(&oldest) = existing.first() {
                    if let Some(p) = self.projectiles.get_mut(&oldest) {
                        p.remaining_life = 0.0;
                    }
                }
            }
        }

        let id = ProjectileId(self.next_id);
        self.next_id += 1;
        let ent_id = EntityId(self.next_entity_id);
        self.next_entity_id += 1;

        let mut bstate = BallisticState::new(ent_id, Some(req.owner), req.origin, req.velocity);
        bstate.angles = req.angles;
        bstate.avelocity = req.avelocity;

        let proj = ActiveProjectile {
            id,
            entity_id: ent_id,
            owner: req.owner,
            owner_origin_snapshot: req.origin,
            owner_team: req.owner_team,
            state: bstate,
            spec: req.spec,
            attacker_damage_mult: req.attacker_damage_mult,
            age_secs: 0.0,
            remaining_life: req.spec.lifetime_secs,
            health: req.spec.shootable_health,
            locked_target: req.locked_target,
            last_victim: None,
            armed: false,
            triggered: false,
            trigger_countdown: 0.0,
            stuck_to_actor: None,
            stuck_juiced: false,
            bfg_explode_pending: false,
            bfg_explode_timer: 0.0,
            periodic_accum: 0.0,
            trap_chewing_mass: None,
            trap_chew_timer: 0.0,
            hook_anchored: false,
            hook_anchor_actor: None,
            alive: true,
        };
        self.projectiles.insert(id, proj);
        id
    }

    pub fn get(&self, id: ProjectileId) -> Option<&ActiveProjectile> {
        self.projectiles.get(&id)
    }

    /// Releases an owner's active grapple hook (e.g. button release).
    pub fn release_owner_grapple(&mut self, owner: EntityId) {
        for p in self.projectiles.values_mut() {
            if p.owner == owner && matches!(p.spec.behavior, ProjectileBehavior::GrappleHook { .. })
            {
                p.alive = false;
            }
        }
        self.projectiles.retain(|_, p| p.alive);
    }

    /// Applies weapon/splash damage to a shootable projectile (Prox mines, LMCTF `59` HP hook).
    /// Returns `true` if the projectile was destroyed/detonated.
    pub fn damage_projectile(&mut self, id: ProjectileId, damage: f32) -> bool {
        let Some(p) = self.projectiles.get_mut(&id) else {
            return false;
        };
        let Some(ref mut hp) = p.health else {
            return false;
        };
        *hp -= damage;
        if *hp <= 0.0 {
            if matches!(p.spec.behavior, ProjectileBehavior::ProximityMine { .. }) {
                p.remaining_life = 0.0;
            } else {
                p.alive = false;
            }
            return true;
        }
        false
    }

    /// Advances every active projectile and pain daemon in the world by `dt` seconds.
    pub fn step(
        &mut self,
        world: &dyn SpatialQuery,
        targets: &mut [CombatActor],
        time_secs: f32,
        dt: f32,
    ) -> ProjectileStepSummary {
        let mut summary = ProjectileStepSummary::default();
        if dt <= 0.0 {
            return summary;
        }

        // Update owner origin snapshots (needed for Q2 dual-LOS `bfg_explode`).
        for p in self.projectiles.values_mut() {
            if let Some(owner_actor) = targets.iter().find(|t| t.id == p.owner) {
                p.owner_origin_snapshot = owner_actor.origin;
            }
        }

        let ids: Vec<ProjectileId> = self.projectiles.keys().copied().collect();
        let mut new_spawns: Vec<ProjectileSpawn> = Vec::new();

        for id in ids {
            let Some(mut proj) = self.projectiles.remove(&id) else {
                continue;
            };
            if !proj.alive {
                continue;
            }
            proj.age_secs += dt;
            proj.remaining_life -= dt;

            self.step_single_projectile(
                world,
                &mut proj,
                targets,
                time_secs,
                dt,
                &mut new_spawns,
                &mut summary,
            );

            if proj.alive {
                self.projectiles.insert(id, proj);
            }
        }

        for req in new_spawns {
            let child_id = self.spawn(req);
            summary.spawned_children.push(child_id);
        }

        // Step Rogue Disruptor pain daemons.
        self.step_pain_daemons(targets, time_secs, dt, &mut summary);

        summary
    }

    #[allow(clippy::too_many_arguments)]
    fn step_single_projectile(
        &mut self,
        world: &dyn SpatialQuery,
        proj: &mut ActiveProjectile,
        targets: &mut [CombatActor],
        time_secs: f32,
        dt: f32,
        new_spawns: &mut Vec<ProjectileSpawn>,
        summary: &mut ProjectileStepSummary,
    ) {
        // Pending delayed Q2 `bfg_explode` (`+0.1s` after touch).
        if proj.bfg_explode_pending {
            proj.bfg_explode_timer -= dt;
            if proj.bfg_explode_timer <= 0.0 {
                if let ProjectileBehavior::Bfg10kBall {
                    explode_damage,
                    explode_radius,
                    ..
                } = proj.spec.behavior
                {
                    let bfg_splash = SplashSpec {
                        radius: explode_radius,
                        max_damage: explode_damage,
                        falloff_per_unit: 0.0,
                        damage_scale: 1.0,
                        self_scale: 0.5,
                        require_dual_los: true,
                        knockback_scale: 0.0,
                    };
                    let mut params = SplashEvalParams::q2_bfg_explode(
                        proj.owner,
                        proj.entity_id,
                        proj.attacker_damage_mult,
                    );
                    params.time_secs = time_secs;
                    params.attacker_team = proj.owner_team;
                    let hits = evaluate_splash(
                        world,
                        proj.state.origin,
                        proj.owner_origin_snapshot,
                        &bfg_splash,
                        &params,
                        targets,
                    );
                    for h in hits {
                        summary.splash_hits.push((proj.id, h));
                    }
                }
                proj.alive = false;
            }
            return;
        }

        // Special pre-step behaviors: Plasma launch acceleration, Homing steering, Grapple pull.
        match proj.spec.behavior {
            ProjectileBehavior::PlasmaArcBall {
                accel_delay_secs,
                cruise_speed,
                ..
            } => {
                if proj.age_secs >= accel_delay_secs
                    && length3(proj.state.velocity) < cruise_speed * 0.5
                {
                    let dir = normalize3_or_zero(proj.state.velocity);
                    if length3(dir) > 1e-4 {
                        proj.state.velocity = scale3(dir, cruise_speed);
                    }
                }
            }
            ProjectileBehavior::HomingMissile {
                turn_rate_rad_per_sec,
                ..
            } => {
                if let Some(tid) = proj.locked_target {
                    if let Some(target) = targets.iter().find(|t| t.id == tid && t.health > 0.0) {
                        let speed = length3(proj.state.velocity).max(1.0);
                        let cur_dir = normalize3_or_zero(proj.state.velocity);
                        let desired =
                            normalize3_or_zero(sub3(target.aabb_center(), proj.state.origin));
                        let blend = (turn_rate_rad_per_sec * dt).clamp(0.0, 1.0);
                        let new_dir = normalize3_or_zero(add3(
                            scale3(cur_dir, 1.0 - blend),
                            scale3(desired, blend),
                        ));
                        proj.state.velocity = scale3(new_dir, speed);
                    }
                }
            }
            ProjectileBehavior::GrappleHook {
                pull_speed,
                hang_distance,
                zero_gravity_hang,
                ..
            } if proj.hook_anchored => {
                if let Some(anchor_ent) = proj.hook_anchor_actor {
                    if let Some(t) = targets.iter().find(|t| t.id == anchor_ent) {
                        proj.state.origin = t.aabb_center();
                    }
                }
                if let Some(owner_actor) = targets.iter().find(|t| t.id == proj.owner) {
                    let delta = sub3(proj.state.origin, owner_actor.origin);
                    let dist = length3(delta);
                    let dir = normalize3_or_zero(delta);
                    let hanging = zero_gravity_hang && dist < hang_distance;
                    let pull_vel = if hanging {
                        vec3(0.0, 0.0, 0.0)
                    } else {
                        scale3(dir, pull_speed)
                    };
                    summary.grapple_pulls.push(GrapplePullUpdate {
                        hook_id: proj.id,
                        owner: proj.owner,
                        anchor_origin: proj.state.origin,
                        pull_velocity: pull_vel,
                        zero_gravity_hang: hanging,
                    });
                }
                if proj.remaining_life <= 0.0 {
                    proj.alive = false;
                }
                return;
            }
            _ => {}
        }

        // Stuck-to-actor proximity mine (Q3 TA Prox).
        if let Some(stuck_id) = proj.stuck_to_actor {
            if let Some(t) = targets.iter().find(|t| t.id == stuck_id) {
                proj.state.origin = t.aabb_center();
            }
            if proj.remaining_life <= 0.0 {
                self.detonate_projectile(world, proj, None, targets, time_secs, summary);
                proj.alive = false;
            }
            return;
        }

        // Xatrix Trap chewing state -> spawn `foodcube` when chew completes!
        if let Some(chewed_mass) = proj.trap_chewing_mass {
            proj.trap_chew_timer -= dt;
            if proj.trap_chew_timer <= 0.0 {
                if let ProjectileBehavior::VortexTrap {
                    foodcube_mass_divisor,
                    ..
                } = proj.spec.behavior
                {
                    let heal = (chewed_mass / foodcube_mass_divisor.max(1.0))
                        .floor()
                        .max(1.0);
                    summary.foodcubes.push(FoodCubeSpawn {
                        origin: proj.state.origin,
                        heal_amount: heal,
                        sound: "items/s_health.wav",
                    });
                    summary.sounds.push("items/s_health.wav");
                }
                proj.alive = false;
            }
            return;
        }

        // Step ballistic physics unless already resting on floor/wall.
        let prev_velocity = proj.state.velocity;
        let step_res = if !proj.state.at_rest {
            step_ballistic(world, &mut proj.state, &proj.spec.ballistic, dt)
        } else {
            Default::default()
        };

        if step_res.removed_on_sky {
            proj.alive = false;
            return;
        }

        // In-flight Q2 BFG10K piercing laser rays (`bfg_think`).
        if let ProjectileBehavior::Bfg10kBall {
            laser_interval_secs,
            laser_scan_radius,
            laser_ray_range,
            laser_damage,
            ..
        } = proj.spec.behavior
        {
            proj.periodic_accum += dt;
            while proj.periodic_accum + 1e-6 >= laser_interval_secs {
                proj.periodic_accum -= laser_interval_secs;
                self.fire_bfg_in_flight_lasers(
                    world,
                    proj,
                    targets,
                    time_secs,
                    laser_scan_radius,
                    laser_ray_range,
                    laser_damage,
                    summary,
                );
            }
        }

        // Handle impact!
        if step_res.impacted {
            let hit_actor_id = step_res
                .hit_entity
                .filter(|eid| targets.iter().any(|t| t.id == *eid));

            match proj.spec.behavior {
                ProjectileBehavior::DirectImpact { .. } => {
                    if let Some(tid) = hit_actor_id {
                        self.apply_direct_hit(
                            proj,
                            tid,
                            prev_velocity,
                            step_res.hit_normal,
                            targets,
                            time_secs,
                            summary,
                        );
                    }
                    self.detonate_projectile(
                        world,
                        proj,
                        hit_actor_id,
                        targets,
                        time_secs,
                        summary,
                    );
                    proj.alive = false;
                    return;
                }
                ProjectileBehavior::TimedGrenade {
                    detonate_on_actor_hit,
                    direct_uses_radius_flag,
                } => {
                    if detonate_on_actor_hit {
                        if let Some(tid) = hit_actor_id {
                            if direct_uses_radius_flag {
                                // Q2 `Grenade_Explode` attenuates direct hit by `-0.5 * dist_to_center` with `DAMAGE_RADIUS`.
                                self.apply_grenade_direct_hit(
                                    proj, tid, targets, time_secs, summary,
                                );
                            } else {
                                self.apply_direct_hit(
                                    proj,
                                    tid,
                                    prev_velocity,
                                    step_res.hit_normal,
                                    targets,
                                    time_secs,
                                    summary,
                                );
                            }
                            self.detonate_projectile(
                                world,
                                proj,
                                Some(tid),
                                targets,
                                time_secs,
                                summary,
                            );
                            proj.alive = false;
                            return;
                        }
                    }
                }
                ProjectileBehavior::ClusterGrenade { .. } => {
                    if let Some(tid) = hit_actor_id {
                        self.apply_direct_hit(
                            proj,
                            tid,
                            prev_velocity,
                            step_res.hit_normal,
                            targets,
                            time_secs,
                            summary,
                        );
                        self.detonate_projectile(
                            world,
                            proj,
                            Some(tid),
                            targets,
                            time_secs,
                            summary,
                        );
                        proj.alive = false;
                        return;
                    }
                }
                ProjectileBehavior::HomingMissile { pain_daemon, .. } => {
                    if let Some(tid) = hit_actor_id {
                        if let Some(pd) = pain_daemon {
                            // Rogue Disruptor spawns 5-tick pain daemon + pops grounded target `+140z`.
                            if let Some(t) = targets.iter_mut().find(|t| t.id == tid) {
                                t.velocity.z += pd.ground_pop_z_vel;
                            }
                            self.pain_daemons.push(ActivePainDaemon {
                                owner: proj.owner,
                                target: tid,
                                remaining_ticks: pd.ticks,
                                interval_secs: pd.interval_secs,
                                accum_secs: 0.0,
                                damage_per_tick: pd.damage_per_tick * proj.attacker_damage_mult,
                                auto_gib_on_kill: pd.auto_gib_on_kill,
                                flags: proj.spec.direct_flags,
                            });
                        } else {
                            self.apply_direct_hit(
                                proj,
                                tid,
                                prev_velocity,
                                step_res.hit_normal,
                                targets,
                                time_secs,
                                summary,
                            );
                        }
                    }
                    self.detonate_projectile(
                        world,
                        proj,
                        hit_actor_id,
                        targets,
                        time_secs,
                        summary,
                    );
                    proj.alive = false;
                    return;
                }
                ProjectileBehavior::WallBounceLaser {
                    repeat_victim_scale,
                    early_stop_chance,
                    stop_sound,
                } => {
                    if let Some(tid) = hit_actor_id {
                        let scale = if proj.last_victim == Some(tid) {
                            repeat_victim_scale
                        } else {
                            1.0
                        };
                        proj.last_victim = Some(tid);
                        let saved_dmg = proj.spec.direct_damage;
                        proj.spec.direct_damage *= scale;
                        self.apply_direct_hit(
                            proj,
                            tid,
                            prev_velocity,
                            step_res.hit_normal,
                            targets,
                            time_secs,
                            summary,
                        );
                        proj.spec.direct_damage = saved_dmg;
                        if let Some(snd) = stop_sound {
                            summary.sounds.push(snd);
                        }
                        proj.alive = false;
                        return;
                    }
                    if step_res.stopped
                        || (early_stop_chance > 0.0 && self.next_rand_01() < early_stop_chance)
                    {
                        if let Some(snd) = stop_sound {
                            summary.sounds.push(snd);
                        }
                        proj.alive = false;
                        return;
                    }
                }
                ProjectileBehavior::ProximityMine {
                    sticks_to_actors,
                    actor_stick_fuse_secs,
                    juiced_fuse_secs,
                    ..
                } => {
                    if let Some(tid) = hit_actor_id {
                        if sticks_to_actors {
                            let is_invuln_sphere = targets.iter().any(|t| {
                                t.id == tid
                                    && t.inventory.buffs.has_timed(
                                        crate::inventory::TimedBuffKind::InvulnerabilitySphere,
                                    )
                            });
                            proj.stuck_to_actor = Some(tid);
                            proj.stuck_juiced = is_invuln_sphere;
                            proj.remaining_life = if is_invuln_sphere {
                                juiced_fuse_secs
                            } else {
                                actor_stick_fuse_secs
                            };
                            proj.state.at_rest = true;
                            summary.sounds.push("sound/weapons/proxmine/wstbtick.wav");
                            return;
                        }
                    }
                    // Stick to wall/floor.
                    proj.state.at_rest = true;
                    proj.state.velocity = vec3(0.0, 0.0, 0.0);
                }
                ProjectileBehavior::PlasmaArcBall {
                    arc_radius,
                    arc_damage,
                    max_arc_targets,
                    include_direct_target,
                    ..
                } => {
                    if let Some(tid) = hit_actor_id {
                        self.apply_direct_hit(
                            proj,
                            tid,
                            prev_velocity,
                            step_res.hit_normal,
                            targets,
                            time_secs,
                            summary,
                        );
                    }
                    // Arc lightning to up to `max_arc_targets` within `arc_radius` (including direct hit!).
                    let mut arced = 0usize;
                    for target in targets.iter_mut() {
                        if arced >= max_arc_targets {
                            break;
                        }
                        if target.id == proj.owner || !target.takedamage {
                            continue;
                        }
                        if !include_direct_target && hit_actor_id == Some(target.id) {
                            continue;
                        }
                        let dist = length3(sub3(target.aabb_center(), proj.state.origin));
                        if dist <= arc_radius
                            && can_damage(
                                world,
                                target.id,
                                target.origin,
                                target.mins,
                                target.maxs,
                                proj.state.origin,
                                Some(proj.entity_id),
                            )
                        {
                            let dir =
                                normalize3_or_zero(sub3(target.aabb_center(), proj.state.origin));
                            let mut dctx = DamageContext::direct(
                                proj.owner,
                                proj.owner_origin_snapshot,
                                target.aabb_center(),
                                dir,
                                DamageSpec {
                                    amount: arc_damage,
                                    knockback: arc_damage,
                                    flags: DamageFlags::ENERGY,
                                    damage_scale: 1.0,
                                    splash: None,
                                    means_of_death: proj.spec.means_of_death,
                                },
                            );
                            dctx.attacker_damage_mult = proj.attacker_damage_mult;
                            dctx.quad_order = proj.spec.quad_order;
                            dctx.time_secs = time_secs;
                            let out = evaluate_damage(target, &mut dctx);
                            summary.direct_hits.push((proj.id, target.id, out));
                            arced += 1;
                        }
                    }
                    proj.alive = false;
                    return;
                }
                ProjectileBehavior::Bfg10kBall {
                    core_splash_damage,
                    core_splash_radius,
                    explode_delay_secs,
                    slide_along_walls,
                    ..
                } => {
                    if slide_along_walls && hit_actor_id.is_none() {
                        let into = dot3(prev_velocity, step_res.hit_normal);
                        let slid = if into < 0.0 {
                            sub3(prev_velocity, scale3(step_res.hit_normal, into))
                        } else {
                            prev_velocity
                        };
                        proj.state.velocity = slid;
                        proj.state.origin =
                            add3(proj.state.origin, scale3(step_res.hit_normal, 0.5));
                        proj.state.at_rest = false;
                        return;
                    }
                    // Fixed 200 direct hit (NOT Quad-multiplied) + 100u core splash (`g_weapon.c:780-782`).
                    if let Some(tid) = hit_actor_id {
                        let saved_mult = proj.attacker_damage_mult;
                        proj.attacker_damage_mult = 1.0;
                        self.apply_direct_hit(
                            proj,
                            tid,
                            prev_velocity,
                            step_res.hit_normal,
                            targets,
                            time_secs,
                            summary,
                        );
                        proj.attacker_damage_mult = saved_mult;
                    }
                    let core_splash = SplashSpec {
                        radius: core_splash_radius,
                        max_damage: core_splash_damage,
                        falloff_per_unit: 0.5,
                        damage_scale: 1.0,
                        self_scale: 0.5,
                        require_dual_los: false,
                        knockback_scale: 1.0,
                    };
                    let mut params =
                        SplashEvalParams::q2_explosion(proj.owner, proj.entity_id, 1.0);
                    params.ignore_entity = hit_actor_id;
                    params.time_secs = time_secs;
                    for h in evaluate_splash(
                        world,
                        proj.state.origin,
                        proj.owner_origin_snapshot,
                        &core_splash,
                        &params,
                        targets,
                    ) {
                        summary.splash_hits.push((proj.id, h));
                    }
                    // Back off by `-0.1 * velocity` and schedule `bfg_explode` after `0.1s` (`g_weapon.c:787-794`).
                    proj.state.origin = add3(proj.state.origin, scale3(prev_velocity, -0.1));
                    proj.state.velocity = vec3(0.0, 0.0, 0.0);
                    proj.state.at_rest = true;
                    proj.bfg_explode_pending = true;
                    proj.bfg_explode_timer = explode_delay_secs;
                    summary.sounds.push("weapons/bfg__x1b.wav");
                    return;
                }
                ProjectileBehavior::GrappleHook { contact_damage, .. } => {
                    if let Some(tid) = hit_actor_id {
                        if contact_damage > 0.0 {
                            self.apply_direct_hit(
                                proj,
                                tid,
                                prev_velocity,
                                step_res.hit_normal,
                                targets,
                                time_secs,
                                summary,
                            );
                        }
                        proj.hook_anchor_actor = Some(tid);
                    }
                    proj.hook_anchored = true;
                    proj.state.at_rest = true;
                    proj.state.velocity = vec3(0.0, 0.0, 0.0);
                    return;
                }
                ProjectileBehavior::VortexTrap { .. } | ProjectileBehavior::TeslaMine { .. } => {
                    // Floor-settling via `step_ballistic` (`FloorNormalAndVelZ`).
                }
            }
        }

        // Post-movement behavior updates (cluster split, prox scan, trap suction, tesla zap, expiry).
        match proj.spec.behavior {
            ProjectileBehavior::ClusterGrenade {
                split_after_secs,
                child_count,
                child_splash_damage,
                child_splash_radius,
                child_fuse_secs,
            } => {
                if proj.age_secs >= split_after_secs {
                    for i in 0..child_count {
                        let yaw = (i as f32) * (360.0 / (child_count.max(1) as f32));
                        let av = angle_vectors(vec3(-45.0, yaw, 0.0));
                        let vel = add3(scale3(av.forward, 200.0), vec3(0.0, 0.0, 200.0));
                        let mut child_spec = proj.spec;
                        child_spec.kind_name = "mini_grenade";
                        child_spec.behavior = ProjectileBehavior::TimedGrenade {
                            detonate_on_actor_hit: true,
                            direct_uses_radius_flag: false,
                        };
                        child_spec.direct_damage = 0.0;
                        child_spec.splash = Some(SplashSpec {
                            radius: child_splash_radius,
                            max_damage: child_splash_damage,
                            falloff_per_unit: 0.5,
                            damage_scale: 1.0,
                            self_scale: 0.5,
                            require_dual_los: false,
                            knockback_scale: 1.0,
                        });
                        child_spec.lifetime_secs = child_fuse_secs;
                        new_spawns.push(ProjectileSpawn {
                            owner: proj.owner,
                            owner_team: proj.owner_team,
                            origin: proj.state.origin,
                            velocity: vel,
                            angles: vec3(0.0, yaw, 0.0),
                            avelocity: vec3(300.0, 300.0, 300.0),
                            attacker_damage_mult: proj.attacker_damage_mult,
                            locked_target: None,
                            spec: child_spec,
                        });
                    }
                    proj.alive = false;
                    return;
                }
            }
            ProjectileBehavior::ProximityMine {
                arm_delay_secs,
                trigger_radius,
                trigger_delay_secs,
                require_los,
                triggers_on_owner,
                triggers_on_teammates,
                detonate_in_lava_slime,
                ..
            } => {
                if detonate_in_lava_slime {
                    let contents = world.point_contents(proj.state.origin, Some(proj.entity_id));
                    if contents.intersects(ContentMask::LAVA | ContentMask::SLIME) {
                        self.detonate_projectile(world, proj, None, targets, time_secs, summary);
                        proj.alive = false;
                        return;
                    }
                }
                if !proj.armed && proj.age_secs >= arm_delay_secs {
                    proj.armed = true;
                }
                if proj.armed && !proj.triggered {
                    let mut tripped = false;
                    for t in targets.iter() {
                        if !t.takedamage || t.health <= 0.0 {
                            continue;
                        }
                        if !triggers_on_owner && t.id == proj.owner {
                            continue;
                        }
                        if !triggers_on_teammates
                            && t.id != proj.owner
                            && proj.owner_team.is_some()
                            && t.team == proj.owner_team
                        {
                            continue;
                        }
                        let dist = length3(sub3(t.aabb_center(), proj.state.origin));
                        if dist <= trigger_radius
                            && (!require_los
                                || can_damage(
                                    world,
                                    t.id,
                                    t.origin,
                                    t.mins,
                                    t.maxs,
                                    proj.state.origin,
                                    Some(proj.entity_id),
                                ))
                        {
                            tripped = true;
                            break;
                        }
                    }
                    if tripped {
                        proj.triggered = true;
                        proj.trigger_countdown = trigger_delay_secs;
                    }
                }
                if proj.triggered {
                    proj.trigger_countdown -= dt;
                    if proj.trigger_countdown <= 0.0 {
                        self.detonate_projectile(world, proj, None, targets, time_secs, summary);
                        proj.alive = false;
                        return;
                    }
                }
            }
            ProjectileBehavior::VortexTrap {
                arm_delay_secs,
                suction_radius,
                capture_radius,
                pull_speed,
                mass_limit,
                chew_duration_secs,
                ..
            } => {
                if proj.state.at_rest && !proj.armed && proj.age_secs >= arm_delay_secs {
                    proj.armed = true;
                }
                if proj.armed {
                    let mut captured_idx: Option<usize> = None;
                    for (idx, t) in targets.iter_mut().enumerate() {
                        if !t.takedamage || t.health <= 0.0 || t.id == proj.owner {
                            continue;
                        }
                        let delta = sub3(proj.state.origin, t.aabb_center());
                        let dist = length3(delta);
                        if dist <= capture_radius {
                            captured_idx = Some(idx);
                            break;
                        }
                        if dist <= suction_radius {
                            let dir = normalize3_or_zero(delta);
                            t.velocity = add3(t.velocity, scale3(dir, pull_speed * dt));
                        }
                    }
                    if let Some(idx) = captured_idx {
                        let victim_mass = targets[idx].mass;
                        if victim_mass >= mass_limit {
                            // Mass >= 400 breaks the trap harmlessly (`original/xatrix/g_weapon.c:1395`).
                            proj.alive = false;
                            return;
                        }
                        let victim = &mut targets[idx];
                        let mut dctx = DamageContext::direct(
                            proj.owner,
                            proj.owner_origin_snapshot,
                            victim.aabb_center(),
                            vec3(0.0, 0.0, 1.0),
                            DamageSpec {
                                amount: 100_000.0,
                                knockback: 0.0,
                                flags: DamageFlags::NO_PROTECTION,
                                damage_scale: 1.0,
                                splash: None,
                                means_of_death: proj.spec.means_of_death,
                            },
                        );
                        dctx.time_secs = time_secs;
                        let out = evaluate_damage(victim, &mut dctx);
                        summary.direct_hits.push((proj.id, victim.id, out));
                        proj.trap_chewing_mass = Some(victim_mass);
                        proj.trap_chew_timer = chew_duration_secs;
                        return;
                    }
                }
            }
            ProjectileBehavior::TeslaMine {
                arm_delay_secs,
                zap_radius,
                zap_interval_secs,
                zap_damage,
                underwater_damage,
                underwater_radius,
            } => {
                let contents = world.point_contents(proj.state.origin, Some(proj.entity_id));
                if contents.intersects(ContentMask::MASK_WATER) {
                    let water_splash = SplashSpec {
                        radius: underwater_radius,
                        max_damage: underwater_damage,
                        falloff_per_unit: 0.5,
                        damage_scale: 1.0,
                        self_scale: 0.5,
                        require_dual_los: false,
                        knockback_scale: 1.0,
                    };
                    let mut params = SplashEvalParams::q2_explosion(
                        proj.owner,
                        proj.entity_id,
                        proj.attacker_damage_mult,
                    );
                    params.time_secs = time_secs;
                    for h in evaluate_splash(
                        world,
                        proj.state.origin,
                        proj.owner_origin_snapshot,
                        &water_splash,
                        &params,
                        targets,
                    ) {
                        summary.splash_hits.push((proj.id, h));
                    }
                    proj.alive = false;
                    return;
                }
                if proj.state.at_rest && !proj.armed && proj.age_secs >= arm_delay_secs {
                    proj.armed = true;
                }
                if proj.armed {
                    proj.periodic_accum += dt;
                    while proj.periodic_accum + 1e-6 >= zap_interval_secs {
                        proj.periodic_accum -= zap_interval_secs;
                        for t in targets.iter_mut() {
                            if !t.takedamage || t.health <= 0.0 || t.id == proj.owner {
                                continue;
                            }
                            let dist = length3(sub3(t.aabb_center(), proj.state.origin));
                            if dist <= zap_radius
                                && can_damage(
                                    world,
                                    t.id,
                                    t.origin,
                                    t.mins,
                                    t.maxs,
                                    proj.state.origin,
                                    Some(proj.entity_id),
                                )
                            {
                                let dir =
                                    normalize3_or_zero(sub3(t.aabb_center(), proj.state.origin));
                                let mut dctx = DamageContext::direct(
                                    proj.owner,
                                    proj.owner_origin_snapshot,
                                    t.aabb_center(),
                                    dir,
                                    DamageSpec {
                                        amount: zap_damage * proj.attacker_damage_mult,
                                        knockback: 0.0,
                                        flags: DamageFlags::ENERGY,
                                        damage_scale: 1.0,
                                        splash: None,
                                        means_of_death: proj.spec.means_of_death,
                                    },
                                );
                                dctx.time_secs = time_secs;
                                let out = evaluate_damage(t, &mut dctx);
                                summary.direct_hits.push((proj.id, t.id, out));
                            }
                        }
                    }
                }
            }
            _ => {}
        }

        // Lifetime expiry!
        if proj.remaining_life <= 0.0 {
            let explode_on_expiry = match proj.spec.behavior {
                ProjectileBehavior::TimedGrenade { .. }
                | ProjectileBehavior::ProximityMine { .. } => true,
                ProjectileBehavior::HomingMissile {
                    explode_on_timeout, ..
                } => explode_on_timeout,
                _ => false,
            };
            if explode_on_expiry {
                self.detonate_projectile(world, proj, None, targets, time_secs, summary);
            }
            proj.alive = false;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fire_bfg_in_flight_lasers(
        &self,
        world: &dyn SpatialQuery,
        proj: &ActiveProjectile,
        targets: &mut [CombatActor],
        time_secs: f32,
        scan_radius: f32,
        ray_range: f32,
        laser_damage: f32,
        summary: &mut ProjectileStepSummary,
    ) {
        let candidates: Vec<(EntityId, Vec3)> = targets
            .iter()
            .filter(|t| {
                t.takedamage
                    && t.health > 0.0
                    && t.id != proj.owner
                    && length3(sub3(t.aabb_center(), proj.state.origin)) <= scan_radius
            })
            .map(|t| (t.id, t.aabb_center()))
            .collect();

        for (_cid, ccenter) in candidates {
            let dir = normalize3_or_zero(sub3(ccenter, proj.state.origin));
            if length3(dir) < 1e-4 {
                continue;
            }
            let mut start = proj.state.origin;
            let end = add3(start, scale3(dir, ray_range));
            let mut pass = Some(proj.entity_id);
            for _ in 0..8 {
                let tp =
                    TraceProfile::point(ContentMask::MASK_SHOT).with_pass(pass, Some(proj.owner));
                let tr = world.trace(start, end, &tp);
                let Some(hit_ent) = tr.entity else {
                    break;
                };
                if let Some(t) = targets
                    .iter_mut()
                    .find(|t| t.id == hit_ent && t.id != proj.owner)
                {
                    let mut dctx = DamageContext::direct(
                        proj.owner,
                        proj.owner_origin_snapshot,
                        tr.endpos,
                        dir,
                        DamageSpec {
                            amount: laser_damage,
                            knockback: 1.0,
                            flags: DamageFlags::ENERGY,
                            damage_scale: 1.0,
                            splash: None,
                            means_of_death: proj.spec.means_of_death,
                        },
                    );
                    dctx.time_secs = time_secs;
                    let out = evaluate_damage(t, &mut dctx);
                    summary.direct_hits.push((proj.id, hit_ent, out));
                    pass = Some(hit_ent);
                    start = tr.endpos;
                } else {
                    break;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_direct_hit(
        &self,
        proj: &ActiveProjectile,
        target_id: EntityId,
        velocity: Vec3,
        hit_normal: Vec3,
        targets: &mut [CombatActor],
        time_secs: f32,
        summary: &mut ProjectileStepSummary,
    ) {
        if proj.spec.direct_damage <= 0.0 {
            return;
        }
        let Some(target) = targets.iter_mut().find(|t| t.id == target_id) else {
            return;
        };
        let dir = normalize3_or_zero(velocity);
        let amount = match proj.spec.quad_order {
            QuadOrder::PreFalloff => proj.spec.direct_damage * proj.attacker_damage_mult,
            QuadOrder::PostFalloff => proj.spec.direct_damage,
        };
        let mut dctx = DamageContext {
            attacker: proj.owner,
            inflictor: proj.entity_id,
            attacker_origin: proj.owner_origin_snapshot,
            inflictor_origin: proj.state.origin,
            hit_point: proj.state.origin,
            hit_normal,
            hit_dir: dir,
            time_secs,
            spec: DamageSpec {
                amount,
                knockback: proj.spec.direct_knockback * proj.attacker_damage_mult,
                flags: proj.spec.direct_flags,
                damage_scale: 1.0,
                splash: None,
                means_of_death: proj.spec.means_of_death,
            },
            attacker_damage_mult: proj.attacker_damage_mult,
            quad_order: proj.spec.quad_order,
            knockback_rule: proj.spec.knockback_rule,
            view_kick_rule: proj.spec.view_kick_rule,
            surprise_bonus: None,
            friendly_fire: true,
            attacker_team: proj.owner_team,
            attacker_has_vampire: false,
            apply_self_half: false,
            is_explosion: false,
            is_lightning_discharge: false,
            is_falling: false,
            is_lava_or_slime: false,
            is_prox_mine: false,
            is_juiced: false,
            same_tick_surprise_bonus: false,
            teamplay1_blocks_self_damage: false,
            power_armor_min_cell_floor: false,
        };
        let out = evaluate_damage(target, &mut dctx);
        summary.direct_hits.push((proj.id, target_id, out));
    }

    fn apply_grenade_direct_hit(
        &self,
        proj: &ActiveProjectile,
        target_id: EntityId,
        targets: &mut [CombatActor],
        time_secs: f32,
        summary: &mut ProjectileStepSummary,
    ) {
        let Some(target) = targets.iter_mut().find(|t| t.id == target_id) else {
            return;
        };
        let dist = length3(sub3(target.aabb_center(), proj.state.origin));
        let base_dmg = proj.spec.direct_damage * proj.attacker_damage_mult;
        let points = (base_dmg - 0.5 * dist).max(0.0);
        if points <= 0.0 {
            return;
        }
        let dir = normalize3_or_zero(sub3(target.aabb_center(), proj.state.origin));
        let mut dctx = DamageContext {
            attacker: proj.owner,
            inflictor: proj.entity_id,
            attacker_origin: proj.owner_origin_snapshot,
            inflictor_origin: proj.state.origin,
            hit_point: proj.state.origin,
            hit_normal: scale3(dir, -1.0),
            hit_dir: dir,
            time_secs,
            spec: DamageSpec {
                amount: points,
                knockback: points,
                flags: proj.spec.direct_flags | DamageFlags::RADIUS,
                damage_scale: 1.0,
                splash: None,
                means_of_death: proj.spec.means_of_death,
            },
            attacker_damage_mult: proj.attacker_damage_mult,
            quad_order: QuadOrder::PreFalloff,
            knockback_rule: proj.spec.knockback_rule,
            view_kick_rule: proj.spec.view_kick_rule,
            surprise_bonus: None,
            friendly_fire: true,
            attacker_team: proj.owner_team,
            attacker_has_vampire: false,
            apply_self_half: false,
            is_explosion: true,
            is_lightning_discharge: false,
            is_falling: false,
            is_lava_or_slime: false,
            is_prox_mine: false,
            is_juiced: false,
            same_tick_surprise_bonus: false,
            teamplay1_blocks_self_damage: false,
            power_armor_min_cell_floor: false,
        };
        let out = evaluate_damage(target, &mut dctx);
        summary.direct_hits.push((proj.id, target_id, out));
    }

    fn detonate_projectile(
        &self,
        world: &dyn SpatialQuery,
        proj: &ActiveProjectile,
        ignore_entity: Option<EntityId>,
        targets: &mut [CombatActor],
        time_secs: f32,
        summary: &mut ProjectileStepSummary,
    ) {
        let Some(splash) = proj.spec.splash else {
            return;
        };
        let is_q3_prox = matches!(
            proj.spec.behavior,
            ProjectileBehavior::ProximityMine {
                is_q3_prox: true,
                ..
            }
        );
        let params = SplashEvalParams {
            attacker: proj.owner,
            inflictor: proj.entity_id,
            ignore_entity,
            time_secs,
            attacker_damage_mult: proj.attacker_damage_mult,
            quad_order: proj.spec.quad_order,
            distance_mode: proj.spec.splash_distance_mode,
            falloff_law: proj.spec.splash_falloff_law,
            knockback_rule: proj.spec.knockback_rule,
            view_kick_rule: proj.spec.view_kick_rule,
            extra_flags: DamageFlags::RADIUS,
            means_of_death: proj.spec.means_of_death,
            friendly_fire: true,
            attacker_team: proj.owner_team,
            attacker_has_vampire: false,
            is_lightning_discharge: false,
            is_prox_mine: is_q3_prox,
            teamplay1_blocks_self_damage: false,
            power_armor_min_cell_floor: false,
        };
        let hits = evaluate_splash(
            world,
            proj.state.origin,
            proj.owner_origin_snapshot,
            &splash,
            &params,
            targets,
        );
        for h in hits {
            summary.splash_hits.push((proj.id, h));
        }

        // Handle Q3 TA Juiced stuck mine against InvulnerabilitySphere.
        if proj.stuck_juiced {
            if let Some(stuck_id) = proj.stuck_to_actor {
                if let Some(t) = targets.iter_mut().find(|t| t.id == stuck_id) {
                    let mut dctx = DamageContext::direct(
                        proj.owner,
                        proj.owner_origin_snapshot,
                        t.aabb_center(),
                        vec3(0.0, 0.0, 1.0),
                        DamageSpec {
                            amount: splash.max_damage * proj.attacker_damage_mult,
                            knockback: splash.max_damage,
                            flags: DamageFlags::RADIUS,
                            damage_scale: 1.0,
                            splash: None,
                            means_of_death: proj.spec.means_of_death,
                        },
                    );
                    dctx.is_juiced = true;
                    dctx.time_secs = time_secs;
                    let out = evaluate_damage(t, &mut dctx);
                    summary.direct_hits.push((proj.id, stuck_id, out));
                }
            }
        }
    }

    fn step_pain_daemons(
        &mut self,
        targets: &mut [CombatActor],
        time_secs: f32,
        dt: f32,
        summary: &mut ProjectileStepSummary,
    ) {
        for daemon in &mut self.pain_daemons {
            if daemon.remaining_ticks == 0 {
                continue;
            }
            daemon.accum_secs += dt;
            while daemon.remaining_ticks > 0 && daemon.accum_secs + 1e-6 >= daemon.interval_secs {
                daemon.accum_secs -= daemon.interval_secs;
                daemon.remaining_ticks -= 1;
                if let Some(t) = targets.iter_mut().find(|t| t.id == daemon.target) {
                    if t.health <= 0.0 {
                        daemon.remaining_ticks = 0;
                        break;
                    }
                    let mut dctx = DamageContext::direct(
                        daemon.owner,
                        t.origin,
                        t.aabb_center(),
                        vec3(0.0, 0.0, 1.0),
                        DamageSpec {
                            amount: daemon.damage_per_tick,
                            knockback: 0.0,
                            flags: daemon.flags,
                            damage_scale: 1.0,
                            splash: None,
                            means_of_death: 0,
                        },
                    );
                    dctx.time_secs = time_secs;
                    let mut out = evaluate_damage(t, &mut dctx);
                    // Rogue Tracker auto-gibs non-player victims upon death (`g_newweap.c:2072-2082`).
                    if daemon.auto_gib_on_kill && !t.is_client && t.health <= 0.0 && !out.gibbed {
                        let extra_gib = (-t.gib_threshold).max(500.0);
                        t.health -= extra_gib;
                        out.gibbed = true;
                        daemon.remaining_ticks = 0;
                    }
                    summary.pain_daemon_hits.push((daemon.target, out));
                } else {
                    daemon.remaining_ticks = 0;
                    break;
                }
            }
        }
        self.pain_daemons.retain(|d| d.remaining_ticks > 0);
    }
}

/// Helper constructing a straight-flying zero-gravity [`BallisticProfile`].
pub const fn straight_missile_profile(missile_expansion: Option<f32>) -> BallisticProfile {
    BallisticProfile {
        gravity: 0.0,
        gravity_scale: 0.0,
        backoff: 1.0,
        post_reflect_scale: 1.0,
        stop_epsilon: 0.1,
        surface_clearance: 0.0,
        stop_rule: BallisticStopRule::StopOnImpact,
        max_bounces: Some(0),
        max_velocity: 4000.0,
        trace_shape: TraceShape::Point,
        trace_mask: ContentMask::MASK_SHOT,
        missile_expansion,
        ignore_noimpact_sky: true,
    }
}

/// Helper constructing a Q1/Q2 `MOVETYPE_BOUNCE` grenade/trap/tesla profile.
pub const fn q1_q2_bounce_profile(gravity: f32) -> BallisticProfile {
    BallisticProfile {
        gravity,
        gravity_scale: 1.0,
        backoff: 1.5,
        post_reflect_scale: 1.0,
        stop_epsilon: 0.1,
        surface_clearance: 0.0,
        stop_rule: BallisticStopRule::FloorNormalAndVelZ {
            min_normal_z: 0.7,
            max_vel_z: 60.0,
        },
        max_bounces: None,
        max_velocity: 2000.0,
        trace_shape: TraceShape::Point,
        trace_mask: ContentMask::MASK_SHOT,
        missile_expansion: None,
        ignore_noimpact_sky: true,
    }
}

/// Helper constructing a Q3 `EF_BOUNCE_HALF` grenade profile (`0.65` post-reflect scale).
pub const fn q3_bounce_profile() -> BallisticProfile {
    BallisticProfile {
        gravity: 800.0,
        gravity_scale: 1.0,
        backoff: 2.0,
        post_reflect_scale: 0.65,
        stop_epsilon: 0.1,
        surface_clearance: 0.05,
        stop_rule: BallisticStopRule::FloorNormalAndSpeed {
            min_normal_z: 0.2,
            max_speed: 40.0,
        },
        max_bounces: None,
        max_velocity: 2000.0,
        trace_shape: TraceShape::Point,
        trace_mask: ContentMask::MASK_SHOT,
        missile_expansion: None,
        ignore_noimpact_sky: true,
    }
}

/// Helper constructing a zero-gravity wallbounce profile (Hipnotic Laser / Xatrix Ion Ripper).
pub const fn wallbounce_profile(max_bounces: Option<u32>) -> BallisticProfile {
    BallisticProfile {
        gravity: 0.0,
        gravity_scale: 0.0,
        backoff: 2.0,
        post_reflect_scale: 1.0,
        stop_epsilon: 0.1,
        surface_clearance: 0.05,
        stop_rule: BallisticStopRule::Never,
        max_bounces,
        max_velocity: 4000.0,
        trace_shape: TraceShape::Point,
        trace_mask: ContentMask::MASK_SHOT,
        missile_expansion: None,
        ignore_noimpact_sky: true,
    }
}

/// Helper constructing a Rogue Disruptor `tracker` flags mask (`ENERGY | NO_POWER_ARMOR`).
pub const fn disruptor_damage_flags() -> DamageFlags {
    DamageFlags(DamageFlags::ENERGY.0 | extra_damage_flags::NO_POWER_ARMOR.0)
}

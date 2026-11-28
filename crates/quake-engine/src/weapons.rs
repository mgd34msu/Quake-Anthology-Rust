// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified parametric weapon definitions, multi-arsenal fire actions,
//! hitscan/beam/pierce traces, and spread laws.
//!
//! Zero game-family enums or switches: every weapon from Q1 (`id1`, Hipnotic,
//! Rogue, MG3, Q1 CTF), Q2 (`baseq2`, Xatrix, Rogue, Rerelease, Threewave CTF,
//! LMCTF 6.0), and Q3 (`baseq3`, Team Arena) is constructed as pure data
//! (`WeaponDef`) and executed through a single unified [`fire_weapon`] kernel.
//! A single actor can own and fire any combination of weapons in the same tick.

use std::collections::BTreeMap;

use quake_core::math::{add3, angle_vectors, normalize3_or_zero, scale3, sub3};

use crate::combat::{
    evaluate_damage, evaluate_splash, CombatActor, DamageContext, DamageOutcome, KnockbackRule,
    QuadOrder, SplashDistanceMode, SplashEvalParams, SplashFalloffLaw, SplashHit,
    SurpriseBonusState, ViewKickRule,
};
use crate::contracts::{
    vec3, AmmoPoolId, ContentMask, DamageFlags, DamageSpec, EntityId, SpatialQuery, SplashSpec,
    TraceProfile, Vec3,
};
use crate::inventory::{
    ammo_pools, extra_damage_flags, AmmoWarningLevel, InventoryState, OwnedWeapon, WeaponId,
};
use crate::projectiles::{
    disruptor_damage_flags, q1_q2_bounce_profile, q3_bounce_profile, straight_missile_profile,
    wallbounce_profile, ProjectileBehavior, ProjectileSpawn, ProjectileSpec,
};
use crate::timeline::TimelineSpec;

/// Spread distribution law for multi-pellet / hitscan / projectile volleys.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpreadLaw {
    /// Zero spread (exact aim direction).
    None,
    /// Rectangular `dir + crandom() * h * right + crandom() * v * up` (Q1 SG/SSG, Q2 MG/CG/SG/SSG, Q3 SG).
    Rectangular {
        h_spread: f32,
        v_spread: f32,
        normalize_dir: bool,
    },
    /// Dual-lobe yaw fan (Q2 Super Shotgun: half pellets at `yaw - lobe_deg`, half at `yaw + lobe_deg`).
    DualYawFan {
        lobe_deg: f32,
        h_spread: f32,
        v_spread: f32,
    },
    /// Polar dual-`crandom()` distribution (`angle = rand * 2pi`, `r = cos * crandom * spread`, `u = sin * crandom * spread`)
    /// matching Q3 `Bullet_Fire` & TA `fire_nail`.
    PolarDualCrandom { spread: f32 },
}

/// Muzzle origin calculation rule relative to shooter origin & view basis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MuzzleOriginRule {
    pub forward_offset: f32,
    pub right_offset: f32,
    pub z_offset: f32,
    /// Alternating `±lateral_alt_offset` added along `right` per shot (Q1 Nailgun / Lava NG, NO `converge_dir`!).
    pub lateral_alt_offset: f32,
    /// Rotating barrel radius for Hyperblaster: `-r*sin` along `forward`, plus `+r*cos` along `up` (Classic) or `right` (Rerelease).
    pub rotating_barrel_radius: f32,
    /// When `true` (Q2 Rerelease `p_weapon.cpp:1415-1417`), places `+r*cos` on `right` (`[+r*cos, 0]`) instead of Classic `up` (`[0, +r*cos]`).
    pub rotating_barrel_horizontal: bool,
    /// When `true`, snaps muzzle coordinates to integers (Q3 `CalcMuzzlePoint`).
    pub snap_integer: bool,
}

impl MuzzleOriginRule {
    pub const fn new(forward_offset: f32, right_offset: f32, z_offset: f32) -> Self {
        Self {
            forward_offset,
            right_offset,
            z_offset,
            lateral_alt_offset: 0.0,
            rotating_barrel_radius: 0.0,
            rotating_barrel_horizontal: false,
            snap_integer: false,
        }
    }

    pub fn compute(
        &self,
        origin: Vec3,
        forward: Vec3,
        right: Vec3,
        up: Vec3,
        alt_sign: f32,
        gunframe: u16,
    ) -> Vec3 {
        let mut pos = add3(origin, vec3(0.0, 0.0, self.z_offset));
        if self.forward_offset != 0.0 {
            pos = add3(pos, scale3(forward, self.forward_offset));
        }
        let r_ofs = self.right_offset + self.lateral_alt_offset * alt_sign;
        if r_ofs != 0.0 {
            pos = add3(pos, scale3(right, r_ofs));
        }
        if self.rotating_barrel_radius > 0.0 {
            let rot = ((gunframe.saturating_sub(5)) as f32) * (std::f32::consts::TAU / 6.0);
            pos = add3(
                pos,
                scale3(forward, -self.rotating_barrel_radius * rot.sin()),
            );
            if self.rotating_barrel_horizontal {
                pos = add3(pos, scale3(right, self.rotating_barrel_radius * rot.cos()));
            } else {
                pos = add3(pos, scale3(up, self.rotating_barrel_radius * rot.cos()));
            }
        }
        if self.snap_integer {
            pos = vec3(pos.x.round(), pos.y.round(), pos.z.round());
        }
        pos
    }
}

/// Unified weapon delivery mechanism (pure data, zero game-family switches).
#[derive(Clone, Debug, PartialEq)]
pub enum FireDelivery {
    /// Melee strike (Q1 Axe, Hipnotic/MG3 Mjolnir, Q2 Rogue Chainfist, Q3 Gauntlet).
    Melee {
        range: f32,
        damage: f32,
        zombie_damage: Option<f32>,
        knockback: f32,
        flags: DamageFlags,
        world_hit_sound: Option<&'static str>,
        air_swing_sound: Option<&'static str>,
        flesh_hit_sound: Option<&'static str>,
        /// Optional lunge velocity added to attacker on hit (Rogue Chainfist `+75*fwd + 75*up`).
        hit_lunge_forward: f32,
        hit_lunge_up: f32,
        /// Optional erratic view shake magnitude on fire (Rogue Chainfist).
        view_shake_deg: f32,
        /// Optional floor-slam lightning burst (Hipnotic / MG3 Mjolnir).
        floor_slam: Option<FloorSlamSpec>,
    },
    /// Hitscan pellet / bullet / piercing rail volley.
    Hitscan {
        pellets: u16,
        damage_per_pellet: f32,
        knockback_per_pellet: f32,
        range: f32,
        spread: SpreadLaw,
        flags: DamageFlags,
        /// Maximum actors pierced by one ray (`1` = standard bullet, `4` = Q3 Railgun, `32` = Q2 Railgun).
        max_pierce: u8,
        /// When `true`, awards Q3 `Impressive` whenever cumulative rail hits >= 2 (consecutive OR multi-pierce!).
        tracks_impressive: bool,
        /// Enables `2x` surprise bonus on unalerted monsters (Q2 SG/SSG/MG/CG/RG).
        surprise_bonus: bool,
        /// When `true` (Q2 Rerelease), all pellets on the same tick receive the `2x` surprise bonus (`g_combat.cpp:609-614`).
        same_tick_surprise_bonus: bool,
        /// Enables Q2 SP Machinegun progressive vertical climb (`shots * -1.5°`, `1..=9`).
        sp_vertical_climb_deg: f32,
        /// Enables Q2 Chaingun spinup shot count per frame (`5..=10 -> 1`, `11..=14 -> 2`, `15..=21 -> 3`).
        chaingun_spinup: bool,
    },
    /// Instantaneous energy/lightning beam (Q1 LG, Q2 Rogue Plasma Beam, Q3 LG).
    Beam {
        range: f32,
        damage: f32,
        /// Optional underwater beam damage override (e.g. `Some(7.0)` for Q2 Rogue Plasma Beam vs `15.0` dry).
        underwater_damage: Option<f32>,
        knockback: f32,
        flags: DamageFlags,
        /// When `true`, runs unconditional `±16u` perpendicular dual side traces (Q1 `LightningDamage`).
        q1_three_ray_sweep: bool,
        /// Underwater discharge multiplier (`35.0` * all drained cells in Q1 LG; `0.0` = no discharge).
        underwater_discharge_per_cell: f32,
        beam_sound: Option<&'static str>,
    },
    /// Launches 1 or more projectiles into [`crate::projectiles::ProjectileWorld`].
    Projectile {
        count: u16,
        speed: f32,
        /// Optional random extra speed added per projectile (Q3 TA Nailgun `555 + rand * 1800`).
        speed_random_max: f32,
        /// Optional upward Z velocity boost (Q1 GL `+200`, Q3 GL `+0.2` up vector).
        up_velocity: f32,
        /// Optional upward aim-vector bias added before normalizing (Q3 GL `+0.2`).
        aim_up_bias: f32,
        /// Optional horizontal spread offsets along `right` (Rogue Multi-RL `[-10, -5, 5, 10] * 8`).
        multi_right_vel_offsets: [f32; 4],
        multi_right_count: u8,
        /// Optional per-pellet random direct damage bonus (Q1/Q2 RL `100 + rand * 20`, Phalanx `70 + rand * 10`).
        direct_damage_random_max: f32,
        /// Optional 10% crit bonus (Hipnotic Laser Cannon `18 -> 25`).
        crit_chance: f32,
        crit_damage: f32,
        /// Optional dual-frame yaw & splash override (Xatrix Phalanx frame 7 `+1.5° / 120`, frame 8 `-1.5° / 30`).
        phalanx_dual_frame: bool,
        /// Optional spread law applied to projectile velocities (Q3 TA Nailgun).
        spread: SpreadLaw,
        /// Enables aim-ray target acquisition for homing missiles (Rogue Multi-RL / Disruptor).
        acquire_homing_target: bool,
        spec: Box<ProjectileSpec>,
    },
}

/// Floor-slam lightning burst parameters (Hipnotic & MG3 Mjolnir).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloorSlamSpec {
    pub cell_cost: u32,
    pub floor_trace_down: f32,
    pub radius: f32,
    pub slam_damage: f32,
    pub slam_cooldown_secs: f32,
    /// When `false` (Hipnotic), slam only triggers when melee trace misses;
    /// when `true` (MG3), triggers even on melee hit (lightning-chain combo!).
    pub allow_with_melee_hit: bool,
    pub underwater_discharge_per_cell: f32,
}

/// Complete pure-data definition for any weapon across all Quake eras & expansions.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponDef {
    pub id: WeaponId,
    pub display_name: &'static str,
    pub ammo_pool: Option<AmmoPoolId>,
    pub ammo_per_shot: u32,
    /// Optional fallback weapon ID when ammo is below `ammo_per_shot` (e.g. `"SUPER LAVA NAILGUN"` -> `"q1_lava_nailgun"` at 1 ammo).
    pub low_ammo_fallback: Option<&'static str>,
    pub priority_rank: i32,
    pub ammo_warning_weight: u32,
    pub muzzle: MuzzleOriginRule,
    pub view_kick_pitch: f32,
    pub quad_order: QuadOrder,
    pub knockback_rule: KnockbackRule,
    pub view_kick_rule: ViewKickRule,
    /// When `true` (`G_IsWeaponHasteable == false`: Trap, Chainfist, Tesla, Grapple in Rerelease), Haste/Tech3 does not accelerate fire frames.
    pub no_haste: bool,
    pub timeline: TimelineSpec,
    pub delivery: FireDelivery,
}

impl WeaponDef {
    pub fn to_owned_weapon(&self) -> OwnedWeapon {
        OwnedWeapon {
            id: self.id.clone(),
            ammo_pool: self.ammo_pool,
            ammo_per_shot: self.ammo_per_shot,
            priority_rank: self.priority_rank,
            ammo_warning_weight: self.ammo_warning_weight,
        }
    }
}

/// Per-shooter mutable weapon runtime trackers across consecutive shots.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShooterWeaponState {
    pub nail_alt_toggle: bool,
    pub machinegun_shots: u8,
    pub rail_accurate_count: u32,
    pub impressive_awards: u32,
    pub rng_state: u32,
}

impl ShooterWeaponState {
    pub fn new(seed: u32) -> Self {
        Self {
            nail_alt_toggle: false,
            machinegun_shots: 0,
            rail_accurate_count: 0,
            impressive_awards: 0,
            rng_state: seed.max(1),
        }
    }

    pub fn next_rand_01(&mut self) -> f32 {
        let mut x = self.rng_state.max(1);
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng_state = x;
        ((x >> 8) as f32) / ((1u32 << 24) as f32)
    }

    pub fn next_crandom(&mut self) -> f32 {
        (self.next_rand_01() - 0.5) * 2.0
    }
}

/// Input snapshot for executing [`fire_weapon`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FireInput {
    pub shooter: EntityId,
    pub shooter_team: Option<u8>,
    pub origin: Vec3,
    pub view_angles: Vec3,
    pub water_level: u8,
    pub time_secs: f32,
    pub gunframe: u16,
    /// Optional throw override from `TimelineEvent::Thrown` (`(remaining_fuse_secs, throw_speed)`).
    pub throw_override: Option<(f32, f32)>,
    pub is_hand_grenade: bool,
}

/// Result of executing [`fire_weapon`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FireOutcome {
    pub fired: bool,
    pub out_of_ammo: bool,
    pub ammo_consumed: u32,
    pub muzzle_origin: Vec3,
    pub view_kick_pitch: f32,
    pub view_shake_angles: Vec3,
    pub shooter_velocity_delta: Vec3,
    pub extra_cooldown_secs: f32,
    pub direct_hits: Vec<(EntityId, DamageOutcome)>,
    pub splash_hits: Vec<SplashHit>,
    pub spawned_projectiles: Vec<ProjectileSpawn>,
    pub melee_hit_target: bool,
    pub melee_hit_world: bool,
    pub impressive_awarded: bool,
    pub silenced: bool,
    pub sounds: Vec<&'static str>,
}

/// Unified weapon firing kernel executing ANY [`WeaponDef`] in ANY world.
pub fn fire_weapon(
    world: &dyn SpatialQuery,
    def: &WeaponDef,
    shooter_inventory: &mut InventoryState,
    shooter_state: &mut ShooterWeaponState,
    input: &FireInput,
    targets: &mut [CombatActor],
) -> FireOutcome {
    let mut out = FireOutcome::default();

    // Q2 BFG10K frame 9 pre-fire charge check (`p_weapon.c:1058-1068` / `p_weapon.cpp:1836-1849`):
    // `fire_frames = &[9, 17]` calls `weapon_bfg_fire` on frame 9 to verify ammo & play `bfg__f1y.wav`
    // without consuming cells or spawning the projectile until frame 17!
    if let crate::timeline::TimelineMode::GenericFrame(ref g) = def.timeline.mode {
        if g.charge_frame == Some(input.gunframe) && g.fire_count > 1 {
            if let Some(pool) = def.ammo_pool {
                if !shooter_inventory.ammo.has_at_least(pool, def.ammo_per_shot) {
                    out.out_of_ammo = true;
                    out.sounds.push("weapons/noammo.wav");
                    return out;
                }
            }
            out.sounds.push("weapons/bfg__f1y.wav");
            return out;
        }
    }

    // Check & consume ammo (except Mjolnir floor slam which consumes cells conditionally).
    let mut shots_to_fire = 1u16;
    if let FireDelivery::Hitscan {
        chaingun_spinup: true,
        ..
    } = def.delivery
    {
        shots_to_fire = match input.gunframe {
            5..=9 => 1,
            10..=14 => 2,
            15..=21 => 3,
            _ => 1,
        };
    }

    if let Some(pool) = def.ammo_pool {
        // Phalanx consumes 1 mag slug on frame 8 (2nd bolt), 0 on frame 7.
        let need = if matches!(
            def.delivery,
            FireDelivery::Projectile {
                phalanx_dual_frame: true,
                ..
            }
        ) {
            if input.gunframe == 8 {
                def.ammo_per_shot
            } else {
                0
            }
        } else if shots_to_fire > 1 {
            let avail = shooter_inventory.ammo.count(pool);
            if avail == 0 && !shooter_inventory.ammo.is_infinite(pool) {
                out.out_of_ammo = true;
                out.sounds.push("weapons/noammo.wav");
                return out;
            }
            if !shooter_inventory.ammo.is_infinite(pool) {
                shots_to_fire = shots_to_fire.min(avail as u16);
            }
            (shots_to_fire as u32) * def.ammo_per_shot
        } else {
            def.ammo_per_shot
        };

        if need > 0 && !shooter_inventory.ammo.has_at_least(pool, need) {
            out.out_of_ammo = true;
            out.sounds.push("weapons/noammo.wav");
            return out;
        }
        if need > 0 {
            // Underwater LG discharge drains ALL cells inside the beam handler instead of just 1.
            let is_underwater_discharge = matches!(
                def.delivery,
                FireDelivery::Beam {
                    underwater_discharge_per_cell,
                    ..
                } if underwater_discharge_per_cell > 0.0 && input.water_level > 1
            );
            if !is_underwater_discharge {
                shooter_inventory.ammo.consume(pool, need);
                out.ammo_consumed = need;
            }
        }
    }

    out.silenced = shooter_inventory
        .buffs
        .consume_silencer_shot(input.is_hand_grenade);

    let damage_mult = shooter_inventory.buffs.outgoing_damage_multiplier();
    let has_vampire = shooter_inventory
        .buffs
        .has_persistent(crate::inventory::PersistentBuff::LmctfVampire);

    let mut aim_angles = input.view_angles;
    if let FireDelivery::Hitscan {
        sp_vertical_climb_deg,
        ..
    } = def.delivery
    {
        if sp_vertical_climb_deg != 0.0 {
            shooter_state.machinegun_shots = (shooter_state.machinegun_shots + 1).min(9);
            let climb = (shooter_state.machinegun_shots as f32) * sp_vertical_climb_deg;
            aim_angles.x += climb;
            out.view_kick_pitch = climb;
        }
    }
    if out.view_kick_pitch == 0.0 {
        out.view_kick_pitch = def.view_kick_pitch;
    }

    let basis = angle_vectors(aim_angles);
    let alt_sign = if def.muzzle.lateral_alt_offset != 0.0 {
        shooter_state.nail_alt_toggle = !shooter_state.nail_alt_toggle;
        if shooter_state.nail_alt_toggle {
            1.0
        } else {
            -1.0
        }
    } else {
        0.0
    };
    let muzzle = def.muzzle.compute(
        input.origin,
        basis.forward,
        basis.right,
        basis.up,
        alt_sign,
        input.gunframe,
    );
    out.muzzle_origin = muzzle;
    out.fired = true;

    match def.delivery.clone() {
        FireDelivery::Melee {
            range,
            damage,
            zombie_damage,
            knockback,
            flags,
            world_hit_sound,
            air_swing_sound,
            flesh_hit_sound,
            hit_lunge_forward,
            hit_lunge_up,
            view_shake_deg,
            floor_slam,
        } => {
            if view_shake_deg > 0.0 {
                out.view_shake_angles = vec3(
                    shooter_state.next_crandom() * view_shake_deg,
                    shooter_state.next_crandom() * view_shake_deg,
                    shooter_state.next_crandom() * view_shake_deg,
                );
            }
            let end = add3(muzzle, scale3(basis.forward, range));
            let tp =
                TraceProfile::point(ContentMask::MASK_SHOT).with_pass(Some(input.shooter), None);
            let tr = world.trace(muzzle, end, &tp);

            let hit_actor_id = tr
                .entity
                .filter(|eid| targets.iter().any(|t| t.id == *eid && t.takedamage));

            if let Some(tid) = hit_actor_id {
                out.melee_hit_target = true;
                if let Some(snd) = flesh_hit_sound {
                    out.sounds.push(snd);
                }
                if hit_lunge_forward != 0.0 || hit_lunge_up != 0.0 {
                    out.shooter_velocity_delta = add3(
                        scale3(basis.forward, hit_lunge_forward),
                        scale3(basis.up, hit_lunge_up),
                    );
                }
                if let Some(target) = targets.iter_mut().find(|t| t.id == tid) {
                    let base = if target.zombie_one_hit_gib_threshold.is_some() {
                        zombie_damage.unwrap_or(damage)
                    } else {
                        damage
                    };
                    let dmg = match def.quad_order {
                        QuadOrder::PreFalloff => base * damage_mult,
                        QuadOrder::PostFalloff => base,
                    };
                    let mut dctx = DamageContext {
                        attacker: input.shooter,
                        inflictor: input.shooter,
                        attacker_origin: input.origin,
                        inflictor_origin: input.origin,
                        hit_point: tr.endpos,
                        hit_normal: tr.plane_normal,
                        hit_dir: basis.forward,
                        time_secs: input.time_secs,
                        spec: DamageSpec {
                            amount: dmg,
                            knockback: knockback * damage_mult,
                            flags,
                            damage_scale: 1.0,
                            splash: None,
                            means_of_death: 0,
                        },
                        attacker_damage_mult: damage_mult,
                        quad_order: def.quad_order,
                        knockback_rule: def.knockback_rule,
                        view_kick_rule: def.view_kick_rule,
                        surprise_bonus: None,
                        friendly_fire: true,
                        attacker_team: input.shooter_team,
                        attacker_has_vampire: has_vampire,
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
                    let res = evaluate_damage(target, &mut dctx);
                    out.direct_hits.push((tid, res));
                }
            } else if tr.fraction < 1.0 {
                out.melee_hit_world = true;
                if let Some(snd) = world_hit_sound {
                    out.sounds.push(snd);
                }
            } else if let Some(snd) = air_swing_sound {
                out.sounds.push(snd);
            }

            // Optional Mjolnir floor-slam / underwater full-cell discharge.
            if let Some(slam) = floor_slam {
                let can_slam = slam.allow_with_melee_hit || !out.melee_hit_target;
                if can_slam
                    && shooter_inventory
                        .ammo
                        .has_at_least(ammo_pools::CELLS, slam.cell_cost)
                {
                    let probe_start = add3(muzzle, scale3(basis.forward, range));
                    let probe_end = sub3(probe_start, vec3(0.0, 0.0, slam.floor_trace_down));
                    let floor_tr = world.trace(probe_start, probe_end, &tp);
                    if floor_tr.fraction > 0.3 && floor_tr.fraction < 1.0 {
                        if input.water_level > 1 && slam.underwater_discharge_per_cell > 0.0 {
                            let drained = shooter_inventory.ammo.drain_all(ammo_pools::CELLS);
                            let discharge_dmg =
                                (drained as f32) * slam.underwater_discharge_per_cell;
                            let sp = SplashSpec {
                                radius: discharge_dmg + 40.0,
                                max_damage: discharge_dmg,
                                falloff_per_unit: 0.5,
                                damage_scale: 1.0,
                                self_scale: 0.5,
                                require_dual_los: false,
                                knockback_scale: 1.0,
                            };
                            let mut params = SplashEvalParams::q1_explosion(
                                input.shooter,
                                input.shooter,
                                damage_mult,
                            );
                            params.is_lightning_discharge = true;
                            params.time_secs = input.time_secs;
                            out.splash_hits = evaluate_splash(
                                world,
                                input.origin,
                                input.origin,
                                &sp,
                                &params,
                                targets,
                            );
                        } else {
                            shooter_inventory
                                .ammo
                                .consume(ammo_pools::CELLS, slam.cell_cost);
                            out.ammo_consumed += slam.cell_cost;
                            out.extra_cooldown_secs = slam.slam_cooldown_secs;
                            out.sounds.push("hipweap/mjolslap.wav");
                            out.sounds.push("hipweap/mjolhit.wav");
                            let sp = SplashSpec {
                                radius: slam.radius,
                                max_damage: slam.slam_damage,
                                falloff_per_unit: 0.0,
                                damage_scale: 1.0,
                                self_scale: 0.0,
                                require_dual_los: false,
                                knockback_scale: 1.0,
                            };
                            let mut params = SplashEvalParams::q1_explosion(
                                input.shooter,
                                input.shooter,
                                damage_mult,
                            );
                            params.ignore_entity = Some(input.shooter);
                            params.time_secs = input.time_secs;
                            out.splash_hits = evaluate_splash(
                                world,
                                floor_tr.endpos,
                                input.origin,
                                &sp,
                                &params,
                                targets,
                            );
                        }
                    }
                }
            }
        }
        FireDelivery::Hitscan {
            pellets,
            damage_per_pellet,
            knockback_per_pellet,
            range,
            spread,
            flags,
            max_pierce,
            tracks_impressive,
            surprise_bonus,
            same_tick_surprise_bonus,
            ..
        } => {
            let total_pellets = (pellets as usize) * (shots_to_fire as usize);
            // Shared across ALL pellets in this volley (`q2_double` single-pellet Classic vs `q2_rerelease_double` same-tick!).
            let mut shared_surprise = if surprise_bonus {
                if same_tick_surprise_bonus {
                    Some(SurpriseBonusState::q2_rerelease_double())
                } else {
                    Some(SurpriseBonusState::q2_double())
                }
            } else {
                None
            };
            let mut rail_hits_this_shot = 0u32;

            for pellet_idx in 0..total_pellets {
                let dir = compute_spread_dir(
                    aim_angles,
                    basis.forward,
                    basis.right,
                    basis.up,
                    spread,
                    pellet_idx,
                    total_pellets,
                    shooter_state,
                );
                let mut start = muzzle;
                let end = add3(muzzle, scale3(dir, range));
                let mut pass_ent = Some(input.shooter);

                for _pierce in 0..max_pierce.max(1) {
                    let tp = TraceProfile::point(ContentMask::MASK_SHOT)
                        .with_pass(pass_ent, Some(input.shooter));
                    let tr = world.trace(start, end, &tp);
                    let Some(hit_ent) = tr.entity else {
                        break;
                    };
                    if let Some(target) =
                        targets.iter_mut().find(|t| t.id == hit_ent && t.takedamage)
                    {
                        let dmg = match def.quad_order {
                            QuadOrder::PreFalloff => damage_per_pellet * damage_mult,
                            QuadOrder::PostFalloff => damage_per_pellet,
                        };
                        let mut dctx = DamageContext {
                            attacker: input.shooter,
                            inflictor: input.shooter,
                            attacker_origin: input.origin,
                            inflictor_origin: input.origin,
                            hit_point: tr.endpos,
                            hit_normal: tr.plane_normal,
                            hit_dir: dir,
                            time_secs: input.time_secs,
                            spec: DamageSpec {
                                amount: dmg,
                                knockback: knockback_per_pellet * damage_mult,
                                flags,
                                damage_scale: 1.0,
                                splash: None,
                                means_of_death: 0,
                            },
                            attacker_damage_mult: damage_mult,
                            quad_order: def.quad_order,
                            knockback_rule: def.knockback_rule,
                            view_kick_rule: def.view_kick_rule,
                            surprise_bonus: shared_surprise,
                            friendly_fire: true,
                            attacker_team: input.shooter_team,
                            attacker_has_vampire: has_vampire,
                            apply_self_half: false,
                            is_explosion: false,
                            is_lightning_discharge: false,
                            is_falling: false,
                            is_lava_or_slime: false,
                            is_prox_mine: false,
                            is_juiced: false,
                            same_tick_surprise_bonus,
                            teamplay1_blocks_self_damage: false,
                            power_armor_min_cell_floor: false,
                        };
                        let res = evaluate_damage(target, &mut dctx);
                        shared_surprise = dctx.surprise_bonus;
                        if res.applied {
                            rail_hits_this_shot += 1;
                        }
                        out.direct_hits.push((hit_ent, res));

                        if max_pierce > 1 {
                            pass_ent = Some(hit_ent);
                            start = add3(tr.endpos, scale3(dir, 1.0));
                            continue;
                        }
                    }
                    break;
                }
            }

            if tracks_impressive {
                if rail_hits_this_shot == 0 {
                    shooter_state.rail_accurate_count = 0;
                } else {
                    shooter_state.rail_accurate_count += rail_hits_this_shot;
                    while shooter_state.rail_accurate_count >= 2 {
                        shooter_state.rail_accurate_count -= 2;
                        shooter_state.impressive_awards += 1;
                        out.impressive_awarded = true;
                    }
                }
            }
        }
        FireDelivery::Beam {
            range,
            damage,
            underwater_damage,
            knockback,
            flags,
            q1_three_ray_sweep,
            underwater_discharge_per_cell,
            beam_sound,
        } => {
            let effective_beam_dmg = match underwater_damage {
                Some(uw)
                    if input.water_level >= 2
                        || world
                            .point_contents(muzzle, Some(input.shooter))
                            .intersects(ContentMask::MASK_WATER) =>
                {
                    uw
                }
                _ => damage,
            };
            if underwater_discharge_per_cell > 0.0 && input.water_level > 1 {
                let pool = def.ammo_pool.unwrap_or(ammo_pools::CELLS);
                let drained = shooter_inventory.ammo.drain_all(pool);
                out.ammo_consumed = drained;
                let discharge_dmg = (drained as f32) * underwater_discharge_per_cell;
                let sp = SplashSpec {
                    radius: discharge_dmg + 40.0,
                    max_damage: discharge_dmg,
                    falloff_per_unit: 0.5,
                    damage_scale: 1.0,
                    self_scale: 0.5,
                    require_dual_los: false,
                    knockback_scale: 1.0,
                };
                let mut params =
                    SplashEvalParams::q1_explosion(input.shooter, input.shooter, damage_mult);
                params.is_lightning_discharge = true;
                params.time_secs = input.time_secs;
                out.splash_hits =
                    evaluate_splash(world, input.origin, input.origin, &sp, &params, targets);
                return out;
            }

            if let Some(snd) = beam_sound {
                out.sounds.push(snd);
            }

            let end = add3(muzzle, scale3(basis.forward, range));
            if q1_three_ray_sweep {
                // Q1 `W_FireLightning`: world-only beam trace from `+16z`, then unconditional
                // 3-ray `LightningDamage` (`center`, `+f`, `-f` where `|f| = 16` perpendicular).
                let world_tp = TraceProfile::point(ContentMask::MASK_SOLID)
                    .with_pass(Some(input.shooter), None)
                    .with_ignore_non_bsp(true);
                let wtr = world.trace(muzzle, end, &world_tp);
                let p1 = input.origin;
                let p2 = add3(wtr.endpos, scale3(basis.forward, 4.0));
                let perp = scale3(
                    normalize3_or_zero(vec3(-basis.forward.y, basis.forward.x, 0.0)),
                    16.0,
                );
                let rays = [
                    (p1, p2),
                    (add3(p1, perp), add3(p2, perp)),
                    (sub3(p1, perp), sub3(p2, perp)),
                ];
                let mut hit_ids: Vec<EntityId> = Vec::new();
                for (r_start, r_end) in rays {
                    let tp = TraceProfile::point(ContentMask::MASK_SHOT)
                        .with_pass(Some(input.shooter), None);
                    let tr = world.trace(r_start, r_end, &tp);
                    if let Some(eid) = tr.entity {
                        if !hit_ids.contains(&eid) {
                            if let Some(target) =
                                targets.iter_mut().find(|t| t.id == eid && t.takedamage)
                            {
                                hit_ids.push(eid);
                                let mut dctx = DamageContext::direct(
                                    input.shooter,
                                    input.origin,
                                    tr.endpos,
                                    basis.forward,
                                    DamageSpec {
                                        amount: effective_beam_dmg,
                                        knockback,
                                        flags,
                                        damage_scale: 1.0,
                                        splash: None,
                                        means_of_death: 0,
                                    },
                                );
                                dctx.attacker_damage_mult = damage_mult;
                                dctx.quad_order = def.quad_order;
                                dctx.knockback_rule = def.knockback_rule;
                                dctx.view_kick_rule = def.view_kick_rule;
                                dctx.time_secs = input.time_secs;
                                let res = evaluate_damage(target, &mut dctx);
                                out.direct_hits.push((eid, res));
                            }
                        }
                    }
                }
            } else {
                let water_tp =
                    TraceProfile::point(ContentMask::MASK_SHOT | ContentMask::MASK_WATER)
                        .with_pass(Some(input.shooter), None);
                let first_tr = world.trace(muzzle, end, &water_tp);
                let crossed_water = first_tr.contents.intersects(ContentMask::MASK_WATER);
                let tp = TraceProfile::point(ContentMask::MASK_SHOT)
                    .with_pass(Some(input.shooter), None);
                let tr = world.trace(muzzle, end, &tp);
                if let Some(eid) = tr.entity {
                    if let Some(target) = targets.iter_mut().find(|t| t.id == eid && t.takedamage) {
                        let base_dmg = match underwater_damage {
                            Some(uw) if crossed_water => uw,
                            _ => effective_beam_dmg,
                        };
                        let dmg = match def.quad_order {
                            QuadOrder::PreFalloff => base_dmg * damage_mult,
                            QuadOrder::PostFalloff => base_dmg,
                        };
                        let mut dctx = DamageContext::direct(
                            input.shooter,
                            input.origin,
                            tr.endpos,
                            basis.forward,
                            DamageSpec {
                                amount: dmg,
                                knockback: knockback * damage_mult,
                                flags,
                                damage_scale: 1.0,
                                splash: None,
                                means_of_death: 0,
                            },
                        );
                        dctx.attacker_damage_mult = damage_mult;
                        dctx.quad_order = def.quad_order;
                        dctx.knockback_rule = def.knockback_rule;
                        dctx.view_kick_rule = def.view_kick_rule;
                        dctx.time_secs = input.time_secs;
                        let res = evaluate_damage(target, &mut dctx);
                        out.direct_hits.push((eid, res));
                    }
                }
            }
        }
        FireDelivery::Projectile {
            count,
            speed,
            speed_random_max,
            up_velocity,
            aim_up_bias,
            multi_right_vel_offsets,
            multi_right_count,
            direct_damage_random_max,
            crit_chance,
            crit_damage,
            phalanx_dual_frame,
            spread,
            acquire_homing_target,
            spec,
        } => {
            let locked_target = if acquire_homing_target {
                let tp = TraceProfile::point(ContentMask::MASK_SHOT)
                    .with_pass(Some(input.shooter), None);
                let tr = world.trace(muzzle, add3(muzzle, scale3(basis.forward, 8192.0)), &tp);
                tr.entity
                    .filter(|eid| targets.iter().any(|t| t.id == *eid && t.health > 0.0))
            } else {
                None
            };

            for i in 0..count {
                let mut p_spec = *spec;
                let mut launch_angles = aim_angles;
                if phalanx_dual_frame {
                    // Xatrix Phalanx: frame 7 `+1.5°` yaw (`120` splash), frame 8 `-1.5°` yaw (`30` splash).
                    if input.gunframe == 8 {
                        launch_angles.y -= 1.5;
                        if let Some(ref mut sp) = p_spec.splash {
                            sp.max_damage = 30.0;
                        }
                    } else {
                        launch_angles.y += 1.5;
                        if let Some(ref mut sp) = p_spec.splash {
                            sp.max_damage = 120.0;
                        }
                    }
                }

                if direct_damage_random_max > 0.0 {
                    p_spec.direct_damage +=
                        (shooter_state.next_rand_01() * direct_damage_random_max).floor();
                }
                if crit_chance > 0.0 && shooter_state.next_rand_01() < crit_chance {
                    p_spec.direct_damage = crit_damage;
                }

                let lbasis = angle_vectors(launch_angles);
                let mut dir = compute_spread_dir(
                    launch_angles,
                    lbasis.forward,
                    lbasis.right,
                    lbasis.up,
                    spread,
                    i as usize,
                    count as usize,
                    shooter_state,
                );
                if aim_up_bias != 0.0 {
                    dir = normalize3_or_zero(vec3(dir.x, dir.y, dir.z + aim_up_bias));
                }

                let mut launch_speed = speed;
                if speed_random_max > 0.0 {
                    launch_speed += shooter_state.next_rand_01() * speed_random_max;
                }
                if let Some((fuse_secs, throw_speed)) = input.throw_override {
                    if matches!(p_spec.behavior, ProjectileBehavior::TimedGrenade { .. }) {
                        p_spec.lifetime_secs = fuse_secs.max(0.05);
                    }
                    launch_speed = throw_speed;
                }

                let mut vel = scale3(dir, launch_speed);
                if up_velocity != 0.0 {
                    vel = add3(vel, vec3(0.0, 0.0, up_velocity));
                }
                if (i as usize) < (multi_right_count as usize) {
                    vel = sub3(
                        vel,
                        scale3(lbasis.right, multi_right_vel_offsets[i as usize]),
                    );
                }

                out.spawned_projectiles.push(ProjectileSpawn {
                    owner: input.shooter,
                    owner_team: input.shooter_team,
                    origin: muzzle,
                    velocity: vel,
                    angles: launch_angles,
                    avelocity: vec3(0.0, 0.0, 0.0),
                    attacker_damage_mult: damage_mult,
                    locked_target,
                    spec: p_spec,
                });
            }
        }
    }

    out
}

#[allow(clippy::too_many_arguments)]
fn compute_spread_dir(
    angles: Vec3,
    forward: Vec3,
    right: Vec3,
    up: Vec3,
    spread: SpreadLaw,
    pellet_idx: usize,
    total_pellets: usize,
    state: &mut ShooterWeaponState,
) -> Vec3 {
    match spread {
        SpreadLaw::None => forward,
        SpreadLaw::Rectangular {
            h_spread,
            v_spread,
            normalize_dir,
        } => {
            let h = state.next_crandom() * h_spread;
            let v = state.next_crandom() * v_spread;
            let d = add3(add3(forward, scale3(right, h)), scale3(up, v));
            if normalize_dir {
                normalize3_or_zero(d)
            } else {
                d
            }
        }
        SpreadLaw::DualYawFan {
            lobe_deg,
            h_spread,
            v_spread,
        } => {
            let half = total_pellets / 2;
            let mut lobe_angles = angles;
            if pellet_idx < half {
                lobe_angles.y -= lobe_deg;
            } else {
                lobe_angles.y += lobe_deg;
            }
            let lb = angle_vectors(lobe_angles);
            let h = state.next_crandom() * h_spread;
            let v = state.next_crandom() * v_spread;
            normalize3_or_zero(add3(
                add3(lb.forward, scale3(lb.right, h)),
                scale3(lb.up, v),
            ))
        }
        SpreadLaw::PolarDualCrandom { spread: s } => {
            // Exact Q3 `g_weapon.c:173-175` / `g_missile.c:745-747`: two independent `crandom()` draws!
            let angle = state.next_rand_01() * std::f32::consts::TAU;
            let u = angle.sin() * state.next_crandom() * s;
            let r = angle.cos() * state.next_crandom() * s;
            normalize3_or_zero(add3(add3(forward, scale3(right, r)), scale3(up, u)))
        }
    }
}

/// Evaluates `CG_CheckAmmo` + automatic fallback switch when active weapon runs dry.
pub fn check_ammo_and_autoswitch(
    inventory: &mut InventoryState,
) -> (AmmoWarningLevel, Option<&'static str>, Option<WeaponId>) {
    let (level, warn_sound) = inventory.evaluate_ammo_warning();
    let needs_switch = inventory.active_weapon.as_ref().is_some_and(|wid| {
        inventory
            .weapons
            .get(wid)
            .is_some_and(|w| match w.ammo_pool {
                Some(pool) => !inventory.ammo.has_at_least(pool, w.ammo_per_shot),
                None => false,
            })
    });
    let switched = if needs_switch {
        let best = inventory.best_available_weapon();
        if let Some(ref b) = best {
            inventory.active_weapon = Some(b.clone());
        }
        best
    } else {
        None
    };
    (level, warn_sound, switched)
}

// ---------------------------------------------------------------------------
// Complete Parametric Arsenal Presets (Pure Data — Coexist Simultaneously!)
// ---------------------------------------------------------------------------

/// Q1 Axe (`64u`, `20` dmg, `+16z`, frame-3 `+0.2s` hit, `"player/axhit2.wav"` on world).
pub fn q1_axe() -> WeaponDef {
    WeaponDef {
        id: WeaponId::from("q1_axe"),
        display_name: "AXE",
        ammo_pool: None,
        ammo_per_shot: 0,
        low_ammo_fallback: None,
        priority_rank: 10,
        ammo_warning_weight: 0,
        muzzle: MuzzleOriginRule::new(0.0, 0.0, 16.0),
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PostFalloff,
        knockback_rule: KnockbackRule::q1_walk(),
        view_kick_rule: ViewKickRule::q1(),
        no_haste: false,
        timeline: TimelineSpec::discrete_attack(10.0, 1, 4, 3, 0.5),
        delivery: FireDelivery::Melee {
            range: 64.0,
            damage: 20.0,
            zombie_damage: None,
            knockback: 20.0,
            flags: DamageFlags::NONE,
            world_hit_sound: Some("player/axhit2.wav"),
            air_swing_sound: None,
            flesh_hit_sound: None,
            hit_lunge_forward: 0.0,
            hit_lunge_up: 0.0,
            view_shake_deg: 0.0,
            floor_slam: None,
        },
    }
}

/// Q1 Shotgun (`6 * 4`, `+15.2z` + `10*fwd`, `-2` punch).
pub fn q1_shotgun() -> WeaponDef {
    WeaponDef {
        id: WeaponId::from("q1_shotgun"),
        display_name: "SHOTGUN",
        ammo_pool: Some(ammo_pools::SHELLS),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 20,
        ammo_warning_weight: 200,
        muzzle: MuzzleOriginRule::new(10.0, 0.0, 15.2),
        view_kick_pitch: -2.0,
        quad_order: QuadOrder::PostFalloff,
        knockback_rule: KnockbackRule::q1_walk(),
        view_kick_rule: ViewKickRule::q1(),
        no_haste: false,
        timeline: TimelineSpec::discrete_attack(10.0, 1, 6, 1, 0.5),
        delivery: FireDelivery::Hitscan {
            pellets: 6,
            damage_per_pellet: 4.0,
            knockback_per_pellet: 4.0,
            range: 2048.0,
            spread: SpreadLaw::Rectangular {
                h_spread: 0.04,
                v_spread: 0.04,
                normalize_dir: false,
            },
            flags: DamageFlags::BULLET,
            max_pierce: 1,
            tracks_impressive: false,
            surprise_bonus: false,
            same_tick_surprise_bonus: false,
            sp_vertical_climb_deg: 0.0,
            chaingun_spinup: false,
        },
    }
}

/// Q1 Super Shotgun (`14 * 4`, `+15.2z` + `10*fwd`, `-4` punch).
pub fn q1_super_shotgun() -> WeaponDef {
    let mut w = q1_shotgun();
    w.id = WeaponId::from("q1_super_shotgun");
    w.display_name = "SUPER SHOTGUN";
    w.ammo_per_shot = 2;
    w.priority_rank = 40;
    w.view_kick_pitch = -4.0;
    w.timeline = TimelineSpec::discrete_attack(10.0, 1, 6, 1, 0.7);
    if let FireDelivery::Hitscan {
        ref mut pellets,
        ref mut spread,
        ..
    } = w.delivery
    {
        *pellets = 14;
        *spread = SpreadLaw::Rectangular {
            h_spread: 0.14,
            v_spread: 0.08,
            normalize_dir: false,
        };
    }
    w
}

/// Q1 Nailgun (`9` dmg, `+16z`, alternating `±4.0` lateral WITHOUT `converge_dir`, `-2` punch, 10 Hz loop + `0.2s` release lock).
pub fn q1_nailgun() -> WeaponDef {
    let mut muzzle = MuzzleOriginRule::new(0.0, 0.0, 16.0);
    muzzle.lateral_alt_offset = 4.0;
    WeaponDef {
        id: WeaponId::from("q1_nailgun"),
        display_name: "NAILGUN",
        ammo_pool: Some(ammo_pools::NAILS),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 30,
        ammo_warning_weight: 200,
        muzzle,
        view_kick_pitch: -2.0,
        quad_order: QuadOrder::PostFalloff,
        knockback_rule: KnockbackRule::q1_walk(),
        view_kick_rule: ViewKickRule::q1(),
        no_haste: false,
        timeline: TimelineSpec::discrete_loop(10.0, 1, 2, 0.2),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 1000.0,
            speed_random_max: 0.0,
            up_velocity: 0.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "spike",
                ballistic: straight_missile_profile(Some(15.0)),
                behavior: ProjectileBehavior::DirectImpact {
                    ignites_zombies: false,
                },
                direct_damage: 9.0,
                direct_knockback: 9.0,
                direct_flags: DamageFlags::NONE,
                splash: None,
                quad_order: QuadOrder::PostFalloff,
                splash_distance_mode: SplashDistanceMode::AabbCenter,
                splash_falloff_law: SplashFalloffLaw::LinearRate,
                knockback_rule: KnockbackRule::q1_walk(),
                view_kick_rule: ViewKickRule::q1(),
                lifetime_secs: 6.0,
                shootable_health: None,
                means_of_death: 0,
            }),
        },
    }
}

/// Q1 Super Nailgun (`18` dmg, `+16z`, 0 lateral, `-2` punch; Classic `"spike"` vs Rerelease `"super_spike"`).
pub fn q1_super_nailgun() -> WeaponDef {
    q1_super_nailgun_for(false)
}

/// Q1 Super Nailgun parameterized by `is_rerelease` (`"super_spike"` in Rerelease `quakec/weapons.qc:661` vs `"spike"` in Classic `progs106/weapons.qc:618`).
pub fn q1_super_nailgun_for(is_rerelease: bool) -> WeaponDef {
    let mut w = q1_nailgun();
    w.id = WeaponId::from("q1_super_nailgun");
    w.display_name = "SUPER NAILGUN";
    w.ammo_per_shot = 2;
    w.priority_rank = 60;
    w.muzzle.lateral_alt_offset = 0.0;
    if let FireDelivery::Projectile { ref mut spec, .. } = w.delivery {
        spec.kind_name = if is_rerelease { "super_spike" } else { "spike" };
        spec.direct_damage = 18.0;
        spec.direct_knockback = 18.0;
    }
    w
}

/// Q1 Rerelease Super Nailgun (`kind_name: "super_spike"`).
pub fn q1_super_nailgun_rerelease() -> WeaponDef {
    q1_super_nailgun_for(true)
}

/// Q1 Rogue Lava Nailgun (`9` dmg, pierces player armor, ignites zombies).
pub fn q1_lava_nailgun() -> WeaponDef {
    let mut w = q1_nailgun();
    w.id = WeaponId::from("q1_lava_nailgun");
    w.display_name = "LAVA NAILGUN";
    w.ammo_pool = Some(ammo_pools::LAVA_NAILS);
    w.priority_rank = 35;
    if let FireDelivery::Projectile { ref mut spec, .. } = w.delivery {
        spec.kind_name = "lava_spike";
        spec.direct_flags = DamageFlags::PIERCE_PLAYER_ARMOR;
        spec.behavior = ProjectileBehavior::DirectImpact {
            ignites_zombies: true,
        };
    }
    w
}

/// Q1 Rogue `"SUPER LAVA NAILGUN"` (`18` dmg, halves player armor, ignites zombies, falls back at 1 nail).
pub fn q1_super_lava_nailgun() -> WeaponDef {
    let mut w = q1_super_nailgun();
    w.id = WeaponId::from("q1_super_lava_nailgun");
    w.display_name = "SUPER LAVA NAILGUN";
    w.ammo_pool = Some(ammo_pools::LAVA_NAILS);
    w.low_ammo_fallback = Some("q1_lava_nailgun");
    w.priority_rank = 65;
    if let FireDelivery::Projectile { ref mut spec, .. } = w.delivery {
        spec.kind_name = "lava_superspike";
        spec.direct_flags = extra_damage_flags::HALF_ARMOR_RATIO;
        spec.behavior = ProjectileBehavior::DirectImpact {
            ignites_zombies: true,
        };
    }
    w
}

/// Q1 Grenade Launcher (`600` vel + `200` up, `2.5s` fuse, `120` splash / `160` rad).
pub fn q1_grenade_launcher() -> WeaponDef {
    WeaponDef {
        id: WeaponId::from("q1_grenade_launcher"),
        display_name: "GRENADE LAUNCHER",
        ammo_pool: Some(ammo_pools::ROCKETS),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 50,
        ammo_warning_weight: 1000,
        muzzle: MuzzleOriginRule::new(0.0, 0.0, 16.0),
        view_kick_pitch: -2.0,
        quad_order: QuadOrder::PostFalloff,
        knockback_rule: KnockbackRule::q1_walk(),
        view_kick_rule: ViewKickRule::q1(),
        no_haste: false,
        timeline: TimelineSpec::discrete_attack(10.0, 1, 6, 1, 0.6),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 600.0,
            speed_random_max: 0.0,
            up_velocity: 200.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "q1_grenade",
                ballistic: q1_q2_bounce_profile(800.0),
                behavior: ProjectileBehavior::TimedGrenade {
                    detonate_on_actor_hit: true,
                    direct_uses_radius_flag: false,
                },
                direct_damage: 0.0,
                direct_knockback: 0.0,
                direct_flags: DamageFlags::NONE,
                splash: Some(SplashSpec {
                    radius: 160.0,
                    max_damage: 120.0,
                    falloff_per_unit: 0.5,
                    damage_scale: 1.0,
                    self_scale: 0.5,
                    require_dual_los: false,
                    knockback_scale: 1.0,
                }),
                quad_order: QuadOrder::PostFalloff,
                splash_distance_mode: SplashDistanceMode::AabbCenter,
                splash_falloff_law: SplashFalloffLaw::LinearRate,
                knockback_rule: KnockbackRule::q1_walk(),
                view_kick_rule: ViewKickRule::q1(),
                lifetime_secs: 2.5,
                shootable_health: None,
                means_of_death: 0,
            }),
        },
    }
}

/// Q1 Rocket Launcher (`1000` vel, `100 + rand*20` direct + `120` post-falloff splash, `-2` punch).
pub fn q1_rocket_launcher() -> WeaponDef {
    WeaponDef {
        id: WeaponId::from("q1_rocket_launcher"),
        display_name: "ROCKET LAUNCHER",
        ammo_pool: Some(ammo_pools::ROCKETS),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 70,
        ammo_warning_weight: 1000,
        muzzle: MuzzleOriginRule::new(8.0, 0.0, 16.0),
        view_kick_pitch: -2.0,
        quad_order: QuadOrder::PostFalloff,
        knockback_rule: KnockbackRule::q1_walk(),
        view_kick_rule: ViewKickRule::q1(),
        no_haste: false,
        timeline: TimelineSpec::discrete_attack(10.0, 1, 6, 1, 0.8),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 1000.0,
            speed_random_max: 0.0,
            up_velocity: 0.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 20.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "q1_rocket",
                ballistic: straight_missile_profile(Some(15.0)),
                behavior: ProjectileBehavior::DirectImpact {
                    ignites_zombies: false,
                },
                direct_damage: 100.0,
                direct_knockback: 100.0,
                direct_flags: DamageFlags::NONE,
                splash: Some(SplashSpec {
                    radius: 160.0,
                    max_damage: 120.0,
                    falloff_per_unit: 0.5,
                    damage_scale: 1.0,
                    self_scale: 0.5,
                    require_dual_los: false,
                    knockback_scale: 1.0,
                }),
                quad_order: QuadOrder::PostFalloff,
                splash_distance_mode: SplashDistanceMode::AabbCenter,
                splash_falloff_law: SplashFalloffLaw::LinearRate,
                knockback_rule: KnockbackRule::q1_walk(),
                view_kick_rule: ViewKickRule::q1(),
                lifetime_secs: 5.0,
                shootable_health: None,
                means_of_death: 0,
            }),
        },
    }
}

/// Q1 Lightning Gun (`30` dmg, `600u`, unconditional `±16u` 3-ray sweep, underwater `35 * cells` discharge, `-2` punch).
pub fn q1_lightning_gun() -> WeaponDef {
    WeaponDef {
        id: WeaponId::from("q1_lightning_gun"),
        display_name: "LIGHTNING GUN",
        ammo_pool: Some(ammo_pools::CELLS),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 80,
        ammo_warning_weight: 200,
        muzzle: MuzzleOriginRule::new(0.0, 0.0, 16.0),
        view_kick_pitch: -2.0,
        quad_order: QuadOrder::PostFalloff,
        knockback_rule: KnockbackRule::q1_walk(),
        view_kick_rule: ViewKickRule::q1(),
        no_haste: false,
        timeline: TimelineSpec::discrete_loop(10.0, 1, 2, 0.2),
        delivery: FireDelivery::Beam {
            range: 600.0,
            damage: 30.0,
            underwater_damage: None,
            knockback: 30.0,
            flags: DamageFlags::ENERGY,
            q1_three_ray_sweep: true,
            underwater_discharge_per_cell: 35.0,
            beam_sound: Some("weapons/lhit.wav"),
        },
    }
}

/// Hipnotic Laser Cannon (`1000` vel, `18` dmg / 10% `25` crit, bounces, `0.5x` repeat victim, `-1` punch).
pub fn hipnotic_laser_cannon() -> WeaponDef {
    WeaponDef {
        id: WeaponId::from("hipnotic_laser_cannon"),
        display_name: "LASER CANNON",
        ammo_pool: Some(ammo_pools::CELLS),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 75,
        ammo_warning_weight: 200,
        muzzle: MuzzleOriginRule::new(0.0, 0.0, 16.0),
        view_kick_pitch: -1.0,
        quad_order: QuadOrder::PostFalloff,
        knockback_rule: KnockbackRule::q1_walk(),
        view_kick_rule: ViewKickRule::q1(),
        no_haste: false,
        timeline: TimelineSpec::discrete_loop(10.0, 1, 2, 0.2),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 1000.0,
            speed_random_max: 0.0,
            up_velocity: 0.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.10,
            crit_damage: 25.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "hip_laser",
                ballistic: wallbounce_profile(Some(2)),
                behavior: ProjectileBehavior::WallBounceLaser {
                    repeat_victim_scale: 0.5,
                    early_stop_chance: 0.15,
                    stop_sound: Some("enforcer/enfstop.wav"),
                },
                direct_damage: 18.0,
                direct_knockback: 18.0,
                direct_flags: DamageFlags::ENERGY,
                splash: None,
                quad_order: QuadOrder::PostFalloff,
                splash_distance_mode: SplashDistanceMode::AabbCenter,
                splash_falloff_law: SplashFalloffLaw::LinearRate,
                knockback_rule: KnockbackRule::q1_walk(),
                view_kick_rule: ViewKickRule::q1(),
                lifetime_secs: 5.0,
                shootable_health: None,
                means_of_death: 0,
            }),
        },
    }
}

/// Hipnotic Proximity Gun (`600` vel, `2.0s` arming, `95` splash / `135u` rad, `5` HP shootable, `15`-mine cap).
pub fn hipnotic_proximity_gun() -> WeaponDef {
    WeaponDef {
        id: WeaponId::from("hipnotic_proximity_gun"),
        display_name: "PROXIMITY GUN",
        ammo_pool: Some(ammo_pools::ROCKETS),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 52,
        ammo_warning_weight: 1000,
        muzzle: MuzzleOriginRule::new(0.0, 0.0, 16.0),
        view_kick_pitch: -2.0,
        quad_order: QuadOrder::PostFalloff,
        knockback_rule: KnockbackRule::q1_walk(),
        view_kick_rule: ViewKickRule::q1(),
        no_haste: false,
        timeline: TimelineSpec::discrete_attack(10.0, 1, 6, 1, 0.6),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 600.0,
            speed_random_max: 0.0,
            up_velocity: 200.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "proximity_grenade",
                ballistic: q1_q2_bounce_profile(800.0),
                behavior: ProjectileBehavior::ProximityMine {
                    arm_delay_secs: 2.0,
                    trigger_radius: 140.0,
                    trigger_delay_secs: 0.25,
                    require_los: true,
                    triggers_on_owner: true,
                    triggers_on_teammates: true,
                    sticks_to_actors: false,
                    actor_stick_fuse_secs: 0.0,
                    juiced_fuse_secs: 0.0,
                    detonate_in_lava_slime: false,
                    max_active_per_owner: Some(15),
                    is_q3_prox: false,
                },
                direct_damage: 0.0,
                direct_knockback: 0.0,
                direct_flags: DamageFlags::NONE,
                splash: Some(SplashSpec {
                    radius: 135.0,
                    max_damage: 95.0,
                    falloff_per_unit: 0.5,
                    damage_scale: 1.0,
                    self_scale: 0.5,
                    require_dual_los: false,
                    knockback_scale: 1.0,
                }),
                quad_order: QuadOrder::PostFalloff,
                splash_distance_mode: SplashDistanceMode::AabbCenter,
                splash_falloff_law: SplashFalloffLaw::LinearRate,
                knockback_rule: KnockbackRule::q1_walk(),
                view_kick_rule: ViewKickRule::q1(),
                lifetime_secs: 20.0,
                shootable_health: Some(5.0),
                means_of_death: 0,
            }),
        },
    }
}

/// Hipnotic / MG3 Mjolnir (`32u` melee + `80` lightning floor slam; `mg3_combo` enables melee+slam combo).
pub fn hipnotic_mjolnir(mg3_combo: bool) -> WeaponDef {
    WeaponDef {
        id: WeaponId::from(if mg3_combo {
            "mg3_mjolnir"
        } else {
            "hipnotic_mjolnir"
        }),
        display_name: "MJOLNIR",
        ammo_pool: None,
        ammo_per_shot: 0,
        low_ammo_fallback: None,
        priority_rank: 68,
        ammo_warning_weight: 0,
        muzzle: MuzzleOriginRule::new(0.0, 0.0, 16.0),
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PostFalloff,
        knockback_rule: KnockbackRule::q1_walk(),
        view_kick_rule: ViewKickRule::q1(),
        no_haste: false,
        timeline: TimelineSpec::discrete_attack(10.0, 1, 5, 4, 0.7),
        delivery: FireDelivery::Melee {
            range: 32.0,
            damage: 50.0,
            zombie_damage: Some(70.0),
            knockback: 50.0,
            flags: DamageFlags::NONE,
            world_hit_sound: Some("hipweap/mjoltink.wav"),
            air_swing_sound: Some("knight/sword1.wav"),
            flesh_hit_sound: None,
            hit_lunge_forward: 0.0,
            hit_lunge_up: 0.0,
            view_shake_deg: 0.0,
            floor_slam: Some(FloorSlamSpec {
                cell_cost: 15,
                floor_trace_down: 50.0,
                radius: 350.0,
                slam_damage: 80.0,
                slam_cooldown_secs: 1.5,
                allow_with_melee_hit: mg3_combo,
                underwater_discharge_per_cell: 35.0,
            }),
        },
    }
}

/// Rogue Multi-Grenade Launcher (`120` direct hit, else splits into 5 `mini_grenade`s).
pub fn rogue_multi_grenade_launcher() -> WeaponDef {
    let mut w = q1_grenade_launcher();
    w.id = WeaponId::from("rogue_multi_grenade_launcher");
    w.display_name = "MULTI-GRENADE LAUNCHER";
    w.ammo_pool = Some(ammo_pools::MULTI_ROCKETS);
    w.priority_rank = 55;
    if let FireDelivery::Projectile { ref mut spec, .. } = w.delivery {
        spec.kind_name = "multi_grenade";
        spec.direct_damage = 120.0;
        spec.behavior = ProjectileBehavior::ClusterGrenade {
            split_after_secs: 1.0,
            child_count: 5,
            child_splash_damage: 90.0,
            child_splash_radius: 130.0,
            child_fuse_secs: 1.0,
        };
    }
    w
}

/// Rogue Multi-Rocket Launcher (4 spread rockets, aim-ray target lock, `4.0s` fuse explosion).
pub fn rogue_multi_rocket_launcher() -> WeaponDef {
    let mut w = q1_rocket_launcher();
    w.id = WeaponId::from("rogue_multi_rocket_launcher");
    w.display_name = "MULTI-ROCKET LAUNCHER";
    w.ammo_pool = Some(ammo_pools::MULTI_ROCKETS);
    w.priority_rank = 74;
    if let FireDelivery::Projectile {
        ref mut count,
        ref mut multi_right_vel_offsets,
        ref mut multi_right_count,
        ref mut acquire_homing_target,
        ref mut spec,
        ..
    } = w.delivery
    {
        *count = 4;
        *multi_right_vel_offsets = [-80.0, -40.0, 40.0, 80.0];
        *multi_right_count = 4;
        *acquire_homing_target = true;
        spec.kind_name = "multi_rocket";
        spec.direct_damage = 40.0;
        spec.lifetime_secs = 4.0;
        spec.behavior = ProjectileBehavior::HomingMissile {
            turn_rate_rad_per_sec: 4.0,
            explode_on_timeout: true,
            pain_daemon: None,
        };
        if let Some(ref mut sp) = spec.splash {
            sp.max_damage = 60.0;
            sp.radius = 100.0;
        }
    }
    w
}

/// Rogue Plasma Gun (`plasma` ball `0.01 -> 1250` + `50` dmg Quad-scaled arcs to up to 5 targets within `320u`).
pub fn rogue_plasma_gun() -> WeaponDef {
    WeaponDef {
        id: WeaponId::from("rogue_plasma_gun"),
        display_name: "PLASMA GUN",
        ammo_pool: Some(ammo_pools::PLASMA),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 85,
        ammo_warning_weight: 1000,
        muzzle: MuzzleOriginRule::new(8.0, 0.0, 16.0),
        view_kick_pitch: -2.0,
        quad_order: QuadOrder::PostFalloff,
        knockback_rule: KnockbackRule::q1_walk(),
        view_kick_rule: ViewKickRule::q1(),
        no_haste: false,
        timeline: TimelineSpec::discrete_attack(10.0, 1, 6, 1, 0.8),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 10.0,
            speed_random_max: 0.0,
            up_velocity: 0.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "rogue_plasma",
                ballistic: straight_missile_profile(Some(15.0)),
                behavior: ProjectileBehavior::PlasmaArcBall {
                    accel_delay_secs: 0.1,
                    cruise_speed: 1250.0,
                    arc_radius: 320.0,
                    arc_damage: 50.0,
                    max_arc_targets: 5,
                    include_direct_target: true,
                },
                direct_damage: 80.0,
                direct_knockback: 80.0,
                direct_flags: DamageFlags::ENERGY,
                splash: None,
                quad_order: QuadOrder::PostFalloff,
                splash_distance_mode: SplashDistanceMode::AabbCenter,
                splash_falloff_law: SplashFalloffLaw::LinearRate,
                knockback_rule: KnockbackRule::q1_walk(),
                view_kick_rule: ViewKickRule::q1(),
                lifetime_secs: 5.0,
                shootable_health: None,
                means_of_death: 0,
            }),
        },
    }
}

/// Q1 CTF / Rogue Grapple (`hook` pull + chain).
pub fn q1_ctf_grapple() -> WeaponDef {
    WeaponDef {
        id: WeaponId::from("q1_ctf_grapple"),
        display_name: "GRAPPLE",
        ammo_pool: None,
        ammo_per_shot: 0,
        low_ammo_fallback: None,
        priority_rank: 5,
        ammo_warning_weight: 0,
        muzzle: MuzzleOriginRule::new(8.0, 0.0, 16.0),
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PostFalloff,
        knockback_rule: KnockbackRule::q1_walk(),
        view_kick_rule: ViewKickRule::q1(),
        no_haste: false,
        timeline: TimelineSpec::discrete_attack(10.0, 1, 2, 1, 0.2),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 800.0,
            speed_random_max: 0.0,
            up_velocity: 0.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "q1_hook",
                ballistic: straight_missile_profile(None),
                behavior: ProjectileBehavior::GrappleHook {
                    pull_speed: 700.0,
                    hang_distance: 40.0,
                    zero_gravity_hang: false,
                    contact_damage: 10.0,
                },
                direct_damage: 10.0,
                direct_knockback: 0.0,
                direct_flags: DamageFlags::NONE,
                splash: None,
                quad_order: QuadOrder::PostFalloff,
                splash_distance_mode: SplashDistanceMode::AabbCenter,
                splash_falloff_law: SplashFalloffLaw::LinearRate,
                knockback_rule: KnockbackRule::q1_walk(),
                view_kick_rule: ViewKickRule::q1(),
                lifetime_secs: 5.0,
                shootable_health: None,
                means_of_death: 0,
            }),
        },
    }
}

// --- Quake 2 + Xatrix + Rogue + Rerelease + CTF/LMCTF ---

/// Q2 Blaster (Classic SP `10 @ 1000`, Classic DM `15 @ 1000`, Rerelease `15 @ 1500`).
pub fn q2_blaster(is_dm: bool, is_rerelease: bool) -> WeaponDef {
    let damage = if is_dm || is_rerelease { 15.0 } else { 10.0 };
    let speed = if is_rerelease { 1500.0 } else { 1000.0 };
    let qs = if is_rerelease { Some(20.0) } else { None };
    WeaponDef {
        id: WeaponId::from("q2_blaster"),
        display_name: "BLASTER",
        ammo_pool: None,
        ammo_per_shot: 0,
        low_ammo_fallback: None,
        priority_rank: 15,
        ammo_warning_weight: 0,
        muzzle: MuzzleOriginRule::new(24.0, 8.0, 14.0),
        view_kick_pitch: -2.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q2_mass_scaled(),
        view_kick_rule: ViewKickRule::q2(),
        no_haste: false,
        timeline: TimelineSpec::weapon_generic(4, 8, 52, 55, &[19, 32], &[5], qs),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed,
            speed_random_max: 0.0,
            up_velocity: 0.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "blaster_bolt",
                ballistic: straight_missile_profile(None),
                behavior: ProjectileBehavior::DirectImpact {
                    ignites_zombies: false,
                },
                direct_damage: damage,
                direct_knockback: 2.0,
                direct_flags: DamageFlags::ENERGY,
                splash: None,
                quad_order: QuadOrder::PreFalloff,
                splash_distance_mode: SplashDistanceMode::AabbCenter,
                splash_falloff_law: SplashFalloffLaw::LinearRate,
                knockback_rule: KnockbackRule::q2_mass_scaled(),
                view_kick_rule: ViewKickRule::q2(),
                lifetime_secs: 2.0,
                shootable_health: None,
                means_of_death: 0,
            }),
        },
    }
}

/// Q2 Shotgun (`12` pellets × `4` dmg, `kick = 8`, `500/500` or `1000/500`, `2x` surprise).
pub fn q2_shotgun(is_rerelease: bool) -> WeaponDef {
    let qs = if is_rerelease { Some(20.0) } else { None };
    WeaponDef {
        id: WeaponId::from("q2_shotgun"),
        display_name: "Q2 SHOTGUN",
        ammo_pool: Some(ammo_pools::SHELLS),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 25,
        ammo_warning_weight: 1000,
        muzzle: MuzzleOriginRule::new(0.0, 8.0, 14.0),
        view_kick_pitch: -2.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q2_mass_scaled(),
        view_kick_rule: ViewKickRule::q2(),
        no_haste: false,
        timeline: TimelineSpec::weapon_generic(7, 18, 36, 39, &[22, 28, 34], &[8], qs),
        delivery: FireDelivery::Hitscan {
            pellets: 12,
            damage_per_pellet: 4.0,
            knockback_per_pellet: 8.0,
            range: 8192.0,
            spread: SpreadLaw::Rectangular {
                h_spread: 500.0 / 8192.0,
                v_spread: 500.0 / 8192.0,
                normalize_dir: true,
            },
            flags: DamageFlags::BULLET,
            max_pierce: 1,
            tracks_impressive: false,
            surprise_bonus: true,
            same_tick_surprise_bonus: is_rerelease,
            sp_vertical_climb_deg: 0.0,
            chaingun_spinup: false,
        },
    }
}

/// Q2 Super Shotgun (`20` pellets × `6` dmg, `kick = 12`, dual yaw fan lobes `-5°`/`+5°`, `2x` surprise).
pub fn q2_super_shotgun(is_rerelease: bool) -> WeaponDef {
    let qs = if is_rerelease { Some(20.0) } else { None };
    WeaponDef {
        id: WeaponId::from("q2_super_shotgun"),
        display_name: "Q2 SUPER SHOTGUN",
        ammo_pool: Some(ammo_pools::SHELLS),
        ammo_per_shot: 2,
        low_ammo_fallback: None,
        priority_rank: 45,
        ammo_warning_weight: 1000,
        muzzle: MuzzleOriginRule::new(0.0, 8.0, 14.0),
        view_kick_pitch: -2.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q2_mass_scaled(),
        view_kick_rule: ViewKickRule::q2(),
        no_haste: false,
        timeline: TimelineSpec::weapon_generic(6, 17, 57, 61, &[29, 42, 57], &[7], qs),
        delivery: FireDelivery::Hitscan {
            pellets: 20,
            damage_per_pellet: 6.0,
            knockback_per_pellet: 12.0,
            range: 8192.0,
            spread: SpreadLaw::DualYawFan {
                lobe_deg: 5.0,
                h_spread: 1000.0 / 8192.0,
                v_spread: 500.0 / 8192.0,
            },
            flags: DamageFlags::BULLET,
            max_pierce: 1,
            tracks_impressive: false,
            surprise_bonus: true,
            same_tick_surprise_bonus: is_rerelease,
            sp_vertical_climb_deg: 0.0,
            chaingun_spinup: false,
        },
    }
}

/// Q2 Machinegun (`8` dmg, SP vertical climb `machinegun_shots * -1.5°` disabled in DM/Rerelease).
pub fn q2_machinegun(is_dm: bool, is_rerelease: bool) -> WeaponDef {
    let qs = if is_rerelease { Some(20.0) } else { None };
    WeaponDef {
        id: WeaponId::from("q2_machinegun"),
        display_name: "Q2 MACHINEGUN",
        ammo_pool: Some(ammo_pools::BULLETS),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 38,
        ammo_warning_weight: 200,
        muzzle: MuzzleOriginRule::new(0.0, 8.0, 14.0),
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q2_mass_scaled(),
        view_kick_rule: ViewKickRule::q2(),
        no_haste: false,
        timeline: TimelineSpec::weapon_generic(3, 5, 45, 49, &[23, 45], &[4, 5], qs)
            .with_generic_extras(None, Some((6, 4)), None),
        delivery: FireDelivery::Hitscan {
            pellets: 1,
            damage_per_pellet: 8.0,
            knockback_per_pellet: 2.0,
            range: 8192.0,
            spread: SpreadLaw::Rectangular {
                h_spread: 300.0 / 8192.0,
                v_spread: 500.0 / 8192.0,
                normalize_dir: true,
            },
            flags: DamageFlags::BULLET,
            max_pierce: 1,
            tracks_impressive: false,
            surprise_bonus: true,
            same_tick_surprise_bonus: is_rerelease,
            sp_vertical_climb_deg: if !is_dm && !is_rerelease { -1.5 } else { 0.0 },
            chaingun_spinup: false,
        },
    }
}

/// Q2 Chaingun (`1..3` spinup shots/frame, `8` SP / `6` DM).
pub fn q2_chaingun(is_dm: bool, is_rerelease: bool) -> WeaponDef {
    let qs = if is_rerelease { Some(20.0) } else { None };
    WeaponDef {
        id: WeaponId::from("q2_chaingun"),
        display_name: "Q2 CHAINGUN",
        ammo_pool: Some(ammo_pools::BULLETS),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 58,
        ammo_warning_weight: 200,
        muzzle: MuzzleOriginRule::new(0.0, 8.0, 14.0),
        view_kick_pitch: -1.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q2_mass_scaled(),
        view_kick_rule: ViewKickRule::q2(),
        no_haste: false,
        timeline: TimelineSpec::weapon_generic(
            4,
            31,
            61,
            64,
            &[38, 43, 51, 61],
            &[
                5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21,
            ],
            qs,
        )
        .with_generic_extras(None, Some((22, 15)), Some(22)),
        delivery: FireDelivery::Hitscan {
            pellets: 1,
            damage_per_pellet: if is_dm { 6.0 } else { 8.0 },
            knockback_per_pellet: 2.0,
            range: 8192.0,
            spread: SpreadLaw::Rectangular {
                h_spread: 300.0 / 8192.0,
                v_spread: 500.0 / 8192.0,
                normalize_dir: true,
            },
            flags: DamageFlags::BULLET,
            max_pierce: 1,
            tracks_impressive: false,
            surprise_bonus: true,
            same_tick_surprise_bonus: is_rerelease,
            sp_vertical_climb_deg: 0.0,
            chaingun_spinup: true,
        },
    }
}

/// Q2 Hand Grenade (`3.2s` cook, `400..800` speed, `125` dmg, `165` radius).
pub fn q2_hand_grenade(is_rerelease: bool) -> WeaponDef {
    let qs = if is_rerelease { Some(20.0) } else { None };
    WeaponDef {
        id: WeaponId::from("q2_hand_grenade"),
        display_name: "HAND GRENADE",
        ammo_pool: Some(ammo_pools::GRENADES),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 32,
        ammo_warning_weight: 1000,
        muzzle: MuzzleOriginRule::new(8.0, 8.0, 14.0),
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q2_mass_scaled(),
        view_kick_rule: ViewKickRule::q2(),
        no_haste: false,
        timeline: TimelineSpec::throw_generic(3.2, 400.0, 800.0, true, qs),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 400.0,
            speed_random_max: 0.0,
            up_velocity: 200.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "q2_hand_grenade",
                ballistic: q1_q2_bounce_profile(800.0),
                behavior: ProjectileBehavior::TimedGrenade {
                    detonate_on_actor_hit: true,
                    direct_uses_radius_flag: true,
                },
                direct_damage: 125.0,
                direct_knockback: 125.0,
                direct_flags: DamageFlags::RADIUS,
                splash: Some(SplashSpec {
                    radius: 165.0,
                    max_damage: 125.0,
                    falloff_per_unit: 0.5,
                    damage_scale: 1.0,
                    self_scale: 0.5,
                    require_dual_los: false,
                    knockback_scale: 1.0,
                }),
                quad_order: QuadOrder::PreFalloff,
                splash_distance_mode: SplashDistanceMode::AabbCenter,
                splash_falloff_law: SplashFalloffLaw::LinearRate,
                knockback_rule: KnockbackRule::q2_mass_scaled(),
                view_kick_rule: ViewKickRule::q2(),
                lifetime_secs: 3.0,
                shootable_health: None,
                means_of_death: 0,
            }),
        },
    }
}

/// Q2 Grenade Launcher (`600` vel, `120` dmg, `160` radius, `2.5s` fuse).
pub fn q2_grenade_launcher(is_rerelease: bool) -> WeaponDef {
    let qs = if is_rerelease { Some(20.0) } else { None };
    WeaponDef {
        id: WeaponId::from("q2_grenade_launcher"),
        display_name: "Q2 GRENADE LAUNCHER",
        ammo_pool: Some(ammo_pools::GRENADES),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 52,
        ammo_warning_weight: 1000,
        muzzle: MuzzleOriginRule::new(8.0, 8.0, 14.0),
        view_kick_pitch: -2.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q2_mass_scaled(),
        view_kick_rule: ViewKickRule::q2(),
        no_haste: false,
        timeline: TimelineSpec::weapon_generic(5, 16, 59, 64, &[34, 51, 59], &[6], qs),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 600.0,
            speed_random_max: 0.0,
            up_velocity: 200.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "q2_grenade",
                ballistic: q1_q2_bounce_profile(800.0),
                behavior: ProjectileBehavior::TimedGrenade {
                    detonate_on_actor_hit: true,
                    direct_uses_radius_flag: true,
                },
                direct_damage: 120.0,
                direct_knockback: 120.0,
                direct_flags: DamageFlags::RADIUS,
                splash: Some(SplashSpec {
                    radius: 160.0,
                    max_damage: 120.0,
                    falloff_per_unit: 0.5,
                    damage_scale: 1.0,
                    self_scale: 0.5,
                    require_dual_los: false,
                    knockback_scale: 1.0,
                }),
                quad_order: QuadOrder::PreFalloff,
                splash_distance_mode: SplashDistanceMode::AabbCenter,
                splash_falloff_law: SplashFalloffLaw::LinearRate,
                knockback_rule: KnockbackRule::q2_mass_scaled(),
                view_kick_rule: ViewKickRule::q2(),
                lifetime_secs: 2.5,
                shootable_health: None,
                means_of_death: 0,
            }),
        },
    }
}

/// Q2 Rocket Launcher (`650` vel, `100..120` direct + `120` splash / `120` radius).
pub fn q2_rocket_launcher(is_rerelease: bool) -> WeaponDef {
    let qs = if is_rerelease { Some(20.0) } else { None };
    WeaponDef {
        id: WeaponId::from("q2_rocket_launcher"),
        display_name: "Q2 ROCKET LAUNCHER",
        ammo_pool: Some(ammo_pools::ROCKETS),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 72,
        ammo_warning_weight: 1000,
        muzzle: MuzzleOriginRule::new(8.0, 8.0, 14.0),
        view_kick_pitch: -2.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q2_mass_scaled(),
        view_kick_rule: ViewKickRule::q2(),
        no_haste: false,
        timeline: TimelineSpec::weapon_generic(4, 12, 50, 54, &[25, 33, 42, 50], &[5], qs),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 650.0,
            speed_random_max: 0.0,
            up_velocity: 0.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 20.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "q2_rocket",
                ballistic: straight_missile_profile(None),
                behavior: ProjectileBehavior::DirectImpact {
                    ignites_zombies: false,
                },
                direct_damage: 100.0,
                direct_knockback: 100.0,
                direct_flags: DamageFlags::NONE,
                splash: Some(SplashSpec {
                    radius: 120.0,
                    max_damage: 120.0,
                    falloff_per_unit: 0.5,
                    damage_scale: 1.0,
                    self_scale: 0.5,
                    require_dual_los: false,
                    knockback_scale: 1.0,
                }),
                quad_order: QuadOrder::PreFalloff,
                splash_distance_mode: SplashDistanceMode::AabbCenter,
                splash_falloff_law: SplashFalloffLaw::LinearRate,
                knockback_rule: KnockbackRule::q2_mass_scaled(),
                view_kick_rule: ViewKickRule::q2(),
                lifetime_secs: 12.0,
                shootable_health: None,
                means_of_death: 0,
            }),
        },
    }
}

/// Q2 Hyperblaster (`20` SP / `15` DM, `1000` vel, rotating barrel spin).
pub fn q2_hyperblaster(is_dm: bool, is_rerelease: bool) -> WeaponDef {
    let qs = if is_rerelease { Some(20.0) } else { None };
    let mut muzzle = MuzzleOriginRule::new(24.0, 8.0, 14.0);
    muzzle.rotating_barrel_radius = 4.0;
    muzzle.rotating_barrel_horizontal = is_rerelease;
    WeaponDef {
        id: WeaponId::from("q2_hyperblaster"),
        display_name: "HYPERBLASTER",
        ammo_pool: Some(ammo_pools::CELLS),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 66,
        ammo_warning_weight: 200,
        muzzle,
        view_kick_pitch: -1.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q2_mass_scaled(),
        view_kick_rule: ViewKickRule::q2(),
        no_haste: false,
        timeline: TimelineSpec::weapon_generic(5, 20, 49, 53, &[], &[6, 7, 8, 9, 10, 11], qs)
            .with_generic_extras(None, Some((12, 6)), Some(12)),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 1000.0,
            speed_random_max: 0.0,
            up_velocity: 0.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "hyperblaster_bolt",
                ballistic: straight_missile_profile(None),
                behavior: ProjectileBehavior::DirectImpact {
                    ignites_zombies: false,
                },
                direct_damage: if is_dm { 15.0 } else { 20.0 },
                direct_knockback: 2.0,
                direct_flags: DamageFlags::ENERGY,
                splash: None,
                quad_order: QuadOrder::PreFalloff,
                splash_distance_mode: SplashDistanceMode::AabbCenter,
                splash_falloff_law: SplashFalloffLaw::LinearRate,
                knockback_rule: KnockbackRule::q2_mass_scaled(),
                view_kick_rule: ViewKickRule::q2(),
                lifetime_secs: 2.0,
                shootable_health: None,
                means_of_death: 0,
            }),
        },
    }
}

/// Q2 Railgun (`150` SP / `100` DM; Rerelease SP `125`, pierce loop up to `8192u`).
pub fn q2_railgun(is_dm: bool, is_rerelease: bool) -> WeaponDef {
    let (damage, kick) = if is_dm {
        (100.0, 200.0)
    } else if is_rerelease {
        (125.0, 225.0)
    } else {
        (150.0, 250.0)
    };
    let qs = if is_rerelease { Some(20.0) } else { None };
    WeaponDef {
        id: WeaponId::from("q2_railgun"),
        display_name: "Q2 RAILGUN",
        ammo_pool: Some(ammo_pools::SLUGS),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 88,
        ammo_warning_weight: 1000,
        muzzle: MuzzleOriginRule::new(0.0, 7.0, 14.0),
        view_kick_pitch: -3.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q2_mass_scaled(),
        view_kick_rule: ViewKickRule::q2(),
        no_haste: false,
        timeline: TimelineSpec::weapon_generic(3, 18, 56, 61, &[56], &[4], qs),
        delivery: FireDelivery::Hitscan {
            pellets: 1,
            damage_per_pellet: damage,
            knockback_per_pellet: kick,
            range: 8192.0,
            spread: SpreadLaw::None,
            flags: DamageFlags::NONE,
            max_pierce: 16,
            tracks_impressive: false,
            surprise_bonus: true,
            same_tick_surprise_bonus: is_rerelease,
            sp_vertical_climb_deg: 0.0,
            chaingun_spinup: false,
        },
    }
}

/// Q2 BFG10K (`50` cells, `&[9, 17]` fire frames, `200` direct + `256u` lasers + dual-LOS `bfg_explode`).
pub fn q2_bfg10k(is_dm: bool, is_rerelease: bool) -> WeaponDef {
    let qs = if is_rerelease { Some(20.0) } else { None };
    WeaponDef {
        id: WeaponId::from("q2_bfg10k"),
        display_name: "Q2 BFG10K",
        ammo_pool: Some(ammo_pools::CELLS),
        ammo_per_shot: 50,
        low_ammo_fallback: None,
        priority_rank: 95,
        ammo_warning_weight: 1000,
        muzzle: MuzzleOriginRule::new(8.0, 8.0, 14.0),
        view_kick_pitch: if is_rerelease { -20.0 } else { -40.0 },
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q2_mass_scaled(),
        view_kick_rule: ViewKickRule::q2(),
        no_haste: false,
        timeline: TimelineSpec::weapon_generic(8, 32, 55, 58, &[39, 45, 50, 55], &[9, 17], qs)
            .with_generic_extras(Some(9), None, None),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 400.0,
            speed_random_max: 0.0,
            up_velocity: 0.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "q2_bfg_ball",
                ballistic: straight_missile_profile(None),
                behavior: ProjectileBehavior::Bfg10kBall {
                    laser_interval_secs: 0.1,
                    laser_scan_radius: 256.0,
                    laser_ray_range: 2048.0,
                    laser_damage: if is_dm { 5.0 } else { 10.0 },
                    core_splash_damage: 200.0,
                    core_splash_radius: 100.0,
                    explode_delay_secs: 0.1,
                    explode_damage: if is_dm { 200.0 } else { 500.0 },
                    explode_radius: 1000.0,
                    slide_along_walls: is_rerelease,
                },
                direct_damage: 200.0,
                direct_knockback: 0.0,
                direct_flags: DamageFlags::NONE,
                splash: None,
                quad_order: QuadOrder::PreFalloff,
                splash_distance_mode: SplashDistanceMode::AabbCenter,
                splash_falloff_law: SplashFalloffLaw::SqrtRadius,
                knockback_rule: KnockbackRule::q2_mass_scaled(),
                view_kick_rule: ViewKickRule::q2(),
                lifetime_secs: 20.0,
                shootable_health: None,
                means_of_death: 0,
            }),
        },
    }
}

/// Q2 Xatrix Ion Ripper (`boomer` unlimited wall-reflect for `3.0s`, `DAMAGE_ENERGY`).
pub fn q2_xatrix_ion_ripper(is_dm: bool, is_rerelease: bool) -> WeaponDef {
    let qs = if is_rerelease { Some(20.0) } else { None };
    let timeline = if is_rerelease {
        TimelineSpec::weapon_generic(5, 7, 36, 39, &[36], &[6], qs)
    } else {
        TimelineSpec::weapon_generic(4, 6, 36, 39, &[36], &[5], qs)
    };
    WeaponDef {
        id: WeaponId::from("q2_xatrix_ion_ripper"),
        display_name: "ION RIPPER",
        ammo_pool: Some(ammo_pools::CELLS),
        ammo_per_shot: 2,
        low_ammo_fallback: None,
        priority_rank: 67,
        ammo_warning_weight: 200,
        muzzle: MuzzleOriginRule::new(16.0, 7.0, 14.0),
        view_kick_pitch: -2.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q2_mass_scaled(),
        view_kick_rule: ViewKickRule::q2(),
        no_haste: false,
        timeline,
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 500.0,
            speed_random_max: 0.0,
            up_velocity: 0.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "boomer",
                ballistic: wallbounce_profile(None),
                behavior: ProjectileBehavior::WallBounceLaser {
                    repeat_victim_scale: 1.0,
                    early_stop_chance: 0.0,
                    stop_sound: None,
                },
                direct_damage: if is_dm { 30.0 } else { 50.0 },
                direct_knockback: if is_dm { 40.0 } else { 60.0 },
                direct_flags: DamageFlags::ENERGY,
                splash: None,
                quad_order: QuadOrder::PreFalloff,
                splash_distance_mode: SplashDistanceMode::AabbCenter,
                splash_falloff_law: SplashFalloffLaw::LinearRate,
                knockback_rule: KnockbackRule::q2_mass_scaled(),
                view_kick_rule: ViewKickRule::q2(),
                lifetime_secs: 3.0,
                shootable_health: None,
                means_of_death: 0,
            }),
        },
    }
}

/// Q2 Xatrix Phalanx (dual mag-slug rockets on frames 7 `+1.5° / 120` & 8 `-1.5° / 30`, `70..80` direct, `725` vel).
pub fn q2_xatrix_phalanx(is_rerelease: bool) -> WeaponDef {
    let qs = if is_rerelease { Some(20.0) } else { None };
    WeaponDef {
        id: WeaponId::from("q2_xatrix_phalanx"),
        display_name: "PHALANX",
        ammo_pool: Some(ammo_pools::MAG_SLUGS),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 86,
        ammo_warning_weight: 1000,
        muzzle: MuzzleOriginRule::new(0.0, 8.0, 14.0),
        view_kick_pitch: -2.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q2_mass_scaled(),
        view_kick_rule: ViewKickRule::q2(),
        no_haste: false,
        timeline: TimelineSpec::weapon_generic(5, 20, 58, 63, &[29, 42, 55], &[7, 8], qs),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 725.0,
            speed_random_max: 0.0,
            up_velocity: 0.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 10.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: true,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "phalanx_plasma",
                ballistic: straight_missile_profile(None),
                behavior: ProjectileBehavior::DirectImpact {
                    ignites_zombies: false,
                },
                direct_damage: 70.0,
                direct_knockback: 70.0,
                direct_flags: DamageFlags::ENERGY,
                splash: Some(SplashSpec {
                    radius: 120.0,
                    max_damage: 120.0,
                    falloff_per_unit: 0.5,
                    damage_scale: 1.0,
                    self_scale: 0.5,
                    require_dual_los: false,
                    knockback_scale: 1.0,
                }),
                quad_order: QuadOrder::PreFalloff,
                splash_distance_mode: SplashDistanceMode::AabbCenter,
                splash_falloff_law: SplashFalloffLaw::LinearRate,
                knockback_rule: KnockbackRule::q2_mass_scaled(),
                view_kick_rule: ViewKickRule::q2(),
                lifetime_secs: 8000.0 / 725.0,
                shootable_health: None,
                means_of_death: 0,
            }),
        },
    }
}

/// Q2 Xatrix Trap (Classic `3.2s` `400..800` `32u` vs Rerelease `5.0s` `300..700` `48u` `20` HP `no_haste`).
pub fn q2_xatrix_trap(is_dm: bool, is_rerelease: bool) -> WeaponDef {
    let qs = if is_rerelease { Some(20.0) } else { None };
    let timeline = if is_rerelease {
        TimelineSpec::throw_generic(5.0, 300.0, 700.0, false, qs)
    } else {
        TimelineSpec::throw_generic(3.2, 400.0, 800.0, true, qs)
    };
    WeaponDef {
        id: WeaponId::from("q2_xatrix_trap"),
        display_name: "TRAP",
        ammo_pool: Some(ammo_pools::TRAP),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 34,
        ammo_warning_weight: 1000,
        muzzle: MuzzleOriginRule::new(8.0, 8.0, 14.0),
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q2_mass_scaled(),
        view_kick_rule: ViewKickRule::q2(),
        no_haste: is_rerelease,
        timeline,
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: if is_rerelease { 300.0 } else { 400.0 },
            speed_random_max: 0.0,
            up_velocity: 200.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "weapon_trap",
                ballistic: q1_q2_bounce_profile(800.0),
                behavior: ProjectileBehavior::VortexTrap {
                    arm_delay_secs: 1.0,
                    suction_radius: 256.0,
                    capture_radius: if is_rerelease { 48.0 } else { 32.0 },
                    pull_speed: 400.0,
                    mass_limit: 400.0,
                    chew_duration_secs: 2.3,
                    foodcube_mass_divisor: if is_dm { 4.0 } else { 10.0 },
                },
                direct_damage: 0.0,
                direct_knockback: 0.0,
                direct_flags: DamageFlags::NONE,
                splash: None,
                quad_order: QuadOrder::PreFalloff,
                splash_distance_mode: SplashDistanceMode::AabbCenter,
                splash_falloff_law: SplashFalloffLaw::LinearRate,
                knockback_rule: KnockbackRule::q2_mass_scaled(),
                view_kick_rule: ViewKickRule::q2(),
                lifetime_secs: 30.0,
                shootable_health: if is_rerelease { Some(20.0) } else { None },
                means_of_death: 0,
            }),
        },
    }
}

/// Q2 Rogue Chainfist (`15`/`30` @ `64u` `+75` lunge `50` kb Classic vs `7`/`15` @ `24u` `7..32` continuous `0` lunge `100` kb `no_haste` Rerelease).
pub fn q2_rogue_chainfist(is_dm: bool, is_rerelease: bool) -> WeaponDef {
    let qs = if is_rerelease { Some(20.0) } else { None };
    let (range, dmg, kb, lunge, fire_frames) = if is_rerelease {
        (
            24.0,
            if is_dm { 15.0 } else { 7.0 },
            100.0,
            0.0,
            &[
                7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27,
                28, 29, 30, 31,
            ][..],
        )
    } else {
        (
            64.0,
            if is_dm { 30.0 } else { 15.0 },
            50.0,
            75.0,
            &[8, 9, 16, 17, 18, 30, 31][..],
        )
    };
    WeaponDef {
        id: WeaponId::from("q2_rogue_chainfist"),
        display_name: "CHAINFIST",
        ammo_pool: None,
        ammo_per_shot: 0,
        low_ammo_fallback: None,
        priority_rank: 12,
        ammo_warning_weight: 0,
        muzzle: MuzzleOriginRule::new(0.0, 0.0, 14.0),
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q2_mass_scaled(),
        view_kick_rule: ViewKickRule::q2(),
        no_haste: is_rerelease,
        timeline: TimelineSpec::weapon_generic(4, 32, 57, 60, &[], fire_frames, qs),
        delivery: FireDelivery::Melee {
            range,
            damage: dmg,
            zombie_damage: None,
            knockback: kb,
            flags: extra_damage_flags::DESTROY_ARMOR,
            world_hit_sound: Some("weapons/sawhit.wav"),
            air_swing_sound: Some("weapons/sawidle.wav"),
            flesh_hit_sound: Some("weapons/sawhit.wav"),
            hit_lunge_forward: lunge,
            hit_lunge_up: lunge,
            view_shake_deg: 2.5,
            floor_slam: None,
        },
    }
}

/// Q2 Rogue ETF Rifle (`flechette`, `750` Classic / `1150` Rerelease vel, `NO_REG_ARMOR`).
pub fn q2_rogue_etf_rifle(is_rerelease: bool) -> WeaponDef {
    let qs = if is_rerelease { Some(20.0) } else { None };
    let mut muzzle = MuzzleOriginRule::new(15.0, 7.0, 14.0);
    muzzle.lateral_alt_offset = 1.0;
    WeaponDef {
        id: WeaponId::from("q2_rogue_etf_rifle"),
        display_name: "ETF RIFLE",
        ammo_pool: Some(ammo_pools::FLECHETTES),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 54,
        ammo_warning_weight: 200,
        muzzle,
        view_kick_pitch: -0.5,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q2_mass_scaled(),
        view_kick_rule: ViewKickRule::q2(),
        no_haste: false,
        timeline: TimelineSpec::weapon_generic(4, 7, 37, 41, &[18, 28], &[6, 7], qs)
            .with_generic_extras(None, Some((8, 6)), None),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: if is_rerelease { 1150.0 } else { 750.0 },
            speed_random_max: 0.0,
            up_velocity: 0.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "flechette",
                ballistic: straight_missile_profile(None),
                behavior: ProjectileBehavior::DirectImpact {
                    ignites_zombies: false,
                },
                direct_damage: 10.0,
                direct_knockback: 2.0,
                direct_flags: extra_damage_flags::NO_REG_ARMOR,
                splash: None,
                quad_order: QuadOrder::PreFalloff,
                splash_distance_mode: SplashDistanceMode::AabbCenter,
                splash_falloff_law: SplashFalloffLaw::LinearRate,
                knockback_rule: KnockbackRule::q2_mass_scaled(),
                view_kick_rule: ViewKickRule::q2(),
                lifetime_secs: 6.0,
                shootable_health: None,
                means_of_death: 0,
            }),
        },
    }
}

/// Q2 Rogue Prox Launcher (`96u` trigger box, `0.5s` delay, `192u` radius, `90` dmg, `20` HP shootable).
pub fn q2_rogue_prox_launcher(is_rerelease: bool) -> WeaponDef {
    let qs = if is_rerelease { Some(20.0) } else { None };
    WeaponDef {
        id: WeaponId::from("q2_rogue_prox_launcher"),
        display_name: "PROX LAUNCHER",
        ammo_pool: Some(ammo_pools::PROX),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 53,
        ammo_warning_weight: 1000,
        muzzle: MuzzleOriginRule::new(8.0, 8.0, 14.0),
        view_kick_pitch: -2.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q2_mass_scaled(),
        view_kick_rule: ViewKickRule::q2(),
        no_haste: false,
        timeline: TimelineSpec::weapon_generic(5, 16, 59, 64, &[34, 51, 59], &[6], qs),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 600.0,
            speed_random_max: 0.0,
            up_velocity: 200.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "q2_prox_mine",
                ballistic: q1_q2_bounce_profile(800.0),
                behavior: ProjectileBehavior::ProximityMine {
                    arm_delay_secs: 0.5,
                    trigger_radius: 96.0,
                    trigger_delay_secs: 0.5,
                    require_los: false,
                    triggers_on_owner: false,
                    triggers_on_teammates: false,
                    sticks_to_actors: false,
                    actor_stick_fuse_secs: 0.0,
                    juiced_fuse_secs: 0.0,
                    detonate_in_lava_slime: true,
                    max_active_per_owner: None,
                    is_q3_prox: false,
                },
                direct_damage: 0.0,
                direct_knockback: 0.0,
                direct_flags: DamageFlags::RADIUS,
                splash: Some(SplashSpec {
                    radius: 192.0,
                    max_damage: 90.0,
                    falloff_per_unit: 0.5,
                    damage_scale: 1.0,
                    self_scale: 0.5,
                    require_dual_los: false,
                    knockback_scale: 1.0,
                }),
                quad_order: QuadOrder::PreFalloff,
                splash_distance_mode: SplashDistanceMode::AabbCenter,
                splash_falloff_law: SplashFalloffLaw::LinearRate,
                knockback_rule: KnockbackRule::q2_mass_scaled(),
                view_kick_rule: ViewKickRule::q2(),
                lifetime_secs: 45.0,
                shootable_health: Some(20.0),
                means_of_death: 0,
            }),
        },
    }
}

/// Q2 Rogue Plasma Beam (`heatbeam` `15.0` dmg in BOTH SP & DM, `7.0` underwater, `30.0` SP / `75.0` DM kb, `1` cell `(8,12,42,47)` Rerelease vs `2` cells `(8,12,39,44)` Classic).
pub fn q2_rogue_plasma_beam(is_dm: bool, is_rerelease: bool) -> WeaponDef {
    let qs = if is_rerelease { Some(20.0) } else { None };
    let (idle_last, deactivate_last) = if is_rerelease { (42, 47) } else { (39, 44) };
    WeaponDef {
        id: WeaponId::from("q2_rogue_plasma_beam"),
        display_name: "PLASMA BEAM",
        ammo_pool: Some(ammo_pools::CELLS),
        ammo_per_shot: if is_rerelease { 1 } else { 2 },
        low_ammo_fallback: None,
        priority_rank: 79,
        ammo_warning_weight: 200,
        muzzle: MuzzleOriginRule::new(7.0, 2.0, 14.0),
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q2_mass_scaled(),
        view_kick_rule: ViewKickRule::q2(),
        no_haste: false,
        timeline: TimelineSpec::weapon_generic(
            8,
            12,
            idle_last,
            deactivate_last,
            &[35],
            &[9, 10, 11, 12],
            qs,
        )
        .with_generic_extras(None, Some((13, 9)), None),
        delivery: FireDelivery::Beam {
            range: 8192.0,
            damage: 15.0,
            underwater_damage: Some(7.0),
            knockback: if is_dm { 75.0 } else { 30.0 },
            flags: DamageFlags::ENERGY,
            q1_three_ray_sweep: false,
            underwater_discharge_per_cell: 0.0,
            beam_sound: Some("weapons/bfg__l1a.wav"),
        },
    }
}

/// Q2 Rogue Disruptor (`tracker`: Rerelease `6` DoT ticks `20 x 6 = 120` total vs Classic `135` SP / `45` DM instant).
pub fn q2_rogue_disruptor(is_dm: bool, is_rerelease: bool) -> WeaponDef {
    let qs = if is_rerelease { Some(20.0) } else { None };
    let (direct_dmg, pain_daemon) = if is_rerelease {
        (
            120.0,
            Some(crate::projectiles::PainDaemonSpec {
                ticks: 6,
                interval_secs: 0.1,
                damage_per_tick: 20.0,
                auto_gib_on_kill: true,
                ground_pop_z_vel: 140.0,
            }),
        )
    } else {
        (if is_dm { 45.0 } else { 135.0 }, None)
    };
    WeaponDef {
        id: WeaponId::from("q2_rogue_disruptor"),
        display_name: "DISRUPTOR",
        ammo_pool: Some(ammo_pools::DISRUPTOR),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 92,
        ammo_warning_weight: 1000,
        muzzle: MuzzleOriginRule::new(24.0, 8.0, 14.0),
        view_kick_pitch: -2.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q2_mass_scaled(),
        view_kick_rule: ViewKickRule::q2(),
        no_haste: false,
        timeline: TimelineSpec::weapon_generic(4, 9, 29, 34, &[14, 19, 23], &[5], qs),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 1000.0,
            speed_random_max: 0.0,
            up_velocity: 0.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: true,
            spec: Box::new(ProjectileSpec {
                kind_name: "tracker",
                ballistic: straight_missile_profile(None),
                behavior: ProjectileBehavior::HomingMissile {
                    turn_rate_rad_per_sec: 8.0,
                    explode_on_timeout: false,
                    pain_daemon,
                },
                direct_damage: direct_dmg,
                direct_knockback: 0.0,
                direct_flags: disruptor_damage_flags(),
                splash: None,
                quad_order: QuadOrder::PreFalloff,
                splash_distance_mode: SplashDistanceMode::AabbCenter,
                splash_falloff_law: SplashFalloffLaw::LinearRate,
                knockback_rule: KnockbackRule::q2_mass_scaled(),
                view_kick_rule: ViewKickRule::q2(),
                lifetime_secs: 5.0,
                shootable_health: None,
                means_of_death: 0,
            }),
        },
    }
}

/// Q2 Rogue Tesla (`tesla` floor-settling arc mine, `3.0s` arm delay, `50` SP / `20` DM HP Rerelease vs `30` Classic, `no_haste`).
pub fn q2_rogue_tesla(is_rerelease: bool) -> WeaponDef {
    q2_rogue_tesla_for(false, is_rerelease)
}

/// Q2 Rogue Tesla parameterized by `(is_dm, is_rerelease)` (`50.0` SP / `20.0` DM shootable HP in Rerelease vs `30.0` Classic).
pub fn q2_rogue_tesla_for(is_dm: bool, is_rerelease: bool) -> WeaponDef {
    let qs = if is_rerelease { Some(20.0) } else { None };
    let hp = if is_rerelease {
        if is_dm {
            20.0
        } else {
            50.0
        }
    } else {
        30.0
    };
    WeaponDef {
        id: WeaponId::from("q2_rogue_tesla"),
        display_name: "TESLA",
        ammo_pool: Some(ammo_pools::TESLA),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 36,
        ammo_warning_weight: 1000,
        muzzle: MuzzleOriginRule::new(8.0, 8.0, 14.0),
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q2_mass_scaled(),
        view_kick_rule: ViewKickRule::q2(),
        no_haste: true,
        timeline: TimelineSpec::throw_generic(3.2, 400.0, 800.0, false, qs),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 600.0,
            speed_random_max: 0.0,
            up_velocity: 200.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "tesla",
                ballistic: q1_q2_bounce_profile(800.0),
                behavior: ProjectileBehavior::TeslaMine {
                    arm_delay_secs: 3.0,
                    zap_radius: 128.0,
                    zap_interval_secs: 0.2,
                    zap_damage: 3.0,
                    underwater_damage: 150.0,
                    underwater_radius: 200.0,
                },
                direct_damage: 0.0,
                direct_knockback: 0.0,
                direct_flags: DamageFlags::ENERGY,
                splash: None,
                quad_order: QuadOrder::PreFalloff,
                splash_distance_mode: SplashDistanceMode::AabbCenter,
                splash_falloff_law: SplashFalloffLaw::LinearRate,
                knockback_rule: KnockbackRule::q2_mass_scaled(),
                view_kick_rule: ViewKickRule::q2(),
                lifetime_secs: 30.0,
                shootable_health: Some(hp),
                means_of_death: 0,
            }),
        },
    }
}

/// Q2 Threewave CTF Grapple & LMCTF Grapple (`lmctf = true` enables `59` HP shootable hook & `<50u` zero-g hang).
pub fn q2_grapple(lmctf: bool) -> WeaponDef {
    q2_grapple_for(lmctf, false)
}

/// Q2 CTF / LMCTF Grapple parameterized by `(lmctf, is_rerelease)` (`800` speed, `(5,10,31,36)`, `64u` hang, `no_haste` in Rerelease vs `650` & `(5,9,31,36)` Classic).
pub fn q2_grapple_for(lmctf: bool, is_rerelease: bool) -> WeaponDef {
    let qs = if is_rerelease { Some(20.0) } else { None };
    let fire_last = if is_rerelease { 10 } else { 9 };
    let fly_speed = if is_rerelease { 800.0 } else { 650.0 };
    let hang_dist = if is_rerelease { 64.0 } else { 50.0 };
    WeaponDef {
        id: WeaponId::from(if lmctf {
            "lmctf_grapple"
        } else {
            "q2_ctf_grapple"
        }),
        display_name: if lmctf { "LMCTF GRAPPLE" } else { "Q2 GRAPPLE" },
        ammo_pool: None,
        ammo_per_shot: 0,
        low_ammo_fallback: None,
        priority_rank: 6,
        ammo_warning_weight: 0,
        muzzle: MuzzleOriginRule::new(24.0, 8.0, 14.0),
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q2_mass_scaled(),
        view_kick_rule: ViewKickRule::q2(),
        no_haste: is_rerelease,
        timeline: TimelineSpec::weapon_generic(5, fire_last, 31, 36, &[10, 18, 27], &[6], qs),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: fly_speed,
            speed_random_max: 0.0,
            up_velocity: 0.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: if lmctf { "lmctf_hook" } else { "q2_hook" },
                ballistic: straight_missile_profile(None),
                behavior: ProjectileBehavior::GrappleHook {
                    pull_speed: 650.0,
                    hang_distance: hang_dist,
                    zero_gravity_hang: lmctf,
                    contact_damage: 10.0,
                },
                direct_damage: 10.0,
                direct_knockback: 0.0,
                direct_flags: DamageFlags::NONE,
                splash: None,
                quad_order: QuadOrder::PreFalloff,
                splash_distance_mode: SplashDistanceMode::AabbCenter,
                splash_falloff_law: SplashFalloffLaw::LinearRate,
                knockback_rule: KnockbackRule::q2_mass_scaled(),
                view_kick_rule: ViewKickRule::q2(),
                lifetime_secs: 10.0,
                shootable_health: if lmctf { Some(59.0) } else { None },
                means_of_death: 0,
            }),
        },
    }
}

/// Q2 Rerelease CTF Grapple (`800` fly speed, frames `(5, 10, 31, 36)`, `64.0` hang distance, `no_haste: true`).
pub fn q2_grapple_rerelease() -> WeaponDef {
    q2_grapple_for(false, true)
}

// --- Quake III Arena & Team Arena ---

/// Q3 Gauntlet (`50` dmg, `46u` total reach from eye = `+14` muzzle + `32u` trace, `0ms` miss / `400ms` hit, `0.0` recoil).
pub fn q3_gauntlet() -> WeaponDef {
    let mut muzzle = MuzzleOriginRule::new(14.0, 0.0, 26.0);
    muzzle.snap_integer = true;
    WeaponDef {
        id: WeaponId::from("q3_gauntlet"),
        display_name: "GAUNTLET",
        ammo_pool: None,
        ammo_per_shot: 0,
        low_ammo_fallback: None,
        priority_rank: 11,
        ammo_warning_weight: 0,
        muzzle,
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q3_mass_scaled(),
        view_kick_rule: ViewKickRule::q3(),
        no_haste: false,
        timeline: TimelineSpec::continuous_ms(400, true),
        delivery: FireDelivery::Melee {
            range: 32.0,
            damage: 50.0,
            zombie_damage: None,
            knockback: 50.0,
            flags: DamageFlags::NONE,
            world_hit_sound: None,
            air_swing_sound: None,
            flesh_hit_sound: Some("sound/weapons/melee/fstatck.wav"),
            hit_lunge_forward: 0.0,
            hit_lunge_up: 0.0,
            view_shake_deg: 0.0,
            floor_slam: None,
        },
    }
}

/// Q3 Machinegun (`7` FFA / `5` Team, `200 / 8192` polar dual-`crandom()` spread, `100ms`, `0.0` recoil).
pub fn q3_machinegun(is_team_mode: bool) -> WeaponDef {
    let mut muzzle = MuzzleOriginRule::new(14.0, 0.0, 26.0);
    muzzle.snap_integer = true;
    WeaponDef {
        id: WeaponId::from("q3_machinegun"),
        display_name: "Q3 MACHINEGUN",
        ammo_pool: Some(ammo_pools::BULLETS),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 28,
        ammo_warning_weight: 200,
        muzzle,
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q3_mass_scaled(),
        view_kick_rule: ViewKickRule::q3(),
        no_haste: false,
        timeline: TimelineSpec::continuous_ms(100, false),
        delivery: FireDelivery::Hitscan {
            pellets: 1,
            damage_per_pellet: if is_team_mode { 5.0 } else { 7.0 },
            knockback_per_pellet: if is_team_mode { 5.0 } else { 7.0 },
            range: 8192.0,
            spread: SpreadLaw::PolarDualCrandom {
                spread: 200.0 / 8192.0,
            },
            flags: DamageFlags::BULLET,
            max_pierce: 1,
            tracks_impressive: false,
            surprise_bonus: false,
            same_tick_surprise_bonus: false,
            sp_vertical_climb_deg: 0.0,
            chaingun_spinup: false,
        },
    }
}

/// Q3 Shotgun (`11 * 10`, `700 / 8192` half-width / `1400` full-width spread, `1000ms`, `0.0` recoil).
pub fn q3_shotgun() -> WeaponDef {
    let mut muzzle = MuzzleOriginRule::new(14.0, 0.0, 26.0);
    muzzle.snap_integer = true;
    WeaponDef {
        id: WeaponId::from("q3_shotgun"),
        display_name: "Q3 SHOTGUN",
        ammo_pool: Some(ammo_pools::SHELLS),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 46,
        ammo_warning_weight: 1000,
        muzzle,
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q3_mass_scaled(),
        view_kick_rule: ViewKickRule::q3(),
        no_haste: false,
        timeline: TimelineSpec::continuous_ms(1000, false),
        delivery: FireDelivery::Hitscan {
            pellets: 11,
            damage_per_pellet: 10.0,
            knockback_per_pellet: 10.0,
            range: 8192.0,
            spread: SpreadLaw::Rectangular {
                h_spread: 700.0 / 8192.0,
                v_spread: 700.0 / 8192.0,
                normalize_dir: true,
            },
            flags: DamageFlags::BULLET,
            max_pierce: 1,
            tracks_impressive: false,
            surprise_bonus: false,
            same_tick_surprise_bonus: false,
            sp_vertical_climb_deg: 0.0,
            chaingun_spinup: false,
        },
    }
}

/// Q3 Grenade Launcher (`100` direct & splash, `150` radius, `700` vel with `+0.2` up bias, `2.5s`, `0.65` bounce, `800ms`).
pub fn q3_grenade_launcher() -> WeaponDef {
    let mut muzzle = MuzzleOriginRule::new(14.0, 0.0, 26.0);
    muzzle.snap_integer = true;
    WeaponDef {
        id: WeaponId::from("q3_grenade_launcher"),
        display_name: "Q3 GRENADE LAUNCHER",
        ammo_pool: Some(ammo_pools::GRENADES),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 56,
        ammo_warning_weight: 1000,
        muzzle,
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q3_mass_scaled(),
        view_kick_rule: ViewKickRule::q3(),
        no_haste: false,
        timeline: TimelineSpec::continuous_ms(800, false),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 700.0,
            speed_random_max: 0.0,
            up_velocity: 0.0,
            aim_up_bias: 0.2,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "q3_grenade",
                ballistic: q3_bounce_profile(),
                behavior: ProjectileBehavior::TimedGrenade {
                    detonate_on_actor_hit: true,
                    direct_uses_radius_flag: false,
                },
                direct_damage: 100.0,
                direct_knockback: 100.0,
                direct_flags: DamageFlags::NONE,
                splash: Some(SplashSpec {
                    radius: 150.0,
                    max_damage: 100.0,
                    falloff_per_unit: 0.0,
                    damage_scale: 1.0,
                    self_scale: 0.5,
                    require_dual_los: false,
                    knockback_scale: 1.0,
                }),
                quad_order: QuadOrder::PreFalloff,
                splash_distance_mode: SplashDistanceMode::AabbEdge,
                splash_falloff_law: SplashFalloffLaw::LinearRadius,
                knockback_rule: KnockbackRule::q3_mass_scaled(),
                view_kick_rule: ViewKickRule::q3(),
                lifetime_secs: 2.5,
                shootable_health: None,
                means_of_death: 0,
            }),
        },
    }
}

/// Q3 Rocket Launcher (`100` direct & splash, `120` radius, `900` vel, `800ms`, `0.0` recoil).
pub fn q3_rocket_launcher() -> WeaponDef {
    let mut muzzle = MuzzleOriginRule::new(14.0, 0.0, 26.0);
    muzzle.snap_integer = true;
    WeaponDef {
        id: WeaponId::from("q3_rocket_launcher"),
        display_name: "Q3 ROCKET LAUNCHER",
        ammo_pool: Some(ammo_pools::ROCKETS),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 78,
        ammo_warning_weight: 1000,
        muzzle,
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q3_mass_scaled(),
        view_kick_rule: ViewKickRule::q3(),
        no_haste: false,
        timeline: TimelineSpec::continuous_ms(800, false),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 900.0,
            speed_random_max: 0.0,
            up_velocity: 0.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "q3_rocket",
                ballistic: straight_missile_profile(None),
                behavior: ProjectileBehavior::DirectImpact {
                    ignites_zombies: false,
                },
                direct_damage: 100.0,
                direct_knockback: 100.0,
                direct_flags: DamageFlags::NONE,
                splash: Some(SplashSpec {
                    radius: 120.0,
                    max_damage: 100.0,
                    falloff_per_unit: 0.0,
                    damage_scale: 1.0,
                    self_scale: 0.5,
                    require_dual_los: false,
                    knockback_scale: 1.0,
                }),
                quad_order: QuadOrder::PreFalloff,
                splash_distance_mode: SplashDistanceMode::AabbEdge,
                splash_falloff_law: SplashFalloffLaw::LinearRadius,
                knockback_rule: KnockbackRule::q3_mass_scaled(),
                view_kick_rule: ViewKickRule::q3(),
                lifetime_secs: 15.0,
                shootable_health: None,
                means_of_death: 0,
            }),
        },
    }
}

/// Q3 Lightning Gun (`8` dmg, `768u`, `50ms`, `0.0` recoil).
pub fn q3_lightning_gun() -> WeaponDef {
    let mut muzzle = MuzzleOriginRule::new(14.0, 0.0, 26.0);
    muzzle.snap_integer = true;
    WeaponDef {
        id: WeaponId::from("q3_lightning_gun"),
        display_name: "Q3 LIGHTNING GUN",
        ammo_pool: Some(ammo_pools::LIGHTNING),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 82,
        ammo_warning_weight: 200,
        muzzle,
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q3_mass_scaled(),
        view_kick_rule: ViewKickRule::q3(),
        no_haste: false,
        timeline: TimelineSpec::continuous_ms(50, false),
        delivery: FireDelivery::Beam {
            range: 768.0,
            damage: 8.0,
            underwater_damage: None,
            knockback: 8.0,
            flags: DamageFlags::ENERGY,
            q1_three_ray_sweep: false,
            underwater_discharge_per_cell: 0.0,
            beam_sound: Some("sound/weapons/lightning/lg_hum.wav"),
        },
    }
}

/// Q3 Railgun (`100` dmg, up to 4 pierces, `Impressive` on 2 consecutive hits OR multi-pierce single shot, `1500ms`, `0.0` recoil).
pub fn q3_railgun() -> WeaponDef {
    let mut muzzle = MuzzleOriginRule::new(14.0, 0.0, 26.0);
    muzzle.snap_integer = true;
    WeaponDef {
        id: WeaponId::from("q3_railgun"),
        display_name: "Q3 RAILGUN",
        ammo_pool: Some(ammo_pools::SLUGS),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 90,
        ammo_warning_weight: 1000,
        muzzle,
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q3_mass_scaled(),
        view_kick_rule: ViewKickRule::q3(),
        no_haste: false,
        timeline: TimelineSpec::continuous_ms(1500, false),
        delivery: FireDelivery::Hitscan {
            pellets: 1,
            damage_per_pellet: 100.0,
            knockback_per_pellet: 100.0,
            range: 8192.0,
            spread: SpreadLaw::None,
            flags: DamageFlags::NONE,
            max_pierce: 4,
            tracks_impressive: true,
            surprise_bonus: false,
            same_tick_surprise_bonus: false,
            sp_vertical_climb_deg: 0.0,
            chaingun_spinup: false,
        },
    }
}

/// Q3 Plasma Gun (`20` direct / `15` splash, `20` radius, `2000` vel, `100ms`).
pub fn q3_plasma_gun() -> WeaponDef {
    let mut muzzle = MuzzleOriginRule::new(14.0, 0.0, 26.0);
    muzzle.snap_integer = true;
    WeaponDef {
        id: WeaponId::from("q3_plasma_gun"),
        display_name: "Q3 PLASMA GUN",
        ammo_pool: Some(ammo_pools::CELLS),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 76,
        ammo_warning_weight: 200,
        muzzle,
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q3_mass_scaled(),
        view_kick_rule: ViewKickRule::q3(),
        no_haste: false,
        timeline: TimelineSpec::continuous_ms(100, false),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 2000.0,
            speed_random_max: 0.0,
            up_velocity: 0.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "q3_plasma",
                ballistic: straight_missile_profile(None),
                behavior: ProjectileBehavior::DirectImpact {
                    ignites_zombies: false,
                },
                direct_damage: 20.0,
                direct_knockback: 20.0,
                direct_flags: DamageFlags::ENERGY,
                splash: Some(SplashSpec {
                    radius: 20.0,
                    max_damage: 15.0,
                    falloff_per_unit: 0.0,
                    damage_scale: 1.0,
                    self_scale: 0.5,
                    require_dual_los: false,
                    knockback_scale: 1.0,
                }),
                quad_order: QuadOrder::PreFalloff,
                splash_distance_mode: SplashDistanceMode::AabbEdge,
                splash_falloff_law: SplashFalloffLaw::LinearRadius,
                knockback_rule: KnockbackRule::q3_mass_scaled(),
                view_kick_rule: ViewKickRule::q3(),
                lifetime_secs: 10.0,
                shootable_health: None,
                means_of_death: 0,
            }),
        },
    }
}

/// Q3 BFG10K (`100` direct & splash, `120` radius, `2000` vel, `200ms`).
pub fn q3_bfg10k() -> WeaponDef {
    let mut muzzle = MuzzleOriginRule::new(14.0, 0.0, 26.0);
    muzzle.snap_integer = true;
    WeaponDef {
        id: WeaponId::from("q3_bfg10k"),
        display_name: "Q3 BFG10K",
        ammo_pool: Some(ammo_pools::BFG),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 96,
        ammo_warning_weight: 200,
        muzzle,
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q3_mass_scaled(),
        view_kick_rule: ViewKickRule::q3(),
        no_haste: false,
        timeline: TimelineSpec::continuous_ms(200, false),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 2000.0,
            speed_random_max: 0.0,
            up_velocity: 0.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "q3_bfg",
                ballistic: straight_missile_profile(None),
                behavior: ProjectileBehavior::DirectImpact {
                    ignites_zombies: false,
                },
                direct_damage: 100.0,
                direct_knockback: 100.0,
                direct_flags: DamageFlags::ENERGY,
                splash: Some(SplashSpec {
                    radius: 120.0,
                    max_damage: 100.0,
                    falloff_per_unit: 0.0,
                    damage_scale: 1.0,
                    self_scale: 0.5,
                    require_dual_los: false,
                    knockback_scale: 1.0,
                }),
                quad_order: QuadOrder::PreFalloff,
                splash_distance_mode: SplashDistanceMode::AabbEdge,
                splash_falloff_law: SplashFalloffLaw::LinearRadius,
                knockback_rule: KnockbackRule::q3_mass_scaled(),
                view_kick_rule: ViewKickRule::q3(),
                lifetime_secs: 10.0,
                shootable_health: None,
                means_of_death: 0,
            }),
        },
    }
}

/// Q3 `WP_GRAPPLING_HOOK` (`800` vel, `800` pull, `400ms`, infinite ammo).
pub fn q3_grappling_hook() -> WeaponDef {
    let mut muzzle = MuzzleOriginRule::new(14.0, 0.0, 26.0);
    muzzle.snap_integer = true;
    WeaponDef {
        id: WeaponId::from("q3_grappling_hook"),
        display_name: "GRAPPLING HOOK",
        ammo_pool: Some(ammo_pools::HOOK),
        ammo_per_shot: 0,
        low_ammo_fallback: None,
        priority_rank: 7,
        ammo_warning_weight: 0,
        muzzle,
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q3_mass_scaled(),
        view_kick_rule: ViewKickRule::q3(),
        no_haste: false,
        timeline: TimelineSpec::continuous_ms(400, false),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 800.0,
            speed_random_max: 0.0,
            up_velocity: 0.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "q3_hook",
                ballistic: straight_missile_profile(None),
                behavior: ProjectileBehavior::GrappleHook {
                    pull_speed: 800.0,
                    hang_distance: 0.0,
                    zero_gravity_hang: false,
                    contact_damage: 0.0,
                },
                direct_damage: 0.0,
                direct_knockback: 0.0,
                direct_flags: DamageFlags::NONE,
                splash: None,
                quad_order: QuadOrder::PreFalloff,
                splash_distance_mode: SplashDistanceMode::AabbEdge,
                splash_falloff_law: SplashFalloffLaw::LinearRadius,
                knockback_rule: KnockbackRule::q3_mass_scaled(),
                view_kick_rule: ViewKickRule::q3(),
                lifetime_secs: 10.0,
                shootable_health: None,
                means_of_death: 0,
            }),
        },
    }
}

/// Q3 Team Arena Nailgun (`15` nails × `20` dmg, `555 + rand * 1800` vel, polar dual-`crandom()`, `1000ms`).
pub fn q3_ta_nailgun() -> WeaponDef {
    let mut muzzle = MuzzleOriginRule::new(14.0, 0.0, 26.0);
    muzzle.snap_integer = true;
    WeaponDef {
        id: WeaponId::from("q3_ta_nailgun"),
        display_name: "TA NAILGUN",
        ammo_pool: Some(ammo_pools::Q3_NAILS),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 62,
        ammo_warning_weight: 200,
        muzzle,
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q3_mass_scaled(),
        view_kick_rule: ViewKickRule::q3(),
        no_haste: false,
        timeline: TimelineSpec::continuous_ms(1000, false),
        delivery: FireDelivery::Projectile {
            count: 15,
            speed: 555.0,
            speed_random_max: 1800.0,
            up_velocity: 0.0,
            aim_up_bias: 0.0,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::PolarDualCrandom {
                spread: 500.0 / 8192.0,
            },
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "q3_nail",
                ballistic: straight_missile_profile(None),
                behavior: ProjectileBehavior::DirectImpact {
                    ignites_zombies: false,
                },
                direct_damage: 20.0,
                direct_knockback: 20.0,
                direct_flags: DamageFlags::NONE,
                splash: None,
                quad_order: QuadOrder::PreFalloff,
                splash_distance_mode: SplashDistanceMode::AabbEdge,
                splash_falloff_law: SplashFalloffLaw::LinearRadius,
                knockback_rule: KnockbackRule::q3_mass_scaled(),
                view_kick_rule: ViewKickRule::q3(),
                lifetime_secs: 10.0,
                shootable_health: None,
                means_of_death: 0,
            }),
        },
    }
}

/// Q3 Team Arena Prox Launcher (`0` direct, player stick + `MOD_JUICED`, `100` splash / `150` rad, `1` HP shootable, `800ms`).
pub fn q3_ta_prox_launcher() -> WeaponDef {
    let mut muzzle = MuzzleOriginRule::new(14.0, 0.0, 26.0);
    muzzle.snap_integer = true;
    WeaponDef {
        id: WeaponId::from("q3_ta_prox_launcher"),
        display_name: "TA PROX LAUNCHER",
        ammo_pool: Some(ammo_pools::Q3_PROX),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 59,
        ammo_warning_weight: 1000,
        muzzle,
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q3_mass_scaled(),
        view_kick_rule: ViewKickRule::q3(),
        no_haste: false,
        timeline: TimelineSpec::continuous_ms(800, false),
        delivery: FireDelivery::Projectile {
            count: 1,
            speed: 700.0,
            speed_random_max: 0.0,
            up_velocity: 0.0,
            aim_up_bias: 0.2,
            multi_right_vel_offsets: [0.0; 4],
            multi_right_count: 0,
            direct_damage_random_max: 0.0,
            crit_chance: 0.0,
            crit_damage: 0.0,
            phalanx_dual_frame: false,
            spread: SpreadLaw::None,
            acquire_homing_target: false,
            spec: Box::new(ProjectileSpec {
                kind_name: "q3_prox_mine",
                ballistic: q3_bounce_profile(),
                behavior: ProjectileBehavior::ProximityMine {
                    arm_delay_secs: 2.0,
                    trigger_radius: 150.0,
                    trigger_delay_secs: 0.5,
                    require_los: true,
                    triggers_on_owner: false,
                    triggers_on_teammates: false,
                    sticks_to_actors: true,
                    actor_stick_fuse_secs: 10.0,
                    juiced_fuse_secs: 2.0,
                    detonate_in_lava_slime: false,
                    max_active_per_owner: None,
                    is_q3_prox: true,
                },
                direct_damage: 0.0,
                direct_knockback: 0.0,
                direct_flags: DamageFlags::RADIUS,
                splash: Some(SplashSpec {
                    radius: 150.0,
                    max_damage: 100.0,
                    falloff_per_unit: 0.0,
                    damage_scale: 1.0,
                    self_scale: 0.0,
                    require_dual_los: false,
                    knockback_scale: 1.0,
                }),
                quad_order: QuadOrder::PreFalloff,
                splash_distance_mode: SplashDistanceMode::AabbEdge,
                splash_falloff_law: SplashFalloffLaw::LinearRadius,
                knockback_rule: KnockbackRule::q3_mass_scaled(),
                view_kick_rule: ViewKickRule::q3(),
                lifetime_secs: 20.0,
                shootable_health: Some(1.0),
                means_of_death: 0,
            }),
        },
    }
}

/// Q3 Team Arena Chaingun (`7` dmg, `600 / 8192` polar dual-`crandom()`, `30ms`, `0.0` recoil).
pub fn q3_ta_chaingun() -> WeaponDef {
    let mut muzzle = MuzzleOriginRule::new(14.0, 0.0, 26.0);
    muzzle.snap_integer = true;
    WeaponDef {
        id: WeaponId::from("q3_ta_chaingun"),
        display_name: "TA CHAINGUN",
        ammo_pool: Some(ammo_pools::BELT),
        ammo_per_shot: 1,
        low_ammo_fallback: None,
        priority_rank: 64,
        ammo_warning_weight: 200,
        muzzle,
        view_kick_pitch: 0.0,
        quad_order: QuadOrder::PreFalloff,
        knockback_rule: KnockbackRule::q3_mass_scaled(),
        view_kick_rule: ViewKickRule::q3(),
        no_haste: false,
        timeline: TimelineSpec::continuous_ms(30, false),
        delivery: FireDelivery::Hitscan {
            pellets: 1,
            damage_per_pellet: 7.0,
            knockback_per_pellet: 7.0,
            range: 8192.0,
            spread: SpreadLaw::PolarDualCrandom {
                spread: 600.0 / 8192.0,
            },
            flags: DamageFlags::BULLET,
            max_pierce: 1,
            tracks_impressive: false,
            surprise_bonus: false,
            same_tick_surprise_bonus: false,
            sp_vertical_climb_deg: 0.0,
            chaingun_spinup: false,
        },
    }
}

/// Builds a unified catalog containing every audited weapon across all eras & expansions.
pub fn full_arsenal_catalog() -> BTreeMap<WeaponId, WeaponDef> {
    let all = vec![
        q1_axe(),
        q1_shotgun(),
        q1_super_shotgun(),
        q1_nailgun(),
        q1_super_nailgun(),
        q1_lava_nailgun(),
        q1_super_lava_nailgun(),
        q1_grenade_launcher(),
        q1_rocket_launcher(),
        q1_lightning_gun(),
        hipnotic_laser_cannon(),
        hipnotic_proximity_gun(),
        hipnotic_mjolnir(false),
        hipnotic_mjolnir(true),
        rogue_multi_grenade_launcher(),
        rogue_multi_rocket_launcher(),
        rogue_plasma_gun(),
        q1_ctf_grapple(),
        q2_blaster(false, false),
        q2_shotgun(false),
        q2_super_shotgun(false),
        q2_machinegun(false, false),
        q2_chaingun(false, false),
        q2_hand_grenade(false),
        q2_grenade_launcher(false),
        q2_rocket_launcher(false),
        q2_hyperblaster(false, false),
        q2_railgun(false, false),
        q2_bfg10k(false, false),
        q2_xatrix_ion_ripper(false, false),
        q2_xatrix_phalanx(false),
        q2_xatrix_trap(false, false),
        q2_rogue_chainfist(false, false),
        q2_rogue_etf_rifle(false),
        q2_rogue_prox_launcher(false),
        q2_rogue_plasma_beam(false, false),
        q2_rogue_disruptor(false, false),
        q2_rogue_tesla(false),
        q2_grapple(false),
        q2_grapple(true),
        q3_gauntlet(),
        q3_machinegun(false),
        q3_shotgun(),
        q3_grenade_launcher(),
        q3_rocket_launcher(),
        q3_lightning_gun(),
        q3_railgun(),
        q3_plasma_gun(),
        q3_bfg10k(),
        q3_grappling_hook(),
        q3_ta_nailgun(),
        q3_ta_prox_launcher(),
        q3_ta_chaingun(),
    ];
    all.into_iter().map(|w| (w.id.clone(), w)).collect()
}

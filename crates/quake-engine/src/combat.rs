// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified direct damage, splash damage, directional armor/power-armor
//! absorption, knockback, and view damage kick kernel.
//!
//! Pure data rules (zero game-family enums):
//! - Configurable Quad/Double multiplier ordering (**post-falloff** `points * mult`
//!   in Q1 `T_RadiusDamage` vs **pre-falloff** `damage * mult` in Q2/Q3).
//! - AABB-center (`0.5 * (mins + maxs)`) vs AABB-edge distance metrics, plus
//!   linear-rate (`max - rate * dist`), linear-radius (`max * (1 - dist / r)`),
//!   and sqrt-radius (`max * (1 - sqrt(dist / r))` for Q2 `bfg_explode`).
//! - Dual-LOS `CanDamage` verification (from both explosion AND attacker for
//!   Q2 `bfg_explode`).
//! - Exact Pentagram (armor + knockback BEFORE health block + `"items/protect3.wav"`),
//!   Q2 Invulnerability (`"items/protect4.wav"`), Q3 BattleSuit (blocks splash/falling/lava
//!   after knockback + `0.5x` direct), Empathy Shields (`0.5x` split + reflect),
//!   single-pellet `2x` unalerted monster surprise bonus (`consumed_on_first_hit`),
//!   Shambler `0.5x` explosion resistance, Zombie one-hit gib vs knockdown,
//!   strict `<` vs `<=` gib thresholds, knockback (`8 * dmg` vs `500/1600/1000 * kb / mass`),
//!   and directional `v_dmg_pitch` / `v_dmg_roll` / `v_dmg_time` view kicks.

use quake_core::math::{add3, dot3, length3, normalize3_or_zero, scale3, sub3};

use crate::contracts::{
    vec3, ContentMask, DamageFlags, DamageSpec, EntityId, SpatialQuery, SplashSpec, TraceProfile,
    Vec3,
};
use crate::inventory::{InventoryState, TimedBuffKind};

/// Order in which attacker damage multipliers (Quad/Double/etc.) combine with splash falloff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuadOrder {
    /// Multiply inside `evaluate_damage` AFTER splash distance falloff (`4 * (120 - 0.5 * dist)`).
    PostFalloff,
    /// Multiply splash base damage BEFORE distance falloff (while keeping `radius` unscaled).
    PreFalloff,
}

/// How splash distance from `explosion_origin` to a target AABB is measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplashDistanceMode {
    /// Distance to AABB center `origin + 0.5 * (mins + maxs)` (Q1 `T_RadiusDamage` / Q2).
    AabbCenter,
    /// Distance to closest point on target AABB `[absmin..absmax]` (Q3 `G_RadiusDamage`).
    AabbEdge,
}

/// Mathematical falloff curve for splash damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplashFalloffLaw {
    /// `max_damage - falloff_per_unit * dist` (Q1/Q2 `0.5 * dist`).
    LinearRate,
    /// `max_damage * (1.0 - dist / radius)` (Q3 `G_RadiusDamage`).
    LinearRadius,
    /// `max_damage * (1.0 - sqrt(dist / radius))` (Q2 `bfg_explode`).
    SqrtRadius,
}

/// Knockback velocity formula applied on hits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KnockbackRule {
    /// No velocity knockback.
    None,
    /// Flat `dir * damage * scale` (Q1 `combat.qc:147`: `scale = 8.0`).
    FlatScale { scale: f32 },
    /// Mass-scaled `dir * factor * kb / max(mass, min_mass)` (Q2 `500/1600`, Q3 `1000`, `max_kb = 200`).
    MassScaled {
        factor: f32,
        self_factor: f32,
        min_mass: f32,
        max_knockback: Option<f32>,
        splash_z_bias: f32,
        pm_time_ms_range: Option<(u32, u32)>,
    },
}

impl KnockbackRule {
    pub const fn q1_walk() -> Self {
        Self::FlatScale { scale: 8.0 }
    }

    pub const fn q2_mass_scaled() -> Self {
        Self::MassScaled {
            factor: 500.0,
            self_factor: 1600.0,
            min_mass: 50.0,
            max_knockback: None,
            splash_z_bias: 0.0,
            pm_time_ms_range: None,
        }
    }

    pub const fn q3_mass_scaled() -> Self {
        Self::MassScaled {
            factor: 1000.0,
            self_factor: 1000.0,
            min_mass: 200.0,
            max_knockback: Some(200.0),
            splash_z_bias: 24.0,
            pm_time_ms_range: Some((50, 200)),
        }
    }
}

/// View-angle damage kick rule (`v_dmg_pitch`, `v_dmg_roll`, `v_dmg_time`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewKickRule {
    pub duration_secs: f32,
    pub scale: f32,
    pub min_kick: f32,
    pub max_kick: f32,
    /// When `true`, scales kick by `min(1.0, 40.0 / health)` (Q3 `CG_DamageFeedback`).
    pub low_health_boost: bool,
    /// When `true`, uses `kick * 100 / health` clamped to `[0.5*count, 50]` * `0.3` (Q2 `P_DamageFeedback`).
    pub q2_health_ratio: bool,
}

impl ViewKickRule {
    pub const fn q1() -> Self {
        Self {
            duration_secs: 0.5,
            scale: 0.6,
            min_kick: 10.0,
            max_kick: 50.0,
            low_health_boost: false,
            q2_health_ratio: false,
        }
    }

    pub const fn q2() -> Self {
        Self {
            duration_secs: 0.5,
            scale: 0.3,
            min_kick: 5.0,
            max_kick: 50.0,
            low_health_boost: false,
            q2_health_ratio: true,
        }
    }

    pub const fn q3() -> Self {
        Self {
            duration_secs: 0.5,
            scale: 1.0,
            min_kick: 5.0,
            max_kick: 10.0,
            low_health_boost: true,
            q2_health_ratio: false,
        }
    }
}

/// Accumulated directional view kick state on a damaged actor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ViewKickState {
    pub v_dmg_pitch: f32,
    pub v_dmg_roll: f32,
    pub v_dmg_time: f32,
    pub damage_alpha: f32,
}

/// Shared surprise-bonus tracker across multi-pellet volleys (e.g. 20-pellet SSG).
///
/// In Classic Q2, once the first pellet strikes an unalerted monster and triggers the `2x` bonus,
/// `consumed` becomes `true` so remaining pellets deal normal `1x`. In Q2 Rerelease (`g_combat.cpp:609-614`),
/// `same_tick_surprise_bonus` sets `target.surprise_time = Some(ctx.time_secs)` so all pellets on the same
/// tick receive the `2x` bonus.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurpriseBonusState {
    pub multiplier: f32,
    pub consumed: bool,
    pub same_tick_surprise_bonus: bool,
}

impl SurpriseBonusState {
    pub const fn q2_double() -> Self {
        Self {
            multiplier: 2.0,
            consumed: false,
            same_tick_surprise_bonus: false,
        }
    }

    pub const fn q2_rerelease_double() -> Self {
        Self {
            multiplier: 2.0,
            consumed: false,
            same_tick_surprise_bonus: true,
        }
    }
}

/// Mutable combat participant evaluated by [`evaluate_damage`] and [`evaluate_splash`].
#[derive(Clone, Debug, PartialEq)]
pub struct CombatActor {
    pub id: EntityId,
    pub origin: Vec3,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub forward: Vec3,
    pub right: Vec3,
    pub velocity: Vec3,
    pub mass: f32,
    pub health: f32,
    pub max_health: f32,
    /// Health threshold below which the actor gibs (`-40.0`, `-35.0`, `-80.0`, etc.).
    pub gib_threshold: f32,
    /// When `true`, gibs strictly at `health < gib_threshold` (Q1/Q2); when `false`, `health <= gib_threshold` (Q3).
    pub gib_strict_lt: bool,
    /// Optional one-hit gib threshold (Q1 Zombie `Some(60.0)`: hits `< 60` knock down without killing).
    pub zombie_one_hit_gib_threshold: Option<f32>,
    /// Explosion damage multiplier (`0.5` for Q1 Shambler, `1.0` normal).
    pub explosion_damage_scale: f32,
    pub is_unalerted_monster: bool,
    /// Q2 Rerelease `monsterinfo.surprise_time` (`g_combat.cpp:610-613`) granting `2x` to all hits on the same tick.
    pub surprise_time: Option<f32>,
    pub can_take_knockback: bool,
    pub takedamage: bool,
    pub god_mode: bool,
    pub is_client: bool,
    pub team: Option<u8>,
    /// Incoming skill damage factor (`0.5` for Q2 Skill 0 SP player, `1.0` default).
    pub skill_damage_scale: f32,
    pub invuln_sound_debounce_until: f32,
    pub view_kick: ViewKickState,
    pub inventory: InventoryState,
}

impl CombatActor {
    pub fn new_player(id: EntityId, origin: Vec3) -> Self {
        Self {
            id,
            origin,
            mins: vec3(-16.0, -16.0, -24.0),
            maxs: vec3(16.0, 16.0, 32.0),
            forward: vec3(1.0, 0.0, 0.0),
            right: vec3(0.0, -1.0, 0.0),
            velocity: vec3(0.0, 0.0, 0.0),
            mass: 200.0,
            health: 100.0,
            max_health: 100.0,
            gib_threshold: -40.0,
            gib_strict_lt: true,
            zombie_one_hit_gib_threshold: None,
            explosion_damage_scale: 1.0,
            is_unalerted_monster: false,
            surprise_time: None,
            can_take_knockback: true,
            takedamage: true,
            god_mode: false,
            is_client: true,
            team: None,
            skill_damage_scale: 1.0,
            invuln_sound_debounce_until: -10.0,
            view_kick: ViewKickState::default(),
            inventory: InventoryState::new(),
        }
    }

    pub fn new_monster(id: EntityId, origin: Vec3, health: f32, mass: f32) -> Self {
        let mut a = Self::new_player(id, origin);
        a.health = health;
        a.max_health = health;
        a.mass = mass;
        a.is_client = false;
        a.is_unalerted_monster = true;
        a
    }

    #[inline]
    pub fn aabb_center(&self) -> Vec3 {
        add3(self.origin, scale3(add3(self.mins, self.maxs), 0.5))
    }

    #[inline]
    pub fn absmin(&self) -> Vec3 {
        add3(self.origin, self.mins)
    }

    #[inline]
    pub fn absmax(&self) -> Vec3 {
        add3(self.origin, self.maxs)
    }
}

/// Complete context describing a single direct or splash damage event.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamageContext {
    pub attacker: EntityId,
    pub inflictor: EntityId,
    pub attacker_origin: Vec3,
    pub inflictor_origin: Vec3,
    pub hit_point: Vec3,
    pub hit_normal: Vec3,
    pub hit_dir: Vec3,
    pub time_secs: f32,
    pub spec: DamageSpec,
    /// Attacker's outgoing multiplier (e.g. `4.0` Quad, `3.0` Q3 Quad, `8.0` Quad+Double).
    pub attacker_damage_mult: f32,
    /// Whether `attacker_damage_mult` is applied inside `evaluate_damage` (`PostFalloff`)
    /// or was already folded into `spec.amount` (`PreFalloff`).
    pub quad_order: QuadOrder,
    pub knockback_rule: KnockbackRule,
    pub view_kick_rule: ViewKickRule,
    /// Optional single-pellet `2x` surprise bonus tracker.
    pub surprise_bonus: Option<SurpriseBonusState>,
    pub friendly_fire: bool,
    pub attacker_team: Option<u8>,
    pub attacker_has_vampire: bool,
    pub apply_self_half: bool,
    pub is_explosion: bool,
    pub is_lightning_discharge: bool,
    pub is_falling: bool,
    pub is_lava_or_slime: bool,
    pub is_prox_mine: bool,
    pub is_juiced: bool,
    /// Q2 Rerelease same-tick `surprise_time` (`g_combat.cpp:609-614`).
    pub same_tick_surprise_bonus: bool,
    /// Classic Q1 `teamplay == 1` self-damage health immunity (`progs106/combat.qc:164`).
    pub teamplay1_blocks_self_damage: bool,
    /// Q2 Rerelease Power Armor minimum cell floor (`rerelease/g_combat.cpp:224-252`).
    pub power_armor_min_cell_floor: bool,
}

impl DamageContext {
    pub fn direct(
        attacker: EntityId,
        attacker_origin: Vec3,
        hit_point: Vec3,
        hit_dir: Vec3,
        spec: DamageSpec,
    ) -> Self {
        Self {
            attacker,
            inflictor: attacker,
            attacker_origin,
            inflictor_origin: attacker_origin,
            hit_point,
            hit_normal: scale3(normalize3_or_zero(hit_dir), -1.0),
            hit_dir: normalize3_or_zero(hit_dir),
            time_secs: 0.0,
            spec,
            attacker_damage_mult: 1.0,
            quad_order: QuadOrder::PreFalloff,
            knockback_rule: KnockbackRule::q2_mass_scaled(),
            view_kick_rule: ViewKickRule::q2(),
            surprise_bonus: None,
            friendly_fire: true,
            attacker_team: None,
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
        }
    }
}

/// Complete outcome of evaluating one damage hit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DamageOutcome {
    pub applied: bool,
    pub raw_damage: f32,
    pub scaled_damage: f32,
    pub armor_saved: f32,
    pub health_taken: f32,
    pub reflected_damage: f32,
    pub vampire_heal: f32,
    pub knockback_delta: Vec3,
    pub knockback_pm_time_ms: u32,
    pub killed: bool,
    pub gibbed: bool,
    pub zombie_knockdown: bool,
    pub surprise_triggered: bool,
    pub blocked_by_invuln: bool,
    pub sounds: Vec<&'static str>,
    pub view_kick: ViewKickState,
}

/// Exact 5-point `CanDamage` line-of-sight verification (`combat.qc:18-48`, `g_combat.c:50-84`, `g_combat.c:1078-1125`).
pub fn can_damage(
    world: &dyn SpatialQuery,
    target_id: EntityId,
    target_origin: Vec3,
    target_mins: Vec3,
    target_maxs: Vec3,
    from_origin: Vec3,
    pass_entity: Option<EntityId>,
) -> bool {
    let midpoint = add3(target_origin, scale3(add3(target_mins, target_maxs), 0.5));
    let tp = TraceProfile::point(ContentMask::MASK_SOLID).with_pass(pass_entity, None);

    let offsets = [
        vec3(0.0, 0.0, 0.0),
        vec3(15.0, 15.0, 0.0),
        vec3(15.0, -15.0, 0.0),
        vec3(-15.0, 15.0, 0.0),
        vec3(-15.0, -15.0, 0.0),
    ];
    for ofs in offsets {
        let dest = add3(midpoint, ofs);
        let tr = world.trace(from_origin, dest, &tp);
        if tr.fraction >= 1.0 || tr.entity == Some(target_id) {
            return true;
        }
    }
    false
}

/// Evaluates a single direct or splash damage event on `target`.
pub fn evaluate_damage(target: &mut CombatActor, ctx: &mut DamageContext) -> DamageOutcome {
    let mut out = DamageOutcome {
        raw_damage: ctx.spec.amount,
        ..DamageOutcome::default()
    };

    if !target.takedamage || ctx.spec.amount <= 0.0 {
        return out;
    }

    let no_prot = ctx.spec.flags.contains(DamageFlags::NO_PROTECTION);
    let is_self = target.id == ctx.attacker;
    let same_team = !is_self
        && target.team.is_some()
        && ctx.attacker_team.is_some()
        && target.team == ctx.attacker_team;

    // Q3 TA InvulnerabilitySphere reflects all non-JUICED damage (`g_combat.c:843-850`).
    if !no_prot
        && !ctx.is_juiced
        && target
            .inventory
            .buffs
            .has_timed(TimedBuffKind::InvulnerabilitySphere)
    {
        out.blocked_by_invuln = true;
        out.sounds.push("sound/items/invul_impact_01.wav");
        return out;
    }

    // Q3 TA Prox mine never damages owner or teammates (`g_combat.c:950-957`).
    if !no_prot && ctx.is_prox_mine && (is_self || same_team) {
        return out;
    }

    // Hipnotic Wetsuit blocks underwater lightning discharge (`quake-mp1/COMBAT.QC:120-121`).
    if !no_prot
        && ctx.is_lightning_discharge
        && target.inventory.buffs.has_timed(TimedBuffKind::Wetsuit)
    {
        return out;
    }

    // Friendly fire avoidance (when disabled, deals 0 damage; knockback may still occur).
    let ff_zeroed = !no_prot && same_team && !ctx.friendly_fire;

    let mut damage = ctx.spec.amount * ctx.spec.damage_scale;

    // Skill 0 easy player damage halving (`g_combat.c:405-410`).
    if target.is_client && target.skill_damage_scale != 1.0 {
        damage = (damage * target.skill_damage_scale).floor().max(1.0);
    }

    // Q1 Shambler `0.5x` explosion resistance (`combat.qc:237-238`).
    if ctx.is_explosion && target.explosion_damage_scale != 1.0 {
        damage *= target.explosion_damage_scale;
    }

    // Post-falloff Quad/Double multiplication (Q1 `T_Damage` `combat.qc:116-117`).
    if ctx.quad_order == QuadOrder::PostFalloff && ctx.attacker_damage_mult != 1.0 {
        damage *= ctx.attacker_damage_mult;
    }

    // Unalerted monster `2x` surprise bonus (`g_combat.c:422` single-pellet vs `g_combat.cpp:609-614` same-tick `surprise_time`).
    // Never applies to `DAMAGE_RADIUS`.
    let allow_same_tick = ctx.same_tick_surprise_bonus
        || ctx
            .surprise_bonus
            .is_some_and(|sb| sb.same_tick_surprise_bonus);
    let same_tick_active = allow_same_tick
        && target
            .surprise_time
            .is_some_and(|t| (t - ctx.time_secs).abs() < 1e-6);
    if !ctx.spec.flags.contains(DamageFlags::RADIUS)
        && (target.is_unalerted_monster || same_tick_active)
        && target.health > 0.0
    {
        if let Some(ref mut sb) = ctx.surprise_bonus {
            if !sb.consumed || allow_same_tick {
                damage *= sb.multiplier;
                sb.consumed = true;
                target.is_unalerted_monster = false;
                if allow_same_tick {
                    target.surprise_time = Some(ctx.time_secs);
                }
                out.surprise_triggered = true;
            }
        } else if same_tick_active || (ctx.same_tick_surprise_bonus && target.is_unalerted_monster)
        {
            damage *= 2.0;
            target.is_unalerted_monster = false;
            target.surprise_time = Some(ctx.time_secs);
            out.surprise_triggered = true;
        }
    }

    // Persistent Resistance runes/techs (`0.5x`).
    if !no_prot {
        damage *= target.inventory.buffs.incoming_resistance_multiplier();
    }

    // Hipnotic Empathy Shields (`0.5x` split & reflect `0.5x` back to attacker).
    if !no_prot
        && !is_self
        && target
            .inventory
            .buffs
            .has_timed(TimedBuffKind::EmpathyShields)
    {
        let reflected = damage * 0.5;
        damage *= 0.5;
        out.reflected_damage = reflected;
        out.sounds.push("hipitems/empathy2.wav");
    }

    out.scaled_damage = if ff_zeroed { 0.0 } else { damage };

    // Knockback runs BEFORE BattleSuit/Pentagram/Godmode health block so rocket jumps work!
    if target.can_take_knockback && !ctx.spec.flags.contains(DamageFlags::NO_KNOCKBACK) {
        let kb_dir = if length3(ctx.hit_dir) > 1e-4 {
            normalize3_or_zero(ctx.hit_dir)
        } else {
            normalize3_or_zero(sub3(target.origin, ctx.inflictor_origin))
        };
        match ctx.knockback_rule {
            KnockbackRule::None => {}
            KnockbackRule::FlatScale { scale } => {
                let delta = scale3(kb_dir, damage * scale);
                target.velocity = add3(target.velocity, delta);
                out.knockback_delta = delta;
            }
            KnockbackRule::MassScaled {
                factor,
                self_factor,
                min_mass,
                max_knockback,
                splash_z_bias,
                pm_time_ms_range,
            } => {
                let raw_kb = if ctx.spec.knockback > 0.0 {
                    ctx.spec.knockback
                } else {
                    damage
                };
                let kb = if let Some(cap) = max_knockback {
                    raw_kb.min(cap)
                } else {
                    raw_kb
                };
                if kb > 0.0 {
                    let mut dir = kb_dir;
                    if ctx.spec.flags.contains(DamageFlags::RADIUS) && splash_z_bias != 0.0 {
                        let raw = sub3(target.origin, ctx.inflictor_origin);
                        dir = normalize3_or_zero(vec3(raw.x, raw.y, raw.z + splash_z_bias));
                    }
                    let mass = target.mass.max(min_mass);
                    let f = if is_self && target.is_client {
                        self_factor
                    } else {
                        factor
                    };
                    let delta = scale3(dir, f * kb / mass);
                    target.velocity = add3(target.velocity, delta);
                    out.knockback_delta = delta;
                    if let Some((min_ms, max_ms)) = pm_time_ms_range {
                        out.knockback_pm_time_ms = ((kb * 2.0) as u32).clamp(min_ms, max_ms);
                    }
                }
            }
        }
    }

    if ff_zeroed {
        return out;
    }

    // Q3 BattleSuit (`g_combat.c:968-974`): blocks all radius/falling/lava/slime (after knockback!), halves direct.
    if !no_prot && target.inventory.buffs.has_timed(TimedBuffKind::BattleSuit) {
        if ctx.spec.flags.contains(DamageFlags::RADIUS) || ctx.is_falling || ctx.is_lava_or_slime {
            out.blocked_by_invuln = true;
            return out;
        }
        damage *= 0.5;
        out.scaled_damage = damage;
    }

    // Self-damage halving (applied after knockback so rocket jumping stays full force).
    if is_self && (ctx.apply_self_half || ctx.spec.flags.contains(DamageFlags::SELF_HALF)) {
        damage *= 0.5;
        out.scaled_damage = damage;
    }

    let has_pentagram = !no_prot && target.inventory.buffs.has_timed(TimedBuffKind::Pentagram);
    let has_q2_invuln = !no_prot
        && target
            .inventory
            .buffs
            .has_timed(TimedBuffKind::Invulnerability);
    let has_god = !no_prot && target.god_mode;

    // Direction from victim origin to hit point / attacker for 3D Power Screen cone (`dot > 0.3`).
    let to_attacker_3d = {
        let v = sub3(ctx.hit_point, target.origin);
        if length3(v) > 1e-4 {
            Some(normalize3_or_zero(v))
        } else {
            let v2 = sub3(ctx.attacker_origin, target.origin);
            if length3(v2) > 1e-4 {
                Some(normalize3_or_zero(v2))
            } else {
                None
            }
        }
    };

    // Q2 Invulnerability plays `"items/protect4.wav"` and blocks health loss;
    // armor layers with `depletes_when_invuln == false` are protected while layers
    // with `depletes_when_invuln == true` (e.g. stacked Q1 Red Armor!) still absorb.
    if has_q2_invuln && ctx.time_secs >= target.invuln_sound_debounce_until {
        out.sounds.push("items/protect4.wav");
        target.invuln_sound_debounce_until = ctx.time_secs + 2.0;
    }

    // Run ordered ArmorStack absorption.
    // Note: Pentagram (`has_pentagram`) ALWAYS runs armor absorption first (`combat.qc:121-161`)!
    let armor_res = target.inventory.armor.absorb_damage(
        damage,
        ctx.spec.flags,
        to_attacker_3d,
        normalize3_or_zero(target.forward),
        &mut target.inventory.ammo,
        has_q2_invuln || has_god,
        ctx.power_armor_min_cell_floor,
    );
    out.armor_saved = armor_res.total_saved;
    out.sounds.extend(armor_res.sounds);

    let mut take = armor_res.remaining_damage;
    if target
        .inventory
        .armor
        .layers()
        .iter()
        .any(|l| l.enabled && matches!(l.rounding, crate::inventory::ArmorRounding::Ceil))
        && take > 0.0
    {
        take = take.ceil();
    }

    // Pentagram blocks health loss AFTER armor absorption & knockback and plays `"items/protect3.wav"`.
    if has_pentagram {
        if ctx.time_secs >= target.invuln_sound_debounce_until {
            out.sounds.push("items/protect3.wav");
            target.invuln_sound_debounce_until = ctx.time_secs + 2.0;
        }
        out.blocked_by_invuln = true;
        out.applied = true;
        return out;
    }

    if has_q2_invuln || has_god {
        out.blocked_by_invuln = true;
        out.applied = true;
        return out;
    }

    // Classic Q1 `teamplay == 1` self-damage avoidance (`progs106/combat.qc:164`):
    // blocks health damage to self (after armor & knockback) when `targ.team > 0 && targ.team == attacker.team`!
    if !no_prot
        && ctx.teamplay1_blocks_self_damage
        && is_self
        && target.is_client
        && target.team != Some(0)
    {
        out.applied = true;
        return out;
    }

    // Zombie one-hit gib vs knockdown rule (`zombie.qc`): single hit `< 60` knocks down without killing.
    if let Some(one_hit_gib) = target.zombie_one_hit_gib_threshold {
        if take < one_hit_gib {
            out.health_taken = 0.0;
            out.zombie_knockdown = true;
            out.applied = true;
            return out;
        } else {
            target.health = target.gib_threshold - 1.0;
            out.health_taken = take;
            out.killed = true;
            out.gibbed = true;
            out.applied = true;
            return out;
        }
    }

    // Apply health damage.
    target.health -= take;
    out.health_taken = take;
    out.applied = true;

    if ctx.attacker_has_vampire && !is_self && take > 0.0 {
        out.vampire_heal = (take * 0.5).floor();
    }

    // Directional view damage kick (`v_dmg_pitch`, `v_dmg_roll`, `v_dmg_time`).
    if target.is_client && (take > 0.0 || out.armor_saved > 0.0) {
        let vk = compute_view_kick(
            &ctx.view_kick_rule,
            take,
            out.armor_saved,
            length3(out.knockback_delta),
            target.health.max(1.0),
            to_attacker_3d,
            normalize3_or_zero(target.forward),
            normalize3_or_zero(target.right),
            ctx.time_secs,
        );
        target.view_kick = vk;
        out.view_kick = vk;
    }

    if target.health <= 0.0 {
        out.killed = true;
        out.gibbed = if target.gib_strict_lt {
            target.health < target.gib_threshold
        } else {
            target.health <= target.gib_threshold
        };
    }

    out
}

#[allow(clippy::too_many_arguments)]
fn compute_view_kick(
    rule: &ViewKickRule,
    blood: f32,
    armor: f32,
    knockback_mag: f32,
    health: f32,
    to_attacker_3d: Option<Vec3>,
    forward: Vec3,
    right: Vec3,
    time_secs: f32,
) -> ViewKickState {
    let total = blood + armor;
    let kick = if rule.q2_health_ratio {
        let mut k = (knockback_mag * 100.0) / health.max(1.0);
        if k < total * 0.5 {
            k = total * 0.5;
        }
        k.clamp(rule.min_kick, rule.max_kick) * rule.scale
    } else if rule.low_health_boost {
        let health_scale = if health < 40.0 { 1.0 } else { 40.0 / health };
        (total * health_scale).clamp(rule.min_kick, rule.max_kick) * rule.scale
    } else {
        (total * 0.5).clamp(rule.min_kick, rule.max_kick) * rule.scale
    };

    let (pitch, roll) = if let Some(dir) = to_attacker_3d {
        let front = dot3(dir, forward);
        let side = dot3(dir, right);
        (-kick * front, kick * side)
    } else {
        (-kick, 0.0)
    };

    ViewKickState {
        v_dmg_pitch: pitch,
        v_dmg_roll: roll,
        v_dmg_time: time_secs + rule.duration_secs,
        damage_alpha: (total * 0.01).clamp(0.2, 0.6),
    }
}

/// Parameters controlling how [`evaluate_splash`] computes falloff, LOS, and damage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplashEvalParams {
    pub attacker: EntityId,
    pub inflictor: EntityId,
    pub ignore_entity: Option<EntityId>,
    pub time_secs: f32,
    pub attacker_damage_mult: f32,
    pub quad_order: QuadOrder,
    pub distance_mode: SplashDistanceMode,
    pub falloff_law: SplashFalloffLaw,
    pub knockback_rule: KnockbackRule,
    pub view_kick_rule: ViewKickRule,
    pub extra_flags: DamageFlags,
    pub means_of_death: u32,
    pub friendly_fire: bool,
    pub attacker_team: Option<u8>,
    pub attacker_has_vampire: bool,
    pub is_lightning_discharge: bool,
    pub is_prox_mine: bool,
    pub teamplay1_blocks_self_damage: bool,
    pub power_armor_min_cell_floor: bool,
}

impl SplashEvalParams {
    pub fn q1_explosion(attacker: EntityId, inflictor: EntityId, quad_mult: f32) -> Self {
        Self {
            attacker,
            inflictor,
            ignore_entity: None,
            time_secs: 0.0,
            attacker_damage_mult: quad_mult,
            quad_order: QuadOrder::PostFalloff,
            distance_mode: SplashDistanceMode::AabbCenter,
            falloff_law: SplashFalloffLaw::LinearRate,
            knockback_rule: KnockbackRule::q1_walk(),
            view_kick_rule: ViewKickRule::q1(),
            extra_flags: DamageFlags::RADIUS,
            means_of_death: 0,
            friendly_fire: true,
            attacker_team: None,
            attacker_has_vampire: false,
            is_lightning_discharge: false,
            is_prox_mine: false,
            teamplay1_blocks_self_damage: false,
            power_armor_min_cell_floor: false,
        }
    }

    pub fn q2_explosion(attacker: EntityId, inflictor: EntityId, quad_mult: f32) -> Self {
        Self {
            attacker,
            inflictor,
            ignore_entity: None,
            time_secs: 0.0,
            attacker_damage_mult: quad_mult,
            quad_order: QuadOrder::PreFalloff,
            distance_mode: SplashDistanceMode::AabbCenter,
            falloff_law: SplashFalloffLaw::LinearRate,
            knockback_rule: KnockbackRule::q2_mass_scaled(),
            view_kick_rule: ViewKickRule::q2(),
            extra_flags: DamageFlags::RADIUS,
            means_of_death: 0,
            friendly_fire: true,
            attacker_team: None,
            attacker_has_vampire: false,
            is_lightning_discharge: false,
            is_prox_mine: false,
            teamplay1_blocks_self_damage: false,
            power_armor_min_cell_floor: false,
        }
    }

    pub fn q2_bfg_explode(attacker: EntityId, inflictor: EntityId, quad_mult: f32) -> Self {
        Self {
            attacker,
            inflictor,
            ignore_entity: Some(attacker),
            time_secs: 0.0,
            attacker_damage_mult: quad_mult,
            quad_order: QuadOrder::PreFalloff,
            distance_mode: SplashDistanceMode::AabbCenter,
            falloff_law: SplashFalloffLaw::SqrtRadius,
            knockback_rule: KnockbackRule::None,
            view_kick_rule: ViewKickRule::q2(),
            extra_flags: DamageFlags::ENERGY,
            means_of_death: 0,
            friendly_fire: true,
            attacker_team: None,
            attacker_has_vampire: false,
            is_lightning_discharge: false,
            is_prox_mine: false,
            teamplay1_blocks_self_damage: false,
            power_armor_min_cell_floor: false,
        }
    }

    pub fn q3_explosion(attacker: EntityId, inflictor: EntityId, quad_mult: f32) -> Self {
        Self {
            attacker,
            inflictor,
            ignore_entity: None,
            time_secs: 0.0,
            attacker_damage_mult: quad_mult,
            quad_order: QuadOrder::PreFalloff,
            distance_mode: SplashDistanceMode::AabbEdge,
            falloff_law: SplashFalloffLaw::LinearRadius,
            knockback_rule: KnockbackRule::q3_mass_scaled(),
            view_kick_rule: ViewKickRule::q3(),
            extra_flags: DamageFlags::RADIUS,
            means_of_death: 0,
            friendly_fire: true,
            attacker_team: None,
            attacker_has_vampire: false,
            is_lightning_discharge: false,
            is_prox_mine: false,
            teamplay1_blocks_self_damage: false,
            power_armor_min_cell_floor: false,
        }
    }
}

/// Record of one target struck by [`evaluate_splash`].
#[derive(Clone, Debug, PartialEq)]
pub struct SplashHit {
    pub target_id: EntityId,
    pub distance: f32,
    pub pre_armor_points: f32,
    pub outcome: DamageOutcome,
}

/// Computes exact splash distance from `explosion_origin` to `target` using `mode`.
pub fn splash_distance(
    explosion_origin: Vec3,
    target: &CombatActor,
    mode: SplashDistanceMode,
) -> f32 {
    match mode {
        SplashDistanceMode::AabbCenter => length3(sub3(explosion_origin, target.aabb_center())),
        SplashDistanceMode::AabbEdge => {
            let absmin = target.absmin();
            let absmax = target.absmax();
            let dx = if explosion_origin.x < absmin.x {
                absmin.x - explosion_origin.x
            } else if explosion_origin.x > absmax.x {
                explosion_origin.x - absmax.x
            } else {
                0.0
            };
            let dy = if explosion_origin.y < absmin.y {
                absmin.y - explosion_origin.y
            } else if explosion_origin.y > absmax.y {
                explosion_origin.y - absmax.y
            } else {
                0.0
            };
            let dz = if explosion_origin.z < absmin.z {
                absmin.z - explosion_origin.z
            } else if explosion_origin.z > absmax.z {
                explosion_origin.z - absmax.z
            } else {
                0.0
            };
            length3(vec3(dx, dy, dz))
        }
    }
}

/// Evaluates radius splash damage across `targets`, enforcing `CanDamage` LOS
/// (and dual-LOS from both `explosion_origin` and `attacker_origin` when
/// `splash.require_dual_los` is set, matching Q2 `bfg_explode`).
pub fn evaluate_splash(
    world: &dyn SpatialQuery,
    explosion_origin: Vec3,
    attacker_origin: Vec3,
    splash: &SplashSpec,
    params: &SplashEvalParams,
    targets: &mut [CombatActor],
) -> Vec<SplashHit> {
    let mut hits = Vec::new();
    let radius = splash.radius.max(1.0);
    let base_max = match params.quad_order {
        QuadOrder::PreFalloff => splash.max_damage * params.attacker_damage_mult,
        QuadOrder::PostFalloff => splash.max_damage,
    };

    for target in targets.iter_mut() {
        if !target.takedamage {
            continue;
        }
        if params.ignore_entity == Some(target.id) {
            continue;
        }

        let dist = splash_distance(explosion_origin, target, params.distance_mode);
        if dist >= radius {
            continue;
        }

        let mut points = match params.falloff_law {
            SplashFalloffLaw::LinearRate => base_max - splash.falloff_per_unit * dist,
            SplashFalloffLaw::LinearRadius => base_max * (1.0 - dist / radius),
            SplashFalloffLaw::SqrtRadius => base_max * (1.0 - (dist / radius).sqrt()),
        };
        points *= splash.damage_scale;

        if points <= 0.0 {
            continue;
        }

        // Primary LOS from explosion origin.
        if !can_damage(
            world,
            target.id,
            target.origin,
            target.mins,
            target.maxs,
            explosion_origin,
            Some(params.inflictor),
        ) {
            continue;
        }

        // Dual-LOS from attacker origin (Q2 `bfg_explode`, `g_weapon.c:738-741`).
        if splash.require_dual_los
            && !can_damage(
                world,
                target.id,
                target.origin,
                target.mins,
                target.maxs,
                attacker_origin,
                Some(params.attacker),
            )
        {
            continue;
        }

        let is_self = target.id == params.attacker;
        // In Q1/Q2 `self_scale` applies to points before `evaluate_damage` (`PostFalloff` multiplies after!).
        // In Q3 `G_Damage`, self-half is applied after knockback (`apply_self_half`).
        let (dmg_points, apply_self_half_after_kb) = if is_self && splash.self_scale != 1.0 {
            match params.distance_mode {
                SplashDistanceMode::AabbEdge => (points, true),
                SplashDistanceMode::AabbCenter => (points * splash.self_scale, false),
            }
        } else {
            (points, false)
        };

        let dir = normalize3_or_zero(sub3(target.aabb_center(), explosion_origin));
        let mut dctx = DamageContext {
            attacker: params.attacker,
            inflictor: params.inflictor,
            attacker_origin,
            inflictor_origin: explosion_origin,
            hit_point: target.aabb_center(),
            hit_normal: scale3(dir, -1.0),
            hit_dir: dir,
            time_secs: params.time_secs,
            spec: DamageSpec {
                amount: dmg_points,
                knockback: points * splash.knockback_scale,
                flags: params.extra_flags,
                damage_scale: 1.0,
                splash: None,
                means_of_death: params.means_of_death,
            },
            attacker_damage_mult: params.attacker_damage_mult,
            quad_order: params.quad_order,
            knockback_rule: params.knockback_rule,
            view_kick_rule: params.view_kick_rule,
            surprise_bonus: None,
            friendly_fire: params.friendly_fire,
            attacker_team: params.attacker_team,
            attacker_has_vampire: params.attacker_has_vampire,
            apply_self_half: apply_self_half_after_kb,
            is_explosion: true,
            is_lightning_discharge: params.is_lightning_discharge,
            is_falling: false,
            is_lava_or_slime: false,
            is_prox_mine: params.is_prox_mine,
            is_juiced: false,
            same_tick_surprise_bonus: false,
            teamplay1_blocks_self_damage: params.teamplay1_blocks_self_damage,
            power_armor_min_cell_floor: params.power_armor_min_cell_floor,
        };

        let outcome = evaluate_damage(target, &mut dctx);
        hits.push(SplashHit {
            target_id: target.id,
            distance: dist,
            pre_armor_points: dmg_points,
            outcome,
        });
    }

    hits
}

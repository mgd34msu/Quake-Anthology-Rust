// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease/missionpack species live spawns. Port of the spawn
//! factories and power-armor/proboscis data in
//! `src/content/q2/rerelease/monsters/base-variants/proboscis.ts`
//! (`createProboscis`), `src/content/q2/missionpacks/monsters/
//! power-armor.ts` (`monsterPowerArmor`, `restoreMonsterPowerArmor`),
//! and the `initialize`/`restore` hooks of `boss5.ts`/`gladb.ts`,
//! shaped as [`crate::q2_foundation::Q2MonsterDefinition`] rows for
//! [`crate::q2_runtime::Q2Foundation`] registration (read-only there;
//! this module only supplies the data).
//!
//! Proboscis projectile behavior (trace, sound, damage, owner/segment
//! linking) stays host-bound; this module owns the exact spawn data and
//! the `start` offsets below.

use crate::q2_foundation::{monster_definition, Q2MonsterDefinition};
use crate::q2_missionpack_species::power_armor;

// ---------------------------------------------------------------------------
// Proboscis (`base-variants/proboscis.ts`).
// ---------------------------------------------------------------------------

/// Tip classname (`parasite_proboscis`).
pub const PROBOSCIS_TIP_CLASSNAME: &str = "parasite_proboscis";
/// Segment classname (`parasite_proboscis_segment`).
pub const PROBOSCIS_SEGMENT_CLASSNAME: &str = "parasite_proboscis_segment";
/// Tip model.
pub const PROBOSCIS_TIP_MODEL: &str = "models/monsters/parasite/tip/tris.md2";
/// Segment model.
pub const PROBOSCIS_SEGMENT_MODEL: &str = "models/monsters/parasite/segment/tris.md2";
/// Projectile speed (`tip.speed = 1250`).
pub const PROBOSCIS_SPEED: f64 = 1250.0;
/// Tip clip mask (`3 | 0x2000000 | 0x40000000`).
pub const PROBOSCIS_CLIP_MASK: i32 = 3 | 0x2000000 | 0x40000000;
/// Tip damage on impact (`game.damage(..., 5, ...)`).
pub const PROBOSCIS_HIT_DAMAGE: f64 = 5.0;
/// Drain damage per tick (`game.damage(..., 2, ...)`).
pub const PROBOSCIS_DRAIN_DAMAGE: f64 = 2.0;
/// Drain heal per tick (`health + 2`, capped at max).
pub const PROBOSCIS_DRAIN_HEAL: f64 = 2.0;
/// Drain tick interval (`tip.timestamp = now + 0.1`).
pub const PROBOSCIS_DRAIN_INTERVAL: f64 = 0.1;
/// Attach backtrack (`scale(normalize(...), 12)`).
pub const PROBOSCIS_ATTACH_BACKTRACK: f64 = 12.0;
/// Segment backtrack from the tip (`scale(normalize(...), 8)`).
pub const PROBOSCIS_SEGMENT_BACKTRACK: f64 = 8.0;
/// Tip render flag on attach (`tip.renderFlags |= 32`).
pub const PROBOSCIS_ATTACH_RENDER_FLAGS: i32 = 32;
/// Segment render flags (`segment.renderFlags = 128`).
pub const PROBOSCIS_SEGMENT_RENDER_FLAGS: i32 = 128;
/// Touch-damage flag bit (`(serverFlags & 2) != 0`).
pub const PROBOSCIS_TOUCH_DAMAGE_FLAG: i32 = 2;
/// Tip flag added on fire (`tip.flags |= 8`).
pub const PROBOSCIS_TIP_FLAGS: i32 = 8;
/// Die-means gate (`cause.meansOfDeath === 20`).
pub const PROBOSCIS_DIE_MEANS_OF_DEATH: i32 = 20;
/// Hit sound (`parasite/paratck2.wav`).
pub const PROBOSCIS_HIT_SOUND: &str = "parasite/paratck2.wav";
/// Attach sound (`parasite/paratck3.wav`).
pub const PROBOSCIS_ATTACH_SOUND: &str = "parasite/paratck3.wav";
/// Client-visible callback names (`proboscis.callbacks`).
pub const PROBOSCIS_RESET_CALLBACK: &str = "rerelease.parasite.proboscis_reset";
pub const PROBOSCIS_THINK_CALLBACK: &str = "rerelease.parasite.proboscis_think";
pub const PROBOSCIS_TOUCH_CALLBACK: &str = "rerelease.parasite.proboscis_touch";
pub const PROBOSCIS_DIE_CALLBACK: &str = "rerelease.parasite.proboscis_die";
pub const PROBOSCIS_SEGMENT_DRAW_CALLBACK: &str = "rerelease.parasite.proboscis_segment_draw";

/// First break frame (`parasiteFrame.break01`).
pub const PROBOSCIS_FRAME_BREAK01: i32 = 0;
/// First drain frame (`parasiteFrame.drain01`).
pub const PROBOSCIS_FRAME_DRAIN01: i32 = 39;
/// Attach frame (`parasiteFrame.drain06`).
pub const PROBOSCIS_FRAME_DRAIN06: i32 = 44;
/// Retract frame (`parasiteFrame.drain12`).
pub const PROBOSCIS_FRAME_DRAIN12: i32 = 50;

/// Drain offsets, indexed `frame - drain01` (`drainOffsets`).
pub const PROBOSCIS_DRAIN_OFFSETS: [[f64; 3]; 13] = [
    [-1.7, 0.0, 1.2],
    [-2.2, 0.0, -0.6],
    [7.7, 0.0, 7.2],
    [7.2, 0.0, 5.7],
    [6.2, 0.0, 7.8],
    [4.7, 0.0, 6.7],
    [5.0, 0.0, 9.0],
    [5.0, 0.0, 7.0],
    [5.0, 0.0, 10.5],
    [4.5, 0.0, 9.7],
    [1.5, 0.0, 12.0],
    [2.9, 0.0, 11.0],
    [2.1, 0.0, 7.6],
];
/// Break offsets, indexed `frame - break01`, 20 entries (`breakOffsets`).
pub const PROBOSCIS_BREAK: [[f64; 3]; 20] = [
    [7.0, 0.0, 7.0],
    [6.3, 14.5, 4.0],
    [8.5, 0.0, 5.6],
    [5.0, -15.25, 4.0],
    [9.5, -1.8, 5.9],
    [6.2, 14.0, 4.0],
    [12.25, 7.5, 1.4],
    [13.8, 0.0, -2.4],
    [13.8, 0.0, -4.0],
    [0.1, 0.0, -0.7],
    [5.0, 0.0, 3.7],
    [11.0, 0.0, 4.0],
    [13.5, 0.0, -4.0],
    [13.5, 0.0, -4.0],
    [0.2, 0.0, -0.7],
    [3.9, 0.0, 3.6],
    [8.5, 0.0, 5.0],
    [14.0, 0.0, -4.0],
    [14.0, 0.0, -4.0],
    [0.1, 0.0, -0.5],
];
/// Fallback mouth offset (`{ x: 8, y: 0, z: 6 }`).
pub const PROBOSCIS_FALLBACK_OFFSET: [f64; 3] = [8.0, 0.0, 6.0];

/// `start()`: mouth offset for the owner's current frame. Frames
/// 0-19 (`break01`..`break20`) and 39-51 (`drain01`..`drain13`) select
/// from the two offset tables; every other frame falls back.
pub fn proboscis_start_offset(frame: i32) -> [f64; 3] {
    let break_index = frame - PROBOSCIS_FRAME_BREAK01;
    if (0..20).contains(&break_index) {
        return PROBOSCIS_BREAK[break_index as usize];
    }
    let drain_index = frame - PROBOSCIS_FRAME_DRAIN01;
    if (0..13).contains(&drain_index) {
        return PROBOSCIS_DRAIN_OFFSETS[drain_index as usize];
    }
    PROBOSCIS_FALLBACK_OFFSET
}

/// Static spawn data for the proboscis tip (`fire` factory body).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProboscisSpawn {
    pub classname: &'static str,
    pub kind: &'static str,
    pub model: &'static str,
    pub clip_mask: i32,
    pub speed: f64,
    pub projectile: bool,
    pub render_flags: i32,
    pub flags: i32,
    pub health: f64,
    pub mass: f64,
    pub motion: &'static str,
    pub solid: &'static str,
    pub think: &'static str,
    pub touch: &'static str,
    pub die: &'static str,
}

/// Tip spawn spec (`base-variants/proboscis.ts` `fire`).
pub fn proboscis_tip_spawn() -> ProboscisSpawn {
    ProboscisSpawn {
        classname: PROBOSCIS_TIP_CLASSNAME,
        kind: "proboscis",
        model: PROBOSCIS_TIP_MODEL,
        clip_mask: PROBOSCIS_CLIP_MASK,
        speed: PROBOSCIS_SPEED,
        projectile: true,
        render_flags: 0,
        flags: PROBOSCIS_TIP_FLAGS,
        health: 0.0,
        mass: 0.0,
        motion: "fly-missile",
        solid: "box",
        think: PROBOSCIS_THINK_CALLBACK,
        touch: PROBOSCIS_TOUCH_CALLBACK,
        die: PROBOSCIS_DIE_CALLBACK,
    }
}

/// Segment spawn spec (`fire`'s `parasite_proboscis_segment`,
/// `renderFlags = 128`, `postthink = draw`).
pub fn proboscis_segment_spawn() -> ProboscisSpawn {
    ProboscisSpawn {
        classname: PROBOSCIS_SEGMENT_CLASSNAME,
        kind: "proboscis_segment",
        model: PROBOSCIS_SEGMENT_MODEL,
        clip_mask: 0,
        speed: 0.0,
        projectile: false,
        render_flags: PROBOSCIS_SEGMENT_RENDER_FLAGS,
        flags: 0,
        health: 0.0,
        mass: 0.0,
        motion: "stationary",
        solid: "none",
        think: PROBOSCIS_SEGMENT_DRAW_CALLBACK,
        touch: "",
        die: "",
    }
}

// ---------------------------------------------------------------------------
// Proboscis live orchestration (`base-variants/proboscis.ts`
// `createProboscis`): pure kernels returning host-executed plans for
// `reset`/`die`/`retract`/`hit`/`touch`/`think`/`draw`/`fire`.
// Spawn specs and callback names above stay the spawn/dispatch source;
// this layer ports the branch order exactly.
//
// HOST REMAINDER (documented, not faked): entity create/remove/move,
// motion/solid/link/show/schedule, owner move/nextFrame/enemy/skin
// writes, tip style/speed/pos/enemy/render/timestamp writes, body and
// combat reads, `host.trace`/`predictedDirection`/`rereleaseRandom`,
// `game.damage`, sounds/emits and combat create/setHealth stay
// host-bound. Spread/retract-speed/arrival laws reuse
// `q2_rerelease_variant_defs` kernels and mouth projection reuses
// `q2_monster_director::project_flash`; nothing here invents a trace
// result or a spawned entity.
// ---------------------------------------------------------------------------

/// Owner move while the tip is live (`parasite_move_fire_proboscis`).
pub const PROBOSCIS_FIRE_MOVE: &str = "parasite_move_fire_proboscis";
/// Owner move on a wall hit (`parasite_move_break`).
pub const PROBOSCIS_BREAK_MOVE: &str = "parasite_move_break";
/// Tip style: flying.
pub const PROBOSCIS_STYLE_FLYING: i32 = 0;
/// Tip style: attached/draining.
pub const PROBOSCIS_STYLE_ATTACHED: i32 = 1;
/// Tip style: retracting.
pub const PROBOSCIS_STYLE_RETRACTING: i32 = 2;
/// Tip style: arrived home (next think is `reset`).
pub const PROBOSCIS_STYLE_ARRIVED: i32 = 3;
/// Attached line trace mask (`mask: 3`).
pub const PROBOSCIS_ATTACHED_TRACE_MASK: i32 = 3;

fn v_add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn v_sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn v_scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn v_len(a: [f64; 3]) -> f64 {
    a[0].hypot(a[1]).hypot(a[2])
}
fn v_norm(a: [f64; 3]) -> [f64; 3] {
    let m = v_len(a);
    if m == 0.0 {
        a
    } else {
        v_scale(a, 1.0 / m)
    }
}
fn v_dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn v_to_angles_native_ai(value: [f64; 3]) -> [f64; 3] {
    let yaw = if value[0] == 0.0 && value[1] == 0.0 {
        0.0
    } else {
        value[1].atan2(value[0]) * 180.0 / std::f64::consts::PI
    };
    let forward = value[0].hypot(value[1]);
    let pitch = value[2].atan2(forward) * 180.0 / std::f64::consts::PI;
    [-pitch, if yaw < 0.0 { yaw + 360.0 } else { yaw }, 0.0]
}

/// `start()` as an absolute position: mouth offset for `frame`
/// projected from the owner body (`projectFlash`).
pub fn proboscis_start(owner_origin: [f64; 3], owner_yaw: f64, frame: i32) -> [f64; 3] {
    crate::q2_monster_director::project_flash(
        owner_origin,
        owner_yaw,
        proboscis_start_offset(frame),
    )
}

/// `reset` outcome: host clears the owner link / removes entities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProboscisResetPlan {
    pub clear_owner_link: bool,
    pub remove_segment: bool,
    pub remove_tip: bool,
}

/// `reset` given entity presence (host looked up `tip.owner` /
/// `tip.proboscus`).
pub fn proboscis_reset_plan(has_owner: bool, has_segment: bool) -> ProboscisResetPlan {
    ProboscisResetPlan {
        clear_owner_link: has_owner,
        remove_segment: has_segment,
        remove_tip: true,
    }
}

/// `die` gate: host runs the reset plan when true.
pub fn proboscis_die_should_reset(kind_is_q2: bool, means_of_death: i32) -> bool {
    kind_is_q2 && means_of_death == PROBOSCIS_DIE_MEANS_OF_DEATH
}

/// `retract` outcome: host sets owner frame / tip fields and links.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProboscisRetractPlan {
    pub owner_next_frame: Option<i32>,
    pub tip_style: i32,
    pub tip_speed: f64,
    pub motion: &'static str,
    pub solid: &'static str,
    pub link: bool,
}

/// `retract` given owner move, tip style and speed.
pub fn proboscis_retract_plan(
    owner_move_is_fire: bool,
    style: i32,
    speed: f64,
) -> ProboscisRetractPlan {
    ProboscisRetractPlan {
        owner_next_frame: if owner_move_is_fire {
            Some(PROBOSCIS_FRAME_DRAIN12)
        } else {
            None
        },
        tip_style: PROBOSCIS_STYLE_RETRACTING,
        tip_speed: if style != PROBOSCIS_STYLE_RETRACTING {
            crate::q2_rerelease_variant_defs::proboscis_retracted_speed(speed)
        } else {
            speed
        },
        motion: "stationary",
        solid: "none",
        link: true,
    }
}

/// Host classification of `other` for `hit`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProboscisOther {
    pub has_body: bool,
    pub is_player: bool,
    pub is_enemy: bool,
    pub is_monster: bool,
    pub has_damage_flag: bool,
    pub can_take_damage: bool,
    pub origin: [f64; 3],
}

/// `hit` branch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProboscisHitAction {
    Ignore,
    Attach,
    Retract,
    Break,
}

/// `hit` outcome: host applies owner/tip writes, damage, hit emit,
/// tip move and think schedule (non-ignored: stationary/none).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProboscisHitPlan {
    pub action: ProboscisHitAction,
    pub owner_next_frame: Option<i32>,
    pub owner_set_move: Option<&'static str>,
    pub owner_new_angles: Option<[f64; 3]>,
    pub tip_style: i32,
    pub tip_speed: f64,
    pub tip_pos1: Option<[f64; 3]>,
    pub tip_render_add: i32,
    pub tip_origin: [f64; 3],
    pub target_enemy: bool,
    pub attach_sound: Option<&'static str>,
    pub hit_sound: &'static str,
    pub damage: bool,
    pub damage_amount: f64,
    pub schedule: bool,
}

/// `hit` plan: owner gate, attach vs retract/break, then damage/emit/
/// move/schedule tail. Host supplies trace point/normal/other reads.
pub fn proboscis_hit_plan(
    owner_present: bool,
    owner_move_is_fire: bool,
    owner_angles: [f64; 3],
    tip_origin: [f64; 3],
    tip_angles: [f64; 3],
    tip_style: i32,
    tip_speed: f64,
    other: ProboscisOther,
    point: [f64; 3],
    normal: [f64; 3],
    start_solid: bool,
) -> ProboscisHitPlan {
    if !owner_present || !owner_move_is_fire {
        return ProboscisHitPlan {
            action: ProboscisHitAction::Ignore,
            owner_next_frame: None,
            owner_set_move: None,
            owner_new_angles: None,
            tip_style,
            tip_speed,
            tip_pos1: None,
            tip_render_add: 0,
            tip_origin,
            target_enemy: false,
            attach_sound: None,
            hit_sound: "",
            damage: false,
            damage_amount: 0.0,
            schedule: false,
        };
    }
    let do_damage = other.can_take_damage;
    let dmg = if do_damage { PROBOSCIS_HIT_DAMAGE } else { 0.0 };
    if other.has_body && (other.is_player || other.is_enemy) {
        let position = if start_solid {
            point
        } else {
            v_sub(
                point,
                v_scale(v_norm(v_sub(tip_origin, point)), PROBOSCIS_ATTACH_BACKTRACK),
            )
        };
        ProboscisHitPlan {
            action: ProboscisHitAction::Attach,
            owner_next_frame: Some(PROBOSCIS_FRAME_DRAIN06),
            owner_set_move: None,
            owner_new_angles: None,
            tip_style: PROBOSCIS_STYLE_ATTACHED,
            tip_speed,
            tip_pos1: Some(v_sub(position, other.origin)),
            tip_render_add: PROBOSCIS_ATTACH_RENDER_FLAGS,
            tip_origin: position,
            target_enemy: true,
            attach_sound: Some(PROBOSCIS_ATTACH_SOUND),
            hit_sound: PROBOSCIS_HIT_SOUND,
            damage: do_damage,
            damage_amount: dmg,
            schedule: true,
        }
    } else {
        let position = v_add(point, normal);
        if other.is_monster || other.has_damage_flag {
            let rp = proboscis_retract_plan(owner_move_is_fire, tip_style, tip_speed);
            ProboscisHitPlan {
                action: ProboscisHitAction::Retract,
                owner_next_frame: rp.owner_next_frame,
                owner_set_move: None,
                owner_new_angles: None,
                tip_style: rp.tip_style,
                tip_speed: rp.tip_speed,
                tip_pos1: None,
                tip_render_add: 0,
                tip_origin: position,
                target_enemy: false,
                attach_sound: None,
                hit_sound: PROBOSCIS_HIT_SOUND,
                damage: do_damage,
                damage_amount: dmg,
                schedule: true,
            }
        } else {
            ProboscisHitPlan {
                action: ProboscisHitAction::Break,
                owner_next_frame: None,
                owner_set_move: Some(PROBOSCIS_BREAK_MOVE),
                owner_new_angles: Some([owner_angles[0], tip_angles[1], owner_angles[2]]),
                tip_style: PROBOSCIS_STYLE_ATTACHED,
                tip_speed,
                tip_pos1: None,
                tip_render_add: 0,
                tip_origin: position,
                target_enemy: false,
                attach_sound: None,
                hit_sound: PROBOSCIS_HIT_SOUND,
                damage: do_damage,
                damage_amount: dmg,
                schedule: true,
            }
        }
    }
}

/// `touch` plan: contact other at the tip origin, plane normal or zero.
pub fn proboscis_touch_plan(
    owner_present: bool,
    owner_move_is_fire: bool,
    owner_angles: [f64; 3],
    tip_origin: [f64; 3],
    tip_angles: [f64; 3],
    tip_style: i32,
    tip_speed: f64,
    other: ProboscisOther,
    plane_normal: Option<[f64; 3]>,
) -> ProboscisHitPlan {
    let normal = plane_normal.unwrap_or([0.0, 0.0, 0.0]);
    proboscis_hit_plan(
        owner_present,
        owner_move_is_fire,
        owner_angles,
        tip_origin,
        tip_angles,
        tip_style,
        tip_speed,
        other,
        tip_origin,
        normal,
        false,
    )
}

/// Attached drain tick: host damages the enemy, heals the owner,
/// updates skin and the tip timestamp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProboscisDrain {
    pub damage_amount: f64,
    pub damage_normal: [f64; 3],
    pub owner_health: f64,
    pub owner_skin: i32,
    pub tip_timestamp: f64,
}

/// `think` outcome: host reschedules every non-reset leg, then applies
/// the move/retract/drain/link writes for the returned leg.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProboscisThink {
    Reset(ProboscisResetPlan),
    /// Tip reached the mouth: host sets tip style
    /// [`PROBOSCIS_STYLE_ARRIVED`] and think to [`PROBOSCIS_RESET_CALLBACK`]
    /// and moves the tip home to `origin`.
    RetractArrived {
        origin: [f64; 3],
    },
    RetractStep {
        origin: [f64; 3],
    },
    AttachedRetract(ProboscisRetractPlan),
    Attached {
        origin: [f64; 3],
        angles: [f64; 3],
        drain: Option<ProboscisDrain>,
    },
    AttachedBlocked {
        revert_origin: [f64; 3],
        retract: ProboscisRetractPlan,
    },
    FlyingRetract(ProboscisRetractPlan),
    Hold,
}

/// `think` plan over host-scoped reads. Host traces the attached line
/// `from -> target+pos1` (mask 3) before calling and passes the
/// fraction/normal; `target_present` folds body+combat+health checks.
#[allow(clippy::too_many_arguments)]
pub fn proboscis_think_plan(
    owner_context_present: bool,
    owner_entity_present: bool,
    segment_present: bool,
    owner_move_is_fire: bool,
    tip_style: i32,
    tip_speed: f64,
    tip_origin: [f64; 3],
    tip_pos1: [f64; 3],
    tip_timestamp: f64,
    enemy_present: bool,
    target_present: bool,
    target_origin: [f64; 3],
    owner_origin: [f64; 3],
    owner_yaw: f64,
    owner_frame: i32,
    frame_seconds: f64,
    now: f64,
    owner_enemy_present: bool,
    owner_enemy_health: f64,
    owner_enemy_origin: [f64; 3],
    owner_health: f64,
    owner_max_health: f64,
    trace_fraction: f64,
    trace_normal: [f64; 3],
) -> ProboscisThink {
    if !owner_context_present {
        return ProboscisThink::Reset(proboscis_reset_plan(owner_entity_present, segment_present));
    }
    let from = proboscis_start(owner_origin, owner_yaw, owner_frame);
    if tip_style == PROBOSCIS_STYLE_RETRACTING {
        let direction = v_sub(tip_origin, from);
        let distance = v_len(direction);
        if crate::q2_rerelease_variant_defs::proboscis_arrived(distance, tip_speed, frame_seconds) {
            return ProboscisThink::RetractArrived { origin: from };
        }
        let step = v_scale(v_norm(direction), tip_speed * frame_seconds);
        return ProboscisThink::RetractStep {
            origin: v_sub(tip_origin, step),
        };
    }
    if tip_style == PROBOSCIS_STYLE_ATTACHED && enemy_present {
        if !target_present {
            return ProboscisThink::AttachedRetract(proboscis_retract_plan(
                owner_move_is_fire,
                tip_style,
                tip_speed,
            ));
        }
        let origin = v_add(target_origin, tip_pos1);
        let angles = v_to_angles_native_ai(v_norm(v_sub(origin, from)));
        if trace_fraction != 1.0 {
            return ProboscisThink::AttachedBlocked {
                revert_origin: tip_origin,
                retract: proboscis_retract_plan(owner_move_is_fire, tip_style, tip_speed),
            };
        }
        let drain = if tip_timestamp <= now {
            let hp = (owner_health + PROBOSCIS_DRAIN_HEAL).min(owner_max_health);
            let skin = if hp < owner_max_health / 2.0 { 1 } else { 0 };
            Some(ProboscisDrain {
                damage_amount: PROBOSCIS_DRAIN_DAMAGE,
                damage_normal: trace_normal,
                owner_health: hp,
                owner_skin: skin,
                tip_timestamp: now + PROBOSCIS_DRAIN_INTERVAL,
            })
        } else {
            None
        };
        return ProboscisThink::Attached {
            origin,
            angles,
            drain,
        };
    }
    if tip_style == PROBOSCIS_STYLE_FLYING {
        if !owner_enemy_present || owner_enemy_health <= 0.0 {
            return ProboscisThink::FlyingRetract(proboscis_retract_plan(
                owner_move_is_fire,
                tip_style,
                tip_speed,
            ));
        }
        let delta = v_sub(tip_origin, owner_enemy_origin);
        let over = v_len(delta) > (tip_speed * 2.0) / 15.0;
        let dot = v_dot(v_norm(delta), v_norm(v_sub(tip_origin, owner_origin)));
        if over && dot > 0.0 {
            return ProboscisThink::FlyingRetract(proboscis_retract_plan(
                owner_move_is_fire,
                tip_style,
                tip_speed,
            ));
        }
        return ProboscisThink::Hold;
    }
    ProboscisThink::Hold
}

/// `draw` (segment postthink) outcome.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProboscisDrawPlan {
    pub segment_origin: [f64; 3],
    pub pos2: [f64; 3],
}

/// `draw` given tip/owner presence: `None` when either is missing.
pub fn proboscis_draw_plan(
    tip_present: bool,
    owner_context_present: bool,
    owner_origin: [f64; 3],
    owner_yaw: f64,
    owner_frame: i32,
    tip_origin: [f64; 3],
) -> Option<ProboscisDrawPlan> {
    if !tip_present || !owner_context_present {
        return None;
    }
    let from = proboscis_start(owner_origin, owner_yaw, owner_frame);
    let to = v_sub(
        tip_origin,
        v_scale(v_norm(v_sub(tip_origin, from)), PROBOSCIS_SEGMENT_BACKTRACK),
    );
    Some(ProboscisDrawPlan {
        segment_origin: from,
        pos2: to,
    })
}

/// `fire`'s previous-tip reset, independent of the predicted direction
/// (`fire` resets the live previous tip before computing the aim). The
/// host must apply this before [`proboscis_fire_live_plan`]; a verified
/// `None` direction never skips it (TS order: reset, then
/// `predictedDirection`, then the null return).
pub fn proboscis_fire_previous_reset(
    previous_present: bool,
    previous_style: i32,
    previous_has_owner: bool,
    previous_has_segment: bool,
) -> Option<ProboscisResetPlan> {
    if previous_present && previous_style != PROBOSCIS_STYLE_RETRACTING {
        Some(proboscis_reset_plan(
            previous_has_owner,
            previous_has_segment,
        ))
    } else {
        None
    }
}

/// `fire`'s initial segment `pos2`: `tipOrigin + normalize(tipOrigin -
/// from) * 8`. The host recomputes this after the initial `hit` move
/// (the plan below carries the pre-hit value); the segment `draw`
/// postthink re-derives it every frame regardless.
pub fn proboscis_fire_segment_pos2(tip_origin: [f64; 3], from: [f64; 3]) -> [f64; 3] {
    v_add(
        tip_origin,
        v_scale(v_norm(v_sub(tip_origin, from)), PROBOSCIS_SEGMENT_BACKTRACK),
    )
}

/// `fire` spawn outcome (`None` when predicted direction is missing;
/// the previous-tip reset still applies first — see
/// [`proboscis_fire_previous_reset`]). Host creates tip/segment from
/// [`proboscis_tip_spawn`]/[`proboscis_segment_spawn`], stamps owner
/// links/combat/motion/solid/schedule/show, then traces
/// `from -> from+dir*speed*dt` (mask [`PROBOSCIS_CLIP_MASK`], ignore
/// owner) and calls [`proboscis_hit_plan`] when
/// [`proboscis_fire_needs_hit`] holds, recomputing the segment `pos2`
/// afterwards via [`proboscis_fire_segment_pos2`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProboscisFireLivePlan {
    pub reset_previous: Option<ProboscisResetPlan>,
    pub from: [f64; 3],
    pub direction: [f64; 3],
    pub spread_offset: f64,
    pub tip_origin: [f64; 3],
    pub tip_angles: [f64; 3],
    pub tip_velocity: [f64; 3],
    pub segment_origin: [f64; 3],
    pub segment_pos2: [f64; 3],
}

/// `fire` spawn plan over the previous tip and the host-computed
/// predicted direction. Host order: [`proboscis_fire_previous_reset`],
/// `proboscis_start` for `from`, spread kernel for the offset,
/// `predictedDirection(from, 1250, false, offset)`, then this plan,
/// then the initial trace. Returns `None` when the direction is
/// missing; the previous-tip reset still applied first.
#[allow(clippy::too_many_arguments)]
pub fn proboscis_fire_live_plan(
    previous_present: bool,
    previous_style: i32,
    previous_has_owner: bool,
    previous_has_segment: bool,
    owner_origin: [f64; 3],
    owner_yaw: f64,
    owner_frame: i32,
    random_float: f64,
    predicted_direction: Option<[f64; 3]>,
) -> Option<ProboscisFireLivePlan> {
    let reset_previous = proboscis_fire_previous_reset(
        previous_present,
        previous_style,
        previous_has_owner,
        previous_has_segment,
    );
    let direction = predicted_direction?;
    let from = proboscis_start(owner_origin, owner_yaw, owner_frame);
    let spread_offset = crate::q2_rerelease_variant_defs::proboscis_spread_offset(random_float);
    let tip_angles = v_to_angles_native_ai(direction);
    let tip_velocity = v_scale(direction, PROBOSCIS_SPEED);
    let segment_pos2 = proboscis_fire_segment_pos2(from, from);
    Some(ProboscisFireLivePlan {
        reset_previous,
        from,
        direction,
        spread_offset,
        tip_origin: from,
        tip_angles,
        tip_velocity,
        segment_origin: from,
        segment_pos2,
    })
}

/// Initial `fire` trace gate (`startSolid || fraction < 1`).
pub fn proboscis_fire_needs_hit(start_solid: bool, fraction: f64) -> bool {
    start_solid || fraction < 1.0
}

// ---------------------------------------------------------------------------
// Power armor (`missionpacks/monsters/power-armor.ts`).
// ---------------------------------------------------------------------------

/// Shared monster-power inventory item (`q2:monster-power`).
pub use crate::q2_missionpack_species::MONSTER_POWER_ITEM;

/// Monster power-armor grant (`monsterPowerArmor` result).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonsterPowerArmor {
    pub kind: &'static str,
    pub cells: i32,
}

/// Power armor for a classname (`initialize` hooks).
pub fn power_armor_for(classname: &str) -> Option<MonsterPowerArmor> {
    power_armor(classname).map(|(kind, cells)| MonsterPowerArmor { kind, cells })
}

/// Bound-actor key for the restore guard (`WeakSet<OwnedActor>`).
/// Actors are per-spawn-instance; use the runtime actor slot once the
/// host wires it.
pub const POWER_ARMOR_BINDING_RESTORE_NAME: &str = "restoreMonsterPowerArmor";

// ---------------------------------------------------------------------------
// Power-armor inventory binding (`power-armor.ts` host seam).
// The inventory/combat host is genuinely host-shaped (SharedInventoryTable
// + combat authority), so this is a trait seam; the store below is a real
// in-memory implementation that preserves the TS semantics: create once if
// missing, configure cells, bind once per actor (WeakSet), writes preserve
// the capacity captured at bind time, and a missing entry is an error.
// ---------------------------------------------------------------------------

use quake_contracts::gameplay::InventoryEntry;
use quake_contracts::identity::{ActorId, OwnedActor};
use std::collections::{HashMap, HashSet};

/// Minimal host seam for monster power armor.
pub trait PowerArmorHost: Sized {
    fn has_inventory(&self, actor: &ActorId) -> bool;
    fn create_inventory(&mut self, actor: OwnedActor, entries: Vec<InventoryEntry>);
    fn configure_inventory(&mut self, actor: OwnedActor, entry: InventoryEntry);
    fn inventory_entries(&self, actor: &ActorId) -> Vec<InventoryEntry>;
    fn inventory_count(&self, actor: &ActorId, item: &str) -> i32;
    fn set_powered_protection(&mut self, actor: ActorId, kind: &str, cells: i32);
    fn powered_protection(&self, actor: &ActorId) -> Option<(String, i32)>;
    fn bind_power_armor_cells(&mut self, actor: OwnedActor);
    fn is_power_armor_bound(&self, actor: &ActorId) -> bool;
    fn read_power_armor_cells(&self, actor: &ActorId) -> i32;
    fn write_power_armor_cells(&mut self, actor: OwnedActor, count: i32);
}

/// In-memory PowerArmorHost that mirrors the TS `WeakSet` guard and the
/// shared-cell write semantics.
#[derive(Debug, Default, Clone)]
pub struct PowerArmorStore {
    inventory: HashMap<OwnedActor, Vec<InventoryEntry>>,
    powered: HashMap<ActorId, (String, i32)>,
    bindings: HashSet<OwnedActor>,
    /// Capacity captured at first bind (write closure in TS).
    bound_capacity: HashMap<ActorId, i32>,
}

impl PowerArmorStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn monster_power_armor(&mut self, actor: OwnedActor, kind: &str, cells: i32) {
        if !self.has_inventory(actor.id()) {
            self.create_inventory(actor.clone(), Vec::new());
        }
        self.configure_inventory(
            actor.clone(),
            InventoryEntry {
                item: MONSTER_POWER_ITEM.to_string(),
                count: cells,
                capacity: cells,
                count_policy: None,
            },
        );
        let _ = self.restore_monster_power_armor(actor.clone());
        self.set_powered_protection(actor.id().clone(), kind, cells);
    }

    pub fn restore_monster_power_armor(&mut self, actor: OwnedActor) -> Result<(), String> {
        if self.bindings.contains(&actor) {
            return Ok(());
        }
        let entry = self
            .inventory_entries(actor.id())
            .into_iter()
            .find(|e| e.item == MONSTER_POWER_ITEM);
        let entry = entry.ok_or_else(|| {
            "Monster power armor is missing its shared inventory cells".to_string()
        })?;
        // Record the capacity at bind time; later writes preserve it.
        self.bound_capacity
            .insert(actor.id().clone(), entry.capacity);
        self.bindings.insert(actor.clone());
        self.bind_power_armor_cells(actor);
        Ok(())
    }
}

impl PowerArmorHost for PowerArmorStore {
    fn has_inventory(&self, actor: &ActorId) -> bool {
        self.inventory.keys().any(|owned| owned.id() == actor)
    }
    fn create_inventory(&mut self, actor: OwnedActor, entries: Vec<InventoryEntry>) {
        self.inventory.entry(actor).or_insert(entries);
    }
    fn configure_inventory(&mut self, actor: OwnedActor, entry: InventoryEntry) {
        let vec = self.inventory.entry(actor.clone()).or_default();
        if let Some(pos) = vec.iter().position(|e| e.item == entry.item) {
            vec[pos] = entry;
        } else {
            vec.push(entry);
        }
    }
    fn inventory_entries(&self, actor: &ActorId) -> Vec<InventoryEntry> {
        for (owned, entries) in &self.inventory {
            if owned.id() == actor {
                return entries.clone();
            }
        }
        Vec::new()
    }
    fn inventory_count(&self, actor: &ActorId, item: &str) -> i32 {
        for (owned, entries) in &self.inventory {
            if owned.id() == actor {
                if let Some(e) = entries.iter().find(|e| e.item == item) {
                    return e.count;
                }
            }
        }
        0
    }
    fn set_powered_protection(&mut self, actor: ActorId, kind: &str, cells: i32) {
        self.powered.insert(actor, (kind.to_string(), cells));
    }
    fn powered_protection(&self, actor: &ActorId) -> Option<(String, i32)> {
        self.powered.get(actor).cloned()
    }
    fn bind_power_armor_cells(&mut self, actor: OwnedActor) {
        // Insert the WeakSet mark; restore relies on this via the free
        // function path. Capacity is captured once for writes.
        if !self.bindings.contains(&actor) {
            self.bindings.insert(actor.clone());
            if let Some(e) = self
                .inventory_entries(actor.id())
                .into_iter()
                .find(|e| e.item == MONSTER_POWER_ITEM)
            {
                self.bound_capacity.insert(actor.id().clone(), e.capacity);
            }
        }
    }
    fn is_power_armor_bound(&self, actor: &ActorId) -> bool {
        self.bindings.iter().any(|owned| owned.id() == actor)
    }
    fn read_power_armor_cells(&self, actor: &ActorId) -> i32 {
        self.inventory_count(actor, MONSTER_POWER_ITEM)
    }
    fn write_power_armor_cells(&mut self, actor: OwnedActor, count: i32) {
        let capacity = *self.bound_capacity.get(actor.id()).unwrap_or(&0);
        self.configure_inventory(
            actor,
            InventoryEntry {
                item: MONSTER_POWER_ITEM.to_string(),
                count,
                capacity,
                count_policy: None,
            },
        );
    }
}

/// Free-function wrappers matching the TS names for host wiring.
pub fn monster_power_armor<H: PowerArmorHost>(
    host: &mut H,
    actor: OwnedActor,
    kind: &str,
    cells: i32,
) {
    if !host.has_inventory(actor.id()) {
        host.create_inventory(actor.clone(), Vec::new());
    }
    host.configure_inventory(
        actor.clone(),
        InventoryEntry {
            item: MONSTER_POWER_ITEM.to_string(),
            count: cells,
            capacity: cells,
            count_policy: None,
        },
    );
    let _ = restore_monster_power_armor(host, actor.clone());
    host.set_powered_protection(actor.id().clone(), kind, cells);
}

pub fn restore_monster_power_armor<H: PowerArmorHost>(
    host: &mut H,
    actor: OwnedActor,
) -> Result<(), String> {
    if host.is_power_armor_bound(actor.id()) {
        return Ok(());
    }
    let entry = host
        .inventory_entries(actor.id())
        .into_iter()
        .find(|e| e.item == MONSTER_POWER_ITEM);
    let entry = entry
        .ok_or_else(|| "Monster power armor is missing its shared inventory cells".to_string())?;
    // Capture capacity as TS does in the write closure.
    host.bind_power_armor_cells(actor.clone());
    // Re-ensure bound capacity is recorded (store does it on first bind).
    let _ = entry;
    Ok(())
}

// ---------------------------------------------------------------------------
// Per-species spawn factories (Q2Foundation registration shape).
// ---------------------------------------------------------------------------

fn definition(
    classname: &'static str,
    kind: &'static str,
    model: &'static str,
    health: f64,
    gib_health: f64,
    mass: f64,
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    initial_move: &'static str,
    has_melee: bool,
    has_ranged: bool,
    blind_fire: bool,
    expansion: Option<&'static str>,
) -> Q2MonsterDefinition {
    Q2MonsterDefinition {
        classname,
        kind,
        model,
        health,
        gib_health,
        mass,
        bounds_min,
        bounds_max,
        scale: 1.0,
        initial_move,
        has_melee,
        has_ranged,
        blind_fire,
        skin: 0,
        count: 0,
        expansion,
    }
}

/// Rerelease parasite (`base-variants/parasite.ts` spreads the classic
/// `parasiteDefinition`: 175/-50/250, `parasite_move_stand`).
/// `initialize` sets `yawSpeed = 30`, which is monster-state data, not
/// part of the definition row.
pub fn parasite_rerelease_definition() -> Q2MonsterDefinition {
    definition(
        "monster_parasite",
        "parasite",
        "models/monsters/parasite/tris.md2",
        175.0,
        -50.0,
        250.0,
        [-16.0, -16.0, -24.0],
        [16.0, 16.0, 24.0],
        "parasite_move_stand",
        true,
        false,
        false,
        None,
    )
}

/// Boss5 (`missionpacks/monsters/boss5.ts`): 1500/-500/800,
/// `boss5_move_stand`; `initialize` grants shield power armor.
pub fn boss5_definition() -> Q2MonsterDefinition {
    definition(
        "monster_boss5",
        "boss5",
        "models/monsters/boss5/tris.md2",
        1500.0,
        -500.0,
        800.0,
        [-64.0, -64.0, 0.0],
        [64.0, 64.0, 112.0],
        "boss5_move_stand",
        false,
        true,
        false,
        Some("xatrix"),
    )
}

/// Gladb (`missionpacks/monsters/gladb.ts`): 800/-175/350,
/// `gladb_move_stand`; `initialize` grants shield power armor, melee
/// plus plasma barrages with blind fire.
pub fn gladb_definition() -> Q2MonsterDefinition {
    definition(
        "monster_gladb",
        "gladb",
        "models/monsters/gladb/tris.md2",
        800.0,
        -175.0,
        350.0,
        [-32.0, -32.0, -24.0],
        [32.0, 32.0, 64.0],
        "gladb_move_stand",
        true,
        true,
        true,
        Some("xatrix"),
    )
}

/// Gekk (`missionpacks/monsters/gekk.ts`): 125/-30/300,
/// `gekk_move_stand`.
pub fn gekk_definition() -> Q2MonsterDefinition {
    definition(
        "monster_gekk",
        "gekk",
        "models/monsters/gekk/tris.md2",
        125.0,
        -30.0,
        300.0,
        [-24.0, -24.0, -24.0],
        [24.0, 24.0, 24.0],
        "gekk_move_stand",
        true,
        true,
        false,
        Some("xatrix"),
    )
}

/// Stalker (`missionpacks/monsters/stalker.ts`): 250/-50/250,
/// `stalker_move_stand`.
pub fn stalker_definition() -> Q2MonsterDefinition {
    definition(
        "monster_stalker",
        "stalker",
        "models/monsters/stalker/tris.md2",
        250.0,
        -50.0,
        250.0,
        [-28.0, -28.0, -18.0],
        [28.0, 28.0, 18.0],
        "stalker_move_stand",
        true,
        true,
        false,
        Some("rogue"),
    )
}

/// Proboscis tip (`base-variants/proboscis.ts` `fire` creates
/// `parasite_proboscis` with health 0, gib 0, mass 0 and no move).
/// Sister to [`stalker_definition`]; the `Q2MonsterDefinition` row
/// keeps the director spawn path [`live_definitions`] admitting
/// the projectile class. Bounds are zero (no hull data in TS;
/// `solid = "box"` is host geometry).
pub fn proboscis_tip_definition() -> Q2MonsterDefinition {
    definition(
        PROBOSCIS_TIP_CLASSNAME,
        "proboscis",
        PROBOSCIS_TIP_MODEL,
        0.0,
        0.0,
        0.0,
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0],
        "",
        false,
        false,
        false,
        None,
    )
}

/// Proboscis segment (`fire` creates `parasite_proboscis_segment`
/// with `renderFlags = 128`, no combat record). Sister to
/// [`proboscis_tip_definition`].
pub fn proboscis_segment_definition() -> Q2MonsterDefinition {
    definition(
        PROBOSCIS_SEGMENT_CLASSNAME,
        "proboscis_segment",
        PROBOSCIS_SEGMENT_MODEL,
        0.0,
        0.0,
        0.0,
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0],
        "",
        false,
        false,
        false,
        None,
    )
}

/// Both proboscis projectile rows in `fire` create order (tip,
/// segment). Already exposed as [`ProboscisSpawn`] specs
/// ([`proboscis_tip_spawn`]/[`proboscis_segment_spawn`]); this is
/// the `Q2MonsterDefinition` view the director spawn path admits
/// like [`stalker_definition`].
pub fn proboscis_definitions() -> Vec<Q2MonsterDefinition> {
    vec![proboscis_tip_definition(), proboscis_segment_definition()]
}

/// All proboscis spawn specs (`ProboscisSpawn` view).
pub fn proboscis_spawn_specs() -> Vec<ProboscisSpawn> {
    vec![proboscis_tip_spawn(), proboscis_segment_spawn()]
}

/// Whether a classname is a proboscis projectile. Reuses
/// [`crate::q2_missionpack_ai::is_proboscis`] so there is a single
/// judgement.
pub fn is_proboscis(classname: &str) -> bool {
    crate::q2_missionpack_ai::is_proboscis(classname)
}

/// Whether a classname is a live proboscis projectile (alias of
/// [`is_proboscis`] for the director-admission spelling).
pub fn is_live_proboscis(classname: &str) -> bool {
    is_proboscis(classname)
}

/// Proboscis live projectile rows: (classname, think seed, touch
/// seed, die seed). Mirrors
/// [`crate::q2_missionpack_ai::live_projectile_registrations`]
/// shape, sourced from [`ProboscisSpawn`] (tip: think
/// `proboscis_think`, touch `proboscis_touch`, die `proboscis_die`;
/// segment: think `proboscis_segment_draw`, no touch/die).
pub fn proboscis_live_registrations(
) -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    vec![
        (
            PROBOSCIS_TIP_CLASSNAME,
            PROBOSCIS_THINK_CALLBACK,
            PROBOSCIS_TOUCH_CALLBACK,
            PROBOSCIS_DIE_CALLBACK,
        ),
        (
            PROBOSCIS_SEGMENT_CLASSNAME,
            PROBOSCIS_SEGMENT_DRAW_CALLBACK,
            "",
            "",
        ),
    ]
}

/// Register proboscis projectile classnames into a foundation
/// (mirrors `q2_missionpack_ai::register_missionpack_projectiles`).
pub fn register_proboscis_foundation<H: crate::q2_runtime::Q2Host>(
    foundation: &mut crate::q2_runtime::Q2Foundation<H>,
) -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    let rows = proboscis_live_registrations();
    for (classname, _, _, _) in &rows {
        foundation.register_classname(classname);
    }
    rows
}

/// All live species definitions this module supplies. Rerelease
/// editions register the parasite variant plus the missionpack
/// species and the proboscis projectile rows; classic editions
/// without a missionpack register only the rerelease parasite
/// override data points.
pub fn live_definitions(rerelease: bool) -> Vec<Q2MonsterDefinition> {
    let mut defs = vec![parasite_rerelease_definition()];
    if rerelease {
        defs.extend([
            boss5_definition(),
            gladb_definition(),
            gekk_definition(),
            stalker_definition(),
        ]);
        defs.extend(proboscis_definitions());
    }
    defs
}

/// Lookup a live definition by classname (`monster_definition`).
pub fn live_definition<'a>(
    defs: &'a [Q2MonsterDefinition],
    classname: &str,
) -> Option<&'a Q2MonsterDefinition> {
    monster_definition(defs, classname)
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 player view. Port of `src/content/q2/base/player/view.ts`.
//!
//! The TS module mixes pure view math with host callbacks (body, combat, sound).
//! The kernels parameterize host inputs; the execution layer at the bottom
//! (`q2_damage_feedback_exec` / `q2_build_view_exec` / `q2_client_effects` /
//! `q2_client_animation`) applies the state writes and collects the
//! `game.sound` / `host.emit` legs as event records, crate-style.

use quake_core::math::{angle_vectors_rule, AngleMathRule};

fn clamp(value: f64, minimum: f64, maximum: f64) -> f64 {
    value.max(minimum).min(maximum)
}

/// Port of `addQ2Blend`.
pub fn add_q2_blend(blend: [f64; 4], color: [f64; 3], alpha: f64) -> [f64; 4] {
    if alpha <= 0.0 {
        return blend;
    }
    let total = blend[3] + (1.0 - blend[3]) * alpha;
    let old = blend[3] / total;
    [
        blend[0] * old + color[0] * (1.0 - old),
        blend[1] * old + color[1] * (1.0 - old),
        blend[2] * old + color[2] * (1.0 - old),
        total,
    ]
}

/// Port of `q2PainAnimationFrames`.
pub fn q2_pain_animation_frames(ducked: bool, index: i32) -> (i32, i32) {
    if ducked {
        (168, 172)
    } else {
        (53 + index * 4, 57 + index * 4)
    }
}

/// Port of `q2DeathAnimationFrames`.
pub fn q2_death_animation_frames(ducked: bool, index: i32) -> (i32, i32) {
    if ducked {
        (172, 177)
    } else if index == 0 {
        (177, 183)
    } else if index == 1 {
        (183, 189)
    } else {
        (189, 197)
    }
}

/// Port of `angleDifference`.
pub fn angle_difference(old: f64, current: f64) -> f64 {
    let mut delta = old - current;
    if delta > 180.0 {
        delta -= 360.0;
    }
    if delta < -180.0 {
        delta += 360.0;
    }
    clamp(delta, -45.0, 45.0)
}

/// Damage flash bits: blood 1, armor 2 (not god, invulnerability expired).
pub fn damage_flashes(
    damage_blood: i32,
    damage_armor: i32,
    god: bool,
    invuln_until: f64,
    now: f64,
) -> i32 {
    (if damage_blood != 0 { 1 } else { 0 })
        | if damage_armor != 0 && !god && invuln_until <= now {
            2
        } else {
            0
        }
}

/// Pain sound: channel 2 (`game.sound(entity, path, 2)`).
pub const PAIN_SOUND_CHANNEL: i32 = 2;
/// Powerup warning beep: channel 3 (`game.sound(entity, power.sound, 3)`).
pub const POWER_SOUND_CHANNEL: i32 = 3;

/// Pain sound path: `*pain{severity}_{floor(random * 2) + 1}.wav`.
pub fn pain_sound_path(severity: i32, random: f64) -> String {
    format!("*pain{}_{}.wav", severity, (random * 2.0).floor() as i32 + 1)
}

/// Pain-sound severity bucket from health.
pub fn pain_severity(health: f64) -> i32 {
    if health < 25.0 {
        25
    } else if health < 50.0 {
        50
    } else if health < 75.0 {
        75
    } else {
        100
    }
}

/// Damage blend ratios (blood+armor, powerarmor+armor, armor) / total.
pub fn damage_blend(blood: f64, armor: f64, power_armor: f64, total: f64) -> [f64; 3] {
    [
        (power_armor * 0.0 + armor + blood) / total,
        (power_armor + armor) / total,
        armor / total,
    ]
}

/// Damage alpha: clamped growth, floored at 0.2, capped at 0.6.
pub fn damage_alpha(old: f64, count: f64) -> f64 {
    clamp(old.max(0.0) + count * 0.01, 0.2, 0.6)
}

/// Knockback kick magnitude.
pub fn damage_kick(count: f64, knockback: f64, health: f64) -> f64 {
    (count * 0.5)
        .max(knockback.abs() * 100.0 / health)
        .min(50.0)
}

/// Damage roll/pitch from knockback direction.
pub fn damage_roll_pitch(kick: f64, direction: [f64; 3], view_angles: [f64; 3]) -> (f64, f64) {
    let vectors = angle_vectors_rule(
        quake_contracts::math::Vec3 {
            x: view_angles[0] as f32,
            y: view_angles[1] as f32,
            z: view_angles[2] as f32,
        },
        AngleMathRule::Native,
    );
    let right = [
        vectors.right.x as f64,
        vectors.right.y as f64,
        vectors.right.z as f64,
    ];
    let forward = [
        vectors.forward.x as f64,
        vectors.forward.y as f64,
        vectors.forward.z as f64,
    ];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    (
        kick * dot(direction, right) * 0.3,
        kick * -dot(direction, forward) * 0.3,
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2AnimState {
    pub priority: i32,
    pub duck: bool,
    pub run: bool,
    pub end: i32,
}

/// Port of `advanceQ2PlayerAnimation`. Returns through `frame`.
pub fn advance_q2_player_animation(
    state: &mut Q2AnimState,
    frame: &mut i32,
    grounded: bool,
    duck: bool,
    run: bool,
) {
    let changed = (duck != state.duck && state.priority < 5)
        || (run != state.run && state.priority == 0)
        || (!grounded && state.priority <= 1);
    if !changed {
        if state.priority == 6 {
            if *frame > state.end {
                *frame -= 1;
                return;
            }
        } else if *frame < state.end {
            *frame += 1;
            return;
        }
        if state.priority == 5 {
            return;
        }
        if state.priority == 2 {
            if !grounded {
                return;
            }
            state.priority = 1;
            *frame = 68;
            state.end = 71;
            return;
        }
    }
    state.priority = 0;
    state.duck = duck;
    state.run = run;
    if !grounded {
        state.priority = 2;
        if *frame != 67 {
            *frame = 66;
        }
        state.end = 67;
    } else if run {
        *frame = if duck { 154 } else { 40 };
        state.end = if duck { 159 } else { 45 };
    } else {
        *frame = if duck { 135 } else { 0 };
        state.end = if duck { 153 } else { 39 };
    }
}

/// Bob phase: ducked games run the bob clock 4x.
pub fn bob_time(ducked: bool, bob_time: f64) -> f64 {
    if ducked {
        bob_time * 4.0
    } else {
        bob_time
    }
}

/// Bob amplitude from bob time.
pub fn bob_amplitude(bob_time: f64) -> f64 {
    (bob_time * std::f64::consts::PI).sin().abs()
}

/// Bob cycle index (truncated).
pub fn bob_cycle(bob_time: f64) -> i64 {
    bob_time.trunc() as i64
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewRules {
    pub run_pitch: f64,
    pub run_roll: f64,
    pub bob_pitch: f64,
    pub bob_roll: f64,
    pub bob_up: f64,
    pub gun_offset: [f64; 3],
}

/// Toss/kick angles for the alive view. Inputs: kick angles (weapon or zero),
/// damage/fall ratios, velocity dotted with native forward/right, bob, speed.
/// `bob_phase` is the truncated bob clock (drives the roll sign flip).
#[allow(clippy::too_many_arguments)]
pub fn view_kick_angles(
    kicks: [f64; 3],
    view_angles: [f64; 3],
    velocity: [f64; 3],
    damage_ratio: f64,
    damage_pitch: f64,
    damage_roll: f64,
    fall_ratio: f64,
    fall_value: f64,
    bob: f64,
    bob_phase: i64,
    speed: f64,
    duck: f64,
    rules: ViewRules,
) -> [f64; 3] {
    let vectors = angle_vectors_rule(
        quake_contracts::math::Vec3 {
            x: view_angles[0] as f32,
            y: view_angles[1] as f32,
            z: view_angles[2] as f32,
        },
        AngleMathRule::Native,
    );
    let forward = [
        vectors.forward.x as f64,
        vectors.forward.y as f64,
        vectors.forward.z as f64,
    ];
    let right = [
        vectors.right.x as f64,
        vectors.right.y as f64,
        vectors.right.z as f64,
    ];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let roll_sign = if bob_phase & 1 != 0 { -1.0 } else { 1.0 };
    [
        kicks[0]
            + damage_ratio * damage_pitch
            + fall_ratio * fall_value
            + dot(velocity, forward) * rules.run_pitch
            + bob * rules.bob_pitch * speed * duck,
        kicks[1],
        kicks[2]
            + damage_ratio * damage_roll
            + dot(velocity, right) * rules.run_roll
            + bob * rules.bob_roll * speed * duck * roll_sign,
    ]
}

/// Eye offset (before gun offset is applied separately). `z`: view height,
/// fall term, bob-up term capped at 6, weapon recoil; clamped to [-22, 30].
/// `x`/`y` are the recoil clamped to [-14, 14].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EyeOffsetInput {
    pub recoil: [f64; 3],
    pub view_height: f64,
    pub fall_time: f64,
    pub fall_value: f64,
    pub bob: f64,
    pub speed: f64,
    pub bob_up: f64,
}

pub fn eye_offset(input: EyeOffsetInput, now: f64) -> [f64; 3] {
    let r = input.recoil;
    [
        clamp(r[0], -14.0, 14.0),
        clamp(r[1], -14.0, 14.0),
        clamp(
            input.view_height - ((input.fall_time - now) / 0.3).max(0.0) * input.fall_value * 0.4
                + (input.bob * input.speed * input.bob_up).min(6.0)
                + r[2],
            -22.0,
            30.0,
        ),
    ]
}

/// Gun angles from bob and view-angle deltas.
pub fn gun_angles(
    speed: f64,
    bob: f64,
    bob_phase: i64,
    old_angles: [f64; 3],
    angles: [f64; 3],
    yaw_delta: f64,
) -> [f64; 3] {
    let sign = if bob_phase & 1 != 0 { -1.0 } else { 1.0 };
    [
        speed * bob * 0.005 + angle_difference(old_angles[0], angles[0]) * 0.2,
        speed * bob * 0.01 * sign + yaw_delta * 0.2,
        speed * bob * 0.005 * sign
            + angle_difference(old_angles[2], angles[2]) * 0.2
            + yaw_delta * 0.1,
    ]
}

/// Gun (weapon model) offset in world space from the ruleset gun offset.
pub fn gun_offset(view_angles: [f64; 3], rules: ViewRules) -> [f64; 3] {
    let vectors = angle_vectors_rule(
        quake_contracts::math::Vec3 {
            x: view_angles[0] as f32,
            y: view_angles[1] as f32,
            z: view_angles[2] as f32,
        },
        AngleMathRule::Native,
    );
    let forward = [
        vectors.forward.x as f64,
        vectors.forward.y as f64,
        vectors.forward.z as f64,
    ];
    let right = [
        vectors.right.x as f64,
        vectors.right.y as f64,
        vectors.right.z as f64,
    ];
    let up = [
        vectors.up.x as f64,
        vectors.up.y as f64,
        vectors.up.z as f64,
    ];
    let scale = |v: [f64; 3], s: f64| [v[0] * s, v[1] * s, v[2] * s];
    let add = |a: [f64; 3], b: [f64; 3]| [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
    add(
        add(
            scale(forward, rules.gun_offset[1]),
            scale(right, rules.gun_offset[0]),
        ),
        scale(up, -rules.gun_offset[2]),
    )
}

/// Contents blend color: (color, alpha) for the point contents, or None.
pub fn contents_blend(contents: i32) -> Option<([f64; 3], f64)> {
    if contents & 9 != 0 {
        Some(([1.0, 0.3, 0.0], 0.6))
    } else if contents & 16 != 0 {
        Some(([0.0, 0.1, 0.05], 0.6))
    } else if contents & 32 != 0 {
        Some(([0.5, 0.3, 0.2], 0.4))
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActivePower {
    pub item: &'static str,
    pub until: f64,
    pub sound: &'static str,
    pub color: [f64; 3],
    pub alpha: f64,
}

/// Active powerup (priority: quad, invulnerability, enviro, breather).
pub fn active_power(
    quad_until: f64,
    invuln_until: f64,
    enviro_until: f64,
    breather_until: f64,
    now: f64,
) -> Option<ActivePower> {
    if quad_until > now {
        Some(ActivePower {
            item: "q2:item_quad",
            until: quad_until,
            sound: "items/damage2.wav",
            color: [0.0, 0.0, 1.0],
            alpha: 0.08,
        })
    } else if invuln_until > now {
        Some(ActivePower {
            item: "q2:item_invulnerability",
            until: invuln_until,
            sound: "items/protect2.wav",
            color: [1.0, 1.0, 0.0],
            alpha: 0.08,
        })
    } else if enviro_until > now {
        Some(ActivePower {
            item: "q2:item_enviro",
            until: enviro_until,
            sound: "items/airout.wav",
            color: [0.0, 1.0, 0.0],
            alpha: 0.08,
        })
    } else if breather_until > now {
        Some(ActivePower {
            item: "q2:item_breather",
            until: breather_until,
            sound: "items/airout.wav",
            color: [0.4, 1.0, 0.4],
            alpha: 0.04,
        })
    } else {
        None
    }
}

/// Power warning: beep a 3.0s before expiry; blend while remaining > 30 (ticks)
/// or the blink bit (4) of the remaining tick count is set.
pub fn power_warning(until: f64, now: f64) -> (bool, bool) {
    let remaining = ((until - now) * 10.0).round() as i64;
    (remaining == 30, remaining > 30 || remaining & 4 != 0)
}

/// Powerup timer shown when active.
pub fn power_timer(power: Option<ActivePower>, now: f64) -> Option<(&'static str, i64)> {
    power.map(|p| (p.item, (p.until - now).trunc() as i64))
}

/// Armor display: powered cells blink when regular points are 0 or the blink
/// bit (8) of floor(now * 10) is set; otherwise the regular points.
pub fn armor_display(has_powered: bool, powered_cells: i64, regular_points: i64, now: f64) -> i64 {
    if has_powered && (regular_points == 0 || ((now * 10.0).round() as i64) & 8 != 0) {
        powered_cells
    } else {
        regular_points
    }
}

/// HUD layout bits: scores/help 1, inventory 2 (alive only).
pub fn layout_bits(
    mode_is_deathmatch: bool,
    show_scores: bool,
    health: f64,
    intermission: bool,
    show_help: bool,
    show_inventory: bool,
) -> i32 {
    let scores_help = if mode_is_deathmatch {
        show_scores || health <= 0.0 || intermission
    } else {
        show_scores || show_help
    };
    (if scores_help { 1 } else { 0 }) | (if show_inventory && health > 0.0 { 2 } else { 0 })
}

/// Effects bits from power armor / powerups / god. Inputs: health, power armor
/// time and kind ("screen"/"shield"/"none"), quad/invuln until, invis until,
/// god flag. Returns (effects, render_flags).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2EffectsInput {
    pub health: f64,
    pub power_armor_time: f64,
    /// 0 = none, 1 = screen, 2 = shield.
    pub power_armor_kind: u8,
    pub quad_until: f64,
    pub invuln_until: f64,
    pub invis_until: f64,
    pub god: bool,
}

pub fn q2_effects(input: Q2EffectsInput, now: f64) -> (i32, i32) {
    let Q2EffectsInput {
        health,
        power_armor_time,
        power_armor_kind,
        quad_until,
        invuln_until,
        invis_until,
        god,
    } = input;
    if health <= 0.0 {
        return (0, 0);
    }
    let mut effects = 0i32;
    let mut render_flags = 0i32;
    let flashing = |until: f64| {
        until > now && (until - now > 3.0 || (((until - now) * 10.0).round() as i64) & 4 != 0)
    };
    if power_armor_time > now && power_armor_kind != 0 {
        if power_armor_kind == 1 {
            effects |= 0x200;
        } else {
            effects |= 0x100;
            render_flags |= 0x800;
        }
    }
    if flashing(quad_until) {
        effects |= 0x8000;
    }
    if flashing(invuln_until) {
        effects |= 0x10000;
    }
    if invis_until > now {
        render_flags |= 32;
    }
    if god {
        effects |= 0x100;
        render_flags |= 0x1c00;
    }
    (effects, render_flags)
}

/// Weapon/water loop sound path: fry in damaging water, then railgun/bfg hums,
/// else the weapon's own loop (empty string when silent).
pub fn q2_loop_sound<'a>(
    water_level: i32,
    water_type: i32,
    weapon_name: Option<&str>,
    weapon_loop: &'a str,
) -> &'a str {
    if water_level != 0 && water_type & 24 != 0 {
        "player/fry.wav"
    } else if weapon_name == Some("railgun") {
        "weapons/rg_hum.wav"
    } else if weapon_name == Some("bfg") {
        "weapons/bfg_hum.wav"
    } else {
        weapon_loop
    }
}

#[cfg(test)]
mod view_tests {
    use super::*;

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn blend_cases() {
        // alpha <= 0 passthrough
        let b = [0.1, 0.2, 0.3, 0.4];
        assert_eq!(add_q2_blend(b, [1.0, 0.0, 0.0], 0.0), b);
        // total and weighted mix
        let out = add_q2_blend([0.0, 0.0, 0.0, 0.0], [1.0, 0.3, 0.0], 0.6);
        assert!(near(out[0], 1.0) && near(out[1], 0.3) && near(out[2], 0.0) && near(out[3], 0.6));
        // stacking a second tint raises alpha toward 1
        let out2 = add_q2_blend(out, [0.0, 1.0, 0.0], 0.5);
        assert!(near(out2[3], 0.8));
    }

    #[test]
    fn frame_tables() {
        assert_eq!(q2_pain_animation_frames(true, 2), (168, 172));
        assert_eq!(q2_pain_animation_frames(false, 1), (57, 61));
        assert_eq!(q2_death_animation_frames(true, 0), (172, 177));
        assert_eq!(q2_death_animation_frames(false, 0), (177, 183));
        assert_eq!(q2_death_animation_frames(false, 2), (189, 197));
    }

    #[test]
    fn angle_diff_cases() {
        assert!(near(angle_difference(10.0, 0.0), 10.0));
        assert!(near(angle_difference(300.0, 0.0), -45.0));
        assert!(near(angle_difference(0.0, 300.0), 45.0));
        assert!(near(angle_difference(200.0, 0.0), -45.0));
    }

    #[test]
    fn animation_state_machine() {
        // idle grounded: priority 0, ducked flag change triggers reset
        let mut s = Q2AnimState {
            priority: 0,
            duck: false,
            run: false,
            end: 39,
        };
        let mut frame = 0i32;
        advance_q2_player_animation(&mut s, &mut frame, true, true, false);
        assert_eq!((s.priority, s.duck, frame, s.end), (0, true, 135, 153));
        // airborne frame step toward end
        let mut s = Q2AnimState {
            priority: 2,
            duck: false,
            run: false,
            end: 67,
        };
        let mut frame = 66i32;
        advance_q2_player_animation(&mut s, &mut frame, false, false, false);
        assert_eq!(frame, 67);
        // hurt priority 5 blocks duck-change reset; frame still advances
        let mut s = Q2AnimState {
            priority: 5,
            duck: false,
            run: false,
            end: 172,
        };
        let mut frame = 168i32;
        advance_q2_player_animation(&mut s, &mut frame, true, true, false);
        assert_eq!(frame, 169);
        // dead (6) rewinds when past end
        let mut s = Q2AnimState {
            priority: 6,
            duck: false,
            run: false,
            end: 177,
        };
        let mut frame = 178i32;
        advance_q2_player_animation(&mut s, &mut frame, true, false, false);
        assert_eq!(frame, 177);
        // death landing transition 2 -> 1 on ground
        let mut s = Q2AnimState {
            priority: 2,
            duck: false,
            run: false,
            end: 67,
        };
        let mut frame = 67i32;
        advance_q2_player_animation(&mut s, &mut frame, true, false, false);
        assert_eq!((s.priority, frame, s.end), (1, 68, 71));
    }

    #[test]
    fn damage_cases() {
        assert_eq!(damage_flashes(5, 0, false, 0.0, 1.0), 1);
        assert_eq!(damage_flashes(0, 5, false, 0.0, 1.0), 2);
        assert_eq!(damage_flashes(0, 5, true, 0.0, 1.0), 0);
        assert_eq!(damage_flashes(0, 5, false, 9.0, 1.0), 0);
        assert_eq!(damage_flashes(3, 3, false, 0.0, 1.0), 3);
        assert_eq!(pain_severity(10.0), 25);
        assert_eq!(pain_severity(30.0), 50);
        assert_eq!(pain_severity(60.0), 75);
        assert_eq!(pain_severity(90.0), 100);
        let b = damage_blend(10.0, 20.0, 10.0, 40.0);
        assert!(near(b[0], 0.75) && near(b[1], 0.75) && near(b[2], 0.5));
        assert!(near(damage_alpha(0.0, 30.0), 0.3));
        assert!(near(damage_alpha(0.9, 30.0), 0.6));
        assert!(near(damage_alpha(0.0, 5.0), 0.2));
        assert!(near(damage_kick(10.0, 10.0, 100.0), 10.0));
        assert!(near(damage_kick(10.0, 0.0, 100.0), 5.0));
        assert!(near(damage_kick(400.0, 0.0, 100.0), 50.0));
    }

    #[test]
    fn view_math_cases() {
        assert!(near(bob_time(true, 1.0), 4.0));
        assert!(near(bob_time(false, 1.0), 1.0));
        assert!(near(bob_amplitude(0.5), 1.0));
        assert_eq!(bob_cycle(2.7), 2);
        let off = eye_offset(
            EyeOffsetInput {
                recoil: [20.0, -20.0, 0.0],
                view_height: 10.0,
                fall_time: 0.0,
                fall_value: 0.0,
                bob: 0.0,
                speed: 0.0,
                bob_up: 1.0,
            },
            0.0,
        );
        assert!(near(off[0], 14.0) && near(off[1], -14.0) && near(off[2], 10.0));
        let g = gun_angles(100.0, 1.0, 0, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 0.0);
        assert!(near(g[0], 0.5) && near(g[1], 1.0) && near(g[2], 0.5));
        let g2 = gun_angles(100.0, 1.0, 1, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 0.0);
        assert!(near(g2[1], -1.0) && near(g2[2], -0.5));
    }

    #[test]
    fn presentation_cases() {
        assert_eq!(contents_blend(1), Some(([1.0, 0.3, 0.0], 0.6)));
        assert_eq!(contents_blend(16), Some(([0.0, 0.1, 0.05], 0.6)));
        assert_eq!(contents_blend(32), Some(([0.5, 0.3, 0.2], 0.4)));
        assert_eq!(contents_blend(64), None);
        // priority: quad wins over breather
        let p = active_power(10.0, 0.0, 0.0, 20.0, 5.0).unwrap();
        assert_eq!(p.item, "q2:item_quad");
        assert_eq!(power_timer(Some(p), 5.0), Some(("q2:item_quad", 5)));
        assert_eq!(power_warning(8.0, 5.0), (true, true));
        assert_eq!(power_warning(9.0, 5.0), (false, true));
        assert_eq!(power_warning(5.0, 5.0), (false, false));
        // armor blink bit
        assert_eq!(armor_display(true, 75, 0, 0.0), 75);
        assert_eq!(armor_display(true, 75, 10, 0.0), 10);
        assert_eq!(armor_display(true, 75, 10, 0.8), 75);
        assert_eq!(armor_display(false, 75, 10, 0.8), 10);
        // layouts
        assert_eq!(layout_bits(true, false, 100.0, false, false, false), 0);
        assert_eq!(layout_bits(true, false, 0.0, false, false, false), 1);
        assert_eq!(layout_bits(false, false, 100.0, false, true, true), 3);
        assert_eq!(layout_bits(false, false, 0.0, false, false, true), 0);
    }

    #[test]
    fn effect_and_loop_cases() {
        let fx =
            |health: f64, time: f64, kind: u8, quad: f64, invuln: f64, invis: f64, god: bool| {
                q2_effects(
                    Q2EffectsInput {
                        health,
                        power_armor_time: time,
                        power_armor_kind: kind,
                        quad_until: quad,
                        invuln_until: invuln,
                        invis_until: invis,
                        god,
                    },
                    0.0,
                )
            };
        assert_eq!(fx(0.0, 1e9, 1, 1e9, 1e9, 0.0, true), (0, 0));
        // screen armor
        let (e, r) = fx(100.0, 10.0, 1, 0.0, 0.0, 0.0, false);
        assert!(e & 0x200 != 0 && r & 0x800 == 0);
        // shield armor
        let (e, r) = fx(100.0, 10.0, 2, 0.0, 0.0, 0.0, false);
        assert!(e & 0x100 != 0 && r & 0x800 != 0);
        // flashing quad far from expiry
        let (e, _) = fx(100.0, 0.0, 0, 10.0, 0.0, 0.0, false);
        assert!(e & 0x8000 != 0);
        // god
        let (e, r) = fx(100.0, 0.0, 0, 0.0, 0.0, 0.0, true);
        assert!(e & 0x100 != 0 && r & 0x1c00 == 0x1c00);
        // loops
        assert_eq!(q2_loop_sound(1, 24, Some("railgun"), ""), "player/fry.wav");
        assert_eq!(
            q2_loop_sound(0, 0, Some("railgun"), ""),
            "weapons/rg_hum.wav"
        );
        assert_eq!(q2_loop_sound(0, 0, Some("bfg"), ""), "weapons/bfg_hum.wav");
        assert_eq!(q2_loop_sound(0, 0, Some("blaster"), "w.wav"), "w.wav");
        assert_eq!(q2_loop_sound(0, 0, None, ""), "");
    }
}

// ---------------------------------------------------------------------------
// Live composition (`q2BuildView` / `q2DamageFeedback` / `q2ClientEffects`
// in `src/content/q2/base/player/view.ts`). Kernels above are reused;
// this layer sequences state decay and loop sounds. The execution layer
// at the bottom applies the frame/effects writes and sound/emit legs.
// ---------------------------------------------------------------------------

/// Mutable damage state (`Q2PlayerState` damage fields).
#[derive(Clone, Debug, PartialEq)]
pub struct DamageFeedbackState {
    pub damage_blood: f64,
    pub damage_armor: f64,
    pub damage_power_armor: f64,
    pub damage_knockback: f64,
    pub damage_from: [f64; 3],
    pub damage_alpha: f64,
    pub damage_blend: [f64; 3],
    pub damage_pitch: f64,
    pub damage_roll: f64,
    pub damage_time: f64,
    pub pain_debounce: f64,
    pub animation_priority: i32,
    pub animation_end: i32,
    pub god: bool,
    pub invulnerability_until: f64,
}

impl Default for DamageFeedbackState {
    fn default() -> Self {
        Self {
            damage_blood: 0.0,
            damage_armor: 0.0,
            damage_power_armor: 0.0,
            damage_knockback: 0.0,
            damage_from: [0.0, 0.0, 0.0],
            damage_alpha: 0.0,
            damage_blend: [0.0, 0.0, 0.0],
            damage_pitch: 0.0,
            damage_roll: 0.0,
            damage_time: 0.0,
            pain_debounce: 0.0,
            animation_priority: 0,
            animation_end: 39,
            god: false,
            invulnerability_until: 0.0,
        }
    }
}

/// `q2DamageFeedback` outcome: flashes, next pain index, optional pain sound
/// severity and executed path (channel `PAIN_SOUND_CHANNEL`), animation
/// frame (if re-targeted).
#[derive(Clone, Debug, PartialEq)]
pub struct DamageFeedbackOutcome {
    pub flashes: i32,
    pub pain_index: i32,
    pub pain_sound_severity: Option<i32>,
    pub pain_sound: Option<String>,
    pub pain_frame: Option<(i32, i32)>,
}

/// Port of `q2DamageFeedback`. The host supplies `now`, `health`, `random`
/// (0..1 for pain variant) and the player origin/view for the knockback kick.
/// The pain sound path is executed here (`pain_sound`, channel 2); the
/// entity frame write is `q2_damage_feedback_exec`.
#[allow(clippy::too_many_arguments)]
pub fn q2_damage_feedback(
    state: &mut DamageFeedbackState,
    pain_index: i32,
    animate_q2: bool,
    ducked: bool,
    health: f64,
    origin: [f64; 3],
    view_angles: [f64; 3],
    now: f64,
    random: f64,
) -> DamageFeedbackOutcome {
    let blood_i = if state.damage_blood != 0.0 { 1 } else { 0 };
    let armor_i = if state.damage_armor != 0.0 { 1 } else { 0 };
    let flashes = damage_flashes(blood_i, armor_i * 2, state.god, state.invulnerability_until, now);
    let total = state.damage_blood + state.damage_armor + state.damage_power_armor;
    if total == 0.0 {
        return DamageFeedbackOutcome {
            flashes,
            pain_index,
            pain_sound_severity: None,
            pain_sound: None,
            pain_frame: None,
        };
    }
    let mut next_pain = pain_index;
    let mut pain_frame = None;
    if animate_q2 && state.animation_priority < 3 {
        state.animation_priority = 3;
        if !ducked {
            next_pain = (pain_index + 1) % 3;
        }
        pain_frame = Some(q2_pain_animation_frames(ducked, next_pain));
        state.animation_end = pain_frame.unwrap().1;
    }
    let count = total.max(10.0);
    let mut pain_sound_severity = None;
    let mut pain_sound = None;
    if now > state.pain_debounce && !state.god && state.invulnerability_until <= now {
        let severity = pain_severity(health);
        pain_sound_severity = Some(severity);
        pain_sound = Some(pain_sound_path(severity, random));
        state.pain_debounce = now + 0.7;
    }
    state.damage_alpha = damage_alpha(state.damage_alpha.max(0.0), count);
    state.damage_blend = damage_blend(state.damage_blood, state.damage_armor, state.damage_power_armor, total);
    if state.damage_knockback != 0.0 && health > 0.0 {
        let kick = damage_kick(count, state.damage_knockback, health);
        let dir = subtract_norm(state.damage_from, origin);
        let (roll, pitch) = damage_roll_pitch(kick, dir, view_angles);
        state.damage_roll = roll;
        state.damage_pitch = pitch;
        state.damage_time = now + 0.5;
    }
    state.damage_blood = 0.0;
    state.damage_armor = 0.0;
    state.damage_power_armor = 0.0;
    state.damage_knockback = 0.0;
    DamageFeedbackOutcome {
        flashes,
        pain_index: next_pain,
        pain_sound_severity,
        pain_sound,
        pain_frame,
    }
}

fn subtract_norm(from: [f64; 3], origin: [f64; 3]) -> [f64; 3] {
    let dx = from[0] - origin[0];
    let dy = from[1] - origin[1];
    let dz = from[2] - origin[2];
    let len = (dx * dx + dy * dy + dz * dz).sqrt();
    if len < 1e-9 {
        [0.0, 0.0, 0.0]
    } else {
        [dx / len, dy / len, dz / len]
    }
}

/// State for `q2BuildView` composition (TS `Q2CharacterContext` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct BuildViewState {
    pub bob_time: f64,
    pub damage_time: f64,
    pub damage_pitch: f64,
    pub damage_roll: f64,
    pub fall_time: f64,
    pub fall_value: f64,
    pub old_view_angles: [f64; 3],
    pub damage_alpha: f64,
    pub bonus_alpha: f64,
    pub damage_blend: [f64; 3],
    pub fov: f64,
    pub score: i32,
    pub selected_item: Option<String>,
    pub spectator: bool,
    pub show_scores: bool,
    pub show_help: bool,
    pub show_inventory: bool,
    pub killer_yaw: f64,
    pub dead: bool,
}

impl Default for BuildViewState {
    fn default() -> Self {
        Self {
            bob_time: 0.0,
            damage_time: 0.0,
            damage_pitch: 0.0,
            damage_roll: 0.0,
            fall_time: 0.0,
            fall_value: 0.0,
            old_view_angles: [0.0, 0.0, 0.0],
            damage_alpha: 0.0,
            bonus_alpha: 0.0,
            damage_blend: [0.0, 0.0, 0.0],
            fov: 90.0,
            score: 0,
            selected_item: None,
            spectator: false,
            show_scores: false,
            show_help: false,
            show_inventory: false,
            killer_yaw: 0.0,
            dead: false,
        }
    }
}

/// Inputs for `q2BuildView` beyond the state (host-supplied pure parts).
#[derive(Clone, Debug, PartialEq)]
pub struct BuildViewInputs {
    pub view_angles: [f64; 3],
    pub body_origin: [f64; 3],
    pub velocity: [f64; 3],
    pub ducked: bool,
    pub contents: i32,
    pub recoil: [f64; 3],
    pub view_height: f64,
    pub kick_angles: [f64; 3],
    pub health: f64,
    /// Damage flashes from `q2DamageFeedback` (TS `flashes` field).
    pub flashes: i32,
    pub armor_regular_points: i64,
    pub armor_powered_cells: i64,
    pub armor_has_powered: bool,
    pub ammo_count: i64,
    pub quad_until: f64,
    pub invuln_until: f64,
    pub enviro_until: f64,
    pub breather_until: f64,
    pub now: f64,
    pub intermission: bool,
    /// Deathmatch mode (drives the scoreboard layout bit).
    pub deathmatch: bool,
}

/// `q2BuildView` output (TS `Q2PlayerView` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct BuildViewOutput {
    pub angles: [f64; 3],
    pub offset: [f64; 3],
    pub kick_angles: [f64; 3],
    pub gun_angles: [f64; 3],
    pub gun_offset: [f64; 3],
    pub blend: [f64; 4],
    pub fov: f64,
    pub underwater: bool,
    pub flashes: i32,
    pub health: f64,
    pub armor: i64,
    pub ammo: i64,
    pub score: i32,
    pub selected_item: Option<String>,
    pub timer: Option<(&'static str, i64)>,
    pub spectator: bool,
    pub layouts: i32,
    pub power_sound: Option<&'static str>,
    pub next_damage_alpha: f64,
    pub next_bonus_alpha: f64,
    pub next_damage_pitch: f64,
    pub next_damage_roll: f64,
}

/// Port of `q2BuildView`. Sequences bob/kicks/eye/gun/blends/decay exactly as TS.
pub fn q2_build_view(
    state: &mut BuildViewState,
    inputs: &BuildViewInputs,
    rules: ViewRules,
) -> BuildViewOutput {
    let bt = bob_time(inputs.ducked, state.bob_time);
    let bob = bob_amplitude(bt);
    let cycle = bob_cycle(bt);
    let speed = (inputs.velocity[0] * inputs.velocity[0] + inputs.velocity[1] * inputs.velocity[1]).sqrt();
    let angles = if state.dead {
        [-15.0, state.killer_yaw, 40.0]
    } else {
        inputs.view_angles
    };
    let damage_ratio = ((state.damage_time - inputs.now) / 0.5).max(0.0);
    let fall_ratio = ((state.fall_time - inputs.now) / 0.3).max(0.0);
    // TS resets the damage angles only in the alive branch.
    if !state.dead && damage_ratio == 0.0 {
        state.damage_pitch = 0.0;
        state.damage_roll = 0.0;
    }
    let kicks = if state.dead {
        [0.0, 0.0, 0.0]
    } else {
        view_kick_angles(
            inputs.kick_angles,
            inputs.view_angles,
            inputs.velocity,
            damage_ratio,
            state.damage_pitch,
            state.damage_roll,
            fall_ratio,
            state.fall_value,
            bob,
            cycle,
            speed,
            if inputs.ducked { 6.0 } else { 1.0 },
            rules,
        )
    };
    let offset = eye_offset(
        EyeOffsetInput {
            recoil: inputs.recoil,
            view_height: inputs.view_height,
            fall_time: state.fall_time,
            fall_value: state.fall_value,
            bob,
            speed,
            bob_up: rules.bob_up,
        },
        inputs.now,
    );
    let yaw_delta = angle_difference(state.old_view_angles[1], angles[1]);
    let gun_a = gun_angles(speed, bob, cycle, state.old_view_angles, angles, yaw_delta);
    let gun_o = gun_offset(inputs.view_angles, rules);
    let mut blend = [0.0, 0.0, 0.0, 0.0];
    if let Some((color, alpha)) = contents_blend(inputs.contents) {
        blend = add_q2_blend(blend, color, alpha);
    }
    let power = active_power(
        inputs.quad_until,
        inputs.invuln_until,
        inputs.enviro_until,
        inputs.breather_until,
        inputs.now,
    );
    let mut power_sound = None;
    if let Some(p) = &power {
        let (beep, chain) = power_warning(p.until, inputs.now);
        if beep {
            power_sound = Some(p.sound);
        }
        if chain {
            blend = add_q2_blend(blend, p.color, p.alpha);
        }
    }
    blend = add_q2_blend(blend, state.damage_blend, state.damage_alpha);
    blend = add_q2_blend(blend, [0.85, 0.7, 0.3], state.bonus_alpha);
    let next_damage_alpha = (state.damage_alpha - 0.06).max(0.0);
    let next_bonus_alpha = (state.bonus_alpha - 0.1).max(0.0);
    state.damage_alpha = next_damage_alpha;
    state.bonus_alpha = next_bonus_alpha;
    let armor = armor_display(inputs.armor_has_powered, inputs.armor_powered_cells, inputs.armor_regular_points, inputs.now);
    let timer = power_timer(power, inputs.now);
    let layouts = layout_bits(
        inputs.deathmatch,
        state.show_scores,
        inputs.health,
        inputs.intermission,
        state.show_help,
        state.show_inventory,
    );
    let (out_offset, out_kicks, out_blend, out_fov) = if inputs.intermission {
        ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0], 90.0)
    } else {
        (offset, kicks, blend, state.fov)
    };
    BuildViewOutput {
        angles,
        offset: out_offset,
        kick_angles: out_kicks,
        gun_angles: gun_a,
        gun_offset: gun_o,
        blend: out_blend,
        fov: out_fov,
        underwater: !inputs.intermission && (inputs.contents & 56) != 0,
        flashes: inputs.flashes,
        health: inputs.health,
        armor,
        ammo: inputs.ammo_count,
        score: state.score,
        selected_item: state.selected_item.clone(),
        timer,
        spectator: state.spectator,
        layouts,
        power_sound,
        next_damage_alpha,
        next_bonus_alpha,
        next_damage_pitch: state.damage_pitch,
        next_damage_roll: state.damage_roll,
    }
}

/// Loop-sound ownership (`q2ClientEffects` loop handling).
#[derive(Clone, Debug, PartialEq)]
pub struct LoopSoundChange {
    pub stop: Option<String>,
    pub loop_sound: String,
    pub start: Option<String>,
}

/// Port of the loop-sound part of `q2ClientEffects`.
pub fn q2_client_loop(
    previous: &str,
    desired: &str,
) -> LoopSoundChange {
    if desired == previous {
        LoopSoundChange {
            stop: None,
            loop_sound: desired.to_string(),
            start: None,
        }
    } else {
        let stop = if !previous.is_empty() {
            Some(previous.to_string())
        } else {
            None
        };
        let start = if !desired.is_empty() {
            Some(desired.to_string())
        } else {
            None
        };
        LoopSoundChange {
            stop,
            loop_sound: desired.to_string(),
            start,
        }
    }
}

// ---------------------------------------------------------------------------
// Classic help beep (`Q2Players::buildView` classic branch in `index.ts`).
// ---------------------------------------------------------------------------

/// Help-computer counters (`helpChanged` / `game_help_changed`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClassicHelp {
    pub help_changed: i32,
    pub game_help_changed: i32,
}

/// Classic-edition help-icon update. Returns the next counters and whether
/// the icon shows (the beep itself is `misc/pc_up.wav`, host emission).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClassicHelpUpdate {
    pub next: ClassicHelp,
    pub help_icon: bool,
    pub beep: bool,
}

/// Port of the classic branch of `Q2Players::buildView`: sync the game
/// counter (resetting the beep count to 1), beep up to 3 times 64 frames
/// apart, and blink the icon every 8 frames while pending.
pub fn classic_help_update(help: ClassicHelp, game_help_changed: i32, now: f64) -> ClassicHelpUpdate {
    let mut help_changed = help.help_changed;
    let mut game = help.game_help_changed;
    if game != game_help_changed {
        game = game_help_changed;
        help_changed = 1;
    }
    let frame = (now * 10.0).round() as i64;
    let beep = help_changed > 0 && help_changed <= 3 && (frame & 63) == 0;
    if beep {
        help_changed += 1;
    }
    let help_icon = help_changed > 0 && (frame & 8) != 0;
    ClassicHelpUpdate {
        next: ClassicHelp {
            help_changed,
            game_help_changed: game,
        },
        help_icon,
        beep,
    }
}

// ---------------------------------------------------------------------------
// Execution layer: the TS state writes and sound/emit calls, applied over
// the kernels above. `game.sound(entity, path, channel)` legs collect into
// `Vec<ViewSound>`; the `game.host.emit({kind: "sound", ...})` loop legs
// collect into `Vec<SoundEmit>` (crate event style, cf. `EnvEvent`).
// ---------------------------------------------------------------------------

/// One executed `game.sound(entity, path, channel)` call (volume and
/// attenuation default to 1 in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct ViewSound {
    pub path: String,
    pub channel: i32,
}

/// Loop action of a `host.emit` sound record (`loop: "start" | "stop"`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LoopAction {
    Start,
    Stop,
}

/// One executed `game.host.emit({ kind: "sound", ... })` loop record.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundEmit {
    pub actor: i32,
    pub origin: [f64; 3],
    pub path: String,
    pub channel: i32,
    pub volume: f64,
    pub attenuation: f64,
    pub reliable: bool,
    pub loop_action: LoopAction,
}

/// `q2DamageFeedback` executed: writes `entity.frame` on pain re-target and
/// pushes the pain sound (`game.sound(entity, path, 2)`), in TS order.
#[allow(clippy::too_many_arguments)]
pub fn q2_damage_feedback_exec(
    state: &mut DamageFeedbackState,
    frame: &mut i32,
    sounds: &mut Vec<ViewSound>,
    pain_index: i32,
    animate_q2: bool,
    ducked: bool,
    health: f64,
    origin: [f64; 3],
    view_angles: [f64; 3],
    now: f64,
    random: f64,
) -> DamageFeedbackOutcome {
    let outcome = q2_damage_feedback(
        state,
        pain_index,
        animate_q2,
        ducked,
        health,
        origin,
        view_angles,
        now,
        random,
    );
    if let Some((first, _)) = outcome.pain_frame {
        *frame = first;
    }
    if let Some(path) = &outcome.pain_sound {
        sounds.push(ViewSound {
            path: path.clone(),
            channel: PAIN_SOUND_CHANNEL,
        });
    }
    outcome
}

/// Contents sample point: `game.host.pointContents(add(body.origin, offset))`.
/// Feed the result back as `BuildViewInputs::contents`.
pub fn view_contents_point(body_origin: [f64; 3], offset: [f64; 3]) -> [f64; 3] {
    [
        body_origin[0] + offset[0],
        body_origin[1] + offset[1],
        body_origin[2] + offset[2],
    ]
}

/// `q2BuildView` executed: pushes the powerup warning beep
/// (`game.sound(entity, power.sound, 3)`) when the 3.0s window hits.
pub fn q2_build_view_exec(
    state: &mut BuildViewState,
    inputs: &BuildViewInputs,
    rules: ViewRules,
    sounds: &mut Vec<ViewSound>,
) -> BuildViewOutput {
    let view = q2_build_view(state, inputs, rules);
    if let Some(path) = view.power_sound {
        sounds.push(ViewSound {
            path: path.to_string(),
            channel: POWER_SOUND_CHANNEL,
        });
    }
    view
}

/// Port of `q2ClientAnimation`: gated on `animateQ2` and not gibbed; the run
/// flag is `hypot(velocity.x, velocity.y) !== 0`. Writes `entity.frame`.
pub fn q2_client_animation(
    animate_q2: bool,
    gibbed: bool,
    state: &mut Q2AnimState,
    frame: &mut i32,
    grounded: bool,
    ducked: bool,
    velocity: [f64; 3],
) {
    if !animate_q2 || gibbed {
        return;
    }
    let run = (velocity[0] * velocity[0] + velocity[1] * velocity[1]).sqrt() != 0.0;
    advance_q2_player_animation(state, frame, grounded, ducked, run);
}

/// Loop-sound execution (`q2ClientEffects` tail): on change, emits the stop
/// record for the previous loop, stores the new loop in state, then emits
/// the start record — TS field-for-field.
pub fn q2_client_loop_exec(
    loop_sound: &mut String,
    desired: &str,
    actor: i32,
    origin: [f64; 3],
    emits: &mut Vec<SoundEmit>,
) {
    if desired == loop_sound.as_str() {
        return;
    }
    if !loop_sound.is_empty() {
        emits.push(SoundEmit {
            actor,
            origin,
            path: loop_sound.clone(),
            channel: 0,
            volume: 1.0,
            attenuation: 1.0,
            reliable: false,
            loop_action: LoopAction::Stop,
        });
    }
    *loop_sound = desired.to_string();
    if !desired.is_empty() {
        emits.push(SoundEmit {
            actor,
            origin,
            path: desired.to_string(),
            channel: 0,
            volume: 1.0,
            attenuation: 1.0,
            reliable: false,
            loop_action: LoopAction::Start,
        });
    }
}

/// Inputs for `q2_client_effects` (the `Q2CharacterContext` reads).
#[derive(Clone, Debug, PartialEq)]
pub struct ClientEffectsInputs<'a> {
    pub effects: Q2EffectsInput,
    /// `game.options.edition === "rerelease"` (render-flag base 32768).
    pub rerelease: bool,
    pub now: f64,
    pub water_level: i32,
    pub water_type: i32,
    pub weapon_name: Option<&'a str>,
    pub weapon_loop: &'a str,
}

/// Port of `q2ClientEffects` executed: assigns `entity.effects` and
/// `entity.renderFlags` (rerelease base included, also while dead), then
/// runs the loop-sound stop/start emits over the stored loop state.
pub fn q2_client_effects(
    effects: &mut i32,
    render_flags: &mut i32,
    loop_sound: &mut String,
    actor: i32,
    origin: [f64; 3],
    inputs: &ClientEffectsInputs<'_>,
    emits: &mut Vec<SoundEmit>,
) {
    let (next_effects, flags) = q2_effects(inputs.effects, inputs.now);
    *effects = next_effects;
    *render_flags = (if inputs.rerelease { 32768 } else { 0 }) | flags;
    let desired = q2_loop_sound(
        inputs.water_level,
        inputs.water_type,
        inputs.weapon_name,
        inputs.weapon_loop,
    );
    q2_client_loop_exec(loop_sound, desired, actor, origin, emits);
}

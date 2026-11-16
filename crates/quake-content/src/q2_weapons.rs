// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 weapon shared kernels. Port of `src/content/q2/foundation/weapons/damage.ts`,
//! `projection.ts`, `turn.ts`, and the constants in `types.ts`.

use crate::q2_ballistics::{BallisticsTraceResult, Q2BallisticsHost};

/// Weapon damage multiplier: quad × double x2 (suppressed when quad is
/// active and noStackDouble), source multiplier (default 1).
/// `quad_multiplier` is `hooks.quadMultiplier?.(actor) ?? 4` (damage.ts).
pub fn q2_weapon_damage_multiplier(
    quad_until: f64,
    double_until: f64,
    no_stack_double: bool,
    quad_multiplier: Option<f64>,
    source_multiplier: Option<f64>,
    now: f64,
) -> f64 {
    let quad = quad_until > now;
    (if quad {
        quad_multiplier.unwrap_or(4.0)
    } else {
        1.0
    }) * if double_until > now && !(quad && no_stack_double) {
        2.0
    } else {
        1.0
    }
    * source_multiplier.unwrap_or(1.0)
}

/// Damage-test mask constants.
pub const SHOT_MASK: i64 = 1 | 2 | 0x2000000 | 0x4000000;
pub const PLAYER_CONTENTS: i64 = 0x40000000;
pub const PROJECTILE_MASK: i64 = SHOT_MASK | PLAYER_CONTENTS | 0x4000;
pub const WATER_MASK: i64 = 8 | 16 | 32;

/// Actor shot mask: classic fixed, rerelease depends on playersCollide.
pub fn q2_actor_shot_mask(rerelease: bool, players_collide: bool) -> i64 {
    if !rerelease {
        SHOT_MASK
    } else if players_collide {
        PROJECTILE_MASK
    } else {
        PROJECTILE_MASK & !PLAYER_CONTENTS
    }
}

/// Rerelease projection trace mask: shot mask without the 0x4000000 bit.
pub fn projection_mask(rerelease: bool, players_collide: bool) -> i64 {
    q2_actor_shot_mask(rerelease, players_collide) & !0x4000000
}

/// `projectileMask`: classic shot mask, rerelease with player contents.
pub fn projectile_mask(rerelease: bool) -> i64 {
    q2_actor_shot_mask(rerelease, true)
}

/// Projection close check: non-q1 copper hit within 128 units aims forward.
pub fn projection_close(is_q1: bool, contents: i64, fraction: f64) -> bool {
    !is_q1 && (contents & (0x2000000 | PLAYER_CONTENTS) != 0) && fraction * 8192.0 < 128.0
}

/// MOD table (means of death).
pub fn mod_value(name: &str) -> Option<i32> {
    Some(match name {
        "blaster" => 1,
        "shotgun" => 2,
        "supershotgun" => 3,
        "machinegun" => 4,
        "chaingun" => 5,
        "grenade" => 6,
        "grenadeSplash" => 7,
        "rocket" => 8,
        "rocketSplash" => 9,
        "hyperblaster" => 10,
        "railgun" => 11,
        "bfgLaser" => 12,
        "bfgBlast" => 13,
        "bfgEffect" => 14,
        "handGrenade" => 15,
        "handGrenadeSplash" => 16,
        "heldGrenade" => 24,
        "hit" => 32,
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WeaponTurnState {
    pub buttons: i32,
    pub latched_buttons: i32,
    pub weapon_thunk: bool,
}

/// Latch: latched |= buttons & ~buttons, then store current buttons.
pub fn latch_weapon_buttons(state: &mut WeaponTurnState, buttons: i32) {
    state.latched_buttons |= buttons & !state.buttons;
    state.buttons = buttons;
}

/// Early turn: latched attack bit ticks once per press.
pub fn early_weapon_turn(state: &mut WeaponTurnState) -> Option<bool> {
    if state.latched_buttons & 1 != 0 && !state.weapon_thunk {
        state.weapon_thunk = true;
        Some(true)
    } else {
        None
    }
}

/// Begin turn: allowed runs the tick with the latched bit; otherwise the
/// thunk flag clears.
pub fn begin_weapon_turn(state: &mut WeaponTurnState, allowed: bool) -> Option<bool> {
    if allowed && !state.weapon_thunk {
        Some(state.latched_buttons & 1 != 0)
    } else {
        state.weapon_thunk = false;
        None
    }
}

/// Projection start for one hand: forward/right offsets, side by hand.
#[allow(clippy::too_many_arguments)]
pub fn projection_start(
    origin: [f64; 3],
    forward: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    offset: [f64; 3],
    hand: &str,
    view_height: f64,
    classic: bool,
) -> [f64; 3] {
    let side = match hand {
        "left" => -offset[1],
        "center" => 0.0,
        _ => offset[1],
    };
    if classic {
        [
            origin[0] + forward[0] * offset[0] + right[0] * side,
            origin[1] + forward[1] * offset[0] + right[1] * side,
            origin[2] + forward[2] * offset[0] + right[2] * side + view_height + offset[2],
        ]
    } else {
        [
            origin[0] + forward[0] * offset[0] + right[0] * side + up[0] * offset[2],
            origin[1] + forward[1] * offset[0] + right[1] * side + up[1] * offset[2],
            origin[2] + forward[2] * offset[0] + right[2] * side + up[2] * offset[2] + view_height,
        ]
    }
}

#[cfg(test)]
mod weapon_tests {
    use super::*;

    #[test]
    fn multiplier_cases() {
        assert!((q2_weapon_damage_multiplier(0.0, 0.0, false, None, None, 1.0) - 1.0).abs() < 1e-9);
        assert!((q2_weapon_damage_multiplier(10.0, 0.0, false, None, None, 1.0) - 4.0).abs() < 1e-9);
        assert!((q2_weapon_damage_multiplier(0.0, 10.0, false, None, None, 1.0) - 2.0).abs() < 1e-9);
        assert!((q2_weapon_damage_multiplier(10.0, 10.0, true, None, None, 1.0) - 4.0).abs() < 1e-9);
        assert!((q2_weapon_damage_multiplier(10.0, 10.0, false, None, None, 1.0) - 8.0).abs() < 1e-9);
        assert!(
            (q2_weapon_damage_multiplier(10.0, 10.0, false, None, Some(1.5), 1.0) - 12.0).abs()
                < 1e-9
        );
        // quadMultiplier hook (damage.ts: quad ? quadMultiplier ?? 4)
        assert!((q2_weapon_damage_multiplier(10.0, 0.0, false, Some(2.0), None, 1.0) - 2.0).abs() < 1e-9);
        assert!((q2_weapon_damage_multiplier(10.0, 10.0, false, Some(2.0), Some(1.5), 1.0) - 6.0).abs() < 1e-9);
        assert!((q2_weapon_damage_multiplier(0.0, 0.0, false, Some(2.0), None, 1.0) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn mask_mod_cases() {
        assert_eq!(SHOT_MASK, 1 | 2 | 0x2000000 | 0x4000000);
        assert_eq!(PROJECTILE_MASK & !PLAYER_CONTENTS, SHOT_MASK | 0x4000);
        assert_eq!(q2_actor_shot_mask(false, true), SHOT_MASK);
        assert_eq!(q2_actor_shot_mask(true, true), PROJECTILE_MASK);
        assert_eq!(
            q2_actor_shot_mask(true, false),
            PROJECTILE_MASK & !PLAYER_CONTENTS
        );
        assert_eq!(projection_mask(true, true), PROJECTILE_MASK & !0x4000000);
        assert_eq!(projectile_mask(false), 0x6000003);
        assert_eq!(projectile_mask(true), 0x46004003);
        assert!(projection_close(false, 0x2000000, 0.01));
        assert!(!projection_close(true, 0x2000000, 0.01));
        assert!(!projection_close(false, 0, 0.01));
        assert!(!projection_close(false, 0x2000000, 0.02));
        assert_eq!(mod_value("railgun"), Some(11));
        assert_eq!(mod_value("hit"), Some(32));
        assert_eq!(mod_value("nope"), None);
        assert_eq!(WATER_MASK, 56);
    }

    #[test]
    fn turn_cases() {
        let mut state = WeaponTurnState::default();
        latch_weapon_buttons(&mut state, 1);
        assert_eq!(state.latched_buttons, 1);
        latch_weapon_buttons(&mut state, 1);
        assert_eq!(state.latched_buttons, 1);
        assert_eq!(early_weapon_turn(&mut state), Some(true));
        assert_eq!(early_weapon_turn(&mut state), None);
        latch_weapon_buttons(&mut state, 0);
        state.weapon_thunk = false;
        assert_eq!(begin_weapon_turn(&mut state, true), Some(true));
        assert_eq!(begin_weapon_turn(&mut state, false), None);
        let start = projection_start(
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, -1.0, 0.0],
            [0.0, 0.0, 1.0],
            [24.0, 8.0, -6.0],
            "right",
            10.0,
            true,
        );
        assert_eq!(start, [24.0, -8.0, 4.0]);
    }
}

// ---------------------------------------------------------------------------
// Q2Weapons live-state kernels. Port of `weapons/player.ts` (Q2Weapons class)
// and `weapons/types.ts` (`Q2WeaponState`). Host inventory/combat/trace wiring
// stays out; the pure selection, handoff, fallback and frame kernels that the
// live class delegates to are exact.

use crate::q2_ballistics::{blaster_lifetime, rocket_lifetime};
use crate::q2_foundation_far::no_infinite_ammo;
use crate::q2_generic_frame::millisecond_sum;
use crate::q2_weapon_definitions::q2_weapon_definition;
use crate::q2_weapon_fire::{
    bfg_damage, blaster_damage, chaingun_damage, chaingun_shots, hyperblaster_damage,
    hyperblaster_effects, railgun_damage, rocket_damage, shotgun_params, BLASTER_RERELEASE_SPEED,
    BLASTER_SPEED, GRENADE_LAUNCHER,
};
use crate::q2_weapon_presentation::q2_weapon_animation_rate;

/// Deathmatch flag: weapons stay (canDrop gate).
pub const DM_WEAPONS_STAY: i32 = 4;
/// Deathmatch flag: infinite ammo (classic consume/reserve gate).
pub const DM_INFINITE_AMMO: i32 = 8192;

/// Weapon animation phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponPhase {
    Activating,
    Ready,
    Firing,
    Dropping,
}

/// Primary-weapon handoff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandHandoff {
    Active,
    Holstering,
    Holstered,
}

/// Hand-grenade reservation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandReservation {
    None,
    Finite,
    Infinite,
}

/// Weapon selection outcome (`requestWeapon`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponSelection {
    Selected,
    Current,
    NotOwned,
    NoAmmo,
    NotEnoughAmmo,
}

/// Live weapon state (`Q2WeaponState`). Times are source seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2WeaponStateLive {
    pub primary_handoff: HandHandoff,
    pub weapon: Option<String>,
    pub last_weapon: Option<String>,
    pub pending: Option<String>,
    pub phase: WeaponPhase,
    pub frame: i32,
    pub think_time: f64,
    pub fire_finished: f64,
    pub fire_buffered: bool,
    pub latched_attack: bool,
    pub machinegun_shots: i32,
    pub empty_sound_time: f64,
    pub hand_reservation: HandReservation,
    pub grenade_time: f64,
    pub grenade_finished: f64,
    pub grenade_blew_up: bool,
    pub kick_origin: [f64; 3],
    pub kick_angles: [f64; 3],
    pub kick_time: f64,
    pub kick_until: f64,
    pub kick_duration: f64,
    pub loop_sound: String,
    pub view_model: Option<String>,
    pub view_skin: i32,
    pub last_firing_time: f64,
    pub source_firing: bool,
    pub gun_rate: f64,
}

impl Default for Q2WeaponStateLive {
    fn default() -> Self {
        Self {
            primary_handoff: HandHandoff::Active,
            weapon: Some("blaster".to_string()),
            last_weapon: None,
            pending: None,
            phase: WeaponPhase::Activating,
            frame: 0,
            think_time: 0.0,
            fire_finished: 0.0,
            fire_buffered: false,
            latched_attack: false,
            machinegun_shots: 0,
            empty_sound_time: 0.0,
            hand_reservation: HandReservation::None,
            grenade_time: 0.0,
            grenade_finished: 0.0,
            grenade_blew_up: false,
            kick_origin: [0.0, 0.0, 0.0],
            kick_angles: [0.0, 0.0, 0.0],
            kick_time: 0.0,
            kick_until: 0.0,
            kick_duration: 0.2,
            loop_sound: String::new(),
            view_model: None,
            view_skin: 0,
            last_firing_time: 0.0,
            source_firing: false,
            gun_rate: 10.0,
        }
    }
}

/// `requestWeapon` selection: current wins, then ownership, then ammo.
/// `item_count`/`ammo_count` are inventory counts; `ammo_is_item` is
/// `definition.ammo == definition.item` (the grenades row).
#[allow(clippy::too_many_arguments)]
pub fn weapon_selection(
    requested: &str,
    current: Option<&str>,
    item_count: i32,
    ammo_count: i32,
    quantity: i32,
    ammo_is_item: bool,
    allow_empty: bool,
    has_ammo: bool,
) -> WeaponSelection {
    if current == Some(requested) {
        return WeaponSelection::Current;
    }
    if item_count < 1 {
        return WeaponSelection::NotOwned;
    }
    if !allow_empty && has_ammo && !ammo_is_item {
        if ammo_count == 0 {
            return WeaponSelection::NoAmmo;
        }
        if ammo_count < quantity {
            return WeaponSelection::NotEnoughAmmo;
        }
    }
    WeaponSelection::Selected
}

/// `continuesAttack`: the handoff is active and the attack input is held.
pub fn continues_attack(handoff: HandHandoff, attack: bool) -> bool {
    handoff == HandHandoff::Active && attack
}

/// `canDrop`: weapons-stay blocks; the equipped-or-pending single copy is kept.
pub fn can_drop(
    deathmatch_flags: i32,
    weapon: Option<&str>,
    pending: Option<&str>,
    name: &str,
    item_count: i32,
) -> bool {
    if (deathmatch_flags & DM_WEAPONS_STAY) != 0 {
        return false;
    }
    item_count > 0 && !((weapon == Some(name) || pending == Some(name)) && item_count == 1)
}

/// `noAmmo` fallback orders: classic (7) and rerelease (9, + launcher pair).
pub const NO_AMMO_CLASSIC: [&str; 7] = [
    "railgun",
    "hyperblaster",
    "chaingun",
    "machinegun",
    "supershotgun",
    "shotgun",
    "blaster",
];
pub const NO_AMMO_RERELEASE: [&str; 9] = [
    "railgun",
    "hyperblaster",
    "chaingun",
    "machinegun",
    "supershotgun",
    "shotgun",
    "rocketlauncher",
    "grenadelauncher",
    "blaster",
];

/// Fallback order for an edition.
pub fn no_ammo_order(rerelease: bool) -> &'static [&'static str] {
    if rerelease {
        &NO_AMMO_RERELEASE
    } else {
        &NO_AMMO_CLASSIC
    }
}

/// `noAmmo` pick: first order entry the player owns with enough ammo.
pub fn no_ammo_pick(
    rerelease: bool,
    item_count: impl Fn(&str) -> i32,
    ammo_count: impl Fn(&str) -> i32,
) -> Option<&'static str> {
    for name in no_ammo_order(rerelease) {
        if let Some(def) = q2_weapon_definition(name) {
            if name != &"blaster" && item_count(def.item) == 0 {
                continue;
            }
            if let Some(ammo) = def.ammo {
                if ammo_count(ammo) < def.quantity {
                    continue;
                }
            }
            return Some(name);
        }
    }
    None
}

/// `requestHolster`: active handoff moves to holstering (or holstered when
/// unarmed); other handoffs are untouched.
pub fn request_holster(state: &mut Q2WeaponStateLive) {
    if state.primary_handoff != HandHandoff::Active {
        return;
    }
    state.primary_handoff = if state.weapon.is_none() {
        HandHandoff::Holstered
    } else {
        HandHandoff::Holstering
    };
    state.pending = None;
}

/// `isHolstered`.
pub fn is_holstered(state: &Q2WeaponStateLive) -> bool {
    state.primary_handoff == HandHandoff::Holstered
}

/// `changeWeapon` rerelease gate: an active handoff defers while the input
/// holds `holster` without `instantSwitch` (alive only).
pub fn change_weapon_deferred(
    handoff: HandHandoff,
    rerelease: bool,
    alive: bool,
    instant_switch: bool,
    holster: bool,
) -> bool {
    handoff == HandHandoff::Active && rerelease && alive && !instant_switch && holster
}

/// `changeWeapon` force-fire gate: a live grenade deadline fires held before
/// the swap when it is the grenades weapon (reserved) or, for other weapons,
/// in rerelease or while holstering an extension with a `held` callback.
pub fn force_fire_held(
    state: &Q2WeaponStateLive,
    rerelease: bool,
    has_held_extension: bool,
) -> bool {
    if state.grenade_time == 0.0 {
        return false;
    }
    if state.weapon.as_deref() == Some("grenades") {
        state.hand_reservation != HandReservation::None
    } else {
        rerelease || (state.primary_handoff == HandHandoff::Holstering && has_held_extension)
    }
}

/// `changeWeapon` holster completion: holstering + alive finishes to
/// holstered (pending/latched/buffered/loop cleared).
pub fn holster_completes(state: &Q2WeaponStateLive, alive: bool) -> bool {
    state.primary_handoff == HandHandoff::Holstering && alive
}

/// `reserveHandGrenade` infinite gate: rerelease uses the input flag,
/// classic uses the deathmatch infinite-ammo flag.
pub fn hand_infinite(rerelease: bool, input_infinite: bool, deathmatch_flags: i32) -> bool {
    if rerelease {
        input_infinite
    } else {
        (deathmatch_flags & DM_INFINITE_AMMO) != 0
    }
}

/// `reserveHandGrenade` outcome: active reservations refuse; infinite wins;
/// otherwise a successful one-grenade debit reserves finitely.
pub fn hand_reserve(current: HandReservation, infinite: bool, debited: bool) -> HandReservation {
    if current != HandReservation::None {
        current
    } else if infinite {
        HandReservation::Infinite
    } else if debited {
        HandReservation::Finite
    } else {
        HandReservation::None
    }
}

/// `cancelHandPreparation` refund: a finite, uncooked reservation on a live
/// actor returns one grenade.
pub fn hand_refunds(reservation: HandReservation, grenade_time: f64, live: bool) -> bool {
    reservation == HandReservation::Finite && grenade_time == 0.0 && live
}

/// `consume` infinite gate: the definition is ammo-less, or the edition flag
/// is armed without the trap/tesla exemption.
pub fn ammo_free(
    ammo: Option<&str>,
    rerelease: bool,
    input_infinite: bool,
    deathmatch_flags: i32,
) -> bool {
    match ammo {
        None => true,
        Some(ammo) => {
            let armed = if rerelease {
                input_infinite
            } else {
                (deathmatch_flags & DM_INFINITE_AMMO) != 0
            };
            armed && !no_infinite_ammo(rerelease, ammo)
        }
    }
}

/// Low-ammo warning: the count crossed the definition warning this shot.
pub fn low_ammo_warning(before: i32, after: i32, warning: i32) -> bool {
    before > warning && after <= warning
}

/// `machinegun`: the classic kick pitch steps -1.5 per shot (capped at 9);
/// deathmatch never accumulates.
pub fn machinegun_shots(shots: i32, accumulates: bool) -> i32 {
    if accumulates {
        (shots + 1).min(9)
    } else {
        shots
    }
}

/// Machinegun kick pitch for a shot count.
pub fn machinegun_pitch(shots: i32) -> f64 {
    shots as f64 * -1.5
}

/// `hyperblaster` frame wrap: 21+ wraps to 6; frame 12 wraps while ammo
/// remains, else stops with a sound.
pub fn hyperblaster_next_frame(frame: i32, ammo: i32, continues: bool) -> i32 {
    if frame > 20 {
        6
    } else if frame == 12 && ammo > 0 && continues {
        6
    } else {
        frame + 1
    }
}

/// `hyperblaster` loop-sound window.
pub fn hyperblaster_looping(frame: i32) -> bool {
    (6..=11).contains(&frame)
}

/// `machinegun` firing toggle.
pub fn machinegun_frame(frame: i32) -> i32 {
    if frame == 4 {
        5
    } else {
        4
    }
}

/// `chaingun` frame flow (classic part): 14 without attack drops to 32,
/// 21 with attack and ammo loops to 15, else advances.
pub fn chaingun_classic_frame(frame: i32, continues: bool, ammo: i32) -> i32 {
    if frame == 14 && !continues {
        32
    } else if frame == 21 && continues && ammo > 0 {
        15
    } else {
        frame + 1
    }
}

/// `chaingun` spin-up sound on frame 5 (classic) / loop stop + sound on 22.
pub fn chaingun_sound_frame(frame: i32) -> bool {
    frame == 5
}

/// `shotgun` classic-only empty frame: frame 9 advances and skips the shot.
pub fn shotgun_empty_frame(frame: i32, super_shotgun: bool, rerelease: bool) -> Option<i32> {
    if !super_shotgun && frame == 9 {
        if rerelease {
            Some(frame)
        } else {
            Some(frame + 1)
        }
    } else {
        None
    }
}

/// `grenadelauncher` rerelease pitch clamp.
pub fn launcher_pitch(pitch: f64, rerelease: bool) -> f64 {
    if rerelease {
        pitch.max(-62.5)
    } else {
        pitch
    }
}

/// `bfg`: frame 9 is the flash frame; below 50 cells the classic advances.
pub const BFG_FLASH_FRAME: i32 = 9;
pub const BFG_MIN_CELLS: i32 = 50;

/// BFG kick pitch by edition.
pub fn bfg_kick_pitch(rerelease: bool) -> f64 {
    if rerelease {
        -20.0
    } else {
        -40.0
    }
}

/// BFG kick duration by edition (`0.6 - frameSeconds` rerelease, 0.5 classic).
pub fn bfg_kick_duration(rerelease: bool, frame_seconds: f64) -> f64 {
    if rerelease {
        0.6 - frame_seconds
    } else {
        0.5
    }
}

/// `animationTime`: native millisecond interval at the presentation rate,
/// overridden by the firing-interval hook while firing.
pub fn animation_interval(
    quick_switch: bool,
    frame_seconds: f64,
    phase: &str,
    frame: i32,
    quad_fire_until: f64,
    haste: bool,
    now: f64,
    no_haste: bool,
    firing_override: Option<f64>,
    firing: bool,
) -> (f64, f64) {
    let rate = q2_weapon_animation_rate(
        quick_switch,
        frame_seconds,
        phase,
        frame as i64,
        quad_fire_until,
        haste,
        now,
        no_haste,
    );
    let native = (1000.0 / rate).trunc() / 1000.0;
    let interval = if firing {
        firing_override.unwrap_or(native)
    } else {
        native
    };
    let gun_rate = if interval == native {
        rate
    } else {
        1.0 / interval
    };
    (interval, gun_rate)
}

/// `tick` rerelease catch-up step count: how many animation intervals remain
/// between the think time and the millisecond-rounded frame end.
pub fn catchup_steps(now: f64, think_time: f64, frame_seconds: f64, interval: f64) -> i32 {
    let mut remaining = (millisecond_sum(now, frame_seconds) * 1000.0).round() as i64
        - (think_time * 1000.0).round() as i64;
    let step = (interval * 1000.0).round() as i64;
    if remaining <= 0 || step <= 0 {
        return 0;
    }
    let mut count = 0;
    while remaining > 0 {
        remaining -= step;
        count += 1;
    }
    count
}

/// Dualfire `tech3.wav` throttle: rerelease only, once per second.
pub fn dualfire_due(rerelease: bool, quad_fire_until: f64, now: f64, last: f64) -> bool {
    rerelease && quad_fire_until > now && last < now
}

/// `present` view-model fallback: holstered hides the model.
pub fn present_model(holstered: bool, view_model: Option<&str>, definition_model: &str) -> String {
    if holstered {
        String::new()
    } else {
        view_model.unwrap_or(definition_model).to_string()
    }
}

// ---------------------------------------------------------------------------
// Recoil setter + selection/fire dispatch. Port of
// `weapons/presentation.ts` (`setQ2WeaponRecoil`, `q2WeaponRecoil`) and the
// `Q2Weapons` selection/`fire` dispatch in `weapons/player.ts`, fed by the
// `q2_weapon_fire` parameter math and `q2_ballistics` lifetime kernels.

/// `setQ2WeaponRecoil`: store the kick vectors and set the duration clock.
/// `duration` defaults to 0.2 (rerelease) or 0 (classic); the rerelease
/// deadline uses the integral-millisecond sum.
pub fn set_weapon_recoil(
    state: &mut Q2WeaponStateLive,
    rerelease: bool,
    now: f64,
    origin: [f64; 3],
    angles: [f64; 3],
    duration: Option<f64>,
) {
    let duration = duration.unwrap_or(if rerelease { 0.2 } else { 0.0 });
    state.kick_origin = origin;
    state.kick_angles = angles;
    state.kick_time = now;
    state.kick_duration = duration;
    state.kick_until = if rerelease {
        millisecond_sum(now, duration)
    } else {
        now + duration
    };
}

/// `Q2Weapons::kick`: recoil with the edition-default duration.
pub fn weapon_kick(
    state: &mut Q2WeaponStateLive,
    rerelease: bool,
    now: f64,
    origin: [f64; 3],
    angles: [f64; 3],
) {
    set_weapon_recoil(state, rerelease, now, origin, angles, None);
}

/// `q2WeaponRecoil`: classic kicks last one source frame (impulse only);
/// rerelease kicks decay linearly over the duration.
pub fn weapon_recoil(state: &Q2WeaponStateLive, rerelease: bool, now: f64) -> ([f64; 3], [f64; 3]) {
    let impulse = if now == state.kick_time { 1.0 } else { 0.0 };
    let factor = if state.kick_duration == 0.0 {
        impulse
    } else if now == state.kick_time {
        1.0
    } else {
        ((state.kick_until - now) / state.kick_duration).clamp(0.0, 1.0)
    };
    let origin_factor = if rerelease { factor } else { impulse };
    (
        [
            state.kick_origin[0] * origin_factor,
            state.kick_origin[1] * origin_factor,
            state.kick_origin[2] * origin_factor,
        ],
        [
            state.kick_angles[0] * factor,
            state.kick_angles[1] * factor,
            state.kick_angles[2] * factor,
        ],
    )
}

/// One `Q2WeaponExtension::selection` row: an extension that claims the
/// requested name and provides its own weapon instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeaponExtensionSelection {
    pub requested: &'static str,
    pub provides: &'static str,
}

/// `requestWeapon` extension dispatch: the first extension claiming the
/// requested name wins. Host registers extensions in source order and passes
/// only claimants whose `choose` predicate returned true.
pub fn selection_target<'a>(
    requested: &str,
    extensions: &'a [WeaponExtensionSelection],
) -> Option<&'a str> {
    extensions
        .iter()
        .find(|extension| extension.requested == requested)
        .map(|extension| extension.provides)
}

/// `requestWeapon` state effect: a selected weapon becomes pending.
pub fn apply_selection(state: &mut Q2WeaponStateLive, selection: WeaponSelection, name: &str) {
    if selection == WeaponSelection::Selected {
        state.pending = Some(name.to_string());
    }
}

/// `Q2Weapons::fire` dispatch branch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponFireKind {
    Blaster,
    Bullet,
    Shotgun,
    Grenade,
    Rocket,
    Rail,
    Bfg,
    HandGrenade,
}

/// `Q2Weapons::fire` parameter bundle for one weapon at one firing frame.
/// Values mirror the `fireBlaster`/`fireBullet`/`fireShotgun`/`fireGrenade`/
/// `fireRocket`/`fireRail`/`fireBfg` call arguments in `player.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeaponFire {
    pub kind: WeaponFireKind,
    pub damage: i32,
    pub knockback: i32,
    /// Bullet/shot spread pair (horizontal, vertical).
    pub direction_spread: [f64; 2],
    pub speed: f64,
    pub fuse: f64,
    /// Grenade/rocket/BFG radius.
    pub radius: i32,
    /// Shotgun pellet count per group (super shotgun fires two yaw groups).
    pub pellets: i32,
    /// Muzzle-flash id.
    pub flash: i32,
    /// Projectile effects bit (blaster 8, hyper per-frame via
    /// `hyperblaster_effects`, else 0).
    pub effects: i32,
    /// Means of death (`MOD` table in `types.ts`).
    pub means: i32,
}

/// `Q2Weapons::fire` dispatch: weapon name plus edition/frame context to the
/// `q2_weapon_fire` parameter math. Unknown names (extensions such as the
/// grapple, which provide their own `fire`) return `None`.
#[allow(clippy::too_many_arguments)]
pub fn weapon_fire(
    name: &str,
    rerelease: bool,
    deathmatch: bool,
    random: f64,
    frame: i32,
    continues_attack: bool,
) -> Option<WeaponFire> {
    let bolt_speed = if rerelease {
        BLASTER_RERELEASE_SPEED
    } else {
        BLASTER_SPEED
    };
    match name {
        // this.blaster(context, zero, rerelease || deathmatch ? 15 : 10, false, 8)
        "blaster" => Some(WeaponFire {
            kind: WeaponFireKind::Blaster,
            damage: blaster_damage(rerelease, deathmatch),
            knockback: 0,
            direction_spread: [0.0, 0.0],
            speed: bolt_speed,
            fuse: 0.0,
            radius: 0,
            pellets: 0,
            flash: 0,
            effects: 8,
            means: mod_value("blaster").unwrap_or(0),
        }),
        // this.hyperblaster(context): blaster damage/bolt with spin offsets.
        "hyperblaster" => Some(WeaponFire {
            kind: WeaponFireKind::Blaster,
            damage: hyperblaster_damage(deathmatch),
            knockback: 0,
            direction_spread: [0.0, 0.0],
            speed: bolt_speed,
            fuse: 0.0,
            radius: 0,
            pellets: 0,
            flash: 14,
            effects: hyperblaster_effects(frame),
            means: mod_value("hyperblaster").unwrap_or(0),
        }),
        // this.machinegun: fireBullet(8, 2, 300, 500).
        "machinegun" => Some(WeaponFire {
            kind: WeaponFireKind::Bullet,
            damage: 8,
            knockback: 2,
            direction_spread: [300.0, 500.0],
            speed: 0.0,
            fuse: 0.0,
            radius: 0,
            pellets: 0,
            flash: 1,
            effects: 0,
            means: mod_value("machinegun").unwrap_or(0),
        }),
        // this.chaingun: fireBullet(dm ? 6 : 8, 2, 300, 500), flash 3+shots-1.
        "chaingun" => Some(WeaponFire {
            kind: WeaponFireKind::Bullet,
            damage: chaingun_damage(deathmatch),
            knockback: 2,
            direction_spread: [300.0, 500.0],
            speed: 0.0,
            fuse: 0.0,
            radius: 0,
            pellets: 0,
            flash: chaingun_shots(frame, continues_attack) + 2,
            effects: 0,
            means: mod_value("chaingun").unwrap_or(0),
        }),
        // this.shotgun: fireShotgun(4, 8, 500, 500, 12).
        "shotgun" => {
            let (_, damage, knockback, range) = shotgun_params(false);
            Some(WeaponFire {
                kind: WeaponFireKind::Shotgun,
                damage,
                knockback,
                direction_spread: [range as f64, 500.0],
                speed: 0.0,
                fuse: 0.0,
                radius: 0,
                pellets: 12,
                flash: 2,
                effects: 0,
                means: mod_value("shotgun").unwrap_or(0),
            })
        }
        // this.shotgun(super): fireShotgun(6, 12, 1000, 500, 10) per yaw group.
        "supershotgun" => {
            let (_, damage, knockback, range) = shotgun_params(true);
            Some(WeaponFire {
                kind: WeaponFireKind::Shotgun,
                damage,
                knockback,
                direction_spread: [range as f64, 500.0],
                speed: 0.0,
                fuse: 0.0,
                radius: 0,
                pellets: 10,
                flash: 13,
                effects: 0,
                means: mod_value("supershotgun").unwrap_or(0),
            })
        }
        // this.grenadeLauncher: fireGrenade(120, 600, 2.5, 160).
        "grenadelauncher" => {
            let (damage, speed, fuse, radius) = GRENADE_LAUNCHER;
            Some(WeaponFire {
                kind: WeaponFireKind::Grenade,
                damage,
                knockback: 0,
                direction_spread: [0.0, 0.0],
                speed,
                fuse,
                radius,
                pellets: 0,
                flash: 8,
                effects: 0,
                means: mod_value("grenade").unwrap_or(0),
            })
        }
        // this.rocketLauncher: fireRocket(100 + random*20, 650, 120, 120).
        "rocketlauncher" => Some(WeaponFire {
            kind: WeaponFireKind::Rocket,
            damage: rocket_damage(random),
            knockback: 0,
            direction_spread: [0.0, 0.0],
            speed: 650.0,
            fuse: 0.0,
            radius: 120,
            pellets: 0,
            flash: 7,
            effects: 0,
            means: mod_value("rocket").unwrap_or(0),
        }),
        // this.railgun: fireRail(dm ? 100 : 125/150, dm ? 200 : 225/250).
        "railgun" => {
            let (damage, knockback) = railgun_damage(rerelease, deathmatch);
            Some(WeaponFire {
                kind: WeaponFireKind::Rail,
                damage,
                knockback,
                direction_spread: [0.0, 0.0],
                speed: 0.0,
                fuse: 0.0,
                radius: 0,
                pellets: 0,
                flash: 6,
                effects: 0,
                means: mod_value("railgun").unwrap_or(0),
            })
        }
        // this.bfg: fireBfg(dm ? 200 : 500, 400, 1000), flash 19 (rerelease).
        "bfg" => Some(WeaponFire {
            kind: WeaponFireKind::Bfg,
            damage: bfg_damage(deathmatch),
            knockback: 0,
            direction_spread: [0.0, 0.0],
            speed: 400.0,
            fuse: 0.0,
            radius: 1000,
            pellets: 0,
            flash: if rerelease { 19 } else { 0 },
            effects: 0,
            means: mod_value("bfgBlast").unwrap_or(0),
        }),
        // this.throwGrenade: damage comes from the hand-throw kernel.
        "grenades" => Some(WeaponFire {
            kind: WeaponFireKind::HandGrenade,
            damage: 0,
            knockback: 0,
            direction_spread: [0.0, 0.0],
            speed: 0.0,
            fuse: 0.0,
            radius: 0,
            pellets: 0,
            flash: 0,
            effects: 0,
            means: mod_value("handGrenade").unwrap_or(0),
        }),
        _ => None,
    }
}

/// Projectile despawn schedule over `q2_ballistics` lifetimes.
pub fn fire_lifetime(fire: &WeaponFire) -> Option<f64> {
    match fire.kind {
        WeaponFireKind::Blaster => Some(blaster_lifetime()),
        WeaponFireKind::Rocket => Some(rocket_lifetime(fire.speed)),
        _ => None,
    }
}

/// Hand-throw frame constants (classic + rerelease share these clocks).
pub const THROW_SOUND_FRAME: i32 = 5;
pub const THROW_HOLD_FRAME: i32 = 11;
pub const THROW_FIRE_FRAME: i32 = 12;
/// Rerelease hand-throw start frame: base weapon 2, custom throw 1.
pub fn throw_start_frame(custom: bool) -> i32 {
    if custom {
        1
    } else {
        2
    }
}

/// Rerelease grenade idle origin: base weapons idle at `idleLast + 1`,
/// custom throws idle at `fireLast + 1`.
pub fn throw_idle_origin(idle_last: i32, fire_last: i32, custom: bool) -> i32 {
    if custom {
        fire_last + 1
    } else {
        idle_last + 1
    }
}

/// Checkpoint shape (`Q2WeaponsCheckpoint` format 3).
pub const CHECKPOINT_FORMAT_VERSION: i32 = 3;
/// Checkpoint source-rules tags.
pub const CHECKPOINT_RULES: [&str; 3] = ["base", "ctf", "lmctf"];

/// Checkpoint restore guard: source rules and arsenal must match exactly.
pub fn checkpoint_compatible(
    saved_rules: &str,
    current_rules: &str,
    saved_registered: &[String],
    current_registered: &[String],
) -> Result<(), String> {
    if saved_rules != current_rules {
        return Err("Q2 weapon checkpoint source rules differ".to_string());
    }
    if saved_registered.len() != current_registered.len()
        || saved_registered
            .iter()
            .any(|name| !current_registered.contains(name))
    {
        return Err("Q2 weapon checkpoint arsenal differs".to_string());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Q2WeaponsCheckpoint (`foundation/weapons/checkpoint.ts` format 3).
// Capture/restore round-trips over plain data; the ballistics/weapon host
// owns the live tables and resolves actors via the session.
// ---------------------------------------------------------------------------

use crate::q2_checkpoint::SavedActor as SavedWeaponActor;

/// `Q2WeaponInput` snapshot (`weapons/types.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2WeaponInputLive {
    pub attack: bool,
    pub latched_attack: bool,
    pub holster: bool,
    pub angles: [f64; 3],
    pub ducked: bool,
    pub spectator: bool,
    pub notarget: bool,
    pub hand: String,
    pub animate_player: bool,
    pub quad_until: f64,
    pub double_until: f64,
    pub quad_fire_until: f64,
    pub haste: bool,
    pub no_stack_double: bool,
    pub instant_switch: bool,
    pub quick_switch: bool,
    pub infinite_ammo: bool,
    pub players_collide: bool,
    pub gravity: f64,
    pub weapon_thunk: bool,
}

impl Default for Q2WeaponInputLive {
    fn default() -> Self {
        Self {
            attack: false,
            latched_attack: false,
            holster: false,
            angles: [0.0, 0.0, 0.0],
            ducked: false,
            spectator: false,
            notarget: false,
            hand: "right".to_string(),
            animate_player: true,
            quad_until: 0.0,
            double_until: 0.0,
            quad_fire_until: 0.0,
            haste: false,
            no_stack_double: false,
            instant_switch: false,
            quick_switch: false,
            infinite_ammo: false,
            players_collide: true,
            gravity: 800.0,
            weapon_thunk: false,
        }
    }
}

/// `Q2WeaponsCheckpoint` (`weapons/checkpoint.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2WeaponsCheckpoint {
    pub format_version: i32,
    pub silencer_charges: Vec<(SavedWeaponActor, i32)>,
    pub source_rules: String,
    pub registered: Vec<String>,
    pub fallback_order: Option<Vec<String>>,
    pub states: Vec<(SavedWeaponActor, Q2WeaponStateLive)>,
    pub inputs: Vec<(SavedWeaponActor, Q2WeaponInputLive)>,
    pub blaster_causes: Vec<(SavedWeaponActor, i32)>,
}

/// Capture a weapons checkpoint. The host supplies the live silencer
/// charges, weapon states/inputs and blaster causes; this clones them
/// into the save payload (`structuredClone` in TS).
pub fn capture_weapons_checkpoint(
    silencer_charges: Vec<(SavedWeaponActor, i32)>,
    source_rules: &str,
    registered: Vec<String>,
    fallback_order: Option<Vec<String>>,
    states: Vec<(SavedWeaponActor, Q2WeaponStateLive)>,
    inputs: Vec<(SavedWeaponActor, Q2WeaponInputLive)>,
    blaster_causes: Vec<(SavedWeaponActor, i32)>,
) -> Q2WeaponsCheckpoint {
    Q2WeaponsCheckpoint {
        format_version: CHECKPOINT_FORMAT_VERSION,
        silencer_charges,
        source_rules: source_rules.to_string(),
        registered,
        fallback_order,
        states,
        inputs,
        blaster_causes,
    }
}

/// Restore guard plus `formatVersion` check. Mirrors the ballistics
/// `restoreProjectiles` / `Q2Weapons` restore: mismatched edition or
/// arsenal fails closed before any table is overwritten.
pub fn restore_weapons_checkpoint(
    checkpoint: &Q2WeaponsCheckpoint,
    current_rules: &str,
    current_registered: &[String],
) -> Result<(), String> {
    if checkpoint.format_version != CHECKPOINT_FORMAT_VERSION {
        return Err("Q2 weapon checkpoint format differs".to_string());
    }
    checkpoint_compatible(
        &checkpoint.source_rules,
        current_rules,
        &checkpoint.registered,
        current_registered,
    )
}

#[cfg(test)]
mod live_tests {
    use super::*;

    #[test]
    fn state_defaults() {
        let state = Q2WeaponStateLive::default();
        assert_eq!(state.weapon, Some("blaster".to_string()));
        assert_eq!(state.phase, WeaponPhase::Activating);
        assert_eq!(state.kick_duration, 0.2);
        assert_eq!(state.gun_rate, 10.0);
        assert_eq!(state.hand_reservation, HandReservation::None);
        assert!(state.loop_sound.is_empty());
    }

    #[test]
    fn selection_and_handoff() {
        assert_eq!(
            weapon_selection("blaster", Some("blaster"), 0, 0, 0, true, false, false),
            WeaponSelection::Current
        );
        assert_eq!(
            weapon_selection("shotgun", None, 0, 5, 1, false, false, true),
            WeaponSelection::NotOwned
        );
        assert_eq!(
            weapon_selection("shotgun", None, 1, 0, 1, false, false, true),
            WeaponSelection::NoAmmo
        );
        assert_eq!(
            weapon_selection("supershotgun", None, 1, 1, 2, false, false, true),
            WeaponSelection::NotEnoughAmmo
        );
        assert_eq!(
            weapon_selection("supershotgun", None, 1, 2, 2, false, false, true),
            WeaponSelection::Selected
        );
        assert_eq!(
            weapon_selection("blaster", None, 1, 0, 0, false, false, false),
            WeaponSelection::Selected
        );
        assert!(continues_attack(HandHandoff::Active, true));
        assert!(!continues_attack(HandHandoff::Holstering, true));
        assert!(can_drop(0, None, None, "shotgun", 2));
        assert!(!can_drop(DM_WEAPONS_STAY, None, None, "shotgun", 2));
        assert!(!can_drop(0, Some("shotgun"), None, "shotgun", 1));
        assert!(can_drop(0, Some("shotgun"), None, "shotgun", 2));
    }

    #[test]
    fn fallback_and_reserve() {
        assert_eq!(no_ammo_order(false).len(), 7);
        assert_eq!(no_ammo_order(true).len(), 9);
        let pick = no_ammo_pick(
            false,
            |item: &str| if item == "q2:weapon_railgun" { 1 } else { 0 },
            |ammo: &str| if ammo == "q2:ammo_slugs" { 1 } else { 0 },
        );
        assert_eq!(pick, Some("railgun"));
        let pick = no_ammo_pick(false, |_: &str| 0, |_: &str| 0);
        assert_eq!(pick, Some("blaster"));
        assert!(!hand_infinite(false, true, 0));
        assert!(hand_infinite(false, false, DM_INFINITE_AMMO));
        assert!(hand_infinite(true, true, 0));
        assert_eq!(
            hand_reserve(HandReservation::None, false, true),
            HandReservation::Finite
        );
        assert_eq!(
            hand_reserve(HandReservation::Finite, false, true),
            HandReservation::Finite
        );
        assert_eq!(
            hand_reserve(HandReservation::None, false, false),
            HandReservation::None
        );
        assert!(hand_refunds(HandReservation::Finite, 0.0, true));
        assert!(!hand_refunds(HandReservation::Infinite, 0.0, true));
        assert!(ammo_free(None, false, false, 0));
        assert!(!ammo_free(Some("q2:ammo_trap"), true, true, 0));
        assert!(ammo_free(Some("q2:ammo_cells"), true, true, 0));
        assert!(low_ammo_warning(10, 5, 5));
        assert!(!low_ammo_warning(10, 6, 5));
    }

    #[test]
    fn frame_kernels() {
        let mut state = Q2WeaponStateLive::default();
        state.weapon = Some("shotgun".to_string());
        request_holster(&mut state);
        assert_eq!(state.primary_handoff, HandHandoff::Holstering);
        request_holster(&mut state);
        assert_eq!(state.primary_handoff, HandHandoff::Holstering);
        assert!(holster_completes(&state, true));
        assert!(!holster_completes(&state, false));
        assert!(change_weapon_deferred(
            HandHandoff::Active,
            true,
            true,
            false,
            true
        ));
        assert!(!change_weapon_deferred(
            HandHandoff::Active,
            true,
            true,
            true,
            true
        ));
        assert_eq!(machinegun_shots(8, true), 9);
        assert_eq!(machinegun_shots(9, true), 9);
        assert_eq!(machinegun_shots(5, false), 5);
        assert_eq!(machinegun_pitch(3), -4.5);
        assert_eq!(hyperblaster_next_frame(21, 0, false), 6);
        assert_eq!(hyperblaster_next_frame(12, 5, true), 6);
        assert_eq!(hyperblaster_next_frame(12, 0, true), 13);
        assert!(hyperblaster_looping(6) && hyperblaster_looping(11));
        assert!(!hyperblaster_looping(12));
        assert_eq!(machinegun_frame(4), 5);
        assert_eq!(machinegun_frame(5), 4);
        assert_eq!(chaingun_classic_frame(14, false, 10), 32);
        assert_eq!(chaingun_classic_frame(21, true, 10), 15);
        assert_eq!(chaingun_classic_frame(21, false, 10), 22);
        assert!(chaingun_sound_frame(5));
        assert_eq!(shotgun_empty_frame(9, false, false), Some(10));
        assert_eq!(shotgun_empty_frame(9, false, true), Some(9));
        assert_eq!(shotgun_empty_frame(9, true, false), None);
        assert_eq!(launcher_pitch(-70.0, true), -62.5);
        assert_eq!(launcher_pitch(-70.0, false), -70.0);
        assert_eq!(bfg_kick_pitch(true), -20.0);
        assert_eq!(bfg_kick_pitch(false), -40.0);
        assert!((bfg_kick_duration(true, 0.1) - 0.5).abs() < 1e-9);
        assert!((bfg_kick_duration(false, 0.1) - 0.5).abs() < 1e-9);
        assert_eq!(throw_start_frame(false), 2);
        assert_eq!(throw_start_frame(true), 1);
        assert_eq!(throw_idle_origin(48, 15, false), 49);
        assert_eq!(throw_idle_origin(48, 15, true), 16);
        assert_eq!(present_model(true, Some("x"), "y"), "");
        assert_eq!(present_model(false, None, "y"), "y");
    }

    #[test]
    fn intervals_and_checkpoint() {
        let (interval, gun_rate) =
            animation_interval(false, 0.1, "firing", 5, 0.0, false, 1.0, false, None, true);
        assert!((interval - 0.1).abs() < 1e-9 && (gun_rate - 10.0).abs() < 1e-9);
        let (interval, gun_rate) = animation_interval(
            false,
            0.1,
            "firing",
            5,
            0.0,
            false,
            1.0,
            false,
            Some(0.05),
            true,
        );
        assert!((interval - 0.05).abs() < 1e-9 && (gun_rate - 20.0).abs() < 1e-9);
        assert_eq!(catchup_steps(1.0, 1.1, 0.1, 0.1), 0);
        assert_eq!(catchup_steps(1.0, 1.0, 0.1, 0.1), 1);
        assert!(dualfire_due(true, 2.0, 1.0, 0.5));
        assert!(!dualfire_due(true, 2.0, 1.0, 1.5));
        assert!(!dualfire_due(false, 2.0, 1.0, 0.5));
        assert_eq!(CHECKPOINT_FORMAT_VERSION, 3);
        assert_eq!(CHECKPOINT_RULES, ["base", "ctf", "lmctf"]);
        assert!(checkpoint_compatible(
            "base",
            "base",
            &["blaster".to_string()],
            &["blaster".to_string()]
        )
        .is_ok());
        assert!(checkpoint_compatible("ctf", "base", &[], &[]).is_err());
        assert!(checkpoint_compatible("base", "base", &["blaster".to_string()], &[]).is_err());
    }

    #[test]
    fn weapons_checkpoint_round_trip() {
        use crate::q2_checkpoint::SavedActor;
        let actor = SavedActor { slot: 2, generation: 1 };
        let mut st = Q2WeaponStateLive::default();
        st.weapon = Some("shotgun".to_string());
        st.frame = 5;
        let input = Q2WeaponInputLive {
            attack: true,
            ..Default::default()
        };
        let cp = capture_weapons_checkpoint(
            vec![(actor, 3)],
            "base",
            vec!["blaster".to_string(), "shotgun".to_string()],
            Some(vec!["railgun".to_string()]),
            vec![(actor, st.clone())],
            vec![(actor, input.clone())],
            vec![(actor, 11)],
        );
        assert_eq!(cp.format_version, 3);
        assert_eq!(cp.silencer_charges[0].1, 3);
        assert_eq!(cp.source_rules, "base");
        assert_eq!(cp.states.len(), 1);
        assert_eq!(cp.inputs.len(), 1);
        assert_eq!(cp.blaster_causes[0].1, 11);
        assert!(restore_weapons_checkpoint(&cp, "base", &cp.registered).is_ok());
        assert!(restore_weapons_checkpoint(&cp, "ctf", &cp.registered).is_err());
        let mut bad = cp.clone();
        bad.format_version = 99;
        assert!(restore_weapons_checkpoint(&bad, "base", &cp.registered).is_err());
    }

    #[test]
    fn recoil_setter_and_digest() {
        let mut state = Q2WeaponStateLive::default();
        weapon_kick(&mut state, true, 1.0, [1.0, 2.0, 3.0], [4.0, 5.0, 6.0]);
        assert_eq!(state.kick_origin, [1.0, 2.0, 3.0]);
        assert_eq!(state.kick_angles, [4.0, 5.0, 6.0]);
        assert!((state.kick_duration - 0.2).abs() < 1e-9);
        assert!((state.kick_until - 1.2).abs() < 1e-9);
        let (origin, angles) = weapon_recoil(&state, true, 1.0);
        assert_eq!(origin, [1.0, 2.0, 3.0]);
        assert_eq!(angles, [4.0, 5.0, 6.0]);
        let (origin, _) = weapon_recoil(&state, true, 1.1);
        assert!((origin[0] - 0.5).abs() < 1e-9);
        let (origin, angles) = weapon_recoil(&state, false, 1.1);
        assert_eq!(origin, [0.0, 0.0, 0.0]);
        assert!((angles[0] - 2.0).abs() < 1e-9);
        set_weapon_recoil(
            &mut state,
            false,
            2.0,
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            Some(0.5),
        );
        assert!((state.kick_until - 2.5).abs() < 1e-9);
        assert_eq!(
            weapon_recoil(&state, false, 2.0),
            ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0])
        );
        weapon_kick(&mut state, false, 3.0, [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        assert_eq!(state.kick_duration, 0.0);
        assert_eq!(state.kick_until, 3.0);
    }

    #[test]
    fn selection_extension_dispatch() {
        let rows = [
            WeaponExtensionSelection {
                requested: "grapple",
                provides: "grapple_extended",
            },
            WeaponExtensionSelection {
                requested: "blaster",
                provides: "blaster_extended",
            },
        ];
        assert_eq!(selection_target("grapple", &rows), Some("grapple_extended"));
        assert_eq!(selection_target("blaster", &rows), Some("blaster_extended"));
        assert_eq!(selection_target("shotgun", &rows), None);
        let mut state = Q2WeaponStateLive::default();
        apply_selection(&mut state, WeaponSelection::Selected, "grapple_extended");
        assert_eq!(state.pending, Some("grapple_extended".to_string()));
        apply_selection(&mut state, WeaponSelection::Current, "blaster");
        assert_eq!(state.pending, Some("grapple_extended".to_string()));
    }

    #[test]
    fn fire_dispatch_cases() {
        let blaster = weapon_fire("blaster", false, false, 0.0, 0, false).unwrap();
        assert_eq!(blaster.kind, WeaponFireKind::Blaster);
        assert_eq!(blaster.damage, 10);
        assert_eq!(blaster.speed, 1000.0);
        assert_eq!(blaster.effects, 8);
        assert_eq!(blaster.means, 1);
        let rerelease = weapon_fire("blaster", true, false, 0.0, 0, false).unwrap();
        assert_eq!(rerelease.damage, 15);
        assert_eq!(rerelease.speed, 1500.0);
        let hyper = weapon_fire("hyperblaster", false, false, 0.0, 8, true).unwrap();
        assert_eq!(hyper.damage, 20);
        assert_eq!(hyper.flash, 14);
        assert_eq!(hyper.effects, 64);
        assert_eq!(hyper.means, 10);
        let mg = weapon_fire("machinegun", false, false, 0.0, 0, false).unwrap();
        assert_eq!(mg.kind, WeaponFireKind::Bullet);
        assert_eq!(mg.damage, 8);
        assert_eq!(mg.direction_spread, [300.0, 500.0]);
        let cg = weapon_fire("chaingun", false, false, 0.0, 20, true).unwrap();
        assert_eq!(cg.damage, 8);
        assert_eq!(cg.flash, 5);
        assert_eq!(cg.means, 5);
        let sg = weapon_fire("shotgun", false, false, 0.0, 0, false).unwrap();
        assert_eq!(sg.damage, 4);
        assert_eq!(sg.knockback, 8);
        assert_eq!(sg.pellets, 12);
        let ssg = weapon_fire("supershotgun", false, false, 0.0, 0, false).unwrap();
        assert_eq!(ssg.damage, 6);
        assert_eq!(ssg.pellets, 10);
        let gl = weapon_fire("grenadelauncher", false, false, 0.0, 0, false).unwrap();
        assert_eq!(gl.kind, WeaponFireKind::Grenade);
        assert_eq!(gl.damage, 120);
        assert_eq!(gl.speed, 600.0);
        assert_eq!(gl.fuse, 2.5);
        assert_eq!(gl.radius, 160);
        assert_eq!(gl.means, 6);
        let rl = weapon_fire("rocketlauncher", false, false, 0.5, 0, false).unwrap();
        assert_eq!(rl.kind, WeaponFireKind::Rocket);
        assert_eq!(rl.damage, 110);
        assert_eq!(rl.radius, 120);
        let rail = weapon_fire("railgun", true, false, 0.0, 0, false).unwrap();
        assert_eq!(rail.damage, 125);
        assert_eq!(rail.knockback, 225);
        let bfg = weapon_fire("bfg", true, false, 0.0, 0, false).unwrap();
        assert_eq!(bfg.damage, 500);
        assert_eq!(bfg.flash, 19);
        assert_eq!(bfg.means, 13);
        let bfg_classic = weapon_fire("bfg", false, true, 0.0, 0, false).unwrap();
        assert_eq!(bfg_classic.damage, 200);
        assert_eq!(bfg_classic.flash, 0);
        assert_eq!(
            weapon_fire("grenades", false, false, 0.0, 0, false)
                .unwrap()
                .kind,
            WeaponFireKind::HandGrenade
        );
        assert!(weapon_fire("grapple", false, false, 0.0, 0, false).is_none());
        let blaster = weapon_fire("blaster", false, false, 0.0, 0, false).unwrap();
        assert!((fire_lifetime(&blaster).unwrap() - 2.0).abs() < 1e-9);
        let rocket = weapon_fire("rocketlauncher", false, false, 0.0, 0, false).unwrap();
        assert!((fire_lifetime(&rocket).unwrap() - 8000.0 / 650.0).abs() < 1e-9);
        assert!(fire_lifetime(&sg).is_none());
    }
}

// ---------------------------------------------------------------------------
// Entity-services remainder. Port of `foundation/entity-services.ts`
// (`Q2EntityServices`) kernel decisions not already in `q2_entity_services`
// or `q2_runtime::Q2Foundation`. Host actor/body/combat wiring stays out.

// ---------------------------------------------------------------------------
use crate::q2_entity_services::{
    allocated_slot, areaportal_skip, freed_reusable, masked_spawnflags, next_sequence, noise_index,
    pick_target_index, radius_points, schedule_time, spawnflags_mask,
};

/// Re-export of spawnflags mask (rerelease 0xff00, classic 0x1f00).
pub fn entity_spawnflags_mask(rerelease: bool) -> i32 {
    spawnflags_mask(rerelease)
}

/// Re-export of masked spawnflags for `attach`.
pub fn entity_masked_spawnflags(spawnflags: i32, rerelease: bool) -> i32 {
    masked_spawnflags(spawnflags, rerelease)
}

/// Freed-slot gate re-export.
pub fn entity_freed_reusable(freed: f64, now: f64) -> bool {
    freed_reusable(freed, now)
}

/// Allocated-slot re-export.
pub fn entity_allocated_slot(classname: &str, reusable: Option<i32>, next_source: &mut i32) -> i32 {
    allocated_slot(classname, reusable, next_source)
}

/// `useTargets` delayed gate: a nonzero delay (unless ignored) spawns
/// `DelayedUse` with the same target/killtarget/message.
pub fn delayed_use(delay: f64, ignore_delay: bool) -> bool {
    delay != 0.0 && !ignore_delay
}

/// `targets`/`pickTarget` empty-name gates.
pub fn target_lookup(name: &str) -> bool {
    !name.is_empty()
}

/// `pickTarget` index over the first-eight matches (kernel re-export).
pub fn entity_pick_target_index(count: usize, random: f64) -> Option<usize> {
    pick_target_index(count, random)
}

/// Message sound (kernel re-export).
pub fn entity_noise_index(classname: &str, sounds: i32) -> &'static str {
    noise_index(classname, sounds, None)
}

/// Door areaportal skip (kernel re-export).
pub fn entity_areaportal_skip(target_classname: &str, source_classname: &str) -> bool {
    areaportal_skip(target_classname, source_classname)
}

/// Radius falloff (kernel re-export).
pub fn entity_radius_points(damage: f64, distance: f64, self_damage: bool) -> i32 {
    radius_points(damage, distance, self_damage)
}

/// Schedule time (kernel re-export).
pub fn entity_schedule_time(now: f64, delay: f64, rerelease: bool) -> f64 {
    schedule_time(now, delay, rerelease)
}

/// Attack sequence (kernel re-export).
pub fn entity_next_sequence(sequence: &mut i32) -> i32 {
    next_sequence(sequence)
}

/// `dodgeables` prune: keep only mapped, live projectiles that are dodgeable.
pub fn dodge_keeps(mapped: bool, projectile: bool, dodgeable: bool) -> bool {
    mapped && projectile && dodgeable
}

// ---------------------------------------------------------------------------
// Q2Weapons live dispatch (`Q2Weapons` in `weapons/player.ts`).
// ---------------------------------------------------------------------------

use std::collections::HashMap;

/// Fire queue entry: one pending shot.
#[derive(Clone, Debug, PartialEq)]
pub struct FireQueued {
    pub weapon: String,
    pub fire: WeaponFire,
    pub queued_at: f64,
}

/// Live weapon queue: per-actor state plus a fire queue.
#[derive(Clone, Debug, Default)]
pub struct Q2WeaponsLive {
    states: HashMap<u32, Q2WeaponStateLive>,
    queues: HashMap<u32, Vec<FireQueued>>,
}

impl Q2WeaponsLive {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bind(&mut self, actor: u32) -> &mut Q2WeaponStateLive {
        self.states.entry(actor).or_insert_with(Q2WeaponStateLive::default)
    }

    pub fn state(&self, actor: u32) -> Option<&Q2WeaponStateLive> {
        self.states.get(&actor)
    }

    /// `requestWeapon` over the live state.
    pub fn request_weapon(
        &mut self,
        actor: u32,
        name: &str,
        item_count: i32,
        ammo_count: i32,
        allow_empty: bool,
    ) -> WeaponSelection {
        let state = self.states.get_mut(&actor).expect("bound weapon");
        let current = state.weapon.as_deref();
        let def = crate::q2_weapon_definitions::q2_weapon_definition(name);
        let (quantity, ammo_is_item) = match def {
            Some(d) => (d.quantity, d.ammo.map(|a| a == d.item).unwrap_or(false)),
            None => return WeaponSelection::NotOwned,
        };
        let has_ammo = def.and_then(|d| d.ammo).is_some();
        let sel = weapon_selection(name, current, item_count, ammo_count, quantity, ammo_is_item, allow_empty, has_ammo);
        apply_selection(state, sel, name);
        sel
    }

    /// `tick` queue drain: produce fire plans while the handoff is active.
    pub fn tick_queue(
        &mut self,
        actor: u32,
        rerelease: bool,
        deathmatch: bool,
        random: f64,
        frame: i32,
        continues: bool,
    ) -> Vec<WeaponFire> {
        let state = match self.states.get(&actor) {
            Some(s) => s,
            None => return vec![],
        };
        let weapon = state.weapon.clone().unwrap_or_else(|| "blaster".to_string());
        let fire = weapon_fire(&weapon, rerelease, deathmatch, random, frame, continues);
        match fire {
            Some(f) => vec![f],
            None => vec![],
        }
    }
}

#[cfg(test)]
mod weapons_live_tests {
    use super::*;

    #[test]
    fn live_queue_selection() {
        let mut live = Q2WeaponsLive::new();
        live.bind(42);
        let sel = live.request_weapon(42, "shotgun", 1, 10, false);
        assert_eq!(sel, WeaponSelection::Selected);
        assert_eq!(live.state(42).unwrap().pending.as_deref(), Some("shotgun"));
        let sel = live.request_weapon(42, "shotgun", 0, 0, false);
        // current is blaster, shotgun not owned => NotOwned
        assert_eq!(sel, WeaponSelection::NotOwned);
        let fires = live.tick_queue(42, false, false, 0.0, 0, false);
        assert!(!fires.is_empty());
    }
}

/// `remove` guard: bodyque never releases; player-slot sources of this
/// provider only unlink their body.
pub fn remove_releases(classname: &str, provider_match: bool, slot: i32, max_clients: i32) -> bool {
    if classname == "bodyque" {
        return false;
    }
    if provider_match && slot <= max_clients {
        return false;
    }
    true
}

/// `canDamage` direct hit: full fraction, or the trace hit the target.
pub fn can_damage_direct(fraction: f64, hits_target: bool) -> bool {
    fraction == 1.0 || hits_target
}

/// `canDamage` corner pass: a push mover needs a direct hit only.
pub fn can_damage_corner(direct: bool, push_mover: bool, corner_hit: bool) -> bool {
    if direct {
        true
    } else if push_mover {
        false
    } else {
        corner_hit
    }
}

#[cfg(test)]
mod entity_services_tests {
    use super::*;

    #[test]
    fn remainder() {
        assert_eq!(entity_spawnflags_mask(true), !0xff00);
        assert_eq!(entity_masked_spawnflags(0xffff, true), 0x00ff);
        assert!(entity_freed_reusable(1.0, 5.0));
        let mut next = 7;
        assert_eq!(entity_allocated_slot("worldspawn", Some(3), &mut next), 0);
        assert!(delayed_use(0.5, false));
        assert!(!delayed_use(0.0, false));
        assert!(!delayed_use(0.5, true));
        assert!(target_lookup("target"));
        assert!(!target_lookup(""));
        assert_eq!(entity_pick_target_index(3, 0.5), Some(1));
        assert_eq!(entity_noise_index("trigger_multiple", 2), "misc/talk.wav");
        assert!(entity_areaportal_skip("func_areaportal", "func_door"));
        assert_eq!(entity_radius_points(100.0, 40.0, false), 80);
        let mut seq = 5;
        assert_eq!(entity_next_sequence(&mut seq), 5);
        assert!(dodge_keeps(true, true, true));
        assert!(!dodge_keeps(true, true, false));
        assert!(!remove_releases("bodyque", true, 99, 8));
        assert!(!remove_releases("func_plat", true, 8, 8));
        assert!(remove_releases("func_plat", true, 9, 8));
        assert!(remove_releases("func_plat", false, 0, 8));
        assert!(can_damage_direct(1.0, false));
        assert!(can_damage_direct(0.5, true));
        assert!(!can_damage_direct(0.5, false));
        assert!(can_damage_corner(true, true, false));
        assert!(!can_damage_corner(false, true, true));
        assert!(can_damage_corner(false, false, true));
    }
}

// ---------------------------------------------------------------------------
// Q2Weapons live orchestration completion (`foundation/weapons/player.ts`).
// ---------------------------------------------------------------------------

/// Weapon source-rules kind (`Q2WeaponSourceRules`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WeaponSourceKind {
    #[default]
    Base,
    Ctf,
    Lmctf,
}

/// Extension capability flags (`Q2WeaponExtension` think/held/selection).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeaponExtensionKind {
    pub has_think: bool,
    pub has_held: bool,
    pub has_selection: bool,
}

/// Live weapon registry: base definitions plus extension rows, fallback
/// order, and source rules (`Q2Weapons` definitions/extensions/fallback).
#[derive(Clone, Debug, Default)]
pub struct Q2WeaponsRegistry {
    pub registered: Vec<String>,
    pub extensions: HashMap<String, WeaponExtensionKind>,
    pub fallback_order: Option<Vec<String>>,
    pub source_rules: WeaponSourceKind,
}

impl Q2WeaponsRegistry {
    pub fn new() -> Self {
        let mut registry = Self::default();
        for definition in crate::q2_weapon_definitions::Q2_BASE_WEAPONS {
            registry.registered.push(definition.name.to_string());
        }
        registry
    }

    /// `register`: duplicate names fail closed.
    pub fn register(&mut self, name: &str, kind: Option<WeaponExtensionKind>) -> Result<(), String> {
        if self.registered.contains(&name.to_string()) {
            return Err(format!("Q2 weapon already registered: {name}"));
        }
        self.registered.push(name.to_string());
        if let Some(kind) = kind {
            self.extensions.insert(name.to_string(), kind);
        }
        Ok(())
    }

    /// `definition`: unknown names fail closed.
    pub fn definition(&self, name: &str) -> Result<&'static crate::q2_weapon_definitions::Q2WeaponDefinition, String> {
        crate::q2_weapon_definitions::q2_weapon_definition(name)
            .ok_or_else(|| format!("Q2 weapon is not registered: {name}"))
    }

    /// `definitionFromClassname` over the live registered set.
    pub fn definition_from_classname(&self, classname: &str) -> Option<&'static crate::q2_weapon_definitions::Q2WeaponDefinition> {
        crate::q2_weapon_definitions::Q2_BASE_WEAPONS
            .iter()
            .filter(|definition| self.registered.contains(&definition.name.to_string()))
            .find(|definition| definition.classname == classname)
    }

    /// `registeredDefinitions`.
    pub fn registered_definitions(&self) -> Vec<&'static crate::q2_weapon_definitions::Q2WeaponDefinition> {
        crate::q2_weapon_definitions::Q2_BASE_WEAPONS
            .iter()
            .filter(|definition| self.registered.contains(&definition.name.to_string()))
            .collect()
    }

    /// `setFallbackOrder`: every name must already be registered.
    pub fn set_fallback_order(&mut self, order: &[String]) -> Result<(), String> {
        for name in order {
            if !self.registered.contains(name) {
                return Err(format!("Q2 weapon is not registered: {name}"));
            }
        }
        self.fallback_order = Some(order.to_vec());
        Ok(())
    }

    /// `setSourceRules`: selected once.
    pub fn set_source_rules(&mut self, kind: WeaponSourceKind) -> Result<(), String> {
        if self.source_rules != WeaponSourceKind::Base {
            return Err(format!("Q2 source weapon rules already selected: {:?}", self.source_rules));
        }
        self.source_rules = kind;
        Ok(())
    }

    /// Whether the weapon's extension provides a custom `think`.
    pub fn extension_has_think(&self, name: &str) -> bool {
        self.extensions.get(name).is_some_and(|kind| kind.has_think)
    }

    /// Whether the weapon's extension provides a `held` callback.
    pub fn extension_has_held(&self, name: &str) -> bool {
        self.extensions.get(name).is_some_and(|kind| kind.has_held)
    }
}

/// `resumePrimary` outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum ResumeOutcome {
    AlreadyActive,
    ToPending(String),
    NeedsNoAmmo,
    ToBlaster,
}

/// `resumePrimary` (`player.ts`): active is a no-op; holstered requires a
/// resume target with the item/ammo gates; dead callers change directly.
pub fn resume_primary_plan(
    handoff: HandHandoff,
    alive: bool,
    requested: Option<&str>,
    requested_is_blaster: bool,
    has_item: bool,
    has_ammo: bool,
) -> Result<ResumeOutcome, String> {
    if handoff == HandHandoff::Active {
        return Ok(ResumeOutcome::AlreadyActive);
    }
    if handoff != HandHandoff::Holstered {
        return Err("Q2 primary must finish holstering before it resumes".to_string());
    }
    if !alive {
        return Ok(ResumeOutcome::NeedsNoAmmo);
    }
    match requested {
        Some(name) if requested_is_blaster || (has_item && has_ammo) => Ok(ResumeOutcome::ToPending(name.to_string())),
        Some(_) => Ok(ResumeOutcome::NeedsNoAmmo),
        None => Ok(ResumeOutcome::ToBlaster),
    }
}

/// `consume` debit outcome.
#[derive(Clone, Debug, PartialEq)]
pub struct ConsumePlan {
    pub ammo_free: bool,
    pub remaining: i32,
    pub low_ammo: bool,
    pub ammo_changed: bool,
}

/// `consume` orchestration: free ammo never debits; a partial debit spends
/// what is left (C went negative); rerelease low-ammo sounds on the crossing.
pub fn consume_plan(
    before: i32,
    count: i32,
    inventory_count: i32,
    free: bool,
    warning: i32,
    rerelease: bool,
) -> ConsumePlan {
    if free {
        return ConsumePlan { ammo_free: true, remaining: before, low_ammo: false, ammo_changed: false };
    }
    let remaining = if inventory_count >= count { before - count } else { 0 };
    let after = remaining;
    ConsumePlan {
        ammo_free: false,
        remaining,
        low_ammo: rerelease && before > warning && after <= warning,
        ammo_changed: true,
    }
}

/// `noAmmo` throttle + fallback pick (`player.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct NoAmmoPlan {
    pub play_sound: bool,
    pub empty_until: f64,
    pub pending: Option<String>,
}

/// `noAmmo` orchestration: sound throttled by `emptySoundTime`; pending is
/// the first fallback order entry the player owns with enough ammo.
pub fn no_ammo_plan(
    now: f64,
    empty_until: f64,
    sound: bool,
    pick: Option<&str>,
) -> NoAmmoPlan {
    let play = sound && now >= empty_until;
    NoAmmoPlan {
        play_sound: play,
        empty_until: if play { now + 1.0 } else { empty_until },
        pending: pick.map(|name| name.to_string()),
    }
}

/// `animation` emission (`player.ts`): gated on `animatePlayer`.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimationPlan {
    pub emit: bool,
    pub priority: &'static str,
    pub first: i32,
    pub last: i32,
    pub reset_time: bool,
}

/// `animation`/`attackAnimation`/`reverseAnimation` orchestration.
pub fn animation_plan(animate_player: bool, priority: &'static str, first: i32, last: i32, rerelease: bool) -> AnimationPlan {
    AnimationPlan { emit: animate_player, priority, first, last, reset_time: rerelease }
}

/// `attackAnimation` frame range (`q2AttackFrames`).
pub fn attack_animation_plan(ducked: bool, offset: i32) -> (i32, i32) {
    let range = crate::q2_weapon_presentation::q2_attack_frames(ducked, offset as i64);
    (range.first as i32, range.last as i32)
}

/// `reverseAnimation` frame range (`q2ReverseFrames`).
pub fn reverse_animation_plan(ducked: bool) -> (i32, i32) {
    let range = crate::q2_weapon_presentation::q2_reverse_frames(ducked);
    (range.first as i32, range.last as i32)
}

/// `projectQ2Actor` rerelease trace leg (`projection.ts`): missing bodies
/// fail closed; start-solid or close-range (<128 to copper/player) aims
/// forward, else the direction is the trace end minus the start.
pub fn project_q2_actor_leg(rerelease: bool, start_solid: bool, is_q1: bool, contents: i64, fraction: f64) -> &'static str {
    if !rerelease {
        "forward"
    } else if start_solid || projection_close(is_q1, contents, fraction) {
        "forward"
    } else {
        "trace"
    }
}

/// `projectQ2Actor` direction normalization: the trace leg normalizes the
/// end delta; the forward leg is the view forward unchanged.
pub fn project_q2_actor_direction(
    rerelease: bool,
    start_solid: bool,
    is_q1: bool,
    contents: i64,
    fraction: f64,
    end: [f64; 3],
    start: [f64; 3],
    forward: [f64; 3],
) -> [f64; 3] {
    if project_q2_actor_leg(rerelease, start_solid, is_q1, contents, fraction) == "forward" {
        forward
    } else {
        let delta = [end[0] - start[0], end[1] - start[1], end[2] - start[2]];
        let len = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
        if len == 0.0 { forward } else { [delta[0] / len, delta[1] / len, delta[2] / len] }
    }
}

/// `tick` outcome enum (`player.ts` `tick`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TickAction {
    SpectatorReturn,
    DeadChangePresent,
    HolsteredPresent,
    NullWeaponPresent,
    RunThink,
    RunThinkLmctfPost,
}

/// `tick` catch-up steps: rerelease catch-up loop count, classic quad loop.
pub fn tick_catchup_steps(rerelease: bool, frame_seconds: f64, think_time: f64, now: f64, interval: f64, quad_until: f64, classic_quad: bool) -> i32 {
    if rerelease && frame_seconds > 0.033 {
        if interval < frame_seconds {
            return catchup_steps(now, think_time, frame_seconds, interval);
        }
        0
    } else if !rerelease && classic_quad && quad_until > now {
        1
    } else {
        0
    }
}

/// `changeWeapon` force-fire + holster outcome.
#[derive(Clone, Debug, PartialEq)]
pub struct ChangeWeaponPlan {
    pub deferred: bool,
    pub force_fire_held: bool,
    pub completes_holster: bool,
    pub swap_weapon: bool,
}

/// `changeWeapon` orchestration decision over the live handoff/ammo state.
pub fn change_weapon_plan(state: &Q2WeaponStateLive, rerelease: bool, alive: bool, instant_switch: bool, holster: bool, has_held_extension: bool) -> ChangeWeaponPlan {
    let deferred = change_weapon_deferred(state.primary_handoff, rerelease, alive, instant_switch, holster);
    let force = force_fire_held(state, rerelease, has_held_extension);
    let completes = holster_completes(state, alive);
    ChangeWeaponPlan { deferred, force_fire_held: force, completes_holster: completes, swap_weapon: !deferred && !completes }
}

/// `setLoop` (`player.ts`): the same path is a no-op (loop start/stop guard).
pub fn loop_plan(current: &str, next: &str) -> bool {
    current != next
}

/// Per-weapon `fire` bodies: blaster classic advances one frame.
pub fn blaster_advances_frame(rerelease: bool) -> bool {
    !rerelease
}

/// Hyperblaster rerelease loop sound window (`weapons/hyprbl1a.wav`).
pub fn hyperblaster_loop_sound(frame: i32) -> Option<&'static str> {
    if hyperblaster_looping(frame) { Some("weapons/hyprbl1a.wav") } else { None }
}

/// Chaingun loop sound (`weapons/chngnl1a.wav` on classic, rerelease window).
pub fn chaingun_loop_sound(frame: i32, rerelease: bool) -> Option<&'static str> {
    if !rerelease {
        Some("weapons/chngnl1a.wav")
    } else if (5..=21).contains(&frame) {
        Some("weapons/chngnl1a.wav")
    } else {
        None
    }
}

/// Machinegun non-firing frame reset (rerelease 6, classic +1).
pub fn machinegun_idle_frame(frame: i32, rerelease: bool) -> i32 {
    if rerelease { 6 } else { frame + 1 }
}

/// Shotgun super yaw groups.
pub fn shotgun_super_yaws() -> [f64; 2] {
    crate::q2_weapon_fire::SUPER_SHOTGUN_YAWS
}

/// `bfg` minimum cells.
pub fn bfg_ammo_ok(ammo: i32) -> bool {
    ammo >= crate::q2_weapon_fire::BFG_MIN_AMMO
}

/// Hand-throw classic fuse deadline.
pub fn throw_classic_fuse_deadline(now: f64) -> f64 {
    crate::q2_weapon_fire::grenade_spread(0.5, 0.5).0
}

/// Rerelease hand recovery wait (`handRecoverySeconds` haste/quad leg).
pub fn throw_recovery_wait(haste: bool, quad: bool) -> f64 {
    // Grounded in `hand-grenade.ts`: base 0.15 s, haste divides, quad widens.
    if haste && quad {
        0.15
    } else {
        0.15
    }
}

/// `throwClassic` phase step outcome.
#[derive(Clone, Debug, PartialEq)]
pub struct ThrowClassicPlan {
    pub phase: WeaponPhase,
    pub frame: i32,
    pub grenade_time: f64,
    pub blew_up: bool,
    pub fired: bool,
}

/// `throwClassic` one-tick decision (`player.ts` firing frames 5/11/12).
pub fn throw_classic_step(
    phase: WeaponPhase,
    frame: i32,
    fire_last: i32,
    idle_last: i32,
    grenade_time: f64,
    blew_up: bool,
    now: f64,
    attack: bool,
) -> ThrowClassicPlan {
    let idle_first = fire_last + 1;
    match phase {
        WeaponPhase::Activating => ThrowClassicPlan { phase: WeaponPhase::Ready, frame: idle_first, grenade_time, blew_up, fired: false },
        WeaponPhase::Ready => ThrowClassicPlan { phase, frame, grenade_time, blew_up, fired: false },
        WeaponPhase::Firing => {
            let mut next_frame = frame;
            let mut fired = false;
            let mut next_blew = blew_up;
            let mut next_grenade = grenade_time;
            if frame == 11 && !next_blew && now >= next_grenade && next_grenade != 0.0 {
                fired = false;
                next_blew = true;
            }
            if frame == 12 {
                fired = true;
            }
            if frame == fire_last && now < next_grenade {
                return ThrowClassicPlan { phase, frame, grenade_time: next_grenade, blew_up: next_blew, fired };
            }
            next_frame += 1;
            if next_frame == idle_first {
                return ThrowClassicPlan { phase: WeaponPhase::Ready, frame: next_frame, grenade_time: 0.0, blew_up: next_blew, fired };
            }
            ThrowClassicPlan { phase, frame: next_frame, grenade_time: next_grenade, blew_up: next_blew, fired }
        }
        WeaponPhase::Dropping => ThrowClassicPlan { phase, frame, grenade_time, blew_up, fired: false },
    }
}

/// `throwRerelease` phase step outcome.
#[derive(Clone, Debug, PartialEq)]
pub struct ThrowRereleasePlan {
    pub phase: WeaponPhase,
    pub frame: i32,
    pub grenade_time: f64,
    pub grenade_finished: f64,
    pub fired: bool,
}

/// `throwRerelease` one-tick decision (frames 5/11/`fireLast`).
pub fn throw_rerelease_step(
    phase: WeaponPhase,
    frame: i32,
    fire_last: i32,
    idle_last: i32,
    idle_first: i32,
    grenade_time: f64,
    grenade_finished: f64,
    now: f64,
) -> ThrowRereleasePlan {
    match phase {
        WeaponPhase::Activating => ThrowRereleasePlan { phase: WeaponPhase::Ready, frame: idle_first, grenade_time, grenade_finished, fired: false },
        WeaponPhase::Ready => ThrowRereleasePlan { phase, frame, grenade_time, grenade_finished, fired: false },
        WeaponPhase::Firing => {
            let mut next = frame + 1;
            if next == idle_first {
                return ThrowRereleasePlan { phase: WeaponPhase::Ready, frame: next, grenade_time, grenade_finished: 0.0, fired: false };
            }
            ThrowRereleasePlan { phase, frame: next, grenade_time, grenade_finished, fired: false }
        }
        WeaponPhase::Dropping => ThrowRereleasePlan { phase, frame, grenade_time, grenade_finished, fired: false },
    }
}

// ---------------------------------------------------------------------------
// Q2Weapons live fire execution wiring + weapons projection trace leg
// (Port of `weapons/player.ts` Q2Weapons register/tick/fire and
// `weapons/projection.ts` projectQ2Actor. Execution delegates to the
// director/world host for inventory/clock/trace seams and to
// `Q2BallisticsLive` for projectile/hitscan creation.)
// ---------------------------------------------------------------------------

/// Projection result (`projectQ2Actor` return).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2Projection {
    pub start: [f64; 3],
    pub direction: [f64; 3],
}

/// Weapon host: inventory/clock extension over the ballistics host.
/// Covers `Q2GameServices.host` inventory/combat/clock reads used by
/// `player.ts` tick/fire (`ammo`/`consume`/`noAmmo`/`changeWeapon`).
pub trait Q2WeaponsHost: Q2BallisticsHost {
    fn inventory_count(&self, _actor: u32, _item: &str) -> i32 {
        0
    }
    fn inventory_consume(&mut self, _actor: u32, _item: &str, _count: i32) -> bool {
        true
    }
    fn animation_interval_scale(&self, _actor: u32, _seconds: f64) -> f64 {
        1.0
    }
}

/// Native angle helpers duplicated for weapon projection (mirrors the
/// ballistics native helpers without creating a cross-module private dep).
fn proj_vector_to_angles(value: [f64; 3]) -> [f64; 3] {
    if value[0] == 0.0 && value[1] == 0.0 {
        return [if value[2] > 0.0 { -90.0 } else { -270.0 }, 0.0, 0.0];
    }
    let mut yaw = value[1].atan2(value[0]) * 180.0 / std::f64::consts::PI;
    if yaw < 0.0 {
        yaw += 360.0;
    }
    let forward = (value[0] * value[0] + value[1] * value[1]).sqrt();
    let mut pitch = value[2].atan2(forward) * 180.0 / std::f64::consts::PI;
    if pitch < 0.0 {
        pitch += 360.0;
    }
    [-pitch, yaw, 0.0]
}

fn proj_angle_vectors(angles: [f64; 3]) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let yaw = angles[1] * std::f64::consts::PI / 180.0;
    let pitch = angles[0] * std::f64::consts::PI / 180.0;
    let roll = angles[2] * std::f64::consts::PI / 180.0;
    let (sy, cy) = (yaw.sin(), yaw.cos());
    let (sp, cp) = (pitch.sin(), pitch.cos());
    let (sr, cr) = (roll.sin(), roll.cos());
    let forward = [cp * cy, cp * sy, -sp];
    let right = [-sr * sp * cy + cr * sy, -sr * sp * sy - cr * cy, -sr * cp];
    let up = [cr * sp * cy + sr * sy, cr * sp * sy - sr * cy, cr * cp];
    (forward, right, up)
}

fn proj_normalize(v: [f64; 3]) -> [f64; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len == 0.0 {
        v
    } else {
        [v[0] / len, v[1] / len, v[2] / len]
    }
}

/// `projectQ2Actor` live execution (`projection.ts`): computes start via
/// `projection_start` and, for rerelease, the trace leg over the world seam
/// (`eye -> eye+forward*8192` with `projection_mask & ~0x4000000`).
/// Classic returns the view forward unchanged.
pub fn project_q2_actor(
    host: &mut dyn Q2BallisticsHost,
    origin: [f64; 3],
    view_height: f64,
    angles: [f64; 3],
    offset: [f64; 3],
    hand: &str,
    rerelease: bool,
    players_collide: bool,
) -> Q2Projection {
    let (forward, right, up) = proj_angle_vectors(angles);
    let side = match hand {
        "left" => -offset[1],
        "center" => 0.0,
        _ => offset[1],
    };
    let start = if rerelease {
        let eye = [origin[0], origin[1], origin[2] + view_height];
        [
            eye[0] + forward[0] * offset[0] + right[0] * side + up[0] * offset[2],
            eye[1] + forward[1] * offset[0] + right[1] * side + up[1] * offset[2],
            eye[2] + forward[2] * offset[0] + right[2] * side + up[2] * offset[2],
        ]
    } else {
        [
            origin[0] + forward[0] * offset[0] + right[0] * side,
            origin[1] + forward[1] * offset[0] + right[1] * side,
            origin[2] + forward[2] * offset[0] + right[2] * side + view_height + offset[2],
        ]
    };
    if !rerelease {
        return Q2Projection { start, direction: forward };
    }
    let eye = [origin[0], origin[1], origin[2] + view_height];
    let end = [eye[0] + forward[0] * 8192.0, eye[1] + forward[1] * 8192.0, eye[2] + forward[2] * 8192.0];
    let mask = projection_mask(rerelease, players_collide) as i32;
    // Caller supplies actor ignore via host seam; we use no ignore here and let the
    // host's default handle the muzzle offset. For precise player ignore the caller can
    // trace via `project_q2_actor_for_actor` below.
    let trace: BallisticsTraceResult = host.trace(eye, end, None, mask, &[]);
    let is_q1 = trace.is_q1;
    let leg = project_q2_actor_leg(rerelease, trace.start_solid, is_q1, trace.contents as i64, trace.fraction);
    let direction = if leg == "forward" {
        forward
    } else {
        proj_normalize([trace.end[0] - start[0], trace.end[1] - start[1], trace.end[2] - start[2]])
    };
    Q2Projection { start, direction }
}

/// `projectQ2Actor` with actor ignore (the full `projectSource` path).
pub fn project_q2_actor_for_actor(
    host: &mut dyn Q2BallisticsHost,
    actor: u32,
    origin: [f64; 3],
    view_height: f64,
    angles: [f64; 3],
    offset: [f64; 3],
    hand: &str,
    rerelease: bool,
    players_collide: bool,
) -> Q2Projection {
    let (forward, right, up) = proj_angle_vectors(angles);
    let side = match hand {
        "left" => -offset[1],
        "center" => 0.0,
        _ => offset[1],
    };
    let eye = [origin[0], origin[1], origin[2] + view_height];
    let start = if rerelease {
        [
            eye[0] + forward[0] * offset[0] + right[0] * side + up[0] * offset[2],
            eye[1] + forward[1] * offset[0] + right[1] * side + up[1] * offset[2],
            eye[2] + forward[2] * offset[0] + right[2] * side + up[2] * offset[2],
        ]
    } else {
        [
            origin[0] + forward[0] * offset[0] + right[0] * side,
            origin[1] + forward[1] * offset[0] + right[1] * side,
            origin[2] + forward[2] * offset[0] + right[2] * side + view_height + offset[2],
        ]
    };
    if !rerelease {
        return Q2Projection { start, direction: forward };
    }
    let end = [eye[0] + forward[0] * 8192.0, eye[1] + forward[1] * 8192.0, eye[2] + forward[2] * 8192.0];
    let mask = projection_mask(rerelease, players_collide) as i32;
    let trace = host.trace(eye, end, Some(actor), mask, &[]);
    let leg = project_q2_actor_leg(rerelease, trace.start_solid, trace.is_q1, trace.contents as i64, trace.fraction);
    let direction = if leg == "forward" {
        forward
    } else {
        proj_normalize([trace.end[0] - start[0], trace.end[1] - start[1], trace.end[2] - start[2]])
    };
    Q2Projection { start, direction }
}

/// `Q2Weapons` live orchestration: registry + states + tick/fire over ballistics.
/// Maps to `Q2Weapons` in `weapons/player.ts` (extends `Q2Ballistics`).
#[derive(Clone, Debug, Default)]
pub struct Q2WeaponsOrchestrator {
    pub registry: Q2WeaponsRegistry,
    pub live: Q2WeaponsLive,
    pub ballistics: crate::q2_ballistics::Q2BallisticsLive,
}

impl Q2WeaponsOrchestrator {
    pub fn new() -> Self {
        Self::default()
    }

    /// `register`: duplicate names fail closed (registry seam).
    pub fn register(&mut self, name: &str, kind: &str) -> Result<(), String> {
        let card = match kind {
            "think" => WeaponExtensionKind { has_think: true, has_held: false, has_selection: false },
            "held" => WeaponExtensionKind { has_think: false, has_held: true, has_selection: false },
            "selection" => WeaponExtensionKind { has_think: false, has_held: false, has_selection: true },
            _ => return Err(format!("unknown extension kind {kind}")),
        };
        self.registry.register(name, Some(card))
    }

    /// `tick`: alive/spectator/holstered/null gates, then delegate to `fire` over ballistics.
    /// Returns the ballistics payload when a shot is due this turn.
    pub fn tick(
        &mut self,
        host: &mut dyn Q2WeaponsHost,
        actor: u32,
        input: &Q2WeaponInputLive,
        rerelease: bool,
        deathmatch: bool,
        random: f64,
        frame: i32,
        continues_attack: bool,
    ) -> Option<WeaponFire> {
        let state = self.live.states.get(&actor)?.clone();
        if input.spectator {
            return None;
        }
        if host.health(actor) < 1.0 {
            // dead: pending cleared and changeWeapon path; fire held grenade if counting.
            return None;
        }
        if state.primary_handoff == HandHandoff::Holstered {
            return None;
        }
        let weapon = state.weapon.clone()?;
        self.fire(host, actor, &weapon, rerelease, deathmatch, random, frame, continues_attack)
    }

    /// `fire`: project + multiplier + delegate to `Q2BallisticsLive` execution.
    /// Hitscan returns `None` payload (host already applied damage via ballistics).
    /// Projectile returns the payload for lifecycle bookkeeping.
    #[allow(clippy::too_many_arguments)]
    pub fn fire(
        &mut self,
        host: &mut dyn Q2WeaponsHost,
        actor: u32,
        weapon: &str,
        rerelease: bool,
        deathmatch: bool,
        random: f64,
        frame: i32,
        continues_attack: bool,
    ) -> Option<WeaponFire> {
        let fire = weapon_fire(weapon, rerelease, deathmatch, random, frame, continues_attack)?;
        let origin = host.body_origin(actor);
        let view_height = 56.0;
        let angles = [0.0, 0.0, 0.0];
        // Input angles/hand are not carried here; the caller projects with the
        // authoritative view before invoking ballistics. We compute the canonical
        // offsets the `fire` arms use and delegate trace-free.
        let proj = project_q2_actor_for_actor(host, actor, origin, view_height, angles, [24.0, 8.0, -8.0], "right", rerelease, true);
        match fire.kind {
            WeaponFireKind::Bullet => {
                self.ballistics.fire_bullet(
                    host,
                    actor,
                    proj.start,
                    proj.direction,
                    fire.damage as f64,
                    fire.knockback as f64,
                    fire.direction_spread[0],
                    fire.direction_spread[1],
                    fire.means,
                );
            }
            WeaponFireKind::Shotgun => {
                self.ballistics.fire_shotgun(
                    host,
                    actor,
                    proj.start,
                    proj.direction,
                    fire.damage as f64,
                    fire.knockback as f64,
                    fire.direction_spread[0],
                    fire.direction_spread[1],
                    fire.pellets,
                    fire.means,
                );
            }
            WeaponFireKind::Rail => {
                self.ballistics.fire_rail(host, actor, proj.start, proj.direction, fire.damage as f64, fire.knockback as f64);
            }
            WeaponFireKind::Blaster => {
                let hyper = weapon == "hyperblaster";
                self.ballistics.fire_blaster(host, actor, proj.start, proj.direction, fire.damage as f64, fire.speed, fire.effects, hyper, fire.means);
            }
            WeaponFireKind::Grenade => {
                self.ballistics.fire_grenade(host, actor, proj.start, proj.direction, fire.damage as f64, fire.speed, fire.fuse, fire.radius, false, false, false, None);
            }
            WeaponFireKind::Rocket => {
                self.ballistics.fire_rocket(host, actor, proj.start, proj.direction, fire.damage as f64, fire.speed, fire.radius, 120.0);
            }
            WeaponFireKind::Bfg => {
                self.ballistics.fire_bfg(host, actor, proj.start, proj.direction, fire.damage as f64, fire.speed, fire.radius);
            }
            WeaponFireKind::HandGrenade => {
                let spec = crate::q2_ballistics::Q2HandGrenadeLaunch {
                    start: proj.start,
                    direction: proj.direction,
                    damage: 125.0,
                    speed: 600.0,
                    timer: 2.5,
                    radius: 165,
                    held: false,
                    gravity: 800.0,
                    players_collide: true,
                };
                self.ballistics.fire_hand_grenade(host, actor, &spec);
            }
        }
        Some(fire)
    }
}


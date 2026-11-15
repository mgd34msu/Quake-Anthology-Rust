// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 weapon shared kernels. Port of `src/content/q2/foundation/weapons/damage.ts`,
//! `projection.ts`, `turn.ts`, and the constants in `types.ts`.

/// Weapon damage multiplier: quad x4, double x2 (suppressed when quad is
/// active and noStackDouble), source multiplier (default 1).
pub fn q2_weapon_damage_multiplier(
    quad_until: f64,
    double_until: f64,
    no_stack_double: bool,
    source_multiplier: Option<f64>,
    now: f64,
) -> f64 {
    let quad = quad_until > now;
    (if quad { 4.0 } else { 1.0 })
        * if double_until > now && !(quad && no_stack_double) {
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
        assert!((q2_weapon_damage_multiplier(0.0, 0.0, false, None, 1.0) - 1.0).abs() < 1e-9);
        assert!((q2_weapon_damage_multiplier(10.0, 0.0, false, None, 1.0) - 4.0).abs() < 1e-9);
        assert!((q2_weapon_damage_multiplier(0.0, 10.0, false, None, 1.0) - 2.0).abs() < 1e-9);
        assert!((q2_weapon_damage_multiplier(10.0, 10.0, true, None, 1.0) - 4.0).abs() < 1e-9);
        assert!((q2_weapon_damage_multiplier(10.0, 10.0, false, None, 1.0) - 8.0).abs() < 1e-9);
        assert!(
            (q2_weapon_damage_multiplier(10.0, 10.0, false, Some(1.5), 1.0) - 12.0).abs() < 1e-9
        );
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

use crate::q2_foundation_far::no_infinite_ammo;
use crate::q2_generic_frame::millisecond_sum;
use crate::q2_weapon_definitions::q2_weapon_definition;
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
pub fn hand_reserve(
    current: HandReservation,
    infinite: bool,
    debited: bool,
) -> HandReservation {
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
pub fn hand_refunds(
    reservation: HandReservation,
    grenade_time: f64,
    live: bool,
) -> bool {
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
        shots.min(9) + 1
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
    let gun_rate = if interval == native { rate } else { 1.0 / interval };
    (interval, gun_rate)
}

/// `tick` rerelease catch-up step count: how many animation intervals remain
/// between the think time and the millisecond-rounded frame end.
pub fn catchup_steps(now: f64, think_time: f64, frame_seconds: f64, interval: f64) -> i32 {
    let mut remaining =
        (millisecond_sum(now, frame_seconds) * 1000.0).round() as i64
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
pub fn present_model(
    holstered: bool,
    view_model: Option<&str>,
    definition_model: &str,
) -> String {
    if holstered {
        String::new()
    } else {
        view_model.unwrap_or(definition_model).to_string()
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
        assert!(hand_infinite(false, true, 0));
        assert!(hand_infinite(false, false, DM_INFINITE_AMMO));
        assert!(hand_infinite(true, true, 0));
        assert_eq!(hand_reserve(HandReservation::None, false, true), HandReservation::Finite);
        assert_eq!(hand_reserve(HandReservation::Finite, false, true), HandReservation::Finite);
        assert_eq!(hand_reserve(HandReservation::None, false, false), HandReservation::None);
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
        assert!(change_weapon_deferred(HandHandoff::Active, true, true, false, true));
        assert!(!change_weapon_deferred(HandHandoff::Active, true, true, true, true));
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
        let (interval, gun_rate) = animation_interval(
            false, 0.1, "firing", 5, 0.0, false, 1.0, false, None, true,
        );
        assert!((interval - 0.1).abs() < 1e-9 && (gun_rate - 10.0).abs() < 1e-9);
        let (interval, gun_rate) = animation_interval(
            false, 0.1, "firing", 5, 0.0, false, 1.0, false, Some(0.05), true,
        );
        assert!((interval - 0.05).abs() < 1e-9 && (gun_rate - 20.0).abs() < 1e-9);
        assert_eq!(catchup_steps(1.0, 1.1, 0.1, 0.1), 0);
        assert_eq!(catchup_steps(1.0, 1.0, 0.1, 0.1), 1);
        assert!(dualfire_due(true, 2.0, 1.0, 0.5));
        assert!(!dualfire_due(true, 2.0, 1.0, 1.5));
        assert!(!dualfire_due(false, 2.0, 1.0, 0.5));
        assert_eq!(CHECKPOINT_FORMAT_VERSION, 3);
        assert_eq!(CHECKPOINT_RULES, ["base", "ctf", "lmctf"]);
        assert!(checkpoint_compatible("base", "base", &["blaster".to_string()], &["blaster".to_string()]).is_ok());
        assert!(checkpoint_compatible("ctf", "base", &[], &[]).is_err());
        assert!(checkpoint_compatible("base", "base", &["blaster".to_string()], &[]).is_err());
    }
}

// ---------------------------------------------------------------------------
// Entity-services remainder. Port of `foundation/entity-services.ts`
// (`Q2EntityServices`) kernel decisions not already in `q2_entity_services`
// or `q2_runtime::Q2Foundation`. Host actor/body/combat wiring stays out.

// ---------------------------------------------------------------------------
use crate::q2_entity_services::{
    allocated_slot, freed_reusable, masked_spawnflags, next_sequence, noise_index,
    pick_target_index, radius_points, areaportal_skip, schedule_time, spawnflags_mask,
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
pub fn entity_allocated_slot(
    classname: &str,
    reusable: Option<i32>,
    next_source: &mut i32,
) -> i32 {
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

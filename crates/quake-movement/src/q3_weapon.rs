// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 weapon step (PM_Weapon).
//! Pure core of `src/movement/q3/weapon.ts`: firing-delay scaling,
//! weapon-validity/cap rules, per-weapon fire intervals, the
//! holdable-use decision (`stepQ3Holdable`), and the stateful
//! `WeaponStep` machine (`runQ3WeaponStep`).
//!
//! The content arsenal adapter in `quake-content/src/q3_arsenal.rs`
//! drives the same kernels host-side with its own effect plumbing.

use crate::q3_types::Q3Command;

/// Weapon state (`WeaponState` in `src/movement/q3/constants.ts`).
pub const WEAPON_READY: i32 = 0;
/// `WeaponState.WEAPON_RAISING`.
pub const WEAPON_RAISING: i32 = 1;
/// `WeaponState.WEAPON_DROPPING`.
pub const WEAPON_DROPPING: i32 = 2;
/// `WeaponState.WEAPON_FIRING`.
pub const WEAPON_FIRING: i32 = 3;
/// `CommandButtons.ATTACK` from `src/movement/q3/constants.ts`.
pub const BTN_ATTACK: i32 = 1;
/// `CommandButtons.USE_HOLDABLE` from `src/movement/q3/constants.ts`.
pub const BTN_USE_HOLDABLE: i32 = 4;
/// `EntityEvent.EV_NOAMMO` from `src/movement/q3/constants.ts`.
pub const EV_NOAMMO: i32 = 21;
/// `EntityEvent.EV_CHANGE_WEAPON` from `src/movement/q3/constants.ts`.
pub const EV_CHANGE_WEAPON: i32 = 22;
/// `EntityEvent.EV_FIRE_WEAPON` from `src/movement/q3/constants.ts`.
pub const EV_FIRE_WEAPON: i32 = 23;
/// `PlayerAnimation.TORSO_ATTACK` from `src/movement/q3/constants.ts`.
pub const TORSO_ATTACK: i32 = 7;
/// `PlayerAnimation.TORSO_ATTACK2` from `src/movement/q3/constants.ts`.
pub const TORSO_ATTACK2: i32 = 8;
/// `PlayerAnimation.TORSO_DROP` from `src/movement/q3/constants.ts`.
pub const TORSO_DROP: i32 = 9;
/// `PlayerAnimation.TORSO_RAISE` from `src/movement/q3/constants.ts`.
pub const TORSO_RAISE: i32 = 10;
/// `PlayerAnimation.TORSO_STAND` from `src/movement/q3/constants.ts`.
pub const TORSO_STAND: i32 = 11;
/// `PlayerAnimation.TORSO_STAND2` from `src/movement/q3/constants.ts`.
pub const TORSO_STAND2: i32 = 12;
/// `MoveFlags.RESPAWNED` from `src/movement/q3/constants.ts`.
pub const RESPAWNED: i32 = 512;

/// Powerup tags used by `q3WeaponDelay`.
pub const PW_SCOUT: i32 = 10;
pub const PW_AMMOREGEN: i32 = 13;
/// Holdable tag for the medkit exception.
pub const HI_MEDKIT: i32 = 2;
/// Event base for use-item events (`EV_USE_ITEM0`).
pub const EV_USE_ITEM0: i32 = 24;
/// Move flag marking a held use-item.
pub const USE_ITEM_HELD: i32 = 1024;

/// Product variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Product {
    BaseQ3,
    MissionPack,
}

/// Weapon enum values (`WP_*`).
pub const WP_NONE: i32 = 0;
pub const WP_GAUNTLET: i32 = 1;
pub const WP_MACHINEGUN: i32 = 2;
pub const WP_SHOTGUN: i32 = 3;
pub const WP_GRENADE_LAUNCHER: i32 = 4;
pub const WP_ROCKET_LAUNCHER: i32 = 5;
pub const WP_LIGHTNING: i32 = 6;
pub const WP_RAILGUN: i32 = 7;
pub const WP_PLASMAGUN: i32 = 8;
pub const WP_BFG: i32 = 9;
pub const WP_GRAPPLING_HOOK: i32 = 10;
pub const WP_NAILGUN: i32 = 11;
pub const WP_PROX_LAUNCHER: i32 = 12;
pub const WP_CHAINGUN: i32 = 13;

/// Exclusive weapon bound: 14 for missionpack, 11 for base Q3.
pub fn weapon_limit(product: Product) -> i32 {
    match product {
        Product::MissionPack => 14,
        Product::BaseQ3 => 11,
    }
}

/// `q3WeaponDelay`: scout divides by 1.5, amm regen/haste by 1.3 (truncated).
pub fn weapon_delay(milliseconds: i32, persistent: i32, haste: bool) -> i32 {
    if persistent == PW_SCOUT {
        ((milliseconds as f64) / 1.5).trunc() as i32
    } else if persistent == PW_AMMOREGEN || haste {
        ((milliseconds as f64) / 1.3).trunc() as i32
    } else {
        milliseconds
    }
}

/// Whether `weapon` is a named enum value (1..=13); 0 is NONE.
pub fn is_named_weapon(weapon: i32) -> bool {
    (1..=13).contains(&weapon)
}

/// Canonicalize a requested weapon the way `finishWeaponChange` does:
/// unnamed values fall back to NONE.
pub fn canonical_weapon(requested: i32) -> i32 {
    if requested == WP_NONE || is_named_weapon(requested) {
        requested
    } else {
        WP_NONE
    }
}

/// Apply product cap and ownership bit after canonicalization.
pub fn finalize_weapon(requested: i32, product: Product, owned_weapons: i32) -> i32 {
    let mut weapon = canonical_weapon(requested);
    if weapon >= weapon_limit(product) {
        weapon = WP_NONE;
    }
    if owned_weapons & (1 << weapon) == 0 {
        weapon = WP_NONE;
    }
    weapon
}

/// Whether `beginWeaponChange` starts a drop for this request.
pub fn begins_weapon_change(
    requested: i32,
    product: Product,
    owned_weapons: i32,
    weapon_state: i32,
) -> bool {
    if requested <= WP_NONE
        || requested >= weapon_limit(product)
        || owned_weapons & (1 << requested) == 0
        || weapon_state == WEAPON_DROPPING
    {
        return false;
    }
    true
}

/// Fire interval (`addTime`) per weapon; missionpack adjusts nail/prox/chain.
pub fn firing_interval(weapon: i32, product: Product) -> i32 {
    match weapon {
        WP_LIGHTNING => 50,
        WP_SHOTGUN => 1000,
        WP_MACHINEGUN | WP_PLASMAGUN => 100,
        WP_GRENADE_LAUNCHER | WP_ROCKET_LAUNCHER => 800,
        WP_RAILGUN => 1500,
        WP_BFG => 200,
        WP_NAILGUN => {
            if product == Product::MissionPack {
                1000
            } else {
                400
            }
        }
        WP_PROX_LAUNCHER => {
            if product == Product::MissionPack {
                800
            } else {
                400
            }
        }
        WP_CHAINGUN if product == Product::MissionPack => 30,
        _ => 400,
    }
}

/// Holdable-use decision outcome for `stepQ3Holdable`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldableOutcome {
    /// Already held: consumes the step without raising a new event.
    ConsumedWhileHeld,
    /// Fresh press consumed the item; event code follows.
    UsedNow(i32),
    /// Not consumed (button released path also clears the held flag).
    NotConsumed,
}

/// Pure decision part of `stepQ3Holdable`. Caller applies the flag/item/tag
/// mutation and emits the event for `UsedNow`.
pub fn step_holdable_decision(
    pm_flags: i32,
    pressed: bool,
    holdable_tag: i32,
    health: i32,
    max_health: i32,
) -> HoldableOutcome {
    if !pressed || pm_flags & USE_ITEM_HELD != 0 {
        return HoldableOutcome::NotConsumed;
    }
    if holdable_tag == HI_MEDKIT && health >= max_health + 25 {
        // Medkit at overheal cap on initial press: early-return without consuming.
        return HoldableOutcome::ConsumedWhileHeld;
    }
    HoldableOutcome::UsedNow(EV_USE_ITEM0 + holdable_tag)
}

/// External holster slot phases (`Q3ExternalWeaponSlot` in `weapon.ts`).
/// This is the slot referenced by [`Q3SourceWeaponOptions`]; it lives
/// here because `quake-movement` cannot depend on the content crate's
/// `ExternalSlot` (which additionally carries `Idle` for the arsenal
/// adapter).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExternalWeaponSlot {
    Active,
    HolsterRequested,
    Dropping,
    Holstered,
    ResumeRequested,
}

/// `Q3SourceWeaponOptions` in `src/movement/q3/weapon.ts`: the step
/// inputs for [`run_q3_weapon_step`]. The optional external slot is a
/// shared mutable phase (callers observe mutations), `firing_delay`
/// overrides the [`weapon_delay`] scaling, and the two callbacks emit
/// entity events / torso animations.
pub struct Q3SourceWeaponOptions<'a> {
    pub msec: i32,
    pub gauntlet_hit: bool,
    pub external_slot: Option<&'a mut ExternalWeaponSlot>,
    pub firing_delay: Option<&'a dyn Fn(i32) -> i32>,
    pub event: &'a mut dyn FnMut(i32),
    pub start_torso: &'a mut dyn FnMut(i32),
}

/// `Q3SourceWeaponState` in `src/movement/q3/weapon.ts`: the
/// playerState words and ammo accessors mutated by
/// [`run_q3_weapon_step`]. `ammo_get`/`ammo_set` are the
/// `ammo.get`/`ammo.set` accessors (-1 means infinite ammo).
pub struct Q3SourceWeaponState<'a> {
    pub product: Product,
    pub pm_flags: i32,
    pub weapon: i32,
    pub weapon_state: i32,
    pub weapon_time: i32,
    pub owned_weapons: i32,
    pub health: i32,
    pub max_health: i32,
    pub spectator: bool,
    pub haste: bool,
    pub persistent_powerup_tag: i32,
    pub holdable_item: i32,
    pub holdable_tag: i32,
    pub ammo_get: &'a dyn Fn(i32) -> i32,
    pub ammo_set: &'a mut dyn FnMut(i32, i32),
}

fn begin_drop(state: &mut Q3SourceWeaponState<'_>, options: &mut Q3SourceWeaponOptions<'_>) {
    (options.event)(EV_CHANGE_WEAPON);
    state.weapon_state = WEAPON_DROPPING;
    state.weapon_time += 200;
    (options.start_torso)(TORSO_DROP);
}

fn begin_weapon_change(
    state: &mut Q3SourceWeaponState<'_>,
    options: &mut Q3SourceWeaponOptions<'_>,
    requested: i32,
) {
    if !begins_weapon_change(
        requested,
        state.product,
        state.owned_weapons,
        state.weapon_state,
    ) {
        return;
    }
    begin_drop(state, options);
}

fn finish_weapon_change(
    state: &mut Q3SourceWeaponState<'_>,
    command: &Q3Command,
    options: &mut Q3SourceWeaponOptions<'_>,
) {
    let weapon = finalize_weapon(command.weapon, state.product, state.owned_weapons);
    state.weapon = weapon;
    state.weapon_state = WEAPON_RAISING;
    state.weapon_time += 250;
    (options.start_torso)(TORSO_RAISE);
}

/// `runQ3WeaponStep` in `src/movement/q3/weapon.ts`: one weapon step.
/// Called only by the selected Q3 arsenal adapter at its movement
/// weapon stage; `options` carries the step inputs (see
/// [`Q3SourceWeaponOptions`]).
pub fn run_q3_weapon_step(
    state: &mut Q3SourceWeaponState<'_>,
    command: &Q3Command,
    mut options: Q3SourceWeaponOptions<'_>,
) {
    if state.pm_flags & RESPAWNED != 0 || state.spectator {
        return;
    }
    if state.health <= 0 {
        state.weapon = WP_NONE;
        return;
    }
    let pressed = command.buttons & BTN_USE_HOLDABLE != 0;
    match step_holdable_decision(
        state.pm_flags,
        pressed,
        state.holdable_tag,
        state.health,
        state.max_health,
    ) {
        HoldableOutcome::UsedNow(code) => {
            state.pm_flags |= USE_ITEM_HELD;
            (options.event)(code);
            state.holdable_item = 0;
            state.holdable_tag = 0;
            return;
        }
        HoldableOutcome::ConsumedWhileHeld => return,
        HoldableOutcome::NotConsumed => {
            if !pressed {
                state.pm_flags &= !USE_ITEM_HELD;
            }
            // An already-held button permits normal primary processing.
        }
    }
    if state.weapon_time > 0 {
        state.weapon_time -= options.msec;
    }
    if options.external_slot.as_deref().copied() == Some(ExternalWeaponSlot::Holstered) {
        return;
    }
    if options.external_slot.as_deref().copied() == Some(ExternalWeaponSlot::Dropping) {
        if state.weapon_time <= 0 {
            if let Some(slot) = options.external_slot.as_deref_mut() {
                *slot = ExternalWeaponSlot::Holstered;
            }
        }
        return;
    }
    if options.external_slot.as_deref().copied() == Some(ExternalWeaponSlot::ResumeRequested) {
        if state.weapon_time > 0 {
            return;
        }
        finish_weapon_change(state, command, &mut options);
        if let Some(slot) = options.external_slot.as_deref_mut() {
            *slot = ExternalWeaponSlot::Active;
        }
        return;
    }
    if options.external_slot.as_deref().copied() == Some(ExternalWeaponSlot::HolsterRequested)
        && state.weapon_time <= 0
        && (state.weapon_state == WEAPON_READY || state.weapon_state == WEAPON_FIRING)
    {
        let requested = command.weapon;
        let native_switch = requested != state.weapon
            && requested > WP_NONE
            && requested < weapon_limit(state.product)
            && state.owned_weapons & (1 << requested) != 0;
        if !native_switch {
            begin_drop(state, &mut options);
            if let Some(slot) = options.external_slot.as_deref_mut() {
                *slot = ExternalWeaponSlot::Dropping;
            }
            return;
        }
    }
    if (state.weapon_time <= 0 || state.weapon_state != WEAPON_FIRING)
        && state.weapon != command.weapon
    {
        let requested = command.weapon;
        begin_weapon_change(state, &mut options, requested);
    }
    if state.weapon_time > 0 {
        return;
    }
    if state.weapon_state == WEAPON_DROPPING {
        finish_weapon_change(state, command, &mut options);
        return;
    }
    if state.weapon_state == WEAPON_RAISING {
        state.weapon_state = WEAPON_READY;
        (options.start_torso)(if state.weapon == WP_GAUNTLET {
            TORSO_STAND2
        } else {
            TORSO_STAND
        });
        return;
    }
    if command.buttons & BTN_ATTACK == 0 || (state.weapon == WP_GAUNTLET && !options.gauntlet_hit) {
        state.weapon_time = 0;
        state.weapon_state = WEAPON_READY;
        return;
    }
    (options.start_torso)(if state.weapon == WP_GAUNTLET {
        TORSO_ATTACK2
    } else {
        TORSO_ATTACK
    });
    state.weapon_state = WEAPON_FIRING;
    let ammo = (state.ammo_get)(state.weapon);
    if ammo == 0 {
        (options.event)(EV_NOAMMO);
        state.weapon_time += 500;
        return;
    }
    if ammo != -1 {
        let weapon = state.weapon;
        (state.ammo_set)(weapon, ammo - 1);
    }
    (options.event)(EV_FIRE_WEAPON);
    let add_time = firing_interval(state.weapon, state.product);
    let delay = match options.firing_delay {
        Some(delay) => delay(add_time),
        None => {
            let persistent = match state.product {
                Product::MissionPack => state.persistent_powerup_tag,
                Product::BaseQ3 => 0,
            };
            weapon_delay(add_time, persistent, state.haste)
        }
    };
    state.weapon_time += delay;
}

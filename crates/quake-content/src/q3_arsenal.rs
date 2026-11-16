// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 arsenal kernels. Pure core of `src/content/q3/foundation/arsenal.ts`:
//! the weapon item table and request state transitions.

use quake_contracts::gameplay::InventoryEntry;
use quake_contracts::movement::{ArsenalState, WeaponState};

/// Weapon numbers (WP_*).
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

/// Weapon item: (weapon, item, ammo).
pub const WEAPON_ITEMS: [(i32, &str, Option<&str>); 13] = [
    (WP_GAUNTLET, "q3:weapon/gauntlet", None),
    (
        WP_MACHINEGUN,
        "q3:weapon/machinegun",
        Some("q3:ammo/machinegun"),
    ),
    (WP_SHOTGUN, "q3:weapon/shotgun", Some("q3:ammo/shotgun")),
    (
        WP_GRENADE_LAUNCHER,
        "q3:weapon/grenadelauncher",
        Some("q3:ammo/grenadelauncher"),
    ),
    (
        WP_ROCKET_LAUNCHER,
        "q3:weapon/rocketlauncher",
        Some("q3:ammo/rocketlauncher"),
    ),
    (
        WP_LIGHTNING,
        "q3:weapon/lightning",
        Some("q3:ammo/lightning"),
    ),
    (WP_RAILGUN, "q3:weapon/railgun", Some("q3:ammo/railgun")),
    (
        WP_PLASMAGUN,
        "q3:weapon/plasmagun",
        Some("q3:ammo/plasmagun"),
    ),
    (WP_BFG, "q3:weapon/bfg", Some("q3:ammo/bfg")),
    (WP_GRAPPLING_HOOK, "q3:weapon/grapple", None),
    (WP_NAILGUN, "q3:weapon/nailgun", Some("q3:ammo/nailgun")),
    (
        WP_PROX_LAUNCHER,
        "q3:weapon/proxlauncher",
        Some("q3:ammo/proxlauncher"),
    ),
    (WP_CHAINGUN, "q3:weapon/chaingun", Some("q3:ammo/chaingun")),
];

/// Weapon item lookup.
pub fn weapon_item(weapon: i32) -> Option<(&'static str, Option<&'static str>)> {
    WEAPON_ITEMS
        .iter()
        .find(|(number, _, _)| *number == weapon)
        .map(|(_, item, ammo)| (*item, *ammo))
}

/// Projectile role for a weapon code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectileRole {
    Grenade,
    Rocket,
    Plasma,
    Energy,
    Grapple,
    Nail,
}

/// `q3ProjectileBehavior`: item and role for a weapon code.
pub fn projectile_behavior(weapon: i32) -> Result<(&'static str, ProjectileRole), String> {
    let (item, _) = weapon_item(weapon)
        .ok_or_else(|| format!("Unknown Q3 projectile weapon {weapon}"))?;
    let role = match weapon {
        WP_GRENADE_LAUNCHER | WP_PROX_LAUNCHER => ProjectileRole::Grenade,
        WP_ROCKET_LAUNCHER => ProjectileRole::Rocket,
        WP_PLASMAGUN => ProjectileRole::Plasma,
        WP_BFG => ProjectileRole::Energy,
        WP_GRAPPLING_HOOK => ProjectileRole::Grapple,
        WP_NAILGUN => ProjectileRole::Nail,
        _ => return Err(format!("Q3 weapon {weapon} does not launch a projectile")),
    };
    Ok((item, role))
}

/// Weapon belongs to the product: missionpack has all 13, baseq3 <= 10.
pub fn weapon_in_product(weapon: i32, missionpack: bool) -> bool {
    WEAPON_ITEMS.iter().any(|(number, _, _)| *number == weapon)
        && (missionpack || weapon <= WP_GRAPPLING_HOOK)
}

/// External weapon slot states.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ExternalSlot {
    Idle,
    Active,
    HolsterRequested,
    Dropping,
    Holstered,
    ResumeRequested,
}

/// Holster request transition.
pub fn holster_request(slot: ExternalSlot) -> ExternalSlot {
    match slot {
        ExternalSlot::ResumeRequested => ExternalSlot::Holstered,
        ExternalSlot::Active => ExternalSlot::HolsterRequested,
        other => other,
    }
}

/// Resume request transition; holstered -> resume-requested only.
pub fn resume_request(slot: ExternalSlot) -> Option<ExternalSlot> {
    match slot {
        ExternalSlot::Active | ExternalSlot::ResumeRequested => Some(slot),
        ExternalSlot::Holstered => Some(ExternalSlot::ResumeRequested),
        _ => None,
    }
}

/// `Q3ArsenalRuntimeState` in `src/content/q3/foundation/arsenal.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ArsenalRuntimeState {
    pub missionpack: bool,
    pub max_health: i32,
    pub spectator: bool,
    pub persistent_powerup_tag: i32,
    pub holdable_item: i32,
    pub holdable_tag: i32,
    pub respawned: bool,
    pub use_item_held: bool,
    pub event_sequence: i64,
    pub fractional_milliseconds: f64,
    pub external_slot: ExternalSlot,
    pub requested_weapon: Option<i32>,
}

/// `q3RequestWeapon`: set the requested weapon when it belongs to the
/// product (missionpack has all 13, baseq3 <= 10).
pub fn q3_request_weapon(runtime: &mut Q3ArsenalRuntimeState, weapon: i32) -> Result<(), String> {
    if !weapon_in_product(weapon, runtime.missionpack) {
        return Err("Requested weapon does not belong to the Q3 product".to_string());
    }
    runtime.requested_weapon = Some(weapon);
    Ok(())
}

/// Spawn arsenal max health default.
pub const SPAWN_MAX_HEALTH: i32 = 100;

/// `WeaponState.WEAPON_READY`.
pub const WEAPON_STATE_READY: i32 = 0;

/// `q3SpawnLoadout` in `content/q3/foundation/arsenal.ts`: spawn arsenal
/// for the product (`baseq3` skips nailgun and later), with machinegun
/// ammo reduced under team deathmatch.
pub fn q3_spawn_loadout(provider: String, missionpack: bool, team_deathmatch: bool) -> ArsenalState {
    let mut ammo = Vec::new();
    for (weapon, item, item_ammo) in WEAPON_ITEMS {
        if !missionpack && weapon >= WP_NAILGUN {
            continue;
        }
        let owned = weapon == WP_GAUNTLET || weapon == WP_MACHINEGUN;
        ammo.push(InventoryEntry {
            item: item.to_string(),
            count: if owned { 1 } else { 0 },
            capacity: 1,
            count_policy: None,
        });
        if let Some(ammo_item) = item_ammo {
            let ammo_count = if weapon == WP_MACHINEGUN {
                if team_deathmatch { 50 } else { 100 }
            } else {
                0
            };
            ammo.push(InventoryEntry {
                item: ammo_item.to_string(),
                count: ammo_count,
                capacity: 200,
                count_policy: None,
            });
        }
    }
    ArsenalState {
        provider,
        active_weapon: Some("q3:weapon/machinegun".to_string()),
        state: WeaponState::Q3 {
            source_weapon: WP_MACHINEGUN,
            state: WEAPON_STATE_READY,
            time_milliseconds: 0,
        },
        ammo,
    }
}

// ---------------------------------------------------------------------------
// `stepQ3Arsenal` adapter + the `PM_Weapon` stepping machine.
// Port of `src/content/q3/foundation/arsenal.ts` (`stepQ3Arsenal`,
// `q3SpawnArsenalRuntime`, `q3SpawnAnimation`) over
// `src/movement/q3/weapon.ts` (`runQ3WeaponStep`) and
// `src/movement/q3/animation.ts` (`runQ3TorsoOperation`). The pure
// kernels (`weapon_delay`, `finalize_weapon`, `firing_interval`,
// `step_holdable_decision`, `run_q3_torso_operation`) live in
// `quake-movement`; the stateful machine below mirrors the TS
// `WeaponStep` class with its effect-logging setters.
// ---------------------------------------------------------------------------

use quake_contracts::movement::{
    ActorAnimationState, AnimationState, MovementContinuation, MovementEffect,
    PredictableMovementEvent, WeaponStepInput,
};
use quake_movement::q3_animation::{run_q3_torso_operation, Q3AnimationContext, Q3AnimationEffect};
use quake_movement::q3_weapon::{
    finalize_weapon, firing_interval, step_holdable_decision, weapon_delay, HoldableOutcome,
    Product as Q3WeaponProduct,
};

/// `WeaponState.WEAPON_RAISING`.
pub const WEAPON_STATE_RAISING: i32 = 1;
/// `WeaponState.WEAPON_DROPPING`.
pub const WEAPON_STATE_DROPPING: i32 = 2;
/// `WeaponState.WEAPON_FIRING`.
pub const WEAPON_STATE_FIRING: i32 = 3;
/// `MoveFlags.RESPAWNED`.
pub const MOVE_RESPAWNED: i32 = 512;
/// `MoveFlags.USE_ITEM_HELD`.
pub const MOVE_USE_ITEM_HELD: i32 = 1024;
/// `CommandButtons.ATTACK`.
pub const COMMAND_ATTACK: i32 = 1;
/// `CommandButtons.USE_HOLDABLE`.
pub const COMMAND_USE_HOLDABLE: i32 = 4;
/// Entity events used by the weapon step.
pub const EV_NOAMMO: i32 = 21;
pub const EV_CHANGE_WEAPON: i32 = 22;
pub const EV_FIRE_WEAPON: i32 = 23;
/// Torso animations used by the weapon step.
pub const TORSO_ATTACK: i32 = 7;
pub const TORSO_ATTACK2: i32 = 8;
pub const TORSO_DROP: i32 = 9;
pub const TORSO_RAISE: i32 = 10;
pub const TORSO_STAND: i32 = 11;
pub const TORSO_STAND2: i32 = 12;
/// Spawn legs animation.
pub const LEGS_IDLE: i32 = 22;

/// `Q3ArsenalControls` in `src/content/q3/foundation/arsenal.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3ArsenalControls {
    pub attack: bool,
    pub use_holdable: bool,
    pub requested_weapon: i32,
}

/// `Q3ArsenalStep` in `src/content/q3/foundation/arsenal.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ArsenalStep {
    pub continuation: Option<MovementContinuation>,
    pub arsenal: ArsenalState,
    pub animation: ActorAnimationState,
    pub effects: Vec<MovementEffect>,
    pub torso_animations: Vec<i32>,
    pub runtime: Q3ArsenalRuntimeState,
}

/// `q3SpawnArsenalRuntime` in `src/content/q3/foundation/arsenal.ts`.
pub fn q3_spawn_arsenal_runtime(
    missionpack: bool,
    max_health: i32,
    event_sequence: i64,
) -> Q3ArsenalRuntimeState {
    Q3ArsenalRuntimeState {
        missionpack,
        max_health,
        spectator: false,
        persistent_powerup_tag: 0,
        holdable_item: 0,
        holdable_tag: 0,
        respawned: true,
        use_item_held: false,
        event_sequence,
        fractional_milliseconds: 0.0,
        external_slot: ExternalSlot::Active,
        requested_weapon: None,
    }
}

/// `q3SpawnAnimation` in `src/content/q3/foundation/arsenal.ts`.
pub fn q3_spawn_animation() -> AnimationState {
    AnimationState::Q3 {
        legs: LEGS_IDLE,
        torso: TORSO_STAND,
        legs_timer_milliseconds: 0,
        torso_timer_milliseconds: 0,
    }
}

/// `WeaponStep` stateful machine (the `runQ3WeaponStep` action).
struct WeaponStep<'a> {
    missionpack: bool,
    pm_flags: i32,
    weapon: i32,
    weapon_state: i32,
    weapon_time: i32,
    owned_weapons: i32,
    health: i32,
    max_health: i32,
    spectator: bool,
    haste: bool,
    persistent_powerup_tag: i32,
    holdable_item: i32,
    holdable_tag: i32,
    entries: &'a mut Vec<InventoryEntry>,
    msec: i32,
    gauntlet_hit: bool,
    external_slot: ExternalSlot,
    buttons: i32,
    command_weapon: i32,
    provider: String,
    effects: Vec<MovementEffect>,
    torso_animations: Vec<i32>,
    event_sequence: i64,
    animation: ActorAnimationState,
    firing_delay: Option<&'a dyn Fn(i32) -> i32>,
}

impl<'a> WeaponStep<'a> {
    fn snapshot(&self) -> WeaponState {
        WeaponState::Q3 {
            source_weapon: self.weapon,
            state: self.weapon_state,
            time_milliseconds: self.weapon_time,
        }
    }

    fn changed(&mut self, before: &WeaponState) {
        let after = self.snapshot();
        if before != &after {
            self.effects.push(MovementEffect::Weapon {
                provider: self.provider.clone(),
                before: before.clone(),
                after,
            });
        }
    }

    fn set_weapon(&mut self, value: i32) {
        let before = self.snapshot();
        let previous = self.weapon;
        self.weapon = value;
        self.changed(&before);
        if previous != value {
            self.effects.push(MovementEffect::WeaponSelection {
                provider: self.provider.clone(),
                before: weapon_item(previous)
                    .map(|(item, _)| item.to_string()),
                after: weapon_item(value).map(|(item, _)| item.to_string()),
            });
        }
    }

    fn set_weapon_state(&mut self, value: i32) {
        let before = self.snapshot();
        self.weapon_state = value;
        self.changed(&before);
    }

    fn set_weapon_time(&mut self, value: i32) {
        let before = self.snapshot();
        self.weapon_time = value;
        self.changed(&before);
    }

    fn ammo_count(&self, ammo_item: &str) -> i32 {
        self.entries
            .iter()
            .find(|entry| entry.item == ammo_item)
            .map(|entry| entry.count)
            .unwrap_or(0)
    }

    fn ammo_get(&self, weapon: i32) -> i32 {
        match weapon_item(weapon) {
            None => 0,
            Some((_, None)) => -1,
            Some((_, Some(ammo_item))) => self.ammo_count(ammo_item),
        }
    }

    fn ammo_set(&mut self, weapon: i32, count: i32) -> Result<(), String> {
        let (_, ammo_item) = weapon_item(weapon)
            .ok_or_else(|| format!("Q3 weapon has no consumable ammo slot: {weapon}"))?;
        let ammo_item = ammo_item
            .ok_or_else(|| format!("Q3 weapon has no consumable ammo slot: {weapon}"))?;
        let before = self.ammo_count(ammo_item);
        let entry = self
            .entries
            .iter_mut()
            .find(|entry| entry.item == ammo_item)
            .ok_or_else(|| format!("Missing Q3 ammo inventory entry: {ammo_item}"))?;
        entry.count = count;
        self.effects.push(MovementEffect::Ammo {
            item: ammo_item.to_string(),
            before,
            after: count,
        });
        Ok(())
    }

    fn event(&mut self, event: i32) {
        let sequence = self.event_sequence as u32;
        self.event_sequence += 1;
        self.effects.push(MovementEffect::Event(PredictableMovementEvent {
            provider: self.provider.clone(),
            sequence,
            event,
            parameter: 0,
        }));
    }

    fn start_torso(&mut self, torso: i32) {
        self.torso_animations.push(torso);
        // A foreign character consumes these semantic source requests
        // through its own pose adapter.
        let before_state = match &self.animation.state {
            AnimationState::Q3 { .. } => self.animation.state.clone(),
            _ => return,
        };
        if self.health <= 0 {
            return;
        }
        let context = Q3AnimationContext {
            animation: self.animation.clone(),
            dead: false,
            elapsed_milliseconds: self.msec as i64,
            buttons: 0,
            missionpack: self.missionpack,
            event_sequence: self.event_sequence as u32,
        };
        let Ok(result) = run_q3_torso_operation(torso, &context, false) else {
            return;
        };
        let after_state = AnimationState::Q3 {
            legs: result.legs,
            torso: result.torso,
            legs_timer_milliseconds: result.legs_timer_ms,
            torso_timer_milliseconds: result.torso_timer_ms,
        };
        for kind in result.kinds {
            match kind {
                Q3AnimationEffect::AnimationChanged => self.effects.push(MovementEffect::Animation {
                    provider: self.provider.clone(),
                    before: before_state.clone(),
                    after: after_state.clone(),
                }),
                Q3AnimationEffect::Event { event } => {
                    let sequence = self.event_sequence as u32;
                    self.effects.push(MovementEffect::Event(PredictableMovementEvent {
                        provider: self.provider.clone(),
                        sequence,
                        event,
                        parameter: 0,
                    }));
                }
            }
        }
        self.animation.state = after_state;
    }

    fn begin_drop(&mut self) {
        self.event(EV_CHANGE_WEAPON);
        self.set_weapon_state(WEAPON_STATE_DROPPING);
        let time = self.weapon_time;
        self.set_weapon_time(time + 200);
        self.start_torso(TORSO_DROP);
    }

    fn begin_weapon_change(&mut self, weapon: i32) {
        let limit = if self.missionpack { 14 } else { 11 };
        if weapon <= 0
            || weapon >= limit
            || self.owned_weapons & (1 << weapon) == 0
            || self.weapon_state == WEAPON_STATE_DROPPING
        {
            return;
        }
        self.begin_drop();
    }

    fn finish_weapon_change(&mut self) {
        let product = if self.missionpack {
            Q3WeaponProduct::MissionPack
        } else {
            Q3WeaponProduct::BaseQ3
        };
        let weapon = finalize_weapon(self.command_weapon, product, self.owned_weapons);
        self.set_weapon(weapon);
        self.set_weapon_state(WEAPON_STATE_RAISING);
        let time = self.weapon_time;
        self.set_weapon_time(time + 250);
        self.start_torso(TORSO_RAISE);
    }

    fn limit(&self) -> i32 {
        if self.missionpack { 14 } else { 11 }
    }

    fn run(&mut self) -> Result<(), String> {
        if self.pm_flags & MOVE_RESPAWNED != 0 || self.spectator {
            return Ok(());
        }
        if self.health <= 0 {
            self.set_weapon(0);
            return Ok(());
        }
        let pressed = self.buttons & COMMAND_USE_HOLDABLE != 0;
        match step_holdable_decision(
            self.pm_flags,
            pressed,
            self.holdable_tag,
            self.health,
            self.max_health,
        ) {
            HoldableOutcome::UsedNow(code) => {
                self.pm_flags |= MOVE_USE_ITEM_HELD;
                self.event(code);
                self.holdable_item = 0;
                self.holdable_tag = 0;
                return Ok(());
            }
            HoldableOutcome::ConsumedWhileHeld => return Ok(()),
            HoldableOutcome::NotConsumed => {
                if !pressed {
                    self.pm_flags &= !MOVE_USE_ITEM_HELD;
                }
                // An already-held button permits normal primary processing.
            }
        }
        if self.weapon_time > 0 {
            let time = self.weapon_time;
            let spent = time.wrapping_sub(self.msec);
            self.set_weapon_time(spent);
        }
        match self.external_slot {
            ExternalSlot::Holstered => return Ok(()),
            ExternalSlot::Dropping => {
                if self.weapon_time <= 0 {
                    self.external_slot = ExternalSlot::Holstered;
                }
                return Ok(());
            }
            ExternalSlot::ResumeRequested => {
                if self.weapon_time > 0 {
                    return Ok(());
                }
                self.finish_weapon_change();
                self.external_slot = ExternalSlot::Active;
                return Ok(());
            }
            _ => {}
        }
        if self.external_slot == ExternalSlot::HolsterRequested
            && self.weapon_time <= 0
            && (self.weapon_state == WEAPON_STATE_READY
                || self.weapon_state == WEAPON_STATE_FIRING)
        {
            let requested = self.command_weapon;
            let native_switch = requested != self.weapon
                && requested > 0
                && requested < self.limit()
                && self.owned_weapons & (1 << requested) != 0;
            if !native_switch {
                self.begin_drop();
                self.external_slot = ExternalSlot::Dropping;
                return Ok(());
            }
        }
        if self.weapon_time <= 0 || self.weapon_state != WEAPON_STATE_FIRING {
            if self.weapon != self.command_weapon {
                let command_weapon = self.command_weapon;
                self.begin_weapon_change(command_weapon);
            }
        }
        if self.weapon_time > 0 {
            return Ok(());
        }
        if self.weapon_state == WEAPON_STATE_DROPPING {
            self.finish_weapon_change();
            return Ok(());
        }
        if self.weapon_state == WEAPON_STATE_RAISING {
            self.set_weapon_state(WEAPON_STATE_READY);
            let torso = if self.weapon == WP_GAUNTLET { TORSO_STAND2 } else { TORSO_STAND };
            self.start_torso(torso);
            return Ok(());
        }
        if self.buttons & COMMAND_ATTACK == 0
            || (self.weapon == WP_GAUNTLET && !self.gauntlet_hit)
        {
            self.set_weapon_time(0);
            self.set_weapon_state(WEAPON_STATE_READY);
            return Ok(());
        }
        let torso = if self.weapon == WP_GAUNTLET { TORSO_ATTACK2 } else { TORSO_ATTACK };
        self.start_torso(torso);
        self.set_weapon_state(WEAPON_STATE_FIRING);
        let ammo = self.ammo_get(self.weapon);
        if ammo == 0 {
            self.event(EV_NOAMMO);
            let time = self.weapon_time;
            self.set_weapon_time(time + 500);
            return Ok(());
        }
        if ammo != -1 {
            let weapon = self.weapon;
            self.ammo_set(weapon, ammo - 1)?;
        }
        self.event(EV_FIRE_WEAPON);
        let add_time = firing_interval(
            self.weapon,
            if self.missionpack {
                Q3WeaponProduct::MissionPack
            } else {
                Q3WeaponProduct::BaseQ3
            },
        );
        let delay = match self.firing_delay {
            Some(delay) => delay(add_time),
            None => {
                let persistent = if self.missionpack { self.persistent_powerup_tag } else { 0 };
                weapon_delay(add_time, persistent, self.haste)
            }
        };
        let time = self.weapon_time;
        self.set_weapon_time(time + delay);
        Ok(())
    }
}

/// `stepQ3Arsenal` in `src/content/q3/foundation/arsenal.ts`. The
/// selected input adapter supplies Q3 actions; foreign button words are
/// never reinterpreted.
pub fn step_q3_arsenal(
    input: &WeaponStepInput,
    runtime: &Q3ArsenalRuntimeState,
    controls: &Q3ArsenalControls,
    firing_delay: Option<&dyn Fn(i32) -> i32>,
) -> Result<Q3ArsenalStep, String> {
    let (current_weapon, current_state, current_time) = match input.arsenal.state {
        WeaponState::Q3 {
            source_weapon,
            state,
            time_milliseconds,
        } => (source_weapon, state, time_milliseconds),
        _ => return Err("Q3 arsenal adapter requires Q3 weapon state".to_string()),
    };
    let elapsed_ms = input.frame.elapsed.to_milliseconds();
    let clock = elapsed_ms + runtime.fractional_milliseconds;
    let msec = clock.trunc();
    if !clock.is_finite() || msec < 0.0 {
        return Err("Q3 weapon step clock must be finite and nonnegative".to_string());
    }
    let msec = msec as i32;
    let mut entries = input.arsenal.ammo.clone();
    let mut owned_weapons = 0;
    for (weapon, item, _) in WEAPON_ITEMS {
        let count = entries
            .iter()
            .find(|entry| entry.item == item)
            .map(|entry| entry.count)
            .unwrap_or(0);
        if count > 0 {
            owned_weapons |= 1 << weapon;
        }
    }
    let mut pm_flags = (if runtime.respawned { MOVE_RESPAWNED } else { 0 })
        | (if runtime.use_item_held { MOVE_USE_ITEM_HELD } else { 0 });
    // PMF_RESPAWNED clears when both source actions are released, even
    // under foreign movement.
    if input.environment.health > 0 && !controls.attack && !controls.use_holdable {
        pm_flags &= !MOVE_RESPAWNED;
    }
    let mut step = WeaponStep {
        missionpack: runtime.missionpack,
        pm_flags,
        weapon: current_weapon,
        weapon_state: current_state,
        weapon_time: current_time,
        owned_weapons,
        health: input.environment.health,
        max_health: runtime.max_health,
        spectator: runtime.spectator,
        haste: input.environment.haste,
        persistent_powerup_tag: runtime.persistent_powerup_tag,
        holdable_item: runtime.holdable_item,
        holdable_tag: runtime.holdable_tag,
        entries: &mut entries,
        msec,
        gauntlet_hit: input.gauntlet_hit,
        external_slot: runtime.external_slot,
        buttons: (if controls.attack { COMMAND_ATTACK } else { 0 })
            | (if controls.use_holdable {
                COMMAND_USE_HOLDABLE
            } else {
                0
            }),
        command_weapon: runtime.requested_weapon.unwrap_or(controls.requested_weapon),
        provider: input.arsenal.provider.clone(),
        effects: Vec::new(),
        torso_animations: Vec::new(),
        event_sequence: runtime.event_sequence,
        animation: input.animation.clone(),
        firing_delay,
    };
    let result = step.run();
    let effects = std::mem::take(&mut step.effects);
    let torso_animations = std::mem::take(&mut step.torso_animations);
    let animation = step.animation.clone();
    let weapon = step.snapshot();
    let final_weapon = step.weapon;
    let holdable_item = step.holdable_item;
    let holdable_tag = step.holdable_tag;
    let respawned = step.pm_flags & MOVE_RESPAWNED != 0;
    let use_item_held = step.pm_flags & MOVE_USE_ITEM_HELD != 0;
    let event_sequence = step.event_sequence;
    let external_slot = step.external_slot;
    result?;
    let active_weapon = weapon_item(final_weapon)
        .map(|(item, _)| item.to_string());
    Ok(Q3ArsenalStep {
        continuation: None,
        arsenal: ArsenalState {
            provider: input.arsenal.provider.clone(),
            active_weapon,
            state: weapon,
            ammo: entries,
        },
        animation,
        effects,
        torso_animations,
        runtime: Q3ArsenalRuntimeState {
            holdable_item,
            holdable_tag,
            respawned,
            use_item_held,
            fractional_milliseconds: clock - msec as f64,
            event_sequence,
            external_slot,
            requested_weapon: if runtime.requested_weapon == Some(final_weapon) {
                None
            } else {
                runtime.requested_weapon
            },
            ..runtime.clone()
        },
    })
}

#[cfg(test)]
mod q3_arsenal_tests {
    use super::*;

    #[test]
    fn items() {
        assert_eq!(WEAPON_ITEMS.len(), 13);
        assert_eq!(weapon_item(WP_GAUNTLET), Some(("q3:weapon/gauntlet", None)));
        assert_eq!(
            weapon_item(WP_BFG),
            Some(("q3:weapon/bfg", Some("q3:ammo/bfg")))
        );
        assert_eq!(
            weapon_item(WP_CHAINGUN),
            Some(("q3:weapon/chaingun", Some("q3:ammo/chaingun")))
        );
        assert_eq!(weapon_item(0), None);
        assert_eq!(weapon_item(99), None);
        assert!(weapon_in_product(WP_NAILGUN, true));
        assert!(!weapon_in_product(WP_NAILGUN, false));
        assert!(weapon_in_product(WP_GRAPPLING_HOOK, false));
        assert!(!weapon_in_product(0, true));
    }

    #[test]
    fn slots() {
        assert_eq!(
            holster_request(ExternalSlot::Active),
            ExternalSlot::HolsterRequested
        );
        assert_eq!(
            holster_request(ExternalSlot::ResumeRequested),
            ExternalSlot::Holstered
        );
        assert_eq!(holster_request(ExternalSlot::Idle), ExternalSlot::Idle);
        assert_eq!(
            resume_request(ExternalSlot::Holstered),
            Some(ExternalSlot::ResumeRequested)
        );
        assert_eq!(
            resume_request(ExternalSlot::Active),
            Some(ExternalSlot::Active)
        );
        assert_eq!(resume_request(ExternalSlot::Idle), None);
        assert_eq!(SPAWN_MAX_HEALTH, 100);
    }

    #[test]
    fn projectile_behaviors() {
        assert_eq!(
            projectile_behavior(WP_GRENADE_LAUNCHER),
            Ok(("q3:weapon/grenadelauncher", ProjectileRole::Grenade))
        );
        assert_eq!(
            projectile_behavior(WP_PROX_LAUNCHER),
            Ok(("q3:weapon/proxlauncher", ProjectileRole::Grenade))
        );
        assert_eq!(
            projectile_behavior(WP_ROCKET_LAUNCHER),
            Ok(("q3:weapon/rocketlauncher", ProjectileRole::Rocket))
        );
        assert_eq!(
            projectile_behavior(WP_PLASMAGUN),
            Ok(("q3:weapon/plasmagun", ProjectileRole::Plasma))
        );
        assert_eq!(
            projectile_behavior(WP_BFG),
            Ok(("q3:weapon/bfg", ProjectileRole::Energy))
        );
        assert_eq!(
            projectile_behavior(WP_GRAPPLING_HOOK),
            Ok(("q3:weapon/grapple", ProjectileRole::Grapple))
        );
        assert_eq!(
            projectile_behavior(WP_NAILGUN),
            Ok(("q3:weapon/nailgun", ProjectileRole::Nail))
        );
        assert!(projectile_behavior(WP_GAUNTLET).is_err());
        assert!(projectile_behavior(99).is_err());
    }

    #[test]
    fn spawn_loadouts() {
        let base = q3_spawn_loadout("p".to_string(), false, false);
        assert_eq!(base.active_weapon.as_deref(), Some("q3:weapon/machinegun"));
        let WeaponState::Q3 { source_weapon, .. } = base.state else { panic!() };
        assert_eq!(source_weapon, WP_MACHINEGUN);
        assert!(!base.ammo.iter().any(|entry| entry.item == "q3:weapon/nailgun"));
        let machinegun_ammo = base
            .ammo
            .iter()
            .find(|entry| entry.item == "q3:ammo/machinegun")
            .unwrap();
        assert_eq!(machinegun_ammo.count, 100);
        let team = q3_spawn_loadout("p".to_string(), false, true);
        let team_ammo = team
            .ammo
            .iter()
            .find(|entry| entry.item == "q3:ammo/machinegun")
            .unwrap();
        assert_eq!(team_ammo.count, 50);
        let pack = q3_spawn_loadout("p".to_string(), true, false);
        assert!(pack.ammo.iter().any(|entry| entry.item == "q3:weapon/nailgun"));
    }

    #[test]
    fn request_weapon() {
        let mut runtime = Q3ArsenalRuntimeState {
            missionpack: false,
            max_health: 100,
            spectator: false,
            persistent_powerup_tag: 0,
            holdable_item: 0,
            holdable_tag: 0,
            respawned: false,
            use_item_held: false,
            event_sequence: 0,
            fractional_milliseconds: 0.0,
            external_slot: ExternalSlot::Idle,
            requested_weapon: None,
        };
        assert!(q3_request_weapon(&mut runtime, WP_RAILGUN).is_ok());
        assert_eq!(runtime.requested_weapon, Some(WP_RAILGUN));
        assert!(q3_request_weapon(&mut runtime, WP_NAILGUN).is_err());
        runtime.missionpack = true;
        assert!(q3_request_weapon(&mut runtime, WP_NAILGUN).is_ok());
    }
}

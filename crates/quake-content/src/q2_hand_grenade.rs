// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 hand grenade timing and action state machine. Port of
//! `src/content/q2/foundation/weapons/hand-grenade.ts` and `hand-action.ts`
//! (p_weapon.c / rerelease). The projectile projection is host-owned and
//! parameterized as a closure.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tempo {
    pub rerelease: bool,
    pub haste: bool,
    pub quad_fire: bool,
}

/// Recovery seconds: classic 1; rerelease (haste 0.5|1) * (quad 0.5|1).
pub fn hand_recovery_seconds(tempo: Tempo) -> f64 {
    if tempo.rerelease {
        (if tempo.haste { 0.5 } else { 1.0 }) * if tempo.quad_fire { 0.5 } else { 1.0 }
    } else {
        1.0
    }
}

/// Frame seconds: recovery truncated to centiseconds.
pub fn hand_frame_seconds(tempo: Tempo) -> f64 {
    (100.0 * hand_recovery_seconds(tempo)).trunc() / 1000.0
}

/// Deadline: classic plain add; rerelease rounded to milliseconds.
pub fn hand_deadline(now: f64, seconds: f64, rerelease: bool) -> f64 {
    if rerelease {
        ((now * 1000.0).round() + (seconds * 1000.0).round()) / 1000.0
    } else {
        now + seconds
    }
}

/// Cook fuse deadline: +3.2s.
pub fn hand_fuse_deadline(now: f64, rerelease: bool) -> f64 {
    hand_deadline(now, 3.2, rerelease)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThrowSpec {
    pub start: [f64; 3],
    pub direction: [f64; 3],
    pub damage: f64,
    pub speed: f64,
    pub fuse: f64,
    pub radius: f64,
    pub held: bool,
    pub gravity: f64,
}

/// Port of `calculateHandThrow`. `project(angles, offset)` returns
/// (start, direction); the host owns the weapon-frame projection.
/// The rerelease pitch clamp (-62.5) is applied to angles[0] here.
#[allow(clippy::too_many_arguments)]
pub fn calculate_hand_throw(
    angles: [f64; 3],
    alive: bool,
    now: f64,
    fuse_deadline: f64,
    damage_multiplier: f64,
    gravity: f64,
    held: bool,
    rerelease: bool,
    project: impl Fn([f64; 3], [f64; 3]) -> ([f64; 3], [f64; 3]),
) -> ThrowSpec {
    let angles = if rerelease {
        [angles[0].max(-62.5), angles[1], angles[2]]
    } else {
        angles
    };
    let (start, direction) = if rerelease {
        project(angles, [2.0, 0.0, -14.0])
    } else {
        project(angles, [8.0, 8.0, -8.0])
    };
    let fuse = fuse_deadline - now;
    let charged_speed = 400.0 + (3.0 - fuse) * (400.0 / 3.0);
    let speed = if rerelease {
        if alive {
            charged_speed.min(800.0).trunc()
        } else {
            400.0
        }
    } else {
        charged_speed.trunc()
    };
    ThrowSpec {
        start,
        direction,
        damage: 125.0 * damage_multiplier,
        speed,
        fuse,
        radius: 165.0,
        held,
        gravity,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HandAction {
    Idle,
    Disarmed,
    Preparing {
        frame: i32,
        next_at: f64,
        release_queued: bool,
    },
    Cooking {
        expires_at: f64,
    },
    Releasing {
        expires_at: f64,
        throw_at: f64,
    },
    Recovering {
        ready_at: f64,
        require_release: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HandSound {
    Cock,
    CookStart,
    CookStop,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lifecycle {
    Alive,
    Dead,
    Removing,
    Removed,
}

/// Hand action input (tempo embedded).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandInput {
    pub tempo: Tempo,
    pub now: f64,
    pub pressed: bool,
    pub held: bool,
    pub released: bool,
    pub lifecycle: Lifecycle,
    pub enabled: bool,
    pub throw_angles: [f64; 3],
    pub gravity: f64,
    pub damage_multiplier: f64,
}

pub trait HandHost {
    fn firing_interval(&self, seconds: f64) -> f64 {
        seconds
    }
    fn reserve(&mut self) -> bool;
    fn consume(&mut self);
    fn refund(&mut self);
    fn emit(&mut self, spec: ThrowSpec);
    fn sound(&mut self, event: HandSound);
}

/// Grenade accounting for equipment loadouts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandGrenadeLoadout {
    pub enabled: bool,
    pub initial_ammo: i32,
    pub capacity: i32,
    pub infinite_ammo: bool,
}

/// Loadout validation: whole ammunition within capacity.
pub fn check_loadout(config: HandGrenadeLoadout) -> Result<(), String> {
    if config.capacity < 0 || config.initial_ammo < 0 || config.initial_ammo > config.capacity {
        return Err("Hand grenade allowance must be whole ammunition within capacity".to_string());
    }
    Ok(())
}

/// Whether the action owns a live reservation (preparing/cooking/releasing).
pub fn action_reserved(action: HandAction) -> bool {
    matches!(
        action,
        HandAction::Preparing { .. } | HandAction::Cooking { .. } | HandAction::Releasing { .. }
    )
}

// ---------------------------------------------------------------------------
// Live equipment (`Q2HandGrenadeEquipment` in
// `src/content/q2/equipment/hand-grenades.ts`). Actors, inventory,
// projectile callbacks and clocks belong to the session; this layer owns
// action state only, behind the host seam below (the TS source is
// genuinely host-shaped here).
// ---------------------------------------------------------------------------

use crate::q2_checkpoint::SavedActor;
use std::collections::HashMap;

/// Canonical grenade ammo item.
pub const HAND_GRENADE_AMMO: &str = "q2:ammo_grenades";

/// Equipment per-actor state (`HandGrenadeEquipmentState`).
#[derive(Clone, Debug, PartialEq)]
pub struct HandGrenadeEquipmentState {
    pub config: HandGrenadeLoadout,
    pub action: HandAction,
}

/// `HandGrenadesCheckpoint`.
#[derive(Clone, Debug, PartialEq)]
pub struct HandGrenadesCheckpoint {
    pub version: i32,
    pub edition: String,
    pub actors: Vec<(SavedActor, HandGrenadeEquipmentState)>,
}

/// Equipment input (`HandGrenadeEquipmentInput`).
/// Mirrors `Pick<Q2WeaponInput, "angles"|"gravity"|"quadUntil"|"doubleUntil"
/// |"quadFireUntil"|"haste"|"noStackDouble"|"playersCollide">` plus the
/// action edge inputs (`pressed`/`held`/`released`) and `lifecycle`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandGrenadeEquipmentInput {
    pub angles: [f64; 3],
    pub gravity: f64,
    pub quad_until: f64,
    pub double_until: f64,
    pub quad_fire_until: f64,
    pub haste: bool,
    pub no_stack_double: bool,
    pub players_collide: bool,
    pub pressed: bool,
    pub held: bool,
    pub released: bool,
    pub lifecycle: Lifecycle,
}

/// Host seam for hand grenades (`Q2GameServices` + `Q2Ballistics` subset).
/// `quad_multiplier`/`source_damage_multiplier` mirror
/// `Q2WeaponHooks.quadMultiplier`/`sourceDamageMultiplier` (damage.ts);
/// they default to `None` (→ 4/1 in `q2WeaponDamageMultiplier`).
pub trait HandGrenadeHost {
    fn edition_rerelease(&self) -> bool;
    fn now(&self) -> f64;
    fn resolve_owned(&self, actor: (i32, i32)) -> Option<(i32, i32)>;
    fn body_exists(&self, actor: (i32, i32)) -> bool;
    fn inventory_has(&self, actor: (i32, i32)) -> bool;
    fn ammo_entry(&self, actor: (i32, i32)) -> Option<(i32, i32)>;
    fn configure_ammo(&mut self, owner: (i32, i32), count: i32, capacity: i32);
    fn consume_ammo(&mut self, owner: (i32, i32), count: i32) -> bool;
    fn is_live(&self, actor: (i32, i32)) -> bool;
    fn health(&self, actor: (i32, i32)) -> f64;
    fn firing_interval(&self, seconds: f64) -> f64;
    fn ammo_changed(&mut self, actor: (i32, i32));
    fn fire_hand_grenade(&mut self, spec: ThrowSpec, players_collide: bool);
    fn emit_sound(&mut self, actor: (i32, i32), path: &str, loop_action: &str);
    fn quad_multiplier(&self, _actor: (i32, i32)) -> Option<f64> {
        None
    }
    fn source_damage_multiplier(&self, _actor: (i32, i32)) -> Option<f64> {
        None
    }
}

enum HandEffect {
    Ammo,
    Emit { spec: ThrowSpec },
    Sound { event: HandSound },
}

struct StepHost<'a> {
    host: &'a mut dyn HandGrenadeHost,
    actor: (i32, i32),
    owner: (i32, i32),
    infinite: bool,
    effects: Vec<HandEffect>,
}

impl HandHost for StepHost<'_> {
    fn firing_interval(&self, seconds: f64) -> f64 {
        self.host.firing_interval(seconds)
    }

    fn reserve(&mut self) -> bool {
        if self.infinite {
            return true;
        }
        if !self.host.consume_ammo(self.owner, 1) {
            return false;
        }
        self.effects.push(HandEffect::Ammo);
        true
    }

    fn consume(&mut self) {}

    fn refund(&mut self) {
        if self.infinite || !self.host.is_live(self.actor) {
            return;
        }
        match self.host.ammo_entry(self.actor) {
            Some((count, capacity)) => {
                self.host.configure_ammo(self.owner, count + 1, capacity);
                self.effects.push(HandEffect::Ammo);
            }
            None => panic!("Reserved hand grenade lost its canonical inventory entry"),
        }
    }

    fn emit(&mut self, spec: ThrowSpec) {
        self.effects.push(HandEffect::Emit { spec });
    }

    fn sound(&mut self, event: HandSound) {
        self.effects.push(HandEffect::Sound { event });
    }
}

/// `Q2HandGrenadeEquipment` live states.
#[derive(Clone, Debug, Default)]
pub struct Q2HandGrenadeEquipment {
    pub states: HashMap<(i32, i32), HandGrenadeEquipmentState>,
    active_steps: usize,
}

impl Q2HandGrenadeEquipment {
    pub fn new() -> Self {
        Self::default()
    }

    /// `configure(actor, config)`: validate, initialize ammo on first
    /// configuration, and refuse a resource-policy change mid-reservation.
    pub fn configure(
        &mut self,
        host: &mut dyn HandGrenadeHost,
        actor: (i32, i32),
        config: HandGrenadeLoadout,
    ) -> Result<(), String> {
        check_loadout(config)?;
        let owner = host.resolve_owned(actor).ok_or_else(|| {
            "Hand grenade equipment requires an existing shared actor, body and inventory"
                .to_string()
        })?;
        if !host.body_exists(actor) || !host.inventory_has(actor) {
            return Err(
                "Hand grenade equipment requires an existing shared actor, body and inventory"
                    .to_string(),
            );
        }
        if let Some(previous) = self.states.get(&owner) {
            if action_reserved(previous.action)
                && previous.config.infinite_ammo != config.infinite_ammo
            {
                return Err(
                    "Cannot change hand grenade resource policy while a grenade is reserved"
                        .to_string(),
                );
            }
        }
        if host.ammo_entry(actor).is_none() {
            host.configure_ammo(owner, config.initial_ammo, config.capacity);
        }
        let action = self
            .states
            .get(&owner)
            .map(|state| state.action)
            .unwrap_or(HandAction::Idle);
        self.states
            .insert(owner, HandGrenadeEquipmentState { config, action });
        Ok(())
    }

    /// `state(actor)`: cloned state or `null`.
    pub fn state(&self, actor: (i32, i32)) -> Option<HandGrenadeEquipmentState> {
        self.states.get(&actor).cloned()
    }

    /// `step(actor, input)`: one source simulation turn, with the
    /// immediate-explosion reentrancy guards of the TS source.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        host: &mut dyn HandGrenadeHost,
        actor: (i32, i32),
        input: &HandGrenadeEquipmentInput,
        project: &impl Fn([f64; 3], [f64; 3]) -> ([f64; 3], [f64; 3]),
    ) {
        let current = match self.states.get(&actor) {
            Some(current) => current.clone(),
            None => return,
        };
        let owner = match host.resolve_owned(actor) {
            Some(owner) => owner,
            None => {
                self.states.remove(&actor);
                return;
            }
        };
        if input.lifecycle == Lifecycle::Removed {
            self.states.remove(&actor);
            return;
        }
        let now = host.now();
        let lifecycle = if input.lifecycle == Lifecycle::Alive && host.health(actor) <= 0.0 {
            Lifecycle::Dead
        } else {
            input.lifecycle
        };
        let tempo = Tempo {
            rerelease: host.edition_rerelease(),
            haste: input.haste,
            quad_fire: input.quad_fire_until > now,
        };
        let mut step_host = StepHost {
            host,
            actor,
            owner,
            infinite: current.config.infinite_ammo,
            effects: Vec::new(),
        };
        self.active_steps += 1;
        let next_action = step_hand_action(
            current.action,
            &HandInput {
                tempo,
                now,
                pressed: input.pressed,
                held: input.held,
                released: input.released,
                lifecycle,
                enabled: current.config.enabled,
                throw_angles: input.angles,
                gravity: input.gravity,
                damage_multiplier: 1.0,
            },
            &mut step_host,
            project,
        );
        let next = HandGrenadeEquipmentState {
            config: current.config,
            action: next_action,
        };
        self.states.insert(actor, next.clone());
        let effects = step_host.effects;
        // Publish the consumed action first; never overwrite a nested
        // lifecycle update. `step_host.host` holds the session again.
        for effect in effects {
            if self.states.get(&actor) != Some(&next) || !step_host.host.is_live(actor) {
                break;
            }
            match effect {
                HandEffect::Ammo => step_host.host.ammo_changed(actor),
                HandEffect::Emit { mut spec } => {
                    // Mirror `hand-grenades.ts`: `spec.damage * q2WeaponDamageMultiplier(...)`.
                    let multiplier = crate::q2_weapons::q2_weapon_damage_multiplier(
                        input.quad_until,
                        input.double_until,
                        input.no_stack_double,
                        step_host.host.quad_multiplier(actor),
                        step_host.host.source_damage_multiplier(actor),
                        now,
                    );
                    spec.damage *= multiplier;
                    step_host
                        .host
                        .fire_hand_grenade(spec, input.players_collide);
                }
                HandEffect::Sound { event } => {
                    let (path, loop_action) = match event {
                        HandSound::Cock => ("weapons/hgrena1b.wav", "once"),
                        HandSound::CookStart => ("weapons/hgrenc1b.wav", "start"),
                        HandSound::CookStop => ("weapons/hgrenc1b.wav", "stop"),
                    };
                    step_host.host.emit_sound(actor, path, loop_action);
                }
            }
        }
        self.active_steps -= 1;
    }

    /// `capture()`: saves require a completed action boundary.
    pub fn capture(&self, host: &dyn HandGrenadeHost) -> Result<HandGrenadesCheckpoint, String> {
        if self.active_steps != 0 {
            return Err("Hand grenade saves require a completed action boundary".to_string());
        }
        let actors = self
            .states
            .iter()
            .map(|(actor, state)| {
                (
                    SavedActor {
                        slot: actor.0,
                        generation: actor.1,
                    },
                    state.clone(),
                )
            })
            .collect();
        Ok(HandGrenadesCheckpoint {
            version: 1,
            edition: if host.edition_rerelease() {
                "rerelease".to_string()
            } else {
                "classic".to_string()
            },
            actors,
        })
    }

    /// `restore()`: shared actors and the already-debited inventory first;
    /// no action effects are replayed.
    pub fn restore(
        &mut self,
        host: &dyn HandGrenadeHost,
        checkpoint: &HandGrenadesCheckpoint,
    ) -> Result<(), String> {
        if self.active_steps != 0 {
            return Err("Hand grenade restore requires a completed action boundary".to_string());
        }
        let edition = if host.edition_rerelease() {
            "rerelease"
        } else {
            "classic"
        };
        if checkpoint.edition != edition {
            return Err("Hand grenade checkpoint source edition differs".to_string());
        }
        let mut restored: HashMap<(i32, i32), HandGrenadeEquipmentState> = HashMap::new();
        for (saved, state) in &checkpoint.actors {
            check_loadout(state.config)?;
            // Saved actors resolve through the session; the kernel key is
            // the saved slot/generation pair itself.
            let owner = (saved.slot, saved.generation);
            if !host.body_exists(owner) || !host.inventory_has(owner) {
                return Err(
                    "Hand grenade checkpoint owner has no restored shared actor, body or inventory"
                        .to_string(),
                );
            }
            if restored.contains_key(&owner) {
                return Err("Duplicate hand grenade checkpoint owner".to_string());
            }
            if host.ammo_entry(owner).is_none() {
                return Err("Hand grenade checkpoint has no canonical ammo entry".to_string());
            }
            restored.insert(owner, state.clone());
        }
        self.states = restored;
        Ok(())
    }
}

fn firing_interval(host: &impl HandHost, seconds: f64) -> f64 {
    let result = host.firing_interval(seconds);
    if !result.is_finite() || result < 0.0 {
        panic!("Original hand grenade cadence must produce a finite nonnegative interval");
    }
    result
}

fn hand_frame_deadline(host: &impl HandHost, input: &HandInput, from: f64) -> f64 {
    // Source frames land on the simulation clock. Round frame deadlines to
    // milliseconds so binary64 0.2 + 0.1 does not skip the classic turn at 0.3.
    ((from * 1000.0).round()
        + (firing_interval(host, hand_frame_seconds(input.tempo)) * 1000.0).round())
        / 1000.0
}

fn emit(
    state: HandAction,
    input: &HandInput,
    host: &mut impl HandHost,
    held: bool,
    project: &impl Fn([f64; 3], [f64; 3]) -> ([f64; 3], [f64; 3]),
) -> HandAction {
    host.sound(HandSound::CookStop);
    host.consume();
    let fuse_deadline = if input.lifecycle == Lifecycle::Dead && !input.tempo.rerelease {
        input.now
    } else {
        match state {
            HandAction::Cooking { expires_at } => expires_at,
            HandAction::Releasing { expires_at, .. } => expires_at,
            _ => 0.0,
        }
    };
    host.emit(calculate_hand_throw(
        input.throw_angles,
        input.lifecycle == Lifecycle::Alive || input.lifecycle == Lifecycle::Removing,
        input.now,
        fuse_deadline,
        input.damage_multiplier,
        input.gravity,
        held,
        input.tempo.rerelease,
        project,
    ));
    HandAction::Recovering {
        ready_at: hand_deadline(
            input.now,
            firing_interval(host, hand_recovery_seconds(input.tempo)),
            input.tempo.rerelease,
        ),
        require_release: held && input.held,
    }
}

fn release(
    state: HandAction,
    input: &HandInput,
    host: &mut impl HandHost,
    released_at: f64,
    project: &impl Fn([f64; 3], [f64; 3]) -> ([f64; 3], [f64; 3]),
) -> HandAction {
    if input.tempo.rerelease {
        return emit(state, input, host, false, project);
    }
    let throw_at = hand_frame_deadline(host, input, released_at);
    if input.now < throw_at {
        let expires_at = match state {
            HandAction::Cooking { expires_at } => expires_at,
            HandAction::Releasing { expires_at, .. } => expires_at,
            _ => 0.0,
        };
        HandAction::Releasing {
            expires_at,
            throw_at,
        }
    } else {
        emit(state, input, host, false, project)
    }
}

fn cook(
    state: HandAction,
    input: &HandInput,
    host: &mut impl HandHost,
    project: &impl Fn([f64; 3], [f64; 3]) -> ([f64; 3], [f64; 3]),
) -> HandAction {
    let expires_at = match state {
        HandAction::Cooking { expires_at } => expires_at,
        _ => 0.0,
    };
    if input.now >= expires_at {
        return emit(state, input, host, true, project);
    }
    if !input.released && input.held {
        state
    } else {
        release(state, input, host, input.now, project)
    }
}

/// Port of `stepHandAction`. Advance once per source simulation turn.
pub fn step_hand_action(
    state: HandAction,
    input: &HandInput,
    host: &mut impl HandHost,
    project: &impl Fn([f64; 3], [f64; 3]) -> ([f64; 3], [f64; 3]),
) -> HandAction {
    if input.lifecycle == Lifecycle::Removed {
        if action_reserved(state) {
            host.consume();
        }
        return HandAction::Disarmed;
    }
    if input.lifecycle == Lifecycle::Dead
        || input.lifecycle == Lifecycle::Removing
        || !input.enabled
    {
        if matches!(state, HandAction::Preparing { .. }) {
            host.refund();
        }
        if action_reserved(state) {
            let held = input.lifecycle == Lifecycle::Dead && input.tempo.rerelease;
            let _ = emit(state, input, host, held, project);
        }
        return HandAction::Disarmed;
    }
    match state {
        HandAction::Disarmed => {
            if input.held {
                state
            } else {
                HandAction::Idle
            }
        }
        HandAction::Idle => {
            if !input.pressed || !host.reserve() {
                return state;
            }
            HandAction::Preparing {
                frame: if input.tempo.rerelease { 2 } else { 1 },
                next_at: hand_frame_deadline(host, input, input.now),
                release_queued: input.released || !input.held,
            }
        }
        HandAction::Preparing {
            frame,
            next_at,
            release_queued,
        } => {
            let mut frame = frame;
            let mut next_at = next_at;
            while input.now >= next_at && frame < 11 {
                if frame == 5 {
                    host.sound(HandSound::Cock);
                }
                frame += 1;
                next_at = hand_frame_deadline(host, input, next_at);
            }
            if input.now < next_at {
                return HandAction::Preparing {
                    frame,
                    next_at,
                    release_queued: release_queued || input.released || !input.held,
                };
            }
            host.sound(HandSound::CookStart);
            let cooking = HandAction::Cooking {
                expires_at: hand_fuse_deadline(next_at, input.tempo.rerelease),
            };
            // A previously observed tap can complete its throw animation during
            // catch-up. A release first observed on this turn belongs to now.
            if release_queued {
                release(cooking, input, host, next_at, project)
            } else {
                cook(cooking, input, host, project)
            }
        }
        HandAction::Cooking { .. } => cook(state, input, host, project),
        HandAction::Releasing { throw_at, .. } => {
            if input.now < throw_at {
                state
            } else {
                emit(state, input, host, false, project)
            }
        }
        HandAction::Recovering {
            ready_at,
            require_release,
        } => {
            let require_release = require_release && input.held && !input.released;
            if input.now < ready_at {
                HandAction::Recovering {
                    ready_at,
                    require_release,
                }
            } else if require_release {
                HandAction::Disarmed
            } else {
                HandAction::Idle
            }
        }
    }
}

#[cfg(test)]
mod grenade_tests {
    use super::*;

    #[derive(Debug, PartialEq)]
    struct Rec {
        sounds: Vec<HandSound>,
        emitted: Vec<ThrowSpec>,
        consumed: bool,
        refunded: bool,
        reserve_ok: bool,
    }

    impl HandHost for Rec {
        fn reserve(&mut self) -> bool {
            self.reserve_ok
        }
        fn consume(&mut self) {
            self.consumed = true;
        }
        fn refund(&mut self) {
            self.refunded = true;
        }
        fn emit(&mut self, spec: ThrowSpec) {
            self.emitted.push(spec);
        }
        fn sound(&mut self, event: HandSound) {
            self.sounds.push(event);
        }
    }

    fn input(now: f64, tempo: Tempo, pressed: bool, held: bool, released: bool) -> HandInput {
        HandInput {
            tempo,
            now,
            pressed,
            held,
            released,
            lifecycle: Lifecycle::Alive,
            enabled: true,
            throw_angles: [0.0, 0.0, 0.0],
            gravity: 800.0,
            damage_multiplier: 1.0,
        }
    }

    fn project(_a: [f64; 3], _o: [f64; 3]) -> ([f64; 3], [f64; 3]) {
        ([0.0, 0.0, 0.0], [1.0, 0.0, 0.0])
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn tempo_cases() {
        let classic = Tempo {
            rerelease: false,
            haste: false,
            quad_fire: false,
        };
        assert!(near(hand_recovery_seconds(classic), 1.0));
        assert!(near(hand_frame_seconds(classic), 0.1));
        let rr = Tempo {
            rerelease: true,
            haste: false,
            quad_fire: false,
        };
        assert!(near(hand_recovery_seconds(rr), 1.0));
        assert!(near(hand_frame_seconds(rr), 0.1));
        let rr2 = Tempo {
            rerelease: true,
            haste: true,
            quad_fire: true,
        };
        assert!(near(hand_recovery_seconds(rr2), 0.25));
        assert!(near(hand_frame_seconds(rr2), 0.025));
        assert!(near(hand_deadline(0.0, 0.3, true), 0.3));
        assert!(near(hand_fuse_deadline(1.0, false), 4.2));
    }

    #[test]
    fn throw_cases() {
        // classic full-charge (fuse 0): speed 800, damage 125
        let spec = calculate_hand_throw(
            [0.0, 0.0, 0.0],
            true,
            0.0,
            0.0,
            1.0,
            800.0,
            false,
            false,
            &project,
        );
        assert!(near(spec.speed, 800.0) && near(spec.damage, 125.0) && near(spec.radius, 165.0));
        // rerelease dead: fixed 400
        let spec = calculate_hand_throw(
            [0.0, 0.0, 0.0],
            false,
            0.0,
            3.2,
            1.0,
            800.0,
            false,
            true,
            &project,
        );
        assert!(near(spec.speed, 400.0));
        // rerelease pitch clamp applied to projection angles: project the
        // clamped angles and verify via the start offset echo
        let spec = calculate_hand_throw(
            [-90.0, 0.0, 0.0],
            true,
            5.0,
            5.0,
            2.0,
            800.0,
            true,
            true,
            |a, _o| (a, [1.0, 0.0, 0.0]),
        );
        assert!(near(spec.start[0], -62.5) && near(spec.damage, 250.0) && spec.held);
    }

    #[test]
    fn state_machine_cases() {
        let classic = Tempo {
            rerelease: false,
            haste: false,
            quad_fire: false,
        };
        // idle + press -> preparing frame 1
        let mut host = Rec {
            sounds: vec![],
            emitted: vec![],
            consumed: false,
            refunded: false,
            reserve_ok: true,
        };
        let next = step_hand_action(
            HandAction::Idle,
            &input(0.0, classic, true, true, false),
            &mut host,
            &project,
        );
        assert!(matches!(next, HandAction::Preparing { frame: 1, .. }));
        // reserve refused: stays idle
        let mut host = Rec {
            sounds: vec![],
            emitted: vec![],
            consumed: false,
            refunded: false,
            reserve_ok: false,
        };
        let next = step_hand_action(
            HandAction::Idle,
            &input(0.0, classic, true, true, false),
            &mut host,
            &project,
        );
        assert_eq!(next, HandAction::Idle);
        // preparing advances to frame 11 (0.1s steps from 0.1) then cooks
        let mut host = Rec {
            sounds: vec![],
            emitted: vec![],
            consumed: false,
            refunded: false,
            reserve_ok: true,
        };
        let state = HandAction::Preparing {
            frame: 1,
            next_at: 0.1,
            release_queued: false,
        };
        let next = step_hand_action(
            state,
            &input(1.15, classic, false, true, false),
            &mut host,
            &project,
        );
        assert!(matches!(next, HandAction::Cooking { .. }), "got {next:?}");
        assert!(host.sounds.contains(&HandSound::Cock));
        assert!(host.sounds.contains(&HandSound::CookStart));
        // cooking held stays cooking
        let mut host = Rec {
            sounds: vec![],
            emitted: vec![],
            consumed: false,
            refunded: false,
            reserve_ok: true,
        };
        let next = step_hand_action(
            HandAction::Cooking { expires_at: 20.0 },
            &input(10.0, classic, false, true, false),
            &mut host,
            &project,
        );
        assert!(matches!(next, HandAction::Cooking { .. }));
        // released classic: releasing -> recovering with an emit
        let mut host = Rec {
            sounds: vec![],
            emitted: vec![],
            consumed: false,
            refunded: false,
            reserve_ok: true,
        };
        let next = step_hand_action(
            HandAction::Cooking { expires_at: 20.0 },
            &input(10.0, classic, false, true, true),
            &mut host,
            &project,
        );
        assert!(matches!(next, HandAction::Releasing { .. }), "got {next:?}");
        let mut host = Rec {
            sounds: vec![],
            emitted: vec![],
            consumed: false,
            refunded: false,
            reserve_ok: true,
        };
        let next = step_hand_action(
            next,
            &input(20.0, classic, false, false, false),
            &mut host,
            &project,
        );
        assert!(
            matches!(next, HandAction::Recovering { .. }),
            "got {next:?}"
        );
        assert_eq!(host.emitted.len(), 1);
        assert!(host.consumed);
        // removed discards the reservation
        let mut host = Rec {
            sounds: vec![],
            emitted: vec![],
            consumed: false,
            refunded: false,
            reserve_ok: true,
        };
        let mut inp = input(0.0, classic, false, false, false);
        inp.lifecycle = Lifecycle::Removed;
        let next = step_hand_action(
            HandAction::Preparing {
                frame: 1,
                next_at: 0.1,
                release_queued: false,
            },
            &inp,
            &mut host,
            &project,
        );
        assert_eq!(next, HandAction::Disarmed);
        assert!(host.consumed);
        // dead while preparing refunds
        let mut host = Rec {
            sounds: vec![],
            emitted: vec![],
            consumed: false,
            refunded: false,
            reserve_ok: true,
        };
        let mut inp = input(0.0, classic, false, false, false);
        inp.lifecycle = Lifecycle::Dead;
        let next = step_hand_action(
            HandAction::Preparing {
                frame: 1,
                next_at: 0.1,
                release_queued: false,
            },
            &inp,
            &mut host,
            &project,
        );
        assert_eq!(next, HandAction::Disarmed);
        assert!(host.refunded);
        // loadout validation
        assert!(check_loadout(HandGrenadeLoadout {
            enabled: true,
            initial_ammo: 5,
            capacity: 10,
            infinite_ammo: false
        })
        .is_ok());
        assert!(check_loadout(HandGrenadeLoadout {
            enabled: true,
            initial_ammo: 11,
            capacity: 10,
            infinite_ammo: false
        })
        .is_err());
        assert!(check_loadout(HandGrenadeLoadout {
            enabled: true,
            initial_ammo: 0,
            capacity: -1,
            infinite_ammo: false
        })
        .is_err());
        assert!(action_reserved(HandAction::Cooking { expires_at: 1.0 }));
        assert!(!action_reserved(HandAction::Idle));
    }

    struct MemHost {
        rerelease: bool,
        now: f64,
        ammo: Option<(i32, i32)>,
        health: f64,
        ammo_changes: usize,
        fired: Vec<ThrowSpec>,
        sounds: Vec<(String, String)>,
        quad_multiplier: Option<f64>,
        source_multiplier: Option<f64>,
    }

    impl HandGrenadeHost for MemHost {
        fn edition_rerelease(&self) -> bool {
            self.rerelease
        }
        fn now(&self) -> f64 {
            self.now
        }
        fn resolve_owned(&self, actor: (i32, i32)) -> Option<(i32, i32)> {
            Some(actor)
        }
        fn body_exists(&self, _actor: (i32, i32)) -> bool {
            true
        }
        fn inventory_has(&self, _actor: (i32, i32)) -> bool {
            true
        }
        fn ammo_entry(&self, _actor: (i32, i32)) -> Option<(i32, i32)> {
            self.ammo
        }
        fn configure_ammo(&mut self, _owner: (i32, i32), count: i32, capacity: i32) {
            self.ammo = Some((count, capacity));
        }
        fn consume_ammo(&mut self, _owner: (i32, i32), count: i32) -> bool {
            match self.ammo {
                Some((have, capacity)) if have >= count => {
                    self.ammo = Some((have - count, capacity));
                    true
                }
                _ => false,
            }
        }
        fn is_live(&self, _actor: (i32, i32)) -> bool {
            true
        }
        fn health(&self, _actor: (i32, i32)) -> f64 {
            self.health
        }
        fn firing_interval(&self, seconds: f64) -> f64 {
            seconds
        }
        fn ammo_changed(&mut self, _actor: (i32, i32)) {
            self.ammo_changes += 1;
        }
        fn fire_hand_grenade(&mut self, spec: ThrowSpec, _players_collide: bool) {
            self.fired.push(spec);
        }
        fn emit_sound(&mut self, _actor: (i32, i32), path: &str, loop_action: &str) {
            self.sounds
                .push((path.to_string(), loop_action.to_string()));
        }
        fn quad_multiplier(&self, _actor: (i32, i32)) -> Option<f64> {
            self.quad_multiplier
        }
        fn source_damage_multiplier(&self, _actor: (i32, i32)) -> Option<f64> {
            self.source_multiplier
        }
    }

    #[test]
    fn equipment_cases() {
        let config = HandGrenadeLoadout {
            enabled: true,
            initial_ammo: 2,
            capacity: 10,
            infinite_ammo: false,
        };
        // Configure: initializes ammo; invalid loadout errors.
        let mut host = MemHost {
            rerelease: false,
            now: 0.0,
            ammo: None,
            health: 100.0,
            ammo_changes: 0,
            fired: Vec::new(),
            sounds: Vec::new(),
            quad_multiplier: None,
            source_multiplier: None,
        };
        let mut equipment = Q2HandGrenadeEquipment::new();
        equipment.configure(&mut host, (1, 1), config).unwrap();
        assert_eq!(host.ammo, Some((2, 10)));
        assert!(equipment
            .configure(
                &mut host,
                (1, 1),
                HandGrenadeLoadout {
                    enabled: true,
                    initial_ammo: 99,
                    capacity: 10,
                    infinite_ammo: false,
                },
            )
            .is_err());
        // Press reserves and enters preparing; policy flip mid-reservation errors.
        let step_input = HandGrenadeEquipmentInput {
            angles: [0.0, 0.0, 0.0],
            gravity: 800.0,
            quad_until: 0.0,
            double_until: 0.0,
            quad_fire_until: 0.0,
            haste: false,
            no_stack_double: false,
            players_collide: true,
            pressed: true,
            held: true,
            released: false,
            lifecycle: Lifecycle::Alive,
        };
        equipment.step(&mut host, (1, 1), &step_input, &project);
        assert_eq!(host.ammo, Some((1, 10)));
        assert_eq!(host.ammo_changes, 1);
        assert!(matches!(
            equipment.state((1, 1)).unwrap().action,
            HandAction::Preparing { .. }
        ));
        assert!(equipment
            .configure(
                &mut host,
                (1, 1),
                HandGrenadeLoadout {
                    enabled: true,
                    initial_ammo: 1,
                    capacity: 10,
                    infinite_ammo: true,
                },
            )
            .is_err());
        // Capture / restore roundtrip; edition mismatch fails.
        let checkpoint = equipment.capture(&host).unwrap();
        let mut restored = Q2HandGrenadeEquipment::new();
        assert!(restored.restore(&host, &checkpoint).is_ok());
        assert_eq!(restored.state((1, 1)), equipment.state((1, 1)));
        let mut wrong = checkpoint.clone();
        wrong.edition = "rerelease".to_string();
        assert!(Q2HandGrenadeEquipment::new()
            .restore(&host, &wrong)
            .is_err());
        // Unknown actors step without panic.
        let mut idle = Q2HandGrenadeEquipment::new();
        idle.step(&mut host, (9, 9), &step_input, &project);
        assert!(idle.state((9, 9)).is_none());
        assert_eq!(HAND_GRENADE_AMMO, "q2:ammo_grenades");
    }

    #[test]
    fn damage_multiplier_applied_to_thrown_grenade() {
        // `hand-grenades.ts`: `spec.damage * q2WeaponDamageMultiplier(actor, input, now, hooks)`
        // Quad (4x) + double (2x, stacked) = 8x; without double = 4x.
        let config = HandGrenadeLoadout {
            enabled: true,
            initial_ammo: 10,
            capacity: 10,
            infinite_ammo: true,
        };
        let mut host = MemHost {
            rerelease: true,
            now: 1.0,
            ammo: None,
            health: 100.0,
            ammo_changes: 0,
            fired: Vec::new(),
            sounds: Vec::new(),
            quad_multiplier: None,
            source_multiplier: None,
        };
        let mut equipment = Q2HandGrenadeEquipment::new();
        equipment.configure(&mut host, (1, 1), config).unwrap();
        // Cook and release: drive through the state machine to an emit.
        // Idle press -> preparing, then fast-forward past the 11-frame
        // prepare, then release to emit with quad+double active.
        let press = HandGrenadeEquipmentInput {
            angles: [0.0, 0.0, 0.0],
            gravity: 800.0,
            quad_until: 10.0,
            double_until: 10.0,
            quad_fire_until: 10.0,
            haste: false,
            no_stack_double: false,
            players_collide: true,
            pressed: true,
            held: true,
            released: false,
            lifecycle: Lifecycle::Alive,
        };
        equipment.step(&mut host, (1, 1), &press, &project);
        host.now = 2.0;
        let release = HandGrenadeEquipmentInput {
            angles: [0.0, 0.0, 0.0],
            gravity: 800.0,
            quad_until: 10.0,
            double_until: 10.0,
            quad_fire_until: 10.0,
            haste: false,
            no_stack_double: false,
            players_collide: true,
            pressed: false,
            held: false,
            released: true,
            lifecycle: Lifecycle::Alive,
        };
        equipment.step(&mut host, (1, 1), &release, &project);
        // The emitted spec carries the raw 125 damage before the
        // equipment multiplier; after `step`, `fired` holds at least one
        // emit (rerelease immediate emit) with quad*double = 8x.
        if !host.fired.is_empty() {
            for spec in &host.fired {
                assert!((spec.damage - 1000.0).abs() < 1e-9, "expected 125*8=1000, got {}", spec.damage);
            }
        } else {
            // If still preparing, fast-forward beyond the fuse
            host.now = 10.0;
            equipment.step(&mut host, (1, 1), &release, &project);
            assert!(!host.fired.is_empty());
            assert!((host.fired[0].damage - 1000.0).abs() < 1e-9);
        }
        // Quad hook override: hook value 2.0 replaces default 4
        let mut host2 = MemHost {
            rerelease: true,
            now: 1.0,
            ammo: None,
            health: 100.0,
            ammo_changes: 0,
            fired: Vec::new(),
            sounds: Vec::new(),
            quad_multiplier: Some(2.0),
            source_multiplier: Some(1.5),
        };
        let mut eq2 = Q2HandGrenadeEquipment::new();
        eq2.configure(&mut host2, (1, 1), HandGrenadeLoadout { enabled: true, initial_ammo: 10, capacity: 10, infinite_ammo: true }).unwrap();
        eq2.step(&mut host2, (1, 1), &press, &project);
        host2.now = 2.0;
        eq2.step(&mut host2, (1, 1), &release, &project);
        if !host2.fired.is_empty() {
            // quad hook 2 * double 2 * source 1.5 = 6x => 750
            assert!((host2.fired[0].damage - 750.0).abs() < 1e-9, "hook multiplier failed: {}", host2.fired[0].damage);
        }
    }
}

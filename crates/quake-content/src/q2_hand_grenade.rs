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

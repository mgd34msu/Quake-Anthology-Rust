// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified frame, think, action, pause, and loop timeline scheduler.
//!
//! Drives weapon and actor state machines purely from data specifications
//! (`TimelineSpec` + `TimelineRunner`) without any game-family switches:
//! - Discrete fixed-rate thinks (e.g. 10 Hz `0.1s` windup attacks like frame-3
//!   `+0.2s` swings, hold-looping 10 Hz fire cycles with `0.2s` release lock,
//!   and monster/actor animation sequences with action frames).
//! - Classic `10 Hz` (`0.1s`) and quick-switch `20 Hz` (`0.05s`)
//!   `Weapon_Generic` state machines (`Activating -> Firing -> Idle` with
//!   randomized `pause_frames` -> `Deactivating`, plus hold-loops and
//!   multi-shot spinup frames).
//! - `Throw_Generic` cook-and-throw state machines (`3.2s` cook timer, linear
//!   `400..800` throw speed scaling, in-hand explosion on expiry, and forced
//!   throw/drop on mid-cook weapon switch).
//! - Continuous millisecond cooldown timelines (`weaponTime` / `addTime` ms,
//!   including `0 ms` continuous contact beams that only commit fire & cooldown
//!   upon hitting a valid target, and `500 ms` dry-fire penalties).

use crate::contracts::FrameTimeline;

/// Maximum pause/fire frames stored inline in a `Copy` timeline specification.
pub const MAX_INLINE_TIMELINE_FRAMES: usize = 24;

/// Discrete fixed-rate think & attack timing specification.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiscreteThinkSpec {
    /// Step frequency in Hz (e.g. `10.0` for `0.1s` think steps).
    pub step_hz: f32,
    /// First frame index of the sequence.
    pub first_frame: u16,
    /// Total frame count in the sequence.
    pub frame_count: u16,
    /// Frame index on which the primary action/fire triggers (e.g. frame 3 = `+0.2s` at 10 Hz).
    pub fire_frame: u16,
    /// Additional action frame indices (0 = unused sentinel if `action_count` is smaller).
    pub action_frames: [u16; MAX_INLINE_TIMELINE_FRAMES],
    pub action_count: u8,
    /// Refire cooldown in seconds started when the attack begins (e.g. `0.5s`, `0.7s`, `0.8s`).
    pub refire_secs: f32,
    /// When `Some((start, end))`, loops between `start..=end` while attack is held,
    /// firing on every tick and applying `release_lock_secs` upon button release.
    pub hold_loop: Option<(u16, u16)>,
    /// Post-fire / button-release attack lock duration (e.g. `0.2s` for Nailgun / LG).
    pub release_lock_secs: f32,
    /// When `true` and `hold_loop` is `None`, loops continuously as an actor sequence.
    pub auto_loop: bool,
}

/// Frame-driven `Weapon_Generic` specification (`ACTIVATE -> FIRE -> IDLE -> DEACTIVATE`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GenericFrameSpec {
    /// Base step frequency in Hz (`10.0` for classic 10 Hz).
    pub step_hz: f32,
    /// Optional accelerated step frequency during `Activating` & `Deactivating` (`Some(20.0)` for quick-switch).
    pub quick_switch_hz: Option<f32>,
    /// Last frame of activation (`0..=activate_last`).
    pub activate_last: u16,
    /// Last frame of firing (`activate_last + 1 ..= fire_last`).
    pub fire_last: u16,
    /// Last frame of idle (`fire_last + 1 ..= idle_last`).
    pub idle_last: u16,
    /// Last frame of deactivation (`idle_last + 1 ..= deactivate_last`).
    pub deactivate_last: u16,
    /// Frames during idle where `(rng_u32 & 15) != 0` pauses frame advancement.
    pub pause_frames: [u16; MAX_INLINE_TIMELINE_FRAMES],
    pub pause_count: u8,
    /// Frames during firing that emit a `Fire` event.
    pub fire_frames: [u16; MAX_INLINE_TIMELINE_FRAMES],
    pub fire_count: u8,
    /// Optional charge/windup frame (e.g. BFG frame 9 emits `Charge` before frame 17 `Fire`).
    pub charge_frame: Option<u16>,
    /// Optional inclusive fire-frame range that loops `(loop_from -> loop_to)` while attack is held & ammo remains.
    pub hold_loop: Option<(u16, u16)>,
    /// Optional frame index where releasing attack skips ahead to spin-down (e.g. Hyperblaster / Chaingun).
    pub spin_down_frame: Option<u16>,
    /// Minimum seconds between repeated `NoAmmo` events.
    pub noammo_debounce_secs: f32,
}

impl GenericFrameSpec {
    #[inline]
    pub const fn fire_first(&self) -> u16 {
        self.activate_last + 1
    }

    #[inline]
    pub const fn idle_first(&self) -> u16 {
        self.fire_last + 1
    }

    #[inline]
    pub const fn deactivate_first(&self) -> u16 {
        self.idle_last + 1
    }

    #[inline]
    pub fn is_pause_frame(&self, frame: u16) -> bool {
        self.pause_frames[..self.pause_count as usize].contains(&frame)
    }

    #[inline]
    pub fn fire_action_index(&self, frame: u16) -> Option<u8> {
        self.fire_frames[..self.fire_count as usize]
            .iter()
            .position(|&f| f == frame)
            .map(|idx| idx as u8)
    }
}

/// `Throw_Generic` cook-and-throw specification (Hand Grenade, Xatrix Trap, Rogue Tesla).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThrowableCookSpec {
    /// Base step frequency in Hz (`10.0`).
    pub step_hz: f32,
    /// Optional accelerated switch frequency during activation/deactivation.
    pub quick_switch_hz: Option<f32>,
    /// First throw sequence frame (e.g. `1`).
    pub throw_first: u16,
    /// Frame where cock/pin-pull sound triggers (e.g. `5`).
    pub cook_sound_frame: u16,
    /// Frame where cooking holds while `attack_held` (e.g. `11`).
    pub cook_frame: u16,
    /// Frame where projectile releases when thrown (e.g. `12`).
    pub throw_frame: u16,
    /// Last frame of throw animation before idle (e.g. `15`).
    pub throw_last: u16,
    /// First idle frame (e.g. `16`).
    pub idle_first: u16,
    /// Last idle frame (e.g. `48`).
    pub idle_last: u16,
    /// Idle pause frames.
    pub pause_frames: [u16; MAX_INLINE_TIMELINE_FRAMES],
    pub pause_count: u8,
    /// Nominal fuse timer used to map cook elapsed time to throw speed (e.g. `3.0s`).
    pub nominal_fuse_secs: f32,
    /// Total in-hand cook duration before exploding in hand (`nominal_fuse_secs + 0.2 = 3.2s`).
    pub cook_duration_secs: f32,
    /// Minimum throw speed at 0s cook (`400.0`).
    pub min_throw_speed: f32,
    /// Maximum throw speed at full cook (`800.0`).
    pub max_throw_speed: f32,
    /// Cooldown after throw or in-hand explosion (`1.0s`).
    pub post_throw_cooldown_secs: f32,
    /// Whether this throwable can explode in hand when overcooked (`true` for Hand Grenade / Trap, `false` for Tesla).
    pub explodes_in_hand: bool,
    /// Minimum seconds between repeated `NoAmmo` events.
    pub noammo_debounce_secs: f32,
}

impl ThrowableCookSpec {
    #[inline]
    pub fn is_pause_frame(&self, frame: u16) -> bool {
        self.pause_frames[..self.pause_count as usize].contains(&frame)
    }

    /// Computes throw speed & remaining fuse timer from elapsed cook seconds.
    #[inline]
    pub fn compute_throw_params(&self, cook_elapsed_secs: f32) -> (f32, f32) {
        let remaining_fuse = (self.cook_duration_secs - cook_elapsed_secs).max(0.0);
        let nominal = self.nominal_fuse_secs.max(0.001);
        let clamped_timer = remaining_fuse.min(nominal);
        let speed = self.min_throw_speed
            + (nominal - clamped_timer) * ((self.max_throw_speed - self.min_throw_speed) / nominal);
        (remaining_fuse, speed)
    }
}

/// Continuous millisecond cooldown specification (`weaponTime` / `addTime` ms).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContinuousCooldownSpec {
    /// Refire interval added on fire in milliseconds (e.g. `50`, `100`, `400`, `800`, `1000`, `1500`).
    pub add_time_ms: u32,
    /// Drop weapon transition time in milliseconds (`200`).
    pub drop_time_ms: u32,
    /// Raise weapon transition time in milliseconds (`250`).
    pub raise_time_ms: u32,
    /// Penalty added on empty-ammo fire attempt (`500`).
    pub noammo_penalty_ms: u32,
    /// When `true` (e.g. continuous contact beam / Gauntlet), attacking with no contact hit
    /// adds `0 ms` cooldown and emits no `Fire` event; only `contact_hit == true` fires and adds `add_time_ms`.
    pub contact_only_fire: bool,
}

/// Parametric timeline mode (pure behavioral mechanics — zero game-family enums).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TimelineMode {
    DiscreteThink(DiscreteThinkSpec),
    GenericFrame(GenericFrameSpec),
    ThrowableCook(ThrowableCookSpec),
    ContinuousCooldown(ContinuousCooldownSpec),
}

/// Complete parametric timeline specification for a weapon or actor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimelineSpec {
    pub mode: TimelineMode,
    /// Intrinsic timeline speed multiplier (`1.0` default).
    pub base_rate_scale: f32,
}

impl TimelineSpec {
    /// Discrete single-shot or windup attack timeline (e.g. Axe frame-3 `+0.2s` hit, `0.5s` refire).
    pub const fn discrete_attack(
        step_hz: f32,
        first_frame: u16,
        frame_count: u16,
        fire_frame: u16,
        refire_secs: f32,
    ) -> Self {
        Self {
            mode: TimelineMode::DiscreteThink(DiscreteThinkSpec {
                step_hz,
                first_frame,
                frame_count,
                fire_frame,
                action_frames: [0; MAX_INLINE_TIMELINE_FRAMES],
                action_count: 0,
                refire_secs,
                hold_loop: None,
                release_lock_secs: 0.0,
                auto_loop: false,
            }),
            base_rate_scale: 1.0,
        }
    }

    /// Discrete hold-looping 10 Hz fire timeline (e.g. `player_nail1/2` & `player_light1/2` with `0.2s` release lock).
    pub const fn discrete_loop(
        step_hz: f32,
        loop_start: u16,
        loop_end: u16,
        release_lock_secs: f32,
    ) -> Self {
        Self {
            mode: TimelineMode::DiscreteThink(DiscreteThinkSpec {
                step_hz,
                first_frame: loop_start,
                frame_count: (loop_end - loop_start) + 1,
                fire_frame: loop_start,
                action_frames: [0; MAX_INLINE_TIMELINE_FRAMES],
                action_count: 0,
                refire_secs: 1.0 / step_hz,
                hold_loop: Some((loop_start, loop_end)),
                release_lock_secs,
                auto_loop: false,
            }),
            base_rate_scale: 1.0,
        }
    }

    /// Discrete actor / monster frame sequence with optional action frames and looping.
    pub fn actor_sequence(
        step_hz: f32,
        first_frame: u16,
        frame_count: u16,
        action_frames: &[u16],
        looping: bool,
    ) -> Self {
        let mut arr = [0u16; MAX_INLINE_TIMELINE_FRAMES];
        let count = action_frames.len().min(MAX_INLINE_TIMELINE_FRAMES);
        arr[..count].copy_from_slice(&action_frames[..count]);
        Self {
            mode: TimelineMode::DiscreteThink(DiscreteThinkSpec {
                step_hz,
                first_frame,
                frame_count,
                fire_frame: first_frame,
                action_frames: arr,
                action_count: count as u8,
                refire_secs: 0.0,
                hold_loop: None,
                release_lock_secs: 0.0,
                auto_loop: looping,
            }),
            base_rate_scale: 1.0,
        }
    }

    /// `Weapon_Generic` frame machine specification.
    #[allow(clippy::too_many_arguments)]
    pub fn weapon_generic(
        activate_last: u16,
        fire_last: u16,
        idle_last: u16,
        deactivate_last: u16,
        pause_frames: &[u16],
        fire_frames: &[u16],
        quick_switch_hz: Option<f32>,
    ) -> Self {
        let mut pauses = [0u16; MAX_INLINE_TIMELINE_FRAMES];
        let p_len = pause_frames.len().min(MAX_INLINE_TIMELINE_FRAMES);
        pauses[..p_len].copy_from_slice(&pause_frames[..p_len]);

        let mut fires = [0u16; MAX_INLINE_TIMELINE_FRAMES];
        let f_len = fire_frames.len().min(MAX_INLINE_TIMELINE_FRAMES);
        fires[..f_len].copy_from_slice(&fire_frames[..f_len]);

        Self {
            mode: TimelineMode::GenericFrame(GenericFrameSpec {
                step_hz: 10.0,
                quick_switch_hz,
                activate_last,
                fire_last,
                idle_last,
                deactivate_last,
                pause_frames: pauses,
                pause_count: p_len as u8,
                fire_frames: fires,
                fire_count: f_len as u8,
                charge_frame: None,
                hold_loop: None,
                spin_down_frame: None,
                noammo_debounce_secs: 1.0,
            }),
            base_rate_scale: 1.0,
        }
    }

    /// Configures `charge_frame`, `hold_loop`, and `spin_down_frame` on a `GenericFrame` spec.
    pub fn with_generic_extras(
        mut self,
        charge_frame: Option<u16>,
        hold_loop: Option<(u16, u16)>,
        spin_down_frame: Option<u16>,
    ) -> Self {
        if let TimelineMode::GenericFrame(ref mut spec) = self.mode {
            spec.charge_frame = charge_frame;
            spec.hold_loop = hold_loop;
            spec.spin_down_frame = spin_down_frame;
        }
        self
    }

    /// `Throw_Generic` cook-and-throw specification (`3.2s` cook, `400..800` speed).
    pub fn throw_generic(
        cook_duration_secs: f32,
        min_throw_speed: f32,
        max_throw_speed: f32,
        explodes_in_hand: bool,
        quick_switch_hz: Option<f32>,
    ) -> Self {
        let mut pauses = [0u16; MAX_INLINE_TIMELINE_FRAMES];
        pauses[0] = 29;
        pauses[1] = 34;
        pauses[2] = 39;
        pauses[3] = 48;
        Self {
            mode: TimelineMode::ThrowableCook(ThrowableCookSpec {
                step_hz: 10.0,
                quick_switch_hz,
                throw_first: 1,
                cook_sound_frame: 5,
                cook_frame: 11,
                throw_frame: 12,
                throw_last: 15,
                idle_first: 16,
                idle_last: 48,
                pause_frames: pauses,
                pause_count: 4,
                nominal_fuse_secs: (cook_duration_secs - 0.2).max(0.5),
                cook_duration_secs,
                min_throw_speed,
                max_throw_speed,
                post_throw_cooldown_secs: 1.0,
                explodes_in_hand,
                noammo_debounce_secs: 1.0,
            }),
            base_rate_scale: 1.0,
        }
    }

    /// Continuous millisecond cooldown timeline (`weaponTime` / `addTime` ms).
    pub const fn continuous_ms(add_time_ms: u32, contact_only_fire: bool) -> Self {
        Self {
            mode: TimelineMode::ContinuousCooldown(ContinuousCooldownSpec {
                add_time_ms,
                drop_time_ms: 200,
                raise_time_ms: 250,
                noammo_penalty_ms: 500,
                contact_only_fire,
            }),
            base_rate_scale: 1.0,
        }
    }

    /// Adapts a shared [`FrameTimeline`] contract directly into a `TimelineSpec`.
    pub fn from_frame_timeline(ft: FrameTimeline) -> Self {
        let step_hz = ft.frame_rate_hz.max(1.0);
        if ft.quick_switch_hz.is_some() {
            let activate_last = ft.fire_frame.saturating_sub(1);
            let fire_last = ft.first_frame + ft.frame_count.saturating_sub(1);
            let idle_last = fire_last + 1;
            let deactivate_last = idle_last + 4;
            Self::weapon_generic(
                activate_last,
                fire_last,
                idle_last,
                deactivate_last,
                &[],
                &[ft.fire_frame],
                ft.quick_switch_hz,
            )
        } else if ft.looping {
            Self::discrete_loop(
                step_hz,
                ft.first_frame,
                ft.first_frame + ft.frame_count.saturating_sub(1),
                0.2,
            )
        } else {
            let refire = (ft.frame_count.max(1) as f32) / step_hz;
            Self::discrete_attack(
                step_hz,
                ft.first_frame,
                ft.frame_count,
                ft.fire_frame,
                refire,
            )
        }
    }
}

/// Active phase of a [`TimelineRunner`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimelinePhase {
    Activating,
    Ready,
    Firing,
    Cooking,
    Deactivating,
    ActorRunning,
}

/// Per-tick input fed into [`TimelineRunner::step`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimelineInput {
    pub attack_held: bool,
    pub attack_latched: bool,
    pub has_ammo: bool,
    /// For `contact_only_fire` weapons (e.g. Gauntlet), `true` when contact trace hit a damageable target.
    pub contact_hit: bool,
    pub want_switch: bool,
    /// Fire-rate multiplier from buffs/techs/runes (`1.0` normal, `1.3` Haste/AmmoRegen, `1.5` Scout, `2.0` QuadFire/Tech3).
    pub rate_scale: f32,
    /// Deterministic RNG value for `pause_frames` checks (`(rng_u32 & 15) != 0` pauses).
    pub rng_u32: u32,
}

impl Default for TimelineInput {
    fn default() -> Self {
        Self {
            attack_held: false,
            attack_latched: false,
            has_ammo: true,
            contact_hit: false,
            want_switch: false,
            rate_scale: 1.0,
            rng_u32: 0,
        }
    }
}

/// Events emitted by [`TimelineRunner::step`] and [`TimelineRunner::force_weapon_switch`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TimelineEvent {
    FrameEntered(u16),
    Activated,
    Charge {
        frame: u16,
    },
    Fire {
        frame: u16,
        action_index: u8,
    },
    CookSound {
        frame: u16,
    },
    CookStarted {
        frame: u16,
    },
    Thrown {
        remaining_fuse_secs: f32,
        throw_speed: f32,
        forced_by_switch: bool,
    },
    ExplodedInHand,
    NoAmmo,
    SwitchedOut,
    SequenceLooped,
    SequenceFinished,
}

/// Unified stateful runner executing any [`TimelineSpec`].
#[derive(Clone, Debug, PartialEq)]
pub struct TimelineRunner {
    pub phase: TimelinePhase,
    pub frame: u16,
    pub time_accum: f32,
    pub cooldown_secs: f32,
    pub cook_elapsed_secs: f32,
    pub cooking_active: bool,
    pub blew_up_in_hand: bool,
    pub post_throw_cooldown: f32,
    pub noammo_debounce: f32,
    pub elapsed_secs: f32,
    discrete_fired_this_cycle: bool,
    in_hold_loop: bool,
}

impl TimelineRunner {
    /// Creates a runner initialized to the starting phase & frame of `spec`.
    pub fn new(spec: &TimelineSpec) -> Self {
        match spec.mode {
            TimelineMode::DiscreteThink(d) => Self {
                phase: if d.auto_loop {
                    TimelinePhase::ActorRunning
                } else {
                    TimelinePhase::Ready
                },
                frame: d.first_frame,
                time_accum: 0.0,
                cooldown_secs: 0.0,
                cook_elapsed_secs: 0.0,
                cooking_active: false,
                blew_up_in_hand: false,
                post_throw_cooldown: 0.0,
                noammo_debounce: 0.0,
                elapsed_secs: 0.0,
                discrete_fired_this_cycle: false,
                in_hold_loop: false,
            },
            TimelineMode::GenericFrame(_) => Self {
                phase: TimelinePhase::Activating,
                frame: 0,
                time_accum: 0.0,
                cooldown_secs: 0.0,
                cook_elapsed_secs: 0.0,
                cooking_active: false,
                blew_up_in_hand: false,
                post_throw_cooldown: 0.0,
                noammo_debounce: 0.0,
                elapsed_secs: 0.0,
                discrete_fired_this_cycle: false,
                in_hold_loop: false,
            },
            TimelineMode::ThrowableCook(t) => Self {
                phase: TimelinePhase::Activating,
                frame: t.idle_first,
                time_accum: 0.0,
                cooldown_secs: 0.0,
                cook_elapsed_secs: 0.0,
                cooking_active: false,
                blew_up_in_hand: false,
                post_throw_cooldown: 0.0,
                noammo_debounce: 0.0,
                elapsed_secs: 0.0,
                discrete_fired_this_cycle: false,
                in_hold_loop: false,
            },
            TimelineMode::ContinuousCooldown(c) => Self {
                phase: TimelinePhase::Activating,
                frame: 0,
                time_accum: 0.0,
                cooldown_secs: (c.raise_time_ms as f32) / 1000.0,
                cook_elapsed_secs: 0.0,
                cooking_active: false,
                blew_up_in_hand: false,
                post_throw_cooldown: 0.0,
                noammo_debounce: 0.0,
                elapsed_secs: 0.0,
                discrete_fired_this_cycle: false,
                in_hold_loop: false,
            },
        }
    }

    /// Creates a runner already in the `Ready` state (skipping activation delay).
    pub fn new_ready(spec: &TimelineSpec) -> Self {
        let mut r = Self::new(spec);
        match spec.mode {
            TimelineMode::GenericFrame(g) => {
                r.phase = TimelinePhase::Ready;
                r.frame = g.idle_first();
            }
            TimelineMode::ThrowableCook(t) => {
                r.phase = TimelinePhase::Ready;
                r.frame = t.idle_first;
            }
            TimelineMode::ContinuousCooldown(_) => {
                r.phase = TimelinePhase::Ready;
                r.cooldown_secs = 0.0;
            }
            TimelineMode::DiscreteThink(_) => {}
        }
        r
    }

    /// Returns the remaining weapon cooldown in milliseconds.
    #[inline]
    pub fn weapon_time_ms(&self) -> u32 {
        (self.cooldown_secs.max(0.0) * 1000.0).round() as u32
    }

    /// Immediately forces a weapon switch, releasing any currently cooked throwable
    /// per `ChangeWeapon` (`p_weapon.c:178-184`).
    pub fn force_weapon_switch(&mut self, spec: &TimelineSpec) -> Vec<TimelineEvent> {
        let mut events = Vec::new();
        if let TimelineMode::ThrowableCook(t) = spec.mode {
            if self.cooking_active && !self.blew_up_in_hand {
                let (remaining_fuse, speed) = t.compute_throw_params(self.cook_elapsed_secs);
                events.push(TimelineEvent::Thrown {
                    remaining_fuse_secs: remaining_fuse,
                    throw_speed: speed,
                    forced_by_switch: true,
                });
            }
        }
        self.cooking_active = false;
        self.cook_elapsed_secs = 0.0;
        self.blew_up_in_hand = false;
        self.phase = TimelinePhase::Deactivating;
        events.push(TimelineEvent::SwitchedOut);
        events
    }

    /// Advances the timeline by `dt` seconds and returns all emitted events in chronological order.
    pub fn step(
        &mut self,
        spec: &TimelineSpec,
        input: &TimelineInput,
        dt: f32,
    ) -> Vec<TimelineEvent> {
        let mut events = Vec::new();
        if dt <= 0.0 {
            return events;
        }
        self.elapsed_secs += dt;
        if self.noammo_debounce > 0.0 {
            self.noammo_debounce = (self.noammo_debounce - dt).max(0.0);
        }
        if self.post_throw_cooldown > 0.0 {
            self.post_throw_cooldown = (self.post_throw_cooldown - dt).max(0.0);
        }

        let eff_rate = (spec.base_rate_scale * input.rate_scale).max(0.01);

        match spec.mode {
            TimelineMode::DiscreteThink(d) => {
                self.step_discrete(&d, input, dt, eff_rate, &mut events);
            }
            TimelineMode::GenericFrame(g) => {
                self.step_generic(&g, input, dt, eff_rate, &mut events);
            }
            TimelineMode::ThrowableCook(t) => {
                self.step_throwable(&t, input, dt, eff_rate, &mut events);
            }
            TimelineMode::ContinuousCooldown(c) => {
                self.step_continuous(&c, input, dt, eff_rate, &mut events);
            }
        }
        events
    }

    fn step_discrete(
        &mut self,
        d: &DiscreteThinkSpec,
        input: &TimelineInput,
        dt: f32,
        eff_rate: f32,
        events: &mut Vec<TimelineEvent>,
    ) {
        let step_dt = 1.0 / (d.step_hz.max(1.0) * eff_rate);

        // Actor animation / think sequence mode.
        if self.phase == TimelinePhase::ActorRunning {
            let last_frame = d.first_frame + d.frame_count.saturating_sub(1);
            self.time_accum += dt;
            while self.time_accum + 1e-6 >= step_dt {
                self.time_accum -= step_dt;
                if self.frame >= last_frame {
                    if d.auto_loop {
                        self.frame = d.first_frame;
                        events.push(TimelineEvent::SequenceLooped);
                    } else {
                        events.push(TimelineEvent::SequenceFinished);
                        self.phase = TimelinePhase::Ready;
                        break;
                    }
                } else {
                    self.frame += 1;
                }
                events.push(TimelineEvent::FrameEntered(self.frame));
                if let Some(pos) = d.action_frames[..d.action_count as usize]
                    .iter()
                    .position(|&af| af == self.frame)
                {
                    events.push(TimelineEvent::Fire {
                        frame: self.frame,
                        action_index: pos as u8,
                    });
                }
            }
            return;
        }

        if self.cooldown_secs > 0.0 {
            self.cooldown_secs = (self.cooldown_secs - dt).max(0.0);
        }

        // Hold-looping 10 Hz weapons (`player_nail1/2`, `player_light1/2`).
        if let Some((loop_start, loop_end)) = d.hold_loop {
            let want_fire = input.attack_held || input.attack_latched;
            if self.phase == TimelinePhase::Ready {
                if input.want_switch && self.cooldown_secs <= 0.0 {
                    self.phase = TimelinePhase::Deactivating;
                    events.push(TimelineEvent::SwitchedOut);
                    return;
                }
                if want_fire && self.cooldown_secs <= 0.0 {
                    if !input.has_ammo {
                        events.push(TimelineEvent::NoAmmo);
                        return;
                    }
                    self.phase = TimelinePhase::Firing;
                    self.in_hold_loop = true;
                    self.frame = loop_start;
                    self.time_accum = 0.0;
                    events.push(TimelineEvent::FrameEntered(self.frame));
                    events.push(TimelineEvent::Fire {
                        frame: self.frame,
                        action_index: 0,
                    });
                    self.cooldown_secs = d.release_lock_secs / eff_rate;
                }
                return;
            }

            if self.phase == TimelinePhase::Firing {
                self.time_accum += dt;
                while self.time_accum + 1e-6 >= step_dt {
                    self.time_accum -= step_dt;
                    if !input.attack_held {
                        self.phase = TimelinePhase::Ready;
                        self.in_hold_loop = false;
                        // Release lock (`attack_finished = time + 0.2`) already active or ensured.
                        self.cooldown_secs = self.cooldown_secs.max(d.release_lock_secs / eff_rate);
                        break;
                    }
                    if !input.has_ammo {
                        self.phase = TimelinePhase::Ready;
                        self.in_hold_loop = false;
                        events.push(TimelineEvent::NoAmmo);
                        break;
                    }
                    self.frame = if self.frame >= loop_end {
                        loop_start
                    } else {
                        self.frame + 1
                    };
                    let idx = (self.frame.saturating_sub(loop_start)) as u8;
                    events.push(TimelineEvent::FrameEntered(self.frame));
                    events.push(TimelineEvent::Fire {
                        frame: self.frame,
                        action_index: idx,
                    });
                    self.cooldown_secs = d.release_lock_secs / eff_rate;
                }
            }
            return;
        }

        // Single-shot / delayed-frame attack (e.g. Q1 Axe: frame 1 at 0.0s, frame 2 at 0.1s, frame 3 fires at +0.2s).
        let last_frame = d.first_frame + d.frame_count.saturating_sub(1);
        if self.phase == TimelinePhase::Ready {
            if input.want_switch && self.cooldown_secs <= 0.0 {
                self.phase = TimelinePhase::Deactivating;
                events.push(TimelineEvent::SwitchedOut);
                return;
            }
            if (input.attack_held || input.attack_latched) && self.cooldown_secs <= 0.0 {
                if !input.has_ammo {
                    events.push(TimelineEvent::NoAmmo);
                    return;
                }
                self.phase = TimelinePhase::Firing;
                self.frame = d.first_frame;
                self.time_accum = 0.0;
                self.discrete_fired_this_cycle = false;
                self.cooldown_secs = d.refire_secs / eff_rate;
                events.push(TimelineEvent::FrameEntered(self.frame));
                if self.frame == d.fire_frame {
                    self.discrete_fired_this_cycle = true;
                    events.push(TimelineEvent::Fire {
                        frame: self.frame,
                        action_index: 0,
                    });
                }
            }
        }

        if self.phase == TimelinePhase::Firing {
            self.time_accum += dt;
            while self.time_accum + 1e-6 >= step_dt {
                self.time_accum -= step_dt;
                if self.frame >= last_frame {
                    self.phase = TimelinePhase::Ready;
                    self.frame = d.first_frame;
                    events.push(TimelineEvent::SequenceFinished);
                    break;
                }
                self.frame += 1;
                events.push(TimelineEvent::FrameEntered(self.frame));
                if self.frame == d.fire_frame && !self.discrete_fired_this_cycle {
                    self.discrete_fired_this_cycle = true;
                    events.push(TimelineEvent::Fire {
                        frame: self.frame,
                        action_index: 0,
                    });
                }
            }
        }
    }

    fn step_generic(
        &mut self,
        g: &GenericFrameSpec,
        input: &TimelineInput,
        dt: f32,
        eff_rate: f32,
        events: &mut Vec<TimelineEvent>,
    ) {
        let hz = match self.phase {
            TimelinePhase::Activating | TimelinePhase::Deactivating => {
                g.quick_switch_hz.unwrap_or(g.step_hz)
            }
            _ => g.step_hz * eff_rate,
        };
        let step_dt = 1.0 / hz.max(1.0);
        self.time_accum += dt;

        while self.time_accum + 1e-6 >= step_dt {
            self.time_accum -= step_dt;

            match self.phase {
                TimelinePhase::Deactivating => {
                    if self.frame >= g.deactivate_last {
                        events.push(TimelineEvent::SwitchedOut);
                        break;
                    }
                    self.frame += 1;
                    events.push(TimelineEvent::FrameEntered(self.frame));
                }
                TimelinePhase::Activating => {
                    if self.frame >= g.activate_last {
                        self.phase = TimelinePhase::Ready;
                        self.frame = g.idle_first();
                        events.push(TimelineEvent::Activated);
                        events.push(TimelineEvent::FrameEntered(self.frame));
                    } else {
                        self.frame += 1;
                        events.push(TimelineEvent::FrameEntered(self.frame));
                    }
                }
                TimelinePhase::Ready => {
                    if input.want_switch {
                        self.phase = TimelinePhase::Deactivating;
                        self.frame = g.deactivate_first();
                        events.push(TimelineEvent::FrameEntered(self.frame));
                        continue;
                    }
                    if input.attack_held || input.attack_latched {
                        if input.has_ammo {
                            self.phase = TimelinePhase::Firing;
                            self.frame = g.fire_first();
                            events.push(TimelineEvent::FrameEntered(self.frame));
                            self.emit_generic_fire_frame(g, input, events);
                        } else if self.noammo_debounce <= 0.0 {
                            self.noammo_debounce = g.noammo_debounce_secs;
                            events.push(TimelineEvent::NoAmmo);
                        }
                    } else if self.frame >= g.idle_last {
                        self.frame = g.idle_first();
                        events.push(TimelineEvent::FrameEntered(self.frame));
                    } else if g.is_pause_frame(self.frame) && (input.rng_u32 & 15) != 0 {
                        // Paused on idle pause frame per `Weapon_Generic`.
                    } else {
                        self.frame += 1;
                        events.push(TimelineEvent::FrameEntered(self.frame));
                    }
                }
                TimelinePhase::Firing => {
                    // Check hold-loop wrap (e.g. Hyperblaster 12 -> 6, Chaingun 22 -> 15, PlasmaBeam 13 -> 9).
                    let next_frame = self.frame + 1;
                    if let Some((loop_from, loop_to)) = g.hold_loop {
                        if next_frame == loop_from {
                            if input.attack_held && input.has_ammo {
                                self.frame = loop_to;
                                events.push(TimelineEvent::FrameEntered(self.frame));
                                self.emit_generic_fire_frame(g, input, events);
                                continue;
                            } else if !input.has_ammo && input.attack_held {
                                if self.noammo_debounce <= 0.0 {
                                    self.noammo_debounce = g.noammo_debounce_secs;
                                    events.push(TimelineEvent::NoAmmo);
                                }
                                if let Some(spin_down) = g.spin_down_frame {
                                    self.frame = spin_down;
                                    events.push(TimelineEvent::FrameEntered(self.frame));
                                    continue;
                                }
                            }
                        }
                    }

                    // Spin-down skip when releasing fire mid-loop (e.g. Hyperblaster / Plasma Beam).
                    if let (Some((loop_from, loop_to)), Some(spin_down)) =
                        (g.hold_loop, g.spin_down_frame)
                    {
                        if !input.attack_held
                            && self.frame >= loop_to
                            && self.frame < loop_from
                            && self.frame < spin_down
                        {
                            self.frame = spin_down;
                            events.push(TimelineEvent::FrameEntered(self.frame));
                            continue;
                        }
                    }

                    self.frame = next_frame;
                    if self.frame > g.fire_last {
                        self.phase = TimelinePhase::Ready;
                        self.frame = g.idle_first();
                        events.push(TimelineEvent::FrameEntered(self.frame));
                    } else {
                        events.push(TimelineEvent::FrameEntered(self.frame));
                        self.emit_generic_fire_frame(g, input, events);
                    }
                }
                TimelinePhase::Cooking | TimelinePhase::ActorRunning => {
                    self.phase = TimelinePhase::Ready;
                    self.frame = g.idle_first();
                }
            }
        }
    }

    fn emit_generic_fire_frame(
        &mut self,
        g: &GenericFrameSpec,
        input: &TimelineInput,
        events: &mut Vec<TimelineEvent>,
    ) {
        if g.charge_frame == Some(self.frame) {
            events.push(TimelineEvent::Charge { frame: self.frame });
        }
        if let Some(action_index) = g.fire_action_index(self.frame) {
            if input.has_ammo {
                events.push(TimelineEvent::Fire {
                    frame: self.frame,
                    action_index,
                });
            } else if self.noammo_debounce <= 0.0 {
                self.noammo_debounce = g.noammo_debounce_secs;
                events.push(TimelineEvent::NoAmmo);
            }
        }
    }

    fn step_throwable(
        &mut self,
        t: &ThrowableCookSpec,
        input: &TimelineInput,
        dt: f32,
        eff_rate: f32,
        events: &mut Vec<TimelineEvent>,
    ) {
        let hz = match self.phase {
            TimelinePhase::Activating | TimelinePhase::Deactivating => {
                t.quick_switch_hz.unwrap_or(t.step_hz)
            }
            _ => t.step_hz * eff_rate,
        };
        let step_dt = 1.0 / hz.max(1.0);
        self.time_accum += dt;

        while self.time_accum + 1e-6 >= step_dt {
            self.time_accum -= step_dt;

            if input.want_switch && self.phase == TimelinePhase::Ready {
                self.phase = TimelinePhase::Deactivating;
                events.push(TimelineEvent::SwitchedOut);
                break;
            }

            match self.phase {
                TimelinePhase::Activating => {
                    self.phase = TimelinePhase::Ready;
                    self.frame = t.idle_first;
                    events.push(TimelineEvent::Activated);
                    events.push(TimelineEvent::FrameEntered(self.frame));
                }
                TimelinePhase::Ready => {
                    if input.attack_held || input.attack_latched {
                        if input.has_ammo {
                            self.phase = TimelinePhase::Firing;
                            self.frame = t.throw_first;
                            self.cooking_active = false;
                            self.cook_elapsed_secs = 0.0;
                            self.blew_up_in_hand = false;
                            events.push(TimelineEvent::FrameEntered(self.frame));
                        } else if self.noammo_debounce <= 0.0 {
                            self.noammo_debounce = t.noammo_debounce_secs;
                            events.push(TimelineEvent::NoAmmo);
                        }
                    } else if t.is_pause_frame(self.frame) && (input.rng_u32 & 15) != 0 {
                        // Idle pause frame.
                    } else {
                        self.frame += 1;
                        if self.frame > t.idle_last {
                            self.frame = t.idle_first;
                        }
                        events.push(TimelineEvent::FrameEntered(self.frame));
                    }
                }
                TimelinePhase::Firing | TimelinePhase::Cooking => {
                    if self.frame == t.cook_sound_frame {
                        events.push(TimelineEvent::CookSound { frame: self.frame });
                    }

                    if self.frame == t.cook_frame {
                        if !self.cooking_active {
                            self.cooking_active = true;
                            self.cook_elapsed_secs = 0.0;
                            self.phase = TimelinePhase::Cooking;
                            events.push(TimelineEvent::CookStarted { frame: self.frame });
                        } else {
                            self.cook_elapsed_secs += step_dt;
                        }

                        if t.explodes_in_hand
                            && !self.blew_up_in_hand
                            && self.cook_elapsed_secs + 1e-5 >= t.cook_duration_secs
                        {
                            self.blew_up_in_hand = true;
                            self.post_throw_cooldown = t.post_throw_cooldown_secs;
                            events.push(TimelineEvent::ExplodedInHand);
                        }

                        if input.attack_held {
                            continue;
                        }

                        if self.blew_up_in_hand {
                            if self.post_throw_cooldown <= 0.0 {
                                self.frame = t.throw_last;
                                self.blew_up_in_hand = false;
                                self.cooking_active = false;
                                self.phase = TimelinePhase::Firing;
                                events.push(TimelineEvent::FrameEntered(self.frame));
                            }
                            continue;
                        }
                    }

                    if self.frame == t.throw_frame && self.cooking_active {
                        let (remaining_fuse, speed) =
                            t.compute_throw_params(self.cook_elapsed_secs);
                        self.cooking_active = false;
                        self.post_throw_cooldown = t.post_throw_cooldown_secs;
                        events.push(TimelineEvent::Thrown {
                            remaining_fuse_secs: remaining_fuse,
                            throw_speed: speed,
                            forced_by_switch: false,
                        });
                    }

                    if self.frame == t.throw_last && self.post_throw_cooldown > 0.0 {
                        continue;
                    }

                    self.frame += 1;
                    if self.frame > t.throw_last {
                        self.cooking_active = false;
                        self.cook_elapsed_secs = 0.0;
                        self.phase = TimelinePhase::Ready;
                        self.frame = t.idle_first;
                    }
                    events.push(TimelineEvent::FrameEntered(self.frame));
                }
                TimelinePhase::Deactivating => {
                    events.push(TimelineEvent::SwitchedOut);
                    break;
                }
                TimelinePhase::ActorRunning => {
                    self.phase = TimelinePhase::Ready;
                }
            }
        }
    }

    fn step_continuous(
        &mut self,
        c: &ContinuousCooldownSpec,
        input: &TimelineInput,
        dt: f32,
        eff_rate: f32,
        events: &mut Vec<TimelineEvent>,
    ) {
        if self.cooldown_secs > 0.0 {
            self.cooldown_secs = (self.cooldown_secs - dt).max(0.0);
        }

        // Can switch when ready or lowering/raising (not mid-firing cooldown).
        if input.want_switch
            && (self.cooldown_secs <= 0.0 || self.phase != TimelinePhase::Firing)
            && self.phase != TimelinePhase::Deactivating
        {
            self.phase = TimelinePhase::Deactivating;
            self.cooldown_secs = (c.drop_time_ms as f32) / 1000.0;
        }

        if self.cooldown_secs > 0.0 {
            return;
        }

        match self.phase {
            TimelinePhase::Deactivating => {
                events.push(TimelineEvent::SwitchedOut);
                return;
            }
            TimelinePhase::Activating => {
                self.phase = TimelinePhase::Ready;
                events.push(TimelineEvent::Activated);
                return;
            }
            _ => {}
        }

        if !(input.attack_held || input.attack_latched) {
            self.cooldown_secs = 0.0;
            self.phase = TimelinePhase::Ready;
            return;
        }

        // Contact-only continuous beam (e.g. Q3 Gauntlet: 0ms on miss, addTime on hit).
        if c.contact_only_fire && !input.contact_hit {
            self.cooldown_secs = 0.0;
            self.phase = TimelinePhase::Ready;
            return;
        }

        self.phase = TimelinePhase::Firing;

        if !input.has_ammo {
            self.cooldown_secs += (c.noammo_penalty_ms as f32) / 1000.0;
            events.push(TimelineEvent::NoAmmo);
            return;
        }

        let add_secs = ((c.add_time_ms as f32) / eff_rate) / 1000.0;
        self.cooldown_secs += add_secs;
        events.push(TimelineEvent::Fire {
            frame: self.frame,
            action_index: 0,
        });
    }
}

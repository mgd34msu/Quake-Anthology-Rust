// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 generic weapon frame stepping. Port of
//! `src/content/q2/foundation/weapons/generic-frame.ts` (p_weapon.c classic
//! and rerelease frame continuation). Host side effects go through a trait.

use crate::q2_grapple::{FramePhase, GenericFrameState};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GenericDefinition {
    pub name: &'static str,
    pub activate_last: i32,
    pub fire_last: i32,
    pub idle_last: i32,
    pub deactivate_last: i32,
    pub pauses: &'static [i32],
    pub fires: &'static [i32],
    pub quantity: i32,
    pub repeating: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClassicInput {
    pub attack: bool,
    pub change_requested: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RereleaseInput {
    pub attack: bool,
    pub change_requested: bool,
    pub now: f64,
    pub frame_seconds: f64,
    pub instant_switch: bool,
    pub holster: bool,
    pub weapon_thunk: bool,
}

pub trait FrameHooks {
    fn random(&self) -> f64;
    fn ammo(&self) -> i32;
    fn no_ammo(&mut self);
    fn fire(&mut self, buffered: bool);
    fn change_weapon(&mut self);
    fn reverse_animation(&mut self);
    fn attack_animation(&mut self);
    fn powerup_sound(&mut self);
    fn animation_time(&self) -> f64;
    fn prepare_drop(&mut self) {}
}

/// Millisecond-rounded time sum.
pub fn millisecond_sum(time: f64, seconds: f64) -> f64 {
    ((time * 1000.0).round() + (seconds * 1000.0).round()) / 1000.0
}

/// Port of `stepQ2ClassicFrame`.
pub fn step_classic_frame(
    state: &mut GenericFrameState,
    d: GenericDefinition,
    input: ClassicInput,
    hooks: &mut impl FrameHooks,
) {
    let idle_first = d.fire_last + 1;
    if state.phase == FramePhase::Dropping {
        if state.frame == d.deactivate_last {
            hooks.change_weapon();
            return;
        }
        if d.deactivate_last - state.frame == 4 {
            hooks.reverse_animation();
        }
        state.frame += 1;
        return;
    }
    if state.phase == FramePhase::Activating {
        if state.frame == d.activate_last {
            state.phase = FramePhase::Ready;
            state.frame = idle_first;
        } else {
            state.frame += 1;
        }
        return;
    }
    if input.change_requested && state.phase != FramePhase::Firing {
        state.phase = FramePhase::Dropping;
        state.frame = d.idle_last + 1;
        if d.deactivate_last - state.frame < 4 {
            hooks.reverse_animation();
        }
        return;
    }
    if state.phase == FramePhase::Ready {
        if input.attack || state.latched_attack {
            state.latched_attack = false;
            if hooks.ammo() < d.quantity {
                hooks.no_ammo();
                return;
            }
            state.frame = d.activate_last + 1;
            state.phase = FramePhase::Firing;
            hooks.attack_animation();
        } else {
            if state.frame == d.idle_last {
                state.frame = idle_first;
                return;
            }
            if d.pauses.contains(&state.frame) && (hooks.random() * 16.0).floor() as i32 != 0 {
                return;
            }
            state.frame += 1;
            return;
        }
    }
    if state.phase == FramePhase::Firing {
        if d.fires.contains(&state.frame) {
            state.source_firing = true;
            hooks.powerup_sound();
            hooks.fire(false);
        } else {
            state.frame += 1;
        }
        if state.frame == idle_first + 1 {
            state.phase = FramePhase::Ready;
        }
    }
}

/// Port of `stepQ2RereleaseFrame`. `full` carries the rerelease timing
/// fields (think time, fire finished/buffered, last firing time).
pub fn step_rerelease_frame(
    state: &mut GenericFrameState,
    timing: &mut RereleaseTiming,
    d: GenericDefinition,
    input: RereleaseInput,
    hooks: &mut impl FrameHooks,
) {
    let now = input.now;
    let idle_first = d.fire_last + 1;
    let idle_last = if d.name == "bfg" { 54 } else { d.idle_last };
    if state.phase == FramePhase::Dropping {
        if timing.think_time <= now {
            if state.frame == d.deactivate_last {
                hooks.change_weapon();
                return;
            }
            if d.deactivate_last - state.frame == 4 {
                hooks.reverse_animation();
            }
            state.frame += 1;
            timing.think_time = millisecond_sum(now, hooks.animation_time());
        }
        return;
    }
    #[allow(clippy::collapsible_if)]
    if state.phase == FramePhase::Activating {
        if timing.think_time <= now || input.instant_switch {
            timing.think_time = millisecond_sum(now, hooks.animation_time());
            if state.frame == d.activate_last || input.instant_switch {
                state.phase = FramePhase::Ready;
                state.frame = idle_first;
                timing.fire_buffered = false;
                timing.fire_finished = if input.instant_switch {
                    0.0
                } else {
                    millisecond_sum(now, hooks.animation_time())
                };
            } else {
                state.frame += 1;
            }
            return;
        }
    }
    if (input.change_requested || (!input.instant_switch && input.holster))
        && state.phase != FramePhase::Firing
    {
        if input.instant_switch || timing.think_time <= now {
            hooks.prepare_drop();
            state.phase = FramePhase::Dropping;
            if input.instant_switch {
                hooks.change_weapon();
                return;
            }
            state.frame = idle_last + 1;
            if d.deactivate_last - state.frame < 4 {
                hooks.reverse_animation();
            }
            timing.think_time = millisecond_sum(now, hooks.animation_time());
        }
        return;
    }
    if state.phase == FramePhase::Ready {
        if (timing.fire_buffered || state.latched_attack || input.attack)
            && timing.fire_finished <= now
        {
            state.latched_attack = false;
            timing.think_time = now;
            if hooks.ammo() < d.quantity {
                hooks.no_ammo();
                return;
            }
            state.phase = FramePhase::Firing;
            timing.last_firing_time = millisecond_sum(now, 2.5);
            if !d.repeating {
                state.frame = d.activate_last + 1;
                timing.fire_buffered = false;
                timing.think_time = millisecond_sum(
                    timing.think_time,
                    (if input.weapon_thunk {
                        input.frame_seconds
                    } else {
                        0.0
                    }) + hooks.animation_time(),
                );
                timing.fire_finished = millisecond_sum(now, hooks.animation_time());
                if d.fires.contains(&state.frame) {
                    hooks.powerup_sound();
                    hooks.fire(false);
                }
                hooks.attack_animation();
                return;
            }
        } else if timing.think_time <= now {
            timing.think_time = millisecond_sum(now, hooks.animation_time());
            if state.frame == idle_last {
                state.frame = idle_first;
                return;
            }
            if !d.pauses.contains(&state.frame) || (hooks.random() * 16.0).floor() as i32 == 0 {
                state.frame += 1;
            }
            return;
        }
    }
    if state.phase == FramePhase::Firing && timing.think_time <= now {
        timing.last_firing_time = millisecond_sum(now, 2.5);
        if !d.repeating {
            state.frame += 1;
        }
        timing.fire_finished = millisecond_sum(now, hooks.animation_time());
        let buffered = timing.fire_buffered;
        timing.fire_buffered = false;
        if d.repeating {
            hooks.fire(buffered);
        } else if d.fires.contains(&state.frame) && !(d.name == "shotgun" && state.frame == 9) {
            hooks.powerup_sound();
            hooks.fire(buffered);
        }
        if state.frame == idle_first {
            state.phase = FramePhase::Ready;
            timing.fire_buffered = false;
        }
        timing.think_time = millisecond_sum(
            now,
            hooks.animation_time()
                + if d.repeating && input.weapon_thunk {
                    input.frame_seconds
                } else {
                    0.0
                },
        );
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RereleaseTiming {
    pub think_time: f64,
    pub fire_finished: f64,
    pub fire_buffered: bool,
    pub last_firing_time: f64,
}

#[cfg(test)]
mod frame_tests {
    use super::*;

    #[derive(Debug, PartialEq)]
    struct Rec {
        random: f64,
        ammo: i32,
        fired: Vec<bool>,
        changed: bool,
        reversed: bool,
        attacked: bool,
        powered: bool,
        no_ammo: bool,
    }

    impl FrameHooks for Rec {
        fn random(&self) -> f64 {
            self.random
        }
        fn ammo(&self) -> i32 {
            self.ammo
        }
        fn no_ammo(&mut self) {
            self.no_ammo = true;
        }
        fn fire(&mut self, buffered: bool) {
            self.fired.push(buffered);
        }
        fn change_weapon(&mut self) {
            self.changed = true;
        }
        fn reverse_animation(&mut self) {
            self.reversed = true;
        }
        fn attack_animation(&mut self) {
            self.attacked = true;
        }
        fn powerup_sound(&mut self) {
            self.powered = true;
        }
        fn animation_time(&self) -> f64 {
            0.1
        }
    }

    fn def() -> GenericDefinition {
        GenericDefinition {
            name: "blaster",
            activate_last: 5,
            fire_last: 9,
            idle_last: 31,
            deactivate_last: 36,
            pauses: &[10, 18, 27],
            fires: &[6],
            quantity: 1,
            repeating: false,
        }
    }

    fn rec() -> Rec {
        Rec {
            random: 0.5,
            ammo: 10,
            fired: vec![],
            changed: false,
            reversed: false,
            attacked: false,
            powered: false,
            no_ammo: false,
        }
    }

    #[test]
    fn classic_cases() {
        let d = def();
        // activating finishes to ready at idleFirst
        let mut state = GenericFrameState {
            phase: FramePhase::Activating,
            frame: 5,
            latched_attack: false,
            source_firing: false,
        };
        let mut hooks = rec();
        step_classic_frame(
            &mut state,
            d,
            ClassicInput {
                attack: false,
                change_requested: false,
            },
            &mut hooks,
        );
        assert_eq!((state.phase, state.frame), (FramePhase::Ready, 10));
        // ready + attack -> firing at activateLast+1; the host classic
        // fire() advances the frame past the fire frame within the same tick
        step_classic_frame(
            &mut state,
            d,
            ClassicInput {
                attack: true,
                change_requested: false,
            },
            &mut hooks,
        );
        assert_eq!((state.phase, state.frame), (FramePhase::Firing, 6));
        assert!(hooks.attacked);
        assert_eq!(hooks.fired, [false]);
        state.frame += 1;
        // frame 7: not a fire frame; the stepper advances it freely
        step_classic_frame(
            &mut state,
            d,
            ClassicInput {
                attack: false,
                change_requested: false,
            },
            &mut hooks,
        );
        assert_eq!(hooks.fired, [false]);
        assert!(state.source_firing);
        assert_eq!(state.frame, 8);
        // walk to end of firing: 8..10 -> ready at idleFirst+1=11
        for _ in 0..3 {
            step_classic_frame(
                &mut state,
                d,
                ClassicInput {
                    attack: false,
                    change_requested: false,
                },
                &mut hooks,
            );
        }
        assert_eq!((state.phase, state.frame), (FramePhase::Ready, 11));
        // dropping finishes at deactivateLast -> changeWeapon
        let mut state = GenericFrameState {
            phase: FramePhase::Dropping,
            frame: 36,
            latched_attack: false,
            source_firing: false,
        };
        let mut hooks = rec();
        step_classic_frame(
            &mut state,
            d,
            ClassicInput {
                attack: false,
                change_requested: false,
            },
            &mut hooks,
        );
        assert!(hooks.changed);
        // empty gun: no ammo path
        let mut state = GenericFrameState {
            phase: FramePhase::Ready,
            frame: 10,
            latched_attack: false,
            source_firing: false,
        };
        let mut hooks = Rec { ammo: 0, ..rec() };
        step_classic_frame(
            &mut state,
            d,
            ClassicInput {
                attack: true,
                change_requested: false,
            },
            &mut hooks,
        );
        assert!(hooks.no_ammo && state.phase == FramePhase::Ready);
    }

    #[test]
    fn rerelease_cases() {
        assert!((millisecond_sum(0.1, 0.2) - 0.3).abs() < 1e-9);
        let d = def();
        let input = RereleaseInput {
            attack: true,
            change_requested: false,
            now: 0.0,
            frame_seconds: 0.1,
            instant_switch: false,
            holster: false,
            weapon_thunk: false,
        };
        // ready and cooled down: fires at activateLast+1
        let mut state = GenericFrameState {
            phase: FramePhase::Ready,
            frame: 10,
            latched_attack: false,
            source_firing: false,
        };
        let mut timing = RereleaseTiming::default();
        let mut hooks = rec();
        step_rerelease_frame(&mut state, &mut timing, d, input, &mut hooks);
        assert_eq!((state.phase, state.frame), (FramePhase::Firing, 6));
        assert!(hooks.attacked);
        // bfg idle last is 54
        let bfg = GenericDefinition {
            name: "bfg",
            ..def()
        };
        let mut state = GenericFrameState {
            phase: FramePhase::Ready,
            frame: 54,
            latched_attack: false,
            source_firing: false,
        };
        let mut timing = RereleaseTiming {
            think_time: 0.0,
            ..Default::default()
        };
        let mut hooks = rec();
        step_rerelease_frame(
            &mut state,
            &mut timing,
            bfg,
            RereleaseInput {
                attack: false,
                ..input
            },
            &mut hooks,
        );
        assert_eq!(state.frame, 10);
    }
}

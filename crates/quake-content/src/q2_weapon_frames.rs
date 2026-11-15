// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 generic weapon frame steppers.
//! Port of `src/content/q2/foundation/weapons/generic-frame.ts`
//! (`stepQ2ClassicFrame`, `stepQ2RereleaseFrame`, `millisecondSum`):
//! activating/ready/firing/dropping transitions over the base definitions.

use crate::q2_weapon_definitions::Q2WeaponDefinition;

/// Weapon phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponPhase {
    Activating,
    Ready,
    Firing,
    Dropping,
}

/// Generic frame state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2GenericFrameState {
    pub phase: WeaponPhase,
    pub frame: i32,
    pub latched_attack: bool,
    pub source_firing: bool,
    pub think_time: f64,
    pub fire_finished: f64,
    pub fire_buffered: bool,
    pub last_firing_time: f64,
}

impl Default for Q2GenericFrameState {
    fn default() -> Self {
        Self {
            phase: WeaponPhase::Activating,
            frame: 0,
            latched_attack: false,
            source_firing: false,
            think_time: 0.0,
            fire_finished: 0.0,
            fire_buffered: false,
            last_firing_time: 0.0,
        }
    }
}

/// Classic frame input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q2ClassicFrameInput {
    pub attack: bool,
    pub change_requested: bool,
}

/// Rerelease frame input.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2RereleaseFrameInput {
    pub attack: bool,
    pub change_requested: bool,
    pub now: f64,
    pub frame_seconds: f64,
    pub instant_switch: bool,
    pub holster: bool,
    pub weapon_thunk: bool,
}

/// Frame hooks (host behavior).
pub trait WeaponFrameHooks {
    fn random(&mut self) -> f64;
    fn ammo(&mut self) -> i32;
    fn no_ammo(&mut self) -> FrameEffect;
    fn fire(&mut self, buffered: bool) -> FrameEffect;
    fn change_weapon(&mut self) -> FrameEffect;
    fn reverse_animation(&mut self) -> FrameEffect;
    fn attack_animation(&mut self) -> FrameEffect;
    fn powerup_sound(&mut self) -> FrameEffect;
}

/// Rerelease hooks.
pub trait RereleaseFrameHooks: WeaponFrameHooks {
    fn animation_time(&mut self) -> f64;
    fn prepare_drop(&mut self) -> FrameEffect;
}

/// Terminal effect of a stepper call that returned early.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameEffect {
    Continue,
    ChangedWeapon,
    Fired,
    NoAmmo,
}

/// `millisecondSum`.
pub fn millisecond_sum(time: f64, seconds: f64) -> f64 {
    ((time * 1000.0).round() + (seconds * 1000.0).round()) / 1000.0
}

/// `stepQ2ClassicFrame`.
pub fn step_q2_classic_frame(
    state: &mut Q2GenericFrameState,
    d: &Q2WeaponDefinition,
    input: &Q2ClassicFrameInput,
    hooks: &mut dyn WeaponFrameHooks,
) -> FrameEffect {
    let idle_first = d.fire_last + 1;
    if state.phase == WeaponPhase::Dropping {
        if state.frame == d.deactivate_last {
            return hooks.change_weapon();
        }
        if d.deactivate_last - state.frame == 4 {
            hooks.reverse_animation();
        }
        state.frame += 1;
        return FrameEffect::Continue;
    }
    if state.phase == WeaponPhase::Activating {
        if state.frame == d.activate_last {
            state.phase = WeaponPhase::Ready;
            state.frame = idle_first;
        } else {
            state.frame += 1;
        }
        return FrameEffect::Continue;
    }
    if input.change_requested && state.phase != WeaponPhase::Firing {
        state.phase = WeaponPhase::Dropping;
        state.frame = d.idle_last + 1;
        if d.deactivate_last - state.frame < 4 {
            hooks.reverse_animation();
        }
        return FrameEffect::Continue;
    }
    if state.phase == WeaponPhase::Ready {
        if input.attack || state.latched_attack {
            state.latched_attack = false;
            if hooks.ammo() < d.quantity {
                return hooks.no_ammo();
            }
            state.frame = d.activate_last + 1;
            state.phase = WeaponPhase::Firing;
            hooks.attack_animation();
        } else {
            if state.frame == d.idle_last {
                state.frame = idle_first;
                return FrameEffect::Continue;
            }
            if d.pauses.contains(&state.frame) && (hooks.random() * 16.0).floor() != 0.0 {
                return FrameEffect::Continue;
            }
            state.frame += 1;
            return FrameEffect::Continue;
        }
    }
    if state.phase == WeaponPhase::Firing {
        if d.fires.contains(&state.frame) {
            state.source_firing = true;
            hooks.powerup_sound();
            hooks.fire(false);
        } else {
            state.frame += 1;
        }
        if state.frame == idle_first + 1 {
            state.phase = WeaponPhase::Ready;
        }
    }
    FrameEffect::Continue
}

/// `stepQ2RereleaseFrame`.
pub fn step_q2_rerelease_frame(
    state: &mut Q2GenericFrameState,
    d: &Q2WeaponDefinition,
    input: &Q2RereleaseFrameInput,
    hooks: &mut dyn RereleaseFrameHooks,
) -> FrameEffect {
    let now = input.now;
    let idle_first = d.fire_last + 1;
    let idle_last = if d.name == "bfg" { 54 } else { d.idle_last };
    if state.phase == WeaponPhase::Dropping {
        if state.think_time <= now {
            if state.frame == d.deactivate_last {
                return hooks.change_weapon();
            }
            if d.deactivate_last - state.frame == 4 {
                hooks.reverse_animation();
            }
            state.frame += 1;
            let animation = hooks.animation_time();
            state.think_time = millisecond_sum(now, animation);
        }
        return FrameEffect::Continue;
    }
    if state.phase == WeaponPhase::Activating {
        if state.think_time <= now || input.instant_switch {
            let animation = hooks.animation_time();
            state.think_time = millisecond_sum(now, animation);
            if state.frame == d.activate_last || input.instant_switch {
                state.phase = WeaponPhase::Ready;
                state.frame = idle_first;
                state.fire_buffered = false;
                let animation = hooks.animation_time();
                state.fire_finished = if input.instant_switch {
                    0.0
                } else {
                    millisecond_sum(now, animation)
                };
            } else {
                state.frame += 1;
            }
            return FrameEffect::Continue;
        }
    }
    if (input.change_requested || (!input.instant_switch && input.holster))
        && state.phase != WeaponPhase::Firing
    {
        if input.instant_switch || state.think_time <= now {
            hooks.prepare_drop();
            state.phase = WeaponPhase::Dropping;
            if input.instant_switch {
                return hooks.change_weapon();
            }
            state.frame = idle_last + 1;
            if d.deactivate_last - state.frame < 4 {
                hooks.reverse_animation();
            }
            let animation = hooks.animation_time();
            state.think_time = millisecond_sum(now, animation);
        }
        return FrameEffect::Continue;
    }
    if state.phase == WeaponPhase::Ready {
        if (state.fire_buffered || state.latched_attack || input.attack)
            && state.fire_finished <= now
        {
            state.latched_attack = false;
            state.think_time = now;
            if hooks.ammo() < d.quantity {
                return hooks.no_ammo();
            }
            state.phase = WeaponPhase::Firing;
            state.last_firing_time = millisecond_sum(now, 2.5);
            if !d.repeating {
                state.frame = d.activate_last + 1;
                state.fire_buffered = false;
                let thunk_part = if input.weapon_thunk { input.frame_seconds } else { 0.0 };
                let animation = hooks.animation_time();
                state.think_time = millisecond_sum(state.think_time, thunk_part + animation);
                let animation = hooks.animation_time();
                state.fire_finished = millisecond_sum(now, animation);
                if d.fires.contains(&state.frame) {
                    hooks.powerup_sound();
                    hooks.fire(false);
                }
                hooks.attack_animation();
                return FrameEffect::Continue;
            }
        } else if state.think_time <= now {
            let animation = hooks.animation_time();
            state.think_time = millisecond_sum(now, animation);
            if state.frame == idle_last {
                state.frame = idle_first;
                return FrameEffect::Continue;
            }
            if !d.pauses.contains(&state.frame) || (hooks.random() * 16.0).floor() == 0.0 {
                state.frame += 1;
            }
            return FrameEffect::Continue;
        }
    }
    if state.phase == WeaponPhase::Firing && state.think_time <= now {
        state.last_firing_time = millisecond_sum(now, 2.5);
        if !d.repeating {
            state.frame += 1;
        }
        let animation = hooks.animation_time();
        state.fire_finished = millisecond_sum(now, animation);
        let buffered = state.fire_buffered;
        state.fire_buffered = false;
        if d.repeating {
            hooks.fire(buffered);
        } else if d.fires.contains(&state.frame)
            && !(d.name == "shotgun" && state.frame == 9)
        {
            hooks.powerup_sound();
            hooks.fire(buffered);
        }
        if state.frame == idle_first {
            state.phase = WeaponPhase::Ready;
            state.fire_buffered = false;
        }
        let extra = if d.repeating && input.weapon_thunk {
            input.frame_seconds
        } else {
            0.0
        };
        let animation = hooks.animation_time();
        state.think_time = millisecond_sum(now, animation + extra);
    }
    FrameEffect::Continue
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::q2_weapon_definitions::q2_weapon_definition;

    struct Stub {
        ammo: i32,
        random: f64,
        events: Vec<&'static str>,
    }

    impl WeaponFrameHooks for Stub {
        fn random(&mut self) -> f64 {
            self.random
        }
        fn ammo(&mut self) -> i32 {
            self.ammo
        }
        fn no_ammo(&mut self) -> FrameEffect {
            self.events.push("no_ammo");
            FrameEffect::NoAmmo
        }
        fn fire(&mut self, _buffered: bool) -> FrameEffect {
            self.events.push("fire");
            FrameEffect::Fired
        }
        fn change_weapon(&mut self) -> FrameEffect {
            self.events.push("change");
            FrameEffect::ChangedWeapon
        }
        fn reverse_animation(&mut self) -> FrameEffect {
            self.events.push("reverse");
            FrameEffect::Continue
        }
        fn attack_animation(&mut self) -> FrameEffect {
            self.events.push("attack_anim");
            FrameEffect::Continue
        }
        fn powerup_sound(&mut self) -> FrameEffect {
            FrameEffect::Continue
        }
    }

    impl RereleaseFrameHooks for Stub {
        fn animation_time(&mut self) -> f64 {
            0.1
        }
        fn prepare_drop(&mut self) -> FrameEffect {
            self.events.push("prepare_drop");
            FrameEffect::Continue
        }
    }

    fn stub() -> Stub {
        Stub { ammo: 10, random: 0.0, events: Vec::new() }
    }

    #[test]
    fn classic_activating_then_ready() {
        let d = q2_weapon_definition("blaster").unwrap();
        let mut state = Q2GenericFrameState { phase: WeaponPhase::Activating, frame: 0, ..Default::default() };
        let mut hooks = stub();
        let input = Q2ClassicFrameInput { attack: false, change_requested: false };
        step_q2_classic_frame(&mut state, d, &input, &mut hooks);
        assert_eq!(state.frame, 1);
        state.frame = d.activate_last;
        step_q2_classic_frame(&mut state, d, &input, &mut hooks);
        assert_eq!(state.phase, WeaponPhase::Ready);
        assert_eq!(state.frame, d.fire_last + 1);
    }

    #[test]
    fn classic_attack_fires_and_readies() {
        let d = q2_weapon_definition("blaster").unwrap();
        let mut state = Q2GenericFrameState {
            phase: WeaponPhase::Ready,
            frame: d.fire_last + 1,
            ..Default::default()
        };
        let mut hooks = stub();
        let input = Q2ClassicFrameInput { attack: true, change_requested: false };
        step_q2_classic_frame(&mut state, d, &input, &mut hooks);
        assert_eq!(state.phase, WeaponPhase::Firing);
        assert_eq!(state.frame, d.activate_last + 1);
        assert!(hooks.events.contains(&"attack_anim"));
        // Fire frames hold the frame (the host hook advances); non-fire frames
        // increment, and reaching idleFirst+1 returns to ready.
        let idle = Q2ClassicFrameInput { attack: false, change_requested: false };
        step_q2_classic_frame(&mut state, d, &idle, &mut hooks);
        assert!(hooks.events.contains(&"fire"));
        assert_eq!(state.frame, d.fires[0]);
        state.frame = d.fire_last + 1;
        step_q2_classic_frame(&mut state, d, &idle, &mut hooks);
        assert_eq!(state.phase, WeaponPhase::Ready);
    }

    #[test]
    fn classic_no_ammo_and_drop() {
        let d = q2_weapon_definition("shotgun").unwrap();
        let mut state = Q2GenericFrameState {
            phase: WeaponPhase::Ready,
            frame: d.fire_last + 1,
            ..Default::default()
        };
        let mut hooks = Stub { ammo: 0, random: 0.0, events: Vec::new() };
        let input = Q2ClassicFrameInput { attack: true, change_requested: false };
        assert_eq!(step_q2_classic_frame(&mut state, d, &input, &mut hooks), FrameEffect::NoAmmo);
        // Dropping at deactivateLast changes the weapon.
        state.phase = WeaponPhase::Dropping;
        state.frame = d.deactivate_last;
        let input = Q2ClassicFrameInput { attack: false, change_requested: false };
        assert_eq!(step_q2_classic_frame(&mut state, d, &input, &mut hooks), FrameEffect::ChangedWeapon);
    }

    #[test]
    fn millisecond_sum_rounds() {
        assert_eq!(millisecond_sum(1.0, 0.1), 1.1);
    }

    #[test]
    fn rerelease_instant_switch_drops() {
        let d = q2_weapon_definition("bfg").unwrap();
        let mut state = Q2GenericFrameState { phase: WeaponPhase::Ready, frame: 0, think_time: 1.0, ..Default::default() };
        let mut hooks = stub();
        let input = Q2RereleaseFrameInput {
            attack: false,
            change_requested: true,
            now: 2.0,
            frame_seconds: 0.1,
            instant_switch: true,
            holster: false,
            weapon_thunk: false,
        };
        assert_eq!(
            step_q2_rerelease_frame(&mut state, d, &input, &mut hooks),
            FrameEffect::ChangedWeapon
        );
    }
}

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

/// `stepQ2ClassicFrame` with explicit `fast_switch` (`lmctf60/p_weapon.c:456-458,474-479,575-601`).
/// When `fast_switch` is true: activation jumps straight to `activate_last`, dropping calls
/// `change_weapon()` immediately, and `change_requested` switches even during `WeaponPhase::Firing`.
/// Also checks post-fire `ammo < d.quantity` at the end of `WeaponPhase::Firing` to trigger `no_ammo()`.
pub fn step_q2_classic_frame_fast_switch(
    state: &mut Q2GenericFrameState,
    d: &Q2WeaponDefinition,
    input: &Q2ClassicFrameInput,
    fast_switch: bool,
    hooks: &mut dyn WeaponFrameHooks,
) -> FrameEffect {
    let idle_first = d.fire_last + 1;
    if state.phase == WeaponPhase::Dropping {
        if state.frame == d.deactivate_last || fast_switch {
            return hooks.change_weapon();
        }
        if d.deactivate_last - state.frame == 4 {
            hooks.reverse_animation();
        }
        state.frame += 1;
        return FrameEffect::Continue;
    }
    if state.phase == WeaponPhase::Activating {
        if fast_switch {
            state.frame = d.activate_last;
        }
        if state.frame == d.activate_last {
            state.phase = WeaponPhase::Ready;
            state.frame = idle_first;
        } else {
            state.frame += 1;
        }
        return FrameEffect::Continue;
    }
    if input.change_requested && (state.phase != WeaponPhase::Firing || fast_switch) {
        if fast_switch {
            state.phase = WeaponPhase::Dropping;
            return hooks.change_weapon();
        }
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
            if d.quantity > 0 && hooks.ammo() < d.quantity {
                return hooks.no_ammo();
            }
        }
    }
    FrameEffect::Continue
}

/// `stepQ2ClassicFrame` (delegates to [`step_q2_classic_frame_fast_switch`] with `fast_switch = false`).
pub fn step_q2_classic_frame(
    state: &mut Q2GenericFrameState,
    d: &Q2WeaponDefinition,
    input: &Q2ClassicFrameInput,
    hooks: &mut dyn WeaponFrameHooks,
) -> FrameEffect {
    step_q2_classic_frame_fast_switch(state, d, input, false, hooks)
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
    if state.phase == WeaponPhase::Activating && (state.think_time <= now || input.instant_switch) {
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
                let thunk_part = if input.weapon_thunk {
                    input.frame_seconds
                } else {
                    0.0
                };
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
        } else if d.fires.contains(&state.frame) && !(d.name == "shotgun" && state.frame == 9) {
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

    #[test]
    fn fast_switch_and_post_fire_no_ammo() {
        struct Hooks {
            ammo: i32,
            changed: bool,
            no_ammo: bool,
            fired: bool,
        }
        impl WeaponFrameHooks for Hooks {
            fn random(&mut self) -> f64 {
                0.5
            }
            fn ammo(&mut self) -> i32 {
                self.ammo
            }
            fn no_ammo(&mut self) -> FrameEffect {
                self.no_ammo = true;
                FrameEffect::NoAmmo
            }
            fn fire(&mut self, _buffered: bool) -> FrameEffect {
                self.fired = true;
                self.ammo -= 1;
                FrameEffect::Fired
            }
            fn change_weapon(&mut self) -> FrameEffect {
                self.changed = true;
                FrameEffect::ChangedWeapon
            }
            fn reverse_animation(&mut self) -> FrameEffect {
                FrameEffect::Continue
            }
            fn attack_animation(&mut self) -> FrameEffect {
                FrameEffect::Continue
            }
            fn powerup_sound(&mut self) -> FrameEffect {
                FrameEffect::Continue
            }
        }
        let def = Q2WeaponDefinition {
            name: "railgun",
            item: "q2:weapon_railgun",
            classname: "weapon_railgun",
            ammo: Some("q2:ammo_slugs"),
            quantity: 1,
            warning: 2,
            view_model: "models/weapons/v_rail/tris.md2",
            world_model: "models/weapons/g_rail/tris.md2",
            player_model: 9,
            activate_last: 3,
            fire_last: 18,
            idle_last: 56,
            deactivate_last: 61,
            pauses: &[],
            fires: &[4],
            repeating: false,
        };
        let mut state = Q2GenericFrameState {
            frame: 0,
            phase: WeaponPhase::Activating,
            latched_attack: false,
            source_firing: false,
            think_time: 0.0,
            fire_finished: 0.0,
            fire_buffered: false,
            last_firing_time: 0.0,
        };
        let mut hooks = Hooks {
            ammo: 1,
            changed: false,
            no_ammo: false,
            fired: false,
        };
        let input = Q2ClassicFrameInput {
            attack: false,
            change_requested: false,
        };
        step_q2_classic_frame_fast_switch(&mut state, &def, &input, true, &mut hooks);
        assert_eq!(state.phase, WeaponPhase::Ready);
        assert_eq!(state.frame, 19);

        // Mid-fire switch under fast_switch succeeds immediately.
        state.phase = WeaponPhase::Firing;
        state.frame = 6;
        let sw_input = Q2ClassicFrameInput {
            attack: false,
            change_requested: true,
        };
        let eff = step_q2_classic_frame_fast_switch(&mut state, &def, &sw_input, true, &mut hooks);
        assert_eq!(eff, FrameEffect::ChangedWeapon);
        assert!(hooks.changed);

        // End of WeaponPhase::Firing with ammo < quantity triggers no_ammo immediately.
        state.phase = WeaponPhase::Firing;
        state.frame = 19;
        hooks.ammo = 0;
        let eff = step_q2_classic_frame_fast_switch(&mut state, &def, &input, false, &mut hooks);
        assert_eq!(eff, FrameEffect::NoAmmo);
        assert!(hooks.no_ammo);
    }
}

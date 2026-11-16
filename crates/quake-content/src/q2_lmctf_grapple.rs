// SPDX-License-Identifier: GPL-2.0-or-later
//! LMCTF hook. Port of the pure core of
//! `src/content/q2/equipment/lmctf-grapple.ts` (p_weapon.c hook). Attach/emit
//! host wiring stays out.

/// Hook model (`hook.model` in `lmctf-grapple.ts` launch).
pub const HOOK_MODEL: &str = "models/objects/ghook/tris.md2";
/// Hook launch constants.
pub const HOOK_DAMAGE: i32 = 2;
pub const HOOK_HEALTH: i32 = 59;
pub const HOOK_SPEED: f64 = 800.0;
pub const HOOK_CLIP_MASK: i64 = 0x6000003;
/// Damage means of death and world flags for hook hits.
pub const HOOK_MEANS: i32 = 60;
pub const HOOK_FLAGS: i32 = 4;
/// Tick repeat cadence: every 7th frame; first hit 8, repeats 1.
pub const HOOK_REPEAT_PERIOD: i64 = 7;
pub const HOOK_FIRST_DAMAGE: i32 = 8;
pub const HOOK_REPEAT_DAMAGE: i32 = 1;
/// Think stops when the hook length reaches 126.
pub const HOOK_THINK_MAX_LENGTH: i32 = 126;
/// Think sound cadence: 0.4s flying, 0.8s attached.
pub const HOOK_THINK_AIR: f64 = 0.4;
pub const HOOK_THINK_ATTACHED: f64 = 0.8;
/// Cable draw only beyond 64 units.
pub const CABLE_MIN_LENGTH: f64 = 64.0;
/// Zero gravity while attached (state 2) under 50 units.
pub const ZERO_GRAVITY_LENGTH: i32 = 50;

/// Whether the hook think continues past this length.
pub fn think_continues(hook_length: i32) -> bool {
    hook_length > HOOK_THINK_MAX_LENGTH
}

/// Pull speed table from cable distance (truncated length).
pub fn pull_speed(distance: i32) -> i32 {
    if distance > 120 {
        800
    } else if distance > 100 {
        distance * 5
    } else if distance > 80 {
        distance * 4
    } else if distance > 40 {
        distance * 3
    } else if distance > 20 {
        distance * 2
    } else if distance > 10 {
        distance
    } else {
        1
    }
}

/// Gravity scale for an actor (0 or 1).
pub fn gravity_scale(hook_state: i32, hook_length: i32) -> i32 {
    if hook_state == 2 && hook_length < ZERO_GRAVITY_LENGTH {
        0
    } else {
        1
    }
}

/// Repeat-hit gate: first hit always, repeats on frame % 7 (new frame).
pub fn repeat_hit(frame: i64, last_frame: i64, repeated: bool) -> bool {
    !repeated || (frame % HOOK_REPEAT_PERIOD == 0 && frame != last_frame)
}

/// Hook launch hand offset: forward 8, right +-8 by hand, height view-8.
pub fn fire_side(hand: &str) -> f64 {
    match hand {
        "left" => -8.0,
        "center" => 0.0,
        _ => 8.0,
    }
}

// ---------------------------------------------------------------------------
// Live equipment (`LmctfGrappleEquipment` in
// `src/content/q2/equipment/lmctf-grapple.ts`). Per-actor states live in
// [`crate::q2_grapple_hooks::LmctfGrappleState`]; trace/damage/sound wiring
// stays with the session.
// ---------------------------------------------------------------------------

use crate::q2_grapple_hooks::{ActorId, LmctfGrappleState};
use std::collections::HashMap;

/// Hook fire outcome (`fire` in `lmctf-grapple.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HookFire {
    /// State 0 launched a new hook (→ state 1).
    pub launched: bool,
    /// Cable drawn this fire (`length > 64`).
    pub cable: bool,
}

/// Hook touch outcome (`touch` in `lmctf-grapple.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HookTouch {
    /// Owner gone/dead or bad anchor: hook aborts.
    Abort,
    /// Self-touch or other-target touch: nothing.
    Ignored,
    /// Anchor attached: hook holds (state 2).
    Attached,
}

/// `LmctfGrappleEquipment` live states keyed by actor.
#[derive(Clone, Debug, Default)]
pub struct LmctfGrappleEquipment {
    pub states: HashMap<ActorId, LmctfGrappleState>,
}

impl LmctfGrappleEquipment {
    pub fn new() -> Self {
        Self::default()
    }

    /// `state(actor)`: get or create the actor's hook state.
    pub fn state(&mut self, actor: ActorId) -> &mut LmctfGrappleState {
        self.states
            .entry(actor)
            .or_insert_with(LmctfGrappleState::default)
    }

    /// `abort`: zero z when grounded (returns whether it did), clear the
    /// hook, and reset state/length.
    pub fn abort(&mut self, actor: ActorId, grounded: bool) -> bool {
        let state = match self.states.get_mut(&actor) {
            Some(state) => state,
            None => return false,
        };
        state.hook = None;
        state.hook_state = 0;
        state.hook_length = 0.0;
        state.hook_held = false;
        grounded
    }

    /// `fire`: state 0 launches; state 1 draws; state 2 pulls.
    /// `cable_length` is the measured start→hook distance; the cable
    /// emits only beyond 64 units (`draw`).
    pub fn fire(&mut self, actor: ActorId, cable_length: f64) -> HookFire {
        let state = self.state(actor);
        let cable = cable_length > CABLE_MIN_LENGTH;
        match state.hook_state {
            0 => {
                state.hook_state = 1;
                HookFire {
                    launched: true,
                    cable,
                }
            }
            1 => HookFire {
                launched: false,
                cable,
            },
            _ => {
                state.hook_length = cable_length.trunc();
                HookFire {
                    launched: false,
                    cable,
                }
            }
        }
    }

    /// `think`: reschedule delay past 126 units (0.4 flying, 0.8 attached).
    pub fn think_delay(hook_length: i32, attached: bool) -> Option<f64> {
        if !think_continues(hook_length) {
            return None;
        }
        Some(if attached {
            HOOK_THINK_ATTACHED
        } else {
            HOOK_THINK_AIR
        })
    }

    /// `touch` dispatch: abort on bad anchors/dead targets, attach
    /// otherwise.
    pub fn touch(
        &self,
        actor: ActorId,
        owner_live: bool,
        other_is_owner: bool,
        other_is_enemy: bool,
        anchor: &str,
        crush_surface: bool,
        can_attach: bool,
        target_dead: bool,
    ) -> HookTouch {
        if !owner_live {
            return HookTouch::Abort;
        }
        if other_is_owner || other_is_enemy {
            return HookTouch::Ignored;
        }
        if !self.states.contains_key(&actor) {
            return HookTouch::Abort;
        }
        if anchor == "none" || anchor == "box" || crush_surface || !can_attach || target_dead {
            return HookTouch::Abort;
        }
        HookTouch::Attached
    }

    /// `gravityScale`: 0 while attached under 50 units.
    pub fn gravity_scale(&self, actor: ActorId) -> i32 {
        match self.states.get(&actor) {
            Some(state) => gravity_scale(state.hook_state, state.hook_length as i32),
            None => 1,
        }
    }

    /// Hook pull speed for a truncated cable distance.
    pub fn pull_speed(distance: i32) -> i32 {
        pull_speed(distance)
    }

    /// Command press fires when the hook is idle and held state allows
    /// (`command` in `grapple.ts`).
    pub fn command_fires(&self, actor: ActorId) -> bool {
        match self.states.get(&actor) {
            Some(state) => state.hook_state == 0,
            None => true,
        }
    }
}

#[cfg(test)]
mod lmctf_tests {
    use super::*;

    #[test]
    fn hook_cases() {
        assert!(think_continues(127));
        assert!(!think_continues(126));
        assert_eq!(pull_speed(121), 800);
        assert_eq!(pull_speed(120), 600);
        assert_eq!(pull_speed(100), 400);
        assert_eq!(pull_speed(80), 240);
        assert_eq!(pull_speed(40), 80);
        assert_eq!(pull_speed(20), 20);
        assert_eq!(pull_speed(10), 1);
        assert_eq!(pull_speed(5), 1);
        assert_eq!(gravity_scale(2, 49), 0);
        assert_eq!(gravity_scale(2, 50), 1);
        assert_eq!(gravity_scale(1, 10), 1);
        assert!(repeat_hit(7, 0, true));
        assert!(!repeat_hit(8, 0, true));
        assert!(!repeat_hit(7, 7, true));
        assert!(repeat_hit(8, 0, false));
        assert_eq!(HOOK_MODEL, "models/objects/ghook/tris.md2");
        assert_eq!(fire_side("left"), -8.0);
        assert_eq!(fire_side("center"), 0.0);
        assert_eq!(HOOK_CLIP_MASK, 0x6000003);
        assert_eq!((HOOK_DAMAGE, HOOK_HEALTH), (2, 59));
    }

    #[test]
    fn equipment_cases() {
        let mut equipment = LmctfGrappleEquipment::new();
        let actor = (3, 2);
        let fire = equipment.fire(actor, 100.0);
        assert_eq!(
            fire,
            HookFire {
                launched: true,
                cable: true,
            }
        );
        assert_eq!(equipment.state(actor).hook_state, 1);
        let fire = equipment.fire(actor, 20.0);
        assert_eq!(
            fire,
            HookFire {
                launched: false,
                cable: false,
            }
        );
        equipment.state(actor).hook_state = 2;
        equipment.fire(actor, 130.9);
        assert_eq!(equipment.state(actor).hook_length, 130.0);
        assert_eq!(equipment.gravity_scale(actor), 1);
        equipment.fire(actor, 30.0);
        assert_eq!(equipment.gravity_scale(actor), 0);
        assert_eq!(LmctfGrappleEquipment::pull_speed(121), 800);
        assert_eq!(LmctfGrappleEquipment::think_delay(127, false), Some(0.4));
        assert_eq!(LmctfGrappleEquipment::think_delay(127, true), Some(0.8));
        assert_eq!(LmctfGrappleEquipment::think_delay(126, false), None);
        // Touch: attach on a valid brush anchor, abort on a player anchor.
        assert_eq!(
            equipment.touch(actor, true, false, false, "brush", false, true, false),
            HookTouch::Attached
        );
        assert_eq!(
            equipment.touch(actor, true, false, false, "box", false, true, false),
            HookTouch::Abort
        );
        assert_eq!(
            equipment.touch(actor, true, true, false, "brush", false, true, false),
            HookTouch::Ignored
        );
        assert!(!equipment.command_fires(actor));
        assert!(equipment.abort(actor, true));
        assert_eq!(equipment.state(actor).hook_state, 0);
        assert!(equipment.command_fires(actor));
    }
}

// ---------------------------------------------------------------------------
// Live adapter (`LmctfGrapple` in `src/content/q2/multiplayer/lmctf/grapple.ts`).
// Gates the equipment on the shared `q2-lmctf` slot binding, attach/damage
// rules, ctfFlags command routing and weapon/item registration plans.
// ---------------------------------------------------------------------------

/// Shared grapple selection (`SharedGrappleControl.selection`).
#[derive(Clone, Debug, PartialEq)]
pub struct LmctfSharedSelection {
    pub enabled: bool,
    pub binding: String,
    pub mechanic: String,
    pub native_slot: bool,
    pub rerelease: bool,
}

/// Register row for the hook item (`constructor` in `grapple.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct LmctfHookItemRow {
    pub classname: String,
    pub icon: String,
    pub name: String,
    pub sound: String,
    pub is_weapon: bool,
    pub droppable: bool,
}

/// `LmctfGrapple` adapter over `LmctfGrappleEquipment` states. When the
/// shared slot binding owns `q2-lmctf` the equipment is `None`.
#[derive(Clone, Debug, Default)]
pub struct LmctfGrapple {
    pub equipment: Option<LmctfGrappleEquipment>,
    pub inactive_states: HashMap<ActorId, LmctfGrappleState>,
    /// `context.rules.ctfFlags`.
    pub ctf_flags: i64,
}

impl LmctfGrapple {
    pub fn new() -> Self {
        Self::default()
    }

    /// Constructor gate: `shared !== null && !(enabled slot q2-lmctf nativeSlot)`.
    pub fn from_shared(shared: Option<&LmctfSharedSelection>, ctf_flags: i64) -> Self {
        let disables = match shared {
            Some(sel) => sel.enabled && sel.binding == "slot" && sel.mechanic == "q2-lmctf" && sel.native_slot,
            None => false,
        };
        let mut adapter = Self {
            ctf_flags,
            ..Self::new()
        };
        if !disables {
            adapter.equipment = Some(LmctfGrappleEquipment::new());
        }
        adapter
    }

    pub fn native_enabled(&self) -> bool {
        self.equipment.is_some()
    }

    /// `canAttach` classname gate: players, bodyque, worldspawn, func*,
    /// info_flag* and the world actor attach; everything else refuses.
    pub fn can_attach_classname(classname: &str, is_player: bool, is_world_actor: bool) -> bool {
        if is_player || is_world_actor {
            return true;
        }
        classname == "bodyque"
            || classname == "worldspawn"
            || classname.starts_with("func")
            || classname.starts_with("info_flag")
    }

    /// `canAttach` team gate (`team undefined/0 || target team != team`).
    pub fn team_can_attach(owner_team: Option<i32>, target_team: Option<i32>) -> bool {
        match (owner_team, target_team) {
            (None, _) => true,
            (Some(0), _) => true,
            (Some(team), Some(target)) => target != team,
            (Some(_), None) => true,
        }
    }

    /// `canDamage`: `(ctfFlags & 64) === 0 || player(target) === null`.
    pub fn can_damage(ctf_flags: i64, target_is_player: bool) -> bool {
        (ctf_flags & 64) == 0 || !target_is_player
    }

    /// `command` route when native is off: shared offhand input only.
    pub fn command_uses_shared(native_enabled: bool, binding: &str, enabled: bool) -> bool {
        !native_enabled && enabled && binding == "offhand"
    }

    /// `command` hook-held path (`(ctfFlags & 16) !== 0`): true when the
    /// weapon slot holds `lmctf:hook`.
    pub fn hook_held_path(ctf_flags: i64, holds_hook_weapon: bool) -> bool {
        (ctf_flags & 16) != 0 && holds_hook_weapon
    }

    /// `command` needs the hook inventory (`count === 0` prints no-hook).
    pub fn needs_hook_inventory(count: i64) -> bool {
        count == 0
    }

    /// Register row: native makes a weapon item; inactive a custom item.
    pub fn item_row(native_enabled: bool) -> LmctfHookItemRow {
        if native_enabled {
            LmctfHookItemRow {
                classname: "weapon_hook".to_string(),
                icon: "w_blaster".to_string(),
                name: "Grappling Hook".to_string(),
                sound: "misc/w_pkup.wav".to_string(),
                is_weapon: true,
                droppable: false,
            }
        } else {
            LmctfHookItemRow {
                classname: "weapon_hook".to_string(),
                icon: "w_blaster".to_string(),
                name: "Grappling Hook".to_string(),
                sound: "misc/w_pkup.wav".to_string(),
                is_weapon: false,
                droppable: false,
            }
        }
    }

    /// `state(actor)` over equipment or fallback.
    pub fn state(&mut self, actor: ActorId) -> LmctfGrappleState {
        if let Some(equipment) = &mut self.equipment {
            equipment.state(actor).clone()
        } else {
            self.inactive_states.entry(actor).or_insert_with(LmctfGrappleState::default).clone()
        }
    }

    /// `gravityScale(actor)`.
    pub fn gravity_scale(&self, actor: ActorId) -> i32 {
        match &self.equipment {
            Some(equipment) => equipment.gravity_scale(actor),
            None => 1,
        }
    }

    /// `abort` delegation: without equipment the shared control releases.
    pub fn abort_calls_shared(&self) -> bool {
        self.equipment.is_none()
    }

    /// `fire` delegation: without equipment no hook fires.
    pub fn fire_delegates(&self) -> bool {
        self.equipment.is_some()
    }

    /// Weapon registration guard (`lmctf:hook` must not already hold).
    pub fn holds_hook_weapon(weapon: &str) -> bool {
        weapon == "lmctf:hook"
    }
}

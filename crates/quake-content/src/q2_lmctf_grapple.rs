// SPDX-License-Identifier: GPL-2.0-or-later
//! LMCTF hook. Port of the pure core of
//! `src/content/q2/equipment/lmctf-grapple.ts` (p_weapon.c hook) plus its
//! think/touch/die execution legs over [`crate::q2_mp_ctf::Q2MpHost`].
//! Launch/fire host wiring stays out.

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
/// Hook entity classname (`game.create("noclass")` in `launch`).
pub const HOOK_CLASSNAME: &str = "noclass";
/// Callback names (`callbacks` getter in `lmctf-grapple.ts`).
pub const BOLT_THINK_CALLBACK: &str = "lmctf:Grapple_Bolt_Think";
pub const HOOK_TOUCH_CALLBACK: &str = "lmctf:hook_touch";
pub const HOOK_DIE_CALLBACK: &str = "lmctf:hook_die";
/// Grapple hook sounds (`game.sound(hook, ...)` in `lmctf-grapple.ts`
/// think/touch; default channel 0, volume 1, attenuation 1).
pub const SOUND_FLY_AIR: &str = "weapons/grapple/gflyair.wav";
pub const SOUND_PULLING: &str = "weapons/grapple/gpulling.wav";
pub const SOUND_KILLING: &str = "weapons/grapple/gkilling.wav";
pub const SOUND_HIT: &str = "weapons/grapple/ghit.wav";
pub const SOUND_HIT_WALL: &str = "weapons/grapple/ghitwall.wav";
/// Attach effect (`host.emit({ kind: "effect", effect: "blaster", ... })`).
pub const TOUCH_EFFECT: &str = "blaster";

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

/// `lmctf60/p_weapon.c:1805-1848`: hook bolt pitch offset (`bolt->s.angles[PITCH] += 90`).
pub fn hook_launch_angles(mut angles: [f64; 3]) -> [f64; 3] {
    angles[0] += 90.0;
    angles
}

/// `lmctf60/p_weapon.c:2069-2103`: distance-tiered pull velocity (`>120: 800 + SV_AddGravity`,
/// `>100: dist*5`, `>80: dist*4`, `>40: dist*3`, `>20: dist*2`, `>10: dist`, `<=10: 1`),
/// plus `zero_gravity` (`dist < 50`). Caller syncs `oldvelocity = velocity` to suppress fall damage.
pub fn hook_pull_step(
    direction: [f64; 3],
    distance: f64,
    gravity: f64,
    frame_seconds: f64,
) -> ([f64; 3], bool) {
    let speed = pull_speed(distance.trunc() as i32) as f64;
    let len =
        (direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2])
            .sqrt();
    let unit = if len > 0.0 {
        [direction[0] / len, direction[1] / len, direction[2] / len]
    } else {
        [0.0, 0.0, 0.0]
    };
    let mut velocity = [unit[0] * speed, unit[1] * speed, unit[2] * speed];
    if distance > 120.0 {
        velocity[2] -= gravity * frame_seconds;
    }
    let zero_gravity = (distance.trunc() as i32) < ZERO_GRAVITY_LENGTH;
    (velocity, zero_gravity)
}

/// `lmctf60/p_weapon.c:2125-2142`: `Weapon_Hook` doubles activation speed (`gunframe += 1`)
/// and jumps straight to deactivate frame `36` on `newweapon`.
pub const HOOK_DEACTIVATE_FRAME: i32 = 36;

pub fn weapon_hook_prestep(frame: i32, activating: bool, change_requested: bool) -> (i32, bool) {
    if change_requested {
        (HOOK_DEACTIVATE_FRAME, true)
    } else if activating {
        (frame + 1, false)
    } else {
        (frame, false)
    }
}

// ---------------------------------------------------------------------------
// Live equipment (`LmctfGrappleEquipment` in
// `src/content/q2/equipment/lmctf-grapple.ts`). Per-actor states live in
// [`crate::q2_grapple_hooks::LmctfGrappleState`]; think/touch/die
// execution legs run below over [`Q2MpHost`], while trace/launch wiring
// stays with the session.
// ---------------------------------------------------------------------------

use crate::q2_grapple_hooks::{
    grapple_anchor, grapple_dead, ActorId, GrappleAnchor, LmctfGrappleState,
};
use crate::q2_mp_ctf::{vadd, vsub, Q2MpHost};
use quake_contracts::identity::ActorId as HostActorId;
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
        self.states.entry(actor).or_default()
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

// ---------------------------------------------------------------------------
// Live callbacks (`think` / `touch` / `die` in `lmctf-grapple.ts` over
// [`Q2MpHost`]). Anchor/dead classification reuses the decision kernels
// in [`crate::q2_grapple_hooks`]; policy inputs (`canAttach`/
// `canDamage`/`playerHit`) arrive precomputed on [`HookTouchContact`].
// Seams with no `Q2MpHost` counterpart are caller-owned and skipped
// here: body attach/detach follow (the hook follows through the
// `fire` pull reading `enemy`/`pos1`, ported as the pure state machine
// above), the `previousVelocity` scratch write, the `released` weapon
// callback, and the world-actor id (the world entity classifies by
// classname/solid instead).
// ---------------------------------------------------------------------------

/// Contact/policy inputs for the live `hook_touch` leg
/// (`touch(hook, game, contact)` in `lmctf-grapple.ts`). The caller
/// computes the policy booleans with the adapter helpers in this file
/// (`can_attach_classname` / `team_can_attach` / `can_damage`) and the
/// frame's active check.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HookTouchContact {
    /// `(contact.surface?.nativeFlags ?? 0) & 4 !== 0` (crush surface).
    pub crush_surface: bool,
    /// `contact.plane?.normal ?? zero`.
    pub normal: [f64; 3],
    /// `policy.canAttach(owner, other, game)`.
    pub can_attach: bool,
    /// `policy.canDamage(other)`.
    pub can_damage: bool,
    /// `policy.playerHit(other, game)`.
    pub player_hit: bool,
    /// Owner `body.ground !== null` (the abort leg; `Q2MpHost` has no
    /// ground seam, so the body table supplies it).
    pub grounded: bool,
}

/// Resolve a remembered hook pair back to its live entity id
/// (`restoreLmctfGrapple` resolution; the
/// `q2_ctf_runtime::resolve_grapple_hook` mirror over the
/// [`HOOK_CLASSNAME`] hook classname).
fn resolve_hook(host: &impl Q2MpHost, pair: (i32, i32)) -> Option<HostActorId> {
    host.find_classname(HOOK_CLASSNAME)
        .into_iter()
        .find(|hook| hook.slot() as i32 == pair.0 && hook.generation() as i32 == pair.1)
}

impl LmctfGrappleEquipment {
    /// `fire_hook` / `launch` (`lmctf60/p_weapon.c:1805-1848, 2005-2040`): spawn
    /// a 59 HP shootable `noclass` hook bolt, bind `lmctf:hook_touch`,
    /// `lmctf:hook_die`, and `lmctf:Grapple_Bolt_Think`, and transition to state 1.
    pub fn launch_live(
        &mut self,
        host: &mut impl Q2MpHost,
        owner: &HostActorId,
        hand: &str,
    ) -> Option<HostActorId> {
        let key = (owner.slot() as i32, owner.generation() as i32);
        if self.states.get(&key).is_some_and(|s| s.hook_state != 0) {
            return None;
        }
        let owner_body = host.entity(owner)?;
        let view_angles = host.player_view_angles(owner);
        let axes = quake_core::math::angle_vectors_rule(
            quake_contracts::math::Vec3 {
                x: view_angles[0] as f32,
                y: view_angles[1] as f32,
                z: view_angles[2] as f32,
            },
            quake_core::math::AngleMathRule::Native,
        );
        let fwd = [
            axes.forward.x as f64,
            axes.forward.y as f64,
            axes.forward.z as f64,
        ];
        let right = [
            axes.right.x as f64,
            axes.right.y as f64,
            axes.right.z as f64,
        ];
        let side = fire_side(hand);
        let start = [
            owner_body.origin[0] + fwd[0] * 8.0 + right[0] * side,
            owner_body.origin[1] + fwd[1] * 8.0 + right[1] * side,
            owner_body.origin[2] + (owner_body.view_height - 8.0),
        ];
        let velocity = [
            fwd[0] * HOOK_SPEED,
            fwd[1] * HOOK_SPEED,
            fwd[2] * HOOK_SPEED,
        ];
        let hook = host.create(HOOK_CLASSNAME);
        host.set_owner(&hook, Some(owner));
        host.set_model(&hook, HOOK_MODEL);
        host.set_solid(&hook, "box");
        host.set_motion(&hook, "fly-missile");
        host.set_clip_mask(&hook, HOOK_CLIP_MASK as i32);
        host.set_damage(&hook, HOOK_DAMAGE as f64);
        host.set_health(&hook, HOOK_HEALTH);
        host.set_combat_traits(&hook, None, true, false);
        host.set_origin(&hook, start);
        host.set_velocity(&hook, velocity);
        host.set_angles(&hook, hook_launch_angles(view_angles));
        host.set_touch(&hook, Some(HOOK_TOUCH_CALLBACK));
        host.set_die(&hook, Some(HOOK_DIE_CALLBACK));
        host.entity_sound(owner, "weapons/grapple/grfire.wav", 1, 0.8, 1);
        host.show(&hook);
        host.schedule(&hook, HOOK_THINK_AIR, BOLT_THINK_CALLBACK);
        let state = self.state(key);
        state.hook = Some((hook.slot() as i32, hook.generation() as i32));
        state.hook_state = 1;
        state.hook_length = 0.0;
        state.hook_held = true;
        Some(hook)
    }

    /// `abort` over [`Q2MpHost`]: zero the owner's z when grounded,
    /// clear the hook (cancel, enemy clear, remove) and reset state.
    /// Returns whether the grounded z-zero was applied.
    pub fn abort_live(
        &mut self,
        host: &mut impl Q2MpHost,
        actor: &HostActorId,
        grounded: bool,
    ) -> bool {
        let key = (actor.slot() as i32, actor.generation() as i32);
        let body = host.entity(actor);
        let applied = grounded && body.is_some();
        if let Some(body) = body {
            if grounded {
                let velocity = body.velocity;
                host.set_velocity(actor, [velocity[0], velocity[1], 0.0]);
            }
        }
        let hook_pair = {
            let state = self.state(key);
            state.hook_state = 0;
            state.hook_length = 0.0;
            state.hook.take()
        };
        if let Some(hook) = hook_pair.and_then(|pair| resolve_hook(host, pair)) {
            host.cancel(&hook);
            host.set_enemy(&hook, None);
            host.remove(&hook);
        }
        applied
    }

    /// `think` (`lmctf:Grapple_Bolt_Think`): cancel at or below 126
    /// units, else sound + reschedule (0.4 flying, 0.8 attached).
    /// Removes the hook when the owner or the owner state is gone.
    pub fn bolt_think(&mut self, host: &mut impl Q2MpHost, hook: &HostActorId) {
        let snapshot = host.entity(hook).unwrap_or_default();
        let Some(owner) = snapshot.owner.clone() else {
            host.remove(hook);
            return;
        };
        let key = (owner.slot() as i32, owner.generation() as i32);
        let Some(state) = self.states.get(&key) else {
            host.remove(hook);
            return;
        };
        if state.hook_length <= HOOK_THINK_MAX_LENGTH as f64 {
            host.cancel(hook);
            return;
        }
        if snapshot.enemy.is_some() {
            host.entity_sound(hook, SOUND_PULLING, 0, 1.0, 1);
            host.schedule(hook, HOOK_THINK_ATTACHED, BOLT_THINK_CALLBACK);
        } else {
            host.entity_sound(hook, SOUND_FLY_AIR, 0, 1.0, 1);
            host.schedule(hook, HOOK_THINK_AIR, BOLT_THINK_CALLBACK);
        }
    }

    /// `die` (`lmctf:hook_die`): remove the hook when ownerless,
    /// else abort the owner.
    pub fn hook_die(&mut self, host: &mut impl Q2MpHost, hook: &HostActorId, grounded: bool) {
        match host.entity(hook).and_then(|snapshot| snapshot.owner) {
            None => host.remove(hook),
            Some(owner) => {
                self.abort_live(host, &owner, grounded);
            }
        }
    }

    /// `touch` (`lmctf:hook_touch`): stop, damage-gate, attach and
    /// effect (see [`HookTouchContact`] for the policy/contact inputs).
    /// Damage goes through [`Q2MpHost::damage`] (`means`/`flags` from
    /// [`HOOK_MEANS`]/[`HOOK_FLAGS`]); knockback/direction/point/normal/
    /// item have no seam, as in the plasma-goop impact.
    pub fn hook_touch(
        &mut self,
        host: &mut impl Q2MpHost,
        hook: &HostActorId,
        other: &HostActorId,
        contact: &HookTouchContact,
    ) {
        let snapshot = host.entity(hook).unwrap_or_default();
        let Some(owner) = snapshot.owner.clone() else {
            host.remove(hook);
            return;
        };
        if !host.is_live(&owner) || host.entity(&owner).is_none() {
            self.abort_live(host, &owner, contact.grounded);
            return;
        }
        let enemy = snapshot.enemy.clone();
        if other == &owner || enemy.as_ref().is_some_and(|held| held != other) {
            return;
        }
        let other_snapshot = host.entity(other);
        let anchor = grapple_anchor(
            false,
            other_snapshot
                .as_ref()
                .map(|snapshot| snapshot.classname.as_str()),
            other_snapshot
                .as_ref()
                .map(|snapshot| snapshot.solid.as_str()),
            false,
            host.is_player(other),
        );
        let dead = grapple_dead(
            host.player_dead(other),
            host.can_take_damage(other),
            host.health(other) as f64,
        );
        if anchor == GrappleAnchor::None
            || anchor == GrappleAnchor::Box
            || contact.crush_surface
            || !contact.can_attach
            || dead
        {
            self.abort_live(host, &owner, contact.grounded);
            return;
        }
        host.set_velocity(hook, [0.0, 0.0, 0.0]);
        self.state((owner.slot() as i32, owner.generation() as i32))
            .hook_state = 2;
        if contact.can_damage {
            let frame = (host.now() * 10.0).round() as i64;
            let repeated = enemy.as_ref() == Some(other);
            if repeat_hit(frame, snapshot.count as i64, repeated) {
                let amount = if repeated {
                    HOOK_REPEAT_DAMAGE
                } else {
                    HOOK_FIRST_DAMAGE
                };
                if contact.player_hit {
                    host.entity_sound(
                        hook,
                        if repeated { SOUND_KILLING } else { SOUND_HIT },
                        0,
                        1.0,
                        1,
                    );
                } else if !repeated {
                    host.entity_sound(hook, SOUND_HIT_WALL, 0, 0.8, 1);
                }
                if host.can_take_damage(other) {
                    host.damage_with_kick(
                        other,
                        Some(hook),
                        Some(&owner),
                        amount as f64,
                        amount as f64,
                        HOOK_MEANS,
                        HOOK_FLAGS,
                    );
                    if !host.is_live(hook) || !host.is_live(&owner) {
                        return;
                    }
                }
                if repeated {
                    host.set_count(hook, frame as i32);
                }
            }
        }
        let hook_origin = host
            .entity(hook)
            .map(|snapshot| snapshot.origin)
            .unwrap_or(snapshot.origin);
        let dead = grapple_dead(
            host.player_dead(other),
            host.can_take_damage(other),
            host.health(other) as f64,
        );
        if dead {
            self.abort_live(host, &owner, contact.grounded);
            return;
        }
        if enemy.is_none() {
            let Some(target) = host.entity(other) else {
                self.abort_live(host, &owner, contact.grounded);
                return;
            };
            let pos1 = vsub(hook_origin, vadd(target.origin, target.bounds_min));
            host.set_enemy(hook, Some(other));
            host.set_pos1(hook, pos1);
            host.set_solid(hook, "trigger");
        }
        host.emit_effect(TOUCH_EFFECT, hook_origin, contact.normal, 0, 0);
    }

    /// Callback dispatch (`callbacks` getter): routes
    /// [`BOLT_THINK_CALLBACK`], [`HOOK_TOUCH_CALLBACK`] and
    /// [`HOOK_DIE_CALLBACK`] to their execution legs. Returns `true`
    /// when `name` is a grapple callback — the runtime should treat
    /// it as handled. Unknown names return `false`.
    ///
    /// `hook_touch` needs `other` and `contact` (contact surface/normal
    /// the frame touch carries — the runtime touch does not carry them
    /// yet); without them the leg declines (`false`), matching today's
    /// runtime behavior. `grounded` feeds the abort leg of `hook_die`
    /// (owner `body.ground !== null`).
    pub fn dispatch(
        &mut self,
        host: &mut impl Q2MpHost,
        name: &str,
        hook: &HostActorId,
        other: Option<&HostActorId>,
        contact: Option<&HookTouchContact>,
        grounded: bool,
    ) -> bool {
        match name {
            BOLT_THINK_CALLBACK => {
                self.bolt_think(host, hook);
                true
            }
            HOOK_TOUCH_CALLBACK => match (other, contact) {
                (Some(other), Some(contact)) => {
                    self.hook_touch(host, hook, other, contact);
                    true
                }
                _ => false,
            },
            HOOK_DIE_CALLBACK => {
                self.hook_die(host, hook, grounded);
                true
            }
            _ => false,
        }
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
            Some(sel) => {
                sel.enabled
                    && sel.binding == "slot"
                    && sel.mechanic == "q2-lmctf"
                    && sel.native_slot
            }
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
            self.inactive_states.entry(actor).or_default().clone()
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

    /// `callbacks` getter (`equipment?.callbacks ?? {}`): routes the
    /// hook callbacks to the equipment when native; without equipment
    /// the shared control owns them and this declines (`false`).
    pub fn dispatch(
        &mut self,
        host: &mut impl Q2MpHost,
        name: &str,
        hook: &HostActorId,
        other: Option<&HostActorId>,
        contact: Option<&HookTouchContact>,
        grounded: bool,
    ) -> bool {
        match &mut self.equipment {
            Some(equipment) => equipment.dispatch(host, name, hook, other, contact, grounded),
            None => false,
        }
    }
}

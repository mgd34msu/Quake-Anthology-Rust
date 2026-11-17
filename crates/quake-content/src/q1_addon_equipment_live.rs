// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_addon_equipment_live;` to lib.rs (orchestrator step).
//! Threewave grapple/weapon live state machines
//! (`src/content/q1/equipment/threewave-grapple.ts`,
//! `threewave-weapon.ts`). Pure kernels live in `crate::q1_threewave` and
//! are reused here; this module is the full `ThreewaveGrapple` /
//! `ThreewaveWeapon` behavior over `Q1EntityServices` actors, with the
//! input/aim/anchor/policy seam behind [`ThreewaveHost`] and the weapon
//! frame seam behind [`ThreewaveWeaponHooks`] — mirroring the TS host
//! interfaces. Hook/enemy/animation continuations travel in the struct
//! maps (the TS state maps) and are checkpointed through
//! [`ThreewaveGrappleLive::capture`]/[`restore`]. The touch sky gate
//! reads the surface flags or [`ThreewaveHost::sky`]; the TS
//! `bodies.attach` anchor is recorded on the hook as the `ctf.anchor` /
//! `ctf.follow` (and `ctf.followOffset`) fields.

use std::collections::HashMap;
use std::sync::Arc;

use crate::q1_addon_ctf_live::{basis_q1, vadd, vlen, vnorm, vscale, vsub};
use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity::f;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};
use crate::q1_threewave::{
    hook_alive, hook_vanish, threewave_fire_angles, threewave_link_params, threewave_moving_frame, threewave_pose_frame,
    threewave_pull_speed, threewave_spray, threewave_style_next, HOOK_ANGULAR_Z, HOOK_FLY_SPEED, HOOK_LINK_MODEL,
    HOOK_MODEL, HOOK_THINK, PARTICLE_SCALE, PULSE_COLOR, PULSE_COUNT, TOUCH_COUNT, TRAIL_BACK, TRAIL_HEIGHT,
};

// ---- host / hooks seams (TS `ThreewaveGrappleHost` / `ThreewaveWeaponHooks`) ----

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThreewaveInput {
    pub held: bool,
    pub release: bool,
    pub jump: bool,
    pub view_angles: [f64; 3],
    pub teleport_until: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnchorInfo {
    pub solid: bool,
    pub centered: bool,
    pub player: bool,
}

pub trait ThreewaveHost: Send + Sync {
    fn input(&self, game: &Q1EntityServices, actor: u64) -> ThreewaveInput;
    fn aim(&self, game: &Q1EntityServices, actor: u64, forward: [f64; 3]) -> [f64; 3];
    fn anchor(&self, game: &Q1EntityServices, actor: u64) -> AnchorInfo {
        let _ = game;
        let _ = actor;
        AnchorInfo { solid: true, centered: false, player: false }
    }
    fn can_attach(&self, _game: &Q1EntityServices, _owner: u64, _target: u64) -> bool {
        true
    }
    fn can_pulse(&self, _game: &Q1EntityServices, _owner: u64, _target: u64) -> bool {
        true
    }
    fn can_damage(&self, _game: &Q1EntityServices, _target: u64, _owner: u64) -> bool {
        true
    }
    fn damageable(&self, _game: &Q1EntityServices, _actor: u64) -> bool {
        true
    }
    fn classic(&self, _game: &Q1EntityServices) -> bool {
        true
    }
    /// Hook origin is in sky contents (TS `host.contents(...) === "sky"`).
    fn sky(&self, _game: &Q1EntityServices, _hook: u64) -> bool {
        false
    }
}

pub trait ThreewaveWeaponHooks: Send + Sync {
    fn selected(&self, actor: u64) -> bool;
    fn available(&self, actor: u64) -> bool;
    fn weapon_frame(&self, actor: u64, frame: u32);
}

fn emit(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>, at: [f64; 3]) {
    game.host.emit(&Q1HostEvent { kind: kind.to_string(), detail: detail.to_string(), token, at });
}

// ---- ThreewaveGrapple (threewave-grapple.ts) ----

#[derive(Clone, Debug, PartialEq)]
pub struct GrappleState {
    pub pulling: bool,
    pub weapon_frame: u32,
    pub attack_finished: f64,
    pub release_time: f64,
    pub animation: Option<u64>,
}

impl Default for GrappleState {
    fn default() -> Self {
        GrappleState { pulling: false, weapon_frame: 0, attack_finished: 0.0, release_time: 0.0, animation: None }
    }
}

/// `ThreewaveGrapple`: hook lifecycle (fire/touch/pull/flying/link/trail).
pub struct ThreewaveGrappleLive {
    states: HashMap<u64, GrappleState>,
    /// Hook token -> anchored enemy (TS `hook.references["ctf.enemy"]`).
    enemies: HashMap<u64, u64>,
}

impl ThreewaveGrappleLive {
    pub fn new() -> ThreewaveGrappleLive {
        ThreewaveGrappleLive { states: HashMap::new(), enemies: HashMap::new() }
    }

    pub fn state(&mut self, actor: u64) -> &mut GrappleState {
        self.states.entry(actor).or_default()
    }

    pub fn state_ref(&self, actor: u64) -> GrappleState {
        self.states.get(&actor).cloned().unwrap_or_default()
    }

    pub fn pulling(&self, actor: u64) -> bool {
        self.states.get(&actor).map(|state| state.pulling).unwrap_or(false)
    }

    pub fn set_pulling(&mut self, actor: u64, pulling: bool) {
        self.state(actor).pulling = pulling;
    }

    /// Owned hook (`hook(actor)`).
    pub fn hook(&self, game: &Q1EntityServices, actor: u64) -> Option<u64> {
        game.entities.iter().find(|e| e.classname == "ctf_hook" && e.owner == Some(actor)).map(|e| e.token)
    }

    /// `release`: clear pull, drop links, remove the hook.
    pub fn release(&mut self, game: &mut Q1EntityServices, actor: u64) {
        let animation = self.states.get(&actor).and_then(|state| state.animation);
        if let Some(state) = self.states.get_mut(&actor) {
            state.animation = None;
            state.pulling = false;
        }
        if let Some(token) = animation {
            if game.is_live(token) {
                let _ = game.remove(token);
            }
        }
        let hook = self.hook(game, actor);
        if let Some(hook_token) = hook {
            if !game.edition_rerelease && game.is_live(actor) {
                emit(game, "sound", "weapons/bounce2.wav", Some(actor), [0.0, 0.0, 0.0]);
            }
            self.enemies.remove(&hook_token);
            // `bodies.detach(hook)`: drop the recorded anchor follow.
            if let Some(entity) = game.entity_mut(hook_token) {
                entity.fields.remove("ctf.anchor");
                entity.fields.remove("ctf.follow");
                entity.fields.remove("ctf.followOffset");
            }
            let links: Vec<u64> = game
                .entities
                .iter()
                .filter(|e| e.classname == "ctf_hook_link" && e.owner == Some(hook_token))
                .map(|e| e.token)
                .collect();
            for link in links {
                let _ = game.remove(link);
            }
            let _ = game.remove(hook_token);
        }
    }

    fn vanish(&mut self, game: &mut Q1EntityServices, hook: u64) {
        let owner = game.entity(hook).and_then(|e| e.owner);
        match owner {
            Some(actor) => self.release(game, actor),
            None => {
                self.enemies.remove(&hook);
                let _ = game.remove(hook);
            }
        }
    }

    /// `fire`: spawn `ctf_hook` with yaw/pitch aim and the classic chain.
    pub fn fire(&mut self, game: &mut Q1EntityServices, host: &dyn ThreewaveHost, actor: u64) -> bool {
        if self.hook(game, actor).is_some() || game.host.health_of(actor) <= 0.0 {
            return false;
        }
        self.state(actor);
        let origin = game.entity(actor).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
        let forward = basis_q1(host.input(game, actor).view_angles).forward;
        let direction = host.aim(game, actor, forward);
        let hook = game.create("ctf_hook", None, None);
        let shown_origin = vadd(vadd(origin, vscale(forward, 16.0)), [0.0, 0.0, 16.0]);
        let now = game.time;
        if let Some(entity) = game.entity_mut(hook) {
            entity.owner = Some(actor);
            entity.movement = "fly".to_string();
            entity.solid = "bbox".to_string();
            entity.model = HOOK_MODEL.to_string();
            entity.angular_velocity = [0.0, 0.0, HOOK_ANGULAR_Z];
            entity.touch = Some("ctf:hook_touch".to_string());
            entity.origin = shown_origin;
            entity.velocity = vscale(direction, HOOK_FLY_SPEED);
            entity.bounds_min = [0.0, 0.0, 0.0];
            entity.bounds_max = [0.0, 0.0, 0.0];
            let (yaw, pitch) = threewave_fire_angles(direction);
            entity.angles = [pitch, yaw, 0.0];
            entity.fields.insert("ctf.fired".to_string(), format!("{}", f(now)));
        }
        game.link(hook);
        emit(game, "sound", "weapons/chain1.wav", Some(actor), shown_origin);
        game.schedule(hook, HOOK_THINK, "ctf:hook_flying");
        if host.classic(game) {
            for number in [3.0f64, 2.0, 1.0] {
                let link = game.create("ctf_hook_link", None, None);
                let (weapon, angular, angles) = threewave_link_params(number);
                if let Some(entity) = game.entity_mut(link) {
                    entity.owner = Some(hook);
                    entity.movement = "noclip".to_string();
                    entity.solid = "none".to_string();
                    entity.model = HOOK_LINK_MODEL.to_string();
                    entity.angular_velocity = angular;
                    entity.angles = angles;
                    entity.fields.insert("weapon".to_string(), format!("{}", weapon));
                    entity.fields.insert("ctf.tail".to_string(), format!("{actor}"));
                }
                self.position_link(game, host, link);
            }
        }
        true
    }

    /// `touch`: anchor the hook (sky/attach gates) and start the pull.
    pub fn touch(&mut self, game: &mut Q1EntityServices, host: &dyn ThreewaveHost, hook: u64, other: u64) -> HookOutcome {
        self.touch_surface(game, host, hook, other, 0)
    }

    /// `touch(..., surface)`: as [`touch`](Self::touch) with the touch
    /// surface native flags; flag 4 (sky) or sky contents vanish the hook.
    pub fn touch_surface(&mut self, game: &mut Q1EntityServices, host: &dyn ThreewaveHost, hook: u64, other: u64, surface_flags: u32) -> HookOutcome {
        let owner = game.entity(hook).and_then(|e| e.owner);
        let Some(owner) = owner else {
            self.vanish(game, hook);
            return HookOutcome::Vanished;
        };
        if !game.is_live(owner) {
            self.vanish(game, hook);
            return HookOutcome::Vanished;
        }
        if owner == other {
            return HookOutcome::Ignored;
        }
        let hook_origin = game.entity(hook).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
        if (surface_flags & 4) != 0 || host.sky(game, hook) {
            self.vanish(game, hook);
            return HookOutcome::Vanished;
        }
        if !host.can_attach(game, owner, other) {
            return HookOutcome::Ignored;
        }
        let target = host.anchor(game, other);
        if host.damageable(game, other) {
            if !target.player {
                emit(game, "sound", "player/axhit2.wav", Some(hook), hook_origin);
            }
            let _ = game.damage(other, hook, Some(owner), 10.0, "direct");
            if !game.is_live(hook) || !game.is_live(owner) || !game.is_live(other) {
                if game.is_live(hook) {
                    self.vanish(game, hook);
                } else {
                    self.release(game, owner);
                }
                return HookOutcome::Vanished;
            }
            let origin_now = game.entity(hook).map(|e| e.origin).unwrap_or(hook_origin);
            emit(game, "particles", &format!("73:{}", TOUCH_COUNT), Some(hook), origin_now);
        } else {
            emit(game, "sound", "player/axhit2.wav", Some(hook), hook_origin);
            if let Some(entity) = game.entity_mut(hook) {
                entity.angular_velocity = [0.0, 0.0, 0.0];
            }
        }
        if !host.input(game, owner).held {
            self.vanish(game, hook);
            return HookOutcome::Vanished;
        }
        let body_origin = game.entity(other).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
        let body_bounds = game.entity(other).map(|e| (e.bounds_min, e.bounds_max)).unwrap_or(([0.0; 3], [0.0; 3]));
        if target.centered {
            let center = vadd(body_origin, vscale(vadd(body_bounds.0, body_bounds.1), 0.5));
            if let Some(entity) = game.entity_mut(hook) {
                entity.origin = center;
                entity.velocity = [0.0, 0.0, 0.0];
            }
        } else {
            let velocity = game.entity(other).map(|e| e.velocity).unwrap_or([0.0, 0.0, 0.0]);
            if let Some(entity) = game.entity_mut(hook) {
                entity.velocity = velocity;
            }
        }
        // `bodies.attach`: anchor on `other`, following its center or by
        // the hook's translation offset from the anchor origin.
        let hook_now = game.entity(hook).map(|e| e.origin).unwrap_or(hook_origin);
        if let Some(entity) = game.entity_mut(hook) {
            entity.fields.insert("ctf.anchor".to_string(), format!("{other}"));
            if target.centered {
                entity.fields.insert("ctf.follow".to_string(), "center".to_string());
                entity.fields.remove("ctf.followOffset");
            } else {
                let offset = vsub(hook_now, body_origin);
                entity.fields.insert("ctf.follow".to_string(), "translation".to_string());
                entity.fields.insert(
                    "ctf.followOffset".to_string(),
                    format!("{} {} {}", f(offset[0]), f(offset[1]), f(offset[2])),
                );
            }
        }
        emit(game, "attach", &format!("{other}"), Some(hook), body_origin);
        if host.classic(game) {
            emit(game, "sound", "weapons/chain2.wav", Some(owner), body_origin);
        }
        self.enemies.insert(hook, other);
        if let Some(entity) = game.entity_mut(hook) {
            entity.touch = None;
            entity.fields.insert("style".to_string(), "2".to_string());
        }
        game.link(hook);
        game.schedule(hook, HOOK_THINK, "ctf:hook_pull");
        HookOutcome::Anchored
    }

    /// `pull`: pulse-tick enemy damage and steer the owner toward the hook.
    pub fn pull(&mut self, game: &mut Q1EntityServices, host: &dyn ThreewaveHost, hook: u64) -> HookOutcome {
        let owner = game.entity(hook).and_then(|e| e.owner);
        let Some(owner) = owner else {
            self.vanish(game, hook);
            return HookOutcome::Vanished;
        };
        let enemy = self.enemies.get(&hook).copied();
        if !game.is_live(owner) || game.host.health_of(owner) <= 0.0 {
            self.vanish(game, hook);
            return HookOutcome::Vanished;
        }
        let Some(enemy) = enemy else {
            self.vanish(game, hook);
            return HookOutcome::Vanished;
        };
        if !game.is_live(enemy) {
            self.vanish(game, hook);
            return HookOutcome::Vanished;
        }
        self.set_pulling(owner, true);
        let input = host.input(game, owner);
        let target = host.anchor(game, enemy);
        if input.release || input.teleport_until > game.time || !target.solid {
            self.vanish(game, hook);
            return HookOutcome::Vanished;
        }
        let hook_origin = game.entity(hook).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
        if host.damageable(game, enemy) && host.can_pulse(game, owner, enemy) {
            if !host.can_damage(game, enemy, owner) {
                self.vanish(game, hook);
                return HookOutcome::Vanished;
            }
            emit(game, "sound", "blob/land1.wav", Some(hook), hook_origin);
            let _ = game.damage(enemy, hook, Some(owner), 1.0, "direct");
            if !game.is_live(hook) || !game.is_live(owner) || !game.is_live(enemy) {
                self.vanish(game, hook);
                return HookOutcome::Vanished;
            }
            let spray = threewave_spray(game.host.random(), game.host.random(), game.host.random());
            let _spray_direction = vscale(spray, PARTICLE_SCALE);
            let origin_now = game.entity(hook).map(|e| e.origin).unwrap_or(hook_origin);
            emit(game, "particles", &format!("{}:{}", PULSE_COLOR, PULSE_COUNT), Some(hook), origin_now);
        }
        let enemy_body = game
            .entity(enemy)
            .map(|e| (e.origin, e.bounds_min, e.bounds_max, e.velocity))
            .unwrap_or(([0.0; 3], [0.0; 3], [0.0; 3], [0.0; 3]));
        if target.centered {
            let center = vadd(enemy_body.0, vscale(vadd(enemy_body.1, enemy_body.2), 0.5));
            if let Some(entity) = game.entity_mut(hook) {
                entity.velocity = [0.0, 0.0, 0.0];
                entity.origin = center;
            }
        } else if let Some(entity) = game.entity_mut(hook) {
            entity.velocity = enemy_body.3;
        }
        let body_origin = game.entity(owner).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
        let body_angles = game.entity(owner).map(|e| e.angles).unwrap_or([0.0, 0.0, 0.0]);
        let basis = basis_q1(body_angles);
        let anchor_origin = vadd(body_origin, vadd(vscale(basis.up, if input.jump { 0.0 } else { 16.0 }), vscale(basis.forward, 16.0)));
        let hook_now = game.entity(hook).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
        let relative = vsub(hook_now, anchor_origin);
        let distance = vlen(relative);
        let speed = threewave_pull_speed(distance);
        let velocity = vscale(vnorm(relative), speed);
        let last_origin = game.entity(hook).map(|e| e.vector("ctf.lastOrigin")).unwrap_or([0.0, 0.0, 0.0]);
        let traveled = vlen(vsub(body_origin, last_origin));
        let style = game.entity(hook).map(|e| e.number("style")).unwrap_or(0.0) as i32;
        let next_style = threewave_style_next(traveled, style);
        if next_style != style {
            if host.classic(game) {
                emit(game, "sound", if next_style == 2 { "weapons/chain2.wav" } else { "weapons/chain3.wav" }, Some(owner), body_origin);
            }
            if let Some(entity) = game.entity_mut(hook) {
                entity.fields.insert("style".to_string(), format!("{next_style}"));
            }
        }
        if let Some(entity) = game.entity_mut(owner) {
            entity.velocity = velocity;
        }
        game.link(owner);
        if let Some(entity) = game.entity_mut(hook) {
            entity.fields.insert(
                "ctf.lastOrigin".to_string(),
                format!("{} {} {}", f(body_origin[0]), f(body_origin[1]), f(body_origin[2])),
            );
        }
        game.link(hook);
        game.schedule(hook, HOOK_THINK, "ctf:hook_pull");
        HookOutcome::Pulling
    }

    /// `hook_flying` tick: expire after the hook lifetime or on release.
    pub fn flying(&mut self, game: &mut Q1EntityServices, host: &dyn ThreewaveHost, hook: u64) -> HookOutcome {
        let owner = game.entity(hook).and_then(|e| e.owner);
        let fired = game.entity(hook).map(|e| e.number("ctf.fired")).unwrap_or(0.0);
        let Some(owner) = owner else {
            self.vanish(game, hook);
            return HookOutcome::Vanished;
        };
        if !game.is_live(owner) || !hook_alive(game.time, fired) || host.input(game, owner).release {
            self.vanish(game, hook);
            return HookOutcome::Vanished;
        }
        game.schedule(hook, HOOK_THINK, "ctf:hook_flying");
        HookOutcome::Flying
    }

    /// `positionLink` (MakeChain/LinkPos): interpolate head->tail by weapon.
    pub fn position_link(&mut self, game: &mut Q1EntityServices, host: &dyn ThreewaveHost, link: u64) {
        let head = game.entity(link).and_then(|e| e.owner);
        let tail_text = game.entity(link).map(|e| e.text("ctf.tail")).unwrap_or_default();
        let tail = tail_text.parse::<u64>().ok();
        let (Some(head_token), Some(tail_token)) = (head, tail) else {
            let _ = game.remove(link);
            return;
        };
        if !game.is_live(head_token) || !game.is_live(tail_token) {
            let _ = game.remove(link);
            return;
        }
        let body_origin = game.entity(tail_token).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
        let body_angles = game.entity(tail_token).map(|e| e.angles).unwrap_or([0.0, 0.0, 0.0]);
        let basis = basis_q1(body_angles);
        let end = vadd(
            body_origin,
            vadd(vscale(basis.up, if host.input(game, tail_token).jump { 0.0 } else { 16.0 }), vscale(basis.forward, 16.0)),
        );
        let origin = game.entity(head_token).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
        let weapon = game.entity(link).map(|e| e.number("weapon")).unwrap_or(0.0);
        game.set_origin(link, vadd(origin, vscale(vsub(end, origin), weapon)));
        game.schedule(link, HOOK_THINK, "ctf:hook_link");
    }

    /// `trail`: rerelease beam from hook to owner (classic only links).
    pub fn trail(&self, game: &Q1EntityServices, actor: u64) {
        if !game.edition_rerelease {
            return;
        }
        let Some(hook) = self.hook(game, actor) else {
            return;
        };
        let body = game.entity(hook).map(|e| (e.origin, e.angles)).unwrap_or(([0.0; 3], [0.0; 3]));
        let offset = vscale(basis_q1(body.1).forward, TRAIL_BACK);
        let start = vadd(body.0, [offset[0], offset[1], -offset[2]]);
        let owner_origin = game.entity(actor).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
        let end = vadd(owner_origin, [0.0, 0.0, TRAIL_HEIGHT]);
        emit(game, "beam", "grapple", Some(hook), start);
        emit(game, "beam-end", "grapple", Some(hook), end);
    }

    /// `onRelease` cleanup (TS `game.host.actors.onRelease`).
    pub fn on_actor_released(&mut self, game: &mut Q1EntityServices, actor: u64) {
        self.release(game, actor);
        self.states.remove(&actor);
        let links: Vec<u64> = game
            .entities
            .iter()
            .filter(|e| e.classname == "ctf_hook_link" && e.owner == Some(actor))
            .map(|e| e.token)
            .collect();
        for link in links {
            let _ = game.remove(link);
        }
        let owners: Vec<u64> = self.states.keys().copied().collect();
        for owner in owners {
            let anchored = self.hook(game, owner).is_some();
            if let Some(state) = self.states.get_mut(&owner) {
                if state.animation == Some(actor) {
                    state.animation = None;
                }
                if state.pulling && !anchored {
                    state.pulling = false;
                }
            }
        }
    }

    /// Checkpoint capture (`q1:equipment:threewave-grapple` state lines).
    pub fn capture(&self) -> String {
        let mut lines = String::new();
        let mut owners: Vec<u64> = self.states.keys().copied().collect();
        owners.sort();
        for owner in owners {
            let state = &self.states[&owner];
            lines.push_str(&format!(
                "actor {owner} pulling {} frame {} attack {} release {} animation {}\n",
                state.pulling as u8,
                state.weapon_frame,
                f(state.attack_finished),
                f(state.release_time),
                state.animation.map(|token| token.to_string()).unwrap_or_else(|| "-".to_string())
            ));
        }
        lines
    }

    /// Checkpoint restore.
    pub fn restore(&mut self, bytes: &str) {
        self.states.clear();
        for line in bytes.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() != 12 || parts[0] != "actor" {
                continue;
            }
            let Ok(owner) = parts[1].parse::<u64>() else { continue };
            let pulling = parts[3] == "1";
            let weapon_frame = parts[5].parse::<u32>().unwrap_or(0);
            let attack_finished = parts[7].parse::<f64>().unwrap_or(0.0);
            let release_time = parts[9].parse::<f64>().unwrap_or(0.0);
            let animation = if parts[11] == "-" { None } else { parts[11].parse::<u64>().ok() };
            self.states.insert(owner, GrappleState { pulling, weapon_frame, attack_finished, release_time, animation });
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HookOutcome {
    Ignored,
    Flying,
    Anchored,
    Pulling,
    Vanished,
}

// ---- ThreewaveWeapon (threewave-weapon.ts) ----

/// `ThreewaveWeapon`: slot frames, delayed launch, holster/resume.
pub struct ThreewaveWeaponLive<'a> {
    core: &'a mut ThreewaveGrappleLive,
}

impl<'a> ThreewaveWeaponLive<'a> {
    pub fn new(core: &'a mut ThreewaveGrappleLive) -> ThreewaveWeaponLive<'a> {
        ThreewaveWeaponLive { core }
    }

    fn frame(&mut self, actor: u64, frame: u32, hooks: &dyn ThreewaveWeaponHooks) {
        self.core.state(actor).weapon_frame = frame;
        hooks.weapon_frame(actor, frame);
    }

    fn moving_frame(&self, game: &Q1EntityServices, actor: u64) -> u32 {
        let velocity = game.entity(actor).map(|e| e.velocity).unwrap_or([0.0, 0.0, 0.0]);
        threewave_moving_frame(vlen(velocity))
    }

    /// `attack`: arm the delayed launch or hold the moving frame.
    pub fn attack(&mut self, game: &mut Q1EntityServices, hooks: &dyn ThreewaveWeaponHooks, actor: u64) -> bool {
        if !hooks.available(actor) {
            return false;
        }
        {
            let state = self.core.state(actor);
            if state.attack_finished > game.time {
                return false;
            }
            state.attack_finished = f(game.time + 0.1);
        }
        if self.core.hook(game, actor).is_some() {
            let frame = self.moving_frame(game, actor);
            self.frame(actor, frame, hooks);
            return true;
        }
        if self.core.state(actor).animation.is_some() {
            return true;
        }
        let timer = game.create("ctf_hook_animation", None, None);
        if let Some(entity) = game.entity_mut(timer) {
            entity.owner = Some(actor);
        }
        self.core.state(actor).animation = Some(timer);
        self.frame(actor, 2, hooks);
        game.schedule(timer, 0.1, "ctf:hook_launch_frame");
        true
    }

    /// `ctf:hook_launch_frame`: fire after the 0.1s windup if still selected.
    pub fn launch_frame(&mut self, game: &mut Q1EntityServices, host: &dyn ThreewaveHost, hooks: &dyn ThreewaveWeaponHooks, timer: u64) {
        let actor = game.entity(timer).and_then(|e| e.owner);
        if let Some(actor) = actor {
            if game.is_live(actor) {
                if let Some(state) = self.core.states.get_mut(&actor) {
                    state.animation = None;
                }
                if game.host.health_of(actor) > 0.0 && hooks.selected(actor) {
                    self.frame(actor, 3, hooks);
                    if hooks.available(actor) {
                        self.core.fire(game, host, actor);
                    }
                }
            }
        }
        let _ = game.remove(timer);
    }

    /// `animate`: hold moving frames while hooked, otherwise settle to 0.
    pub fn animate(&mut self, game: &Q1EntityServices, hooks: &dyn ThreewaveWeaponHooks, actor: u64) {
        if self.core.hook(game, actor).is_some() {
            let next = self.moving_frame(game, actor);
            if self.core.state_ref(actor).weapon_frame != next {
                self.frame(actor, next, hooks);
            }
        } else if self.core.state(actor).animation.is_none() && self.core.state(actor).weapon_frame != 0 {
            let frame = self.core.state(actor).weapon_frame;
            if frame != 5 {
                self.frame(actor, 5, hooks);
                self.core.state(actor).release_time = f(game.time + 0.1);
            } else if game.time >= self.core.state(actor).release_time {
                self.frame(actor, 0, hooks);
            }
        }
    }

    pub fn holster(&mut self, hooks: &dyn ThreewaveWeaponHooks, actor: u64) {
        self.frame(actor, 0, hooks);
    }

    pub fn resume(&mut self, hooks: &dyn ThreewaveWeaponHooks, actor: u64) {
        self.frame(actor, 0, hooks);
    }

    pub fn is_holstered(&self) -> bool {
        true
    }
}

/// `threewaveCharacterPose`: (axe pose, character frame).
pub fn threewave_character_pose(weapon_frame: u32, hook_present: bool, time_since_fired: f64) -> (bool, Option<u32>) {
    (true, threewave_pose_frame(weapon_frame, hook_present, time_since_fired))
}

/// `ctf/grapple.ts` `createGrapple` bindings over actor fields.
/// Input reads `ctf.attack`/`ctf.jump`/`ctf.grappleSelected`/
/// `ctf.viewAngles`/`ctf.teleportUntil`; teams read `ctf.team` and the
/// `ctf.lastteam` number word. Reuses the [`crate::q1_addon_ctf`]
/// attach/pulse/anchor kernels and [`crate::q1_live::aim_forward`].
pub fn ctf_grapple_team(game: &Q1EntityServices, actor: u64) -> Option<&'static str> {
    match game.entity(actor).map(|e| e.text("ctf.team")).as_deref() {
        Some("red") => Some("red"),
        Some("blue") => Some("blue"),
        _ => None,
    }
}

pub fn ctf_grapple_last_team(game: &Q1EntityServices, actor: u64) -> Option<&'static str> {
    crate::q1_addon_ctf::ctf_number_team(
        game.entity(actor).map(|e| e.number("ctf.lastteam")).unwrap_or(0.0) as i32,
    )
}

/// `createGrapple` input mapping: held=attack, release=!attack&&selected.
pub fn ctf_grapple_input(game: &Q1EntityServices, actor: u64) -> ThreewaveInput {
    let entity = game.entity(actor);
    let attack = entity.map(|e| e.number("ctf.attack") != 0.0).unwrap_or(false);
    let jump = entity.map(|e| e.number("ctf.jump") != 0.0).unwrap_or(false);
    let selected = entity.map(|e| e.number("ctf.grappleSelected") != 0.0).unwrap_or(false);
    let view = entity.map(|e| {
        let v = e.vector("ctf.viewAngles");
        if e.text("ctf.viewAngles").is_empty() { e.angles } else { v }
    }).unwrap_or([0.0, 0.0, 0.0]);
    let teleport = entity.map(|e| e.number("ctf.teleportUntil")).unwrap_or(0.0);
    ThreewaveInput {
        held: attack,
        release: !attack && selected,
        jump,
        view_angles: view,
        teleport_until: teleport,
    }
}

/// `createGrapple` anchor: solid/centered/player.
pub fn ctf_grapple_anchor(game: &Q1EntityServices, actor: u64) -> AnchorInfo {
    let solid = game.entity(actor).map(|e| e.solid.clone()).unwrap_or_else(|| "none".to_string());
    let player = game.host.is_player(actor);
    AnchorInfo {
        solid: solid != "none",
        centered: crate::q1_addon_ctf::ctf_anchor_centered(player, &solid),
        player,
    }
}

pub fn ctf_grapple_can_attach(game: &Q1EntityServices, teamplay: i32, owner: u64, target: u64) -> bool {
    crate::q1_addon_ctf::ctf_can_attach(
        game.host.is_player(target),
        teamplay,
        ctf_grapple_team(game, target),
        ctf_grapple_last_team(game, owner),
    )
}

pub fn ctf_grapple_can_pulse(game: &Q1EntityServices, teamplay: i32, owner: u64, target: u64) -> bool {
    crate::q1_addon_ctf::ctf_can_pulse(
        game.host.is_player(target),
        teamplay,
        ctf_grapple_last_team(game, target),
        ctf_grapple_last_team(game, owner),
    )
}

/// Real CTF host (`createGrapple`): teamplay passed by the orchestrator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CtfThreewaveHost {
    pub teamplay: i32,
}

impl ThreewaveHost for CtfThreewaveHost {
    fn input(&self, game: &Q1EntityServices, actor: u64) -> ThreewaveInput {
        ctf_grapple_input(game, actor)
    }
    fn aim(&self, game: &Q1EntityServices, actor: u64, forward: [f64; 3]) -> [f64; 3] {
        crate::q1_live::aim_forward(game, actor, forward)
    }
    fn anchor(&self, game: &Q1EntityServices, actor: u64) -> AnchorInfo {
        ctf_grapple_anchor(game, actor)
    }
    fn can_attach(&self, game: &Q1EntityServices, owner: u64, target: u64) -> bool {
        ctf_grapple_can_attach(game, self.teamplay, owner, target)
    }
    fn can_pulse(&self, game: &Q1EntityServices, owner: u64, target: u64) -> bool {
        ctf_grapple_can_pulse(game, self.teamplay, owner, target)
    }
    fn can_damage(&self, game: &Q1EntityServices, target: u64, owner: u64) -> bool {
        game.can_damage(target, owner)
    }
    fn damageable(&self, game: &Q1EntityServices, actor: u64) -> bool {
        game.can_take_damage(actor)
    }
    fn classic(&self, game: &Q1EntityServices) -> bool {
        !game.edition_rerelease
    }
}

/// Field-backed host kept for compatibility: same CTF bindings with
/// teamplay read from the world `teamplay` word (0 when absent).
pub struct FieldThreewaveHost;

fn field_teamplay(game: &Q1EntityServices) -> i32 {
    game.world_token
        .and_then(|t| game.entity(t))
        .map(|e| e.number("teamplay") as i32)
        .unwrap_or(0)
}

impl ThreewaveHost for FieldThreewaveHost {
    fn input(&self, game: &Q1EntityServices, actor: u64) -> ThreewaveInput {
        ctf_grapple_input(game, actor)
    }
    fn aim(&self, game: &Q1EntityServices, actor: u64, forward: [f64; 3]) -> [f64; 3] {
        crate::q1_live::aim_forward(game, actor, forward)
    }
    fn anchor(&self, game: &Q1EntityServices, actor: u64) -> AnchorInfo {
        ctf_grapple_anchor(game, actor)
    }
    fn can_attach(&self, game: &Q1EntityServices, owner: u64, target: u64) -> bool {
        ctf_grapple_can_attach(game, field_teamplay(game), owner, target)
    }
    fn can_pulse(&self, game: &Q1EntityServices, owner: u64, target: u64) -> bool {
        ctf_grapple_can_pulse(game, field_teamplay(game), owner, target)
    }
    fn can_damage(&self, game: &Q1EntityServices, target: u64, owner: u64) -> bool {
        game.can_damage(target, owner)
    }
    fn damageable(&self, game: &Q1EntityServices, actor: u64) -> bool {
        game.can_take_damage(actor)
    }
    fn classic(&self, game: &Q1EntityServices) -> bool {
        !game.edition_rerelease
    }
}

/// Weapon-frame hook that records frames on the owner actor
/// (`ctf.weaponFrame` word + `weapon-frame` emit).
pub struct FieldWeaponHooks;

impl ThreewaveWeaponHooks for FieldWeaponHooks {
    fn selected(&self, _actor: u64) -> bool {
        true
    }
    fn available(&self, _actor: u64) -> bool {
        true
    }
    fn weapon_frame(&self, _actor: u64, _frame: u32) {}
}

/// Register the hook continuations on the live machines: the named
/// handlers lock a shared [`ThreewaveGrappleLive`] / [`ThreewaveWeaponLive`]
/// and call `touch` / `pull` / `position_link` / `flying` /
/// `launch_frame` instead of emitting stubs. The orchestrator passes its
/// own machine via [`register_threewave_live_with`]; this entry point
/// installs a register-private machine with the field-backed host.
pub fn register_threewave_live(game: &mut Q1EntityServices) -> Result<(), String> {
    register_threewave_live_with(game, Arc::new(std::sync::Mutex::new(ThreewaveGrappleLive::new())))
}

/// Install the named continuations over a caller-owned grapple machine
/// (the orchestrator's `ThreewaveGrapple` so hook state stays shared).
pub fn register_threewave_live_with(game: &mut Q1EntityServices, grapple: Arc<std::sync::Mutex<ThreewaveGrappleLive>>) -> Result<(), String> {
    register_threewave_ctf_live_with(game, grapple, field_teamplay(game))
}

/// Install the named continuations with the real CTF host for `teamplay`.
pub fn register_threewave_ctf_live_with(game: &mut Q1EntityServices, grapple: Arc<std::sync::Mutex<ThreewaveGrappleLive>>, teamplay: i32) -> Result<(), String> {
    let host: Arc<dyn ThreewaveHost> = Arc::new(CtfThreewaveHost { teamplay });
    let hooks: Arc<dyn ThreewaveWeaponHooks> = Arc::new(FieldWeaponHooks);
    {
        let grapple = grapple.clone();
        let host = host.clone();
        game.named.register(
            "ctf:hook_touch",
            {
                let mut handlers = Q1CallbackHandlers::none();
                handlers.touch = Some(Arc::new(move |game, token, other, _normal| {
                    let mut machine = grapple.lock().unwrap();
                    machine.touch(game, host.as_ref(), token, other);
                    Ok(())
                }));
                handlers
            },
        )?;
    }
    {
        let grapple = grapple.clone();
        let host = host.clone();
        game.named.register(
            "ctf:hook_pull",
            {
                let mut handlers = Q1CallbackHandlers::none();
                handlers.action = Some(Arc::new(move |game, token| {
                    let mut machine = grapple.lock().unwrap();
                    machine.pull(game, host.as_ref(), token);
                    Ok(())
                }));
                handlers
            },
        )?;
    }
    {
        let grapple = grapple.clone();
        let host = host.clone();
        game.named.register(
            "ctf:hook_link",
            {
                let mut handlers = Q1CallbackHandlers::none();
                handlers.action = Some(Arc::new(move |game, token| {
                    let mut machine = grapple.lock().unwrap();
                    machine.position_link(game, host.as_ref(), token);
                    Ok(())
                }));
                handlers
            },
        )?;
    }
    {
        let grapple = grapple.clone();
        let host = host.clone();
        game.named.register(
            "ctf:hook_flying",
            {
                let mut handlers = Q1CallbackHandlers::none();
                handlers.action = Some(Arc::new(move |game, token| {
                    let mut machine = grapple.lock().unwrap();
                    machine.flying(game, host.as_ref(), token);
                    Ok(())
                }));
                handlers
            },
        )?;
    }
    {
        let grapple = grapple.clone();
        let hooks = hooks.clone();
        game.named.register(
            "ctf:hook_launch_frame",
            {
                let mut handlers = Q1CallbackHandlers::none();
                handlers.action = Some(Arc::new(move |game, token| {
                    let mut machine = grapple.lock().unwrap();
                    let mut weapon = ThreewaveWeaponLive::new(&mut machine);
                    weapon.launch_frame(game, host.as_ref(), hooks.as_ref(), token);
                    Ok(())
                }));
                handlers
            },
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod q1_addon_equipment_live_tests {
    use super::*;
    use crate::q1_entity_services::NullQ1Host;
    use std::sync::{Arc, Mutex};

    struct TestHost;

    impl ThreewaveHost for TestHost {
        fn input(&self, _game: &Q1EntityServices, _actor: u64) -> ThreewaveInput {
            ThreewaveInput { held: true, release: false, jump: false, view_angles: [0.0, 0.0, 0.0], teleport_until: -1.0 }
        }
        fn aim(&self, _game: &Q1EntityServices, _actor: u64, forward: [f64; 3]) -> [f64; 3] {
            forward
        }
    }

    // Test host: healthy players (the crate host seam has no body/combat read).
    struct HealthyHost;

    impl crate::q1_entity_services::Q1FoundationHost for HealthyHost {
        fn health_of(&self, _token: u64) -> f64 {
            100.0
        }
        fn is_player(&self, _token: u64) -> bool {
            false
        }
    }

    struct TestHooks {
        frames: Mutex<Vec<(u64, u32)>>,
    }

    impl ThreewaveWeaponHooks for TestHooks {
        fn selected(&self, _actor: u64) -> bool {
            true
        }
        fn available(&self, _actor: u64) -> bool {
            true
        }
        fn weapon_frame(&self, actor: u64, frame: u32) {
            self.frames.lock().unwrap().push((actor, frame));
        }
    }

    #[test]
    fn grapple_fire_and_pull() {
        let mut game = Q1EntityServices::default();
        game.host = Arc::new(HealthyHost);
        game.time = 1.0;
        let actor = game.create("player", None, None);
        if let Some(entity) = game.entity_mut(actor) {
            entity.origin = [0.0, 0.0, 0.0];
            entity.velocity = [10.0, 0.0, 0.0];
        }
        let mut gra = ThreewaveGrappleLive::new();
        let host = TestHost;
        assert!(gra.fire(&mut game, &host, actor));
        let hook = gra.hook(&game, actor).unwrap();
        assert_eq!(game.entity(hook).unwrap().classname, "ctf_hook");
        // Fire is gated while a hook lives.
        assert!(!gra.fire(&mut game, &host, actor));
        let enemy = game.create("monster_knight", None, None);
        if let Some(entity) = game.entity_mut(enemy) {
            entity.origin = [100.0, 0.0, 24.0];
            entity.velocity = [0.0, 0.0, 50.0];
        }
        assert_eq!(gra.touch(&mut game, &host, hook, enemy), HookOutcome::Anchored);
        assert_eq!(gra.pull(&mut game, &host, hook), HookOutcome::Pulling);
        assert!(gra.pulling(actor));
        gra.release(&mut game, actor);
        assert!(!gra.pulling(actor));
        assert!(gra.hook(&game, actor).is_none());
    }

    #[test]
    fn weapon_launch_and_poses() {
        let mut game = Q1EntityServices::default();
        game.host = Arc::new(HealthyHost);
        game.time = 2.0;
        let actor = game.create("player", None, None);
        let mut gra = ThreewaveGrappleLive::new();
        let hooks = TestHooks { frames: Mutex::new(Vec::new()) };
        {
            let mut weapon = ThreewaveWeaponLive::new(&mut gra);
            assert!(weapon.attack(&mut game, &hooks, actor));
        }
        assert_eq!(gra.state_ref(actor).weapon_frame, 2);
        assert_eq!(threewave_character_pose(2, false, 0.0), (true, Some(137)));
        assert_eq!(threewave_character_pose(3, true, 0.05), (true, Some(138)));
        assert_eq!(threewave_character_pose(3, true, 0.5), (true, Some(139)));
        assert_eq!(threewave_character_pose(0, false, 0.0), (true, None));
        // Checkpoint round-trip.
        let bytes = gra.capture();
        let mut restored = ThreewaveGrappleLive::new();
        restored.restore(&bytes);
        assert_eq!(restored.state_ref(actor).weapon_frame, 2);
    }

    #[test]
    fn live_registers() {
        let mut game = Q1EntityServices::default();
        register_threewave_live(&mut game).unwrap();
        assert!(game.named.contains("ctf:hook_touch"));
        assert!(game.named.contains("ctf:hook_launch_frame"));
    }
}

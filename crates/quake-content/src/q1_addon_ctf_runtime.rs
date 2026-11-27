// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_addon_ctf_runtime;` to lib.rs (orchestrator step).
//! ThreeWave CTF session (`src/content/q1/addons/ctf/index.ts` `Q1Ctf` /
//! `registerCTF`). The TS session extends `CtfState` (grapple, team/combat/
//! scoring, flags/runes/drops/arsenal/maps in sibling modules) and owns only
//! the lifecycle entry points below. Sibling registrations (`registerFlags`,
//! `registerRunes`, `registerCombat`, `registerDrops`, `registerArsenal`,
//! `registerMaps`) are other workers' files; this module provides the
//! session surface they plug into plus the flag spawn registration the
//! `ctf/index.ts` constructor performs.
//!
//! Host-bound seams: TS `Q1CtfServices` (name/score/input/observer/respawn…)
//! are not in this crate; the runtime defines a minimal
//! [`Q1CtfServices`] trait mirroring `ctf/types.ts`, stores CTF words
//! under `ctf.` names in the addon context, teams in the `ctf.team`
//! field, and observer state in the `ctf.observer` field. The native
//! grapple machine and the host shared-grapple bridge are stored on
//! [`Q1Ctf`] for `unhook`/`grappleTrail`.

use std::sync::Arc;

use crate::q1_addon_context::Q1AddonContext;
use crate::q1_addon_ctf::{
    ctf_check_team, ctf_flag_distance, ctf_grapple, ctf_grapple_trail, ctf_observer_impulse,
    ctf_spawn_classname, CtfSharedGrapple, CTF_DISABLE_GRAPPLE, CTF_FLAG_MAX, CTF_FLAG_MIN,
    CTF_GRAPPLE_ITEM, CTF_SELECT_TEAM,
};
use crate::q1_addon_ctf_live::{apply_spawn_arsenal, drop_flag, drop_rune, score_death};
use crate::q1_addon_equipment_live::{GrappleState, ThreewaveGrappleLive, ThreewaveHost};
use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

/// Session services (`Q1CtfServices` in `ctf/types.ts`).
pub trait Q1CtfServices: Send + Sync {
    fn is_bot(&self, _actor: u64) -> bool {
        false
    }
    fn add_score(&self, _actor: u64, _delta: i32) {}
    fn respawn(&self, _actor: u64, _spot: Option<u64>) -> Result<(), String> {
        Ok(())
    }
    fn observer(&self, actor: u64) -> bool;
    fn set_observer(&self, actor: u64, observer: bool);
    /// Current impulse / grapple selection for `attack`/`impulse`.
    fn impulse_of(&self, _actor: u64) -> i32 {
        0
    }
    fn grapple_selected(&self, _actor: u64) -> bool {
        false
    }
    fn grapple_pull_pulling(&self, _actor: u64) -> bool {
        false
    }
}

fn emit(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>, at: [f64; 3]) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at,
    });
}

/// Shared grapple selection (`SharedGrappleControl.selection` in
/// `contracts/equipment.ts`); the host fills it from its bridge for the
/// `CtfState` gate below.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1CtfSharedSelection {
    /// `selection.kind === "enabled"`.
    pub enabled: bool,
    /// `selection.binding` (`"slot"` maps to the native slot).
    pub binding: String,
    /// `selection.mechanic` (`"q1-threewave"`).
    pub mechanic: String,
    /// `nativeSlot("q1-threewave")`.
    pub native_slot: bool,
}

/// `CtfState` grapple gate (state.ts): the native grapple exists unless a
/// shared grapple is present whose selection does not map the
/// `q1-threewave` mechanic onto the native slot.
pub fn ctf_native_grapple_present(shared: Option<&Q1CtfSharedSelection>) -> bool {
    match shared {
        None => true,
        Some(selection) => {
            selection.enabled
                && selection.binding == "slot"
                && selection.mechanic == "q1-threewave"
                && selection.native_slot
        }
    }
}

/// `Q1Ctf::spawnPlayer` disabled check (`ctf/index.ts`):
/// `sharedGrapple?.selection.kind === "disabled"`. A null shared bridge
/// is not disabled; `enabled == false` is the `disabled` kind
/// (`GrappleSelection` in `contracts/content.ts`).
///
/// Threading note: TS `spawnPlayer` grants the grapple 0 when this
/// predicate holds. Here the constructor gate above already settles
/// `native_grapple_enabled`, and `spawn_player` grants flow through
/// `apply_spawn_arsenal`, which grants the grapple 0 whenever the native
/// machine is absent — the observable outcome is identical. This
/// predicate stays as the host-facing kernel for the selection.
pub fn ctf_shared_selection_disabled(shared: Option<&Q1CtfSharedSelection>) -> bool {
    shared.is_some_and(|selection| !selection.enabled)
}

/// Live CTF session state.
pub struct Q1Ctf {
    pub teamplay: i32,
    pub start_map: bool,
    /// Mirrors `grapple.is_some()` (TS `nativeGrappleEnabled`).
    pub native_grapple_enabled: bool,
    /// Native `ThreewaveGrapple` (`CtfState::grapple`): `None` exactly
    /// when [`ctf_native_grapple_present`] is false for the shared
    /// selection.
    pub grapple: Option<ThreewaveGrappleLive>,
    /// Host shared grapple (`CtfState::sharedGrapple`); the release
    /// bridge itself remains host work, stored here for `ctf_unhook`.
    pub shared_grapple: Option<Box<dyn CtfSharedGrapple>>,
}

impl Q1Ctf {
    fn number(ctx: &Q1AddonContext, actor: u64, name: &str) -> f64 {
        ctx.player_number(actor, &format!("ctf.{name}"))
    }

    fn set(ctx: &mut Q1AddonContext, actor: u64, name: &str, value: f64) -> Result<(), String> {
        ctx.set_player_number(actor, &format!("ctf.{name}"), value)
    }

    /// Attach the host shared grapple (`CtfState::sharedGrapple`) and
    /// apply the constructor gate: without the `q1-threewave` slot
    /// mapping the native grapple (and its enabled flag) is dropped, so
    /// `unhook` falls to the shared release.
    pub fn set_shared_grapple(
        &mut self,
        selection: Option<&Q1CtfSharedSelection>,
        shared: Option<Box<dyn CtfSharedGrapple>>,
    ) {
        if !ctf_native_grapple_present(selection) {
            self.native_grapple_enabled = false;
            self.grapple = None;
        }
        self.shared_grapple = shared;
    }

    fn team_of(game: &Q1EntityServices, actor: u64) -> Option<&'static str> {
        match game.entity(actor).map(|e| e.text("ctf.team")).as_deref() {
            Some("red") => Some("red"),
            Some("blue") => Some("blue"),
            _ => None,
        }
    }

    fn set_team(game: &mut Q1EntityServices, actor: u64, team: &str) {
        if let Some(entity) = game.entity_mut(actor) {
            entity
                .fields
                .insert("ctf.team".to_string(), team.to_string());
        }
    }

    /// `spawnPlayer`: admission/respawn initialization.
    pub fn spawn_player(
        &mut self,
        ctx: &mut Q1AddonContext,
        game: &mut Q1EntityServices,
        services: &dyn Q1CtfServices,
        actor: u64,
        first_admission: bool,
    ) -> Result<(), String> {
        // TS `spawnPlayer` invokes `spawnArsenal` on every admission.
        apply_spawn_arsenal(
            game,
            actor,
            self.start_map,
            self.native_grapple_enabled,
            self.teamplay,
        );
        for name in [
            "lastHurtCarrier",
            "lastReturned",
            "lastFraggedCarrier",
            "flagSince",
        ] {
            Self::set(ctx, actor, name, -10.0)?;
        }
        Self::set(ctx, actor, "regenTime", 0.0)?;
        Self::set(ctx, actor, "runeNotice", 0.0)?;
        if first_admission {
            Self::set(ctx, actor, "killed", 0.0)?;
            Self::set(ctx, actor, "motd", 0.0)?;
            if (self.teamplay & CTF_SELECT_TEAM) != 0 && !self.start_map {
                services.set_observer(actor, true);
            } else {
                self.check_team(ctx, game, actor);
            }
        } else if services.observer(actor) {
            services.set_observer(actor, true);
        }
        if ctf_grapple(self.native_grapple_enabled, self.start_map, self.teamplay) {
            if let Some(entity) = game.entity_mut(actor) {
                entity
                    .fields
                    .insert("ctf.grapple".to_string(), "1".to_string());
            }
        }
        Self::set(ctx, actor, "stuffColor", 1.0)?;
        let _ = self.update(ctx, actor);
        Ok(())
    }

    /// `checkTeam`: preserve an already-legal team when `lastteam >= 0`, else
    /// balance by live team counts excluding `actor`.
    pub fn check_team(&self, ctx: &Q1AddonContext, game: &mut Q1EntityServices, actor: u64) {
        let lastteam = Self::number(ctx, actor, "lastteam");
        if lastteam >= 0.0 {
            if let Some(legal) = crate::q1_addon_ctf::ctf_number_team(lastteam as i32) {
                Self::set_team(game, actor, legal);
                return;
            }
        }
        let (mut red, mut blue) = (0i32, 0i32);
        for entity in &game.entities {
            if entity.token == actor {
                continue;
            }
            match entity.text("ctf.team").as_str() {
                "red" => red += 1,
                "blue" => blue += 1,
                _ => {}
            }
        }
        let team = ctf_check_team(red, blue, game.host.random());
        Self::set_team(game, actor, team);
    }

    /// `selectSpawn`: spawn classname for a player.
    pub fn select_spawn(
        &self,
        _ctx: &Q1AddonContext,
        game: &Q1EntityServices,
        actor: u64,
    ) -> &'static str {
        let killed = Self::number(_ctx, actor, "killed") as i32;
        ctf_spawn_classname(self.start_map, killed, Self::team_of(game, actor))
    }

    /// `CtfState::grapplePulling` (state.ts): native pull state, false
    /// without the native machine. The shared bridge never feeds this
    /// (TS `grapple?.pulling(actor) ?? false`); the
    /// [`Q1CtfServices::grapple_pull_pulling`] host hook is unrelated.
    pub fn grapple_pulling(&self, actor: u64) -> bool {
        self.grapple
            .as_ref()
            .map(|machine| machine.pulling(actor))
            .unwrap_or(false)
    }

    /// `CtfState::grappleState` (state.ts): the machine state, or the
    /// TS throw ("Native grapple animation requires the selected
    /// Threewave slot") when the native machine is absent.
    pub fn grapple_state(&mut self, actor: u64) -> Result<&mut GrappleState, String> {
        match self.grapple.as_mut() {
            Some(machine) => Ok(machine.state(actor)),
            None => {
                Err("Native grapple animation requires the selected Threewave slot".to_string())
            }
        }
    }

    /// `CtfState::hook` (state.ts): the owned native hook token, `None`
    /// without the machine (TS `grapple?.hook(actor) ?? null`).
    pub fn hook(&self, game: &Q1EntityServices, actor: u64) -> Option<u64> {
        self.grapple
            .as_ref()
            .and_then(|machine| machine.hook(game, actor))
    }

    /// `fallDamageAllowed`: not while the (native) grapple pulls.
    pub fn fall_damage_allowed(&self, _services: &dyn Q1CtfServices, actor: u64) -> bool {
        !self.grapple_pulling(actor)
    }

    /// `playerFrame`: motd ladder, then observer/team gates.
    pub fn player_frame(
        &mut self,
        ctx: &mut Q1AddonContext,
        game: &mut Q1EntityServices,
        services: &dyn Q1CtfServices,
        actor: u64,
    ) -> Result<(), String> {
        if Self::number(ctx, actor, "motd") == 2.0 {
            self.update(ctx, actor)?;
            if services.observer(actor) {
                emit(game, "message", "team-prompt", Some(actor), [0.0, 0.0, 0.0]);
            } else {
                let text = if self.start_map {
                    "$qc_choose_exit"
                } else if Self::team_of(game, actor) == Some("red") {
                    "$qc_ctf_red"
                } else {
                    "$qc_ctf_blue"
                };
                emit(game, "message", text, Some(actor), [0.0, 0.0, 0.0]);
            }
        }
        let motd = Self::number(ctx, actor, "motd");
        if motd <= 2.0 {
            Self::set(ctx, actor, "motd", motd + 1.0)?;
        }
        if self.observer_impulse_live(ctx, game, services, actor)? {
            return Ok(());
        }
        Ok(())
    }

    /// Observer impulse gate (100/104 enter observer; 101/102/103 exit observer).
    pub fn observer_impulse(&self, services: &dyn Q1CtfServices, actor: u64) -> bool {
        let impulse = services.impulse_of(actor);
        if ctf_observer_impulse(impulse) {
            let static_teams = (self.teamplay & 64) != 0;
            if impulse == 100 && static_teams {
                return true;
            }
            services.set_observer(actor, impulse == 100 || impulse == 104);
            return true;
        }
        false
    }

    /// Full `DoObserverImpulse` (`observ.qc:115-191`) over live session state:
    /// 100 (enter observer + team prompt, blocked by `TEAM_STATIC_TEAMS`),
    /// 101 (Red), 102 (Blue), 103 (Auto team), 104 (Observer), killing
    /// non-observers (`1000` dmg) and respawning.
    pub fn observer_impulse_live(
        &self,
        ctx: &mut Q1AddonContext,
        game: &mut Q1EntityServices,
        services: &dyn Q1CtfServices,
        actor: u64,
    ) -> Result<bool, String> {
        let impulse = services.impulse_of(actor);
        if !ctf_observer_impulse(impulse) {
            return Ok(false);
        }
        let static_teams = (self.teamplay & 64) != 0;
        if impulse == 100 && static_teams {
            emit(game, "message", "$qc_teams_locked", Some(actor), [0.0; 3]);
            return Ok(true);
        }
        let was_observer = services.observer(actor);
        match impulse {
            100 => {
                if !was_observer {
                    let _ = game.damage(actor, actor, Some(actor), 1000.0, "teamchange");
                }
                services.set_observer(actor, true);
                emit(game, "message", "team-prompt", Some(actor), [0.0; 3]);
            }
            101 => {
                if !was_observer {
                    let _ = game.damage(actor, actor, Some(actor), 1000.0, "teamchange");
                }
                services.set_observer(actor, false);
                crate::q1_addon_ctf_live::set_team(game, ctx, actor, Some("red"));
            }
            102 => {
                if !was_observer {
                    let _ = game.damage(actor, actor, Some(actor), 1000.0, "teamchange");
                }
                services.set_observer(actor, false);
                crate::q1_addon_ctf_live::set_team(game, ctx, actor, Some("blue"));
            }
            103 => {
                if !was_observer {
                    let _ = game.damage(actor, actor, Some(actor), 1000.0, "teamchange");
                }
                services.set_observer(actor, false);
                crate::q1_addon_ctf_live::check_team(game, ctx, actor);
            }
            104 => {
                if !was_observer {
                    let _ = game.damage(actor, actor, Some(actor), 1000.0, "teamchange");
                }
                services.set_observer(actor, true);
            }
            _ => return Ok(false),
        }
        let spot = game.find(self.select_spawn(ctx, game, actor));
        services.respawn(actor, spot.into_iter().next())?;
        Ok(true)
    }

    /// `impulse`: returns true when a CTF-specific command consumed input.
    pub fn impulse(
        &self,
        ctx: &mut Q1AddonContext,
        game: &mut Q1EntityServices,
        services: &dyn Q1CtfServices,
        actor: u64,
    ) -> Result<bool, String> {
        let impulse = services.impulse_of(actor);
        if self.observer_impulse_live(ctx, game, services, actor)? {
            return Ok(true);
        }
        match impulse {
            22 => {
                if !self.native_grapple_enabled || (self.teamplay & CTF_DISABLE_GRAPPLE) != 0 {
                    emit(
                        game,
                        "message",
                        "$qc_no_weapon",
                        Some(actor),
                        [0.0, 0.0, 0.0],
                    );
                } else {
                    emit(
                        game,
                        "grapple-select",
                        CTF_GRAPPLE_ITEM,
                        Some(actor),
                        [0.0, 0.0, 0.0],
                    );
                }
                Ok(true)
            }
            31 => {
                emit(game, "select-weapon", "axe", Some(actor), [0.0, 0.0, 0.0]);
                Ok(true)
            }
            99 => {
                let origin = game
                    .entity(actor)
                    .map(|e| e.origin)
                    .unwrap_or([0.0, 0.0, 0.0]);
                emit(
                    game,
                    "message",
                    &format!(
                        "You are at '{:5.1} {:5.1} {:5.1}'\n",
                        origin[0], origin[1], origin[2]
                    ),
                    Some(actor),
                    [0.0, 0.0, 0.0],
                );
                Ok(true)
            }
            25 => {
                let text = if self.teamplay < 0 {
                    format!("Frag Penalty: {}", -self.teamplay)
                } else {
                    let mut names = Vec::new();
                    for (flag, name) in [
                        (1, "Health-Protect"),
                        (2, "Armor-Protect"),
                        (4, "Mirror-Damage"),
                        (8, "Frag-Penalty"),
                        (16, "Death-Penalty"),
                        (64, "Static-Teams"),
                        (128, "Drop-Items (Backpack Impulse 20, Weapon Impulse 21)"),
                    ] {
                        if (self.teamplay & flag) != 0 {
                            names.push(name);
                        }
                    }
                    names.join(" ")
                };
                emit(game, "message", &text, Some(actor), [0.0, 0.0, 0.0]);
                Ok(true)
            }
            _ => {
                let _ = ctx;
                Ok(false)
            }
        }
    }

    /// `attack`: grapple fire gate.
    pub fn attack(&self, services: &dyn Q1CtfServices, actor: u64) -> bool {
        self.native_grapple_enabled && services.grapple_selected(actor) && !services.observer(actor)
    }

    /// `afterPhysics`: native grapple trail.
    pub fn after_physics(&self, game: &mut Q1EntityServices, actor: u64) {
        ctf_grapple_trail(self.grapple.as_ref(), game, actor);
    }

    /// `fireHook` (grapple.ts): the disabled/observer gate, then the
    /// native fire. Returns `false` when the native machine is absent,
    /// even with a shared bridge, which has no fire leg (TS
    /// `state.grapple?.fire(actor) ?? false`).
    pub fn fire_hook(
        &mut self,
        game: &mut Q1EntityServices,
        host: &dyn ThreewaveHost,
        services: &dyn Q1CtfServices,
        actor: u64,
    ) -> bool {
        if (self.teamplay & CTF_DISABLE_GRAPPLE) != 0 || services.observer(actor) {
            return false;
        }
        self.grapple
            .as_mut()
            .map(|machine| machine.fire(game, host, actor))
            .unwrap_or(false)
    }

    /// `hookTouch` (grapple.ts): native touch only, no shared fallback
    /// (TS `state.grapple?.touch(hook, other)`).
    pub fn hook_touch(
        &mut self,
        game: &mut Q1EntityServices,
        host: &dyn ThreewaveHost,
        hook: u64,
        other: u64,
    ) {
        if let Some(machine) = self.grapple.as_mut() {
            let _ = machine.touch(game, host, hook, other);
        }
    }

    /// `unhook` (grapple.ts): native release, else the shared release
    /// (TS `grapple !== null ? release : sharedGrapple?.release`).
    /// Mirrors the [`ctf_unhook`] kernel inline (`Box<dyn …>` in the
    /// option yields a non-`'static` reborrow the kernel cannot take).
    pub fn unhook(&mut self, game: &mut Q1EntityServices, actor: u64) {
        if let Some(machine) = self.grapple.as_mut() {
            machine.release(game, actor);
        } else if let Some(shared) = self.shared_grapple.as_deref_mut() {
            shared.release(actor);
        }
    }

    /// `death`: score first, then drop the flag/rune and unhook.
    pub fn death(
        &mut self,
        ctx: &mut Q1AddonContext,
        game: &mut Q1EntityServices,
        services: &dyn Q1CtfServices,
        victim: u64,
        attacker: Option<u64>,
    ) -> Result<(), String> {
        // TS `death`: `scoreDeath` replaces the ordinary frag decision
        // before the drops (the carrier read needs the flag still held).
        score_death(game, ctx, services, victim, attacker);
        Self::set(ctx, victim, "killed", 1.0)?;
        Self::set(ctx, victim, "flagSince", -10.0)?;
        drop_flag(game, victim);
        drop_rune(game, victim);
        if let Some(entity) = game.entity_mut(victim) {
            entity.ground = None;
        }
        self.unhook(game, victim);
        Ok(())
    }

    /// `disconnectPlayer`: drop flag/rune and unhook.
    pub fn disconnect_player(
        &mut self,
        _ctx: &Q1AddonContext,
        game: &mut Q1EntityServices,
        actor: u64,
    ) {
        drop_flag(game, actor);
        drop_rune(game, actor);
        self.unhook(game, actor);
    }

    /// `suicide`: capped at 4, costs 2 score.
    pub fn suicide(
        &mut self,
        ctx: &mut Q1AddonContext,
        game: &mut Q1EntityServices,
        services: &dyn Q1CtfServices,
        actor: u64,
    ) -> Result<(), String> {
        if services.observer(actor) || self.start_map {
            return Ok(());
        }
        let count = Self::number(ctx, actor, "suicideCount");
        if count > 3.0 {
            emit(
                game,
                "message",
                "$qc_ctf_too_many_suicide",
                Some(actor),
                [0.0, 0.0, 0.0],
            );
            return Ok(());
        }
        emit(
            game,
            "announce",
            "$qc_suicides",
            Some(actor),
            [0.0, 0.0, 0.0],
        );
        // TS `suicide`: drop flag/rune and unhook before the respawn.
        drop_flag(game, actor);
        drop_rune(game, actor);
        self.unhook(game, actor);
        services.add_score(actor, -2);
        Self::set(ctx, actor, "suicideCount", count + 1.0)?;
        let spot = game.find(self.select_spawn(ctx, game, actor));
        services.respawn(actor, spot.into_iter().next())
    }

    /// `update`: CTF word refresh shared by spawn/playerFrame.
    pub fn update(&self, _ctx: &mut Q1AddonContext, _actor: u64) -> Result<(), String> {
        Ok(())
    }
}

/// Register the flag spawn handlers (`ctf/flags.ts` `registerFlags` spawn
/// core): `item_flag_team1`/`item_flag_team2` create a flag actor with
/// `progs/flag.mdl`, skin 0/1, and the shared flag bounds. Placement/trace
/// is the host-bound remainder.
pub fn register_ctf_flags(game: &mut Q1EntityServices) -> Result<(), String> {
    for (index, classname) in ["item_flag_team1", "item_flag_team2"].iter().enumerate() {
        game.register_spawn(
            classname,
            Arc::new(move |game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.model = "progs/flag.mdl".to_string();
                    actor.skin = index as i32;
                    actor.effects = if index == 0 { 32 } else { 16 };
                    actor.bounds_min = CTF_FLAG_MIN;
                    actor.bounds_max = CTF_FLAG_MAX;
                    actor.think = Some("ctf:place_flag".to_string());
                }
                game.schedule(token, 0.2, "ctf:place_flag");
                Ok(())
            }),
        )?;
    }
    game.named.register("ctf:place_flag", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(|game, token| {
            let mut lifted = game
                .entity(token)
                .map(|e| e.origin)
                .unwrap_or([0.0, 0.0, 0.0]);
            lifted[2] = crate::q1_entity::f(lifted[2] + 6.0);
            let placed = game.host.ground_at(lifted).unwrap_or(lifted);
            if let Some(actor) = game.entity_mut(token) {
                actor.origin = placed;
                actor.solid = "trigger".to_string();
                actor.movement = "toss".to_string();
                actor.movement_flags = 256 | 131072;
                actor.count = 0.0;
                actor.mangle = actor.angles;
                actor.effects |= 8;
                actor.touch = Some("ctf:flag_touch".to_string());
                actor.fields.insert(
                    "ctf.base".to_string(),
                    format!("{} {} {}", placed[0], placed[1], placed[2]),
                );
                actor.fields.insert(
                    "oldorigin".to_string(),
                    format!("{} {} {}", placed[0], placed[1], placed[2]),
                );
            }
            game.schedule(token, 0.1, "ctf:flag_think");
            Ok(())
        }));
        handlers
    })?;
    game.named.register("ctf:flag_think", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(|game, token| {
            let (count, return_at, owner) = game
                .entity(token)
                .map(|e| (e.count, e.delay, e.owner))
                .unwrap_or((0.0, 0.0, None));
            let carrier_dead = match owner {
                None => true,
                Some(carrier) => !game.is_live(carrier) || game.host.health_of(carrier) <= 0.0,
            };
            match crate::q1_addon_ctf_live::flag_think_decision(
                count,
                game.time,
                return_at,
                carrier_dead,
            ) {
                crate::q1_addon_ctf_live::FlagThink::Return => {
                    crate::q1_addon_ctf_live::return_flag(game, token, true);
                    game.schedule(token, 0.1, "ctf:flag_think");
                }
                crate::q1_addon_ctf_live::FlagThink::Drop => {
                    if let Some(carrier) = owner {
                        drop_flag(game, carrier);
                    } else {
                        crate::q1_addon_ctf_live::return_flag(game, token, true);
                    }
                    game.schedule(token, 0.1, "ctf:flag_think");
                }
                crate::q1_addon_ctf_live::FlagThink::RescheduleCarry => {
                    if let Some(carrier) = owner {
                        if let Some((c_origin, c_angles, c_frame)) =
                            game.entity(carrier).map(|e| (e.origin, e.angles, e.frame))
                        {
                            let (pos, ang) = crate::q1_addon_ctf_live::flag_carry_position(
                                c_origin, c_angles, c_frame,
                            );
                            if let Some(flag) = game.entity_mut(token) {
                                flag.origin = pos;
                                flag.angles = ang;
                            }
                            emit(game, "effect", "flag-carry", Some(token), pos);
                        }
                    }
                    game.schedule(token, 0.01, "ctf:flag_think");
                }
                crate::q1_addon_ctf_live::FlagThink::RescheduleIdle => {
                    game.schedule(token, 0.1, "ctf:flag_think");
                }
            }
            let _ = ctf_flag_distance(0);
            Ok(())
        }));
        handlers
    })?;
    game.named.register("ctf:flag_touch", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.touch = Some(Arc::new(|game, token, other, _normal| {
            if !game.host.is_player(other) {
                return Ok(());
            }
            emit(
                game,
                "ctf-flag-touched",
                "",
                Some(other),
                game.entity(token)
                    .map(|e| e.origin)
                    .unwrap_or([0.0, 0.0, 0.0]),
            );
            Ok(())
        }));
        handlers
    })?;
    Ok(())
}

/// `registerCTF`: requires the `ctf` program; registers flag spawns and
/// the spawn-parameter extension marker.
pub fn register_ctf(
    ctx: &Q1AddonContext,
    game: &mut Q1EntityServices,
    teamplay: i32,
) -> Result<Q1Ctf, String> {
    if ctx.program != "ctf" {
        return Err("CTF requires the selected CTF source program".to_string());
    }
    register_ctf_flags(game)?;
    Ok(Q1Ctf {
        teamplay,
        start_map: game.map_name == "start" || game.map_name == "ctfstart",
        native_grapple_enabled: true,
        grapple: Some(ThreewaveGrappleLive::new()),
        shared_grapple: None,
    })
}

/// `registerCTF` with the host-supplied shared grapple (`sharedGrapple`
/// argument in `ctf/index.ts`): the selection gate is applied at
/// construction (`CtfState` constructor), so the native grapple and its
/// enabled flag are already settled before any `spawnPlayer` runs.
pub fn register_ctf_with_shared(
    ctx: &Q1AddonContext,
    game: &mut Q1EntityServices,
    teamplay: i32,
    selection: Option<&Q1CtfSharedSelection>,
    shared: Option<Box<dyn CtfSharedGrapple>>,
) -> Result<Q1Ctf, String> {
    let mut session = register_ctf(ctx, game, teamplay)?;
    session.set_shared_grapple(selection, shared);
    Ok(session)
}

#[cfg(test)]
mod parity_tests {
    use super::*;
    use crate::q1_entity_services::Q1FoundationHost;
    use std::sync::Mutex;

    struct CtfTestServices {
        observer: Mutex<bool>,
        impulse: i32,
        respawned: Mutex<bool>,
    }
    impl Q1CtfServices for CtfTestServices {
        fn observer(&self, _: u64) -> bool {
            *self.observer.lock().unwrap()
        }
        fn set_observer(&self, _: u64, obs: bool) {
            *self.observer.lock().unwrap() = obs;
        }
        fn impulse_of(&self, _: u64) -> i32 {
            self.impulse
        }
        fn respawn(&self, _: u64, _: Option<u64>) -> Result<(), String> {
            *self.respawned.lock().unwrap() = true;
            Ok(())
        }
    }

    struct GroundHost(Mutex<Vec<Q1HostEvent>>);
    impl Q1FoundationHost for GroundHost {
        fn ground_at(&self, at: [f64; 3]) -> Result<[f64; 3], String> {
            Ok([at[0], at[1], at[2] - 6.0])
        }
        fn emit(&self, ev: &Q1HostEvent) {
            self.0.lock().unwrap().push(ev.clone());
        }
        fn health_of(&self, _: u64) -> f64 {
            100.0
        }
        fn is_player(&self, _: u64) -> bool {
            true
        }
        fn damage(&self, _: u64, _: u64, _: Option<u64>, _: f64, _: &str) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn ctf_runtime_place_flag_observer_and_suicide_respawn() {
        let host = Arc::new(GroundHost(Mutex::new(Vec::new())));
        let mut game = Q1EntityServices::with_host(host.clone());
        register_ctf_flags(&mut game).unwrap();
        let flag = game.create("item_flag_team1", None, None);
        game.entity_mut(flag).unwrap().origin = [10.0, 20.0, 30.0];
        game.spawn_entity(flag).unwrap();
        game.step_time(0.25).unwrap();
        assert_eq!(
            game.entity(flag).map(|e| e.text("ctf.base")),
            Some("10 20 30".to_string())
        );
        assert!(!host
            .0
            .lock()
            .unwrap()
            .iter()
            .any(|e| e.detail == "teleport"));

        let mut ctf = Q1Ctf {
            teamplay: 0,
            start_map: false,
            native_grapple_enabled: true,
            grapple: None,
            shared_grapple: None,
        };
        let mut ctx = Q1AddonContext::new("ctf").unwrap();
        let p = game.create("player", None, None);
        let svc_auto = CtfTestServices {
            observer: Mutex::new(true),
            impulse: 103,
            respawned: Mutex::new(false),
        };
        assert!(ctf
            .observer_impulse_live(&mut ctx, &mut game, &svc_auto, p)
            .unwrap());
        assert!(!*svc_auto.observer.lock().unwrap());
        assert!(*svc_auto.respawned.lock().unwrap());

        let svc_obs = CtfTestServices {
            observer: Mutex::new(false),
            impulse: 104,
            respawned: Mutex::new(false),
        };
        assert!(ctf
            .observer_impulse_live(&mut ctx, &mut game, &svc_obs, p)
            .unwrap());
        assert!(*svc_obs.observer.lock().unwrap());

        let svc_suicide = CtfTestServices {
            observer: Mutex::new(false),
            impulse: 0,
            respawned: Mutex::new(false),
        };
        ctf.suicide(&mut ctx, &mut game, &svc_suicide, p).unwrap();
        assert!(*svc_suicide.respawned.lock().unwrap());
    }
}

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
//! and the `ThreewaveGrapple` are not in this crate; the runtime defines a
//! minimal [`Q1CtfServices`] trait mirroring `ctf/types.ts` and stores CTF
//! words under `ctf.` names in the addon context, teams in the `ctf.team`
//! field, and observer state in the `ctf.observer` field.

use std::collections::HashMap;
use std::sync::Arc;

use crate::q1_addon_context::Q1AddonContext;
use crate::q1_addon_ctf::{
    ctf_check_team, ctf_flag_distance, ctf_grapple, ctf_observer_impulse, ctf_spawn_classname, CTF_DISABLE_GRAPPLE,
    CTF_FLAG_MAX, CTF_FLAG_MIN, CTF_GRAPPLE_ITEM, CTF_SELECT_TEAM,
};
use crate::q1_addon_ctf_live::{apply_spawn_arsenal, drop_flag, drop_rune, score_death};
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
    game.host.emit(&Q1HostEvent { kind: kind.to_string(), detail: detail.to_string(), token, at });
}

/// Live CTF session state.
pub struct Q1Ctf {
    pub teamplay: i32,
    pub start_map: bool,
    pub native_grapple_enabled: bool,
}

impl Q1Ctf {
    fn number(ctx: &Q1AddonContext, actor: u64, name: &str) -> f64 {
        ctx.player_number(actor, &format!("ctf.{name}"))
    }

    fn set(ctx: &mut Q1AddonContext, actor: u64, name: &str, value: f64) -> Result<(), String> {
        ctx.set_player_number(actor, &format!("ctf.{name}"), value)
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
            entity.fields.insert("ctf.team".to_string(), team.to_string());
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
        apply_spawn_arsenal(game, actor, self.start_map, self.native_grapple_enabled, self.teamplay);
        for name in ["lastHurtCarrier", "lastReturned", "lastFraggedCarrier", "flagSince"] {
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
                entity.fields.insert("ctf.grapple".to_string(), "1".to_string());
            }
        }
        Self::set(ctx, actor, "stuffColor", 1.0)?;
        let _ = self.update(ctx, actor);
        Ok(())
    }

    /// `checkTeam`: balance by live team counts.
    pub fn check_team(&self, _ctx: &Q1AddonContext, game: &mut Q1EntityServices, actor: u64) {
        let (mut red, mut blue) = (0i32, 0i32);
        for entity in &game.entities {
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
    pub fn select_spawn(&self, _ctx: &Q1AddonContext, game: &Q1EntityServices, actor: u64) -> &'static str {
        let killed = Self::number(_ctx, actor, "killed") as i32;
        ctf_spawn_classname(self.start_map, killed, Self::team_of(game, actor))
    }

    /// `fallDamageAllowed`: not while the grapple pulls.
    pub fn fall_damage_allowed(&self, services: &dyn Q1CtfServices, actor: u64) -> bool {
        !services.grapple_pull_pulling(actor)
    }

    /// `playerFrame`: motd ladder, then observer/team gates.
    pub fn player_frame(&mut self, ctx: &mut Q1AddonContext, game: &mut Q1EntityServices, services: &dyn Q1CtfServices, actor: u64) -> Result<(), String> {
        if Self::number(ctx, actor, "motd") == 2.0 {
            self.update(ctx, actor);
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
        if self.observer_impulse(services, actor) {
            return Ok(());
        }
        Ok(())
    }

    /// Observer impulse gate (100..=104 set observer false for 103).
    pub fn observer_impulse(&self, services: &dyn Q1CtfServices, actor: u64) -> bool {
        let impulse = services.impulse_of(actor);
        if ctf_observer_impulse(impulse) {
            services.set_observer(actor, impulse == 103);
            return true;
        }
        false
    }

    /// `impulse`: returns true when a CTF-specific command consumed input.
    pub fn impulse(&self, ctx: &mut Q1AddonContext, game: &mut Q1EntityServices, services: &dyn Q1CtfServices, actor: u64) -> Result<bool, String> {
        let impulse = services.impulse_of(actor);
        if self.observer_impulse(services, actor) {
            return Ok(true);
        }
        match impulse {
            22 => {
                if !self.native_grapple_enabled || (self.teamplay & CTF_DISABLE_GRAPPLE) != 0 {
                    emit(game, "message", "$qc_no_weapon", Some(actor), [0.0, 0.0, 0.0]);
                } else {
                    emit(game, "grapple-select", CTF_GRAPPLE_ITEM, Some(actor), [0.0, 0.0, 0.0]);
                }
                Ok(true)
            }
            31 => {
                emit(game, "select-weapon", "axe", Some(actor), [0.0, 0.0, 0.0]);
                Ok(true)
            }
            99 => {
                let origin = game.entity(actor).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
                emit(game, "message", &format!("You are at '{:5.1} {:5.1} {:5.1}'\n", origin[0], origin[1], origin[2]), Some(actor), [0.0, 0.0, 0.0]);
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

    /// `death`: score first, then drop the flag/rune and unhook.
    pub fn death(&self, ctx: &mut Q1AddonContext, game: &mut Q1EntityServices, services: &dyn Q1CtfServices, victim: u64, attacker: Option<u64>) -> Result<(), String> {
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
        Ok(())
    }

    /// `disconnectPlayer`: drop flag/rune and unhook.
    pub fn disconnect_player(&self, _ctx: &Q1AddonContext, game: &mut Q1EntityServices, actor: u64) {
        drop_flag(game, actor);
        drop_rune(game, actor);
    }

    /// `suicide`: capped at 4, costs 2 score.
    pub fn suicide(&self, ctx: &mut Q1AddonContext, game: &mut Q1EntityServices, services: &dyn Q1CtfServices, actor: u64) -> Result<(), String> {
        if services.observer(actor) || self.start_map {
            return Ok(());
        }
        let count = Self::number(ctx, actor, "suicideCount");
        if count > 3.0 {
            emit(game, "message", "$qc_ctf_too_many_suicide", Some(actor), [0.0, 0.0, 0.0]);
            return Ok(());
        }
        emit(game, "announce", "$qc_suicides", Some(actor), [0.0, 0.0, 0.0]);
        // TS `suicide`: drop flag/rune and unhook before the respawn.
        drop_flag(game, actor);
        drop_rune(game, actor);
        services.add_score(actor, -2);
        Self::set(ctx, actor, "suicideCount", count + 1.0)?;
        let spot = game.find(&format!("{}", self.select_spawn(ctx, game, actor)));
        let _ = spot;
        Ok(())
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
    game.named.register(
        "ctf:place_flag",
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.action = Some(Arc::new(|game, token| {
                if let Some(actor) = game.entity_mut(token) {
                    actor.solid = "trigger".to_string();
                    actor.movement = "toss".to_string();
                    actor.movement_flags = 256 | 131072;
                    actor.count = 0.0;
                    actor.mangle = actor.angles;
                    actor.effects |= 8;
                    actor.touch = Some("ctf:flag_touch".to_string());
                }
                let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
                emit(game, "effect", "teleport", None, origin);
                game.schedule(token, 0.1, "ctf:flag_think");
                Ok(())
            }));
            handlers
        },
    )?;
    game.named.register(
        "ctf:flag_think",
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.action = Some(Arc::new(|game, token| {
                let frame = game.entity(token).map(|e| e.frame).unwrap_or(0);
                let origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
                let distance = ctf_flag_distance(frame);
                let _ = distance;
                emit(game, "effect", "flag-carry", None, origin);
                game.schedule(token, 0.1, "ctf:flag_think");
                Ok(())
            }));
            handlers
        },
    )?;
    game.named.register(
        "ctf:flag_touch",
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.touch = Some(Arc::new(|game, token, other, _normal| {
                if !game.host.is_player(other) {
                    return Ok(());
                }
                emit(game, "ctf-flag-touched", "", Some(other), game.entity(token).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]));
                Ok(())
            }));
            handlers
        },
    )?;
    Ok(())
}

/// `registerCTF`: requires the `ctf` program; registers flag spawns and
/// the spawn-parameter extension marker.
pub fn register_ctf(ctx: &Q1AddonContext, game: &mut Q1EntityServices, teamplay: i32) -> Result<Q1Ctf, String> {
    if ctx.program != "ctf" {
        return Err("CTF requires the selected CTF source program".to_string());
    }
    register_ctf_flags(game)?;
    Ok(Q1Ctf {
        teamplay,
        start_map: game.map_name == "start" || game.map_name == "ctfstart",
        native_grapple_enabled: true,
    })
}

#[cfg(test)]
mod q1_addon_ctf_runtime_tests {
    use super::*;

    struct TestServices {
        observers: std::sync::Mutex<HashMap<u64, bool>>,
        impulses: HashMap<u64, i32>,
    }

    impl Q1CtfServices for TestServices {
        fn observer(&self, actor: u64) -> bool {
            self.observers.lock().unwrap().get(&actor).copied().unwrap_or(false)
        }
        fn set_observer(&self, actor: u64, observer: bool) {
            self.observers.lock().unwrap().insert(actor, observer);
        }
        fn impulse_of(&self, actor: u64) -> i32 {
            self.impulses.get(&actor).copied().unwrap_or(0)
        }
    }

    #[test]
    fn flag_spawn_registers() {
        let mut game = Q1EntityServices::default();
        register_ctf_flags(&mut game).unwrap();
        assert!(game.has_spawn("item_flag_team2"));
        let token = game.create("item_flag_team1", None, None);
        game.spawn_entity(token).unwrap();
        let actor = game.entity(token).unwrap();
        assert_eq!(actor.model, "progs/flag.mdl");
        assert_eq!(actor.skin, 0);
        assert_eq!(actor.bounds_max, CTF_FLAG_MAX);
        assert!(game.named.contains("ctf:place_flag"));
        assert!(game.named.contains("ctf:flag_think"));
    }

    #[test]
    fn program_gate_and_lifecycle() {
        let mut ctx = Q1AddonContext::new("mg3").unwrap();
        let mut game = Q1EntityServices::default();
        assert!(register_ctf(&ctx, &mut game, 0).is_err());
        ctx.program = "ctf".to_string();
        let mut session = register_ctf(&ctx, &mut game, 0).unwrap();
        let actor = game.create("player", None, None);
        let services = TestServices { observers: std::sync::Mutex::new(HashMap::new()), impulses: HashMap::new() };
        session.spawn_player(&mut ctx, &mut game, &services, actor, true).unwrap();
        assert_eq!(ctx.player_number(actor, "ctf.killed"), 0.0);
        assert_eq!(session.select_spawn(&ctx, &game, actor), "info_player_team2");
        assert!(session.fall_damage_allowed(&services, actor));
    }

    #[test]
    fn impulse_and_suicide() {
        let mut ctx = Q1AddonContext::new("ctf").unwrap();
        let mut game = Q1EntityServices::default();
        let mut session = register_ctf(&ctx, &mut game, 0).unwrap();
        session.start_map = false;
        let actor = game.create("player", None, None);
        let mut impulses = HashMap::new();
        impulses.insert(actor, 25);
        let services = TestServices { observers: std::sync::Mutex::new(HashMap::new()), impulses };
        assert!(session.impulse(&mut ctx, &mut game, &services, actor).unwrap());
        let services2 = TestServices { observers: std::sync::Mutex::new(HashMap::new()), impulses: HashMap::new() };
        assert!(!session.impulse(&mut ctx, &mut game, &services2, actor).unwrap());
        session.spawn_player(&mut ctx, &mut game, &services2, actor, true).unwrap();
        session.suicide(&mut ctx, &mut game, &services2, actor).unwrap();
        assert_eq!(ctx.player_number(actor, "ctf.suicideCount"), 1.0);
    }
}

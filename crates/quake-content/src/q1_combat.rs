// NEEDS-LIB-REGISTRATION: add `pub mod q1_combat;` to lib.rs (orchestrator step).
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 damage-source-effects registry + Rogue/MG3/CTF pipelines.
//! Port of `src/content/q1/foundation/entity-services.ts`
//! (`Q1EntityServices.damageSourceEffects` + `registerDamageSourceEffects` +
//! `prepareSourceDamage`), `src/content/composition/q1/runtime.ts`
//! (`q1:coop-bots`, `q1:mg3:buddha`), `addons/ctf/scoring.ts`
//! (`ctf:team_damage`), `addons/ctf/runes.ts` (`ctf:runes`),
//! `missionpacks/world/rogue-misc.ts` (`rogue:explosion-trigger`),
//! `missionpacks/world/rogue-runes.ts` (`rogue:runes`),
//! `missionpacks/world/rogue-teams.ts` (`rogue:teams`),
//! `missionpacks/player.ts` (`q1:<pack>:effects`),
//! `addons/monsters/bosses/final.ts` (`mg3:final`),
//! `addons/monsters/bosses/oldnew.ts` (`mg3:oldone`),
//! `addons/monsters/heavy/lava-man.ts` (`mg3:lava-man`) and
//! `addons/monsters/ordinary/chthon.ts` (`mg1:chthon`).
//! The registry executes over [`Q1EntityServices`] (plus the optional
//! [`Q1AddonContext`] / [`RogueRunes`] / [`RogueTeams`] /
//! [`MissionPackPlayers`] state the pipelines read); it is the owner the
//! app combat `sourceEffects` callbacks delegate to. Pure gates delegate
//! to the existing live modules (`q1_addon_ctf_live`,
//! `q1_mp_player`, `q1_campaign_live`, `q1_addon_heavy`, `q1_boss_live`).

use crate::q1_addon_context::Q1AddonContext;
use crate::q1_addon_ctf_live;
use crate::q1_entity::f;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};
use crate::q1_missionpack_world_live::{RogueRunes, RogueTeams};
use crate::q1_mp_player::MissionPackPlayers;

/// Per-hit inputs (TS `DamageRequest` reduced to token lifetimes).
/// `falling` is precomputed from the cause (Q1 `falling` or environment
/// fall hazard); `grapple_pulling` is the CTF grapple state of the
/// target; the `*_is_bot` flags are the composition client flags.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1DamageRequest {
    pub target: u64,
    pub attacker: Option<u64>,
    pub inflictor: Option<u64>,
    pub amount: f64,
    pub death_type: String,
    pub delivery: String,
    pub weapon: Option<String>,
    pub falling: bool,
    pub grapple_pulling: bool,
    /// True when `attack.damagePowerupOwner` is set (quad already applied).
    pub powerup_owner_present: bool,
    pub attacker_is_bot: bool,
    pub target_is_bot: bool,
}

impl Q1DamageRequest {
    /// Direct hit with the Q1 `falling` default for `falling`.
    pub fn new(
        target: u64,
        attacker: Option<u64>,
        inflictor: Option<u64>,
        amount: f64,
        death_type: &str,
        delivery: &str,
    ) -> Self {
        Self {
            target,
            attacker,
            inflictor,
            amount,
            death_type: death_type.to_string(),
            delivery: delivery.to_string(),
            weapon: None,
            falling: death_type == "falling",
            grapple_pulling: false,
            powerup_owner_present: false,
            attacker_is_bot: false,
            target_is_bot: false,
        }
    }

    pub fn with_weapon(mut self, weapon: &str) -> Self {
        self.weapon = Some(weapon.to_string());
        self
    }

    pub fn with_falling(mut self, falling: bool) -> Self {
        self.falling = falling;
        self
    }

    pub fn with_grapple_pulling(mut self, pulling: bool) -> Self {
        self.grapple_pulling = pulling;
        self
    }

    pub fn with_powerup_owner(mut self, present: bool) -> Self {
        self.powerup_owner_present = present;
        self
    }

    pub fn with_bots(mut self, attacker_is_bot: bool, target_is_bot: bool) -> Self {
        self.attacker_is_bot = attacker_is_bot;
        self.target_is_bot = target_is_bot;
        self
    }
}

/// `DamagePreparation` over the registry amount.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Q1DamagePrep {
    Continue(f64),
    Cancel,
}

/// `lethalHealth` reaction (TS `reaction: "none" | "death"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1LethalReaction {
    None,
    Death,
}

/// Borrowed state one dispatch reads/writes.
/// `gamecfg` is the Rogue `hooks.gamecfg` word (default 0).
pub struct Q1DamageEnv<'a> {
    pub game: &'a mut Q1EntityServices,
    pub ctx: Option<&'a mut Q1AddonContext>,
    pub runes: Option<&'a mut RogueRunes>,
    pub teams: Option<&'a RogueTeams>,
    pub players: Option<&'a mut MissionPackPlayers>,
    pub gamecfg: i32,
}

impl<'a> Q1DamageEnv<'a> {
    pub fn new(game: &'a mut Q1EntityServices) -> Self {
        Self {
            game,
            ctx: None,
            runes: None,
            teams: None,
            players: None,
            gamecfg: 0,
        }
    }

    pub fn with_ctx(mut self, ctx: &'a mut Q1AddonContext) -> Self {
        self.ctx = Some(ctx);
        self
    }

    pub fn with_runes(mut self, runes: &'a mut RogueRunes) -> Self {
        self.runes = Some(runes);
        self
    }

    pub fn with_teams(mut self, teams: &'a RogueTeams) -> Self {
        self.teams = Some(teams);
        self
    }

    pub fn with_players(mut self, players: &'a mut MissionPackPlayers) -> Self {
        self.players = Some(players);
        self
    }

    pub fn with_gamecfg(mut self, gamecfg: i32) -> Self {
        self.gamecfg = gamecfg;
        self
    }
}

/// One registered effect set (TS `Q1DamageSourceEffects`, optional slots).
/// `None` slots are absent (fall through to the pipeline default).
#[derive(Clone, Copy, Default)]
pub struct Q1DamageEffectSet {
    pub before_quad:
        Option<fn(&mut Q1DamageEnv<'_>, &Q1DamageRequest, f64) -> Option<Q1DamagePrep>>,
    pub after_quad: Option<fn(&mut Q1DamageEnv<'_>, &Q1DamageRequest, f64) -> Option<Q1DamagePrep>>,
    pub armor_allowed: Option<fn(&mut Q1DamageEnv<'_>, &Q1DamageRequest, f64) -> bool>,
    pub protection_applies: Option<fn(&mut Q1DamageEnv<'_>, &Q1DamageRequest) -> bool>,
    pub before_health: Option<fn(&mut Q1DamageEnv<'_>, &Q1DamageRequest, f64) -> bool>,
    pub after_armor: Option<fn(&mut Q1DamageEnv<'_>, &Q1DamageRequest, f64) -> Option<f64>>,
    pub lethal_health:
        Option<fn(&mut Q1DamageEnv<'_>, &Q1DamageRequest, f64) -> Option<(f64, Q1LethalReaction)>>,
}

/// Ordered registry (TS `sourceDamageEffects` map + facade).
pub struct Q1DamageSourceEffects {
    effects: Vec<(String, Q1DamageEffectSet)>,
}

impl Default for Q1DamageSourceEffects {
    fn default() -> Self {
        Self::new()
    }
}

impl Q1DamageSourceEffects {
    pub fn new() -> Self {
        Self {
            effects: Vec::new(),
        }
    }

    /// Insert in TS registration order; duplicate ids fail closed.
    pub fn register(&mut self, id: &str, effects: Q1DamageEffectSet) -> Result<(), String> {
        if self.effects.iter().any(|(existing, _)| existing == id) {
            return Err(format!("Duplicate Q1 damage source effects: {id}"));
        }
        self.effects.push((id.to_string(), effects));
        Ok(())
    }

    pub fn contains(&self, id: &str) -> bool {
        self.effects.iter().any(|(existing, _)| existing == id)
    }

    pub fn ids(&self) -> Vec<String> {
        self.effects.iter().map(|(id, _)| id.clone()).collect()
    }

    /// TS `prepareSourceDamage`: chain `beforeQuad`/`afterQuad` in order.
    fn prepare_phase(
        &self,
        env: &mut Q1DamageEnv<'_>,
        req: &Q1DamageRequest,
        initial: f64,
        pick: fn(
            Q1DamageEffectSet,
        )
            -> Option<fn(&mut Q1DamageEnv<'_>, &Q1DamageRequest, f64) -> Option<Q1DamagePrep>>,
    ) -> Q1DamagePrep {
        let mut amount = initial;
        for (_, set) in &self.effects {
            let effect = pick(*set);
            if let Some(apply) = effect {
                match apply(&mut *env, req, amount) {
                    Some(Q1DamagePrep::Cancel) => return Q1DamagePrep::Cancel,
                    Some(Q1DamagePrep::Continue(value)) => amount = value,
                    None => {}
                }
            }
        }
        Q1DamagePrep::Continue(amount)
    }

    pub fn before_quad(
        &self,
        env: &mut Q1DamageEnv<'_>,
        req: &Q1DamageRequest,
        amount: f64,
    ) -> Q1DamagePrep {
        self.prepare_phase(env, req, amount, |set| set.before_quad)
    }

    pub fn after_quad(
        &self,
        env: &mut Q1DamageEnv<'_>,
        req: &Q1DamageRequest,
        amount: f64,
    ) -> Q1DamagePrep {
        self.prepare_phase(env, req, amount, |set| set.after_quad)
    }

    /// `armorAllowed?.(...) ?? true` over all effects.
    pub fn armor_allowed(
        &self,
        env: &mut Q1DamageEnv<'_>,
        req: &Q1DamageRequest,
        damage: f64,
    ) -> bool {
        for (_, set) in &self.effects {
            if let Some(apply) = set.armor_allowed {
                if !apply(&mut *env, req, damage) {
                    return false;
                }
            }
        }
        true
    }

    /// `protectionApplies?.(...) ?? true` over all effects.
    pub fn protection_applies(&self, env: &mut Q1DamageEnv<'_>, req: &Q1DamageRequest) -> bool {
        for (_, set) in &self.effects {
            if let Some(apply) = set.protection_applies {
                if !apply(&mut *env, req) {
                    return false;
                }
            }
        }
        true
    }

    /// `beforeHealth?.(...) ?? true` over all effects.
    pub fn before_health(
        &self,
        env: &mut Q1DamageEnv<'_>,
        req: &Q1DamageRequest,
        damage: f64,
    ) -> bool {
        for (_, set) in &self.effects {
            if let Some(apply) = set.before_health {
                if !apply(&mut *env, req, damage) {
                    return false;
                }
            }
        }
        true
    }

    /// `afterArmor` threaded over all effects.
    pub fn after_armor(&self, env: &mut Q1DamageEnv<'_>, req: &Q1DamageRequest, take: f64) -> f64 {
        let mut amount = take;
        for (_, set) in &self.effects {
            if let Some(apply) = set.after_armor {
                if let Some(value) = apply(&mut *env, req, amount) {
                    amount = value;
                }
            }
        }
        amount
    }

    /// `lethalHealth` threaded; stops at the first `none`.
    pub fn lethal_health(
        &self,
        env: &mut Q1DamageEnv<'_>,
        req: &Q1DamageRequest,
        health: f64,
    ) -> (f64, Q1LethalReaction) {
        let mut result = (health, Q1LethalReaction::Death);
        for (_, set) in &self.effects {
            if let Some(apply) = set.lethal_health {
                if let Some(value) = apply(&mut *env, req, result.0) {
                    result = value;
                }
                if result.1 == Q1LethalReaction::None {
                    break;
                }
            }
        }
        result
    }

    /// `createQ1CombatPolicy.prepare`: `beforeQuad`, quad scaling,
    /// `afterQuad` (binary32 arithmetic).
    pub fn prepare(
        &self,
        env: &mut Q1DamageEnv<'_>,
        req: &Q1DamageRequest,
        quad: bool,
    ) -> Q1DamagePrep {
        if !env.game.can_take_damage(req.target) {
            return Q1DamagePrep::Cancel;
        }
        let before = self.before_quad(env, req, f(req.amount));
        let amount = match before {
            Q1DamagePrep::Cancel => return Q1DamagePrep::Cancel,
            Q1DamagePrep::Continue(value) => value,
        };
        let scaled = if !req.powerup_owner_present && quad {
            f(f(amount) * 4.0)
        } else {
            f(amount)
        };
        match self.after_quad(env, req, scaled) {
            Q1DamagePrep::Continue(value) => Q1DamagePrep::Continue(f(value)),
            Q1DamagePrep::Cancel => Q1DamagePrep::Cancel,
        }
    }
}

/// Global `teamplay` on the world actor (TS `game.options.teamplay`).
pub fn world_teamplay(game: &Q1EntityServices) -> i32 {
    game.world_token
        .and_then(|w| game.entity(w))
        .map(|e| e.number("teamplay") as i32)
        .unwrap_or(0)
}

/// Rogue replaces the base `teamplay == 1` gate with `TeamHealthDam`
/// (TS `setBaseTeamHealth(false)` for `rogue`).
pub fn base_team_health_enabled(program: &str) -> bool {
    program != "rogue"
}

/// Live attacker weapon: request snapshot first, actor `weapon` field else.
fn attacker_weapon(env: &Q1DamageEnv<'_>, req: &Q1DamageRequest) -> Option<String> {
    if let Some(weapon) = &req.weapon {
        if !weapon.is_empty() {
            return Some(weapon.clone());
        }
    }
    req.attacker
        .and_then(|token| env.game.entity(token))
        .map(|entity| entity.text("weapon"))
        .filter(|weapon| !weapon.is_empty())
}

/// Lightning by bare or item id (`lightning` / `q1:weapon/lightning`).
fn is_lightning(weapon: Option<&str>) -> bool {
    matches!(weapon, Some("lightning") | Some("q1:weapon/lightning"))
}

/// MG3 laser by bare or item id (`mg3:laser` / `q1:weapon/mg3:laser`).
fn is_mg3_laser(weapon: Option<&str>) -> bool {
    matches!(weapon, Some("mg3:laser") | Some("q1:weapon/mg3:laser"))
}

/// Bare weapon for the missionpack live gate (`q1:weapon/` stripped).
fn bare_weapon(weapon: Option<&str>) -> String {
    match weapon {
        Some("q1:weapon/lightning") => "lightning".to_string(),
        Some(w) => w.strip_prefix("q1:weapon/").unwrap_or(w).to_string(),
        None => String::new(),
    }
}

/// CTF `teamplay`: per-actor word first, world field fallback.
fn ctf_teamplay(env: &Q1DamageEnv<'_>, actor: u64) -> i32 {
    if let Some(ctx) = env.ctx.as_deref() {
        let word = q1_addon_ctf_live::live_teamplay(ctx, actor);
        if word != 0 {
            return word;
        }
    }
    world_teamplay(env.game)
}

/// CTF `friendly`: distinct actors sharing a last team.
fn ctf_friendly(env: &Q1DamageEnv<'_>, req: &Q1DamageRequest) -> bool {
    let target_last = env
        .ctx
        .as_deref()
        .and_then(|ctx| q1_addon_ctf_live::live_last_team(ctx, req.target));
    let attacker_last = req.attacker.and_then(|attacker| {
        env.ctx
            .as_deref()
            .and_then(|ctx| q1_addon_ctf_live::live_last_team(ctx, attacker))
    });
    q1_addon_ctf_live::ctf_friendly_live(
        req.attacker == Some(req.target),
        target_last,
        attacker_last,
    )
}

// ---- 1. q1:coop-bots (composition/q1/runtime.ts) ----

/// Bots never assist humans in coop; other hits pass through.
fn coop_bots_before_quad(
    env: &mut Q1DamageEnv<'_>,
    req: &Q1DamageRequest,
    amount: f64,
) -> Option<Q1DamagePrep> {
    let attacker = req.attacker?;
    let cancels = env.game.coop
        && attacker != req.target
        && env.game.host.is_player(req.target)
        && env.game.host.is_player(attacker)
        && req.attacker_is_bot
        && !req.target_is_bot;
    if cancels {
        Some(Q1DamagePrep::Cancel)
    } else {
        Some(Q1DamagePrep::Continue(amount))
    }
}

// ---- 2. q1:mg3:buddha (composition/q1/runtime.ts) ----

/// Buddha keeps lethal hits at 1 health without death.
fn mg3_buddha_lethal_health(
    env: &mut Q1DamageEnv<'_>,
    req: &Q1DamageRequest,
    health: f64,
) -> Option<(f64, Q1LethalReaction)> {
    let word = env
        .ctx
        .as_deref()
        .map(|ctx| ctx.player_number(req.target, "buddha"))
        .unwrap_or(0.0);
    let field = env
        .game
        .entity(req.target)
        .map(|entity| entity.number("buddha"))
        .unwrap_or(0.0);
    if word != 0.0 || field != 0.0 {
        Some((1.0, Q1LethalReaction::None))
    } else {
        Some((health, Q1LethalReaction::Death))
    }
}

// ---- 3. ctf:runes (addons/ctf/runes.ts afterQuad) ----

/// Strength doubles, resistance halves, carrier-hurt is marked.
fn ctf_runes_after_quad(
    env: &mut Q1DamageEnv<'_>,
    req: &Q1DamageRequest,
    amount: f64,
) -> Option<Q1DamagePrep> {
    let attacker_rune = req
        .attacker
        .and_then(|attacker| q1_addon_ctf_live::rune_of(env.game, attacker));
    let target_rune = q1_addon_ctf_live::rune_of(env.game, req.target);
    let result = match env.ctx.as_deref_mut() {
        Some(ctx) => q1_addon_ctf_live::ctf_apply_after_quad(
            &mut *env.game,
            ctx,
            req.target,
            req.attacker,
            amount,
        ),
        None => q1_addon_ctf_live::ctf_pipeline_after_quad(amount, attacker_rune, target_rune),
    };
    if target_rune == Some("resistance") {
        if let Some(ctx) = env.ctx.as_deref_mut() {
            if q1_addon_ctf_live::live_number(ctx, req.target, "resistanceSound") < env.game.time {
                let _ = q1_addon_ctf_live::live_set(
                    ctx,
                    req.target,
                    "resistanceSound",
                    f(env.game.time + 1.0),
                );
                env.game.host.emit(&Q1HostEvent {
                    kind: "sound".to_string(),
                    detail: "rune/rune1.wav".to_string(),
                    token: Some(req.target),
                    at: [0.0, 0.0, 0.0],
                });
            }
        }
    }
    Some(Q1DamagePrep::Continue(result))
}

// ---- 4. ctf:team_damage (addons/ctf/scoring.ts registerCombat) ----

/// Falling damage is cancelled while the grapple pulls.
fn ctf_team_damage_before_quad(
    _env: &mut Q1DamageEnv<'_>,
    req: &Q1DamageRequest,
    amount: f64,
) -> Option<Q1DamagePrep> {
    if q1_addon_ctf_live::ctf_pipeline_before_quad(req.falling, req.grapple_pulling) {
        Some(Q1DamagePrep::Cancel)
    } else {
        Some(Q1DamagePrep::Continue(amount))
    }
}

/// Teammates are denied armor under Armor-Protect.
fn ctf_team_damage_armor_allowed(
    env: &mut Q1DamageEnv<'_>,
    req: &Q1DamageRequest,
    _damage: f64,
) -> bool {
    let actor = req.attacker.unwrap_or(req.target);
    let teamplay = ctf_teamplay(env, actor);
    q1_addon_ctf_live::ctf_pipeline_armor_allowed(
        teamplay,
        q1_addon_ctf_live::is_start_map(&env.game.map_name),
        ctf_friendly(env, req),
    )
}

/// Invulnerability protection applies only on the current team.
fn ctf_team_damage_protection_applies(env: &mut Q1DamageEnv<'_>, req: &Q1DamageRequest) -> bool {
    let team = q1_addon_ctf_live::live_team(env.game, req.target);
    let last = env
        .ctx
        .as_deref()
        .and_then(|ctx| q1_addon_ctf_live::live_last_team(ctx, req.target));
    q1_addon_ctf_live::ctf_pipeline_protection_applies(team, last)
}

/// Health-Protect gate plus Mirror-Damage reflection.
fn ctf_team_damage_before_health(
    env: &mut Q1DamageEnv<'_>,
    req: &Q1DamageRequest,
    damage: f64,
) -> bool {
    let actor = req.attacker.unwrap_or(req.target);
    let teamplay = ctf_teamplay(env, actor);
    let start_map = q1_addon_ctf_live::is_start_map(&env.game.map_name);
    let teammates = ctf_friendly(env, req);
    q1_addon_ctf_live::ctf_apply_before_health(
        &mut *env.game,
        req.target,
        req.inflictor,
        req.attacker,
        damage,
        teamplay,
        start_map,
        teammates,
    )
}

// ---- 5. mg3:final (addons/monsters/bosses/final.ts) ----

/// The final boss ignores health damage while immune; lava-man hits
/// never pass (pre/post-spawn classname is `monster_boss`).
fn mg3_final_before_health(env: &mut Q1DamageEnv<'_>, req: &Q1DamageRequest, _damage: f64) -> bool {
    let Some(entity) = env.game.entity(req.target) else {
        return true;
    };
    if entity.classname != "monster_boss" {
        return true;
    }
    let spawnflags = entity.spawnflags as i32;
    if (spawnflags & 2) == 0 {
        return true;
    }
    let immune = entity.number("boss_immune") == 1.0;
    if immune {
        return false;
    }
    match req.attacker {
        None => true,
        Some(attacker) => env.game.classname(attacker) != "monster_lava_man",
    }
}

/// The final boss takes 80% from everything but lightning and laser.
fn mg3_final_after_armor(
    env: &mut Q1DamageEnv<'_>,
    req: &Q1DamageRequest,
    take: f64,
) -> Option<f64> {
    let is_boss = env
        .game
        .entity(req.target)
        .map(|entity| entity.classname == "monster_boss" && (entity.spawnflags as i32 & 2) != 0)
        .unwrap_or(false);
    if !is_boss {
        return Some(take);
    }
    let weapon = attacker_weapon(env, req);
    if is_lightning(weapon.as_deref()) || is_mg3_laser(weapon.as_deref()) {
        Some(take)
    } else {
        Some(f(take * f(0.8)))
    }
}

// ---- 6. mg3:oldone (addons/monsters/bosses/oldnew.ts) ----

/// The old one ignores health damage while immune.
fn mg3_oldone_before_health(
    env: &mut Q1DamageEnv<'_>,
    req: &Q1DamageRequest,
    _damage: f64,
) -> bool {
    crate::q1_boss_live::oldnew_damage_allowed(env.game, req.target)
}

// ---- 7. mg3:lava-man (addons/monsters/heavy/lava-man.ts) ----

/// A `monster_boss` cannot hurt a lava man.
fn mg3_lava_man_before_health(
    env: &mut Q1DamageEnv<'_>,
    req: &Q1DamageRequest,
    _damage: f64,
) -> bool {
    let target_class = env.game.classname(req.target);
    let attacker_class = req
        .attacker
        .map(|attacker| env.game.classname(attacker))
        .unwrap_or_default();
    crate::q1_addon_heavy::lavaman_damage_gate(&target_class, &attacker_class)
}

/// A lava man takes 80% from everything but lightning and laser.
fn mg3_lava_man_after_armor(
    env: &mut Q1DamageEnv<'_>,
    req: &Q1DamageRequest,
    take: f64,
) -> Option<f64> {
    if env.game.classname(req.target) != "monster_lava_man" {
        return Some(take);
    }
    let weapon = attacker_weapon(env, req);
    let weapon_ref = if is_lightning(weapon.as_deref()) {
        Some("lightning")
    } else if is_mg3_laser(weapon.as_deref()) {
        Some("mg3:laser")
    } else {
        weapon.as_deref()
    };
    let scale = crate::q1_addon_heavy::lavaman_damage_scale(weapon_ref);
    Some(f(take * f(scale)))
}

// ---- 8. mg1:chthon (addons/monsters/ordinary/chthon.ts) ----

/// A killable Chthon is hurt only by the lightning gun.
fn mg1_chthon_before_health(
    env: &mut Q1DamageEnv<'_>,
    req: &Q1DamageRequest,
    _damage: f64,
) -> bool {
    let Some(entity) = env.game.entity(req.target) else {
        return true;
    };
    let spawnflags = entity.spawnflags as i32;
    let species = entity.monster_species.clone().unwrap_or_default();
    let killable = crate::q1_campaign_live::killable_chthon(spawnflags, &species);
    let weapon = if req.attacker.is_some() {
        attacker_weapon(env, req)
    } else {
        None
    };
    let is_lightning = is_lightning(weapon.as_deref());
    crate::q1_campaign_live::chthon_damage_gate(killable, is_lightning)
}

// ---- 9. rogue:explosion-trigger (missionpacks/world/rogue-misc.ts) ----

/// Direct hits do not hurt the explosion trigger; radius hits do.
fn rogue_explosion_trigger_before_quad(
    env: &mut Q1DamageEnv<'_>,
    req: &Q1DamageRequest,
    amount: f64,
) -> Option<Q1DamagePrep> {
    let is_trigger = env.game.classname(req.target) == "trigger_explosion";
    if is_trigger && req.delivery != "radius" {
        Some(Q1DamagePrep::Cancel)
    } else {
        Some(Q1DamagePrep::Continue(amount))
    }
}

// ---- 10. rogue:runes (missionpacks/world/rogue-runes.ts) ----

/// The black rune doubles damage in deathmatch.
fn rogue_runes_after_quad(
    env: &mut Q1DamageEnv<'_>,
    req: &Q1DamageRequest,
    amount: f64,
) -> Option<Q1DamagePrep> {
    let amount = if env.game.deathmatch != 0 {
        match req.attacker {
            Some(attacker) => match env.runes.as_deref_mut() {
                Some(runes) => runes.damage(attacker, amount),
                None => amount,
            },
            None => amount,
        }
    } else {
        amount
    };
    Some(Q1DamagePrep::Continue(amount))
}

/// The earth rune halves post-armor damage in deathmatch.
fn rogue_runes_after_armor(
    env: &mut Q1DamageEnv<'_>,
    req: &Q1DamageRequest,
    take: f64,
) -> Option<f64> {
    let take = if env.game.deathmatch != 0 {
        match env.runes.as_deref_mut() {
            Some(runes) => runes.resistance(&*env.game, req.target, take),
            None => take,
        }
    } else {
        take
    };
    Some(take)
}

// ---- 11. rogue:teams (missionpacks/world/rogue-teams.ts) ----

/// Rogue team/armor enforcement value.
fn rogue_team_of(env: &Q1DamageEnv<'_>, actor: Option<u64>) -> i32 {
    match actor {
        Some(token) => env.teams.map(|teams| teams.team(token)).unwrap_or(0),
        None => 0,
    }
}

/// `rogue:teams` `armorAllowed` (TS `RogueTeams` gate).
fn rogue_teams_armor_allowed(
    env: &mut Q1DamageEnv<'_>,
    req: &Q1DamageRequest,
    _damage: f64,
) -> bool {
    let mode = world_teamplay(env.game);
    if !crate::q1_rogue_teams::is_ctf(mode) {
        return true;
    }
    if req.attacker == Some(req.target) {
        return true;
    }
    rogue_team_of(env, req.attacker) != rogue_team_of(env, Some(req.target))
        || (env.gamecfg & crate::q1_rogue_teams::GAMECFG_ARMOR_BIT) != 0
}

/// `rogue:teams` `beforeHealth` (TS `RogueTeams` gate).
fn rogue_teams_before_health(
    env: &mut Q1DamageEnv<'_>,
    req: &Q1DamageRequest,
    _damage: f64,
) -> bool {
    let mode = world_teamplay(env.game);
    if mode <= 0 {
        return true;
    }
    let ctf = crate::q1_rogue_teams::is_ctf(mode);
    let same_attacker = req.attacker == Some(req.target);
    let teams_differ = rogue_team_of(env, req.attacker) != rogue_team_of(env, Some(req.target));
    (mode != 1 || teams_differ)
        && (!ctf
            || same_attacker
            || teams_differ
            || (env.gamecfg & crate::q1_rogue_teams::GAMECFG_HEALTH_BIT) != 0)
}

// ---- 12. q1:<pack>:effects (missionpacks/player.ts) ----

/// Rogue shield hit angle (TS `yawFor` difference over bodies).
fn shield_hit_angle(env: &Q1DamageEnv<'_>, req: &Q1DamageRequest) -> (String, f64) {
    let Some(inflictor) = req.inflictor else {
        return (String::new(), 0.0);
    };
    let classname = env.game.classname(inflictor);
    let Some(target) = env.game.entity(req.target) else {
        return (classname, 0.0);
    };
    let Some(source) = env.game.entity(inflictor) else {
        return (classname, 0.0);
    };
    let forward = q1_addon_ctf_live::basis_q1(target.angles).forward;
    let delta = q1_addon_ctf_live::vsub(source.origin, target.origin);
    let hit = crate::q1_types::yaw_for(delta) - crate::q1_types::yaw_for(forward);
    (classname, hit)
}

/// Wetsuit cancels; the empathy sound plays; a frontal shield hit
/// scales and runs `shieldHit`. Other hits pass through.
fn missionpack_player_before_quad(
    env: &mut Q1DamageEnv<'_>,
    req: &Q1DamageRequest,
    amount: f64,
) -> Option<Q1DamagePrep> {
    // Immutable phase: pack gates, shield geometry, delegate verdict.
    let (result, shield_blocked, empathy_sound) = {
        let players = env.players.as_deref()?;
        if !env.game.host.is_player(req.target) {
            return Some(Q1DamagePrep::Continue(amount));
        }
        if players.pack == "rogue" {
            // The shield branch needs a live inflictor body; without one
            // (or without either body) the effect passes through.
            if req.inflictor.is_none()
                || env.game.entity(req.inflictor.unwrap_or(0)).is_none()
                || env.game.entity(req.target).is_none()
            {
                return Some(Q1DamagePrep::Continue(amount));
            }
        }
        let (inflictor_classname, hit_angle) = shield_hit_angle(env, req);
        let weapon = bare_weapon(req.weapon.as_deref());
        let result = match crate::q1_mp_player::missionpack_before_quad_live(
            env.game,
            players,
            req.target,
            amount,
            &req.death_type,
            &weapon,
            &req.delivery,
            &inflictor_classname,
            hit_angle,
        ) {
            crate::q1_mp_player::QuadLive::Cancel => Q1DamagePrep::Cancel,
            crate::q1_mp_player::QuadLive::Continue(value) => Q1DamagePrep::Continue(value),
        };
        // TS `MissionPackPlayers.beforeQuad` side effects the pure
        // delegate cannot run: `shieldHit` on a blocked hit (rogue)
        // and the empathy sound on any uncancelled hit (hipnotic).
        let target_number = |key: &str| {
            env.game
                .entity(req.target)
                .map(|entity| entity.number(key))
                .unwrap_or(0.0)
        };
        let shield_blocked = players.pack == "rogue"
            && target_number("powerup:rogue:shield") != 0.0
            && players
                .shield_scale(&inflictor_classname, hit_angle)
                .is_some();
        let empathy_sound = players.pack == "hipnotic"
            && matches!(result, Q1DamagePrep::Continue(_))
            && target_number("powerup:hipnotic:empathy") != 0.0
            && target_number("hipnotic:empathy-sound") < env.game.time;
        (result, shield_blocked, empathy_sound)
    };
    if shield_blocked {
        if let Some(players) = env.players.as_deref_mut() {
            crate::q1_mp_player::missionpack_shield_hit_live(&mut *env.game, players, req.target);
        }
    }
    if empathy_sound {
        env.game.host.emit(&Q1HostEvent {
            kind: "sound".to_string(),
            detail: "hipitems/empathy2.wav".to_string(),
            token: Some(req.target),
            at: env
                .game
                .entity(req.target)
                .map(|entity| entity.origin)
                .unwrap_or([0.0, 0.0, 0.0]),
        });
        let until = env.game.time + 0.5;
        crate::q1_hipnotic_live::set_mission_number(
            &mut *env.game,
            req.target,
            "hipnotic:empathy-sound",
            until,
        );
    }
    Some(result)
}

/// Killer is recorded; empathy reflects half damage to the attacker.
fn missionpack_player_after_quad(
    env: &mut Q1DamageEnv<'_>,
    req: &Q1DamageRequest,
    amount: f64,
) -> Option<Q1DamagePrep> {
    let players = env.players.as_deref()?;
    if !env.game.host.is_player(req.target) {
        return Some(Q1DamagePrep::Continue(amount));
    }
    if let Some(attacker) = req.attacker {
        crate::q1_hipnotic_live::set_mission_ref(
            &mut *env.game,
            req.target,
            "rogue:killer",
            attacker,
        );
    }
    let attacker_ok = req.attacker.is_some() && req.attacker != Some(req.target);
    if !attacker_ok {
        return Some(Q1DamagePrep::Continue(amount));
    }
    let inflictor_empathy = req
        .inflictor
        .and_then(|inflictor| env.game.entity(inflictor))
        .map(|entity| entity.number("powerup:hipnotic:empathy") != 0.0)
        .unwrap_or(false);
    let reflected = crate::q1_mp_player::missionpack_after_quad_live(
        env.game,
        players,
        req.target,
        req.attacker,
        amount,
        inflictor_empathy,
    );
    let empathy_hits = players.pack == "hipnotic"
        && env
            .game
            .entity(req.target)
            .map(|entity| entity.number("powerup:hipnotic:empathy") != 0.0)
            .unwrap_or(false)
        && !inflictor_empathy;
    if empathy_hits {
        let attacker = req.attacker.unwrap_or(req.target);
        let _ = env.game.damage(
            attacker,
            req.target,
            Some(req.target),
            reflected,
            "hipnotic:empathy",
        );
    }
    Some(Q1DamagePrep::Continue(reflected))
}

/// `q1:mg3:bloody-nightmare` (`quakec_mg3/combat.qc:149-169`):
/// player -> non-player deals 0.8x; non-player -> player deals 1.2x.
pub fn mg3_bloody_nightmare_before_quad(
    env: &mut Q1DamageEnv<'_>,
    req: &Q1DamageRequest,
    amount: f64,
) -> Option<Q1DamagePrep> {
    let flags = env
        .game
        .world_token
        .and_then(|w| env.game.entity(w))
        .map(|e| e.number("campaign_flags") as i32)
        .unwrap_or(0);
    if (flags & crate::q1_addon_commands::BLOODY_ACTIVE) == 0 {
        return None;
    }
    let attacker_is_player = req
        .attacker
        .map(|a| env.game.host.is_player(a) || env.game.classname(a) == "player")
        .unwrap_or(false);
    let target_is_player =
        env.game.host.is_player(req.target) || env.game.classname(req.target) == "player";
    let mut scaled = amount;
    if attacker_is_player && !target_is_player {
        scaled = f(scaled * 0.8);
    }
    if target_is_player && !attacker_is_player {
        scaled = f(scaled * 1.2);
    }
    Some(Q1DamagePrep::Continue(scaled))
}

/// `q1:mg3:axe-button` (`quakec_mg3/combat.qc:172-186`):
/// `func_axe_button` rejects all damage unless attacker weapon is `axe` or `mg3:mjolnir`.
pub fn mg3_axe_button_before_quad(
    env: &mut Q1DamageEnv<'_>,
    req: &Q1DamageRequest,
    _amount: f64,
) -> Option<Q1DamagePrep> {
    if env.game.classname(req.target) != "func_axe_button" {
        return None;
    }
    let weapon = req.weapon.clone().or_else(|| {
        req.attacker
            .and_then(|a| env.game.entity(a))
            .map(|e| e.text("weapon"))
            .filter(|w| !w.is_empty())
    });
    if matches!(weapon.as_deref(), Some("axe" | "mg3:mjolnir")) {
        return None;
    }
    let spawnflags = env
        .game
        .entity(req.target)
        .map(|e| e.spawnflags as i32)
        .unwrap_or(0);
    if (spawnflags & 1) == 0 {
        if let Some(attacker) = req.attacker {
            let is_monster = env
                .game
                .entity(attacker)
                .map(|e| (e.movement_flags & 32) != 0)
                .unwrap_or(false);
            let is_player =
                env.game.host.is_player(attacker) || env.game.classname(attacker) == "player";
            if !is_monster && is_player {
                let at = env
                    .game
                    .entity(req.target)
                    .map(|e| e.origin)
                    .unwrap_or([0.0; 3]);
                env.game.host.emit(&Q1HostEvent {
                    kind: "message".to_string(),
                    detail: "$mg3_qc_axe_button".to_string(),
                    token: Some(attacker),
                    at,
                });
            }
        }
    }
    Some(Q1DamagePrep::Cancel)
}

/// `q1:mg3:health-relay` (`quakec_mg3/combat.qc:278-311`):
/// fires matching `trigger_health_relay` entities before applying health subtraction.
pub fn mg3_health_relay_before_health(
    env: &mut Q1DamageEnv<'_>,
    req: &Q1DamageRequest,
    _take: f64,
) -> bool {
    let _ = env.game.trigger_health_relays(req.target);
    true
}

// ---- ids / builders / registration (TS registerDamageSourceEffects sites) ----

/// TS registration ids.
pub const ID_COOP_BOTS: &str = "q1:coop-bots";
pub const ID_MG3_BUDDHA: &str = "q1:mg3:buddha";
pub const ID_MG3_BLOODY_NIGHTMARE: &str = "q1:mg3:bloody-nightmare";
pub const ID_MG3_AXE_BUTTON: &str = "q1:mg3:axe-button";
pub const ID_MG3_HEALTH_RELAY: &str = "q1:mg3:health-relay";
pub const ID_CTF_RUNES: &str = "ctf:runes";
pub const ID_CTF_TEAM_DAMAGE: &str = "ctf:team_damage";
pub const ID_MG3_FINAL: &str = "mg3:final";
pub const ID_MG3_OLDONE: &str = "mg3:oldone";
pub const ID_MG3_LAVA_MAN: &str = "mg3:lava-man";
pub const ID_MG1_CHTHON: &str = "mg1:chthon";
pub const ID_ROGUE_EXPLOSION_TRIGGER: &str = "rogue:explosion-trigger";
pub const ID_ROGUE_RUNES: &str = "rogue:runes";
pub const ID_ROGUE_TEAMS: &str = "rogue:teams";
pub const ID_MISSIONPACK_PLAYER: &str = "q1:{pack}:effects";

/// `q1:coop-bots` effect set (beforeQuad only).
pub fn coop_bots_effect() -> Q1DamageEffectSet {
    Q1DamageEffectSet {
        before_quad: Some(coop_bots_before_quad),
        ..Q1DamageEffectSet::default()
    }
}

/// `q1:mg3:buddha` effect set (lethalHealth only).
pub fn mg3_buddha_effect() -> Q1DamageEffectSet {
    Q1DamageEffectSet {
        lethal_health: Some(mg3_buddha_lethal_health),
        ..Q1DamageEffectSet::default()
    }
}

/// `q1:mg3:bloody-nightmare` effect set (beforeQuad 0.8x / 1.2x).
pub fn mg3_bloody_nightmare_effect() -> Q1DamageEffectSet {
    Q1DamageEffectSet {
        before_quad: Some(mg3_bloody_nightmare_before_quad),
        ..Q1DamageEffectSet::default()
    }
}

/// `q1:mg3:axe-button` effect set (beforeQuad melee-only gate).
pub fn mg3_axe_button_effect() -> Q1DamageEffectSet {
    Q1DamageEffectSet {
        before_quad: Some(mg3_axe_button_before_quad),
        ..Q1DamageEffectSet::default()
    }
}

/// `q1:mg3:health-relay` effect set (beforeHealth threshold relay dispatch).
pub fn mg3_health_relay_effect() -> Q1DamageEffectSet {
    Q1DamageEffectSet {
        before_health: Some(mg3_health_relay_before_health),
        ..Q1DamageEffectSet::default()
    }
}

/// `ctf:runes` effect set (afterQuad only).
pub fn ctf_runes_effect() -> Q1DamageEffectSet {
    Q1DamageEffectSet {
        after_quad: Some(ctf_runes_after_quad),
        ..Q1DamageEffectSet::default()
    }
}

/// `ctf:team_damage` effect set (beforeQuad/armor/protection/health).
pub fn ctf_team_damage_effect() -> Q1DamageEffectSet {
    Q1DamageEffectSet {
        before_quad: Some(ctf_team_damage_before_quad),
        armor_allowed: Some(ctf_team_damage_armor_allowed),
        protection_applies: Some(ctf_team_damage_protection_applies),
        before_health: Some(ctf_team_damage_before_health),
        ..Q1DamageEffectSet::default()
    }
}

/// `mg3:final` effect set (beforeHealth/afterArmor).
pub fn mg3_final_effect() -> Q1DamageEffectSet {
    Q1DamageEffectSet {
        before_health: Some(mg3_final_before_health),
        after_armor: Some(mg3_final_after_armor),
        ..Q1DamageEffectSet::default()
    }
}

/// `mg3:oldone` effect set (beforeHealth only).
pub fn mg3_oldone_effect() -> Q1DamageEffectSet {
    Q1DamageEffectSet {
        before_health: Some(mg3_oldone_before_health),
        ..Q1DamageEffectSet::default()
    }
}

/// `mg3:lava-man` effect set (beforeHealth/afterArmor).
pub fn mg3_lava_man_effect() -> Q1DamageEffectSet {
    Q1DamageEffectSet {
        before_health: Some(mg3_lava_man_before_health),
        after_armor: Some(mg3_lava_man_after_armor),
        ..Q1DamageEffectSet::default()
    }
}

/// `mg1:chthon` effect set (beforeHealth only).
pub fn mg1_chthon_effect() -> Q1DamageEffectSet {
    Q1DamageEffectSet {
        before_health: Some(mg1_chthon_before_health),
        ..Q1DamageEffectSet::default()
    }
}

/// `rogue:explosion-trigger` effect set (beforeQuad only).
pub fn rogue_explosion_trigger_effect() -> Q1DamageEffectSet {
    Q1DamageEffectSet {
        before_quad: Some(rogue_explosion_trigger_before_quad),
        ..Q1DamageEffectSet::default()
    }
}

/// `rogue:runes` effect set (afterQuad/afterArmor).
pub fn rogue_runes_effect() -> Q1DamageEffectSet {
    Q1DamageEffectSet {
        after_quad: Some(rogue_runes_after_quad),
        after_armor: Some(rogue_runes_after_armor),
        ..Q1DamageEffectSet::default()
    }
}

/// `rogue:teams` effect set (armorAllowed/beforeHealth).
pub fn rogue_teams_effect() -> Q1DamageEffectSet {
    Q1DamageEffectSet {
        armor_allowed: Some(rogue_teams_armor_allowed),
        before_health: Some(rogue_teams_before_health),
        ..Q1DamageEffectSet::default()
    }
}

/// `q1:<pack>:effects` effect set (beforeQuad/afterQuad).
pub fn missionpack_player_effect() -> Q1DamageEffectSet {
    Q1DamageEffectSet {
        before_quad: Some(missionpack_player_before_quad),
        after_quad: Some(missionpack_player_after_quad),
        ..Q1DamageEffectSet::default()
    }
}

/// Register `q1:coop-bots` when the TS composition gate holds
/// (rerelease edition, id1/hipnotic/rogue program).
pub fn register_coop_bots(
    registry: &mut Q1DamageSourceEffects,
    edition_rerelease: bool,
    program: &str,
) -> Result<(), String> {
    if !edition_rerelease || !matches!(program, "id1" | "hipnotic" | "rogue") {
        return Ok(());
    }
    registry.register(ID_COOP_BOTS, coop_bots_effect())
}

/// Register `q1:mg3:buddha` (plus MG3 Bloody Nightmare, axe button, and health relay)
/// for the `mg3` program.
pub fn register_mg3_buddha(
    registry: &mut Q1DamageSourceEffects,
    program: &str,
) -> Result<(), String> {
    if program != "mg3" {
        return Ok(());
    }
    registry.register(ID_MG3_BLOODY_NIGHTMARE, mg3_bloody_nightmare_effect())?;
    registry.register(ID_MG3_AXE_BUTTON, mg3_axe_button_effect())?;
    registry.register(ID_MG3_HEALTH_RELAY, mg3_health_relay_effect())?;
    registry.register(ID_MG3_BUDDHA, mg3_buddha_effect())
}

/// Register `q1:mg3:bloody-nightmare` individually.
pub fn register_mg3_bloody_nightmare(registry: &mut Q1DamageSourceEffects) -> Result<(), String> {
    registry.register(ID_MG3_BLOODY_NIGHTMARE, mg3_bloody_nightmare_effect())
}

/// Register `q1:mg3:axe-button` individually.
pub fn register_mg3_axe_button(registry: &mut Q1DamageSourceEffects) -> Result<(), String> {
    registry.register(ID_MG3_AXE_BUTTON, mg3_axe_button_effect())
}

/// Register `q1:mg3:health-relay` individually.
pub fn register_mg3_health_relay(registry: &mut Q1DamageSourceEffects) -> Result<(), String> {
    registry.register(ID_MG3_HEALTH_RELAY, mg3_health_relay_effect())
}

/// Register `ctf:runes`.
pub fn register_ctf_runes(registry: &mut Q1DamageSourceEffects) -> Result<(), String> {
    registry.register(ID_CTF_RUNES, ctf_runes_effect())
}

/// Register `ctf:team_damage`.
pub fn register_ctf_team_damage(registry: &mut Q1DamageSourceEffects) -> Result<(), String> {
    registry.register(ID_CTF_TEAM_DAMAGE, ctf_team_damage_effect())
}

/// Register `mg3:final`.
pub fn register_mg3_final(registry: &mut Q1DamageSourceEffects) -> Result<(), String> {
    registry.register(ID_MG3_FINAL, mg3_final_effect())
}

/// Register `mg3:oldone`.
pub fn register_mg3_oldone(registry: &mut Q1DamageSourceEffects) -> Result<(), String> {
    registry.register(ID_MG3_OLDONE, mg3_oldone_effect())
}

/// Register `mg3:lava-man`.
pub fn register_mg3_lava_man(registry: &mut Q1DamageSourceEffects) -> Result<(), String> {
    registry.register(ID_MG3_LAVA_MAN, mg3_lava_man_effect())
}

/// Register `mg1:chthon`.
pub fn register_mg1_chthon(registry: &mut Q1DamageSourceEffects) -> Result<(), String> {
    registry.register(ID_MG1_CHTHON, mg1_chthon_effect())
}

/// Register `rogue:explosion-trigger`.
pub fn register_rogue_explosion_trigger(
    registry: &mut Q1DamageSourceEffects,
) -> Result<(), String> {
    registry.register(ID_ROGUE_EXPLOSION_TRIGGER, rogue_explosion_trigger_effect())
}

/// Register `rogue:runes`.
pub fn register_rogue_runes(registry: &mut Q1DamageSourceEffects) -> Result<(), String> {
    registry.register(ID_ROGUE_RUNES, rogue_runes_effect())
}

/// Register `rogue:teams`.
pub fn register_rogue_teams(registry: &mut Q1DamageSourceEffects) -> Result<(), String> {
    registry.register(ID_ROGUE_TEAMS, rogue_teams_effect())
}

/// Register `q1:<pack>:effects` for a mission pack.
pub fn register_missionpack_player(
    registry: &mut Q1DamageSourceEffects,
    pack: &str,
) -> Result<(), String> {
    registry.register(&format!("q1:{pack}:effects"), missionpack_player_effect())
}

#[cfg(test)]
mod parity_tests {
    use super::*;
    use crate::q1_callbacks::Q1CallbackHandlers;
    use crate::q1_entity_services::Q1FoundationHost;
    use std::sync::{Arc, Mutex};

    struct CombatHost {
        events: Mutex<Vec<Q1HostEvent>>,
        players: Vec<u64>,
    }
    impl Q1FoundationHost for CombatHost {
        fn is_player(&self, token: u64) -> bool {
            self.players.contains(&token)
        }
        fn emit(&self, event: &Q1HostEvent) {
            self.events.lock().unwrap().push(event.clone());
        }
    }

    #[test]
    fn mg3_bloody_nightmare_axe_button_and_health_relay() {
        let host = Arc::new(CombatHost {
            events: Mutex::new(Vec::new()),
            players: vec![2],
        });
        let mut game = Q1EntityServices::with_host(host.clone());
        let world = game.create("worldspawn", None, None);
        game.world_token = Some(world);
        game.entity_mut(world).unwrap().fields.insert(
            "campaign_flags".to_string(),
            format!("{}", crate::q1_addon_commands::BLOODY_ACTIVE),
        );
        let player = game.create("player", None, None);
        assert_eq!(player, 2);
        let ogre = game.create("monster_ogre", None, None);
        game.entity_mut(ogre).unwrap().max_health = 200.0;
        game.entity_mut(ogre)
            .unwrap()
            .fields
            .insert("health_target".to_string(), "half_hp".to_string());
        game.set_health(ogre, 80.0);

        let relay = game.create("trigger_health_relay", None, None);
        if let Some(r) = game.entity_mut(relay) {
            r.targetname = "half_hp".to_string();
            r.target = "door_a".to_string();
            r.fields.insert("health".to_string(), "0.5".to_string());
        }
        let fired = Arc::new(Mutex::new(false));
        let fired_clone = fired.clone();
        let mut h = Q1CallbackHandlers::none();
        h.use_ = Some(Arc::new(move |_g, _t, _o, _a| {
            *fired_clone.lock().unwrap() = true;
            Ok(())
        }));
        game.named.register("test_door_use", h).unwrap();
        let door = game.create("func_door", None, None);
        if let Some(d) = game.entity_mut(door) {
            d.targetname = "door_a".to_string();
            d.use_ = Some("test_door_use".to_string());
        }

        let axe_btn = game.create("func_axe_button", None, None);
        let mut reg = Q1DamageSourceEffects::new();
        register_mg3_buddha(&mut reg, "mg3").unwrap();

        // Bloody Nightmare: player -> monster 0.8x, monster -> player 1.2x.
        {
            let mut env = Q1DamageEnv::new(&mut game);
            let req =
                Q1DamageRequest::new(ogre, Some(player), Some(player), 100.0, "shotgun", "direct");
            assert_eq!(
                reg.before_quad(&mut env, &req, 100.0),
                Q1DamagePrep::Continue(80.0)
            );
            let req2 =
                Q1DamageRequest::new(player, Some(ogre), Some(ogre), 100.0, "ogre", "direct");
            assert_eq!(
                reg.before_quad(&mut env, &req2, 100.0),
                Q1DamagePrep::Continue(120.0)
            );

            // func_axe_button rejects shotgun and emits centerprint; accepts axe & mg3:mjolnir.
            let bad = Q1DamageRequest::new(
                axe_btn,
                Some(player),
                Some(player),
                10.0,
                "shotgun",
                "direct",
            )
            .with_weapon("shotgun");
            assert_eq!(reg.before_quad(&mut env, &bad, 10.0), Q1DamagePrep::Cancel);
            let ok =
                Q1DamageRequest::new(axe_btn, Some(player), Some(player), 10.0, "axe", "direct")
                    .with_weapon("axe");
            assert_eq!(
                reg.before_quad(&mut env, &ok, 10.0),
                Q1DamagePrep::Continue(8.0)
            );

            // Health relay fires and removes itself when health/max_health < 0.5.
            assert!(reg.before_health(&mut env, &req, 10.0));
        }
        assert!(*fired.lock().unwrap());
        assert!(!game.is_live(relay));
        assert!(host
            .events
            .lock()
            .unwrap()
            .iter()
            .any(|e| e.kind == "message" && e.detail == "$mg3_qc_axe_button"));
    }
}

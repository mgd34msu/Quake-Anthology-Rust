// SPDX-License-Identifier: GPL-2.0-or-later
//! NEEDS-LIB-REGISTRATION: add `pub mod q1_addon_context;` to lib.rs (orchestrator step).
//! Q1 addon context (`src/content/q1/addons/context.ts` `Q1AddonContext`).
//! The TS class wraps the shared `Q1EntityServices` (world, callbacks, spawn
//! registry) with per-player words/references, frame ticks, and the program
//! surface switches. In Rust the shared game is [`Q1EntityServices`] and the
//! player identity is the actor token (`u64`).
//!
//! Host-bound seams (see TASKS.md re-audit: implement in-crate against trait
//! seams, name the remainder): TS `game.host.actors.{resolveOwned, resolveSaved,
//! onRelease, players()}` has no token equivalent in this crate; the context
//! below keys words directly by token, exposes `on_actor_released` for the
//! orchestrator to call, and derives the player list from
//! `host.is_player(token)` over live entities. Checkpoint capture/restore
//! (`registerStateExtension` + `encodeCheckpointValue`/`SaveReader`) is
//! provided as an in-crate `capture`/`restore` pair.

use std::collections::HashMap;

use crate::q1_entity::{f, Q1Actor};
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

// Addons `index.ts` re-export surface that fits this context file.
// Each item delegates to its owning sibling module instead of duplicating
// behavior; the register legs live in their own modules (see
// `register_q1_campaign_addons` and the `register_*` wrappers below).
pub use crate::q1_addon_commands::{
    frame_addon_player as frame_q1_addon_player, handle_addon_impulse as handle_q1_addon_impulse,
    is_developer_impulse as is_q1_addon_developer_impulse, omnicide_addons as omnicide_q1_addons,
    Q1AddonCommandServices,
};
pub use crate::q1_addon_commands::{
    mg1_clear_last_sigil, mg1_last_sigil, mg3_rune_count, BLOODY_ACTIVE, BLOODY_DISCOVERED,
    BLOODY_NEWGAME, MG1_ALL_SIGILS, MG1_LAST_SIGIL_SHIFT, MG3_RUNE_MASK,
};
pub use crate::q1_addon_ctf_runtime::{
    register_ctf, register_ctf_with_shared, Q1Ctf, Q1CtfServices,
};
pub use crate::q1_addon_heavy::{register_mg3_heavy, Q1Mg3Heavy};
pub use crate::q1_addon_horde_runtime::{register_q1_horde, Q1Horde, Q1HordeServices};
pub use crate::q1_addon_monsters::{register_mg3_demodog, register_mg3_infected};
pub use crate::q1_live_classes::Q1Demodog;
pub use crate::q1_spawns2::restore_coop_weapons;
pub use crate::q1_travel::{
    admit_q1_addon_travel_live as admit_q1_addon_travel,
    capture_q1_addon_travel_live as capture_q1_addon_travel,
    decode_q1_addon_travel_live as decode_q1_addon_travel,
    new_q1_addon_travel_live as new_q1_addon_travel,
};
pub use crate::q1_types::{Q1AddonProgram, Q1AddonServices};

/// TS `BLOODY_NIGHTMARE_ACTIVE` (`campaign.ts`) alias of `BLOODY_ACTIVE`.
pub const BLOODY_NIGHTMARE_ACTIVE: i32 = BLOODY_ACTIVE;
/// TS `BLOODY_NIGHTMARE_DISCOVERED` alias of `BLOODY_DISCOVERED`.
pub const BLOODY_NIGHTMARE_DISCOVERED: i32 = BLOODY_DISCOVERED;
/// TS `BLOODY_NIGHTMARE_NEWGAME` alias of `BLOODY_NEWGAME`.
pub const BLOODY_NIGHTMARE_NEWGAME: i32 = BLOODY_NEWGAME;

/// Addon source programs (`Q1AddonProgram`).
pub fn program_valid(program: &str) -> bool {
    matches!(program, "dopa" | "mg1" | "mg3" | "ctf" | "quake64")
}

/// Source word name for the frame tick callback.
pub const FRAME_TICK_FIELD: &str = "addon.frameTick";
/// Source word name for the addon monster class override.
pub const MONSTER_CLASS_FIELD: &str = "addon.monsterClass";

/// One addon event (`Q1AddonEvent`). Only the payloads the in-scope
/// register layer emits through the host seam are modeled; the full
/// render-bound union (music, cutscene, fog, punch, lightning, debug
/// bounds) reaches the world host unchanged.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1AddonEvent {
    pub kind: String,
    pub detail: String,
    pub token: Option<u64>,
    pub at: [f64; 3],
}

impl Q1AddonEvent {
    pub fn new(kind: &str, detail: &str) -> Q1AddonEvent {
        Q1AddonEvent {
            kind: kind.to_string(),
            detail: detail.to_string(),
            token: None,
            at: [0.0, 0.0, 0.0],
        }
    }
}

/// MG3 item start routing (`game.sourceItemStart` installed for mg3).
/// Returns the place/use callback names for a spawnflag word.
pub fn item_start(
    program: &str,
    removed: bool,
    spawnflags: i32,
) -> Option<(&'static str, Option<&'static str>)> {
    if removed {
        return None;
    }
    if program == "mg3" && (spawnflags & 4) != 0 {
        Some(("mg3:items:place", Some("mg3:items:regenerate")))
    } else {
        Some(("PlaceItem", None))
    }
}

/// Program surface switches installed by the TS constructor. The Rust
/// `Q1EntityServices` has no `source*` fields, so these are pure functions
/// of the program that the world host consults.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProgramSwitches {
    pub no_mega_rot: bool,
    pub door_keys: bool,
    pub grenade_fix: bool,
    pub mg3_pickups: bool,
    pub message_all_players: bool,
}

/// `new Q1AddonContext` program switches (`dopa` uses `quakec_mg1`).
pub fn program_switches(program: &str) -> ProgramSwitches {
    ProgramSwitches {
        no_mega_rot: program == "ctf",
        door_keys: matches!(program, "dopa" | "mg1" | "mg3"),
        grenade_fix: matches!(program, "dopa" | "mg1" | "mg3"),
        mg3_pickups: program == "mg3",
        message_all_players: program == "mg3",
    }
}

/// Q1 addon context state (per-player words/references + frame ticks).
pub struct Q1AddonContext {
    pub program: String,
    /// Frame seconds set by the host frame phase (TS `frameTime`).
    pub frame_time: f64,
    player_words: HashMap<u64, HashMap<String, f64>>,
    player_references: HashMap<u64, HashMap<String, Option<u64>>>,
    frame_ticks: Vec<u64>,
}

impl Q1AddonContext {
    /// Mirrors the TS constructor core: validate the program; the surface
    /// switches are queryable via [`program_switches`].
    pub fn new(program: &str) -> Result<Q1AddonContext, String> {
        if !program_valid(program) {
            return Err(format!("Unknown Q1 addon program: {program}"));
        }
        Ok(Q1AddonContext {
            program: program.to_string(),
            frame_time: 0.0,
            player_words: HashMap::new(),
            player_references: HashMap::new(),
            frame_ticks: Vec::new(),
        })
    }

    pub fn switches(&self) -> ProgramSwitches {
        program_switches(&self.program)
    }

    /// `playerWord`: undefined reads as `None`.
    pub fn player_word(&self, actor: u64, name: &str) -> Option<f64> {
        self.player_words.get(&actor)?.get(name).copied()
    }

    /// `playerNumber`: undefined reads as 0.
    pub fn player_number(&self, actor: u64, name: &str) -> f64 {
        self.player_word(actor, name).unwrap_or(0.0)
    }

    /// `setPlayerNumber`: stores binary32.
    pub fn set_player_number(&mut self, actor: u64, name: &str, value: f64) -> Result<(), String> {
        let words = self.player_words.entry(actor).or_default();
        words.insert(name.to_string(), f(value));
        Ok(())
    }

    /// `playerReference`: missing reads as `None`.
    pub fn player_reference(&self, actor: u64, name: &str) -> Option<u64> {
        self.player_references
            .get(&actor)?
            .get(name)
            .copied()
            .flatten()
    }

    /// `setPlayerReference`.
    pub fn set_player_reference(
        &mut self,
        actor: u64,
        name: &str,
        target: Option<u64>,
    ) -> Result<(), String> {
        let references = self.player_references.entry(actor).or_default();
        references.insert(name.to_string(), target);
        Ok(())
    }

    /// `setNumber`: writes a numeric field in binary32 form.
    pub fn set_number(actor: &mut Q1Actor, name: &str, value: f64) {
        actor
            .fields
            .insert(name.to_string(), format!("{}", f(value)));
    }

    /// `setVector`: writes an `x y z` field, each component binary32.
    pub fn set_vector(actor: &mut Q1Actor, name: &str, value: [f64; 3]) {
        actor.fields.insert(
            name.to_string(),
            format!("{} {} {}", f(value[0]), f(value[1]), f(value[2])),
        );
    }

    /// `alpha`: set the `alpha` field and emit the alpha host event.
    pub fn alpha(game: &Q1EntityServices, actor: &mut Q1Actor, alpha: f64) {
        let token = actor.token;
        Self::set_number(actor, "alpha", alpha);
        game.host.emit(&Q1HostEvent {
            kind: "alpha".to_string(),
            detail: format!("{}", f(alpha)),
            token: Some(token),
            at: [0.0, 0.0, 0.0],
        });
    }

    /// `broadcast`: message every live player.
    pub fn broadcast(game: &Q1EntityServices, text: &str) {
        for actor in &game.entities {
            if game.host.is_player(actor.token) {
                game.host.emit(&Q1HostEvent {
                    kind: "message".to_string(),
                    detail: text.to_string(),
                    token: Some(actor.token),
                    at: [0.0, 0.0, 0.0],
                });
            }
        }
    }

    /// `initTrigger` body, after the removal gates: the direction is the
    /// authored `movedir` field vector when present, else the actor
    /// movedir; it is kept when the body angles are zero or the direction
    /// is non-zero, else `moveDirection(angles)` supplies it. The trigger
    /// then becomes solid with zeroed body angles.
    fn apply_trigger_body(game: &mut Q1EntityServices, token: u64) {
        let (angles, direction) = match game.entity(token) {
            Some(entity) => {
                let direction = if entity.fields.contains_key("movedir") {
                    entity.vector("movedir")
                } else {
                    entity.movedir
                };
                (entity.angles, direction)
            }
            None => return,
        };
        let movedir = if angles == [0.0, 0.0, 0.0] || direction != [0.0, 0.0, 0.0] {
            direction
        } else {
            crate::q1_registration::movedir_of(angles)
        };
        if let Some(actor) = game.entity_mut(token) {
            actor.movedir = movedir;
            actor.solid = "trigger".to_string();
            actor.movement = "none".to_string();
            actor.model = String::new();
            actor.angles = [0.0, 0.0, 0.0];
        }
    }

    /// `initTrigger`: coop gate (`inhibitCoop = false`, derivable from
    /// `game.coop` alone), then the trigger body. The MG3 rune gate needs
    /// the program; use [`Q1AddonContext::init_trigger_live`] for the
    /// full TS method.
    pub fn init_trigger(game: &mut Q1EntityServices, token: u64) {
        let coop = game.coop;
        if Self::removed_outside_coop(game, token, coop, false) {
            return;
        }
        Self::apply_trigger_body(game, token);
    }

    /// Full TS `initTrigger`: `removedOutsideCoop(entity, false)` or
    /// `removedForRunes(entity)` removes the entity and returns early;
    /// otherwise the trigger body is applied. Campaign flags come from
    /// the world actor's `campaign_flags` field (the `readFlags` seam).
    pub fn init_trigger_live(&self, game: &mut Q1EntityServices, token: u64) {
        let coop = game.coop;
        if Self::removed_outside_coop(game, token, coop, false) {
            return;
        }
        let campaign_flags = game
            .world_token
            .and_then(|world| game.entity(world))
            .map(|entity| entity.number("campaign_flags") as i32)
            .unwrap_or(0);
        if Self::removed_for_runes(game, token, &self.program, campaign_flags) {
            return;
        }
        Self::apply_trigger_body(game, token);
    }

    /// `removedOutsideCoop`: coop inhibits the 131072 bit, solo removes on
    /// the 32768 bit. Removes the entity when its bit is set.
    pub fn removed_outside_coop(
        game: &mut Q1EntityServices,
        token: u64,
        coop: bool,
        inhibit_coop: bool,
    ) -> bool {
        let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
        let removed = if coop {
            inhibit_coop && (spawnflags & 131072) != 0
        } else {
            (spawnflags & 32768) != 0
        };
        if removed {
            let _ = game.remove(token);
        }
        removed
    }

    /// `removedForRunes`: MG3 removes entities whose spawnflag carries the
    /// `262144 * 2^runeCount` bit.
    pub fn removed_for_runes(
        game: &mut Q1EntityServices,
        token: u64,
        program: &str,
        campaign_flags: i32,
    ) -> bool {
        if program != "mg3" {
            return false;
        }
        let flag = 262144 * 2i32.pow(mg3_rune_count(campaign_flags) as u32);
        let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
        if (spawnflags & flag) == 0 {
            return false;
        }
        let _ = game.remove(token);
        true
    }

    /// `addFrameTick`: front-insertion so the newest tick fires first.
    /// Callers set the `addon.frameTick` field via [`mark_frame_tick`]
    /// before inserting (the registry needs `&mut Q1EntityServices`).
    pub fn add_frame_tick(&mut self, token: u64, _name: &str) {
        self.frame_ticks.retain(|&existing| existing != token);
        self.frame_ticks.insert(0, token);
    }

    /// Mark an actor's frame tick callback name (`addon.frameTick` field).
    pub fn mark_frame_tick(game: &mut Q1EntityServices, token: u64, name: &str) {
        if let Some(actor) = game.entity_mut(token) {
            actor
                .fields
                .insert(FRAME_TICK_FIELD.to_string(), name.to_string());
        }
    }

    /// `removeFrameTick`.
    pub fn remove_frame_tick(&mut self, token: u64) {
        self.frame_ticks.retain(|&existing| existing != token);
    }

    /// `onRelease` hook (TS `game.host.actors.onRelease`): the orchestrator
    /// calls this when a token is released so words/references/ticks drop.
    pub fn on_actor_released(&mut self, token: u64) {
        self.player_words.remove(&token);
        self.player_references.remove(&token);
        self.remove_frame_tick(token);
    }

    pub fn frame_ticks(&self) -> &[u64] {
        &self.frame_ticks
    }

    /// Frame phase: fire each live frame tick's named action in order.
    /// Does not advance simulation time (TS `frame`).
    pub fn frame(&mut self, game: &mut Q1EntityServices, seconds: f64) -> Result<(), String> {
        self.frame_time = f(seconds);
        let ticks = self.frame_ticks.clone();
        for token in ticks {
            if !game.is_live(token) {
                continue;
            }
            let name = game
                .entity(token)
                .map(|e| e.text(FRAME_TICK_FIELD))
                .unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            let handler = game.named.action_handler(&name)?;
            handler(game, token)?;
        }
        Ok(())
    }

    /// Checkpoint capture (TS `registerStateExtension` `capture`):
    /// player words, references, and frame ticks. The wire form is
    /// line-oriented (`word <token> <name> <value>` etc.) so it round-trips
    /// without the persistence crate.
    pub fn capture(&self) -> String {
        let mut out = String::new();
        let mut tokens: Vec<u64> = self.player_words.keys().copied().collect();
        tokens.sort();
        for token in tokens {
            let words = self.player_words.get(&token).unwrap();
            let mut names: Vec<&String> = words.keys().collect();
            names.sort();
            for name in names {
                out.push_str(&format!("word {} {} {}\n", token, name, words[name]));
            }
        }
        let mut rtokens: Vec<u64> = self.player_references.keys().copied().collect();
        rtokens.sort();
        for token in rtokens {
            let references = self.player_references.get(&token).unwrap();
            let mut names: Vec<&String> = references.keys().collect();
            names.sort();
            for name in names {
                match references[name] {
                    Some(target) => out.push_str(&format!("ref {} {} {}\n", token, name, target)),
                    None => out.push_str(&format!("ref {} {} -\n", token, name)),
                }
            }
        }
        for token in &self.frame_ticks {
            out.push_str(&format!("tick {}\n", token));
        }
        out
    }

    /// Checkpoint restore (TS `restore`): replaces all addon state.
    pub fn restore(&mut self, bytes: &str) {
        self.player_words.clear();
        self.player_references.clear();
        self.frame_ticks.clear();
        for line in bytes.lines() {
            let mut parts = line.split_whitespace();
            let Some(kind) = parts.next() else { continue };
            match kind {
                "word" => {
                    let token = parts.next().and_then(|v| v.parse::<u64>().ok());
                    let name = parts.next().unwrap_or_default().to_string();
                    let value = parts.next().and_then(|v| v.parse::<f64>().ok());
                    if let (Some(token), Some(value)) = (token, value) {
                        self.player_words
                            .entry(token)
                            .or_default()
                            .insert(name, value);
                    }
                }
                "ref" => {
                    let token = parts.next().and_then(|v| v.parse::<u64>().ok());
                    let name = parts.next().unwrap_or_default().to_string();
                    let target = match parts.next() {
                        Some("-") => None,
                        Some(v) => v.parse::<u64>().ok(),
                        None => None,
                    };
                    if let Some(token) = token {
                        self.player_references
                            .entry(token)
                            .or_default()
                            .insert(name, target);
                    }
                }
                "tick" => {
                    if let Some(token) = parts.next().and_then(|v| v.parse::<u64>().ok()) {
                        self.frame_ticks.push(token);
                    }
                }
                _ => {}
            }
        }
    }
}

/// `registerQ1CampaignAddons` (`addons/index.ts`): create the context and
/// install every campaign addon register leg. The composition itself
/// delegates to [`crate::q1_addon_registers::register_q1_campaign_addons`]
/// (worldspawn carpet for mg3, campaign/triggers/brushes/effects/fog/
/// lights/corpses/monsters, coop spawns when not `dopa`, ropes + mg3
/// items for mg3) so the worldspawn `isHordeMode` / `cheats_allowed`
/// carpet and the program gates stay in one place.
pub fn register_q1_campaign_addons(
    game: &mut Q1EntityServices,
    program: &str,
) -> Result<Q1AddonContext, String> {
    let context = Q1AddonContext::new(program)?;
    crate::q1_addon_registers::register_q1_campaign_addons(game, program)?;
    Ok(context)
}

/// `registerQ1CampaignAddons` context-first form: same composition over
/// an existing context (TS `new Q1AddonContext(base, program, services)`
/// then install). Delegates to [`register_q1_campaign_addons`].
pub fn register_q1_campaign_addons_with(
    context: &Q1AddonContext,
    game: &mut Q1EntityServices,
) -> Result<(), String> {
    crate::q1_addon_registers::register_q1_campaign_addons(game, &context.program)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::q1_addon_commands::is_developer_impulse;
    use crate::q1_entity_services::{NullQ1Host, Q1FoundationHost};
    use crate::q1_live_classes::Q1OrdinaryMonster;
    use std::sync::Arc;

    struct PlayerHost {
        player_token: u64,
    }

    impl Q1FoundationHost for PlayerHost {
        fn is_player(&self, token: u64) -> bool {
            token == self.player_token
        }
    }

    #[test]
    fn dopa_inherits_mg1_switches_impulses_and_spawns() {
        assert_eq!(program_switches("dopa"), program_switches("mg1"));
        let switches = program_switches("dopa");
        assert!(switches.door_keys);
        assert!(switches.grenade_fix);
        assert!(!switches.mg3_pickups);
        assert!(!switches.message_all_players);
        assert!(!switches.no_mega_rot);

        let ctx = Q1AddonContext::new("dopa").expect("dopa context");
        assert_eq!(ctx.switches(), program_switches("mg1"));

        assert!(is_developer_impulse("dopa", 219));
        assert!(is_developer_impulse("mg1", 219));
        assert!(!is_developer_impulse("dopa", 101));

        let mut game = Q1EntityServices::with_host(Arc::new(NullQ1Host));
        register_q1_campaign_addons(&mut game, "dopa").expect("dopa addons");
        assert!(game.has_spawn("info_player_coop"));
        assert!(game.has_spawn("trigger_activate_coop_spawns"));
    }

    #[test]
    fn dopa_infected_use_monster_requires_player_like_mg1() {
        let mut game = Q1EntityServices::with_host(Arc::new(PlayerHost { player_token: 42 }));
        let monster = game.create("monster_army", None, None);
        let non_player = game.create("trigger_once", None, None);
        assert_ne!(non_player, 42);

        let mut dopa_monster = Q1OrdinaryMonster::new(monster, "army", "dopa", "army_stand1");
        assert!(!dopa_monster.use_monster(&mut game, Some(non_player)));
        assert!(dopa_monster.use_monster(&mut game, Some(42)));
    }
}

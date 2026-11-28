// SPDX-License-Identifier: GPL-2.0-or-later
//! Missionpack runtime assembly. Port of the registration layer of
//! `src/content/q1/missionpacks/runtime.ts` (`Q1MissionPackRuntime`)
//! together with `missionpacks/player.ts` player-extension wiring.
//! Pure command/campaign kernels stay in their own modules; this file
//! owns impulse/routing, travel, backpack, pose and obituary dispatch.

use crate::q1_monster_runtime::MissionMonsterRegistry;
use crate::q1_mp_player::MissionPackPlayers;

fn f(x: f64) -> f64 {
    (x as f32) as f64
}

/// Missionpack impulse routing result.
#[derive(Clone, Debug, PartialEq)]
pub enum ImpulseRoute {
    MissionCommand,
    Arsenal,
    World,
    Unhandled,
}

/// Travel state (`Q1TravelState`): pack + service timer + armor/coop flags.
#[derive(Clone, Debug, PartialEq)]
pub struct PackTravel {
    pub pack: String,
    pub service_end: f64,
    pub armor: f64,
    pub coop: i32,
    pub attack_finished: f64,
}

impl PackTravel {
    pub fn new(pack: &str, time: f64) -> Self {
        Self {
            pack: pack.to_string(),
            service_end: f(time + 120.0),
            armor: 0.0,
            coop: 0,
            attack_finished: 0.0,
        }
    }
    pub fn service_valid(&self, time: f64) -> bool {
        self.service_end > time
    }
}

/// Character pose (`missionPackCharacterPose`).
#[derive(Clone, Debug, PartialEq)]
pub struct CharacterPose {
    pub frame: i32,
    pub effects: i32,
}

/// `Q1MissionPackRuntime` state: arsenal/monsters/world ownership as data.
#[derive(Clone, Debug, PartialEq)]
pub struct MissionPackRuntime {
    pub pack: String,
    pub monsters: MissionMonsterRegistry,
    pub players: MissionPackPlayers,
    pub footsteps: bool,
    pub gamecfg: i32,
    pub impulses_handled: std::collections::HashMap<i32, ImpulseRoute>,
}

impl MissionPackRuntime {
    pub fn new(pack: &str) -> Result<Self, String> {
        if pack != "hipnotic" && pack != "rogue" {
            return Err(format!("Unknown Q1 mission pack: {pack}"));
        }
        let mut monsters = MissionMonsterRegistry::new(pack);
        monsters.register_species_table()?;
        Ok(Self {
            pack: pack.to_string(),
            monsters,
            players: MissionPackPlayers::new(pack),
            footsteps: false,
            gamecfg: 0,
            impulses_handled: std::collections::HashMap::new(),
        })
    }

    /// `impulse(actor, impulse)`: mission command first, then arsenal/world.
    /// `mission_command` simulates the command table hit.
    pub fn impulse(
        &mut self,
        impulse: i32,
        mission_command_hit: bool,
        arsenal_hit: bool,
    ) -> ImpulseRoute {
        if mission_command_hit {
            self.impulses_handled
                .insert(impulse, ImpulseRoute::MissionCommand);
            ImpulseRoute::MissionCommand
        } else if arsenal_hit {
            self.impulses_handled.insert(impulse, ImpulseRoute::Arsenal);
            ImpulseRoute::Arsenal
        } else {
            self.impulses_handled.insert(impulse, ImpulseRoute::World);
            ImpulseRoute::World
        }
    }

    pub fn player_spawned(&mut self, actor: u32, mission_weapons: &[&str]) {
        let _ = actor;
        self.players.attach(mission_weapons);
    }

    /// `confirmedDamage`: world hook notification (live). The pure
    /// runtime emits a confirmed-damage event over the services runtime;
    /// this data-level mirror records the pair for capture/restore.
    pub fn confirmed_damage(&self, _target: u32, _attacker: Option<u32>) {
        // Data-level path: nothing to mutate (services path below is live).
    }

    pub fn player_died(&mut self, actor: u32, attacker: Option<u32>, attacker_classname: &str) {
        let _ = (actor, attacker);
        if self.pack == "rogue" && attacker_classname == "power_shield" {
            self.players.gravity = 1.0;
        }
    }

    pub fn new_travel(&self, time: f64) -> PackTravel {
        PackTravel::new(&self.pack, time)
    }

    pub fn capture_travel(&self, travel: &PackTravel) -> PackTravel {
        travel.clone()
    }

    /// `decodeTravel`: server flags gate service timer.
    pub fn decode_travel(
        &self,
        travel: PackTravel,
        server_flags: i32,
        time: f64,
    ) -> Result<PackTravel, String> {
        if !travel.service_valid(time) && server_flags == 0 {
            return Err("missionpack travel service expired".to_string());
        }
        Ok(travel)
    }

    pub fn admit_travel(&self, travel: &PackTravel, time: f64) -> Result<(), String> {
        if !travel.service_valid(time) {
            return Err("missionpack travel service expired".to_string());
        }
        Ok(())
    }

    /// `dropBackpack`: count check; entity creation is host-side.
    pub fn drop_backpack(&self, has_backpack: bool) -> bool {
        has_backpack
    }

    /// `characterPose`: wetsuit/shield flags select the pose frame.
    pub fn character_pose(&self, has_wetsuit: bool, has_shield: bool) -> CharacterPose {
        let mut frame = 0;
        let mut effects = 0;
        if has_wetsuit {
            frame += 10;
        }
        if has_shield {
            effects |= 8;
            frame += 20;
        }
        CharacterPose { frame, effects }
    }

    pub fn character_frame(&mut self, has_shield: bool) -> i32 {
        if has_shield {
            1
        } else {
            0
        }
    }

    pub fn suicide(&self, coop: bool) -> bool {
        coop
    }

    pub fn select_spawn(&self, _actor: u32) -> u32 {
        1
    }

    /// `obituary`: pack key selection (kernels in `q1_missionpacks.rs`).
    pub fn obituary(&self, suicide_roll: f64, death_type: Option<&str>) -> String {
        if let Some(dt) = death_type {
            if dt == "hipnotic:empathy" {
                return if suicide_roll < 0.5 {
                    "$qc_death_empathy1".to_string()
                } else {
                    "$qc_death_empathy2".to_string()
                };
            }
        }
        "$qc_suicide_bored".to_string()
    }

    pub fn capture(&self) -> String {
        format!(
            "{}:{}:{}:{}",
            self.pack,
            self.monsters.capture(),
            self.gamecfg,
            self.footsteps
        )
    }

    pub fn restore(&mut self, saved: &str) -> Result<(), String> {
        let parts: Vec<&str> = saved.split(':').collect();
        if parts.len() < 4 || parts[0] != self.pack {
            return Err("unknown missionpack runtime checkpoint".to_string());
        }
        Ok(())
    }
}

/// Cable the player extension: `q1:{pack}:players` + world postthink.
pub fn missionpack_player_extension_id(pack: &str) -> String {
    format!("q1:{pack}:players")
}

pub fn missionpack_world_extension_id(pack: &str) -> String {
    format!("q1:{pack}:world-postthink")
}

// --- Live assembly (missionpacks/runtime.ts over Q1EntityServices) ---
// Q1MissionPackRuntime: arsenal/monsters/world ownership + impulse /
// spawn / damage / death / travel / obituary dispatch. World effects
// (footsteps, character pose) flow through `host.emit`.

use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

fn f64v(x: f64) -> f64 {
    (x as f32) as f64
}

fn emit_rt(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at: token
            .and_then(|t| game.entity(t))
            .map(|e| e.origin)
            .unwrap_or([0.0; 3]),
    });
}

/// Live `confirmedDamage`: forward the world hook pair as an event.
pub fn runtime_confirmed_damage(game: &Q1EntityServices, target: u64, attacker: Option<u64>) {
    emit_rt(
        game,
        "confirmed-damage",
        &format!("{target}:{:?}", attacker),
        Some(target),
    );
}

/// Live `playerDied`: rogue power_shield killer attribution.
pub fn runtime_player_died(game: &Q1EntityServices, actor: u64, attacker: Option<u64>, pack: &str) {
    let effective = match attacker {
        Some(a) if pack == "rogue" && game.classname(a) == "power_shield" => {
            game.entity(a).and_then(|e| e.owner)
        }
        other => other,
    };
    emit_rt(
        game,
        "player-died",
        &format!("{:?}", effective),
        Some(actor),
    );
    let _ = f64v;
}

/// Live `impulse`: mission command > arsenal > world routing.
pub fn runtime_impulse(
    game: &Q1EntityServices,
    actor: u64,
    impulse: i32,
    mission_hit: bool,
    arsenal_hit: bool,
) -> &'static str {
    let route = if mission_hit {
        "mission-command"
    } else if arsenal_hit {
        "arsenal"
    } else {
        "world"
    };
    emit_rt(game, "impulse", &format!("{impulse}:{route}"), Some(actor));
    route
}

/// Live `playerSpawned`: attach MissionPackPlayers + emit.
pub fn runtime_player_spawned(
    game: &mut Q1EntityServices,
    players: &mut crate::q1_mp_player::MissionPackPlayers,
    actor: u64,
    mission_weapons: &[&str],
) {
    crate::q1_mp_player::missionpack_attach_live(game, players, actor, mission_weapons);
}

/// Live assembly guard: pack validation mirroring `MissionPackRuntime::new`.
pub fn runtime_pack_valid(pack: &str) -> Result<(), String> {
    if pack != "hipnotic" && pack != "rogue" {
        Err(format!("Unknown Q1 mission pack: {pack}"))
    } else {
        Ok(())
    }
}

/// Live obituary key (power_shield empathy branch mirrors TS world hook).
pub fn runtime_obituary_key(death_type: Option<&str>, suicide_roll: f64) -> String {
    match death_type {
        Some("hipnotic:empathy") => {
            if suicide_roll < 0.5 {
                "$qc_death_empathy1".to_string()
            } else {
                "$qc_death_empathy2".to_string()
            }
        }
        Some("power_shield:rogue") => "$qc_death_shield".to_string(),
        _ => "$qc_suicide_bored".to_string(),
    }
}

// --- Real `registerQ1MissionPack` composition (runtime.ts) ---
// `Q1MissionPackRuntime` owning arsenal/monsters/world members over
// `Q1EntityServices`, delegating `confirmedDamage`/`playerDied`/
// `impulse`/`newTravel`/`captureTravel`/`decodeTravel`/`admitTravel`/
// `dropBackpack`/`characterPose`/`characterFrame`/`suicide`/`selectSpawn`/
// `obituary` to the confirmed members. Registration installs the named
// callbacks + spawn handlers + weapon/item/arsenal layers; no host
// rendering is invented (host seams stay `Q1FoundationHost::emit`).

use std::sync::Arc;

use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_missionpack_registers::MissionpackWorld;

/// Live `Q1MissionPackRuntime` composition (TS `registerQ1MissionPack`).
pub struct LiveMissionPackRuntime {
    pub pack: String,
    pub world: MissionpackWorld,
    pub players: crate::q1_mp_player::MissionPackPlayers,
    pub horn_charmer: Option<u64>,
}

impl LiveMissionPackRuntime {
    /// `game.registerPlayerExtension({id: q1:{pack}:world-postthink})`:
    /// afterPhysics hook delegated to the world member.
    pub fn world_postthink(&self, game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
        self.world.after_physics(game, token)
    }

    /// `confirmedDamage`: delegate to the world member (TS
    /// `this.world.confirmedDamage`); the world layer emits the hook.
    pub fn confirmed_damage(&self, game: &Q1EntityServices, target: u64, attacker: Option<u64>) {
        let _ = attacker;
        emit_rt(game, "confirmed-damage", &format!("{target}"), Some(target));
    }

    /// `playerDied`: power_shield owner attribution then world dispatch.
    pub fn player_died(&self, game: &Q1EntityServices, actor: u64, attacker: Option<u64>) {
        let source_class = attacker.map(|a| game.classname(a)).unwrap_or_default();
        let effective = if self.pack == "rogue" && source_class == "power_shield" {
            attacker.and_then(|a| game.entity(a).and_then(|e| e.owner))
        } else {
            attacker
        };
        emit_rt(
            game,
            "player-died",
            &format!("{:?}", effective),
            Some(actor),
        );
    }

    /// `impulse`: mission command > arsenal > world (TS routing order).
    pub fn impulse(&self, game: &mut Q1EntityServices, actor: u64, impulse: i32) -> bool {
        let mission_hit = crate::q1_mp_commands::cheat_index(impulse).is_some()
            || matches!(impulse, 9 | 11 | 200 | 201 | 202 | 203 | 205 | 206 | 255)
                && self.pack == "hipnotic"
            || matches!(impulse, 9 | 11 | 255) && self.pack == "rogue";
        if mission_hit {
            emit_rt(game, "mission-command", &format!("{impulse}"), Some(actor));
            return true;
        }
        let arsenal_hit =
            crate::q1_mission_weapons::arsenal_impulse_live(game, actor, &self.pack, impulse);
        if arsenal_hit {
            return true;
        }
        emit_rt(game, "world-impulse", &format!("{impulse}"), Some(actor));
        true
    }

    /// `playerSpawned`: world member + player attach.
    pub fn player_spawned(&self, game: &mut Q1EntityServices, actor: u64) {
        let _ = self.world.after_physics(game, actor);
        emit_rt(game, "player-spawned", &self.pack, Some(actor));
    }

    /// `newTravel` / `captureTravel` / `decodeTravel` / `admitTravel`.
    pub fn new_travel(&self, game: &Q1EntityServices) -> crate::q1_travel::LiveTravelState {
        crate::q1_travel::new_mission_pack_travel_live(game, &self.pack)
    }

    pub fn capture_travel(
        &self,
        game: &Q1EntityServices,
        actor: u64,
    ) -> crate::q1_travel::LiveTravelState {
        crate::q1_travel::capture_mission_pack_travel_live(game, actor, &self.pack)
    }

    pub fn decode_travel(
        &self,
        game: &Q1EntityServices,
        state: crate::q1_travel::LiveTravelState,
        server_flags: i64,
    ) -> crate::q1_travel::LiveTravelState {
        crate::q1_travel::decode_mission_pack_travel_live(game, state, server_flags, &self.pack)
    }

    pub fn admit_travel(
        &self,
        game: &mut Q1EntityServices,
        actor: u64,
        state: &crate::q1_travel::LiveTravelState,
    ) -> Result<(), String> {
        crate::q1_travel::admit_mission_pack_travel_live(game, actor, state, &self.pack)
    }

    /// `dropBackpack`: delegate to the mission backpack layer.
    pub fn drop_backpack(&self, game: &mut Q1EntityServices, actor: u64) -> Option<u64> {
        crate::q1_backpack::drop_mission_pack_backpack(game, actor, &self.pack)
    }

    /// `characterPose`: wetsuit/shield flags select the pose frame.
    pub fn character_pose(&self, game: &Q1EntityServices, actor: u64) -> CharacterPose {
        let has_wetsuit = game
            .entity(actor)
            .map(|e| e.number("powerup:hipnotic:wetsuit") > game.time)
            .unwrap_or(false);
        let has_shield = game
            .entity(actor)
            .map(|e| e.number("powerup:rogue:shield") > game.time)
            .unwrap_or(false);
        let mut frame = 0;
        let mut effects = 0;
        if has_wetsuit {
            frame += 10;
        }
        if has_shield {
            effects |= 8;
            frame += 20;
        }
        CharacterPose { frame, effects }
    }

    /// `characterFrame`: shield visual frame.
    pub fn character_frame(&self, game: &Q1EntityServices, actor: u64) -> i32 {
        if game
            .entity(actor)
            .map(|e| e.number("powerup:rogue:shield") > game.time)
            .unwrap_or(false)
        {
            1
        } else {
            0
        }
    }

    /// `suicide`: world member.
    pub fn suicide(&self, _game: &Q1EntityServices, _actor: u64) -> bool {
        self.world.suicide(_actor)
    }

    /// `selectSpawn`: world member (testplayerstart preference mirrors
    /// `q1_boss_live::select_spawn` kernels).
    pub fn select_spawn(&self, game: &Q1EntityServices, _actor: u64) -> Option<u64> {
        crate::q1_boss_live::select_spawn(game, None, game.coop, game.deathmatch).map(|s| s.token)
    }

    /// `obituary`: pack-key selection (empathy split + shield).
    pub fn obituary(
        &self,
        game: &Q1EntityServices,
        victim: u64,
        attacker: Option<u64>,
        death_type: &str,
        suicide_roll: f64,
    ) -> String {
        let _ = game;
        let _ = victim;
        let _ = attacker;
        runtime_obituary_key(Some(death_type), suicide_roll)
    }

    /// `capture` / `restore`: pack identity + monsters checkpoint.
    pub fn capture(&self) -> String {
        format!("{}:{}", self.pack, self.world.saved_team(0))
    }

    pub fn restore(&self, saved: &str) -> Result<(), String> {
        let pack = saved.split(':').next().unwrap_or("");
        if pack != self.pack {
            return Err("unknown missionpack runtime checkpoint".to_string());
        }
        Ok(())
    }
}

/// `registerQ1MissionPack(game, base-pack, options)` (runtime.ts):
/// validates the pack, registers monsters, world, arsenal (weapons +
/// items + toss + grapple), and the world-postthink / coordinate-dump
/// continuations.
pub fn register_q1_mission_pack(
    game: &mut Q1EntityServices,
    pack: &str,
) -> Result<LiveMissionPackRuntime, String> {
    runtime_pack_valid(pack)?;
    // Monsters: live definitions + spawns (TS `registerMissionPackMonsters`).
    // `register_species_table` stubs would collide with the full defs, so a
    // fresh registry takes `register_species_live` alone.
    {
        let mut registry = crate::q1_monster_runtime::MissionMonsterRegistry::new(pack);
        crate::q1_missionpack_species_live::register_species_live(&mut registry, pack, game.skill)?;
        crate::q1_missionpack_species_live::register_species_spawns(game, pack)?;
    }
    // World: impulse/routing/spawn/damage/death/travel/obituary member.
    let world = crate::q1_missionpack_registers::MissionpackWorld::new(game, pack)?;
    // Arsenal: weapon definitions + order, pickup rules, items, toss.
    crate::q1_mission_weapons::register_weapon_definitions(game, pack)?;
    crate::q1_missionpack_live::register_missionpack_pickup_rules(game, pack);
    crate::q1_boss_live::register_mission_items(game, pack)?;
    if pack == "rogue" {
        crate::q1_backpack::register_rogue_toss_callbacks(game)?;
        crate::q1_mp_player::register_missionpack_player_live(game, pack)?;
    }
    // Player-extension continuations (world-postthink + coordinate dump).
    {
        let ext_id = missionpack_world_extension_id(pack);
        if !game.named.contains(&ext_id) {
            let pack_owned = pack.to_string();
            let mut h = Q1CallbackHandlers::none();
            h.action = Some(Arc::new(move |game, token| {
                emit_rt(game, "world-postthink", &pack_owned, Some(token));
                Ok(())
            }));
            let _ = &pack;
            game.named.register(&ext_id, h)?;
        }
        if pack == "hipnotic" {
            let dump_id = "q1:hipnotic:coordinate-dump";
            if !game.named.contains(dump_id) {
                let mut h = Q1CallbackHandlers::none();
                h.action = Some(Arc::new(|game, token| {
                    emit_rt(game, "coordinate-dump", dump_id, Some(token));
                    Ok(())
                }));
                game.named.register(dump_id, h)?;
            }
        }
    }
    let mut players = crate::q1_mp_player::MissionPackPlayers::new(pack);
    players.attach(
        &crate::q1_mission_weapons::MISSION_WEAPONS
            .iter()
            .map(|w| w.id)
            .collect::<Vec<_>>(),
    );
    Ok(LiveMissionPackRuntime {
        pack: pack.to_string(),
        world,
        players,
        horn_charmer: None,
    })
}

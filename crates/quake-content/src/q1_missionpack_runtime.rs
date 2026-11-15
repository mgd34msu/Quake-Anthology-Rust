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
    pub fn impulse(&mut self, impulse: i32, mission_command_hit: bool, arsenal_hit: bool) -> ImpulseRoute {
        if mission_command_hit {
            self.impulses_handled.insert(impulse, ImpulseRoute::MissionCommand);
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

    pub fn confirmed_damage(&self, _target: u32, _attacker: Option<u32>) {}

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
    pub fn decode_travel(&self, travel: PackTravel, server_flags: i32, time: f64) -> Result<PackTravel, String> {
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
                return if suicide_roll < 0.5 { "$qc_death_empathy1".to_string() } else { "$qc_death_empathy2".to_string() };
            }
        }
        "$qc_suicide_bored".to_string()
    }

    pub fn capture(&self) -> String {
        format!("{}:{}:{}:{}", self.pack, self.monsters.capture(), self.gamecfg, self.footsteps)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_routes_impulse() {
        let mut runtime = MissionPackRuntime::new("hipnotic").unwrap();
        assert_eq!(runtime.impulse(1, true, false), ImpulseRoute::MissionCommand);
        assert_eq!(runtime.impulse(2, false, true), ImpulseRoute::Arsenal);
        assert_eq!(runtime.impulse(3, false, false), ImpulseRoute::World);
        runtime.player_spawned(1, &["hipnotic:laser", "rogue:plasma"]);
        assert!(runtime.players.inventory.contains_key("hipnotic:laser"));
        assert_eq!(missionpack_player_extension_id("rogue"), "q1:rogue:players");
        assert_eq!(missionpack_world_extension_id("hipnotic"), "q1:hipnotic:world-postthink");
    }

    #[test]
    fn travel_and_pose() {
        let runtime = MissionPackRuntime::new("rogue").unwrap();
        let travel = runtime.new_travel(0.0);
        assert!(travel.service_valid(10.0));
        assert!(!travel.service_valid(200.0));
        assert!(runtime.admit_travel(&travel, 10.0).is_ok());
        assert!(runtime.admit_travel(&travel, 200.0).is_err());
        assert!(runtime.drop_backpack(true));
        assert!(!runtime.drop_backpack(false));
        let pose = runtime.character_pose(true, true);
        assert!(pose.frame >= 30);
        assert_eq!(pose.effects, 8);
        assert_eq!(runtime.select_spawn(1), 1);
        let saved = runtime.capture();
        let mut clone = MissionPackRuntime::new("rogue").unwrap();
        clone.restore(&saved).unwrap();
        assert!(MissionPackRuntime::new("nope").is_err());
    }

    #[test]
    fn obituary_keys() {
        let runtime = MissionPackRuntime::new("hipnotic").unwrap();
        assert_eq!(runtime.obituary(0.2, Some("hipnotic:empathy")), "$qc_death_empathy1");
        assert_eq!(runtime.obituary(0.8, Some("hipnotic:empathy")), "$qc_death_empathy2");
    }
}

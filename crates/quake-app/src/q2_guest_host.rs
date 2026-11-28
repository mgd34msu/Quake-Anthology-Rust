// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 guest host core.
//! Port of `createQ2GuestHostCore` from
//! `src/app/bootstrap/simulation/network-q2-guest-core.ts`: player
//! table, visibility and audience rules, slot allocation, command
//! dispatch, discovery, and cleanup lifecycle shared by classic and
//! rerelease guest worlds.

use std::collections::{HashMap, HashSet};

use quake_content::q2_player::{q2_userinfo, userinfo_get};
use quake_contracts::common::CommandDialect;
use quake_contracts::identity::{ActorId, ClientId};
use quake_contracts::math::Vec3;
use quake_contracts::scene::{BspChild, BspNode};
use quake_core::command_text::{tokenize_command, CommandTextMode};
use quake_core::cvars::{CvarRegistry, Q2CvarFlag};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Q2GuestDialect {
    Classic,
    Rerelease,
}

impl Q2GuestDialect {
    fn command_dialect(self) -> CommandDialect {
        match self {
            Self::Classic => CommandDialect::Q2Classic,
            Self::Rerelease => CommandDialect::Q2Rerelease,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2GuestVisibilityScope {
    Pvs,
    Phs,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Q2GuestAudience {
    Unicast {
        slot: i32,
    },
    Multicast {
        origin: Vec3,
        scope: Q2GuestAudienceScope,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2GuestAudienceScope {
    All,
    Phs,
    Pvs,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q2ApplicationPlayer {
    pub client: ClientId,
    pub actor: ActorId,
    pub source_entity: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q2GuestClient {
    pub slot: i32,
    pub userinfo: String,
}

pub trait Q2GuestWorld {
    fn clients(&self) -> Vec<Q2GuestClient>;

    fn is_retired(&self) -> bool;

    fn player_stats(&self, slot: i32) -> Vec<i64>;

    fn player_ping(&self, slot: i32) -> i64;

    fn entity_origin(&self, source_entity: i32) -> Vec3;

    fn command(&mut self, source_entity: i32, argv: &[String], args_text: &str);

    fn begin(&mut self, source_entity: i32);

    fn userinfo(&mut self, source_entity: i32, value: &str);
}

pub trait Q2GuestScene {
    fn point_leaf(&self, point: Vec3) -> u32;

    fn leaf_cluster(&self, leaf: u32) -> i32;

    fn leaf_area(&self, leaf: u32) -> i32;

    fn areas_connected(&self, first: i32, second: i32) -> bool;

    fn cluster_visible(&self, from: i32, to: i32, scope: Q2GuestVisibilityScope) -> bool;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q2GuestDiscoveryPlayer {
    pub score: i64,
    pub ping: i64,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q2GuestDiscoveryStatus {
    pub server_info: String,
    pub players: Vec<Q2GuestDiscoveryPlayer>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q2GuestDiscoveryInfo {
    pub name: String,
    pub map: String,
    pub players: usize,
    pub max_players: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q2GuestSourceWireReadiness {
    pub has_q2_bsp: bool,
    pub has_q2_movement: bool,
    pub has_q2_character: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Q2GuestSourceWireSupport {
    Supported,
    Unsupported { reasons: Vec<String> },
}

pub struct Q2GuestHostCore<W, S> {
    pub world: W,
    pub scene: S,
    pub cvars: CvarRegistry,
    pub geometry: Vec<BspNode>,
    pub max_clients: usize,
    pub map: String,
    pub dialect: Q2GuestDialect,
    players: HashMap<u32, Q2ApplicationPlayer>,
}

impl<W, S> Q2GuestHostCore<W, S>
where
    W: Q2GuestWorld,
    S: Q2GuestScene,
{
    pub fn new(
        world: W,
        scene: S,
        cvars: CvarRegistry,
        geometry: Vec<BspNode>,
        max_clients: usize,
        map: impl Into<String>,
        dialect: Q2GuestDialect,
    ) -> Self {
        Self {
            world,
            scene,
            cvars,
            geometry,
            max_clients,
            map: map.into(),
            dialect,
            players: HashMap::new(),
        }
    }

    pub fn players(&self) -> Vec<Q2ApplicationPlayer> {
        self.players.values().cloned().collect()
    }

    pub fn player_count(&self) -> usize {
        self.players.len()
    }

    pub fn register_player(&mut self, player: Q2ApplicationPlayer) {
        self.players.insert(player.client.slot(), player);
    }

    pub fn carried_player(&mut self, client: ClientId, actor: ActorId) -> Q2ApplicationPlayer {
        let player = Q2ApplicationPlayer {
            source_entity: client.slot() as i32 + 1,
            client,
            actor,
        };
        self.players.insert(player.client.slot(), player.clone());
        player
    }

    pub fn require_player(&self, player: &Q2ApplicationPlayer) -> Result<(), String> {
        let current = self
            .players
            .get(&player.client.slot())
            .ok_or_else(|| "Q2 guest network player is retired".to_string())?;
        if current.client != player.client || !current.actor.equals(&player.actor) {
            return Err("Q2 guest network player is retired".to_string());
        }
        Ok(())
    }

    pub fn headnode_visible(
        &self,
        headnode: i32,
        clusters: &[i32],
        scope: Q2GuestVisibilityScope,
    ) -> Result<bool, String> {
        let mut pending: Vec<BspChild> = vec![if headnode < 0 {
            BspChild::Leaf {
                index: (-1 - headnode) as u32,
            }
        } else {
            BspChild::Node {
                index: headnode as u32,
            }
        }];

        while let Some(child) = pending.pop() {
            match child {
                BspChild::Leaf { index } => {
                    let leaf_cluster = self.scene.leaf_cluster(index);
                    if clusters
                        .iter()
                        .any(|cluster| self.scene.cluster_visible(*cluster, leaf_cluster, scope))
                    {
                        return Ok(true);
                    }
                }
                BspChild::Node { index } => {
                    let node = self.geometry.get(index as usize).ok_or_else(|| {
                        "Guest visibility headnode is outside the shared BSP".to_string()
                    })?;
                    pending.extend(node.children);
                }
            }
        }
        Ok(false)
    }

    pub fn audience_includes(
        &self,
        player: &Q2ApplicationPlayer,
        audience: Q2GuestAudience,
    ) -> Result<bool, String> {
        self.require_player(player)?;
        match audience {
            Q2GuestAudience::Unicast { slot } => Ok(slot == player.source_entity),
            Q2GuestAudience::Multicast { origin, scope } => {
                if scope == Q2GuestAudienceScope::All {
                    return Ok(true);
                }
                let entity = self.world.entity_origin(player.source_entity);
                let from = self.scene.point_leaf(origin);
                let to = self.scene.point_leaf(entity);
                let from_area = self.scene.leaf_area(from);
                let to_area = self.scene.leaf_area(to);
                let from_cluster = self.scene.leaf_cluster(from);
                let to_cluster = self.scene.leaf_cluster(to);
                let visibility_scope = match scope {
                    Q2GuestAudienceScope::Phs => Q2GuestVisibilityScope::Phs,
                    Q2GuestAudienceScope::Pvs => Q2GuestVisibilityScope::Pvs,
                    Q2GuestAudienceScope::All => return Ok(true),
                };
                Ok(self.scene.areas_connected(from_area, to_area)
                    && self
                        .scene
                        .cluster_visible(from_cluster, to_cluster, visibility_scope))
            }
        }
    }

    pub fn free_slot(&self) -> Option<i32> {
        let occupied: HashSet<i32> = self
            .world
            .clients()
            .into_iter()
            .map(|client| client.slot - 1)
            .collect();
        (0..self.max_clients as i32).find(|slot| !occupied.contains(slot))
    }

    pub fn register_server_variables(&mut self, protocol: &str) {
        let server_info_archive = (Q2CvarFlag::ServerInfo as u32) | (Q2CvarFlag::Archive as u32);
        let server_info_no_set = (Q2CvarFlag::ServerInfo as u32) | (Q2CvarFlag::NoSet as u32);
        self.cvars
            .register("hostname", "noname", server_info_archive);
        self.cvars
            .register("protocol", protocol, server_info_no_set);
        self.cvars.set("protocol", protocol);
        let map = self.map.clone();
        self.cvars.register("mapname", &map, server_info_no_set);
        self.cvars.set("mapname", &map);
    }

    pub fn discovery_status(&self) -> Q2GuestDiscoveryStatus {
        Q2GuestDiscoveryStatus {
            server_info: self.server_info_string(),
            players: self
                .world
                .clients()
                .iter()
                .map(|client| Q2GuestDiscoveryPlayer {
                    score: self
                        .world
                        .player_stats(client.slot)
                        .get(14)
                        .copied()
                        .unwrap_or(0),
                    ping: self.world.player_ping(client.slot),
                    name: userinfo_get(&q2_userinfo(&client.userinfo), "name")
                        .unwrap_or("")
                        .to_string(),
                })
                .collect(),
        }
    }

    pub fn discovery_info(&self) -> Q2GuestDiscoveryInfo {
        Q2GuestDiscoveryInfo {
            name: self
                .cvars
                .get("hostname")
                .map(|read| read.value)
                .unwrap_or_default(),
            map: self.map.clone(),
            players: self.world.clients().len(),
            max_players: self.max_clients,
        }
    }

    pub fn supports_source_wire(
        &self,
        readiness: Q2GuestSourceWireReadiness,
    ) -> Q2GuestSourceWireSupport {
        let mut reasons = Vec::new();
        if !readiness.has_q2_bsp {
            reasons.push(
                "Original Quake II peers require Quake II BSP geometry; use local or unified presentation for foreign maps"
                    .to_string(),
            );
        }
        if !readiness.has_q2_movement {
            reasons.push("Guest native wire requires Q2 movement".to_string());
        }
        if !readiness.has_q2_character {
            reasons.push("Guest native wire requires Q2 character state".to_string());
        }
        if reasons.is_empty() {
            Q2GuestSourceWireSupport::Supported
        } else {
            Q2GuestSourceWireSupport::Unsupported { reasons }
        }
    }

    pub fn begin(&mut self, player: &Q2ApplicationPlayer) -> Result<(), String> {
        self.require_player(player)?;
        self.world.begin(player.source_entity);
        Ok(())
    }

    pub fn userinfo(&mut self, player: &Q2ApplicationPlayer, value: &str) -> Result<(), String> {
        self.require_player(player)?;
        self.world.userinfo(player.source_entity, value);
        Ok(())
    }

    pub fn command_text(&mut self, player: &Q2ApplicationPlayer, text: &str) -> Result<(), String> {
        self.require_player(player)?;
        let tokens = tokenize_command(
            text,
            self.dialect.command_dialect(),
            CommandTextMode::Source,
        );
        if !tokens.argv.is_empty() {
            self.world
                .command(player.source_entity, &tokens.argv, &tokens.args_text);
        }
        Ok(())
    }

    pub fn command(
        &mut self,
        player: &Q2ApplicationPlayer,
        name: &str,
        args: &[String],
    ) -> Result<(), String> {
        let mut parts = vec![name.to_string()];
        parts.extend(args.iter().cloned());
        self.command_text(player, &parts.join(" "))
    }

    pub fn disconnect<F, G>(
        &mut self,
        player: &Q2ApplicationPlayer,
        simulation_disconnect: F,
        close_client: G,
        extra: Option<Box<dyn FnOnce() -> Result<(), String>>>,
    ) -> Result<(), String>
    where
        F: FnOnce(&ActorId) -> Result<(), String>,
        G: FnOnce(&ClientId) -> Result<(), String>,
    {
        self.require_player(player)?;
        let mut failures = Vec::new();
        if !self.world.is_retired() {
            if let Err(error) = simulation_disconnect(&player.actor) {
                failures.push(error);
            }
        }
        if let Some(extra) = extra {
            if let Err(error) = extra() {
                failures.push(error);
            }
        }
        let _ = self.players.remove(&player.client.slot());
        if let Err(error) = close_client(&player.client) {
            failures.push(error);
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "Q2 guest client cleanup failed: {}",
                failures.join("; ")
            ))
        }
    }

    fn server_info_string(&self) -> String {
        self.cvars
            .get("hostname")
            .map(|read| read.value)
            .unwrap_or_default()
    }
}

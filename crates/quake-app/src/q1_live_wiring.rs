// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 live wiring: composition helpers that connect the BSP-backed world
//! hosts to the `Q1Foundation` map spawn and the `MonsterDriver` runtime,
//! plus the CTF travel restore application helper and typed adapters for
//! the audit-port sole-ref functions.
//!
//! The BSP-backed hosts are the real successors to the stub seam:
//!
//! * `Q1WorldHost` (`crate::q1_world_host::Q1WorldHost`) is the real
//!   `Q1FoundationHost` over the installed Q1 BSP (`quake-world` `BodyTable`
//!   + authority damage + BSP point/hull traces). Until `install_map`
//!   decodes a Q1 BSP it fails open for `visible` (`true`, no geometry to
//!   block) and fails closed for `ground_at` (named world-host error).
//! * `Q1MonsterWorldHost` (`crate::q1_monster_world_host::Q1MonsterWorldHost`)
//!   is the real `MonsterHost` over the same installed hull. Compared to
//!   `LiveMonsterHost` (`quake-content::q1_base_live::LiveMonsterHost`,
//!   stubbed `health: 0`, `visible: false`, `players: []`, movement no-ops)
//!   it provides real authority health, BSP traces, admitted players, and
//!   hull-step movement.
//!
//! The helpers below are the callables the runtime (`simulation_runtime.rs`,
//! owned by another worker and never edited here) can invoke to build a
//! live foundation without reimplementing the sync order. All helpers fail
//! closed with the wrapped error strings of the underlying calls; no helper
//! synthesizes success on missing input.
//!
//! Composition (single call, mirrors the orchestrator snippet in
//! `q1_world_host.rs` plus the monster-host sync):
//!
//! ```text
//! let (mut foundation, world, monster) =
//!     build_live_foundation(&bsp_bytes, "id1/maps/e2m2.bsp",
//!                         0xC0FFEE, 1, 0, 8)?;
//! world.sync_from_services(&foundation.game);
//! monster.sync_from_services(&foundation.game);
//! register_q1_precaches(&mut foundation.game.precaches,
//!                       "id1/maps/e2m2.bsp",
//!                       world_install.model_bounds.len().saturating_sub(1))?;
//! ```
//!
//! Monster stepping replaces the `LiveMonsterHost` register paths: the
//! `LiveMonsterWorldRegistry` below holds `Arc<Q1MonsterWorldHost>` and
//! drives `MonsterDriver` through it. The free-function adapters are lower
//! level and do not own the registry; the runtime may use either.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use quake_content::q1_addon_context::Q1AddonContext;
use quake_content::q1_addon_ctf_runtime::{register_ctf, Q1Ctf};
use quake_content::q1_base_live::{register_base_monster_callbacks, BaseMonsters};
use quake_content::q1_entity_services::{Q1EntityServices, Q1FoundationHost};
use quake_content::q1_monsters::{FrameStep, MonsterDriver, MonsterHost, SpawnOutcome};
use quake_content::q1_registration::register_foundation_callbacks;
use quake_content::q1_runtime::{Q1Foundation, Q1SpawnReport};

use crate::q1_monster_world_host::{Q1MonsterWorldHost, SharedMonsterHost};
use crate::q1_world_host::{register_q1_precaches, Q1WorldHost, Q1WorldInstall};
use crate::simulation_runtime::SharedSimulation;

// ---------------------------------------------------------------------------
// §1 Composition helpers: world + monster hosts, foundation spawn, precaches.
// ---------------------------------------------------------------------------

/// Host pair created for one live map: the foundation (`Q1FoundationHost`)
/// world host and the monster (`MonsterHost`) world host. Both share the
/// same decoded Q1 hull once `install_live_map` or `build_live_foundation`
/// runs. The host seeds are independent; pass the same seed when the
/// runtime wants both random streams to start from the same point.
#[derive(Clone)]
pub struct Q1LiveHosts {
    pub world: Arc<Q1WorldHost>,
    pub monster: Arc<Q1MonsterWorldHost>,
}

impl std::fmt::Debug for Q1LiveHosts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Q1LiveHosts")
            .field("world", &format!("{:p}", &*self.world))
            .field("monster", &format!("{:p}", &*self.monster))
            .finish()
    }
}

/// Decode `bsp_bytes` at `source`, install the hull into both hosts, and
/// return the `Q1WorldInstall` (`spawn_map` inputs + hull + map name).
/// Fails closed on empty / undecodable input with the same messages as
/// `install_map_bsp` (via `install_q1_map`).
pub fn install_live_map(
    world: &Arc<Q1WorldHost>,
    monster: &Arc<Q1MonsterWorldHost>,
    bsp_bytes: &[u8],
    source: &str,
) -> Result<Q1WorldInstall, String> {
    let install = world.install_map(bsp_bytes, source)?;
    monster.set_hull(install.hull.clone());
    Ok(install)
}

/// Create a fresh host pair with the given seeds (0 normalized nonzero,
/// same stream shape as `MockQ1Host` / `MockQ2Host`).
pub fn make_live_hosts(seed: u64) -> Q1LiveHosts {
    Q1LiveHosts {
        world: Arc::new(Q1WorldHost::new(seed)),
        monster: Arc::new(Q1MonsterWorldHost::new(seed)),
    }
}

/// Sync both hosts from the foundation services after `spawn_map`: publish
/// every spawned actor body into `BodyTable` (+ combat/armor/classname)
/// and copy the services clock into the monster host.
pub fn sync_live_hosts(
    world: &Q1WorldHost,
    monster: &Q1MonsterWorldHost,
    services: &Q1EntityServices,
) {
    world.sync_from_services(services);
    monster.sync_from_services(services);
}

/// Per-frame production sync: copy the services clock so
/// `MonsterHost::time` matches `Q1EntityServices.time`. Call after
/// `Q1EntityServices::step_time` each frame.
pub fn sync_live_time(monster: &Q1MonsterWorldHost, services: &Q1EntityServices) {
    monster.sync_time(services);
}

/// Build a live `Q1Foundation` over the world host: install the BSP hull
/// into both hosts, register foundation callbacks, create the foundation,
/// spawn the authored map, sync both hosts, and register precaches.
/// Returns `(foundation, world_host, monster_host, install)` so the caller
/// can keep the `Q1WorldInstall` for `spawn_map` provenance and precache
/// accounting.
pub fn build_live_foundation(
    bsp_bytes: &[u8],
    source: &str,
    seed: u64,
    skill: i32,
    deathmatch: i32,
    max_clients: u32,
) -> Result<
    (
        Q1Foundation,
        Arc<Q1WorldHost>,
        Arc<Q1MonsterWorldHost>,
        Q1WorldInstall,
    ),
    String,
> {
    let hosts = make_live_hosts(seed);
    let install = install_live_map(&hosts.world, &hosts.monster, bsp_bytes, source)?;
    let mut game = Q1EntityServices::with_host(hosts.world.clone().into_host());
    game.skill = skill;
    game.deathmatch = deathmatch;
    game.max_clients = max_clients;
    register_foundation_callbacks(&mut game)?;
    quake_content::q1_live::register_q1_live(&mut game)?;
    quake_content::q1_base_live::register_q1_base_live(&mut game)?;
    let mut foundation = Q1Foundation::new(game);
    foundation.spawn_map(&install.entities, &install.model_bounds, source)?;
    hosts.world.sync_from_services(&foundation.game);
    hosts.monster.sync_from_services(&foundation.game);
    let inline_models = install.model_bounds.len().saturating_sub(1);
    register_q1_precaches(&mut foundation.game.precaches, source, inline_models)?;
    Ok((foundation, hosts.world, hosts.monster, install))
}

/// Build a live `Q1Foundation` from an already-decoded entity lump (the
/// `install_map_entities` text leg): no BSP hull, so `visible` fails open
/// (`true`) and movement fails closed (no hull, no step) while the
/// foundation spawn path is identical to [`build_live_foundation`].
/// Hosts are still created and synced so monster and foundation bodies
/// mirror the entity list.
pub fn build_live_foundation_from_entities(
    entities_text: &str,
    model_bounds: &[([f64; 3], [f64; 3])],
    map: &str,
    seed: u64,
    skill: i32,
    deathmatch: i32,
    max_clients: u32,
) -> Result<
    (
        Q1Foundation,
        Arc<Q1WorldHost>,
        Arc<Q1MonsterWorldHost>,
        Q1SpawnReport,
    ),
    String,
> {
    let hosts = make_live_hosts(seed);
    let mut game = Q1EntityServices::with_host(hosts.world.clone().into_host());
    game.skill = skill;
    game.deathmatch = deathmatch;
    game.max_clients = max_clients;
    register_foundation_callbacks(&mut game)?;
    quake_content::q1_live::register_q1_live(&mut game)?;
    quake_content::q1_base_live::register_q1_base_live(&mut game)?;
    let mut foundation = Q1Foundation::new(game);
    let parsed = quake_formats::parse_q1_entities(entities_text)?;
    let report = foundation.spawn_map(&parsed, model_bounds, map)?;
    hosts.world.sync_from_services(&foundation.game);
    hosts.monster.sync_from_services(&foundation.game);
    Ok((foundation, hosts.world, hosts.monster, report))
}

/// Rewrite the services host in place (attach a world host to an existing
/// services instance without rebuilding the foundation). Useful when the
/// runtime already holds `Q1EntityServices` and wants the BSP host seam
/// without a respawn: decode installs the hull, the host handle is
/// swapped, and both hosts resync from the current entity list.
pub fn attach_world_host_to_services(
    game: &mut Q1EntityServices,
    world: &Arc<Q1WorldHost>,
    monster: &Arc<Q1MonsterWorldHost>,
    bsp_bytes: &[u8],
    source: &str,
) -> Result<Q1WorldInstall, String> {
    let install = install_live_map(world, monster, bsp_bytes, source)?;
    game.host = world.clone().into_host() as Arc<dyn Q1FoundationHost>;
    world.sync_from_services(game);
    monster.sync_from_services(game);
    Ok(install)
}

// ---------------------------------------------------------------------------
// §2 MonsterDriver adapters: `LiveMonsterHost` replaced by `Q1MonsterWorldHost`.
//
// The content crate registers base-monster callbacks over `LiveMonsterHost`
// (stubbed health/visible/players/movement). These adapters drive the same
// `MonsterDriver` surface through `Q1MonsterWorldHost` so the runtime can
// step monsters with real BSP health, traces, and movement.
// ---------------------------------------------------------------------------

/// Registry of live monster drivers backed by the world hosts.
/// Mirrors `BaseMonsters` (`Q1Creatures.monsters`) but the host is
/// `Arc<Q1MonsterWorldHost>` instead of `LiveMonsterHost`. The runtime
/// owns one registry per live map and steps it by token.
pub struct LiveMonsterWorldRegistry {
    /// Monster host handle. `MonsterDriver` takes `&mut H: MonsterHost`;
    /// callers wrap a clone in `SharedMonsterHost`, which delegates to
    /// the host's interior-mutable methods.
    pub host: Arc<Q1MonsterWorldHost>,
    pub drivers: HashMap<u64, MonsterDriver>,
    pub prefix: String,
}

impl std::fmt::Debug for LiveMonsterWorldRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveMonsterWorldRegistry")
            .field("host", &format!("{:p}", &*self.host))
            .field("drivers", &self.drivers.len())
            .field("prefix", &self.prefix)
            .finish()
    }
}

impl LiveMonsterWorldRegistry {
    /// New registry for the given callback prefix (`"base"` in TS `Q1Creatures`).
    pub fn new(host: Arc<Q1MonsterWorldHost>, prefix: &str) -> Self {
        LiveMonsterWorldRegistry {
            host,
            drivers: HashMap::new(),
            prefix: prefix.to_string(),
        }
    }

    /// Monster spawn (`Q1Creatures::registerSpecies` + `BaseMonster::spawn`,
    /// world-host leg). Creates the driver for `token` and runs its initial
    /// spawn through the world host; the entity's monster fields are
    /// mirrored back into `Q1EntityServices` exactly as
    /// `BaseMonsters::spawn_monster` does.
    pub fn spawn_monster(&mut self, game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
        let classname = game.classname(token);
        let origin = game
            .entity(token)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        let slot = game.entity(token).map(|e| e.slot).unwrap_or(0);
        let mut driver = MonsterDriver::new(slot, &classname, origin, &self.prefix)?;
        driver.skill = game.skill;
        driver.edition_rerelease = game.edition_rerelease;
        let spawnflags = game.entity(token).map(|e| e.spawnflags as i32).unwrap_or(0);
        if driver.species == "zombie" && (spawnflags & 1) != 0 {
            driver.movement_flags |= 1;
        }
        game.total_monsters += driver.total_monsters_count();
        let mut host_guard = SharedMonsterHost(self.host.clone_for_driver());
        let _ = driver.spawn(&mut host_guard);
        if let Some(actor) = game.entity_mut(token) {
            actor.monster_species = Some(driver.species.clone());
            actor.monster_mode = driver.state.mode.clone();
            actor.max_health = driver.health;
            actor.model = format!("progs/{}.mdl", driver.spec().model);
            actor.solid = "slidebox".to_string();
            actor.movement = driver.movement.clone();
            actor.damageable = driver.damageable;
        }
        self.drivers.insert(token, driver);
        Ok(())
    }

    /// Drain finished finale pendings into the services (the
    /// `consume_finale_pending` leg of `Q1Base`).
    pub fn consume_finale_pending(
        &mut self,
        token: u64,
        edition_classic: bool,
    ) -> Option<quake_content::q1_base_monsters::FinaleOutcome> {
        let driver = self.drivers.get_mut(&token)?;
        let mut provider = quake_content::q1_base_monsters::BaseProviderState::default();
        provider.consume_finale_pending(driver, edition_classic)
    }

    /// `monster_frame`: play the driver's next frame.
    pub fn frame(&mut self, game: &mut Q1EntityServices, token: u64) -> Result<FrameStep, String> {
        let mut driver = self.drivers.remove(&token).ok_or_else(|| {
            format!(
                "Missing Q1 monster controller for {}",
                game.classname(token)
            )
        })?;
        let next = driver.next_frame.clone();
        let classic = !game.edition_rerelease;
        let mut host_guard = SharedMonsterHost(self.host.clone_for_driver());
        let step = driver.play(&mut host_guard, &next, classic)?;
        if let Some(actor) = game.entity_mut(token) {
            actor.monster_mode = driver.state.mode.clone();
            actor.monster_enemy = driver.state.enemy.map(|e| e as u64);
        }
        self.drivers.insert(token, driver);
        Ok(step)
    }

    /// `monster_route`: `update_route` + ideal-yaw facing.
    pub fn route(&mut self, game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
        let mut driver = self.drivers.remove(&token).ok_or_else(|| {
            format!(
                "Missing Q1 monster controller for {}",
                game.classname(token)
            )
        })?;
        let route = if driver.state.path.is_empty() {
            None
        } else {
            game.find(&driver.state.path)
                .into_iter()
                .next()
                .map(|t| t as u32)
        };
        let mut host_guard = SharedMonsterHost(self.host.clone_for_driver());
        driver.update_route(&mut host_guard, route);
        if let Some(goal) = route {
            let target_origin = game
                .entity(goal as u64)
                .map(|e| e.origin)
                .unwrap_or([0.0; 3]);
            let my_origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]);
            let delta = [
                target_origin[0] - my_origin[0],
                target_origin[1] - my_origin[1],
                target_origin[2] - my_origin[2],
            ];
            driver.ideal_yaw = quake_content::q1_types::yaw_for(delta);
        }
        self.drivers.insert(token, driver);
        Ok(())
    }

    /// `monster_start`: spawn -> start lifecycle (droptofloor + stand/walk).
    pub fn start(&mut self, game: &mut Q1EntityServices, token: u64) -> Result<(), String> {
        let mut driver = self.drivers.remove(&token).ok_or_else(|| {
            format!(
                "Missing Q1 monster controller for {}",
                game.classname(token)
            )
        })?;
        let path = driver.state.path.clone();
        let path_corner = if path.is_empty() {
            false
        } else {
            game.find(&path)
                .into_iter()
                .next()
                .map(|t| game.classname(t) == "path_corner")
                .unwrap_or(false)
        };
        let mut host_guard = SharedMonsterHost(self.host.clone_for_driver());
        driver.start(&mut host_guard, path_corner);
        if let Some(actor) = game.entity_mut(token) {
            actor.attack_finished = driver.state.attack_finished;
            actor.damageable = driver.damageable;
            actor.monster_mode = driver.state.mode.clone();
        }
        self.drivers.insert(token, driver);
        Ok(())
    }

    /// `monster_stand`: stand frame.
    pub fn stand(&mut self, game: &mut Q1EntityServices, token: u64) -> Result<FrameStep, String> {
        let mut driver = self.drivers.remove(&token).ok_or_else(|| {
            format!(
                "Missing Q1 monster controller for {}",
                game.classname(token)
            )
        })?;
        let stand = driver.spec().stand.to_string();
        let classic = !game.edition_rerelease;
        let mut host_guard = SharedMonsterHost(self.host.clone_for_driver());
        let step = driver.play(&mut host_guard, &stand, classic)?;
        self.drivers.insert(token, driver);
        Ok(step)
    }

    /// `monster_found`: when an enemy is set, run `found`.
    pub fn found(
        &mut self,
        game: &mut Q1EntityServices,
        token: u64,
    ) -> Result<Option<FrameStep>, String> {
        let mut driver = self.drivers.remove(&token).ok_or_else(|| {
            format!(
                "Missing Q1 monster controller for {}",
                game.classname(token)
            )
        })?;
        if let Some(enemy) = driver.state.enemy {
            let mut host_guard = SharedMonsterHost(self.host.clone_for_driver());
            let step = driver.found(&mut host_guard, enemy);
            if let Some(actor) = game.entity_mut(token) {
                actor.monster_enemy = Some(enemy as u64);
                actor.monster_mode = driver.state.mode.clone();
            }
            self.drivers.insert(token, driver);
            Ok(Some(step))
        } else {
            self.drivers.insert(token, driver);
            Ok(None)
        }
    }

    /// `monster_pain`: pain + nightmare +5 extend (world-host health).
    pub fn pain(
        &mut self,
        game: &mut Q1EntityServices,
        token: u64,
        attacker: Option<u64>,
        damage: f64,
    ) -> Result<Option<String>, String> {
        let mut driver = self.drivers.remove(&token).ok_or_else(|| {
            format!(
                "Missing Q1 monster controller for {}",
                game.classname(token)
            )
        })?;
        let attacker_u32 = attacker.map(|a| a as u32);
        let skill = game.skill;
        let time_now = game.time;
        let mut host_guard = SharedMonsterHost(self.host.clone_for_driver());
        let pain = driver.pain(&mut host_guard, attacker_u32, damage, skill);
        if skill == 3 {
            driver.state.pain_finished = quake_content::q1_entity::f(time_now + 5.0);
            if let Some(actor) = game.entity_mut(token) {
                actor.fields.insert(
                    "painFinished".to_string(),
                    format!("{}", driver.state.pain_finished),
                );
            }
        }
        self.drivers.insert(token, driver);
        Ok(pain)
    }

    /// `monster_die`: `die(attacker)` through the world host.
    pub fn die(
        &mut self,
        game: &mut Q1EntityServices,
        token: u64,
        attacker: Option<u64>,
    ) -> Result<Option<String>, String> {
        let mut driver = self.drivers.remove(&token).ok_or_else(|| {
            format!(
                "Missing Q1 monster controller for {}",
                game.classname(token)
            )
        })?;
        let attacker_u32 = attacker.map(|a| a as u32);
        let mut host_guard = SharedMonsterHost(self.host.clone_for_driver());
        let mut gib = Vec::new();
        let die = driver.die(&mut host_guard, attacker_u32, &mut |kind| {
            gib.push(kind.to_string());
        });
        let _ = gib;
        self.drivers.insert(token, driver);
        Ok(die)
    }

    /// `monster_use`: mission-use gate else pickup-player found schedule.
    pub fn use_monster(
        &mut self,
        game: &mut Q1EntityServices,
        token: u64,
        activator: Option<u64>,
    ) -> Result<(), String> {
        let mut driver = self.drivers.remove(&token).ok_or_else(|| {
            format!(
                "Missing Q1 monster controller for {}",
                game.classname(token)
            )
        })?;
        if driver.state.enemy.is_some() {
            self.drivers.insert(token, driver);
            return Ok(());
        }
        let Some(act) = activator else {
            self.drivers.insert(token, driver);
            return Ok(());
        };
        if !game.host.is_player(act) {
            self.drivers.insert(token, driver);
            return Ok(());
        }
        driver.state.enemy = Some(act as u32);
        let found_name = format!("{}:monster_found", self.prefix);
        game.schedule(token, 0.1, &found_name);
        self.drivers.insert(token, driver);
        Ok(())
    }

    /// `boss_awake`: boss riser through the world host.
    pub fn boss_awake(
        &mut self,
        game: &mut Q1EntityServices,
        token: u64,
        activator: Option<u64>,
    ) -> Result<(), String> {
        let mut driver = self.drivers.remove(&token).ok_or_else(|| {
            format!(
                "Missing Q1 monster controller for {}",
                game.classname(token)
            )
        })?;
        let skill = game.skill;
        let boss_health = if skill == 0 { 1.0 } else { 3.0 };
        if let Some(actor) = game.entity_mut(token) {
            actor.max_health = boss_health;
            actor.damageable = true;
        }
        let mut host_guard = SharedMonsterHost(self.host.clone_for_driver());
        driver.boss_missile(&mut host_guard, [0.0, 0.0, 0.0]);
        let _ = activator;
        self.drivers.insert(token, driver);
        Ok(())
    }

    /// `monster_jump_touch`: delegate to the driver via the world host.
    pub fn jump_touch(
        &mut self,
        _game: &mut Q1EntityServices,
        token: u64,
        other: u32,
    ) -> Result<(), String> {
        let mut driver = self
            .drivers
            .remove(&token)
            .ok_or_else(|| "Missing Q1 monster controller for token".to_string())?;
        let mut host_guard = SharedMonsterHost(self.host.clone_for_driver());
        driver.monster_jump_touch(&mut host_guard, other);
        self.drivers.insert(token, driver);
        Ok(())
    }

    /// Snapshot the drivers map (runtime-owned; no cloning of host state).
    pub fn drivers(&self) -> &HashMap<u64, MonsterDriver> {
        &self.drivers
    }
}

fn _assert_world_host_is_monster_host(_host: &Q1MonsterWorldHost) -> &dyn MonsterHost {
    _host
}

// Lower-level free-function adapters (no registry): create a driver for
// `slot`/`classname`/`origin` and run one `MonsterHost` step through the
// world host. Each mirrors the method of the same name on
// [`LiveMonsterWorldRegistry`] for runtimes that content-manage drivers
// themselves.

/// Spawn outcome for a fresh driver (see `MonsterDriver::spawn`).
pub fn spawn_driver_with_world_host(
    host: &Arc<Q1MonsterWorldHost>,
    slot: u32,
    classname: &str,
    origin: [f64; 3],
    prefix: &str,
) -> Result<(MonsterDriver, SpawnOutcome), String> {
    let mut driver = MonsterDriver::new(slot, classname, origin, prefix)?;
    let mut host_guard = SharedMonsterHost(host.clone_for_driver());
    let outcome = driver.spawn(&mut host_guard);
    Ok((driver, outcome))
}

/// Play `frame` through the world host (the `play` step, classic when
/// `edition_classic`).
pub fn play_driver_with_world_host(
    host: &Arc<Q1MonsterWorldHost>,
    driver: &mut MonsterDriver,
    frame: &str,
    edition_classic: bool,
) -> Result<FrameStep, String> {
    let mut host_guard = SharedMonsterHost(host.clone_for_driver());
    driver.play(&mut host_guard, frame, edition_classic)
}

/// Run `found(target)` through the world host.
pub fn found_driver_with_world_host(
    host: &Arc<Q1MonsterWorldHost>,
    driver: &mut MonsterDriver,
    target: u32,
) -> FrameStep {
    let mut host_guard = SharedMonsterHost(host.clone_for_driver());
    driver.found(&mut host_guard, target)
}

/// Run `pain` through the world host.
pub fn pain_driver_with_world_host(
    host: &Arc<Q1MonsterWorldHost>,
    driver: &mut MonsterDriver,
    attacker: Option<u32>,
    damage: f64,
    skill: i32,
) -> Option<String> {
    let mut host_guard = SharedMonsterHost(host.clone_for_driver());
    driver.pain(&mut host_guard, attacker, damage, skill)
}

/// Run `die` through the world host. `on_gib` receives the gib model names.
pub fn die_driver_with_world_host(
    host: &Arc<Q1MonsterWorldHost>,
    driver: &mut MonsterDriver,
    attacker: Option<u32>,
    on_gib: &mut impl FnMut(&str),
) -> Option<String> {
    let mut host_guard = SharedMonsterHost(host.clone_for_driver());
    driver.die(&mut host_guard, attacker, on_gib)
}

/// Run `start(path_corner)` through the world host.
pub fn start_driver_with_world_host(
    host: &Arc<Q1MonsterWorldHost>,
    driver: &mut MonsterDriver,
    path_corner: bool,
) {
    let mut host_guard = SharedMonsterHost(host.clone_for_driver());
    driver.start(&mut host_guard, path_corner)
}

/// Run `update_route` through the world host.
pub fn update_route_with_world_host(
    host: &Arc<Q1MonsterWorldHost>,
    driver: &mut MonsterDriver,
    route: Option<u32>,
) {
    let mut host_guard = SharedMonsterHost(host.clone_for_driver());
    driver.update_route(&mut host_guard, route)
}

/// Register the live monster callbacks with the world host (the
/// `registerMonsterCallbacks` subset backed by `Q1MonsterWorldHost`).
/// The callbacks close over `Arc<Q1MonsterWorldHost>` and the shared
/// `drivers` map, so they never touch `LiveMonsterHost`. `prefix` is the
/// TS callback prefix (`"base"`); callback names are formatted as
/// `{prefix}:monster_*`. Mirrors `register_base_monster_callbacks` shape
/// but with world-host drivers. For the canonical content-hosted path,
/// prefer [`LiveMonsterWorldRegistry`]; this entry point is for runtimes
/// that already own a `HashMap` of drivers.
pub fn register_monster_world_callbacks(
    game: &mut Q1EntityServices,
    host: Arc<Q1MonsterWorldHost>,
    prefix: &str,
    drivers: Arc<Mutex<HashMap<u64, MonsterDriver>>>,
) -> Result<(), String> {
    let monster_frame = format!("{prefix}:monster_frame");
    let monster_route = format!("{prefix}:monster_route");
    let monster_start = format!("{prefix}:monster_start");
    let monster_stand = format!("{prefix}:monster_stand");
    let monster_found = format!("{prefix}:monster_found");
    let monster_pain = format!("{prefix}:monster_pain");
    let monster_die = format!("{prefix}:monster_die");
    let monster_use = format!("{prefix}:monster_use");
    let boss_awake = format!("{prefix}:boss_awake");
    let monster_jump = format!("{prefix}:monster_jump_touch");

    {
        let mut h = quake_content::q1_callbacks::Q1CallbackHandlers::none();
        let m = drivers.clone();
        let host_c = host.clone();
        h.action = Some(Arc::new(move |game, token| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.remove(&token) else {
                return Err(format!(
                    "Missing Q1 monster controller for {}",
                    game.classname(token)
                ));
            };
            let next = driver.next_frame.clone();
            let classic = !game.edition_rerelease;
            let mut host_guard = SharedMonsterHost(host_c.clone_for_driver());
            let _ = driver.play(&mut host_guard, &next, classic);
            if let Some(actor) = game.entity_mut(token) {
                actor.monster_mode = driver.state.mode.clone();
                actor.monster_enemy = driver.state.enemy.map(|e| e as u64);
            }
            guard.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_frame, h)?;
    }
    {
        let mut h = quake_content::q1_callbacks::Q1CallbackHandlers::none();
        let m = drivers.clone();
        let host_c = host.clone();
        h.action = Some(Arc::new(move |game, token| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.remove(&token) else {
                return Err(format!(
                    "Missing Q1 monster controller for {}",
                    game.classname(token)
                ));
            };
            let route = if driver.state.path.is_empty() {
                None
            } else {
                game.find(&driver.state.path)
                    .into_iter()
                    .next()
                    .map(|t| t as u32)
            };
            let mut host_guard = SharedMonsterHost(host_c.clone_for_driver());
            driver.update_route(&mut host_guard, route);
            if let Some(goal) = route {
                let target_origin = game
                    .entity(goal as u64)
                    .map(|e| e.origin)
                    .unwrap_or([0.0; 3]);
                let my_origin = game.entity(token).map(|e| e.origin).unwrap_or([0.0; 3]);
                let delta = [
                    target_origin[0] - my_origin[0],
                    target_origin[1] - my_origin[1],
                    target_origin[2] - my_origin[2],
                ];
                driver.ideal_yaw = quake_content::q1_types::yaw_for(delta);
            }
            guard.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_route, h)?;
    }
    {
        let mut h = quake_content::q1_callbacks::Q1CallbackHandlers::none();
        let m = drivers.clone();
        let host_c = host.clone();
        h.action = Some(Arc::new(move |game, token| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.remove(&token) else {
                return Err(format!(
                    "Missing Q1 monster controller for {}",
                    game.classname(token)
                ));
            };
            let path = driver.state.path.clone();
            let path_corner = if path.is_empty() {
                false
            } else {
                game.find(&path)
                    .into_iter()
                    .next()
                    .map(|t| game.classname(t) == "path_corner")
                    .unwrap_or(false)
            };
            let mut host_guard = SharedMonsterHost(host_c.clone_for_driver());
            driver.start(&mut host_guard, path_corner);
            if let Some(actor) = game.entity_mut(token) {
                actor.attack_finished = driver.state.attack_finished;
                actor.damageable = driver.damageable;
                actor.monster_mode = driver.state.mode.clone();
            }
            guard.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_start, h)?;
    }
    {
        let mut h = quake_content::q1_callbacks::Q1CallbackHandlers::none();
        let m = drivers.clone();
        let host_c = host.clone();
        h.action = Some(Arc::new(move |game, token| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.remove(&token) else {
                return Err(format!(
                    "Missing Q1 monster controller for {}",
                    game.classname(token)
                ));
            };
            let stand = driver.spec().stand.to_string();
            let classic = !game.edition_rerelease;
            let mut host_guard = SharedMonsterHost(host_c.clone_for_driver());
            let _ = driver.play(&mut host_guard, &stand, classic);
            guard.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_stand, h)?;
    }
    {
        let mut h = quake_content::q1_callbacks::Q1CallbackHandlers::none();
        let m = drivers.clone();
        let host_c = host.clone();
        h.action = Some(Arc::new(move |game, token| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.remove(&token) else {
                return Err(format!(
                    "Missing Q1 monster controller for {}",
                    game.classname(token)
                ));
            };
            if let Some(enemy) = driver.state.enemy {
                let mut host_guard = SharedMonsterHost(host_c.clone_for_driver());
                let _ = driver.found(&mut host_guard, enemy);
                if let Some(actor) = game.entity_mut(token) {
                    actor.monster_enemy = Some(enemy as u64);
                    actor.monster_mode = driver.state.mode.clone();
                }
            }
            guard.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_found, h)?;
    }
    {
        let mut h = quake_content::q1_callbacks::Q1CallbackHandlers::none();
        let m = drivers.clone();
        let host_c = host.clone();
        h.pain = Some(Arc::new(
            move |game, token, attacker: Option<u64>, damage: f64| {
                let mut guard = m.lock().unwrap();
                let Some(mut driver) = guard.remove(&token) else {
                    return Err(format!(
                        "Missing Q1 monster controller for {}",
                        game.classname(token)
                    ));
                };
                let attacker_u32 = attacker.map(|a| a as u32);
                let skill = game.skill;
                let time_now = game.time;
                let mut host_guard = SharedMonsterHost(host_c.clone_for_driver());
                let _ = driver.pain(&mut host_guard, attacker_u32, damage, skill);
                if skill == 3 {
                    driver.state.pain_finished = quake_content::q1_entity::f(time_now + 5.0);
                    if let Some(actor) = game.entity_mut(token) {
                        actor.fields.insert(
                            "painFinished".to_string(),
                            format!("{}", driver.state.pain_finished),
                        );
                    }
                }
                guard.insert(token, driver);
                Ok(())
            },
        ));
        game.named.register(&monster_pain, h)?;
    }
    {
        let mut h = quake_content::q1_callbacks::Q1CallbackHandlers::none();
        let m = drivers.clone();
        let host_c = host.clone();
        h.die = Some(Arc::new(move |game, token, attacker: Option<u64>| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.remove(&token) else {
                return Err(format!(
                    "Missing Q1 monster controller for {}",
                    game.classname(token)
                ));
            };
            let attacker_u32 = attacker.map(|a| a as u32);
            let mut host_guard = SharedMonsterHost(host_c.clone_for_driver());
            let _ = driver.die(&mut host_guard, attacker_u32, &mut |_| {});
            guard.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_die, h)?;
    }
    {
        let mut h = quake_content::q1_callbacks::Q1CallbackHandlers::none();
        let m = drivers.clone();
        let prefix_s = prefix.to_string();
        h.use_ = Some(Arc::new(
            move |game, token, _other, activator: Option<u64>| {
                let mut guard = m.lock().unwrap();
                let Some(mut driver) = guard.remove(&token) else {
                    return Err(format!(
                        "Missing Q1 monster controller for {}",
                        game.classname(token)
                    ));
                };
                if driver.state.enemy.is_some() {
                    guard.insert(token, driver);
                    return Ok(());
                }
                let Some(act) = activator else {
                    guard.insert(token, driver);
                    return Ok(());
                };
                if !game.host.is_player(act) {
                    guard.insert(token, driver);
                    return Ok(());
                }
                driver.state.enemy = Some(act as u32);
                let found_name = format!("{prefix_s}:monster_found");
                game.schedule(token, 0.1, &found_name);
                guard.insert(token, driver);
                Ok(())
            },
        ));
        game.named.register(&monster_use, h)?;
    }
    {
        let mut h = quake_content::q1_callbacks::Q1CallbackHandlers::none();
        let m = drivers.clone();
        let host_c = host.clone();
        h.use_ = Some(Arc::new(
            move |game, token, _other, activator: Option<u64>| {
                let mut guard = m.lock().unwrap();
                let Some(mut driver) = guard.remove(&token) else {
                    return Err(format!(
                        "Missing Q1 monster controller for {}",
                        game.classname(token)
                    ));
                };
                let skill = game.skill;
                let boss_health = if skill == 0 { 1.0 } else { 3.0 };
                if let Some(actor) = game.entity_mut(token) {
                    actor.max_health = boss_health;
                    actor.damageable = true;
                }
                let mut host_guard = SharedMonsterHost(host_c.clone_for_driver());
                driver.boss_face(&mut host_guard);
                let _ = activator;
                guard.insert(token, driver);
                Ok(())
            },
        ));
        game.named.register(&boss_awake, h)?;
    }
    {
        let mut h = quake_content::q1_callbacks::Q1CallbackHandlers::none();
        let m = drivers.clone();
        let host_c = host.clone();
        h.touch = Some(Arc::new(move |game, token, other, _n| {
            let mut guard = m.lock().unwrap();
            let Some(mut driver) = guard.remove(&token) else {
                return Err(format!(
                    "Missing Q1 monster controller for {}",
                    game.classname(token)
                ));
            };
            let other_u32 = other as u32;
            let mut host_guard = SharedMonsterHost(host_c.clone_for_driver());
            driver.monster_jump_touch(&mut host_guard, other_u32);
            guard.insert(token, driver);
            Ok(())
        }));
        game.named.register(&monster_jump, h)?;
    }
    Ok(())
}

/// Thin adapter that rebuilds the legacy `BaseMonsters` path when the
/// caller still owns a `BaseMonsters` instance: re-registering the same
/// prefix is idempotent-safe via the registry's own names.
pub fn register_legacy_base_monsters_adapter(
    game: &mut Q1EntityServices,
    monsters: Arc<Mutex<BaseMonsters>>,
) -> Result<(), String> {
    register_base_monster_callbacks(game, monsters)
}

// ---------------------------------------------------------------------------
// §3 CTF travel restore application helper.
//
// TS `ctf/travel.ts` restore: set lastteam/status/access, apply team color
// when not `startMap`. The content crate's `restore_ctf_travel_bytes`
// (over `Q1AddonContext`) is the byte-level leg. The helpers below are the
// application-level callable the runtime uses on `admitTravel` /
// `applySharedTravelOnce`: snapshot -> encode -> admit -> restore -> sync.
// ---------------------------------------------------------------------------

/// Snapshot the CTF travel bytes for `actor` at this moment (the
/// `captureTravel` leg): `lastTeam`/`status`/`access` for the
/// `q1:ctf:travel` namespace. `start_map`/`observer` implement the TS
/// `health>0 && (startMap||observer) ? -1 : lastteam` gate via
/// `ctf_capture_last_team`.
pub fn snapshot_ctf_travel(
    ctx: &quake_content::q1_addon_context::Q1AddonContext,
    game: &Q1EntityServices,
    actor: u64,
    start_map: bool,
    observer: bool,
) -> Vec<u8> {
    quake_content::q1_addon_ctf_travel::capture_ctf_travel_bytes(
        ctx, game, actor, start_map, observer,
    )
}

/// Human-readable snapshot of the same CTF travel bytes (decode without
/// applying) for diagnostics and checkpoint inspection.
pub fn peek_ctf_travel(bytes: &[u8]) -> Result<(i32, i64, i64), String> {
    quake_content::q1_addon_ctf_travel::decode_ctf_travel(bytes)
}

/// Apply decoded CTF travel bytes to the live player (the `restoreTravel`
/// leg): set `ctf.lastteam`/`ctf.status`/`ctf.access` and, when not
/// `start_map`, emit the team traits + colors for the restored color.
pub fn apply_ctf_travel_restore(
    ctx: &mut quake_content::q1_addon_context::Q1AddonContext,
    game: &mut Q1EntityServices,
    actor: u64,
    bytes: &[u8],
    start_map: bool,
) -> Result<(), String> {
    quake_content::q1_addon_ctf_travel::restore_ctf_travel_bytes(ctx, game, actor, bytes, start_map)
}

/// Full admission helper: apply the base `Q1TravelState` equipment reset
/// (`admitQ1Travel`) and then the CTF extension bytes. This is the one
/// callable the runtime levelling path needs after a level change when the
/// destination program is `q1:ctf`: it replaces the three separate calls
/// (`decode` + `admit` + `restore`) with one ordered, fail-closed step.
/// `travel` is the base equipment state already decoded for the CTF
/// program (`newQ1CtfTravel`/`decodeQ1CtfTravel`); `ctf_bytes` is the
/// `q1:ctf:travel` extension payload captured at the source map, if any.
pub fn admit_ctf_travel_player(
    game: &mut Q1EntityServices,
    ctx: &mut quake_content::q1_addon_context::Q1AddonContext,
    actor: u64,
    travel: &quake_content::q1_travel::LiveTravelState,
    ctf_bytes: Option<&[u8]>,
    start_map: bool,
) -> Result<(), String> {
    quake_content::q1_travel::admit_q1_travel_live(game, actor, travel)?;
    if let Some(bytes) = ctf_bytes {
        apply_ctf_travel_restore(ctx, game, actor, bytes, start_map)?;
    }
    Ok(())
}

/// Decode the incoming `Q1TravelState` for the CTF program before admission
/// (the `decodeQ1CtfTravel` leg): when `start_map`, equipment is reset but
/// extensions survive; otherwise the incoming state passes through.
pub fn decode_ctf_travel_state_for_admission(
    game: &Q1EntityServices,
    state: quake_content::q1_travel::LiveTravelState,
    teamplay: i32,
    native_grapple_enabled: bool,
) -> quake_content::q1_travel::LiveTravelState {
    quake_content::q1_addon_ctf_travel::decode_q1_ctf_travel_live(
        game,
        state,
        teamplay,
        native_grapple_enabled,
    )
}

/// Build the fresh CTF travel state for a new admit (`newQ1CtfTravel`)
/// without touching the owning actor.
pub fn fresh_ctf_travel_state(
    game: &Q1EntityServices,
    teamplay: i32,
    native_grapple_enabled: bool,
) -> quake_content::q1_travel::LiveTravelState {
    quake_content::q1_addon_ctf_travel::new_q1_ctf_travel_live(
        game,
        teamplay,
        native_grapple_enabled,
    )
}

// ---------------------------------------------------------------------------
// §4 Audit-port sole-ref typed adapters.
//
// Each adapter is a typed wrapper over one sole-ref
// `quake_content::q1_audit_port` function: the original signatures use raw
// `bool`/`i64`/`&str` that leave the caller's intent unchecked at the
// runtime boundary, and most have zero external references (meaning no
// caller had yet wired them). The adapters expose named fields, enums, and
// builders so `simulation_runtime` can call them without string/bool
// literals scattered across the composition.
// ---------------------------------------------------------------------------

/// Prompt-support discriminant for `showTeamPrompt` (`addons/ctf/teams.ts`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum TeamPromptSupport {
    /// Prompt-supported host: `$qc_ctf_intro` dialog with impulses.
    PromptSupported,
    /// Legacy host: plain Welcome text.
    Legacy,
}

impl TeamPromptSupport {
    pub fn as_bool(self) -> bool {
        matches!(self, TeamPromptSupport::PromptSupported)
    }
}

/// Typed request for `show_team_prompt`.
#[derive(Copy, Clone, Debug)]
pub struct TeamPromptRequest {
    pub support: TeamPromptSupport,
    pub actor: u64,
}

impl TeamPromptRequest {
    pub fn new(support: TeamPromptSupport, actor: u64) -> Self {
        Self { support, actor }
    }

    pub fn show(self, game: &Q1EntityServices) {
        quake_content::q1_audit_port::show_team_prompt(game, self.support.as_bool(), self.actor);
    }
}

/// Convenience callable: show the team prompt with an explicit support kind.
pub fn show_team_prompt_typed(game: &Q1EntityServices, support: TeamPromptSupport, actor: u64) {
    TeamPromptRequest::new(support, actor).show(game);
}

/// Marker for the mission-pack coordinate broadcast (`missionpacks/commands.ts`).
#[derive(Copy, Clone, Debug)]
pub struct MissionPackCoordinateDump {
    pub player: u64,
}

impl MissionPackCoordinateDump {
    /// The `hipnotic:dump-coordinates` gate (flag==1 && cooldown elapsed).
    pub fn gate(self, game: &Q1EntityServices) -> bool {
        quake_content::q1_audit_port::dump_mission_pack_coordinates_gate(game, self.player)
    }

    /// Broadcast `Player: 'x y z'\n` when the gate passes.
    pub fn dump(self, game: &Q1EntityServices) {
        quake_content::q1_audit_port::dump_mission_pack_coordinates(game, self.player);
    }
}

/// Typed registrar for `registerHordeLoot` (`addons/horde/loot.ts`).
#[derive(Copy, Clone, Debug, Default)]
pub struct HordeLootRegistration;

impl HordeLootRegistration {
    pub fn register(self, game: &mut Q1EntityServices) -> Result<(), String> {
        quake_content::q1_audit_port::register_horde_loot(game)
    }
}

/// Ammo-pickup auto-switch kind for `q1AmmoPickupSelection` (`foundation/pickups.ts`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum AutoSwitchKind {
    /// Do not reselect.
    Off,
    /// Reselect the best owned weapon when unchanged.
    On,
}

impl AutoSwitchKind {
    pub fn as_bool(self) -> bool {
        matches!(self, AutoSwitchKind::On)
    }
}

/// Typed request for `q1_ammo_pickup_selection`.
#[derive(Clone, Debug)]
pub struct AmmoPickupSelectionRequest {
    pub player: u64,
    pub before: String,
    pub auto_switch: AutoSwitchKind,
}

impl AmmoPickupSelectionRequest {
    pub fn new(player: u64, before: impl Into<String>, auto_switch: AutoSwitchKind) -> Self {
        Self {
            player,
            before: before.into(),
            auto_switch,
        }
    }

    pub fn apply(self, game: &mut Q1EntityServices) {
        quake_content::q1_audit_port::q1_ammo_pickup_selection(
            game,
            self.player,
            &self.before,
            self.auto_switch.as_bool(),
        );
    }
}

/// Weapon-pickup selection kind for `q1WeaponPickupSelection`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum WeaponSelectionKind {
    /// Always select the new weapon.
    Always,
    /// Select only when the new weapon outranks the current one.
    Better,
}

impl WeaponSelectionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            WeaponSelectionKind::Always => "always",
            WeaponSelectionKind::Better => "better",
        }
    }
}

/// Typed request for `q1_weapon_pickup_selection`.
#[derive(Clone, Debug)]
pub struct WeaponPickupSelectionRequest {
    pub player: u64,
    pub weapon: String,
    pub kind: WeaponSelectionKind,
}

impl WeaponPickupSelectionRequest {
    pub fn new(player: u64, weapon: impl Into<String>, kind: WeaponSelectionKind) -> Self {
        Self {
            player,
            weapon: weapon.into(),
            kind,
        }
    }

    pub fn apply(self, game: &mut Q1EntityServices) {
        quake_content::q1_audit_port::q1_weapon_pickup_selection(
            game,
            self.player,
            &self.weapon,
            self.kind.as_str(),
        );
    }
}

/// Typed request for `touchQ1Pickup` (`foundation/pickups.ts`).
#[derive(Copy, Clone, Debug)]
pub struct TouchQ1PickupRequest {
    pub entity: u64,
    pub other: u64,
    pub eligible: bool,
}

impl TouchQ1PickupRequest {
    /// The gate: both live && eligible.
    pub fn gate(self, game: &Q1EntityServices) -> bool {
        quake_content::q1_audit_port::touch_q1_pickup_gate(
            game,
            self.entity,
            self.other,
            self.eligible,
        )
    }

    /// Run `original` when the gate passes; returns whether it ran.
    pub fn apply(
        self,
        game: &mut Q1EntityServices,
        original: &mut dyn FnMut(&mut Q1EntityServices) -> bool,
    ) -> bool {
        quake_content::q1_audit_port::touch_q1_pickup(
            game,
            self.entity,
            self.other,
            self.eligible,
            original,
        )
    }
}

/// Typed request for `throwGibVector` (`addons/monsters/bosses/oldnew.ts`).
#[derive(Copy, Clone, Debug)]
pub struct GibThrowRequest {
    pub origin: [f64; 3],
    pub direction: [f64; 3],
}

impl GibThrowRequest {
    /// Throw the gib and return its token.
    pub fn throw(self, game: &mut Q1EntityServices) -> u64 {
        quake_content::q1_audit_port::throw_gib_vector(game, self.origin, self.direction)
    }
}

/// Typed registrar for `registerOldnewProjectiles` (public).
#[derive(Copy, Clone, Debug, Default)]
pub struct OldnewProjectilesRegistration;

impl OldnewProjectilesRegistration {
    pub fn register(self, game: &mut Q1EntityServices) -> Result<(), String> {
        quake_content::q1_audit_port::register_oldnew_projectiles(game)
    }
}

/// Typed registrar for `registerMg3LavaSuit` (`missionpacks/mg3`).
#[derive(Copy, Clone, Debug, Default)]
pub struct Mg3LavaSuitRegistration;

impl Mg3LavaSuitRegistration {
    pub fn register(self, game: &mut Q1EntityServices) -> Result<(), String> {
        quake_content::q1_audit_port::register_mg3_lavasuit(game)
    }
}

/// Typed registrar for `registerMg3MonsterNavigation`.
#[derive(Copy, Clone, Debug, Default)]
pub struct Mg3MonsterNavigationRegistration;

impl Mg3MonsterNavigationRegistration {
    pub fn register(
        self,
        game: &mut Q1EntityServices,
        host: &dyn quake_content::q1_audit_port::Mg3MonsterNavigationHost,
    ) -> Result<quake_content::q1_audit_port::Mg3MonsterNavigation, String> {
        quake_content::q1_audit_port::register_mg3_monster_navigation(game, host)
    }
}

/// Typed request for `walkMg3PathToGoal` (navigation host + services).
///
/// The audit port's signature is `(nav, game, token, distance, goal, blocked)`;
/// this wrapper owns the distance/goal pair as a typed struct.
#[derive(Clone, Debug)]
pub struct Mg3PathWalkRequest {
    pub token: u64,
    pub distance: f64,
    pub goal: [f64; 3],
    pub blocked: bool,
}

impl Mg3PathWalkRequest {
    pub fn walk(
        self,
        nav: &mut quake_content::q1_audit_port::Mg3MonsterNavigation,
        game: &Q1EntityServices,
    ) -> i32 {
        quake_content::q1_audit_port::walk_mg3_path_to_goal(
            nav,
            game,
            self.token,
            self.distance,
            self.goal,
            self.blocked,
        )
    }
}

/// Retarget helper for `setTargetOrigin`.
#[derive(Copy, Clone, Debug)]
pub struct TargetOriginRetarget {
    pub entity: u64,
}

impl TargetOriginRetarget {
    pub fn apply(self, game: &mut Q1EntityServices) {
        quake_content::q1_audit_port::set_target_origin(game, self.entity);
    }
}

/// Typed registrar for `registerWrathCallbacks`.
#[derive(Copy, Clone, Debug, Default)]
pub struct WrathCallbacksRegistration;

impl WrathCallbacksRegistration {
    pub fn register(self, game: &mut Q1EntityServices) -> Result<(), String> {
        quake_content::q1_audit_port::register_wrath_callbacks(game)
    }

    /// The three wrath callback names.
    pub fn names() -> [&'static str; 3] {
        quake_content::q1_audit_port::wrath_callback_names()
    }
}

/// Species-definition request for `speciesDefinition`
/// (`rogueSpeciesVariants`/`speciesDefinition`).
///
/// The audit port's exact signature is
/// `(species, classname, health, stand, walk, run)`.
#[derive(Clone, Debug)]
pub struct SpeciesDefinitionRequest {
    pub species: String,
    pub classname: String,
    pub health: i32,
    pub stand: String,
    pub walk: String,
    pub run: String,
}

impl SpeciesDefinitionRequest {
    pub fn lookup(&self) -> quake_content::q1_monster_runtime::PackMonsterDefinition {
        quake_content::q1_audit_port::species_definition(
            &self.species,
            &self.classname,
            self.health,
            &self.stand,
            &self.walk,
            &self.run,
        )
    }

    /// The five Rogue variants (statue knight/hell-knight, zombie, ogre, tarbaby).
    pub fn rogue_variants() -> Vec<quake_content::q1_monster_runtime::PackMonsterDefinition> {
        quake_content::q1_audit_port::rogue_species_variants()
    }
}

/// Typed capture for `Q1SavedPlayer` / `saveQ1Actor`.
#[derive(Copy, Clone, Debug)]
pub struct Q1SavedActorCapture {
    pub actor: u64,
}

impl Q1SavedActorCapture {
    /// Capture the actor into a saved-player token.
    pub fn save(self) -> Option<u64> {
        quake_content::q1_audit_port::save_q1_actor(Some(self.actor))
    }

    /// Capture the full saved-player snapshot from services.
    pub fn capture(self, game: &Q1EntityServices) -> quake_content::q1_audit_port::Q1SavedPlayer {
        quake_content::q1_audit_port::capture_q1_player(game, self.actor)
    }
}

/// Backpack-contents wrapper for `BackpackContents`.
#[derive(Debug, Default)]
pub struct BackpackContentsAdapter {
    inner: quake_content::q1_audit_port::BackpackContents,
}

impl BackpackContentsAdapter {
    pub fn new() -> Self {
        Self {
            inner: quake_content::q1_audit_port::BackpackContents::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }
}

/// Laser-alt launch helper for `launchLaserAlt`.
#[derive(Copy, Clone, Debug)]
pub struct LaserAltLaunchRequest {
    pub owner: Option<u64>,
    pub origin: [f64; 3],
    pub direction: [f64; 3],
}

impl LaserAltLaunchRequest {
    pub fn launch(self, game: &mut Q1EntityServices) -> u64 {
        quake_content::q1_audit_port::launch_laser_alt(
            game,
            self.owner,
            self.origin,
            self.direction,
        )
    }
}

/// Client-notice wrapper for `q1ClientNotice`.
#[derive(Clone, Debug)]
pub struct ClientNoticeRequest {
    pub classic: bool,
    pub event: String,
    pub name: String,
    pub frags: i64,
}

impl ClientNoticeRequest {
    pub fn notice(&self) -> quake_content::q1_audit_port::Q1ClientNotice {
        quake_content::q1_audit_port::q1_client_notice(
            self.classic,
            &self.event,
            &self.name,
            self.frags,
        )
    }
}

/// Gremlin helper for `gremlinHasAmmo` / `gremlinDropBackpack`.
#[derive(Copy, Clone, Debug)]
pub struct GremlinHelper {
    pub token: u64,
}

impl GremlinHelper {
    pub fn has_ammo(self, game: &mut Q1EntityServices) -> bool {
        quake_content::q1_audit_port::gremlin_has_ammo(game, self.token)
    }

    pub fn drop_backpack(self, game: &mut Q1EntityServices) -> u64 {
        quake_content::q1_audit_port::gremlin_drop_backpack(game, self.token)
    }
}

/// Morph-definition wrapper for `morphDefinition` and damage tables.
#[derive(Copy, Clone, Debug, Default)]
pub struct MorphDefinitionAdapter;

impl MorphDefinitionAdapter {
    pub fn definition() -> quake_content::q1_monster_runtime::PackMonsterDefinition {
        quake_content::q1_audit_port::morph_definition()
    }

    pub fn model_for(spawnflags: i32) -> Result<&'static str, String> {
        quake_content::q1_audit_port::morph_model_for(spawnflags)
    }

    pub fn stab_damage(roll: f64) -> f64 {
        quake_content::q1_audit_port::morph_stab_damage(roll)
    }

    pub fn smack_damage(roll: f64) -> f64 {
        quake_content::q1_audit_port::morph_smack_damage(roll)
    }
}

// ---------------------------------------------------------------------------
// §5 Q1 source composition: CTF program registration.
//
// TS `Q1SourceComposition` (`content/composition/q1/runtime.ts`) builds the
// source program at construction: `selection.program === "ctf"` creates the
// `Q1AddonContext` (`"ctf"`) and calls `registerCTF` (`content/q1/addons/ctf/index.ts`
// `registerCTF` -> `new Q1Ctf`, which gates on `context.program !== "ctf"`).
// The composition helpers above (`build_live_foundation` and friends) had no
// program gate, so the `SharedSimulation::register_q1_ctf` host wrapper
// (the live-composition `registerCTF` behind the shared-grapple bridge) had
// no caller here. The helpers below are that Q1 composition point: they run
// the `program == "ctf"` gate and invoke the registration, following the
// `register_foundation_callbacks(&mut game)?` shape of §1. Adjunct
// composition (`ForeignQ1World::new`, `foreign_worlds.rs`) dispatches by
// `ForeignQ1Program`, whose roster has no `Ctf` variant, so the primary
// Q1 composition point is here and in the host composition that owns the
// live session (`SharedSimulation`, `simulation_runtime.rs`); the content
// callable it delegates to is `register_ctf` / `register_ctf_with_shared`
// (`q1_addon_ctf_runtime.rs`), with the TS `teamplay` cvar supplied by the
// caller (or read internally by `register_q1_ctf`).
// ---------------------------------------------------------------------------

/// Whether `program` selects the CTF source composition (`Q1SourceComposition`
/// ctf branch, `selection.program === "ctf"`).
pub fn is_ctf_program(program: &str) -> bool {
    program == "ctf"
}

/// Live CTF composition pair: the `Q1AddonContext` (`program == "ctf"`,
/// TS `this.addon`) and its `Q1Ctf` session (TS `this.ctf`). The `Q1Ctf`
/// methods take the context by `&mut`, so the pair must be kept together
/// (mirrors `SharedSimulation::q1_ctf_context` + `q1_ctf`).
pub struct Q1CtfComposition {
    pub context: Q1AddonContext,
    pub session: Q1Ctf,
}

/// `registerCTF` at the Q1 composition point (`Q1SourceComposition` ctf
/// branch): when `program == "ctf"`, build the `"ctf"` `Q1AddonContext` and
/// register the content session via `register_ctf`; otherwise no-op.
/// `teamplay` is the TS `teamplay` cvar read. Fails closed with the wrapped
/// error strings of the underlying calls.
pub fn register_q1_ctf_for_program(
    game: &mut Q1EntityServices,
    program: &str,
    teamplay: i32,
) -> Result<Option<Q1CtfComposition>, String> {
    if !is_ctf_program(program) {
        return Ok(None);
    }
    let context = Q1AddonContext::new(program)?;
    let session = register_ctf(&context, game, teamplay)?;
    Ok(Some(Q1CtfComposition { context, session }))
}

/// Foundation-leg of [`register_q1_ctf_for_program`]: apply the
/// `program == "ctf"` gate over `foundation.game` after
/// `build_live_foundation` / `build_live_foundation_from_entities` has
/// spawned the map (the same after-spawn order `SharedSimulation::register_q1_ctf`
/// uses). Call at the Q1 composition point when the selected program is
/// `"ctf"`.
pub fn apply_q1_ctf_to_foundation(
    foundation: &mut Q1Foundation,
    program: &str,
    teamplay: i32,
) -> Result<Option<Q1CtfComposition>, String> {
    register_q1_ctf_for_program(&mut foundation.game, program, teamplay)
}

/// `build_live_foundation` with the Q1 composition gate: run the foundation
/// build, then [`apply_q1_ctf_to_foundation`]. Returns the foundation tuple
/// plus the `Option<Q1CtfComposition>` (`Some` exactly when
/// `program == "ctf"`), so the caller stores the pair in the same step the
/// map is composed.
pub fn build_live_foundation_for_program(
    bsp_bytes: &[u8],
    source: &str,
    seed: u64,
    skill: i32,
    deathmatch: i32,
    max_clients: u32,
    program: &str,
    teamplay: i32,
) -> Result<
    (
        Q1Foundation,
        Arc<Q1WorldHost>,
        Arc<Q1MonsterWorldHost>,
        Q1WorldInstall,
        Option<Q1CtfComposition>,
    ),
    String,
> {
    let (mut foundation, world, monster, install) =
        build_live_foundation(bsp_bytes, source, seed, skill, deathmatch, max_clients)?;
    let ctf = apply_q1_ctf_to_foundation(&mut foundation, program, teamplay)?;
    Ok((foundation, world, monster, install, ctf))
}

/// `build_live_foundation_from_entities` with the Q1 composition gate:
/// the entity-lump leg of [`build_live_foundation_for_program`].
pub fn build_live_foundation_from_entities_for_program(
    entities_text: &str,
    model_bounds: &[([f64; 3], [f64; 3])],
    map: &str,
    seed: u64,
    skill: i32,
    deathmatch: i32,
    max_clients: u32,
    program: &str,
    teamplay: i32,
) -> Result<
    (
        Q1Foundation,
        Arc<Q1WorldHost>,
        Arc<Q1MonsterWorldHost>,
        Q1SpawnReport,
        Option<Q1CtfComposition>,
    ),
    String,
> {
    let (mut foundation, world, monster, report) = build_live_foundation_from_entities(
        entities_text,
        model_bounds,
        map,
        seed,
        skill,
        deathmatch,
        max_clients,
    )?;
    let ctf = apply_q1_ctf_to_foundation(&mut foundation, program, teamplay)?;
    Ok((foundation, world, monster, report, ctf))
}

/// Host-leg of the composition point: invoke
/// `SharedSimulation::register_q1_ctf` exactly when `program == "ctf"`
/// (the `Q1SourceComposition` ctf gate). The host wrapper builds the
/// shared-grapple selection + bridge internally and reads the `teamplay`
/// cvar itself, so only the program gate lives here. Returns `true` when
/// the CTF session was registered, `false` for every other program.
pub fn register_q1_ctf_on_simulation(
    sim: &mut SharedSimulation,
    program: &str,
) -> Result<bool, String> {
    if !is_ctf_program(program) {
        return Ok(false);
    }
    sim.register_q1_ctf()?;
    Ok(true)
}

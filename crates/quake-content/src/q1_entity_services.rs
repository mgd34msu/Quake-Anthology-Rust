// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 entity-services kernels. Pure core of
//! `src/content/q1/foundation/entity-services.ts`: punch decay,
//! time rounding, spawn ammo, and radius damage are exact.

pub const MESSAGE_ALL_PLAYERS: i32 = 8388608;
pub const GRENADE_FIX_INTERVAL: f64 = 0.05;
pub const EXPLOSION_REMOVE_FRAME: i32 = 6;
pub const EXPLOSION_FRAME_INTERVAL: f64 = 0.1;
/// Radius damage halves for self and shamblers.
pub const SHAMBLER_RADIUS_HALF: f64 = 0.5;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// QC time setter rounds to binary32.
pub fn qc_time(value: f64) -> f64 {
    f(value)
}

/// DropPunchAngle: normalize the punch, decay the magnitude by
/// 10 * elapsed, clamp at zero, scale.
pub fn drop_punch(angles: [f64; 3], elapsed: f64) -> [f64; 3] {
    let magnitude = (angles[0] * angles[0] + angles[1] * angles[1] + angles[2] * angles[2]).sqrt();
    let unit = if magnitude == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        [
            f(angles[0] / magnitude),
            f(angles[1] / magnitude),
            f(angles[2] / magnitude),
        ]
    };
    let remaining = f(magnitude - f(10.0 * f(elapsed))).max(0.0);
    [
        f(unit[0] * remaining),
        f(unit[1] * remaining),
        f(unit[2] * remaining),
    ]
}

/// Explosion frame think: remove at frame >= 6.
pub fn explosion_removes(frame: i32) -> bool {
    frame >= EXPLOSION_REMOVE_FRAME
}

/// Starting ammo table: shells 25/100, nails 0/100, rockets 0/100,
/// cells 0/100.
pub const START_AMMO: [(&str, i32, i32); 4] = [
    ("q1:ammo/shells", 25, 100),
    ("q1:ammo/nails", 0, 100),
    ("q1:ammo/rockets", 0, 100),
    ("q1:ammo/cells", 0, 100),
];

/// Ammunition of the id1 weapons.
pub fn ammo_item(weapon: &str) -> Option<&'static str> {
    match weapon {
        "shotgun" | "supershotgun" => Some("q1:ammo/shells"),
        "nailgun" | "supernailgun" => Some("q1:ammo/nails"),
        "grenadelauncher" | "rocketlauncher" => Some("q1:ammo/rockets"),
        "lightning" => Some("q1:ammo/cells"),
        _ => None,
    }
}

/// Initial maxHealth: rerelease nightmare singleplayer gets 50.
pub fn initial_max_health(rerelease: bool, skill: i32, deathmatch: i32) -> i32 {
    if rerelease && skill == 3 && deathmatch == 0 {
        50
    } else {
        100
    }
}

/// Radius damage points: amount - half distance, halved self/shambler.
pub fn radius_points(amount: f64, distance: f64, self_damage: bool, shambler: bool) -> i32 {
    let mut points = f(amount - f(0.5 * distance));
    if self_damage {
        points *= 0.5;
    }
    if shambler {
        points *= 0.5;
    }
    f(points) as i32
}

/// MESSAGE_ALL_PLAYERS spawnflag test.
pub fn message_all_players(spawnflags: i32) -> bool {
    (spawnflags & MESSAGE_ALL_PLAYERS) != 0
}

/// Dynamic slot start: maxClients + 1.
pub fn next_dynamic_slot(max_clients: i32) -> i32 {
    max_clients + 1
}

/// In-crate live runtime for the Q1 foundation: actor table, named
/// callback dispatch, spawn dispatch, and time-ordered think scheduling.
/// Port of the live core in `entity-services.ts` / `runtime.ts` /
/// `spawns.ts` reachable without the world/guest crates (this crate does
/// not depend on them). World/host effects go through
/// [`Q1FoundationHost`]: the default implementations fail closed with a
/// named error; wiring a real `quake-world` host is an orchestrator
/// remainder. Domain callbacks/spawns owned by sibling workers
/// (movers/pickups/weapons) plug in through `domain_registrars` and
/// `mover_spawn_hooks` without this file touching their kernels.

use std::collections::HashMap;
use std::sync::Arc;

use crate::q1_callbacks::Q1CallbackRegistry;
use crate::q1_entity::{targetname_epoch, Q1Actor};

pub type Q1ActionFn = Arc<dyn Fn(&mut Q1EntityServices, u64) -> Result<(), String>>;
pub type Q1UseFn = Arc<dyn Fn(&mut Q1EntityServices, u64, Option<u64>, Option<u64>) -> Result<(), String>>;
pub type Q1TouchFn = Arc<dyn Fn(&mut Q1EntityServices, u64, u64, Option<[f64; 3]>) -> Result<(), String>>;
pub type Q1PainFn = Arc<dyn Fn(&mut Q1EntityServices, u64, Option<u64>, f64) -> Result<(), String>>;
pub type Q1DieFn = Arc<dyn Fn(&mut Q1EntityServices, u64, Option<u64>) -> Result<(), String>>;
pub type Q1BlockedFn = Arc<dyn Fn(&mut Q1EntityServices, u64, u64) -> Result<(), String>>;
pub type Q1SpawnFn = Arc<dyn Fn(&mut Q1EntityServices, u64) -> Result<(), String>>;
pub type Q1DomainRegistrar = Arc<dyn Fn(&mut Q1EntityServices)>;
pub type Q1DoorLinkFn = Arc<dyn Fn(&mut Q1EntityServices)>;

/// A world-host event the foundation emits (lightstyle, ambient sound,
/// secret/achievement, intermission, teleport). `detail` carries the
/// second term; `token`/`at` carry actor and origin when relevant.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1HostEvent {
    pub kind: String,
    pub detail: String,
    pub token: Option<u64>,
    pub at: [f64; 3],
}

/// Minimal host seam replacing TS `Q1FoundationHost`. Fails closed by
/// default: every effect raises a named error until a real world host is
/// wired by the orchestrator.
pub trait Q1FoundationHost: Send + Sync {
    fn random(&self) -> f64 {
        let _ = self;
        0.0
    }
    fn emit(&self, event: &Q1HostEvent) {
        let _ = event;
    }
    /// Drop-to-ground query (exploding barrels): returns the landing origin.
    fn ground_at(&self, _from: [f64; 3]) -> Result<[f64; 3], String> {
        Err("Q1 barrel drop requires a world host".to_string())
    }
    /// Line-of-sight test (radius damage `canDamage`).
    fn visible(&self, _from: [f64; 3], _to: [f64; 3]) -> bool {
        false
    }
    /// Teleport the owner body (teleport touch).
    fn move_body(&self, _token: u64, _origin: [f64; 3]) -> Result<(), String> {
        Err("Q1 teleport requires a world host".to_string())
    }
    /// Player admission query (`isPlayer`).
    fn is_player(&self, _token: u64) -> bool {
        false
    }
    /// Authored classname for source exceptions (`monster_shambler`, `grenade`).
    fn classname_of(&self, _token: u64) -> String {
        String::new()
    }
    /// Combat health read.
    fn health_of(&self, _token: u64) -> f64 {
        0.0
    }
    /// Direct/radius damage sink.
    fn damage(
        &self,
        _target: u64,
        _inflictor: u64,
        _attacker: Option<u64>,
        _amount: f64,
        _death_type: &str,
    ) -> Result<(), String> {
        Err("Q1 damage requires a world host".to_string())
    }
    /// `remove_powerups_use` sink.
    fn clear_powerups(&self, _token: u64) -> Result<(), String> {
        Err("Q1 powerup clear requires a world host".to_string())
    }
}

/// No-op host for pure-kernel tests (random only; effects fail closed).
pub struct NullQ1Host;

impl Q1FoundationHost for NullQ1Host {}

#[derive(Clone, Debug)]
pub struct ScheduledThink {
    pub due: f64,
    pub sequence: u64,
    pub token: u64,
    pub name: String,
}

pub struct Q1EntityServices {
    pub entities: Vec<Q1Actor>,
    index: HashMap<u64, usize>,
    pub named: Q1CallbackRegistry,
    spawners: HashMap<String, Q1SpawnFn>,
    scheduled: Vec<ScheduledThink>,
    pub time: f64,
    pub frame_seconds: f64,
    pub sequence: u64,
    pub next_dynamic_slot: u32,
    pub max_clients: u32,
    pub deathmatch: i32,
    pub skill: i32,
    pub coop: bool,
    pub foreign_world: bool,
    pub edition_rerelease: bool,
    pub gravity: f64,
    pub precaches: crate::q1_precache::PrecacheRegistry,
    pub map_name: String,
    pub world_token: Option<u64>,
    pub entity_epoch: u64,
    name_index: HashMap<String, Vec<u64>>,
    name_index_epoch: u64,
    name_index_renames: u64,
    pub total_secrets: i32,
    pub found_secrets: i32,
    pub force_retouch: i32,
    pub host: Arc<dyn Q1FoundationHost>,
    /// Door linking (`linkDoors`, owned by the movers worker).
    pub door_linker: Option<Q1DoorLinkFn>,
    /// Sibling domain registration seams (movers/pickups/weapons).
    pub domain_registrars: Vec<Q1DomainRegistrar>,
    /// Spawn sink for func_* classnames owned by the movers worker.
    pub mover_spawn_hooks: Vec<Q1SpawnFn>,
    /// Spawn sink for item_*/weapon_* classnames owned by the pickups worker.
    pub pickup_spawn_hooks: Vec<Q1SpawnFn>,
    keeping_owned_spawns: bool,
}

impl Default for Q1EntityServices {
    fn default() -> Q1EntityServices {
        Q1EntityServices {
            entities: Vec::new(),
            index: HashMap::new(),
            named: Q1CallbackRegistry::new(),
            spawners: HashMap::new(),
            scheduled: Vec::new(),
            time: 0.0,
            frame_seconds: 0.0,
            sequence: 0,
            next_dynamic_slot: 1,
            max_clients: 0,
            deathmatch: 0,
            skill: 0,
            coop: false,
            foreign_world: false,
            edition_rerelease: false,
            gravity: 800.0,
            precaches: crate::q1_precache::PrecacheRegistry::new(),
            map_name: String::new(),
            world_token: None,
            entity_epoch: 0,
            name_index: HashMap::new(),
            name_index_epoch: u64::MAX,
            name_index_renames: u64::MAX,
            total_secrets: 0,
            found_secrets: 0,
            force_retouch: 0,
            host: Arc::new(NullQ1Host),
            door_linker: None,
            domain_registrars: Vec::new(),
            mover_spawn_hooks: Vec::new(),
            pickup_spawn_hooks: Vec::new(),
            keeping_owned_spawns: false,
        }
    }
}

impl Q1EntityServices {
    pub fn with_host(host: Arc<dyn Q1FoundationHost>) -> Q1EntityServices {
        let mut services = Q1EntityServices::default();
        services.host = host;
        services
    }

    /// Runs `register` so spawns it adds never displace owned handlers —
    /// mirrors TS `adjoin`.
    pub fn adjoin<T>(&mut self, register: impl FnOnce(&mut Q1EntityServices) -> T) -> T {
        let previous = self.keeping_owned_spawns;
        self.keeping_owned_spawns = true;
        let result = register(self);
        self.keeping_owned_spawns = previous;
        result
    }

    /// Register a domain registrar (sibling mover/pickup/weapon domains).
    pub fn add_domain_registrar(&mut self, registrar: Q1DomainRegistrar) {
        self.domain_registrars.push(registrar);
    }

    /// Install the foundation callback set (called by the orchestrator
    /// composition; see `crate::q1_registration`).
    pub fn register_domain_callbacks(&mut self) -> Result<(), String> {
        let registrars = self.domain_registrars.clone();
        for registrar in registrars {
            registrar(self);
        }
        Ok(())
    }

    /// Slot for a map ordinal: worldspawn takes 0, others shift by maxClients.
    pub fn slot_for_ordinal(&self, ordinal: usize) -> u32 {
        if ordinal == 0 {
            0
        } else {
            ordinal as u32 + self.max_clients
        }
    }

    pub fn create(
        &mut self,
        classname: &str,
        source: Option<&quake_formats::Q1Entity>,
        source_ordinal: Option<usize>,
    ) -> u64 {
        let slot = match source_ordinal {
            None => {
                if self.next_dynamic_slot <= self.max_clients {
                    self.next_dynamic_slot = self.max_clients + 1;
                }
                let slot = self.next_dynamic_slot;
                self.next_dynamic_slot += 1;
                slot
            }
            Some(ordinal) => self.slot_for_ordinal(ordinal),
        };
        let token = self.entity_epoch + 1;
        let actor = Q1Actor::new(token, slot, classname, source_ordinal, source);
        self.entities.push(actor);
        let position = self.entities.len() - 1;
        self.index.insert(token, position);
        self.entity_epoch += 1;
        token
    }

    /// Attach source continuation to an existing token without spawning.
    pub fn attach_existing(
        &mut self,
        token: u64,
        slot: u32,
        classname: &str,
        source: Option<&quake_formats::Q1Entity>,
        source_ordinal: Option<usize>,
    ) -> Result<u64, String> {
        if self.index.contains_key(&token) {
            return Err("Q1 actor already attached".to_string());
        }
        let actor = Q1Actor::new(token, slot, classname, source_ordinal, source);
        self.entities.push(actor);
        let position = self.entities.len() - 1;
        self.index.insert(token, position);
        self.entity_epoch += 1;
        Ok(token)
    }

    pub fn contains(&self, token: u64) -> bool {
        self.index.contains_key(&token)
    }

    pub fn entity(&self, token: u64) -> Option<&Q1Actor> {
        self.index.get(&token).map(|&i| &self.entities[i])
    }

    pub fn entity_mut(&mut self, token: u64) -> Option<&mut Q1Actor> {
        let position = *self.index.get(&token)?;
        Some(&mut self.entities[position])
    }

    pub fn classname(&self, token: u64) -> String {
        self.entity(token).map(|e| e.classname.clone()).unwrap_or_default()
    }

    pub fn remove(&mut self, token: u64) -> Result<(), String> {
        let Some(position) = self.index.get(&token).copied() else {
            return Ok(());
        };
        self.entities.remove(position);
        self.index.clear();
        for (i, actor) in self.entities.iter().enumerate() {
            self.index.insert(actor.token, i);
        }
        self.scheduled.retain(|think| think.token != token);
        if self.world_token == Some(token) {
            self.world_token = None;
        }
        self.entity_epoch += 1;
        Ok(())
    }

    pub fn is_live(&self, token: u64) -> bool {
        self.contains(token)
    }

    /// Map ordinals spawn in order; dynamics append after the authored list.
    pub fn presentations(&self) -> Vec<(u64, String, String, i32, String, String, Option<usize>)> {
        self.entities
            .iter()
            .map(|e| {
                (
                    e.token,
                    e.classname.clone(),
                    e.model.clone(),
                    e.frame,
                    e.solid.clone(),
                    e.movement.clone(),
                    e.source_ordinal,
                )
            })
            .collect()
    }

    /// QC `find(world, targetname, name)` with the epoch-guarded index.
    pub fn find(&mut self, targetname: &str) -> Vec<u64> {
        if targetname.is_empty() {
            return Vec::new();
        }
        let epoch = self.entity_epoch;
        let renames = targetname_epoch();
        if self.name_index_epoch != epoch || self.name_index_renames != renames {
            self.name_index.clear();
            for actor in &self.entities {
                if !actor.targetname.is_empty() {
                    self.name_index
                        .entry(actor.targetname.clone())
                        .or_default()
                        .push(actor.token);
                }
            }
            self.name_index_epoch = epoch;
            self.name_index_renames = renames;
        }
        self.name_index.get(targetname).cloned().unwrap_or_default()
    }

    /// `pathGoal`: "" matches the first edict (the first client).
    pub fn path_goal(&mut self, name: &str) -> Option<u64> {
        if name.is_empty() {
            self.entities.first().map(|e| e.token)
        } else {
            self.find(name).first().copied()
        }
    }

    pub fn register_spawn(&mut self, classname: &str, handler: Q1SpawnFn) -> Result<(), String> {
        if self.spawners.contains_key(classname) {
            if self.keeping_owned_spawns {
                return Ok(());
            }
            return Err(format!(
                "Q1 spawn handler already registered: {classname}"
            ));
        }
        self.spawners.insert(classname.to_string(), handler);
        Ok(())
    }

    pub fn has_spawn(&self, classname: &str) -> bool {
        self.spawners.contains_key(classname)
    }

    pub fn replace_spawn(&mut self, classname: &str, handler: Q1SpawnFn) -> Result<(), String> {
        if !self.spawners.contains_key(classname) {
            return Err(format!("No registered Q1 spawn to replace: {classname}"));
        }
        self.spawners.insert(classname.to_string(), handler);
        Ok(())
    }

    pub fn set_origin(&mut self, token: u64, origin: [f64; 3]) {
        if let Some(actor) = self.entity_mut(token) {
            actor.origin = origin;
        }
    }

    pub fn set_bounds(&mut self, token: u64, min: [f64; 3], max: [f64; 3]) {
        if let Some(actor) = self.entity_mut(token) {
            actor.bounds_min = min;
            actor.bounds_max = max;
        }
    }

    pub fn schedule(&mut self, token: u64, delay: f64, name: &str) {
        let due = crate::q1_entity::f(self.time + delay);
        self.schedule_at(token, due, name);
    }

    pub fn schedule_at(&mut self, token: u64, due: f64, name: &str) {
        let push_movement = self
            .entity(token)
            .map(|e| e.movement == "push")
            .unwrap_or(false);
        if push_movement {
            self.cancel(token);
            return;
        }
        let due = crate::q1_entity::f(due);
        if let Some(actor) = self.entity_mut(token) {
            actor.next_think = due;
            actor.think = Some(name.to_string());
        }
        self.scheduled.retain(|t| t.token != token && t.name != name);
        self.sequence = self.sequence.wrapping_add(1);
        self.scheduled.push(ScheduledThink {
            due,
            sequence: self.sequence,
            token,
            name: name.to_string(),
        });
    }

    pub fn cancel(&mut self, token: u64) {
        if let Some(actor) = self.entity_mut(token) {
            actor.next_think = -1.0;
            actor.think = None;
        }
        self.scheduled.retain(|t| t.token != token);
    }

    pub fn pending_thinks(&self) -> usize {
        self.scheduled.len()
    }

    /// Step time and fire every due think in (due, sequence) order.
    pub fn step_time(&mut self, now: f64) -> Result<(), String> {
        self.time = crate::q1_entity::f(now);
        loop {
            let next = self
                .scheduled
                .iter()
                .filter(|t| t.due <= self.time)
                .min_by(|a, b| {
                    a.due
                        .partial_cmp(&b.due)
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then(a.sequence.cmp(&b.sequence))
                })
                .cloned();
            let Some(think) = next else { break };
            self.scheduled.retain(|t| !(t.token == think.token && t.name == think.name && t.sequence == think.sequence));
            if !self.contains(think.token) {
                continue;
            }
            // Clear the actor continuation before firing (TS bindActorCallbacks).
            if let Some(actor) = self.entity_mut(think.token) {
                actor.think = None;
                actor.next_think = -1.0;
            }
            let handler = self.named.action_handler(&think.name)?;
            handler(self, think.token)?;
        }
        Ok(())
    }

    /// `calcMove`: linear travel toward `destination`, `done` on arrival.
    pub fn calc_move(&mut self, token: u64, destination: [f64; 3], speed: f64, done: &str) -> Result<(), String> {
        if !(speed > 0.0) {
            return Err("Q1 mover speed must be positive".to_string());
        }
        self.cancel(token);
        let origin = self.entity(token).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
        let delta = [
            destination[0] - origin[0],
            destination[1] - origin[1],
            destination[2] - origin[2],
        ];
        let travel = crate::q1_entity::f(
            ((delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt()) / speed,
        );
        let velocity = if travel < 0.1 {
            [0.0, 0.0, 0.0]
        } else {
            [
                crate::q1_entity::f(delta[0] * crate::q1_entity::f(1.0 / travel)),
                crate::q1_entity::f(delta[1] * crate::q1_entity::f(1.0 / travel)),
                crate::q1_entity::f(delta[2] * crate::q1_entity::f(1.0 / travel)),
            ]
        };
        let ltime = self
            .entity(token)
            .map(|e| e.number("ltime"))
            .unwrap_or(0.0);
        if let Some(actor) = self.entity_mut(token) {
            actor.move_destination = Some(destination);
            actor.move_done = Some(done.to_string());
            actor.velocity = velocity;
        }
        let due = crate::q1_entity::f(ltime + travel.max(0.1));
        self.schedule_at(token, due, done);
        Ok(())
    }

    fn callback_name(&self, token: u64, family: &str) -> Option<String> {
        let actor = self.entity(token)?;
        let slot = match family {
            "think" => &actor.think,
            "use" => &actor.use_,
            "touch" => &actor.touch,
            "pain" => &actor.pain,
            "die" => &actor.die,
            "blocked" => &actor.blocked,
            _ => return None,
        };
        slot.clone()
    }

    pub fn dispatch_touch(&mut self, token: u64, other: u64, normal: Option<[f64; 3]>) -> Result<(), String> {
        match self.callback_name(token, "touch") {
            None => Ok(()),
            Some(name) => {
                let handler = self.named.touch_handler(&name)?;
                handler(self, token, other, normal)?;
                Ok(())
            }
        }
    }

    pub fn dispatch_use(&mut self, token: u64, other: Option<u64>, activator: Option<u64>) -> Result<(), String> {
        match self.callback_name(token, "use") {
            None => Ok(()),
            Some(name) => {
                let handler = self.named.use_handler(&name)?;
                handler(self, token, other, activator)?;
                Ok(())
            }
        }
    }

    pub fn dispatch_pain(&mut self, token: u64, attacker: Option<u64>, damage: f64) -> Result<(), String> {
        match self.callback_name(token, "pain") {
            None => Ok(()),
            Some(name) => {
                let handler = self.named.pain_handler(&name)?;
                handler(self, token, attacker, damage)?;
                Ok(())
            }
        }
    }

    pub fn dispatch_die(&mut self, token: u64, attacker: Option<u64>) -> Result<(), String> {
        match self.callback_name(token, "die") {
            None => Ok(()),
            Some(name) => {
                let handler = self.named.die_handler(&name)?;
                handler(self, token, attacker)?;
                Ok(())
            }
        }
    }

    pub fn dispatch_blocked(&mut self, token: u64, other: u64) -> Result<(), String> {
        match self.callback_name(token, "blocked") {
            None => Ok(()),
            Some(name) => {
                let handler = self.named.blocked_handler(&name)?;
                handler(self, token, other)?;
                Ok(())
            }
        }
    }

    /// `useTargets`: delayed `DelayedUse`, then killtarget release, then
    /// each live target's use in slot order (TS `targetActors` + loop).
    pub fn use_targets(&mut self, user: u64, activator: Option<u64>) -> Result<(), String> {
        let (delay, target, killtarget, message) = match self.entity(user) {
            Some(actor) => (actor.delay, actor.target.clone(), actor.killtarget.clone(), actor.message.clone()),
            None => return Ok(()),
        };
        if delay != 0.0 {
            let delayed = self.create("DelayedUse", None, None);
            if let Some(actor) = self.entity_mut(delayed) {
                actor.target = target.clone();
                actor.killtarget = killtarget.clone();
                actor.message = message.clone();
                actor.activator = activator;
            }
            self.schedule(delayed, delay, "DelayThink");
            return Ok(());
        }
        if !message.is_empty() {
            if let Some(who) = activator {
                if self.host.is_player(who) {
                    self.host.emit(&Q1HostEvent {
                        kind: "message".to_string(),
                        detail: message.clone(),
                        token: Some(who),
                        at: [0.0, 0.0, 0.0],
                    });
                }
            }
        }
        let kill = self.find(&killtarget);
        for token in kill {
            if self.is_live(token) {
                self.remove(token)?;
            }
        }
        let mut targets = self.find(&target);
        targets.sort_by_key(|&token| self.entity(token).map(|e| e.slot).unwrap_or(0));
        for token in targets {
            if self.is_live(token) {
                self.dispatch_use(token, Some(user), activator)?;
            }
        }
        Ok(())
    }

    pub fn damage(
        &self,
        target: u64,
        inflictor: u64,
        attacker: Option<u64>,
        amount: f64,
        death_type: &str,
    ) -> Result<(), String> {
        self.host.damage(target, inflictor, attacker, amount, death_type)
    }

    /// `radiusDamage`: reverse edict order, `canTakeDamage`-style gate
    /// via `damageable`, `amount + 40` falloff, self/shambler halving.
    pub fn radius_damage(
        &mut self,
        inflictor: u64,
        attacker: Option<u64>,
        amount: f64,
        ignore: Option<u64>,
        death_type: &str,
    ) -> Result<(), String> {
        let source_origin = self.entity(inflictor).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
        let targets: Vec<(u64, [f64; 3], bool, String, bool)> = self
            .entities
            .iter()
            .rev()
            .filter(|e| e.damageable && e.solid != "none" && Some(e.token) != ignore)
            .map(|e| {
                let center = [
                    e.origin[0] + (e.bounds_min[0] + e.bounds_max[0]) * 0.5,
                    e.origin[1] + (e.bounds_min[1] + e.bounds_max[1]) * 0.5,
                    e.origin[2] + (e.bounds_min[2] + e.bounds_max[2]) * 0.5,
                ];
                (e.token, center, e.damageable, e.classname.clone(), self.host.is_player(e.token))
            })
            .collect();
        for (token, center, _, classname, _player) in targets {
            if !self.contains(token) {
                continue;
            }
            let distance = ((center[0] - source_origin[0]).powi(2)
                + (center[1] - source_origin[1]).powi(2)
                + (center[2] - source_origin[2]).powi(2))
                .sqrt();
            if distance > amount + 40.0 {
                continue;
            }
            let mut points = crate::q1_entity::f(amount - 0.5 * distance);
            if attacker == Some(token) {
                points *= 0.5;
            }
            if classname == "monster_shambler" {
                points *= 0.5;
            }
            if points > 0.0 && self.host.visible(source_origin, center) {
                self.damage(token, inflictor, attacker, points, death_type)?;
            }
        }
        Ok(())
    }

    /// `spawnEntity`: registered spawner first, else the foundation table,
    /// else `UnknownQ1SpawnError`.
    pub fn spawn_entity(&mut self, token: u64) -> Result<(), String> {
        let classname = self.classname(token);
        if let Some(spawner) = self.spawners.get(&classname).cloned() {
            spawner(self, token)?;
            return Ok(());
        }
        crate::q1_registration::spawn_map_actor(self, token)
    }

    pub fn unknown_spawn_error(classname: &str, ordinal: Option<usize>) -> String {
        format!(
            "Q1 official spawn not yet implemented: {classname} at source entity {}",
            ordinal.map(|o| o.to_string()).unwrap_or_else(|| "null".to_string())
        )
    }
}

#[cfg(test)]
mod q1_entity_services_tests {
    use super::*;

    #[test]
    fn punch_and_time() {
        assert_eq!(qc_time(1.5), 1.5);
        assert_eq!(drop_punch([3.0, 4.0, 0.0], 0.0), [3.0, 4.0, 0.0]);
        assert_eq!(drop_punch([3.0, 4.0, 0.0], 1.0), [0.0, 0.0, 0.0]);
        assert_eq!(drop_punch([0.0, 0.0, 0.0], 0.5), [0.0, 0.0, 0.0]);
        let decayed = drop_punch([0.0, 30.0, 40.0], 1.0);
        assert!(decayed[1] > 0.0 && decayed[2] > 0.0);
        assert!(explosion_removes(6));
        assert!(!explosion_removes(5));
    }

    #[test]
    fn ammo_and_damage() {
        assert_eq!(START_AMMO.len(), 4);
        assert_eq!(START_AMMO[0], ("q1:ammo/shells", 25, 100));
        assert_eq!(ammo_item("shotgun"), Some("q1:ammo/shells"));
        assert_eq!(ammo_item("supershotgun"), Some("q1:ammo/shells"));
        assert_eq!(ammo_item("nailgun"), Some("q1:ammo/nails"));
        assert_eq!(ammo_item("supernailgun"), Some("q1:ammo/nails"));
        assert_eq!(ammo_item("grenadelauncher"), Some("q1:ammo/rockets"));
        assert_eq!(ammo_item("rocketlauncher"), Some("q1:ammo/rockets"));
        assert_eq!(ammo_item("lightning"), Some("q1:ammo/cells"));
        assert_eq!(ammo_item("axe"), None);
        assert_eq!(initial_max_health(true, 3, 0), 50);
        assert_eq!(initial_max_health(true, 3, 1), 100);
        assert_eq!(initial_max_health(false, 3, 0), 100);
        assert_eq!(radius_points(100.0, 40.0, false, false), 80);
        assert_eq!(radius_points(100.0, 40.0, true, false), 40);
        assert_eq!(radius_points(100.0, 40.0, false, true), 40);
        assert_eq!(radius_points(100.0, 40.0, true, true), 20);
        assert!(message_all_players(MESSAGE_ALL_PLAYERS));
        assert!(!message_all_players(1));
        assert_eq!(MESSAGE_ALL_PLAYERS, 8388608);
        assert_eq!(GRENADE_FIX_INTERVAL, 0.05);
        assert_eq!(next_dynamic_slot(16), 17);
    }

    #[test]
    fn actor_table_and_slots() {
        use quake_formats::parse_q1_entities;
        let mut services = Q1EntityServices::default();
        services.max_clients = 8;
        let raw = "{\"classname\" \"worldspawn\"}{\"classname\" \"info_null\" \"targetname\" \"a\"}";
        let parsed = parse_q1_entities(raw).unwrap();
        let world = services.create("worldspawn", Some(&parsed[0]), Some(0));
        let info = services.create("info_null", Some(&parsed[1]), Some(1));
        let pending = services.create("func_timer", None, None);
        assert_eq!(services.entity(world).unwrap().slot, 0);
        assert_eq!(services.entity(info).unwrap().slot, 9);
        assert!(services.entity(pending).unwrap().slot >= 2);
        assert_eq!(services.find("a"), vec![info]);
        assert_eq!(services.path_goal("a"), Some(info));
        assert_eq!(services.path_goal(""), Some(world));
        services.remove(info).unwrap();
        assert_eq!(services.find("a"), Vec::<u64>::new());
        assert_eq!(services.presentations().len(), 2);
    }

    #[test]
    fn think_order_and_cancel() {
        use crate::q1_callbacks::Q1CallbackHandlers;
        use std::sync::{Arc, Mutex};
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut services = Q1EntityServices::default();
        for (name, delay) in [("c", 3.0), ("a", 1.0), ("b", 1.0), ("d", 2.0)] {
            let recorded = log.clone();
            let name_owned = name.to_string();
            let mut handlers = Q1CallbackHandlers::none();
            handlers.action = Some(Arc::new(move |game, token| {
                recorded.lock().unwrap().push(name_owned.clone());
                if name_owned == "a" {
                    game.schedule(token, 0.005, "c");
                }
                Ok(())
            }));
            services.named.register(name, handlers).unwrap();
            let token = services.create("func_timer", None, None);
            services.schedule(token, delay, name);
        }
        services.step_time(1.0).unwrap();
        services.step_time(2.0).unwrap();
        services.step_time(3.0).unwrap();
        let order = log.lock().unwrap().clone();
        assert_eq!(order, vec!["a".to_string(), "b".to_string(), "c".to_string(), "d".to_string()]);
        assert_eq!(services.pending_thinks(), 0);
    }

    #[test]
    fn use_targets_fires_named_handlers() {
        use crate::q1_callbacks::Q1CallbackHandlers;
        use std::sync::{Arc, Mutex};
        let used = Arc::new(Mutex::new(Vec::new()));
        let mut services = Q1EntityServices::default();
        let recorded = used.clone();
        let mut handlers = Q1CallbackHandlers::none();
        handlers.use_ = Some(Arc::new(move |_game, token, _other, _activator| {
            recorded.lock().unwrap().push(token);
            Ok(())
        }));
        services.named.register("sink_use", handlers).unwrap();
        let user = services.create("trigger_relay", None, None);
        let target = services.create("trigger_multiple", None, None);
        let other = services.create("info_null", None, None);
        services.entity_mut(user).unwrap().target = "marked".to_string();
        services.entity_mut(target).unwrap().set_targetname("marked".to_string());
        services.entity_mut(other).unwrap().set_targetname("marked".to_string());
        services.entity_mut(target).unwrap().use_ = Some("sink_use".to_string());
        services.entity_mut(other).unwrap().use_ = Some("sink_use".to_string());
        services.use_targets(user, None).unwrap();
        assert_eq!(used.lock().unwrap().clone(), vec![target, other]);
    }

    #[test]
    fn spawn_registry_and_unknown() {
        use std::sync::{Arc, Mutex};
        let calls = Arc::new(Mutex::new(0usize));
        let mut services = Q1EntityServices::default();
        let counted = calls.clone();
        services
            .register_spawn(
                "teleport_fog",
                Arc::new(move |_game, _token| {
                    *counted.lock().unwrap() += 1;
                    Ok(())
                }),
            )
            .unwrap();
        assert!(services.has_spawn("teleport_fog"));
        let token = services.create("teleport_fog", None, None);
        services.spawn_entity(token).unwrap();
        assert_eq!(*calls.lock().unwrap(), 1);
        let unknown = services.create("do_not_exist", None, None);
        assert_eq!(
            services.spawn_entity(unknown).unwrap_err(),
            "Q1 official spawn not yet implemented: do_not_exist at source entity null"
        );
        let dup = Arc::new(|_g: &mut Q1EntityServices, _t: u64| Ok(()));
        assert_eq!(
            services.register_spawn("teleport_fog", dup).unwrap_err(),
            "Q1 spawn handler already registered: teleport_fog"
        );
    }
}

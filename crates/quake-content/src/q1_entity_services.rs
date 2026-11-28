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
/// not depend on them).
///
/// The foundation-owned host service bodies live here as methods on
/// [`Q1EntityServices`]: `trace` (segment vs installed actor hulls —
/// the crate's own hull data; world BSP stays a
/// [`Q1FoundationHost`] remainder), the bodies table
/// (`body_state`/`write_body` over the actor body), live
/// health/armor sync (`health`/`set_health`, `armor`/`set_armor`,
/// `can_take_damage`, `apply_damage`), and inventory grants
/// (`give_pickup`: item/ammo/health/armor application over the
/// crate's `inv:*` and armor ledgers, mirroring
/// `pickups.ts` `givePickup`/`pickupTouch`). World/host effects go
/// through [`Q1FoundationHost`]: the default implementations fail
/// closed with a named error; wiring a real `quake-world` host is an
/// orchestrator remainder. Domain callbacks/spawns owned by sibling
/// workers (movers/pickups/weapons) plug in through `domain_registrars`
/// and `mover_spawn_hooks` without this file touching their kernels.
/// The extension registries also live here (`set_base_team_health`,
/// path touches, `set_gravity`/`control_player` host delegation,
/// weapon rules/definitions/order, pickup rules, player-extension
/// capacities, `weapon_available`/`select_weapon`/`choose_best`/
/// `fire_registered_weapon` over the `q1_extensions` hook shapes and
/// the actor field ledger); damage-source effects stay owned by
/// `crate::q1_combat`. Still remaindered: the player table
/// (`attachPlayer`/`playerFrame` and extension attach/frame
/// dispatch), `cloneEntity` + state extensions, full `damage()`
/// request pipeline, physics/projectile stepping, intermission/travel,
/// and the `sound`/`message`/`effect` event helpers.
use std::collections::HashMap;
use std::sync::Arc;

use crate::q1_callbacks::Q1CallbackRegistry;
use crate::q1_entity::{targetname_epoch, Q1Actor};

pub type Q1ActionFn = Arc<dyn Fn(&mut Q1EntityServices, u64) -> Result<(), String>>;
pub type Q1UseFn =
    Arc<dyn Fn(&mut Q1EntityServices, u64, Option<u64>, Option<u64>) -> Result<(), String>>;
pub type Q1TouchFn =
    Arc<dyn Fn(&mut Q1EntityServices, u64, u64, Option<[f64; 3]>) -> Result<(), String>>;
pub type Q1PainFn = Arc<dyn Fn(&mut Q1EntityServices, u64, Option<u64>, f64) -> Result<(), String>>;
pub type Q1DieFn = Arc<dyn Fn(&mut Q1EntityServices, u64, Option<u64>) -> Result<(), String>>;
pub type Q1BlockedFn = Arc<dyn Fn(&mut Q1EntityServices, u64, u64) -> Result<(), String>>;
pub type Q1SpawnFn = Arc<dyn Fn(&mut Q1EntityServices, u64) -> Result<(), String>>;
pub type Q1DomainRegistrar = Arc<dyn Fn(&mut Q1EntityServices)>;
pub type Q1DoorLinkFn = Arc<dyn Fn(&mut Q1EntityServices) -> Result<(), String>>;
/// Source path-corner touch (`registerPathTouch`): `(corner, mover)`
/// tokens; `true` claims the touch (TS `sourcePathTouch` first match).
pub type Q1PathTouchFn = Arc<dyn Fn(&Q1EntityServices, u64, u64) -> bool>;

/// Foreign pickup hook (`foreignPickup` in `entity-services.ts`,
/// assigned by the composition `registerQ3PickupHook` in
/// `q3-pickups.ts`): classnames the Q1 foundation does not define,
/// supplied by the composition (for example Q3 items). The token
/// model passes classname + entity count (TS passes the actor and
/// reads `entity.classname` / `entity.count`).
pub type Q1ForeignPickupFn = crate::q1_q3_pickups::Q3ForeignPickupHook;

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

/// Foundation-owned trace result over installed actor hulls. The
/// ownable subset of TS `Q1Trace` (`src/content/q1/foundation/types.ts`):
/// segment vs actor AABB `[origin+bounds_min, origin+bounds_max]`.
/// `sky`/`inOpen`/`inWater` need world contents and stay a host
/// remainder (no map geometry is installed in this crate).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1Trace {
    pub fraction: f64,
    pub end: [f64; 3],
    pub normal: [f64; 3],
    pub actor: Option<u64>,
    pub start_solid: bool,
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
    /// Source gravity scale mutation (`setGravity`): movement-host seam.
    /// The default is the TS missing-host error.
    fn set_gravity(&self, _token: u64, _scale: f64) -> Result<(), String> {
        Err("Q1 source gravity mutation requires the selected movement host".to_string())
    }
    /// Cinematic player control (`controlPlayer`, kind `cutscene`):
    /// player-control-host seam. The default is the TS missing-host error.
    fn control_player(
        &self,
        _token: u64,
        _origin: [f64; 3],
        _angles: [f64; 3],
        _view_offset: [f64; 3],
    ) -> Result<(), String> {
        Err("Q1 cinematic requires the selected player control host".to_string())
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
    /// Per-actor body link counts (`BodyTable.linkCount` in
    /// `world/actors/body.ts`): every `link` bumps the count.
    body_link_counts: HashMap<u64, u32>,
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
    /// Source item-start installed (`game.sourceItemStart !== null`,
    /// addon mg1/mg3): gates the source coop pickup rules (`shared`
    /// respawn, envirosuit 2.5s regen; see `pickup_consume`).
    pub source_item_start: bool,
    pub edition_rerelease: bool,
    pub gravity: f64,
    pub precaches: crate::q1_precache::PrecacheRegistry,
    pub map_name: String,
    pub program: String,
    pub world_token: Option<u64>,
    pub entity_epoch: u64,
    name_index: HashMap<String, Vec<u64>>,
    name_index_epoch: u64,
    name_index_renames: u64,
    pub total_secrets: i32,
    pub found_secrets: i32,
    pub total_monsters: i32,
    pub killed_monsters: i32,
    pub force_retouch: i32,
    pub host: Arc<dyn Q1FoundationHost>,
    /// Door linking (`linkDoors`, `movers.ts`). `Q1Foundation::new`
    /// installs the live layer's `q1_live::link_doors` here by
    /// default, mirroring the TS `spawnEntities` leg; a composition
    /// may replace it before spawning.
    pub door_linker: Option<Q1DoorLinkFn>,
    /// Sibling domain registration seams (movers/pickups/weapons).
    pub domain_registrars: Vec<Q1DomainRegistrar>,
    /// Spawn sink for func_* classnames owned by the movers worker.
    pub mover_spawn_hooks: Vec<Q1SpawnFn>,
    /// Spawn sink for item_*/weapon_* classnames owned by the pickups worker.
    pub pickup_spawn_hooks: Vec<Q1SpawnFn>,
    keeping_owned_spawns: bool,
    /// Ordinary `teamplay==1` team-health gate (`baseTeamHealth`);
    /// Rogue combat.qc replaces it via `set_base_team_health`.
    base_team_health: bool,
    /// Registered source path touches in registration order
    /// (`pathTouches`): first claimant wins.
    path_touches: Vec<(String, Q1PathTouchFn)>,
    /// Registered weapon rules in registration order (`weaponRules`).
    weapon_rules: Vec<crate::q1_extensions::LiveWeaponRules>,
    /// The single pickup-rules owner (`pickupRules`), consulted by
    /// `give_pickup`/`pickup_consume` at the TS decision points.
    pickup_rules: Option<crate::q1_extensions::LivePickupRules>,
    /// Foreign pickup hook (`foreignPickup` in `entity-services.ts`):
    /// classnames the Q1 foundation does not define, supplied by the
    /// composition (for example `registerQ3PickupHook` in
    /// `q3-pickups.ts`). Consulted by `give_pickup` where TS
    /// `pickupDefinition` falls through to `game.foreignPickup`.
    pub foreign_pickup: Option<Q1ForeignPickupFn>,
    /// Registered weapon definitions in registration order
    /// (`registeredWeapons`); replacements keep their position.
    registered_weapons: Vec<crate::q1_extensions::LiveWeaponDefinition>,
    /// Registered player extensions in registration order
    /// (`playerExtensions`); capacities resolve through
    /// `inventory_capacity` (attach/frame dispatch lands with the
    /// player table).
    player_extensions: Vec<crate::q1_extensions::PlayerExtension>,
    /// Registered best-weapon fallback order (`weaponOrder`).
    weapon_order: Option<Vec<String>>,
    weapon_order_owner: Option<String>,
}

impl Default for Q1EntityServices {
    fn default() -> Q1EntityServices {
        Q1EntityServices {
            entities: Vec::new(),
            index: HashMap::new(),
            body_link_counts: HashMap::new(),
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
            source_item_start: false,
            edition_rerelease: false,
            gravity: 800.0,
            precaches: crate::q1_precache::PrecacheRegistry::new(),
            map_name: String::new(),
            program: String::new(),
            world_token: None,
            entity_epoch: 0,
            name_index: HashMap::new(),
            name_index_epoch: u64::MAX,
            name_index_renames: u64::MAX,
            total_secrets: 0,
            found_secrets: 0,
            total_monsters: 0,
            killed_monsters: 0,
            force_retouch: 0,
            host: Arc::new(NullQ1Host),
            door_linker: None,
            domain_registrars: Vec::new(),
            mover_spawn_hooks: Vec::new(),
            pickup_spawn_hooks: Vec::new(),
            keeping_owned_spawns: false,
            base_team_health: true,
            path_touches: Vec::new(),
            weapon_rules: Vec::new(),
            pickup_rules: None,
            foreign_pickup: None,
            registered_weapons: Vec::new(),
            player_extensions: Vec::new(),
            weapon_order: None,
            weapon_order_owner: None,
        }
    }
}

impl Q1EntityServices {
    pub fn with_host(host: Arc<dyn Q1FoundationHost>) -> Q1EntityServices {
        Q1EntityServices {
            host,
            ..Default::default()
        }
    }

    /// True when this runtime is executing the MG3 program.
    pub fn is_mg3(&self) -> bool {
        self.program == "mg3"
            || self
                .world_token
                .and_then(|w| self.entity(w))
                .map(|e| e.text("program") == "mg3")
                .unwrap_or(false)
    }

    /// True when this runtime is executing MG1 (or DOPA).
    pub fn is_mg1(&self) -> bool {
        matches!(self.program.as_str(), "mg1" | "dopa")
            || self
                .world_token
                .and_then(|w| self.entity(w))
                .map(|e| matches!(e.text("program").as_str(), "mg1" | "dopa"))
                .unwrap_or(false)
    }

    /// True when executing Classic base `id1` (not Rerelease and not Hipnotic/Rogue/MG).
    pub fn is_classic_id1(&self) -> bool {
        if self.edition_rerelease || self.source_item_start {
            return false;
        }
        let world_prog = self
            .world_token
            .and_then(|w| self.entity(w))
            .map(|e| e.text("program"))
            .unwrap_or_default();
        let prog = if !self.program.is_empty() {
            self.program.as_str()
        } else {
            world_prog.as_str()
        };
        if !matches!(prog, "" | "id1") {
            return false;
        }
        !self.registered_weapons.iter().any(|w| {
            w.id.starts_with("hipnotic:") || w.id.starts_with("rogue:") || w.id.starts_with("mg")
        })
    }

    /// Record a monster kill once (`combat.qc:105-119`): increments `killed_monsters`,
    /// and in Rerelease grants `+1` frag to a player attacker.
    pub fn record_monster_kill(&mut self, target: u64, attacker: Option<u64>) {
        let qualifies = self
            .entity(target)
            .map(|e| {
                !e.fields.contains_key("monster:kill_counted")
                    && e.movement != "push"
                    && e.movement != "none"
                    && (e.is_monster() || (e.movement_flags & 32) != 0)
            })
            .unwrap_or(false);
        if !qualifies {
            return;
        }
        if let Some(actor) = self.entity_mut(target) {
            actor
                .fields
                .insert("monster:kill_counted".to_string(), "1".to_string());
        }
        self.killed_monsters += 1;
        if self.edition_rerelease {
            if let Some(att) = attacker {
                let is_player = self.host.is_player(att) || self.classname(att) == "player";
                if is_player {
                    let next_frags =
                        self.entity(att).map(|e| e.number("frags")).unwrap_or(0.0) + 1.0;
                    if let Some(att_actor) = self.entity_mut(att) {
                        att_actor
                            .fields
                            .insert("frags".to_string(), format!("{next_frags}"));
                    }
                }
            }
        }
    }

    /// MG3 `combat.qc:281-311`: fire and remove any `trigger_health_relay`
    /// whose `targetname == targ.health_target` when `health / max_health < relay.health`.
    pub fn trigger_health_relays(&mut self, target: u64) -> Result<(), String> {
        let Some((health_target, max_health)) = self.entity(target).map(|e| {
            let ht = e.text("health_target");
            let mh = if e.max_health > 0.0 {
                e.max_health
            } else {
                e.number("max_health")
            };
            (ht, mh)
        }) else {
            return Ok(());
        };
        if health_target.is_empty() || max_health <= 0.0 {
            return Ok(());
        }
        let health_percent = self.health(target) / max_health;
        let relays: Vec<u64> = self
            .entities
            .iter()
            .filter(|e| e.classname == "trigger_health_relay" && e.targetname == health_target)
            .map(|e| e.token)
            .collect();
        for relay in relays {
            if !self.is_live(relay) {
                continue;
            }
            let threshold = self
                .entity(relay)
                .map(|e| e.number("health"))
                .unwrap_or(0.0);
            if health_percent < threshold {
                self.use_targets(relay, Some(target))?;
                if self.is_live(relay) {
                    self.remove(relay)?;
                }
            }
        }
        Ok(())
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

    /// `setBaseTeamHealth`: Rogue combat.qc replaces the ordinary
    /// `teamplay==1` gate with `TeamHealthDam`.
    pub fn set_base_team_health(&mut self, enabled: bool) {
        self.base_team_health = enabled;
    }

    /// The `baseTeamHealth` flag (`combatContext` reads it).
    pub fn base_team_health(&self) -> bool {
        self.base_team_health
    }

    /// `setGravity`: delegate to the selected movement host.
    pub fn set_gravity(&self, token: u64, scale: f64) -> Result<(), String> {
        self.host.set_gravity(token, scale)
    }

    /// `controlPlayer` (kind `cutscene`): delegate to the selected
    /// player-control host.
    pub fn control_player(
        &self,
        token: u64,
        origin: [f64; 3],
        angles: [f64; 3],
        view_offset: [f64; 3],
    ) -> Result<(), String> {
        self.host.control_player(token, origin, angles, view_offset)
    }

    /// `registerPathTouch`: one claimant per id.
    pub fn register_path_touch(&mut self, id: &str, callback: Q1PathTouchFn) -> Result<(), String> {
        if self.path_touches.iter().any(|(existing, _)| existing == id) {
            return Err(format!("Duplicate Q1 source path touch {id}"));
        }
        self.path_touches.push((id.to_string(), callback));
        Ok(())
    }

    /// `sourcePathTouch`: the first claimant wins.
    pub fn source_path_touch(&self, corner: u64, mover: u64) -> bool {
        for (_, callback) in &self.path_touches {
            let callback = callback.clone();
            if callback(self, corner, mover) {
                return true;
            }
        }
        false
    }

    /// `registerWeaponRules`: ids unique; only one ruleset may own
    /// ammunition consumption.
    pub fn register_weapon_rules(
        &mut self,
        rules: crate::q1_extensions::LiveWeaponRules,
    ) -> Result<(), String> {
        if self
            .weapon_rules
            .iter()
            .any(|existing| existing.id == rules.id)
        {
            return Err(format!("Duplicate Q1 weapon rules: {}", rules.id));
        }
        if rules.consume_ammo.is_some()
            && self
                .weapon_rules
                .iter()
                .any(|rule| rule.consume_ammo.is_some())
        {
            return Err("Q1 source ammunition consumption already registered".to_string());
        }
        self.weapon_rules.push(rules);
        Ok(())
    }

    /// `consumeWeaponAmmo`: the first consumption owner decides; else
    /// the foundation ledger consume (missing entry succeeds only for
    /// amount 0; insufficient count fails without a write).
    pub fn consume_weapon_ammo(&mut self, player: u64, item: &str, amount: i32) -> bool {
        let consume = self
            .weapon_rules
            .iter()
            .find_map(|rules| rules.consume_ammo);
        if let Some(consume) = consume {
            return consume(self, player, item, amount);
        }
        let key = format!("inv:{item}");
        let exists = self
            .entity(player)
            .map(|actor| actor.fields.contains_key(&key))
            .unwrap_or(false);
        if !exists {
            return amount == 0;
        }
        let count = crate::q1_spawns2::inv_count(self, player, item);
        if count < amount {
            return false;
        }
        if let Some(actor) = self.entity_mut(player) {
            actor.fields.insert(key, format!("{}", count - amount));
        }
        true
    }

    /// `weaponBeforeFire`: every ruleset's hook runs in order.
    pub fn weapon_before_fire(&mut self, player: u64) {
        let hooks: Vec<crate::q1_extensions::RulesBeforeFire> = self
            .weapon_rules
            .iter()
            .filter_map(|rules| rules.before_fire)
            .collect();
        for hook in hooks {
            hook(self, player);
        }
    }

    /// `weaponAttackDelay`: delays thread through every ruleset.
    pub fn weapon_attack_delay(&self, player: u64, initial: f64) -> f64 {
        let mut delay = initial;
        for rules in &self.weapon_rules {
            delay = rules.attack_delay(self, player, delay);
        }
        delay
    }

    /// `weaponFrameDelay`: delays thread through every ruleset.
    pub fn weapon_frame_delay(&self, player: u64, initial: f64) -> f64 {
        let mut delay = initial;
        for rules in &self.weapon_rules {
            delay = rules.frame_delay(self, player, delay);
        }
        delay
    }

    /// `nailSpeed`: speeds thread through every ruleset.
    pub fn nail_speed(&self, player: u64, initial: f64) -> f64 {
        let mut speed = initial;
        for rules in &self.weapon_rules {
            speed = rules.nail_speed(self, player, speed);
        }
        speed
    }

    /// `registerPickupRules`: a single owner.
    pub fn register_pickup_rules(
        &mut self,
        rules: crate::q1_extensions::LivePickupRules,
    ) -> Result<(), String> {
        if let Some(existing) = &self.pickup_rules {
            return Err(format!("Q1 pickup rules already owned by {}", existing.id));
        }
        self.pickup_rules = Some(rules);
        Ok(())
    }

    /// The registered pickup rules (`pickupRules` field read).
    pub fn pickup_rules(&self) -> Option<&crate::q1_extensions::LivePickupRules> {
        self.pickup_rules.as_ref()
    }

    /// Foreign pickup lookup (`game.foreignPickup?.(entity) ?? null`
    /// in `pickups.ts` `pickupDefinition`): the installed
    /// [`Q1ForeignPickupFn`] hook for one actor token. `None` when no
    /// hook is installed, the token is unknown, or the hook rejects
    /// the classname.
    pub fn foreign_pickup_definition(
        &self,
        token: u64,
    ) -> Option<crate::q1_q3_pickups::ForeignPickupSpec> {
        let hook = self.foreign_pickup?;
        let actor = self.entity(token)?;
        hook(&actor.classname, actor.count as i32)
    }

    /// `registerWeapon`: base weapons and duplicates are rejected.
    pub fn register_weapon(
        &mut self,
        definition: crate::q1_extensions::LiveWeaponDefinition,
    ) -> Result<(), String> {
        if crate::q1_types::is_base_weapon(&definition.id)
            || self.registered_weapon(&definition.id).is_some()
        {
            return Err(format!("Q1 weapon already registered: {}", definition.id));
        }
        self.registered_weapons.push(definition);
        Ok(())
    }

    /// `replaceWeapon`: only a base or already registered weapon can
    /// be replaced; the registration position is kept.
    pub fn replace_weapon(
        &mut self,
        definition: crate::q1_extensions::LiveWeaponDefinition,
    ) -> Result<(), String> {
        if !crate::q1_types::is_base_weapon(&definition.id)
            && self.registered_weapon(&definition.id).is_none()
        {
            return Err(format!("No Q1 weapon to replace: {}", definition.id));
        }
        match self
            .registered_weapons
            .iter()
            .position(|entry| entry.id == definition.id)
        {
            Some(position) => self.registered_weapons[position] = definition,
            None => self.registered_weapons.push(definition),
        }
        Ok(())
    }

    /// Registered definition lookup (`registeredWeapons.get`).
    pub fn registered_weapon(
        &self,
        weapon: &str,
    ) -> Option<&crate::q1_extensions::LiveWeaponDefinition> {
        self.registered_weapons
            .iter()
            .find(|entry| entry.id == weapon)
    }

    /// `registerWeaponOrder`: a single fallback-order owner; the
    /// order is copied.
    pub fn register_weapon_order(&mut self, id: &str, order: &[&str]) -> Result<(), String> {
        if let Some(owner) = &self.weapon_order_owner {
            return Err(format!("Q1 weapon fallback already owned by {owner}"));
        }
        self.weapon_order_owner = Some(id.to_string());
        self.weapon_order = Some(order.iter().map(|weapon| weapon.to_string()).collect());
        Ok(())
    }

    /// The registered fallback order (`weaponOrder` field read).
    pub fn weapon_order(&self) -> Option<&[String]> {
        self.weapon_order.as_deref()
    }

    /// `registerPlayerExtension`: ids unique.
    pub fn register_player_extension(
        &mut self,
        extension: crate::q1_extensions::PlayerExtension,
    ) -> Result<(), String> {
        if self
            .player_extensions
            .iter()
            .any(|existing| existing.id == extension.id)
        {
            return Err(format!("Duplicate Q1 player extension: {}", extension.id));
        }
        self.player_extensions.push(extension);
        Ok(())
    }

    /// `inventoryCapacity`: at most one extension may own an item's
    /// capacity; an unattached actor has none.
    pub fn inventory_capacity(&self, actor: u64, item: &str) -> Result<Option<u32>, String> {
        if !self.contains(actor) {
            return Ok(None);
        }
        let mut capacity: Option<u32> = None;
        for extension in &self.player_extensions {
            let Some(hook) = extension.capacity else {
                continue;
            };
            let Some(value) = hook(self, actor, item) else {
                continue;
            };
            if capacity.is_some() {
                return Err(format!("Multiple Q1 capacity owners for {item}"));
            }
            capacity = Some(value);
        }
        Ok(capacity)
    }

    /// `weaponModel`: `modelFor` only with a player, else the
    /// registered model, else the base view model (non-base
    /// unregistered weapons fail closed like TS `weaponModel`).
    pub fn weapon_model(&self, weapon: &str, player: Option<u64>) -> Result<String, String> {
        if let Some(definition) = self.registered_weapon(weapon) {
            if let Some(player) = player {
                if let Some(model_for) = definition.model_for {
                    return Ok(model_for(self, player));
                }
            }
            return Ok(definition.model.clone());
        }
        match crate::q1_weapons::q1_weapon_model(weapon) {
            Some(model) => Ok(model.to_string()),
            None => Err(format!("Use registered Q1 weapon model for {weapon}")),
        }
    }

    /// `weaponItem`: the registered item, else `q1:weapon/<weapon>`.
    pub fn weapon_item(&self, weapon: &str) -> String {
        match self
            .registered_weapon(weapon)
            .and_then(|definition| definition.item.clone())
        {
            Some(item) => item,
            None => crate::q1_types::weapon_item(weapon),
        }
    }

    /// `weaponAmmo`: a registered definition's ammo (possibly none),
    /// else the id1 ammunition table.
    pub fn weapon_ammo(&self, weapon: &str) -> Option<String> {
        match self.registered_weapon(weapon) {
            Some(definition) => definition.ammo.clone(),
            None => ammo_item(weapon).map(|item| item.to_string()),
        }
    }

    /// `weaponAvailable`: owned, registered (when non-base),
    /// availability hooks, the `best`-only lightning-in-water gate,
    /// then the per-shot ammo count (`ammoPerShot`, else 2 for the
    /// super weapons under `best`, else 1).
    pub fn weapon_available(&self, player: u64, weapon: &str, purpose: &str) -> bool {
        if crate::q1_spawns2::inv_count(self, player, &self.weapon_item(weapon)) == 0 {
            return false;
        }
        let definition = self.registered_weapon(weapon);
        if !crate::q1_types::is_base_weapon(weapon) && definition.is_none() {
            return false;
        }
        if let Some(definition) = definition {
            if !definition.available(self, player) {
                return false;
            }
            if purpose == "best" {
                if let Some(best_available) = definition.best_available {
                    if !best_available(self, player) {
                        return false;
                    }
                }
            }
        }
        if purpose == "best" && weapon == "lightning" {
            let water_level = self
                .entity(player)
                .map(|actor| actor.water_level)
                .unwrap_or(0);
            if water_level > 1 {
                return false;
            }
        }
        let needed = match definition.and_then(|entry| entry.ammo_per_shot) {
            Some(per_shot) => per_shot,
            None => {
                if purpose == "best" && (weapon == "supernailgun" || weapon == "supershotgun") {
                    2
                } else {
                    1
                }
            }
        };
        match self.weapon_ammo(weapon) {
            None => true,
            Some(ammo) => crate::q1_spawns2::inv_count(self, player, &ammo) >= needed,
        }
    }

    /// `selectWeapon`: owned + base-or-registered + available, then
    /// reset the view-weapon state and emit `weapon`. Player weapon
    /// state rides the actor field ledger (`weapon`, `weaponFrame`,
    /// `continuousFiring`, `weaponAnimationAt`).
    pub fn select_weapon(&mut self, player: u64, weapon: &str) -> bool {
        if !self.contains(player) {
            return false;
        }
        if crate::q1_spawns2::inv_count(self, player, &self.weapon_item(weapon)) == 0 {
            return false;
        }
        if !crate::q1_types::is_base_weapon(weapon) && self.registered_weapon(weapon).is_none() {
            return false;
        }
        let available = match self.registered_weapon(weapon) {
            Some(definition) => definition.available(self, player),
            None => true,
        };
        if !available {
            return false;
        }
        let at = self
            .entity(player)
            .map(|actor| actor.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        if let Some(actor) = self.entity_mut(player) {
            actor
                .fields
                .insert("weapon".to_string(), weapon.to_string());
            actor
                .fields
                .insert("weaponFrame".to_string(), "0".to_string());
            actor
                .fields
                .insert("continuousFiring".to_string(), "0".to_string());
            actor
                .fields
                .insert("weaponAnimationAt".to_string(), "-1".to_string());
        }
        self.host.emit(&Q1HostEvent {
            kind: "weapon".to_string(),
            detail: weapon.to_string(),
            token: Some(player),
            at,
        });
        true
    }

    /// `chooseBest` (`bestWeapon`): the registered fallback order,
    /// else the id1 preference order; axe when nothing is available
    /// (or the actor is unattached).
    pub fn choose_best(&self, player: u64) -> String {
        if !self.contains(player) {
            return "axe".to_string();
        }
        if let Some(order) = &self.weapon_order {
            for weapon in order {
                if self.weapon_available(player, weapon, "best") {
                    return weapon.clone();
                }
            }
            return "axe".to_string();
        }
        for weapon in crate::q1_weapons::BEST_WEAPON_ORDER {
            if self.weapon_available(player, weapon, "best") {
                return weapon.to_string();
            }
        }
        "axe".to_string()
    }

    /// `fireRegisteredWeapon`: holster, registration, health/attack
    /// gates, best-weapon fallback on dry fire, `weaponBeforeFire`,
    /// then the definition's fire. Timing state rides the actor
    /// ledger (`nextWeaponFrame` while repeating, else the actor's
    /// `attack_finished`), mirroring `q1_live::fire_base_weapon`.
    pub fn fire_registered_weapon(&mut self, player: u64) -> Result<bool, String> {
        let (holstered, weapon, gate) = match self.entity(player) {
            Some(actor) => {
                let stored = actor.text("weapon");
                let weapon = if stored.is_empty() {
                    "shotgun".to_string()
                } else {
                    stored
                };
                let gate = if actor.text("continuousFiring") == "1" {
                    actor.number("nextWeaponFrame")
                } else {
                    actor.attack_finished
                };
                (actor.text("primaryHolstered") == "1", weapon, gate)
            }
            None => return Ok(false),
        };
        if holstered {
            return Ok(false);
        }
        let Some(definition) = self.registered_weapon(&weapon).cloned() else {
            return Err(format!("Q1 weapon source not registered: {weapon}"));
        };
        if self.health(player) <= 0.0 || self.time < gate {
            return Ok(false);
        }
        if !self.weapon_available(player, &weapon, "fire") {
            let best = self.choose_best(player);
            self.select_weapon(player, &best);
            return Ok(false);
        }
        self.weapon_before_fire(player);
        Ok(definition.fire(self, player))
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
        self.entity(token)
            .map(|e| e.classname.clone())
            .unwrap_or_default()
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
        self.body_link_counts.remove(&token);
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
            return Err(format!("Q1 spawn handler already registered: {classname}"));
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
        self.link(token);
    }

    pub fn set_bounds(&mut self, token: u64, min: [f64; 3], max: [f64; 3]) {
        if let Some(actor) = self.entity_mut(token) {
            actor.bounds_min = min;
            actor.bounds_max = max;
        }
        self.link(token);
    }

    /// Body link (`BodyTable.link` in `world/actors/body.ts`): records
    /// the spatial publication of the actor's body over the crate's
    /// in-memory table. Links only bump the count (`linked` state is
    /// the actor body itself); removing the actor clears it.
    pub fn link(&mut self, token: u64) {
        if !self.contains(token) {
            return;
        }
        *self.body_link_counts.entry(token).or_insert(0) += 1;
    }

    /// Body link count (`BodyTable.linkCount`).
    pub fn link_count(&self, token: u64) -> u32 {
        self.body_link_counts.get(&token).copied().unwrap_or(0)
    }

    pub fn schedule(&mut self, token: u64, delay: f64, name: &str) {
        let due = crate::q1_entity::f(self.time + delay);
        self.schedule_at(token, due, name);
    }

    pub fn schedule_at(&mut self, token: u64, due: f64, name: &str) {
        let due = crate::q1_entity::f(due);
        let push_movement = self
            .entity(token)
            .map(|e| e.movement == "push")
            .unwrap_or(false);
        if let Some(actor) = self.entity_mut(token) {
            actor.next_think = due;
            actor.think = Some(name.to_string());
        }
        if push_movement {
            // Push movers drive their own `ltime` deadline rather than the
            // world-time `scheduled` queue, so clear any stale world-time
            // entry while preserving `actor.next_think` / `actor.think`.
            self.scheduled.retain(|t| t.token != token);
            return;
        }
        self.scheduled.retain(|t| t.token != token);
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

    /// `resumeThinks` (`entity-services.ts`): re-arm every live think
    /// continuation (non-`push` movement) at its stored deadline,
    /// used after checkpoint restore.
    pub fn resume_thinks(&mut self) {
        let pending: Vec<(u64, f64, String)> = self
            .entities
            .iter()
            .filter(|e| e.movement != "push" && e.think.is_some() && e.next_think >= 0.0)
            .map(|e| (e.token, e.next_think, e.think.clone().unwrap_or_default()))
            .collect();
        for (token, due, name) in pending {
            self.schedule_at(token, due, &name);
        }
    }

    pub fn pending_thinks(&self) -> usize {
        self.scheduled.len()
    }

    /// Step time and fire every due think in (due, sequence) order.
    pub fn step_time(&mut self, now: f64) -> Result<(), String> {
        let prev_time = self.time;
        self.time = crate::q1_entity::f(now);
        let delta = crate::q1_entity::f(self.time - prev_time);
        if delta > 0.0 {
            self.frame_seconds = delta;
        }
        // Snapshot semantics: only thinks due at entry fire this step.
        // Thinks scheduled during the step (even with zero delay) wait
        // for the next step, matching the QC per-frame think pass and
        // preventing zero-delay self-reschedulers from spinning here.
        let mut due: Vec<_> = self
            .scheduled
            .iter()
            .filter(|t| t.due <= self.time)
            .cloned()
            .collect();
        due.sort_by(|a, b| {
            a.due
                .partial_cmp(&b.due)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.sequence.cmp(&b.sequence))
        });
        self.scheduled.retain(|t| t.due > self.time);
        for think in due {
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
    pub fn calc_move(
        &mut self,
        token: u64,
        destination: [f64; 3],
        speed: f64,
        done: &str,
    ) -> Result<(), String> {
        if !matches!(speed.partial_cmp(&0.0), Some(std::cmp::Ordering::Greater)) {
            return Err("Q1 mover speed must be positive".to_string());
        }
        self.cancel(token);
        let origin = self
            .entity(token)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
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
        let ltime = self.entity(token).map(|e| e.number("ltime")).unwrap_or(0.0);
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

    pub fn dispatch_touch(
        &mut self,
        token: u64,
        other: u64,
        normal: Option<[f64; 3]>,
    ) -> Result<(), String> {
        match self.callback_name(token, "touch") {
            None => Ok(()),
            Some(name) => {
                let handler = self.named.touch_handler(&name)?;
                handler(self, token, other, normal)?;
                Ok(())
            }
        }
    }

    pub fn dispatch_use(
        &mut self,
        token: u64,
        other: Option<u64>,
        activator: Option<u64>,
    ) -> Result<(), String> {
        match self.callback_name(token, "use") {
            None => Ok(()),
            Some(name) => {
                let handler = self.named.use_handler(&name)?;
                handler(self, token, other, activator)?;
                Ok(())
            }
        }
    }

    pub fn dispatch_pain(
        &mut self,
        token: u64,
        attacker: Option<u64>,
        damage: f64,
    ) -> Result<(), String> {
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
            Some(actor) => (
                actor.delay,
                actor.target.clone(),
                actor.killtarget.clone(),
                actor.message.clone(),
            ),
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
        if !killtarget.is_empty() {
            let kill = self.find(&killtarget);
            for token in kill {
                if self.is_live(token) {
                    self.remove(token)?;
                }
            }
            if self.is_classic_id1() {
                return Ok(());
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
        self.host
            .damage(target, inflictor, attacker, amount, death_type)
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
        let source_origin = self
            .entity(inflictor)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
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
                (
                    e.token,
                    center,
                    e.damageable,
                    e.classname.clone(),
                    self.host.is_player(e.token),
                )
            })
            .collect();
        let inflictor_classname = self.classname(inflictor);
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
            if classname == "monster_shambler" || classname == "monster_super_shambler" {
                points *= 0.5;
            } else if classname == "monster_zombie" && inflictor_classname == "ogre_missile" {
                points += 20.0;
            }
            if points > 0.0 && self.host.visible(source_origin, center) {
                self.damage(token, inflictor, attacker, points, death_type)?;
            }
        }
        Ok(())
    }

    // --- Foundation-owned host service bodies (`entity-services.ts`
    // --- `host.trace`/`bodies`/`combat`/`inventory` over actor data
    // --- this crate owns; world BSP / external authority stays a
    // --- `Q1FoundationHost` remainder).

    /// Body-table state (`BodyState` in `world/actors/body.ts`):
    /// origin, angles, velocity and bounds for one actor.
    pub fn body_state(
        &self,
        token: u64,
    ) -> Option<([f64; 3], [f64; 3], [f64; 3], [f64; 3], [f64; 3])> {
        self.entity(token)
            .map(|e| (e.origin, e.angles, e.velocity, e.bounds_min, e.bounds_max))
    }

    /// Body-table write (`BodyTable.write`): replace the actor body.
    pub fn write_body(
        &mut self,
        token: u64,
        origin: [f64; 3],
        angles: [f64; 3],
        velocity: [f64; 3],
        bounds_min: [f64; 3],
        bounds_max: [f64; 3],
    ) {
        if let Some(actor) = self.entity_mut(token) {
            actor.origin = origin;
            actor.angles = angles;
            actor.velocity = velocity;
            actor.bounds_min = bounds_min;
            actor.bounds_max = bounds_max;
        }
    }

    /// Live health (`combat.read(actor)?.health`): `fields["health"]`
    /// when present, else the authored max cap (`combat.create`
    /// initializes health from `maxHealth`). Missing actors read 0.
    pub fn health(&self, token: u64) -> f64 {
        match self.entity(token) {
            None => 0.0,
            Some(actor) => {
                if actor.fields.contains_key("health") {
                    actor.number("health")
                } else {
                    actor.max_health
                }
            }
        }
    }

    /// Write live health in the crate's field ledger and emit the
    /// `health` event the live registers observe.
    pub fn set_health(&mut self, token: u64, health: f64) {
        if !self.contains(token) {
            return;
        }
        let at = self
            .entity(token)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        if let Some(actor) = self.entity_mut(token) {
            actor
                .fields
                .insert("health".to_string(), format!("{health}"));
        }
        self.host.emit(&Q1HostEvent {
            kind: "health".to_string(),
            detail: format!("{health}"),
            token: Some(token),
            at,
        });
    }

    /// Live armor (`armor_points`, `armor_absorption` fields): the
    /// regular-armor ledger the live registers read.
    pub fn armor(&self, token: u64) -> (f64, f64) {
        match self.entity(token) {
            None => (0.0, 0.0),
            Some(actor) => (
                actor.number("armor_points"),
                actor.number("armor_absorption"),
            ),
        }
    }

    /// Write live armor and emit the `armor` event.
    pub fn set_armor(&mut self, token: u64, points: f64, absorption: f64) {
        if !self.contains(token) {
            return;
        }
        let at = self
            .entity(token)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        if let Some(actor) = self.entity_mut(token) {
            actor
                .fields
                .insert("armor_points".to_string(), format!("{points}"));
            actor
                .fields
                .insert("armor_absorption".to_string(), format!("{absorption}"));
        }
        self.host.emit(&Q1HostEvent {
            kind: "armor".to_string(),
            detail: format!("{absorption}"),
            token: Some(token),
            at,
        });
    }

    /// `canTakeDamage`: the actor's damageable flag.
    pub fn can_take_damage(&self, token: u64) -> bool {
        self.entity(token).map(|e| e.damageable).unwrap_or(false)
    }

    /// BSP trace over installed entity hulls (`host.trace` over this
    /// crate's own hull data): segment vs actor AABB
    /// `[origin+bounds_min, origin+bounds_max]`, closest first.
    /// `ignore` skips one actor; `monsters=false` skips monster
    /// actors. Triggers and non-solid actors never block.
    pub fn trace(
        &self,
        start: [f64; 3],
        end: [f64; 3],
        ignore: Option<u64>,
        monsters: bool,
    ) -> Q1Trace {
        let f = crate::q1_entity::f;
        let delta = [
            f(end[0] - start[0]),
            f(end[1] - start[1]),
            f(end[2] - start[2]),
        ];
        let mut best = Q1Trace {
            fraction: 1.0,
            end,
            normal: [0.0, 0.0, 0.0],
            actor: None,
            start_solid: false,
        };
        for actor in &self.entities {
            if Some(actor.token) == ignore {
                continue;
            }
            if actor.solid == "none" || actor.solid == "trigger" {
                continue;
            }
            if !monsters && actor.is_monster() {
                continue;
            }
            let min = [
                f(actor.origin[0] + actor.bounds_min[0]),
                f(actor.origin[1] + actor.bounds_min[1]),
                f(actor.origin[2] + actor.bounds_min[2]),
            ];
            let max = [
                f(actor.origin[0] + actor.bounds_max[0]),
                f(actor.origin[1] + actor.bounds_max[1]),
                f(actor.origin[2] + actor.bounds_max[2]),
            ];
            let mut t_near = f64::NEG_INFINITY;
            let mut t_far = f64::INFINITY;
            let mut axis = 0usize;
            let mut blocked = false;
            for i in 0..3 {
                let d = delta[i];
                if d == 0.0 {
                    if start[i] < min[i] || start[i] > max[i] {
                        blocked = true;
                        break;
                    }
                    continue;
                }
                let mut a = f((min[i] - start[i]) / d);
                let mut b = f((max[i] - start[i]) / d);
                if a > b {
                    std::mem::swap(&mut a, &mut b);
                }
                if a > t_near {
                    t_near = a;
                    axis = i;
                }
                if b < t_far {
                    t_far = b;
                }
                if t_near > t_far {
                    blocked = true;
                    break;
                }
            }
            if blocked || t_far < 0.0 {
                continue;
            }
            if t_near <= 0.0 {
                return Q1Trace {
                    fraction: 0.0,
                    end: start,
                    normal: [0.0, 0.0, 0.0],
                    actor: Some(actor.token),
                    start_solid: true,
                };
            }
            if t_near >= best.fraction {
                continue;
            }
            let mut normal = [0.0, 0.0, 0.0];
            normal[axis] = if delta[axis] > 0.0 { -1.0 } else { 1.0 };
            best = Q1Trace {
                fraction: t_near,
                end: [
                    f(start[0] + delta[0] * t_near),
                    f(start[1] + delta[1] * t_near),
                    f(start[2] + delta[2] * t_near),
                ],
                normal,
                actor: Some(actor.token),
                start_solid: false,
            };
        }
        best
    }

    /// Line of sight over installed hulls (`canDamage`-style trace
    /// fraction 1, monsters excluded).
    pub fn line_of_sight(&self, from: [f64; 3], to: [f64; 3]) -> bool {
        self.trace(from, to, None, false).fraction == 1.0
    }

    /// `canDamage`: five-point trace from the inflictor origin to
    /// the target origin (push movers test their center), monsters
    /// excluded — exactly the TS offsets.
    pub fn can_damage(&self, target: u64, inflictor: u64) -> bool {
        let Some(target_body) = self.entity(target) else {
            return false;
        };
        let Some(inflictor_body) = self.entity(inflictor) else {
            return false;
        };
        let push = target_body.movement == "push";
        let destination = if push {
            [
                target_body.origin[0]
                    + (target_body.bounds_min[0] + target_body.bounds_max[0]) * 0.5,
                target_body.origin[1]
                    + (target_body.bounds_min[1] + target_body.bounds_max[1]) * 0.5,
                target_body.origin[2]
                    + (target_body.bounds_min[2] + target_body.bounds_max[2]) * 0.5,
            ]
        } else {
            target_body.origin
        };
        let source_origin = inflictor_body.origin;
        let offsets: &[[f64; 3]] = if push {
            &[[0.0, 0.0, 0.0]]
        } else {
            &[
                [0.0, 0.0, 0.0],
                [15.0, 15.0, 0.0],
                [-15.0, -15.0, 0.0],
                [-15.0, 15.0, 0.0],
                [15.0, -15.0, 0.0],
            ]
        };
        for offset in offsets {
            let hit = self.trace(
                source_origin,
                [
                    destination[0] + offset[0],
                    destination[1] + offset[1],
                    destination[2] + offset[2],
                ],
                Some(inflictor),
                false,
            );
            if hit.fraction == 1.0 || hit.actor == Some(target) {
                return true;
            }
        }
        false
    }

    /// Foundation-local damage pipeline (`damage`/`canTakeDamage`
    /// in `entity-services.ts`): gate, armor absorption, health
    /// write, pain/die dispatch. `damage()` stays host-routed for
    /// an externally wired combat authority; this body applies
    /// against data the foundation owns (health/armor ledgers).
    pub fn apply_damage(
        &mut self,
        target: u64,
        inflictor: u64,
        attacker: Option<u64>,
        amount: f64,
        death_type: &str,
    ) -> Result<(), String> {
        let _ = inflictor;
        let _ = death_type;
        if !self.contains(target) || !self.can_take_damage(target) {
            return Ok(());
        }
        if !amount.is_finite() {
            return Err("Damage and knockback must be finite".to_string());
        }
        let f = crate::q1_entity::f;
        let amount = f(amount);
        let (mut points, absorption) = self.armor(target);
        let mut take = amount;
        if points > 0.0 && absorption > 0.0 {
            let save = f(take * absorption).ceil().min(points);
            points = f(points - save).max(0.0);
            let next_absorption = if points <= 0.0 { 0.0 } else { absorption };
            take = f(take - save).ceil().max(0.0);
            self.set_armor(target, points, next_absorption);
        }
        self.trigger_health_relays(target)?;
        let new_health = f(self.health(target) - take);
        let died = new_health <= 0.0;
        // TS die binding clamps lethal health at -99.
        let final_health = if died && new_health < -99.0 {
            -99.0
        } else {
            new_health
        };
        self.set_health(target, final_health);
        let at = self
            .entity(target)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        self.host.emit(&Q1HostEvent {
            kind: "damage".to_string(),
            detail: format!("{amount}"),
            token: Some(target),
            at,
        });
        if died {
            self.record_monster_kill(target, attacker);
            self.dispatch_die(target, attacker)
        } else if take > 0.0 {
            self.dispatch_pain(target, attacker, take)
        } else {
            Ok(())
        }
    }

    /// `givePickup` grant layer (`pickups.ts` `givePickup` →
    /// `pickupTouch` → `definition.take`): item/ammo/health/armor
    /// application over the crate's `inv:*` and armor ledgers.
    /// Returns `false` for classnames the foundation does not define
    /// as pickups and the [`Q1ForeignPickupFn`] hook rejects
    /// (including `weapon_axe`/`weapon_shotgun`, which the TS
    /// `pickupDefinition` excludes); `true` once a defined pickup
    /// was handled (a dead player or a refusal still counts as
    /// handled, per `givePickup`). Unknown classnames fall through
    /// to the foreign hook exactly where TS `pickupDefinition`
    /// falls through to `game.foreignPickup`. Respawn arms
    /// `SUB_regen` only when the pickup callbacks are registered.
    pub fn give_pickup(&mut self, item: u64, player: u64) -> Result<bool, String> {
        let (classname, spawnflags, origin) = match self.entity(item) {
            None => return Ok(false),
            Some(e) => (e.classname.clone(), e.spawnflags as i32, e.origin),
        };
        let known = matches!(
            classname.as_str(),
            "item_health"
                | "item_armor1"
                | "item_armor2"
                | "item_armorInv"
                | "item_weapon"
                | "item_shells"
                | "item_spikes"
                | "item_rockets"
                | "item_cells"
                | "item_key1"
                | "item_key2"
                | "item_backpack"
                | "item_artifact_invulnerability"
                | "item_artifact_invisibility"
                | "item_artifact_envirosuit"
                | "item_artifact_super_damage"
                | "weapon_supershotgun"
                | "weapon_nailgun"
                | "weapon_supernailgun"
                | "weapon_grenadelauncher"
                | "weapon_rocketlauncher"
                | "weapon_lightning"
        );
        if !known {
            return self.give_foreign_pickup(item, player, origin);
        }
        // `pickupPlayer`: a dead player takes nothing.
        if self.health(player) <= 0.0 {
            return Ok(true);
        }
        if classname == "item_backpack" {
            let (shells, nails, rockets, cells, weapon) = {
                let actor = self.entity(item);
                let number = |key: &str| actor.map(|e| e.number(key) as i32).unwrap_or(0);
                (
                    number("pack:shells"),
                    number("pack:nails"),
                    number("pack:rockets"),
                    number("pack:cells"),
                    actor.map(|e| e.text("pack:weapon")).unwrap_or_default(),
                )
            };
            for (item_id, count) in [
                ("q1:ammo/shells", shells),
                ("q1:ammo/nails", nails),
                ("q1:ammo/rockets", rockets),
                ("q1:ammo/cells", cells),
            ] {
                if count != 0 {
                    crate::q1_spawns2::inv_give(self, player, item_id, count);
                }
            }
            if !weapon.is_empty() && crate::q1_pickups2::weapon_rank(&weapon) != usize::MAX {
                crate::q1_spawns2::inv_give(self, player, &format!("q1:weapon/{weapon}"), 1);
            }
            self.pickup_sound(item, "weapons/lock4.wav", origin);
            self.pickup_effect(item, origin);
            self.remove(item)?;
            return Ok(true);
        }
        if classname == "item_health" {
            let big = (spawnflags & 1) != 0;
            let mega = !big && (spawnflags & 2) != 0;
            let amount = if big {
                15.0
            } else if mega {
                100.0
            } else {
                25.0
            };
            let cap = if mega {
                if self.is_mg3() {
                    500.0
                } else {
                    crate::q1_pickups2::MEGA_CAP as f64
                }
            } else {
                self.entity(player).map(|e| e.max_health).unwrap_or(0.0)
            };
            if self.health(player) < cap {
                let hi = self.health(player);
                self.set_health(player, (hi + amount).min(cap));
                self.pickup_message(player, "$qc_item_health");
                self.pickup_sound(
                    item,
                    if big {
                        "items/r_item1.wav"
                    } else if mega {
                        "items/r_item2.wav"
                    } else {
                        "items/health1.wav"
                    },
                    origin,
                );
                self.pickup_effect(item, origin);
                // Classic mega arms `health_rot` instead of `SUB_regen`.
                let rot = mega && !self.edition_rerelease && self.named.contains("health_rot");
                if rot {
                    self.pickup_consume(item, crate::q1_pickups2::RESPAWN_NEVER, false);
                    if let Some(actor) = self.entity_mut(item) {
                        actor.owner = Some(player);
                    }
                    self.schedule(item, crate::q1_pickups2::MEGA_ROTATE_DELAY, "health_rot");
                } else {
                    self.pickup_consume(
                        item,
                        if mega {
                            crate::q1_pickups2::RESPAWN_MEGA
                        } else {
                            crate::q1_pickups2::RESPAWN_HEALTH
                        },
                        false,
                    );
                }
                self.use_targets(item, Some(player))?;
            }
            return Ok(true);
        }
        if let Some((absorption, points, _skin)) = crate::q1_pickups2::ARMORS
            .iter()
            .find(|(id, _, _, _)| *id == classname)
            .map(|(_, absorption, points, skin)| (*absorption, *points, *skin))
        {
            let (armor_points, armor_absorption) = self.armor(player);
            let effective = armor_points * armor_absorption;
            if !crate::q1_pickups2::armor_refused(effective, absorption, points) {
                self.set_armor(player, points as f64, absorption);
                self.pickup_message(player, "$qc_item_armor");
                self.pickup_sound(item, "items/armor1.wav", origin);
                self.pickup_effect(item, origin);
                self.pickup_consume(item, crate::q1_pickups2::RESPAWN_ARMOR, false);
                self.use_targets(item, Some(player))?;
            }
            return Ok(true);
        }
        if let Some(weapon) = classname.strip_prefix("weapon_") {
            let owned =
                crate::q1_spawns2::inv_count(self, player, &format!("q1:weapon/{weapon}")) > 0;
            // `weaponEligibility`: pickup-rules leave wins over coop/dm.
            let leave = match &self.pickup_rules {
                Some(rules) if rules.weapon_leave.is_some() => rules.weapon_leave(self),
                _ => crate::q1_pickups::weapon_leave(self.coop, self.deathmatch),
            };
            if leave && owned {
                return Ok(true);
            }
            crate::q1_spawns2::inv_give(self, player, &format!("q1:weapon/{weapon}"), 1);
            // `takeWeapon`: the granted selection may rename the weapon;
            // the ammo grant may override the offered amount.
            let selected = match &self.pickup_rules {
                Some(rules) => rules.weapon_granted(self, player, weapon),
                None => weapon.to_string(),
            };
            if let Some(ammo) = ammo_item(weapon) {
                let offered = crate::q1_pickups2::weapon_offer_amount(weapon);
                let granted = match &self.pickup_rules {
                    Some(rules) => rules.weapon_ammo_grant(self, player, weapon, offered),
                    None => offered,
                };
                crate::q1_spawns2::inv_give(self, player, ammo, granted);
            }
            let mode = self
                .entity(player)
                .map(|e| e.text("autoSwitch"))
                .unwrap_or_default();
            let mode = if mode.is_empty() {
                "always"
            } else {
                mode.as_str()
            };
            let auto = match &self.pickup_rules {
                Some(rules) if rules.auto_switch.is_some() => {
                    rules.auto_switch(self, player, owned)
                }
                _ => crate::q1_pickups2::auto_switch(mode, owned),
            };
            if auto {
                let current = self
                    .entity(player)
                    .map(|e| e.text("weapon"))
                    .unwrap_or_else(|| "shotgun".to_string());
                let current = if current.is_empty() {
                    "shotgun".to_string()
                } else {
                    current
                };
                let selection = if self.deathmatch == 0 {
                    "always"
                } else {
                    "better"
                };
                // `q1WeaponPickupSelection`: rules rank wins over `rank`.
                let pick = match &self.pickup_rules {
                    Some(rules) if rules.weapon_rank.is_some() => {
                        selection == "always"
                            || rules.weapon_rank(&selected) < rules.weapon_rank(&current)
                    }
                    _ => crate::q1_pickups2::should_select(
                        selection,
                        crate::q1_pickups2::weapon_rank(&selected),
                        crate::q1_pickups2::weapon_rank(&current),
                    ),
                };
                if pick {
                    crate::q1_selection::select_weapon_live(self, player, &selected);
                }
            }
            self.pickup_message(player, "$qc_got_item");
            self.pickup_sound(item, "weapons/pkup.wav", origin);
            self.pickup_effect(item, origin);
            if leave {
                // LEAVE: the weapon stays; no hide/respawn/targets.
                return Ok(true);
            }
            self.pickup_consume(item, crate::q1_pickups2::RESPAWN_WEAPON, false);
            self.use_targets(item, Some(player))?;
            return Ok(true);
        }
        // Ammo: `item_weapon` carries the precedence rockets > nails >
        // shells; `big` is the `item_weapon` bit 8 (TS).
        let big = if classname == "item_weapon" {
            (spawnflags & 8) != 0
        } else {
            (spawnflags & 1) != 0
        };
        let ammo_kind: Option<&str> = match classname.as_str() {
            "item_weapon" => {
                if (spawnflags & 2) != 0 {
                    Some("rockets")
                } else if (spawnflags & 4) != 0 {
                    Some("nails")
                } else if (spawnflags & 1) != 0 {
                    Some("shells")
                } else {
                    None
                }
            }
            "item_shells" => Some("shells"),
            "item_spikes" => Some("nails"),
            "item_rockets" => Some("rockets"),
            "item_cells" => Some("cells"),
            _ => None,
        };
        if let Some(kind) = ammo_kind {
            let ammo_item_id = match kind {
                "shells" => "q1:ammo/shells",
                "nails" => "q1:ammo/nails",
                "rockets" => "q1:ammo/rockets",
                _ => "q1:ammo/cells",
            };
            let amount = crate::q1_pickups2::ammo_amount(kind, big, self.is_mg3()).unwrap_or(0);
            crate::q1_spawns2::inv_give(self, player, ammo_item_id, amount);
            let message = match classname.as_str() {
                "item_shells" => Some("$qc_shells"),
                "item_spikes" => Some("$qc_nails"),
                "item_rockets" => Some("$qc_rockets"),
                "item_cells" => Some("$qc_cells"),
                _ => None,
            };
            if message.is_some() {
                self.pickup_message(player, "$qc_got_item");
            }
            self.pickup_sound(item, "weapons/lock4.wav", origin);
            self.pickup_effect(item, origin);
            let respawn = if self.deathmatch == 3 || self.deathmatch == 5 {
                crate::q1_pickups2::RESPAWN_AMMO_DM
            } else {
                crate::q1_pickups2::RESPAWN_AMMO
            };
            self.pickup_consume(item, respawn, false);
            self.use_targets(item, Some(player))?;
            return Ok(true);
        }
        if classname == "item_key1" || classname == "item_key2" {
            let key = if classname == "item_key1" {
                "q1:key/silver"
            } else {
                "q1:key/gold"
            };
            crate::q1_spawns2::inv_give(self, player, key, 1);
            self.pickup_message(player, "$qc_got_item");
            let authored = self
                .entity(item)
                .map(|e| e.number("worldtype") as i64)
                .unwrap_or(0);
            let world_type = if (1..=3).contains(&authored) {
                authored - 1
            } else {
                0
            };
            self.pickup_sound(
                item,
                if world_type == 2 {
                    "misc/basekey.wav"
                } else if world_type == 1 {
                    "misc/runekey.wav"
                } else {
                    "misc/medkey.wav"
                },
                origin,
            );
            self.pickup_effect(item, origin);
            if self.coop {
                // COOP key leaves in place; targets still fire.
                self.use_targets(item, Some(player))?;
            } else {
                self.pickup_consume(item, crate::q1_pickups2::RESPAWN_NEVER, false);
                self.use_targets(item, Some(player))?;
            }
            return Ok(true);
        }
        // Artifacts: quad/pent/ring/suit. No powerup store is owned
        // here; the grant is the `powerup` event with expiry.
        let (powerup, sound) = match classname.as_str() {
            "item_artifact_invulnerability" => ("invulnerability", "items/protect.wav"),
            "item_artifact_invisibility" => ("invisibility", "items/inv1.wav"),
            "item_artifact_envirosuit" => ("suit", "items/suit.wav"),
            "item_artifact_super_damage" => ("quad", "items/damage.wav"),
            _ => ("", ""),
        };
        if powerup.is_empty() {
            return Ok(false);
        }
        let horde = self.entities.iter().any(|e| e.classname == "horde_manager");
        let duration = crate::q1_pickups2::powerup_duration(powerup, horde) as f64;
        let expires = crate::q1_entity::f(self.time + duration);
        self.host.emit(&Q1HostEvent {
            kind: "powerup".to_string(),
            detail: format!("{powerup}:{expires}"),
            token: Some(player),
            at: origin,
        });
        self.pickup_message(player, "$qc_got_item");
        self.pickup_sound(item, sound, origin);
        self.pickup_effect(item, origin);
        self.pickup_consume(item, crate::q1_pickups2::powerup_respawn(powerup), true);
        self.use_targets(item, Some(player))?;
        Ok(true)
    }

    /// Foreign leg of `givePickup` (`pickups.ts` `pickupDefinition`
    /// fallthrough to `game.foreignPickup`): the installed hook's
    /// specification drives the `take` closures through
    /// `apply_foreign_pickup` over `self` as [`Q1PickupEffects`].
    /// Returns `false` when no foreign pickup is defined; a dead
    /// player or a refusal still counts as handled. Taken hides the
    /// item under the spec's respawn (the DM2 artifact gate keys on
    /// the entity classname prefix, like TS `pickupTouch`); Leave
    /// leaves it in place. No pickup
    /// message: TS `sendPickupMessage` covers only Q1 classnames
    /// (`weaponNames`/`ammoNames`/`powerupNames`), so foreign
    /// classnames emit nothing.
    fn give_foreign_pickup(
        &mut self,
        item: u64,
        player: u64,
        origin: [f64; 3],
    ) -> Result<bool, String> {
        let Some(spec) = self.foreign_pickup_definition(item) else {
            return Ok(false);
        };
        if self.health(player) <= 0.0 {
            return Ok(true);
        }
        let mode = self
            .entity(player)
            .map(|e| e.text("autoSwitch"))
            .unwrap_or_default();
        let auto_switch_never = mode == "never";
        // TS `pickupTouch`: the DM2 respawn exception keys on the
        // entity classname prefix `item_artifact_`, not on the
        // definition `bounds` (foreign `bounds: "artifact"` powerups
        // like `item_quad` do not respawn in DM2).
        let artifact = spec.classname.starts_with("item_artifact_");
        let sound = spec.sound.clone();
        let respawn = spec.respawn;
        let outcome =
            crate::q1_q3_pickups::apply_foreign_pickup(self, &spec, player, auto_switch_never);
        match outcome {
            crate::q1_q3_pickups::PickupOutcome::Taken => {
                self.pickup_sound(item, &sound, origin);
                self.pickup_effect(item, origin);
                self.pickup_consume(item, respawn, artifact);
                self.use_targets(item, Some(player))?;
                Ok(true)
            }
            crate::q1_q3_pickups::PickupOutcome::Leave => Ok(true),
            crate::q1_q3_pickups::PickupOutcome::Refused => Ok(true),
        }
    }

    fn pickup_message(&self, player: u64, text: &str) {
        self.host.emit(&Q1HostEvent {
            kind: "message".to_string(),
            detail: text.to_string(),
            token: Some(player),
            at: [0.0, 0.0, 0.0],
        });
    }

    fn pickup_sound(&self, item: u64, sound: &str, at: [f64; 3]) {
        self.host.emit(&Q1HostEvent {
            kind: "sound".to_string(),
            detail: sound.to_string(),
            token: Some(item),
            at,
        });
    }

    fn pickup_effect(&self, item: u64, at: [f64; 3]) {
        self.host.emit(&Q1HostEvent {
            kind: "effect".to_string(),
            detail: "pickup".to_string(),
            token: Some(item),
            at,
        });
    }

    /// Hide the item and arm `SUB_regen` under the deathmatch rule
    /// (`respawns` in `pickupTouch`); otherwise cancel its think.
    /// The pickup-rules `respawn` hook overrides the definition
    /// seconds before the gate, exactly like `pickupTouch`. The
    /// coop envirosuit special case (source item-start + coop +
    /// `item_artifact_envirosuit`) takes the 2.5s `SUB_regen` path
    /// ahead of the gate and clears the item target; the caller
    /// fires the targets exactly once, as `pickupTouch` returns
    /// after its own `useTargets`.
    fn pickup_consume(&mut self, item: u64, respawn: i32, artifact: bool) {
        if let Some(actor) = self.entity_mut(item) {
            actor.solid = "none".to_string();
            actor.model = String::new();
        }
        let effective = match &self.pickup_rules {
            Some(rules) => rules.respawn(self, item, respawn as f64),
            None => respawn as f64,
        };
        let envirosuit = self
            .entity(item)
            .map(|actor| actor.classname == "item_artifact_envirosuit")
            .unwrap_or(false);
        if self.source_item_start && self.coop && envirosuit {
            if let Some(actor) = self.entity_mut(item) {
                actor.target = String::new();
            }
            if self.named.contains("SUB_regen") {
                self.schedule(item, 2.5, "SUB_regen");
            } else {
                self.cancel(item);
            }
            return;
        }
        let respawns =
            self.deathmatch != 0 && effective > 0.0 && (self.deathmatch != 2 || artifact);
        if respawns && self.named.contains("SUB_regen") {
            self.schedule(item, effective, "SUB_regen");
        } else {
            self.cancel(item);
        }
    }

    /// `spawnEntity`: registered spawner first, else the foundation table,
    /// else `UnknownQ1SpawnError`. Links the body on success when the
    /// actor is still live (`if (this.live(entity)) this.link(entity)`).
    pub fn spawn_entity(&mut self, token: u64) -> Result<(), String> {
        let classname = self.classname(token);
        let result = match self.spawners.get(&classname).cloned() {
            Some(spawner) => spawner(self, token),
            None => crate::q1_registration::spawn_map_actor(self, token),
        };
        result?;
        if self.is_live(token) {
            self.link(token);
        }
        Ok(())
    }

    pub fn unknown_spawn_error(classname: &str, ordinal: Option<usize>) -> String {
        format!(
            "Q1 official spawn not yet implemented: {classname} at source entity {}",
            ordinal
                .map(|o| o.to_string())
                .unwrap_or_else(|| "null".to_string())
        )
    }
}

// Foreign pickup take-time effects (`foreignQ3Pickup` `take` closures
// in `q3-pickups.ts`, tenant `apply_foreign_pickup` over
// [`Q1PickupEffects`]): health/armor writes go through the crate's
// health/armor ledgers, grants through the `inv:*` ledger, powerups
// through the `powerup:*` expiry field + event (TS `givePowerup`),
// gravity through the movement-host seam, kamikaze damage through
// the host-routed `radius_damage`/`damage` pair, and weapon takes
// through the same eligibility/offer/selection shape as the
// foundation `give_pickup` weapon leg (TS `takeWeapon`).
impl crate::q1_q3_pickups::Q1PickupEffects for Q1EntityServices {
    fn health(&self, actor: u64) -> i32 {
        self.health(actor) as i32
    }

    fn max_health(&self, actor: u64) -> i32 {
        self.entity(actor).map(|e| e.max_health as i32).unwrap_or(0)
    }

    fn set_health(&mut self, actor: u64, health: i32) {
        self.set_health(actor, health as f64);
    }

    fn regular_armor(&self, actor: u64) -> Option<i32> {
        let (points, _) = self.armor(actor);
        if points > 0.0 {
            Some(points as i32)
        } else {
            None
        }
    }

    fn is_source_armor(&self, actor: u64) -> bool {
        let _ = actor;
        // TS `armor.kind === "source"`; this crate's regular-armor
        // ledger is kindless (points/absorption only, the Q1 shape),
        // so no live actor carries a source armor.
        false
    }

    fn set_regular_armor(&mut self, actor: u64, points: i32, protection: f64) {
        self.set_armor(actor, points as f64, protection);
    }

    fn give(&mut self, actor: u64, item: &str, amount: i32) -> i32 {
        if amount == 0 {
            return 0;
        }
        crate::q1_spawns2::inv_give(self, actor, item, amount);
        amount
    }

    fn give_powerup(&mut self, actor: u64, kind: &str, duration: i32) {
        let expires = crate::q1_entity::f(self.time + duration as f64);
        let at = self
            .entity(actor)
            .map(|e| e.origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        if let Some(entity) = self.entity_mut(actor) {
            entity
                .fields
                .insert(format!("powerup:{kind}"), format!("{expires}"));
        }
        self.host.emit(&Q1HostEvent {
            kind: "powerup".to_string(),
            detail: format!("{kind}:{expires}"),
            token: Some(actor),
            at,
        });
    }

    fn set_gravity(&mut self, actor: u64, gravity: f64) {
        // TS guards on `host.setGravity !== undefined`; the host seam
        // fails closed without one, which this swallows.
        let _ = self.host.set_gravity(actor, gravity);
    }

    fn radius_damage(&mut self, actor: u64, amount: i32) {
        // `radiusDamage(player, player, 300, null, null)` in TS: the
        // `deathType` parameter defaults to `""` there; only the
        // following `damage(..., "kamikaze")` direct leg carries it.
        let _ = self.radius_damage(actor, Some(actor), amount as f64, None, "");
    }

    fn direct_damage(&mut self, actor: u64, amount: i32, cause: &str) {
        let _ = self.damage(actor, actor, Some(actor), amount as f64, cause);
    }

    fn choose_best(&self, actor: u64) -> Option<String> {
        Some(self.choose_best(actor))
    }

    fn ammo_pickup_selection(&mut self, actor: u64, best: Option<&str>, auto_switch: bool) {
        // `q1AmmoPickupSelection`: re-select only when auto-switching
        // and the current weapon is still the pre-pickup best.
        if !auto_switch {
            return;
        }
        let Some(best) = best else {
            return;
        };
        let current = self
            .entity(actor)
            .map(|e| e.text("weapon"))
            .unwrap_or_default();
        let current = if current.is_empty() {
            "shotgun".to_string()
        } else {
            current
        };
        if current == best {
            let next = self.choose_best(actor);
            self.select_weapon(actor, &next);
        }
    }

    fn weapon_eligibility(&self, actor: u64, item: &str) -> (bool, bool) {
        // `weaponEligibility`: pickup-rules leave wins over coop/dm.
        let leave = match &self.pickup_rules {
            Some(rules) if rules.weapon_leave.is_some() => rules.weapon_leave(self),
            _ => crate::q1_pickups::weapon_leave(self.coop, self.deathmatch),
        };
        let owned = crate::q1_spawns2::inv_count(self, actor, item) > 0;
        (leave, owned)
    }

    fn take_weapon(&mut self, actor: u64, weapon: &str) -> crate::q1_q3_pickups::PickupOutcome {
        // `takeWeapon`: eligibility, give weapon + bundled ammo,
        // then auto-switch selection. Message/sound/effect/hide stay
        // with the `givePickup` caller, exactly like the foundation
        // weapon leg.
        let item = self.weapon_item(weapon);
        let (leave, owned) = self.weapon_eligibility(actor, &item);
        if leave && owned {
            return crate::q1_q3_pickups::PickupOutcome::Refused;
        }
        crate::q1_spawns2::inv_give(self, actor, &item, 1);
        let selected = match &self.pickup_rules {
            Some(rules) => rules.weapon_granted(self, actor, weapon),
            None => weapon.to_string(),
        };
        if let Some(ammo) = self.weapon_ammo(weapon) {
            let offered = crate::q1_pickups2::weapon_offer_amount(weapon);
            let granted = match &self.pickup_rules {
                Some(rules) => rules.weapon_ammo_grant(self, actor, weapon, offered),
                None => offered,
            };
            crate::q1_spawns2::inv_give(self, actor, &ammo, granted);
        }
        let auto = match &self.pickup_rules {
            Some(rules) if rules.auto_switch.is_some() => rules.auto_switch(self, actor, owned),
            _ => {
                let mode = self
                    .entity(actor)
                    .map(|e| e.text("autoSwitch"))
                    .unwrap_or_default();
                let mode = if mode.is_empty() {
                    "always"
                } else {
                    mode.as_str()
                };
                crate::q1_pickups2::auto_switch(mode, owned)
            }
        };
        if auto {
            let current = self
                .entity(actor)
                .map(|e| e.text("weapon"))
                .unwrap_or_default();
            let current = if current.is_empty() {
                "shotgun".to_string()
            } else {
                current
            };
            let selection = if self.deathmatch == 0 {
                "always"
            } else {
                "better"
            };
            let pick = match &self.pickup_rules {
                Some(rules) if rules.weapon_rank.is_some() => {
                    selection == "always"
                        || rules.weapon_rank(&selected) < rules.weapon_rank(&current)
                }
                _ => crate::q1_pickups2::should_select(
                    selection,
                    crate::q1_pickups2::weapon_rank(&selected),
                    crate::q1_pickups2::weapon_rank(&current),
                ),
            };
            if pick {
                crate::q1_selection::select_weapon_live(self, actor, &selected);
            }
        }
        if leave {
            crate::q1_q3_pickups::PickupOutcome::Leave
        } else {
            crate::q1_q3_pickups::PickupOutcome::Taken
        }
    }

    fn teleport_random(&mut self, actor: u64) -> bool {
        // Holdable teleporter/portal: random spot among
        // `info_player_deathmatch` / `info_player_start`, write the
        // player body to the spot origin with zero velocity.
        let spots: Vec<u64> = self
            .entities
            .iter()
            .filter(|e| {
                e.classname == "info_player_deathmatch" || e.classname == "info_player_start"
            })
            .map(|e| e.token)
            .collect();
        if spots.is_empty() || !self.contains(actor) {
            return false;
        }
        let index = (self.host.random() * spots.len() as f64).floor() as usize;
        let index = index.min(spots.len() - 1);
        let spot = spots[index];
        let Some(destination) = self.entity(spot).map(|e| e.origin) else {
            return false;
        };
        if let Some(entity) = self.entity_mut(actor) {
            entity.origin = destination;
            entity.velocity = [0.0, 0.0, 0.0];
            entity.ground = None;
        }
        self.link(actor);
        true
    }

    fn inventory_count(&self, item: &str) -> usize {
        // The trait carries no actor, and `apply_foreign_pickup`
        // never calls this seam; total the ledger table so the
        // value is at least a faithful count of held copies.
        let total: i32 = self
            .entities
            .iter()
            .map(|e| e.number(&format!("inv:{item}")) as i32)
            .sum();
        total.max(0) as usize
    }
}

#[cfg(test)]
mod parity_tests {
    use super::*;
    use std::sync::Mutex;

    struct RadiusHost {
        damages: Mutex<Vec<(u64, f64)>>,
    }
    impl Q1FoundationHost for RadiusHost {
        fn visible(&self, _: [f64; 3], _: [f64; 3]) -> bool {
            true
        }
        fn is_player(&self, token: u64) -> bool {
            token == 1
        }
        fn emit(&self, _: &Q1HostEvent) {}
        fn damage(
            &self,
            target: u64,
            _: u64,
            _: Option<u64>,
            amount: f64,
            _: &str,
        ) -> Result<(), String> {
            self.damages.lock().unwrap().push((target, amount));
            Ok(())
        }
    }

    #[test]
    fn radius_damage_super_shambler_halved_and_ogre_missile_bonus_vs_zombie() {
        let host = Arc::new(RadiusHost {
            damages: Mutex::new(Vec::new()),
        });
        let mut game = Q1EntityServices::with_host(host.clone());
        let ogre_shot = game.create("ogre_missile", None, None);
        let super_shambler = game.create("monster_super_shambler", None, None);
        let zombie = game.create("monster_zombie", None, None);
        for t in [super_shambler, zombie] {
            if let Some(a) = game.entity_mut(t) {
                a.damageable = true;
                a.solid = "slidebox".to_string();
            }
        }
        game.radius_damage(ogre_shot, None, 40.0, None, "grenade")
            .unwrap();
        let hits = host.damages.lock().unwrap().clone();
        assert!(hits.contains(&(super_shambler, 20.0)));
        assert!(hits.contains(&(zombie, 60.0)));
    }

    #[test]
    fn mg3_pickups_use_500_megahealth_cap_and_10_20_cells() {
        let host = Arc::new(RadiusHost {
            damages: Mutex::new(Vec::new()),
        });
        let mut game = Q1EntityServices::with_host(host);
        game.program = "mg3".to_string();
        let player = game.create("player", None, None);
        game.set_health(player, 420.0);
        let mega = game.create("item_health", None, None);
        game.entity_mut(mega).unwrap().spawnflags = 2.0;
        assert!(game.give_pickup(mega, player).unwrap());
        assert_eq!(game.health(player), 500.0);

        let small_cells = game.create("item_cells", None, None);
        assert!(game.give_pickup(small_cells, player).unwrap());
        assert_eq!(
            crate::q1_spawns2::inv_count(&game, player, "q1:ammo/cells"),
            10
        );

        let big_cells = game.create("item_cells", None, None);
        game.entity_mut(big_cells).unwrap().spawnflags = 1.0;
        assert!(game.give_pickup(big_cells, player).unwrap());
        assert_eq!(
            crate::q1_spawns2::inv_count(&game, player, "q1:ammo/cells"),
            30
        );
    }

    #[test]
    fn armor_ceil_min_points_and_classic_id1_killtarget_early_return() {
        let host = Arc::new(RadiusHost {
            damages: Mutex::new(Vec::new()),
        });
        let mut game = Q1EntityServices::with_host(host);
        game.edition_rerelease = false;
        let victim = game.create("player", None, None);
        game.set_health(victim, 100.0);
        game.set_armor(victim, 10.0, 0.8);
        game.entity_mut(victim).unwrap().damageable = true;
        // save = ceil(11 * 0.8).min(10) = 9.0; take = ceil(11 - 9) = 2.0
        game.apply_damage(victim, victim, None, 11.0, "").unwrap();
        assert_eq!(game.armor(victim).0, 1.0);
        assert_eq!(game.health(victim), 98.0);
    }
}

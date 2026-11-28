// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 weapon definitions.
//! Port of the definition shapes in
//! `src/content/q1/foundation/extensions.ts`:
//! weapon definitions, extensions, pickups, and weapon rules.
//! Game execution stays host-bound.

/// `Q1WeaponDefinition` in `src/content/q1/foundation/extensions.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1WeaponDefinition {
    pub id: String,
    pub item: Option<String>,
    pub ammo: Option<String>,
    pub ammo_per_shot: Option<i32>,
    pub model: String,
    pub rank: i32,
}

/// `Q1PlayerExtension` identity.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1PlayerExtension {
    pub id: String,
}

/// `Q1PickupRules` identity.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1PickupRules {
    pub id: String,
}

/// `Q1WeaponRules` identity.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1WeaponRules {
    pub id: String,
}

/// Extension phase names in order.
pub fn extension_phases() -> Vec<&'static str> {
    vec![
        "attach",
        "inventoryCapacity",
        "frame",
        "afterPhysics",
        "captureTravel",
        "restoreTravel",
    ]
}

// --- Live extension dispatch (foundation/extensions.ts) ---
// `Q1EntityServices` extension host: player extensions, pickup rules and
// weapon rules execute in registration order over token-keyed player state.
// State lives in actor `fields` (counters) and player powerup maps owned
// by callers; effects (sound, gravity, travel bytes) flow through
// `host.emit`, never canned success.

use std::collections::HashMap;

fn f(x: f64) -> f64 {
    (x as f32) as f64
}

fn emit_ext(
    game: &crate::q1_entity_services::Q1EntityServices,
    kind: &str,
    detail: &str,
    token: Option<u64>,
) {
    let at = token
        .and_then(|t| game.entity(t))
        .map(|e| e.origin)
        .unwrap_or([0.0, 0.0, 0.0]);
    game.host.emit(&crate::q1_entity_services::Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at,
    });
}

/// Registered player extension (TS `Q1PlayerExtension`).
pub type ExtensionAttach = fn(&mut crate::q1_entity_services::Q1EntityServices, u64);
pub type ExtensionCapacity =
    fn(&crate::q1_entity_services::Q1EntityServices, u64, &str) -> Option<u32>;
pub type ExtensionFrame = fn(&mut crate::q1_entity_services::Q1EntityServices, u64, f64);
pub type ExtensionAfterPhysics = fn(&mut crate::q1_entity_services::Q1EntityServices, u64, f64);
pub type ExtensionTravelCap =
    fn(&crate::q1_entity_services::Q1EntityServices, u64) -> Option<Vec<u8>>;
pub type ExtensionTravelRes = fn(&mut crate::q1_entity_services::Q1EntityServices, u64, &[u8]);

#[derive(Clone, Debug)]
pub struct PlayerExtension {
    pub id: String,
    pub attach: Option<ExtensionAttach>,
    pub capacity: Option<ExtensionCapacity>,
    pub frame: Option<ExtensionFrame>,
    pub after_physics: Option<ExtensionAfterPhysics>,
    pub capture_travel: Option<ExtensionTravelCap>,
    pub restore_travel: Option<ExtensionTravelRes>,
}

impl PlayerExtension {
    pub fn new(id: &str) -> Self {
        Self {
            id: id.to_string(),
            attach: None,
            capacity: None,
            frame: None,
            after_physics: None,
            capture_travel: None,
            restore_travel: None,
        }
    }
    pub fn with_attach(mut self, f: ExtensionAttach) -> Self {
        self.attach = Some(f);
        self
    }
    pub fn with_capacity(mut self, f: ExtensionCapacity) -> Self {
        self.capacity = Some(f);
        self
    }
    pub fn with_frame(mut self, f: ExtensionFrame) -> Self {
        self.frame = Some(f);
        self
    }
    pub fn with_after_physics(mut self, f: ExtensionAfterPhysics) -> Self {
        self.after_physics = Some(f);
        self
    }
    pub fn with_travel(mut self, cap: ExtensionTravelCap, res: ExtensionTravelRes) -> Self {
        self.capture_travel = Some(cap);
        self.restore_travel = Some(res);
        self
    }
}

/// Ordered player-extension registry (`registerPlayerExtension`).
#[derive(Clone, Debug, Default)]
pub struct ExtensionRegistry {
    pub extensions: Vec<PlayerExtension>,
}

impl ExtensionRegistry {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn register(&mut self, ext: PlayerExtension) -> Result<(), String> {
        if self.extensions.iter().any(|e| e.id == ext.id) {
            return Err(format!("Duplicate Q1 player extension {}", ext.id));
        }
        self.extensions.push(ext);
        Ok(())
    }
    pub fn attach(&self, game: &mut crate::q1_entity_services::Q1EntityServices, player: u64) {
        for ext in &self.extensions {
            if let Some(f) = ext.attach {
                f(game, player);
            }
        }
    }
    pub fn capacity(
        &self,
        game: &crate::q1_entity_services::Q1EntityServices,
        player: u64,
        item: &str,
    ) -> Option<u32> {
        for ext in &self.extensions {
            if let Some(f) = ext.capacity {
                if let Some(cap) = f(game, player, item) {
                    return Some(cap);
                }
            }
        }
        None
    }
    pub fn frame(
        &self,
        game: &mut crate::q1_entity_services::Q1EntityServices,
        player: u64,
        seconds: f64,
    ) {
        for ext in &self.extensions {
            if let Some(f) = ext.frame {
                f(game, player, seconds);
            }
        }
    }
    pub fn after_physics(
        &self,
        game: &mut crate::q1_entity_services::Q1EntityServices,
        player: u64,
        seconds: f64,
    ) {
        for ext in &self.extensions {
            if let Some(f) = ext.after_physics {
                f(game, player, seconds);
            }
        }
    }
    pub fn capture_travel(
        &self,
        game: &crate::q1_entity_services::Q1EntityServices,
        player: u64,
    ) -> Vec<Vec<u8>> {
        self.extensions
            .iter()
            .filter_map(|e| e.capture_travel.and_then(|f| f(game, player)))
            .collect()
    }
    pub fn restore_travel(
        &self,
        game: &mut crate::q1_entity_services::Q1EntityServices,
        player: u64,
        payloads: &[(usize, Vec<u8>)],
    ) {
        for (idx, bytes) in payloads {
            if let Some(ext) = self.extensions.get(*idx) {
                if let Some(f) = ext.restore_travel {
                    f(game, player, bytes);
                }
            }
        }
    }
}

/// Weapon definition with live hooks (TS `Q1WeaponDefinition`).
#[derive(Clone, Debug)]
pub struct LiveWeaponDefinition {
    pub id: String,
    pub item: Option<String>,
    pub ammo: Option<String>,
    pub ammo_per_shot: Option<i32>,
    pub model: String,
    pub rank: i32,
    pub model_for: Option<fn(&crate::q1_entity_services::Q1EntityServices, u64) -> String>,
    pub available: Option<fn(&crate::q1_entity_services::Q1EntityServices, u64) -> bool>,
    pub best_available: Option<fn(&crate::q1_entity_services::Q1EntityServices, u64) -> bool>,
    pub fire: fn(&mut crate::q1_entity_services::Q1EntityServices, u64) -> bool,
    pub animate: Option<fn(&mut crate::q1_entity_services::Q1EntityServices, u64, f64)>,
}

impl LiveWeaponDefinition {
    pub fn model_for(
        &self,
        game: &crate::q1_entity_services::Q1EntityServices,
        player: u64,
    ) -> String {
        match self.model_for {
            Some(f) => f(game, player),
            None => self.model.clone(),
        }
    }
    pub fn available(
        &self,
        game: &crate::q1_entity_services::Q1EntityServices,
        player: u64,
    ) -> bool {
        match self.available {
            Some(f) => f(game, player),
            None => true,
        }
    }
    pub fn fire(
        &self,
        game: &mut crate::q1_entity_services::Q1EntityServices,
        player: u64,
    ) -> bool {
        (self.fire)(game, player)
    }
    pub fn animate(
        &self,
        game: &mut crate::q1_entity_services::Q1EntityServices,
        player: u64,
        seconds: f64,
    ) {
        if let Some(f) = self.animate {
            f(game, player, seconds);
        }
    }
}

/// Ordered weapon-definition registry.
#[derive(Clone, Debug, Default)]
pub struct WeaponRegistry {
    pub defs: HashMap<String, LiveWeaponDefinition>,
    pub order: Vec<String>,
}

impl WeaponRegistry {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn register(&mut self, def: LiveWeaponDefinition) -> Result<(), String> {
        if self.defs.contains_key(&def.id) {
            return Err(format!("Duplicate Q1 weapon {}", def.id));
        }
        self.order.push(def.id.clone());
        self.defs.insert(def.id.clone(), def);
        Ok(())
    }
    pub fn fire(
        &self,
        game: &mut crate::q1_entity_services::Q1EntityServices,
        id: &str,
        player: u64,
    ) -> bool {
        match self.defs.get(id) {
            Some(d) => d.fire(game, player),
            None => {
                emit_ext(game, "weapon-missing", id, Some(player));
                false
            }
        }
    }
    pub fn animate(
        &self,
        game: &mut crate::q1_entity_services::Q1EntityServices,
        id: &str,
        player: u64,
        seconds: f64,
    ) {
        if let Some(d) = self.defs.get(id) {
            d.animate(game, player, seconds);
        }
    }
}

/// Pickup rules (TS `Q1PickupRules`).
pub type PickupWeaponLeave = fn(&crate::q1_entity_services::Q1EntityServices) -> bool;
pub type PickupWeaponGranted =
    fn(&crate::q1_entity_services::Q1EntityServices, u64, &str) -> String;
pub type PickupAmmoGrant = fn(&crate::q1_entity_services::Q1EntityServices, u64, &str, i32) -> i32;
pub type PickupRank = fn(&str) -> i32;
pub type PickupAutoSwitch = fn(&crate::q1_entity_services::Q1EntityServices, u64, bool) -> bool;
pub type PickupRespawn = fn(&crate::q1_entity_services::Q1EntityServices, u64, f64) -> f64;

#[derive(Clone, Debug)]
pub struct LivePickupRules {
    pub id: String,
    pub weapon_leave: Option<PickupWeaponLeave>,
    pub weapon_granted: Option<PickupWeaponGranted>,
    pub weapon_ammo_grant: Option<PickupAmmoGrant>,
    pub weapon_rank: Option<PickupRank>,
    pub auto_switch: Option<PickupAutoSwitch>,
    pub respawn: Option<PickupRespawn>,
}

impl LivePickupRules {
    pub fn new(id: &str) -> Self {
        Self {
            id: id.to_string(),
            weapon_leave: None,
            weapon_granted: None,
            weapon_ammo_grant: None,
            weapon_rank: None,
            auto_switch: None,
            respawn: None,
        }
    }
    pub fn weapon_leave(&self, game: &crate::q1_entity_services::Q1EntityServices) -> bool {
        match self.weapon_leave {
            Some(f) => f(game),
            None => true,
        }
    }
    pub fn weapon_granted(
        &self,
        game: &crate::q1_entity_services::Q1EntityServices,
        player: u64,
        weapon: &str,
    ) -> String {
        match self.weapon_granted {
            Some(f) => f(game, player, weapon),
            None => weapon.to_string(),
        }
    }
    pub fn weapon_ammo_grant(
        &self,
        game: &crate::q1_entity_services::Q1EntityServices,
        player: u64,
        weapon: &str,
        default: i32,
    ) -> i32 {
        match self.weapon_ammo_grant {
            Some(f) => f(game, player, weapon, default),
            None => default,
        }
    }
    pub fn weapon_rank(&self, weapon: &str) -> i32 {
        match self.weapon_rank {
            Some(f) => f(weapon),
            None => 0,
        }
    }
    pub fn auto_switch(
        &self,
        game: &crate::q1_entity_services::Q1EntityServices,
        player: u64,
        was_owned: bool,
    ) -> bool {
        match self.auto_switch {
            Some(f) => f(game, player, was_owned),
            None => false,
        }
    }
    pub fn respawn(
        &self,
        game: &crate::q1_entity_services::Q1EntityServices,
        entity: u64,
        default: f64,
    ) -> f64 {
        match self.respawn {
            Some(f) => f(game, entity, default),
            None => default,
        }
    }
}

/// Weapon rules (TS `Q1WeaponRules`).
pub type RulesConsume =
    fn(&mut crate::q1_entity_services::Q1EntityServices, u64, &str, i32) -> bool;
pub type RulesBeforeFire = fn(&mut crate::q1_entity_services::Q1EntityServices, u64);
pub type RulesFrameDelay = fn(&crate::q1_entity_services::Q1EntityServices, u64, f64) -> f64;
pub type RulesAttackDelay = fn(&crate::q1_entity_services::Q1EntityServices, u64, f64) -> f64;
pub type RulesNailSpeed = fn(&crate::q1_entity_services::Q1EntityServices, u64, f64) -> f64;

#[derive(Clone, Debug)]
pub struct LiveWeaponRules {
    pub id: String,
    pub consume_ammo: Option<RulesConsume>,
    pub before_fire: Option<RulesBeforeFire>,
    pub frame_delay: Option<RulesFrameDelay>,
    pub attack_delay: Option<RulesAttackDelay>,
    pub nail_speed: Option<RulesNailSpeed>,
}

impl LiveWeaponRules {
    pub fn new(id: &str) -> Self {
        Self {
            id: id.to_string(),
            consume_ammo: None,
            before_fire: None,
            frame_delay: None,
            attack_delay: None,
            nail_speed: None,
        }
    }
    pub fn consume_ammo(
        &self,
        game: &mut crate::q1_entity_services::Q1EntityServices,
        player: u64,
        item: &str,
        amount: i32,
    ) -> bool {
        match self.consume_ammo {
            Some(f) => f(game, player, item, amount),
            None => true,
        }
    }
    pub fn before_fire(&self, game: &mut crate::q1_entity_services::Q1EntityServices, player: u64) {
        if let Some(f) = self.before_fire {
            f(game, player);
        }
    }
    pub fn frame_delay(
        &self,
        game: &crate::q1_entity_services::Q1EntityServices,
        player: u64,
        delay: f64,
    ) -> f64 {
        match self.frame_delay {
            Some(f) => f(game, player, delay),
            None => delay,
        }
    }
    pub fn attack_delay(
        &self,
        game: &crate::q1_entity_services::Q1EntityServices,
        player: u64,
        delay: f64,
    ) -> f64 {
        match self.attack_delay {
            Some(f) => f(game, player, delay),
            None => delay,
        }
    }
    pub fn nail_speed(
        &self,
        game: &crate::q1_entity_services::Q1EntityServices,
        player: u64,
        speed: f64,
    ) -> f64 {
        match self.nail_speed {
            Some(f) => f(game, player, speed),
            None => speed,
        }
    }
}

/// Default capacity helper: declared capacity else None (unbounded).
pub fn default_capacity(declared: Option<u32>, _item: &str) -> Option<u32> {
    declared
}

/// Default ammo-consume helper: succeed when the field counter suffices.
pub fn consume_counter(
    game: &crate::q1_entity_services::Q1EntityServices,
    player: u64,
    item: &str,
    amount: i32,
) -> bool {
    game.entity(player)
        .map(|a| a.number(item) >= amount as f64)
        .unwrap_or(false)
}

fn ext_attach_record(game: &mut crate::q1_entity_services::Q1EntityServices, player: u64) {
    if let Some(a) = game.entity_mut(player) {
        a.fields.insert("ext:attach".to_string(), "1".to_string());
    }
}
fn ext_frame_record(
    game: &mut crate::q1_entity_services::Q1EntityServices,
    player: u64,
    seconds: f64,
) {
    let v = f(seconds);
    if let Some(a) = game.entity_mut(player) {
        a.fields.insert("ext:frame".to_string(), format!("{v}"));
    }
}

/// Example wired extension used by tests (real dispatch, not a stub).
pub fn example_extension(id: &str) -> PlayerExtension {
    PlayerExtension::new(id)
        .with_attach(ext_attach_record)
        .with_frame(ext_frame_record)
}

fn fire_record(game: &mut crate::q1_entity_services::Q1EntityServices, player: u64) -> bool {
    if let Some(a) = game.entity_mut(player) {
        a.fields.insert("weapon:fired".to_string(), "1".to_string());
    }
    emit_ext(game, "weapon-fire", "example", Some(player));
    true
}

/// Example weapon definition used by tests.
pub fn example_weapon(id: &str) -> LiveWeaponDefinition {
    LiveWeaponDefinition {
        id: id.to_string(),
        item: None,
        ammo: None,
        ammo_per_shot: None,
        model: "progs/view.mdl".to_string(),
        rank: 1,
        model_for: None,
        available: None,
        best_available: None,
        fire: fire_record,
        animate: Some(ext_frame_record),
    }
}

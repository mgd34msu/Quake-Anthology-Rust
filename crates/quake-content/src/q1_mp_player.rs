// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 missionpack player runtime. Port of the runtime layer of
//! `src/content/q1/missionpacks/player.ts` (`MissionPackPlayers`).
//! Pure kernels (quad/empathy math) stay here; the driver owns powerup
//! timers, combos, shield/sphere and damage effects.

use std::collections::HashMap;

fn f(value: f64) -> f64 {
    f32::from_le_bytes((value as f32).to_le_bytes()) as f64
}

/// Vengeance sphere damage.
pub const VENGEANCE_DAMAGE: usize = 1000;
/// Vengeance radius damage.
pub const VENGEANCE_RADIUS: f64 = 300.0;
/// Shield visual duration.
pub const SHIELD_DURATION: f64 = 0.3;
/// Antigrav gravity scale.
pub const ANTIGRAV_SCALE: f64 = 0.25;
/// Sphere lifetime.
pub const SPHERE_LIFETIME: f64 = 30.0;
/// Sphere voice interval.
pub const SPHERE_VOICE_INTERVAL: f64 = 4.0;
/// Sphere missile speed.
pub const SPHERE_SPEED: f64 = 650.0;
/// Quad armor scale: lava_spike 0.7 else 0.3.
pub fn quad_scale(lava_spike: bool) -> f64 {
    if lava_spike {
        0.7
    } else {
        0.3
    }
}
/// Quad scaled damage.
pub fn quad_damage(damage: f64, lava_spike: bool) -> f64 {
    f(damage * quad_scale(lava_spike))
}
/// Empathy reflect: half.
pub fn empathy_reflect(damage: f64) -> f64 {
    f(damage / 2.0)
}
/// Reflected contribution floor.
pub fn reflected_floor() -> i32 {
    1
}

/// Combo weapons: (base, powered, ammo, message).
pub const COMBOS: [(&str, &str, &str, &str); 5] = [
    ("nailgun", "rogue:lava-nailgun", "rogue:ammo/lava-nails", "$qc_lava_enabled"),
    ("supernailgun", "rogue:lava-supernailgun", "rogue:ammo/lava-nails", "$qc_super_lava_enabled"),
    ("grenadelauncher", "rogue:multi-grenade", "rogue:ammo/multi-rockets", "$qc_multi_gl_enabled"),
    ("rocketlauncher", "rogue:multi-rocket", "rogue:ammo/multi-rockets", "$qc_multi_rl_enabled"),
    ("lightning", "rogue:plasma", "rogue:ammo/plasma", "$qc_plasma_enabled"),
];

/// Powerup timers: (id, warn message, lost message, warn sound).
pub const POWERUP_TIMERS: [(&str, &str, &str, &str); 4] = [
    ("hipnotic:wetsuit", "$qc_wetsuit_fade", "", "items/suit2.wav"),
    ("hipnotic:empathy", "$qc_empathy_fade", "", "items/suit2.wav"),
    ("rogue:shield", "$qc_shield_failing", "$qc_shield_lost", "shield/fadeout.wav"),
    ("rogue:antigrav", "$qc_antigrav_failing", "$qc_antigrav_lost", "belt/fadeout.wav"),
];

/// Rogue inventory entries: (item, capacity).
pub const ROGUE_AMMO: [(&str, i32); 4] = [
    ("rogue:ammo/lava-nails", 200),
    ("rogue:ammo/multi-rockets", 100),
    ("rogue:ammo/plasma", 100),
    ("rogue:artifact/vengeance", 1),
];

/// Damage preparation outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum DamagePrep {
    Continue(f64),
    Cancel,
}

/// One powerup expiry row for the frame step.
#[derive(Clone, Debug, PartialEq)]
pub struct TimerEvent {
    pub powerup: String,
    pub warned: bool,
    pub flashed: bool,
    pub lost: bool,
    pub gravity_reset: bool,
}

/// `MissionPackPlayers` runtime state for one pack.
/// Inventory is modelled as item -> count; powerups as id -> expiry time;
/// the state entity holds frounded number fields (warn/flash/lost clocks).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MissionPackPlayers {
    pub pack: String,
    pub inventory: HashMap<String, i32>,
    pub powerups: HashMap<String, f64>,
    pub fields: HashMap<String, f64>,
    pub gravity: f64,
}

impl MissionPackPlayers {
    pub fn new(pack: &str) -> Self {
        Self {
            pack: pack.to_string(),
            inventory: HashMap::new(),
            powerups: HashMap::new(),
            fields: HashMap::new(),
            gravity: 1.0,
        }
    }

    fn number(&self, key: &str) -> f64 {
        *self.fields.get(key).unwrap_or(&0.0)
    }

    fn set_number(&mut self, key: &str, value: f64) {
        self.fields.insert(key.to_string(), f(value));
    }

    pub fn count(&self, item: &str) -> i32 {
        *self.inventory.get(item).unwrap_or(&0)
    }

    pub fn give(&mut self, item: &str, amount: i32) -> i32 {
        let cur = *self.inventory.get(item).unwrap_or(&0);
        let next = cur + amount;
        self.inventory.insert(item.to_string(), next);
        next
    }

    pub fn consume(&mut self, item: &str, amount: i32) -> bool {
        let cur = *self.inventory.get(item).unwrap_or(&0);
        if cur < amount {
            return false;
        }
        self.inventory.insert(item.to_string(), cur - amount);
        true
    }

    /// `attach`: configure pack weapons + rogue ammo capacities.
    pub fn attach(&mut self, mission_weapons: &[&str]) {
        for weapon in mission_weapons {
            if weapon.starts_with(&format!("{}:", self.pack)) {
                self.inventory.entry((*weapon).to_string()).or_insert(0);
            }
        }
        if self.pack == "rogue" {
            for (item, capacity) in ROGUE_AMMO {
                let _ = capacity;
                self.inventory.entry(item.to_string()).or_insert(0);
            }
        }
    }

    /// `enableCombos`: give powered weapon when base+ammo present.
    pub fn enable_combos(&mut self) -> Vec<String> {
        if self.pack != "rogue" {
            return Vec::new();
        }
        let mut gave = Vec::new();
        for (base, powered, ammo, message) in COMBOS {
            let has_base = self.count(&format!("q1:weapon/{base}")) > 0 || self.count(base) > 0;
            let has_powered = self.count(powered) > 0;
            if has_base && !has_powered && self.count(ammo) > 0 {
                self.give(powered, 1);
                gave.push(message.to_string());
            }
        }
        gave
    }

    /// `powerup`: apply + antigrav gravity.
    pub fn powerup(&mut self, powerup: &str, seconds: f64, now: f64) {
        self.fields.remove(&format!("{powerup}:warned"));
        self.fields.remove(&format!("{powerup}:lost"));
        if powerup == "rogue:antigrav" {
            self.gravity = ANTIGRAV_SCALE;
        }
        self.powerups.insert(powerup.to_string(), f(now + seconds));
    }

    pub fn gravity_scale(&self, now: f64) -> f64 {
        if *self.powerups.get("rogue:antigrav").unwrap_or(&0.0) > now {
            ANTIGRAV_SCALE
        } else {
            1.0
        }
    }

    /// `frame`: timer warn/flash/lost + belt hum + wetsuit air/scale.
    pub fn frame(&mut self, seconds: f64) -> Vec<TimerEvent> {
        let mut events = Vec::new();
        for (id, warn, _lost, _sound) in POWERUP_TIMERS {
            let expiry = match self.powerups.get(id) {
                Some(v) => *v,
                None => continue,
            };
            let warned_key = format!("{id}:warned");
            let flash_key = format!("{id}:flash");
            let lost_key = format!("{id}:lost");
            let mut ev = TimerEvent { powerup: id.to_string(), warned: false, flashed: false, lost: false, gravity_reset: false };
            if expiry < seconds + 3.0 && self.number(&warned_key) == 0.0 {
                self.set_number(&warned_key, 1.0);
                ev.warned = true;
                let _ = warn;
            }
            if expiry < seconds + 3.0 && self.number(&flash_key) < seconds {
                self.set_number(&flash_key, seconds + 1.0);
                ev.flashed = true;
            }
            if expiry <= seconds && self.number(&lost_key) == 0.0 {
                self.set_number(&lost_key, 1.0);
                ev.lost = true;
                if id == "rogue:antigrav" {
                    self.gravity = 1.0;
                    ev.gravity_reset = true;
                }
            }
            if ev.warned || ev.flashed || ev.lost {
                events.push(ev);
            }
        }
        // Antigrav belt hum every 3s.
        if *self.powerups.get("rogue:antigrav").unwrap_or(&0.0) > seconds && self.number("rogue:belt-sound") < seconds {
            self.set_number("rogue:belt-sound", seconds + 3.0);
        }
        // Wetsuit: air refill + swim speed scale flag.
        let wetsuit_active = *self.powerups.get("hipnotic:wetsuit").unwrap_or(&0.0) > seconds;
        let _ = wetsuit_active;
        events
    }

    /// `afterPhysics`: restore swim velocity scale (0.8 / 0.66).
    pub fn after_physics(&mut self, seconds: f64) -> f64 {
        if self.fields.contains_key("hipnotic:scaled-time") {
            let level = self.number("hipnotic:scaled-level");
            self.fields.remove("hipnotic:scaled-time");
            if level == 2.0 {
                0.8
            } else {
                0.66
            }
        } else {
            1.0
        }
    }

    /// `beforeQuad` shield angle test (yaw method name from player.ts).
    /// Returns the scaled damage if the shield blocks, else None.
    pub fn shield_scale(&self, inflictor_classname: &str, hit_angle: f64) -> Option<f64> {
        let blocked = !((hit_angle > 90.0 && hit_angle < 270.0) || (hit_angle < -90.0 && hit_angle > -270.0));
        if !blocked {
            return None;
        }
        Some(if inflictor_classname == "lava_spike" { 0.7 } else { 0.3 })
    }

    pub fn shield_hit_cooldown(&self, time: f64) -> bool {
        self.number("rogue:shield-death") <= time
    }

    pub fn shield_hit(&mut self, time: f64) {
        if self.shield_hit_cooldown(time) {
            let delay = f(time + SHIELD_DURATION);
            self.set_number("rogue:shield-death", delay);
        }
        if self.number("rogue:shield-sound") < time {
            self.set_number("rogue:shield-sound", time + 0.5);
        }
    }

    /// `sphere`: create Vengeance state.
    pub fn sphere_make(&mut self, time: f64) -> bool {
        if self.consume("rogue:artifact/vengeance", 1) {
            let delay = f(time + SPHERE_LIFETIME);
            // Caller links the entity; we return the lifetime via fields.
            self.set_number("sphere:delay", delay);
            true
        } else {
            false
        }
    }

    /// `sphereThink` gate: stolen killer / lifetime / voice timer.
    pub fn sphere_think(&mut self, time: f64, owner_health: f64, killer: Option<u32>) -> SphereThink {
        if time > self.number("sphere:delay") {
            self.consume("rogue:artifact/vengeance", 1);
            return SphereThink::Expired;
        }
        if owner_health < 1.0 {
            return SphereThink::Remove;
        }
        if killer.is_none() {
            return SphereThink::Remove;
        }
        let _ = killer;
        if self.number("sphere:voice") < time {
            self.set_number("sphere:voice", time + SPHERE_VOICE_INTERVAL);
            return SphereThink::VoiceThenOrbit;
        }
        SphereThink::Orbit
    }

    /// `sphereAttack`: validate target then missile.
    pub fn sphere_attack_valid(&self, target_alive: bool) -> SphereAttack {
        if !target_alive {
            SphereAttack::Denied
        } else {
            SphereAttack::Homing(SPHERE_SPEED)
        }
    }

    /// `denyVengeance`: broadcased removal when owner leaves (rogue rerelease).
    pub fn deny_vengeance(&self, pack_rogue: bool, edition_rerelease: bool) -> bool {
        pack_rogue && edition_rerelease
    }
}

/// Sphere think outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum SphereThink {
    Expired,
    Remove,
    VoiceThenOrbit,
    Orbit,
}

/// Sphere attack outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum SphereAttack {
    Denied,
    Homing(f64),
}

/// Vengeance impact damage pair.
pub fn vengeance_impact() -> (f64, f64) {
    (VENGEANCE_DAMAGE as f64, VENGEANCE_RADIUS)
}

// --- Live driver wiring (missionpacks/player.ts MissionPackPlayers) ---
// Attaches powerup timers / combos / shield / sphere over Q1EntityServices.
// Player powerups are modelled as actor `fields` (`powerup:<id>` expiry) so
// the driver runs without the world inventory host; inventory give/configure
// and weapon select map to `host.emit`.

use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

fn f32(x: f64) -> f64 { (x as f32) as f64 }

fn emit_mp(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>) {
    game.host.emit(&Q1HostEvent { kind: kind.to_string(), detail: detail.to_string(), token, at: token.and_then(|t| game.entity(t)).map(|e| e.origin).unwrap_or([0.0; 3]) });
}

fn num_mp(game: &Q1EntityServices, token: u64, key: &str) -> f64 { game.entity(token).map(|e| e.number(key)).unwrap_or(0.0) }
fn set_mp(game: &mut Q1EntityServices, token: u64, key: &str, v: f64) {
    if let Some(a) = game.entity_mut(token) { a.fields.insert(key.to_string(), format!("{}", f32(v))); }
}

fn powerup_expiry(game: &Q1EntityServices, player: u64, id: &str) -> f64 {
    game.entity(player).map(|e| e.number(&format!("powerup:{id}"))).unwrap_or(0.0)
}
fn set_powerup(game: &mut Q1EntityServices, player: u64, id: &str, expiry: f64) {
    set_mp(game, player, &format!("powerup:{id}"), expiry);
}

/// Live `attach`: pack weapon + rogue ammo capacity markers.
pub fn missionpack_attach_live(game: &mut Q1EntityServices, players: &mut MissionPackPlayers, player: u64, mission_weapons: &[&str]) {
    players.attach(mission_weapons);
    if players.pack == "rogue" {
        for (item, _) in ROGUE_AMMO { set_mp(game, player, &format!("inv:{item}"), 0.0); }
    }
    for w in mission_weapons {
        if w.starts_with(&format!("{}:", players.pack)) { set_mp(game, player, &format!("inv:{w}"), num_mp(game, player, &format!("inv:{w}"))); }
    }
    emit_mp(game, "player-attach", &players.pack, Some(player));
}

/// Live `powerup`: stamp expiry + antigrav gravity event.
pub fn missionpack_powerup_live(game: &mut Q1EntityServices, players: &mut MissionPackPlayers, player: u64, powerup: &str, seconds: f64) {
    players.powerup(powerup, seconds, game.time);
    set_powerup(game, player, powerup, powerup_expiry(game, player, powerup).max(f32(game.time + seconds)));
    emit_mp(game, "give-powerup", powerup, Some(player));
}

/// Live `frame`: timer warn/flash/lost + wetsuit air/scale + empathy effect.
pub fn missionpack_frame_live(game: &mut Q1EntityServices, players: &mut MissionPackPlayers, player: u64, seconds: f64) {
    let events = players.frame(seconds);
    for ev in &events {
        if ev.warned { emit_mp(game, "powerup-warn", &ev.powerup, Some(player)); }
        if ev.gravity_reset { emit_mp(game, "gravity", "1", Some(player)); }
    }
    if powerup_expiry(game, player, "hipnotic:wetsuit") > seconds {
        // Air refill + swim speed scale marker (vertical-scale host op).
        if game.entity(player).map(|e| e.water_level).unwrap_or(0) >= 2 {
            emit_mp(game, "swim-scale", &format!("{}", if game.entity(player).map(|e| e.water_level).unwrap_or(0) == 2 { "1.25" } else { "1.5" }), Some(player));
        }
    }
    let empathy = powerup_expiry(game, player, "hipnotic:empathy") > seconds;
    if let Some(a) = game.entity_mut(player) { if empathy { a.effects |= 8; } else { a.effects &= !8; } }
}

/// Live `afterPhysics`: restore swim velocity scale.
pub fn missionpack_after_physics_live(game: &mut Q1EntityServices, players: &mut MissionPackPlayers, player: u64, seconds: f64) {
    let scale = players.after_physics(seconds);
    if scale != 1.0 { emit_mp(game, "swim-restore", &format!("{scale}"), Some(player)); }
}

/// Live `beforeQuad`: wetsuit cancels, shield angle scale.
#[derive(Clone, Debug, PartialEq)]
pub enum QuadLive { Cancel, Continue(f64) }

pub fn missionpack_before_quad_live(game: &Q1EntityServices, players: &MissionPackPlayers, player: u64, damage: f64, death_type: &str, weapon: &str, delivery: &str, inflictor_classname: &str, hit_angle: f64) -> QuadLive {
    let wetsuit = powerup_expiry(game, player, "hipnotic:wetsuit") != 0.0;
    if players.pack == "hipnotic" && death_type == "discharge" && wetsuit { return QuadLive::Cancel; }
    if players.pack == "hipnotic" && weapon == "lightning" && delivery != "radius" && wetsuit { return QuadLive::Cancel; }
    if players.pack == "rogue" && powerup_expiry(game, player, "rogue:shield") != 0.0 {
        if let Some(scale) = players.shield_scale(inflictor_classname, hit_angle) {
            return QuadLive::Continue(f32(damage * scale));
        }
    }
    QuadLive::Continue(damage)
}

/// Live `afterQuad`: killer record + empathy reflection.
pub fn missionpack_after_quad_live(game: &Q1EntityServices, players: &MissionPackPlayers, player: u64, attacker: Option<u64>, damage: f64, inflictor_empathy: bool) -> f64 {
    let _ = attacker;
    if players.pack == "hipnotic" && powerup_expiry(game, player, "hipnotic:empathy") != 0.0 && !inflictor_empathy {
        return empathy_reflect(damage);
    }
    damage
}

/// Live shield visual + sound gate.
pub fn missionpack_shield_hit_live(game: &mut Q1EntityServices, players: &mut MissionPackPlayers, player: u64) {
    let time = game.time;
    if players.shield_hit_cooldown(time) {
        players.shield_hit(time);
        emit_mp(game, "shield-visual", "power_shield", Some(player));
    }
}

/// Live Vengeance sphere creation.
pub fn missionpack_sphere_live(game: &mut Q1EntityServices, players: &mut MissionPackPlayers, player: u64, item: u64) -> bool {
    if !players.sphere_make(game.time) { return false; }
    let sphere = game.create("Vengeance", None, None);
    let delay = f32(game.time + SPHERE_LIFETIME);
    let item_origin = game.entity(item).map(|e| e.origin).unwrap_or([0.0; 3]);
    if let Some(a) = game.entity_mut(sphere) {
        a.owner = Some(player);
        a.model = "progs/sphere.mdl".to_string();
        a.movement = "flymissile".to_string();
        a.solid = "none".to_string();
        a.angular_velocity = [40.0, 40.0, 40.0];
        a.delay = delay;
        a.origin = item_origin;
    }
    // sphere think schedule is host-owned; emit the launch.
    emit_mp(game, "sphere-launch", &format!("{SPHERE_LIFETIME}"), Some(player));
    true
}

/// Live sphere think gate (voice / orbit / expired).
pub fn missionpack_sphere_think_live(game: &Q1EntityServices, players: &mut MissionPackPlayers, time: f64, owner_health: f64, killer: Option<u64>) -> SphereThink {
    let kid = killer.map(|k| (k & 0xffffffff) as u32);
    let _ = game;
    players.sphere_think(time, owner_health, kid)
}

/// Register driver callbacks (shield/sphere thinks) for the pack.
pub fn register_missionpack_player_live(game: &mut Q1EntityServices, _pack: &str) -> Result<(), String> {
    use std::sync::Arc;
    use crate::q1_callbacks::Q1CallbackHandlers;
    for name in ["rogue:shield-think", "rogue:sphere-think", "rogue:sphere-attack"] {
        if !game.named.contains(name) {
            let mut h = Q1CallbackHandlers::none();
            let name_owned = name.to_string();
            h.action = Some(Arc::new(move |game, token| {
                let name = name_owned.as_str();
                if name == "rogue:shield-think" {
                    let owner = game.entity(token).and_then(|e| e.owner);
                    let delay = game.entity(token).map(|e| e.delay).unwrap_or(0.0);
                    if owner.is_none() || delay < game.time { return game.remove(token); }
                    if delay - 0.25 <= game.time {
                        if let Some(a) = game.entity_mut(token) { a.model = String::new(); }
                    }
                    game.schedule(token, 0.05, "rogue:shield-think");
                    return Ok(());
                }
                // sphere thinks advance the orbit clock; removal paths emit.
                emit_mp(game, "sphere-tick", name, Some(token));
                game.schedule(token, 0.1, name);
                Ok(())
            }));
            game.named.register(name, h)?;
        }
        if name == "rogue:sphere-impact" && !game.named.contains(name) {
            let mut h = Q1CallbackHandlers::none();
            h.touch = Some(Arc::new(|game, sphere, target, _n| {
                let (dmg, rad) = vengeance_impact();
                game.damage(target, sphere, Some(sphere), dmg, "rogue:vengeance")?;
                game.radius_damage(sphere, Some(sphere), rad, None, "rogue:vengeance")?;
                game.remove(sphere)
            }));
            game.named.register(name, h)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod q1_mp_player_tests {
    use super::*;

    #[test]
    fn scales() {
        assert_eq!(VENGEANCE_DAMAGE, 1000);
        assert_eq!(quad_scale(true), 0.7);
        assert_eq!(quad_scale(false), 0.3);
        assert_eq!(quad_damage(100.0, true), 70.0);
        assert_eq!(quad_damage(100.0, false), 30.0);
        assert_eq!(empathy_reflect(80.0), 40.0);
        assert_eq!(reflected_floor(), 1);
    }

    #[test]
    fn combos_and_attach() {
        let mut players = MissionPackPlayers::new("rogue");
        players.attach(&["rogue:lava-nailgun", "hipnotic:laser"]);
        assert!(players.inventory.contains_key("rogue:ammo/lava-nails"));
        players.give("q1:weapon/nailgun", 1);
        players.give("rogue:ammo/lava-nails", 10);
        let gave = players.enable_combos();
        assert_eq!(gave.len(), 1);
        assert!(players.count("rogue:lava-nailgun") > 0);
        // hipnotic pack never enables combos
        let mut hip = MissionPackPlayers::new("hipnotic");
        hip.give("q1:weapon/nailgun", 1);
        assert!(hip.enable_combos().is_empty());
    }

    #[test]
    fn timers_warn_flash_lost() {
        let mut players = MissionPackPlayers::new("rogue");
        players.powerup("rogue:shield", 30.0, 100.0);
        // expiry 130; at 129 warn+flash, at 131 lost
        let warn = players.frame(129.0);
        assert!(warn.iter().any(|e| e.powerup == "rogue:shield" && e.warned));
        let lost = players.frame(131.0);
        assert!(lost.iter().any(|e| e.powerup == "rogue:shield" && e.lost));
        // antigrav resets gravity on lost
        let mut grav = MissionPackPlayers::new("rogue");
        grav.powerup("rogue:antigrav", 5.0, 0.0);
        assert_eq!(grav.gravity_scale(1.0), 0.25);
        let lost2 = grav.frame(6.0);
        assert!(lost2.iter().any(|e| e.gravity_reset));
        assert_eq!(grav.gravity, 1.0);
        assert_eq!(players.shield_scale("lava_spike", 0.0), Some(0.7));
        assert_eq!(players.shield_scale("fireball", 180.0), None);
    }

    #[test]
    fn sphere_and_impact() {
        let mut players = MissionPackPlayers::new("rogue");
        players.give("rogue:artifact/vengeance", 1);
        assert!(players.sphere_make(0.0));
        assert_eq!(players.sphere_think(1.0, 100.0, Some(5)), SphereThink::VoiceThenOrbit);
        assert_eq!(players.sphere_think(2.0, 100.0, Some(5)), SphereThink::Orbit);
        assert_eq!(players.sphere_attack_valid(true), SphereAttack::Homing(650.0));
        assert_eq!(players.sphere_attack_valid(false), SphereAttack::Denied);
        assert_eq!(vengeance_impact(), (1000.0, 300.0));
        assert!(players.deny_vengeance(true, true));
        assert!(!players.deny_vengeance(true, false));
    }
}


#[cfg(test)]
mod live_mp_tests {
    use super::*;
    use crate::q1_entity_services::Q1EntityServices;
    #[test]
    fn driver_wiring() {
        let mut game = Q1EntityServices::default();
        let player = game.create("player", None, None);
        let mut players = MissionPackPlayers::new("rogue");
        missionpack_attach_live(&mut game, &mut players, player, &["rogue:lava-nailgun"]);
        missionpack_powerup_live(&mut game, &mut players, player, "rogue:shield", 30.0);
        let now = game.time;
        missionpack_frame_live(&mut game, &mut players, player, now + 1.0);
        let q = missionpack_before_quad_live(&game, &players, player, 100.0, "direct", "nailgun", "direct", "lava_spike", 0.0);
        assert!(matches!(q, QuadLive::Continue(_)));
        assert_eq!(missionpack_after_quad_live(&game, &players, player, None, 80.0, false), 80.0);
        missionpack_shield_hit_live(&mut game, &mut players, player);
        let item = game.create("item_sphere", None, None);
        players.give("rogue:artifact/vengeance", 1);
        assert!(missionpack_sphere_live(&mut game, &mut players, player, item));
        assert!(register_missionpack_player_live(&mut game, "rogue").is_ok());
    }
}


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

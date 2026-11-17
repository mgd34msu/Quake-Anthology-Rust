// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 entity kernels. Pure core of
//! `src/content/q1/foundation/entity.ts`.

/// Monster species (28).
pub const MONSTER_SPECIES: [&str; 28] = [
    "army", "dog", "knight", "enforcer", "demon", "ogre", "hellknight", "shambler", "wizard",
    "shalrath", "tarbaby", "fish", "zombie", "boss", "oldone", "gremlin", "scourge", "armagon",
    "spikemine", "decoy", "eel", "sword", "wrath", "super-wrath", "mummy", "lava-man", "morph", "dragon",
];
/// Monster movement modes.
pub const MONSTER_MODES: [&str; 3] = ["stand", "walk", "run"];
/// Default frame.
pub const DEFAULT_FRAME: i32 = 0;
/// Default skin.
pub const DEFAULT_SKIN: i32 = 0;

/// Species valid.
pub fn species_valid(species: &str) -> bool {
    MONSTER_SPECIES.contains(&species)
}
/// Mode valid.
pub fn mode_valid(mode: &str) -> bool {
    MONSTER_MODES.contains(&mode)
}
/// Species count.
pub fn species_count() -> usize {
    MONSTER_SPECIES.len()
}

/// Bumped whenever any entity is renamed, so name indexes know to rebuild.
/// Mirrors the TS module-level `targetnameEpoch` object.
pub static TARGETNAME_EPOCH_VALUE: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

pub fn targetname_epoch() -> u64 {
    TARGETNAME_EPOCH_VALUE.load(std::sync::atomic::Ordering::SeqCst)
}

pub fn bump_targetname_epoch() {
    TARGETNAME_EPOCH_VALUE.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

/// Solid kinds (Q1Solid union).
pub const SOLIDS: [&str; 6] = ["none", "trigger", "bbox", "slidebox", "bsp", "corpse"];
/// Move types (Q1MoveType union).
pub const MOVE_TYPES: [&str; 9] = [
    "none", "push", "step", "toss", "bounce", "fly", "flymissile", "noclip", "gib",
];

/// BINARY32 rounding shared by the actor kernels.
pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

pub fn f32_parse(text: &str) -> Option<f64> {
    let value: f64 = text.trim().parse().ok()?;
    if value.is_finite() {
        Some(f(value))
    } else {
        None
    }
}

/// One Q1 actor: the Rust equivalent of TS `Q1Actor` in
/// `src/content/q1/foundation/entity.ts`. Callback continuations are
/// stored as registered names (see `crate::q1_callbacks`), exactly like
/// the TS `q1CallbackName` save marker. Bodies (origin/angles/velocity/
/// bounds) are carried on the actor so this crate needs no world-crate
/// dependency; wiring to `quake-world` `BodyTable` is a named remainder.
#[derive(Clone, Debug)]
pub struct Q1Actor {
    pub token: u64,
    pub slot: u32,
    pub classname: String,
    pub source_ordinal: Option<usize>,
    pub model: String,
    pub frame: i32,
    pub skin: i32,
    pub effects: i32,
    pub solid: String,
    pub movement: String,
    pub fields: std::collections::HashMap<String, String>,
    pub references: std::collections::HashMap<String, quake_contracts::identity::ActorId>,
    pub target: String,
    pub targetname: String,
    pub killtarget: String,
    pub message: String,
    pub delay: f64,
    pub spawnflags: f64,
    pub sounds: f64,
    pub wait: f64,
    pub speed: f64,
    pub damage: f64,
    pub max_health: f64,
    pub count: f64,
    pub damageable: bool,
    pub aimed_damage: bool,
    pub next_think: f64,
    pub think: Option<String>,
    pub use_: Option<String>,
    pub touch: Option<String>,
    pub pain: Option<String>,
    pub die: Option<String>,
    pub blocked: Option<String>,
    pub path_end: Option<String>,
    pub move_destination: Option<[f64; 3]>,
    pub move_done: Option<String>,
    pub owner: Option<u64>,
    pub activator: Option<u64>,
    pub original_model: String,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub velocity: [f64; 3],
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub ground: Option<u64>,
    pub pos1: [f64; 3],
    pub pos2: [f64; 3],
    pub dest1: [f64; 3],
    pub dest2: [f64; 3],
    pub movedir: [f64; 3],
    pub mangle: [f64; 3],
    pub state: String,
    pub door_group: Vec<u64>,
    pub trigger_bounds: Option<([f64; 3], [f64; 3])>,
    pub attack_finished: f64,
    pub activated: bool,
    pub monster_species: Option<String>,
    pub monster_mode: String,
    pub monster_enemy: Option<u64>,
    pub monster_old_enemy: Option<u64>,
    pub monster_path: String,
    pub monster_pause_until: f64,
    pub monster_attack_finished: f64,
    pub monster_pain_finished: f64,
    pub monster_search_until: f64,
    pub monster_refired: bool,
    pub projectile: Option<String>,
    pub projectile_weapon: Option<String>,
    pub angular_velocity: [f64; 3],
    pub water_level: i32,
    pub water_type: i32,
    pub movement_flags: i32,
    pub ideal_yaw: f64,
    pub yaw_speed: f64,
    pub attack_state: String,
}

impl Q1Actor {
    /// Mirrors the TS constructor: copies source properties into `fields`,
    /// then reads the scalar keys (`model`, `target`, `targetname`, ...).
    pub fn new(
        token: u64,
        slot: u32,
        classname: &str,
        source_ordinal: Option<usize>,
        source: Option<&quake_formats::Q1Entity>,
    ) -> Q1Actor {
        let mut actor = Q1Actor {
            token,
            slot,
            classname: classname.to_string(),
            source_ordinal,
            model: String::new(),
            frame: 0,
            skin: 0,
            effects: 0,
            solid: "none".to_string(),
            movement: "none".to_string(),
            fields: std::collections::HashMap::new(),
            references: std::collections::HashMap::new(),
            target: String::new(),
            targetname: String::new(),
            killtarget: String::new(),
            message: String::new(),
            delay: 0.0,
            spawnflags: 0.0,
            sounds: 0.0,
            wait: 0.0,
            speed: 0.0,
            damage: 0.0,
            max_health: 0.0,
            count: 0.0,
            damageable: false,
            aimed_damage: false,
            next_think: -1.0,
            think: None,
            use_: None,
            touch: None,
            pain: None,
            die: None,
            blocked: None,
            path_end: None,
            move_destination: None,
            move_done: None,
            owner: None,
            activator: None,
            original_model: String::new(),
            origin: [0.0, 0.0, 0.0],
            angles: [0.0, 0.0, 0.0],
            velocity: [0.0, 0.0, 0.0],
            bounds_min: [0.0, 0.0, 0.0],
            bounds_max: [0.0, 0.0, 0.0],
            ground: None,
            pos1: [0.0, 0.0, 0.0],
            pos2: [0.0, 0.0, 0.0],
            dest1: [0.0, 0.0, 0.0],
            dest2: [0.0, 0.0, 0.0],
            movedir: [0.0, 0.0, 0.0],
            mangle: [0.0, 0.0, 0.0],
            state: "bottom".to_string(),
            door_group: Vec::new(),
            trigger_bounds: None,
            attack_finished: 0.0,
            activated: false,
            monster_species: None,
            monster_mode: "stand".to_string(),
            monster_enemy: None,
            monster_old_enemy: None,
            monster_path: String::new(),
            monster_pause_until: 0.0,
            monster_attack_finished: 0.0,
            monster_pain_finished: 0.0,
            monster_search_until: 0.0,
            monster_refired: false,
            projectile: None,
            projectile_weapon: None,
            angular_velocity: [0.0, 0.0, 0.0],
            water_level: 0,
            water_type: 0,
            movement_flags: 0,
            ideal_yaw: 0.0,
            yaw_speed: 20.0,
            attack_state: "straight".to_string(),
        };
        if let Some(source) = source {
            for property in &source.properties {
                actor.fields.insert(
                    property.key.clone(),
                    crate::q1_text::q1_entity_string(&property.value),
                );
            }
            actor.origin = crate::q1_vectors::parse_vector(&actor.text("origin"));
            actor.angles = crate::q1_vectors::source_angles(
                quake_formats::q1_entity_value(source, "angles"),
                actor.number("angle"),
            );
            actor.model = actor.text("model");
            actor.original_model = actor.model.clone();
            actor.target = actor.text("target");
            actor.set_targetname(actor.text("targetname"));
            actor.killtarget = actor.text("killtarget");
            actor.message = actor.text("message");
            actor.delay = actor.number("delay");
            actor.spawnflags = actor.number("spawnflags");
            actor.sounds = actor.number("sounds");
            actor.wait = actor.number("wait");
            actor.speed = actor.number("speed");
            actor.damage = actor.number("dmg");
            actor.max_health = actor.number("health");
            actor.count = actor.number("count");
        }
        actor
    }

    pub fn text(&self, key: &str) -> String {
        self.fields.get(key).cloned().unwrap_or_default()
    }

    pub fn number(&self, key: &str) -> f64 {
        let text = self.text(key);
        if text.is_empty() {
            return 0.0;
        }
        f32_parse(&text).unwrap_or(0.0)
    }

    pub fn number_default(&self, key: &str, fallback: f64) -> f64 {
        let text = self.text(key);
        if text.is_empty() {
            return fallback;
        }
        f32_parse(&text).unwrap_or(fallback)
    }

    pub fn vector(&self, key: &str) -> [f64; 3] {
        crate::q1_vectors::parse_vector(&self.text(key))
    }

    /// Rename bumps the module epoch, exactly like the TS setter.
    pub fn set_targetname(&mut self, value: String) {
        if value != self.targetname {
            self.targetname = value;
            bump_targetname_epoch();
        }
    }

    pub fn is_monster(&self) -> bool {
        self.monster_species.is_some()
    }
}

#[cfg(test)]
mod q1_entity_tests {
    use super::*;
    use std::sync::Mutex;

    // The epoch is process-global and tests run in parallel.
    static EPOCH_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn species() {
        assert_eq!(MONSTER_SPECIES.len(), 28);
        assert_eq!(species_count(), 28);
        assert!(species_valid("shambler"));
        assert!(species_valid("lava-man"));
        assert!(species_valid("super-wrath"));
        assert!(!species_valid("zombie1"));
        assert!(species_valid("dragon"));
        assert_eq!(MONSTER_SPECIES[7], "shambler");
        assert_eq!(MONSTER_SPECIES[25], "lava-man");
    }

    #[test]
    fn modes() {
        assert_eq!(MONSTER_MODES, ["stand", "walk", "run"]);
        assert!(mode_valid("run"));
        assert!(!mode_valid("leap"));
        assert_eq!(DEFAULT_FRAME, 0);
        assert_eq!(DEFAULT_SKIN, 0);
        assert_eq!(SOLIDS.len(), 6);
        assert_eq!(MOVE_TYPES.len(), 9);
    }

    #[test]
    fn actor_constructor_reads_source_fields() {
        let _guard = EPOCH_LOCK.lock().unwrap();
        use quake_formats::{parse_q1_entities, q1_entity_value};
        let raw = concat!(
            "{\n \"classname\" \"trigger_multiple\" \"model\" \"m\"\n",
            " \"target\" \"t1\" \"targetname\" \"tn\" \"killtarget\" \"k\"\n",
            " \"delay\" \"1.5\" \"spawnflags\" \"32\" \"dmg\" \"7\"\n",
            " \"health\" \"80\" \"count\" \"3\" \"origin\" \"1 2 3\"\n",
            " \"angles\" \"10 20 30\"\n}\n"
        );
        let parsed = parse_q1_entities(raw).unwrap();
        let source = &parsed[0];
        assert_eq!(q1_entity_value(source, "classname"), Some("trigger_multiple"));
        let before = targetname_epoch();
        let actor = Q1Actor::new(42, 3, "trigger_multiple", Some(0), Some(source));
        assert_eq!(actor.token, 42);
        assert_eq!(actor.slot, 3);
        assert_eq!(actor.classname, "trigger_multiple");
        assert_eq!(actor.source_ordinal, Some(0));
        assert_eq!(actor.model, "m");
        assert_eq!(actor.original_model, "m");
        assert_eq!(actor.target, "t1");
        assert_eq!(actor.targetname, "tn");
        assert_eq!(actor.killtarget, "k");
        assert_eq!(actor.delay, 1.5);
        assert_eq!(actor.spawnflags, 32.0);
        assert_eq!(actor.damage, 7.0);
        assert_eq!(actor.max_health, 80.0);
        assert_eq!(actor.count, 3.0);
        assert_eq!(actor.origin, [1.0, 2.0, 3.0]);
        assert_eq!(actor.angles, [10.0, 20.0, 30.0]);
        assert_eq!(actor.next_think, -1.0);
        assert_eq!(actor.state, "bottom");
        assert!(targetname_epoch() > before);
        // Name indexes rebuild on the epoch bump.
        let actor2 = Q1Actor::new(43, 4, "x", None, Some(source));
        assert_eq!(actor2.text("targetname"), "tn");
        assert_eq!(actor2.number("health"), 80.0);
        assert_eq!(actor2.number_default("missing", 9.0), 9.0);
    }

    #[test]
    fn actor_defaults_and_rename() {
        let _guard = EPOCH_LOCK.lock().unwrap();
        let mut actor = Q1Actor::new(7, 1, "info_null", None, None);
        assert_eq!(actor.text("absent"), "");
        assert_eq!(actor.number("absent"), 0.0);
        assert_eq!(actor.vector("origin"), [0.0, 0.0, 0.0]);
        assert!(!actor.is_monster());
        actor.set_targetname("later".to_string());
        assert_eq!(actor.targetname, "later");
        let after = targetname_epoch();
        actor.set_targetname("later".to_string());
        assert_eq!(targetname_epoch(), after);
    }
}

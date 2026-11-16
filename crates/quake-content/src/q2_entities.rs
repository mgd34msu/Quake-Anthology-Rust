// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 spawn entity parsing. Port of `parseQ2Entities`, `inhibitQ2Spawn`, and
//! the field helpers in `src/content/q2/foundation/fields.ts`.

use quake_core::common_parse::{parse_q2_token_with, LegacyParseState};

#[derive(Clone, Debug, PartialEq)]
pub struct Q2SpawnFields {
    pub ordinal: usize,
    pub classname: String,
    pub values: Vec<(String, String)>,
}

impl Q2SpawnFields {
    pub fn get(&self, key: &str) -> Option<&str> {
        // TS `values` is a Map: duplicate keys are last-wins.
        self.values
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
}

/// EOF-or-token split: COM_Parse returns "" for both EOF and an empty quoted
/// token; this wrapper pre-scans so the caller can tell them apart.
enum EntityToken {
    Eof,
    Token(String),
}

fn entity_token(data: &[u8], index: &mut usize, limit: usize) -> EntityToken {
    loop {
        while *index < data.len() && data[*index] > 0 && data[*index] <= 32 {
            *index += 1;
        }
        if *index >= data.len() || data[*index] == 0 {
            return EntityToken::Eof;
        }
        if data[*index] != b'/' || data.get(*index + 1) != Some(&b'/') {
            break;
        }
        while *index < data.len() && data[*index] != 0 && data[*index] != b'\n' {
            *index += 1;
        }
    }
    let mut ps = LegacyParseState {
        data: String::from_utf8_lossy(data).into_owned(),
        index: *index,
    };
    let token = parse_q2_token_with(&mut ps, limit);
    *index = ps.index;
    EntityToken::Token(token)
}

/// ED_NewString: `\n` becomes a newline, any other `\X` keeps only the backslash.
/// Port of `value.replace(/\\(.)/gs, (_, e) => e === "n" ? "\n" : "\\")` in fields.ts.
fn entity_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some(_) => {
                    // Non-n escapes keep only the backslash (escaped char is dropped).
                    out.push('\\');
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Port of `parseQ2Entities`. Token limit is 128 in classic, 512 in rerelease.
pub fn parse_q2_entities(source: &str, rerelease: bool) -> Result<Vec<Q2SpawnFields>, String> {
    let limit = if rerelease { 512 } else { 128 };
    let data = source.as_bytes();
    let mut index = 0usize;
    let mut entities: Vec<Q2SpawnFields> = Vec::new();
    loop {
        let token = entity_token(data, &mut index, limit);
        let EntityToken::Token(token) = token else {
            break;
        };
        if token != "{" {
            return Err(format!(
                "Q2 entity {}: expected opening brace",
                entities.len()
            ));
        }
        let mut values: Vec<(String, String)> = Vec::new();
        loop {
            let key = entity_token(data, &mut index, limit);
            let EntityToken::Token(key) = key else {
                return Err(format!(
                    "Q2 entity {}: EOF without closing brace",
                    entities.len()
                ));
            };
            if key == "}" {
                break;
            }
            let value = entity_token(data, &mut index, limit);
            let EntityToken::Token(value) = value else {
                return Err(format!(
                    "Q2 entity {}: missing value for {}",
                    entities.len(),
                    key
                ));
            };
            if value == "}" {
                return Err(format!(
                    "Q2 entity {}: missing value for {}",
                    entities.len(),
                    key
                ));
            }
            // Map.set semantics: duplicate keys are last-wins (keep first
            // insertion order, overwrite the value).
            let stored = entity_string(&value);
            if let Some(pos) = values.iter().position(|(k, _)| k == &key) {
                values[pos].1 = stored;
            } else {
                values.push((key.clone(), stored));
            }
        }
        let classname = values
            .iter()
            .rev()
            .find(|(k, _)| k == "classname")
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        entities.push(Q2SpawnFields {
            ordinal: entities.len(),
            classname,
            values,
        });
    }
    Ok(entities)
}

/// Port of `inhibitQ2Spawn`: whether a spawn field block is inhibited.
pub fn inhibit_q2_spawn(
    fields: &Q2SpawnFields,
    deathmatch: bool,
    rerelease: bool,
    coop: bool,
    skill: i32,
) -> bool {
    if fields.classname == "worldspawn" {
        return false;
    }
    let flags = integer_field(fields, "spawnflags", 0);
    if deathmatch {
        return flags & 2048 != 0;
    }
    if rerelease {
        if coop && flags & 4096 != 0 {
            return true;
        }
        if !coop && flags & 16384 != 0 {
            return true;
        }
    }
    flags
        & (if skill == 0 {
            256
        } else if skill == 1 {
            512
        } else {
            1024
        })
        != 0
}

/// Port of `numberField`.
pub fn number_field(fields: &Q2SpawnFields, key: &str, fallback: f64) -> f64 {
    match fields.get(key) {
        None => fallback,
        Some(value) => quake_core::numeric::native_atof(value),
    }
}

/// Port of `integerField`.
pub fn integer_field(fields: &Q2SpawnFields, key: &str, fallback: i32) -> i32 {
    match fields.get(key) {
        None => fallback,
        Some(value) => quake_core::numeric::native_atoi(value),
    }
}

/// Port of `vectorField`: whitespace-split triples, missing parts are 0.
pub fn vector_field(fields: &Q2SpawnFields, key: &str) -> [f64; 3] {
    let value = fields.get(key).unwrap_or("").trim();
    let mut parts = value.split_whitespace();
    let x = quake_core::numeric::native_atof(parts.next().unwrap_or("0"));
    let y = quake_core::numeric::native_atof(parts.next().unwrap_or("0"));
    let z = quake_core::numeric::native_atof(parts.next().unwrap_or("0"));
    [x, y, z]
}

/// Port of `movedir` from `fields.ts`: y -1 -> +z, y -2 -> -z,
/// otherwise native forward with pitch/yaw and roll forced to zero.
pub fn movedir(angles: [f64; 3]) -> [f64; 3] {
    if angles[0] == 0.0 && angles[1] == -1.0 && angles[2] == 0.0 {
        return [0.0, 0.0, 1.0];
    }
    if angles[0] == 0.0 && angles[1] == -2.0 && angles[2] == 0.0 {
        return [0.0, 0.0, -1.0];
    }
    let v = quake_core::math::angle_vectors_rule(
        quake_contracts::math::Vec3 {
            x: angles[0] as f32,
            y: angles[1] as f32,
            z: 0.0,
        },
        quake_core::math::AngleMathRule::Native,
    );
    [
        v.forward.x as f64,
        v.forward.y as f64,
        v.forward.z as f64,
    ]
}

#[cfg(test)]
mod entities_tests {
    use super::*;

    #[test]
    fn parse_cases() {
        let source =
            "{\nclassname \"worldspawn\"\n}\n{\nclassname \"func_wall\"\norigin \"1 2 3\"\n}\n";
        let entities = parse_q2_entities(source, false).unwrap();
        assert_eq!(entities.len(), 2);
        assert_eq!(entities[0].classname, "worldspawn");
        assert_eq!(entities[1].get("origin"), Some("1 2 3"));
        assert_eq!(entities[0].ordinal, 0);
        // comments skipped
        let entities = parse_q2_entities("// c\n{ \"a\" \"1\" }", false).unwrap();
        assert_eq!(entities.len(), 1);
        // EOF quoted token edge: empty quoted value is a token, not EOF
        let entities = parse_q2_entities("{ \"a\" \"\" }", false).unwrap();
        assert_eq!(entities[0].get("a"), Some(""));
        // backslash-n escape
        let entities = parse_q2_entities("{ \"a\" \"x\\ny\" }", false).unwrap();
        assert_eq!(entities[0].get("a"), Some("x\ny"));
        // errors
        assert!(parse_q2_entities("nope", false).is_err());
        assert!(parse_q2_entities("{ \"a\"", false).is_err());
        assert!(parse_q2_entities("{ \"a\" }", false).is_err());
    }

    #[test]
    fn inhibit_cases() {
        let world = Q2SpawnFields {
            ordinal: 0,
            classname: "worldspawn".into(),
            values: vec![],
        };
        assert!(!inhibit_q2_spawn(&world, true, false, false, 0));
        let f = Q2SpawnFields {
            ordinal: 0,
            classname: "func_wall".into(),
            values: vec![("spawnflags".into(), "2048".into())],
        };
        assert!(inhibit_q2_spawn(&f, true, false, false, 0));
        assert!(!inhibit_q2_spawn(&f, false, false, false, 0));
        let f = Q2SpawnFields {
            ordinal: 0,
            classname: "func_wall".into(),
            values: vec![("spawnflags".into(), "16384".into())],
        };
        assert!(inhibit_q2_spawn(&f, false, true, false, 0));
        assert!(!inhibit_q2_spawn(&f, false, true, true, 0));
        let f = Q2SpawnFields {
            ordinal: 0,
            classname: "func_wall".into(),
            values: vec![("spawnflags".into(), "4096".into())],
        };
        assert!(inhibit_q2_spawn(&f, false, true, true, 0));
        let f = Q2SpawnFields {
            ordinal: 0,
            classname: "func_wall".into(),
            values: vec![("spawnflags".into(), "512".into())],
        };
        assert!(inhibit_q2_spawn(&f, false, false, false, 1));
        assert!(!inhibit_q2_spawn(&f, false, false, false, 0));
    }

    #[test]
    fn field_cases() {
        let f = Q2SpawnFields {
            ordinal: 0,
            classname: "x".into(),
            values: vec![("n".into(), "3.5".into()), ("v".into(), "1 2".into())],
        };
        assert_eq!(number_field(&f, "n", 0.0), 3.5);
        assert_eq!(number_field(&f, "missing", 7.0), 7.0);
        assert_eq!(integer_field(&f, "n", 0), 3);
        assert_eq!(vector_field(&f, "v"), [1.0, 2.0, 0.0]);
        assert_eq!(vector_field(&f, "missing"), [0.0, 0.0, 0.0]);
    }

    #[test]
    fn entity_string_non_n_keeps_only_backslash() {
        // TS: replace(/\\(.)/gs, (_m, e) => e === "n" ? "\n" : "\\")
        // "\t" -> single backslash (drops 't'); "\\" -> single backslash.
        let e = parse_q2_entities(r#"{ "a" "x\ty" }"#, false).unwrap();
        assert_eq!(e[0].get("a"), Some(r"x\y")); // x + "\" + y
        let e = parse_q2_entities("{ \"a\" \"a\\\\b\" }", false).unwrap();
        assert_eq!(e[0].get("a"), Some("a\\b")); // "\\" collapses to "\"
        let e = parse_q2_entities("{ \"a\" \"a\\nb\" }", false).unwrap();
        assert_eq!(e[0].get("a"), Some("a\nb"));
        let e = parse_q2_entities("{ \"a\" \"x\\ry\" }", false).unwrap();
        assert_eq!(e[0].get("a"), Some("x\\y"));
    }

    #[test]
    fn duplicate_keys_last_wins() {
        let e = parse_q2_entities("{ \"a\" \"1\" \"a\" \"2\" }", false).unwrap();
        assert_eq!(e[0].get("a"), Some("2"));
        // Map keeps one entry
        assert_eq!(e[0].values.iter().filter(|(k, _)| k == "a").count(), 1);
        let e = parse_q2_entities("{ \"classname\" \"first\" \"classname\" \"second\" }", false).unwrap();
        assert_eq!(e[0].classname, "second");
        assert_eq!(e[0].get("classname"), Some("second"));
    }

    #[test]
    fn movedir_helper() {
        assert_eq!(movedir([0.0, -1.0, 0.0]), [0.0, 0.0, 1.0]);
        assert_eq!(movedir([0.0, -2.0, 0.0]), [0.0, 0.0, -1.0]);
        // roll/ pitch ignored beyond x/y: z forced 0 in TS, so pitched input still yields forward
        let f = movedir([0.0, 90.0, 45.0]);
        assert!((f[0]).abs() < 1e-6 && (f[1] - 1.0).abs() < 1e-6 && f[2].abs() < 1e-6);
    }
}

/// Entity kind for the live registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2EntityKind {
    Monster,
    Mover,
    Scenery,
    Trigger,
    Turret,
    Player,
    Worldspawn,
    Other,
}

/// Whether a classname is a monster for `G_FindTeams` / spawn purposes.
/// The deathmatch skip uses the `monster_` prefix; `misc_actor` and
/// `misc_insane` are monster definitions without the prefix.
pub fn is_monster_classname(classname: &str) -> bool {
    classname.starts_with("monster_") || classname == "misc_actor" || classname == "misc_insane"
}

/// Deathmatch monster skip (`deathmatch_skip` in `q2_callbacks`).
pub fn deathmatch_skip_monster(mode: &str, classname: &str) -> bool {
    mode == "deathmatch" && is_monster_classname(classname)
}

/// Mover classnames handled by the base mover module.
pub fn is_mover_classname(classname: &str) -> bool {
    matches!(
        classname,
        "func_plat"
            | "func_door_secret"
            | "trigger_elevator"
            | "func_conveyor"
            | "func_killbox"
            | "func_object"
            | "func_door"
            | "func_door_rotating"
            | "func_train"
    )
}

/// Humanoid team flag (0x400) set by `findTeams`.
pub const TEAM_MEMBER_FLAG: i32 = 0x400;
/// Rerelease master flag (0x4000000) used alongside the member flag.
pub const TEAM_MASTER_FLAG_RERELEASE: i32 = 0x4000000;

/// Classify a classname for the entity class registry.
pub fn entity_kind(classname: &str) -> Q2EntityKind {
    if classname == "worldspawn" {
        Q2EntityKind::Worldspawn
    } else if classname == "player" {
        Q2EntityKind::Player
    } else if is_monster_classname(classname) {
        Q2EntityKind::Monster
    } else if is_mover_classname(classname) {
        Q2EntityKind::Mover
    } else if classname.starts_with("turret_") {
        Q2EntityKind::Turret
    } else if classname.starts_with("trigger_") {
        Q2EntityKind::Trigger
    } else if classname.starts_with("func_") || classname.starts_with("misc_") || classname.starts_with("light_") {
        Q2EntityKind::Scenery
    } else {
        Q2EntityKind::Other
    }
}

/// Team name of a spawn block, if any.
pub fn team_name(fields: &Q2SpawnFields) -> Option<&str> {
    fields.get("team").filter(|name| !name.is_empty())
}

/// Whether a monster gibs at a health value.
pub fn will_gib(health: f64, gib_health: f64) -> bool {
    health <= gib_health
}

#[cfg(test)]
mod entity_kind_tests {
    use super::*;

    #[test]
    fn monster_classification() {
        assert!(is_monster_classname("monster_berserk"));
        assert!(is_monster_classname("misc_actor"));
        assert!(is_monster_classname("misc_insane"));
        assert!(!is_monster_classname("func_plat"));
        assert!(deathmatch_skip_monster("deathmatch", "monster_soldier"));
        assert!(deathmatch_skip_monster("deathmatch", "misc_actor"));
        assert!(!deathmatch_skip_monster("coop", "monster_soldier"));
        assert!(!deathmatch_skip_monster("deathmatch", "item_health"));
    }

    #[test]
    fn mover_and_kind() {
        assert!(is_mover_classname("func_plat"));
        assert!(is_mover_classname("func_door"));
        assert!(is_mover_classname("func_train"));
        assert!(!is_mover_classname("func_wall"));
        assert_eq!(entity_kind("worldspawn"), Q2EntityKind::Worldspawn);
        assert_eq!(entity_kind("player"), Q2EntityKind::Player);
        assert_eq!(entity_kind("monster_soldier"), Q2EntityKind::Monster);
        assert_eq!(entity_kind("func_plat"), Q2EntityKind::Mover);
        assert_eq!(entity_kind("turret_base"), Q2EntityKind::Turret);
        assert_eq!(entity_kind("trigger_push"), Q2EntityKind::Trigger);
        assert_eq!(entity_kind("func_wall"), Q2EntityKind::Scenery);
        assert_eq!(entity_kind("item_health"), Q2EntityKind::Other);
        assert_eq!(TEAM_MEMBER_FLAG, 0x400);
    }

    #[test]
    fn team_and_gib() {
        let fields = Q2SpawnFields {
            ordinal: 0,
            classname: "func_plat".into(),
            values: vec![("team".into(), "train".into())],
        };
        assert_eq!(team_name(&fields), Some("train"));
        let fields = Q2SpawnFields {
            ordinal: 0,
            classname: "func_plat".into(),
            values: vec![],
        };
        assert_eq!(team_name(&fields), None);
        assert!(will_gib(-60.0, -60.0));
        assert!(will_gib(-70.0, -60.0));
        assert!(!will_gib(-40.0, -60.0));
    }
}

// ---------------------------------------------------------------------------
// Live spawn dispatch (`Q2SpawnModule` in `foundation/host.ts`,
// `Q2EntityServices::spawn` / `spawnEntity` / `create` / `itemName` /
// `remove` / `targets` / `pickTarget` / `pushTeam` in
// `foundation/entity-services.ts`, and `Q2Foundation::load` /
// `findTeams` in `foundation/runtime.ts`): registered handlers execute
// in registration order over an in-file world, the first handler to
// claim an entity wins, and an unclaimed classname joins the
// unsupported set with the TS diagnostic. Allocation reuses the
// `q2_entity_services` slot/mask/team kernels and the field helpers
// above; session authorities (shared bodies/combat, callback-name
// binding, scheduling, presentation events) stay in
// `q2_entity_services` / `q2_runtime`, and the `load` monster-admission
// replacement pass stays in `q2_runtime::Q2Foundation`.
// ---------------------------------------------------------------------------

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::q2_entity_services::{
    allocated_slot, masked_spawnflags, pick_target_index, reusable_slot, team_member_eligible,
};
use crate::q2_runtime::keep_spawn;

/// Spawn-module body (TS `Q2SpawnModule.spawn`): runs against the
/// attached entity `actor`; `Ok(true)` claims the spawn, `Ok(false)`
/// passes it to the next registered module, `Err` aborts the load.
pub type Q2SpawnHandler = Arc<dyn Fn(&mut Q2EntityWorld, u32) -> Result<bool, String>>;
/// Claiming spawn body for a fixed classname set (returns no claim bit;
/// running it claims the spawn).
pub type Q2SpawnBody = Arc<dyn Fn(&mut Q2EntityWorld, u32) -> Result<(), String>>;
/// Item-name lookup (TS `Q2SpawnModule.itemName`).
pub type Q2ItemNameFn = Arc<dyn Fn(&str) -> Option<String>>;

/// One registered spawn module (TS `Q2SpawnModule`): a spawn handler
/// plus an optional item-name lookup. Callback-name tables
/// (`callbacks`) register through `q2_callbacks`, as in the services.
pub struct Q2SpawnModule {
    spawn: Q2SpawnHandler,
    item_name: Option<Q2ItemNameFn>,
}

impl Q2SpawnModule {
    /// Module from a raw claim-returning handler.
    pub fn new(spawn: Q2SpawnHandler) -> Self {
        Self {
            spawn,
            item_name: None,
        }
    }

    /// Module with an item-name lookup (TS `itemName`).
    pub fn with_item_name(spawn: Q2SpawnHandler, item_name: Q2ItemNameFn) -> Self {
        Self {
            spawn,
            item_name: Some(item_name),
        }
    }

    /// Module claiming exactly `classnames` (the TS modules' classname
    /// switch): the body runs only for a claimed classname and the
    /// spawn is then handled; anything else returns `Ok(false)`.
    pub fn for_classnames(classnames: &[&str], body: Q2SpawnBody) -> Self {
        let claimed: HashSet<String> = classnames.iter().map(|name| name.to_string()).collect();
        Self::new(Arc::new(move |world, actor| {
            let claims = world
                .entity(actor)
                .map(|entity| claimed.contains(&entity.classname))
                .unwrap_or(false);
            if !claims {
                return Ok(false);
            }
            body(world, actor)?;
            Ok(true)
        }))
    }

    /// Module claiming one classname.
    pub fn for_classname(classname: &str, body: Q2SpawnBody) -> Self {
        Self::for_classnames(&[classname], body)
    }
}

/// One unclaimed spawn (TS `unsupported` set entry, keyed by actor with
/// the authored classname/ordinal retained after a later release).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2UnsupportedSpawn {
    pub actor: u32,
    pub source_slot: i32,
    pub classname: String,
    pub ordinal: usize,
}

/// Live entity continuation (TS `Q2Entity` in `foundation/host.ts`,
/// `u32`-linked): the provider-owned fields spawn handlers read and
/// write, plus the in-file body (origin/angles/velocity/bounds) and
/// health the shared tables own in a session.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2LiveEntity {
    pub actor: u32,
    pub source_slot: i32,
    pub generation: u32,
    pub spawn: Q2SpawnFields,
    pub classname: String,
    pub target: String,
    pub targetname: String,
    pub killtarget: String,
    pub combat_target: String,
    pub death_target: String,
    pub health_target: String,
    pub item_target: String,
    pub message: String,
    pub model: String,
    pub model2: String,
    pub model3: String,
    pub model4: String,
    pub spawnflags: i32,
    pub delay: f64,
    pub wait: f64,
    pub speed: f64,
    pub accel: f64,
    pub decel: f64,
    pub damage: i32,
    pub damage_radius: f64,
    pub radius_damage: f64,
    pub count: i32,
    pub health: f64,
    pub max_health: f64,
    pub view_height: f64,
    pub frame: i32,
    pub old_frame: i32,
    pub scale: f64,
    pub alpha: f64,
    pub skin: i32,
    pub effects: i32,
    pub render_flags: i32,
    pub flags: i32,
    pub server_flags: i32,
    pub light_level: f64,
    pub power_cubes: i32,
    pub timestamp: f64,
    pub noise: String,
    pub sound: String,
    pub volume: f64,
    pub attenuation: f64,
    pub random: f64,
    pub map: String,
    pub style: i32,
    pub transition_started: bool,
    pub item_dropped: bool,
    pub clip_mask: i32,
    pub projectile: bool,
    pub dodgeable: bool,
    pub laser_immune: bool,
    pub damageable_target: bool,
    pub visible: bool,
    pub solid: String,
    pub motion: String,
    pub gravity: f64,
    pub gravity_vector: [f64; 3],
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub velocity: [f64; 3],
    pub angular_velocity: [f64; 3],
    pub movedir: [f64; 3],
    pub pos1: [f64; 3],
    pub pos2: [f64; 3],
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub activator: Option<u32>,
    pub enemy: Option<u32>,
    pub owner: Option<u32>,
    pub goal: Option<u32>,
    pub team_master: Option<u32>,
    pub team_chain: Option<u32>,
    pub chain: Option<u32>,
    pub next_think: Option<f64>,
    pub think: Option<String>,
    pub prethink: Option<String>,
    pub postthink: Option<String>,
    pub use_: Option<String>,
    pub touch: Option<String>,
    pub pain: Option<String>,
    pub die: Option<String>,
    pub blocked: Option<String>,
}

impl Q2LiveEntity {
    /// Entity kind (the [`entity_kind`] classification kernel).
    pub fn kind(&self) -> Q2EntityKind {
        entity_kind(&self.classname)
    }

    /// `Q2Entity` constructor defaults: targeting/model strings from
    /// the spawn values, body at the authored origin/angles (`angles`
    /// field, else `angle` as yaw), zero velocity and bounds.
    fn blank(actor: u32, source_slot: i32, generation: u32, spawn: Q2SpawnFields) -> Self {
        let classname = spawn.classname.clone();
        let origin = vector_field(&spawn, "origin");
        let angles = if spawn.get("angles").is_some() {
            vector_field(&spawn, "angles")
        } else {
            [0.0, number_field(&spawn, "angle", 0.0), 0.0]
        };
        let field = |key: &str| spawn.get(key).unwrap_or("").to_string();
        Self {
            actor,
            source_slot,
            generation,
            target: field("target"),
            targetname: field("targetname"),
            killtarget: field("killtarget"),
            combat_target: field("combattarget"),
            death_target: field("deathtarget"),
            health_target: field("healthtarget"),
            item_target: field("itemtarget"),
            message: field("message"),
            model: field("model"),
            classname,
            spawn,
            model2: String::new(),
            model3: String::new(),
            model4: String::new(),
            spawnflags: 0,
            delay: 0.0,
            wait: 0.0,
            speed: 0.0,
            accel: 0.0,
            decel: 0.0,
            damage: 0,
            damage_radius: 0.0,
            radius_damage: 0.0,
            count: 0,
            health: 0.0,
            max_health: 0.0,
            view_height: 0.0,
            frame: 0,
            old_frame: -1,
            scale: 1.0,
            alpha: 1.0,
            skin: 0,
            effects: 0,
            render_flags: 0,
            flags: 0,
            server_flags: 0,
            light_level: 128.0,
            power_cubes: 0,
            timestamp: 0.0,
            noise: String::new(),
            sound: String::new(),
            volume: 0.0,
            attenuation: 0.0,
            random: 0.0,
            map: String::new(),
            style: 0,
            transition_started: false,
            item_dropped: false,
            clip_mask: 0x6000003,
            projectile: false,
            dodgeable: false,
            laser_immune: false,
            damageable_target: false,
            visible: true,
            solid: "none".to_string(),
            motion: "stationary".to_string(),
            gravity: 1.0,
            gravity_vector: [0.0, 0.0, -1.0],
            origin,
            angles,
            velocity: [0.0, 0.0, 0.0],
            angular_velocity: [0.0, 0.0, 0.0],
            movedir: [0.0, 0.0, 0.0],
            pos1: [0.0, 0.0, 0.0],
            pos2: [0.0, 0.0, 0.0],
            bounds_min: [0.0, 0.0, 0.0],
            bounds_max: [0.0, 0.0, 0.0],
            activator: None,
            enemy: None,
            owner: None,
            goal: None,
            team_master: None,
            team_chain: None,
            chain: None,
            next_think: None,
            think: None,
            prethink: None,
            postthink: None,
            use_: None,
            touch: None,
            pain: None,
            die: None,
            blocked: None,
        }
    }
}

/// Spawn report for [`Q2EntityWorld::load`] (TS `Q2SpawnReport` in
/// local-actor shape): `authored` counts every parsed block,
/// `removed_by_source` lists ordinals whose spawn handler left no
/// live actor, and the unsupported lists are cumulative in
/// source-slot order. Admission `replaced` actors are reported by
/// `q2_runtime::Q2Foundation`, which owns that pass.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q2LiveSpawnReport {
    pub authored: usize,
    pub inhibited: usize,
    pub spawned: usize,
    pub unsupported: usize,
    pub entities: Vec<u32>,
    pub monsters: Vec<u32>,
    pub inhibited_ordinals: Vec<usize>,
    pub unsupported_classnames: Vec<String>,
    pub removed_by_source: Vec<usize>,
}

/// Live spawn world (TS `Q2EntityServices` spawn leg + `Q2Foundation`
/// admission): ordered spawn modules, source-slot allocation with
/// freed-slot reuse, and the entity table handlers execute against.
/// Handles are plain `u32`s minted here (`next_handle` from 1), as
/// in `q2_entity_services`.
pub struct Q2EntityWorld {
    modules: Vec<Q2SpawnModule>,
    entities: HashMap<u32, Q2LiveEntity>,
    freed_slots: HashMap<i32, f64>,
    generations: HashMap<i32, u32>,
    next_source_slot: i32,
    next_handle: u32,
    time: f64,
    max_clients: i32,
    rerelease: bool,
    deathmatch: bool,
    coop: bool,
    skill: i32,
    unsupported: Vec<Q2UnsupportedSpawn>,
    diagnostics: Vec<String>,
    current_actor: Option<u32>,
}

impl Q2EntityWorld {
    /// New world with no modules (TS `constructor` slot state:
    /// `nextSourceSlot` starts at `maxClients + 1`).
    pub fn new(max_clients: i32, rerelease: bool, deathmatch: bool, coop: bool, skill: i32) -> Self {
        Self {
            modules: Vec::new(),
            entities: HashMap::new(),
            freed_slots: HashMap::new(),
            generations: HashMap::new(),
            next_source_slot: max_clients + 1,
            next_handle: 1,
            time: 0.0,
            max_clients,
            rerelease,
            deathmatch,
            coop,
            skill,
            unsupported: Vec::new(),
            diagnostics: Vec::new(),
            current_actor: None,
        }
    }

    /// New world with modules pre-registered in dispatch order (TS
    /// `constructor(host, options, modules)`).
    pub fn with_modules(
        max_clients: i32,
        rerelease: bool,
        deathmatch: bool,
        coop: bool,
        skill: i32,
        modules: Vec<Q2SpawnModule>,
    ) -> Self {
        let mut world = Self::new(max_clients, rerelease, deathmatch, coop, skill);
        for module in modules {
            world.register_module(module);
        }
        world
    }

    /// Append one spawn module; dispatch tries modules in
    /// registration order (TS `for (const module of this.modules)`).
    pub fn register_module(&mut self, module: Q2SpawnModule) {
        self.modules.push(module);
    }

    /// Append a raw claim-returning handler as a module.
    pub fn register_handler(&mut self, handler: Q2SpawnHandler) {
        self.register_module(Q2SpawnModule::new(handler));
    }

    /// Append a claiming body for a fixed classname set.
    pub fn register_classnames(&mut self, classnames: &[&str], body: Q2SpawnBody) {
        self.register_module(Q2SpawnModule::for_classnames(classnames, body));
    }

    /// Number of registered spawn modules.
    pub fn module_count(&self) -> usize {
        self.modules.len()
    }

    /// World clock (`host.now()`, the freed-slot reuse reference).
    pub fn now(&self) -> f64 {
        self.time
    }

    /// Set the world clock.
    pub fn set_time(&mut self, time: f64) {
        self.time = time;
    }

    /// Actor whose spawn handler is running (TS `currentActor`
    /// during a callback), if any.
    pub fn current_actor(&self) -> Option<u32> {
        self.current_actor
    }

    /// One live entity by handle (TS `entity(actor)`).
    pub fn entity(&self, actor: u32) -> Option<&Q2LiveEntity> {
        self.entities.get(&actor)
    }

    /// One live entity by handle, mutable (spawn-handler writes).
    pub fn entity_mut(&mut self, actor: u32) -> Option<&mut Q2LiveEntity> {
        self.entities.get_mut(&actor)
    }

    /// Liveness (TS `host.actors.isLive` against the local table).
    pub fn is_live(&self, actor: u32) -> bool {
        self.entities.contains_key(&actor)
    }

    /// Live entity count.
    pub fn entity_count(&self) -> usize {
        self.entities.len()
    }

    /// Source slot of a live actor, if any.
    pub fn source_slot(&self, actor: u32) -> Option<i32> {
        self.entities.get(&actor).map(|entity| entity.source_slot)
    }

    /// Live actors in source-slot order (the ordered scan the team
    /// and target walks share).
    pub fn actors_in_slot_order(&self) -> Vec<u32> {
        let mut ordered: Vec<u32> = self.entities.keys().copied().collect();
        ordered.sort_by_key(|actor| (self.entities[actor].source_slot, *actor));
        ordered
    }

    /// Recorded diagnostics (`host.diagnostic` sink).
    pub fn diagnostics(&self) -> &[String] {
        &self.diagnostics
    }

    /// Record one diagnostic (the handler-facing `host.diagnostic`).
    pub fn diagnostic(&mut self, message: String) {
        self.diagnostics.push(message);
    }

    /// Cumulative unsupported spawns, in first-seen order.
    pub fn unsupported(&self) -> &[Q2UnsupportedSpawn] {
        &self.unsupported
    }

    /// `allocateActor`: smallest reusable freed slot (worldspawn is
    /// slot 0), handle mint with the per-slot generation. The shared
    /// body TS creates here is the blank record `attach` installs.
    fn allocate_actor(&mut self, fields: &Q2SpawnFields) -> (u32, i32, u32) {
        let freed: Vec<i32> = self.freed_slots.keys().copied().collect();
        let times: Vec<f64> = freed.iter().map(|slot| self.freed_slots[slot]).collect();
        let reusable = reusable_slot(&freed, &times, self.time);
        let slot = allocated_slot(&fields.classname, reusable, &mut self.next_source_slot);
        self.freed_slots.remove(&slot);
        let generation = *self.generations.get(&slot).unwrap_or(&0);
        self.generations.insert(slot, generation + 1);
        let handle = self.next_handle;
        self.next_handle += 1;
        (handle, slot, generation)
    }

    /// `attach`: build the continuation from authored fields (masked
    /// spawnflags, `delay`/`wait`/`speed`/`accel`/`decel`/`dmg`/
    /// `count`/`health`/`noise`/`map`/`volume`/`attenuation`/`random`/
    /// `style`) and insert it live. No spawn handler runs here.
    fn attach(&mut self, handle: u32, slot: i32, generation: u32, fields: Q2SpawnFields) -> u32 {
        let mut entity = Q2LiveEntity::blank(handle, slot, generation, fields.clone());
        entity.spawnflags = masked_spawnflags(integer_field(&fields, "spawnflags", 0), self.rerelease);
        entity.delay = number_field(&fields, "delay", 0.0);
        entity.wait = number_field(&fields, "wait", 0.0);
        entity.speed = number_field(&fields, "speed", 0.0);
        entity.accel = number_field(&fields, "accel", 0.0);
        entity.decel = number_field(&fields, "decel", 0.0);
        entity.damage = integer_field(&fields, "dmg", 0);
        entity.count = integer_field(&fields, "count", 0);
        let health = integer_field(&fields, "health", 0) as f64;
        entity.max_health = health;
        entity.health = health;
        entity.noise = fields.get("noise").unwrap_or("").to_string();
        entity.map = fields.get("map").unwrap_or("").to_string();
        entity.volume = number_field(&fields, "volume", 0.0);
        entity.attenuation = number_field(&fields, "attenuation", 0.0);
        entity.random = number_field(&fields, "random", 0.0);
        entity.style = integer_field(&fields, "style", 0);
        self.entities.insert(handle, entity);
        handle
    }

    /// Execute the registered spawn handlers against one attached
    /// entity (TS `spawnEntity`): modules run in registration order
    /// with `current_actor` scoped to the entity, the first `true`
    /// claim wins, and handlers may nest spawns or remove the entity.
    /// An unclaimed spawn joins the unsupported set (once per actor)
    /// and records the TS diagnostic; the entity itself is returned
    /// live either way. A handler error aborts the dispatch.
    pub fn spawn_entity(&mut self, actor: u32) -> Result<bool, String> {
        let Some((classname, ordinal, source_slot)) = self
            .entities
            .get(&actor)
            .map(|entity| (entity.classname.clone(), entity.spawn.ordinal, entity.source_slot))
        else {
            return Ok(false);
        };
        let mut index = 0;
        while index < self.modules.len() {
            let handler = self.modules[index].spawn.clone();
            index += 1;
            let previous = self.current_actor;
            self.current_actor = Some(actor);
            let result = handler(self, actor);
            self.current_actor = previous;
            if result? {
                return Ok(true);
            }
        }
        if !self.unsupported.iter().any(|entry| entry.actor == actor) {
            self.unsupported.push(Q2UnsupportedSpawn {
                actor,
                source_slot,
                classname: classname.clone(),
                ordinal,
            });
        }
        self.diagnostic(format!(
            "Q2 spawn handler not yet imported: {classname} at authored entity {ordinal}"
        ));
        Ok(false)
    }

    /// Spawn one authored field block (TS `spawn`: allocate, attach,
    /// then `spawnEntity`). Returns the actor even when no module
    /// claimed it or its handler removed it.
    pub fn spawn(&mut self, fields: Q2SpawnFields) -> Result<u32, String> {
        let (handle, slot, generation) = self.allocate_actor(&fields);
        let actor = self.attach(handle, slot, generation, fields);
        self.spawn_entity(actor)?;
        Ok(actor)
    }

    /// Create a runtime entity without an authored ordinal (TS
    /// `create` with ordinal -1, here `usize::MAX`): allocation and
    /// attach only, no spawn handler runs, so internal classnames
    /// never raise the unsupported diagnostic.
    pub fn create(&mut self, classname: &str, values: Vec<(String, String)>) -> u32 {
        let fields = Q2SpawnFields {
            ordinal: usize::MAX,
            classname: classname.to_string(),
            values,
        };
        let (handle, slot, generation) = self.allocate_actor(&fields);
        self.attach(handle, slot, generation, fields)
    }

    /// Release one entity (TS `remove` + the `onRelease` slot
    /// bookkeeping): `bodyque` and player-slot actors (`slot <=
    /// max_clients`, which covers worldspawn slot 0) are not
    /// released; a released slot becomes reusable per
    /// [`reusable_slot`], and the actor leaves the unsupported set.
    /// The visibility/schedule side effects TS emits belong to the
    /// session services (`q2_entity_services::Q2EntityServices`).
    pub fn remove(&mut self, actor: u32) -> bool {
        let Some(entity) = self.entities.get(&actor) else {
            return false;
        };
        if entity.classname == "bodyque" || entity.source_slot <= self.max_clients {
            return false;
        }
        let slot = entity.source_slot;
        self.entities.remove(&actor);
        self.unsupported.retain(|entry| entry.actor != actor);
        if slot > self.max_clients {
            self.freed_slots.insert(slot, self.time);
        }
        true
    }

    /// First registered module item name for a classname (TS
    /// `itemName`): modules are asked in registration order and the
    /// first non-`None` answer wins.
    pub fn item_name(&self, classname: &str) -> Option<String> {
        for module in &self.modules {
            if let Some(lookup) = &module.item_name {
                if let Some(name) = lookup(classname) {
                    return Some(name);
                }
            }
        }
        None
    }

    /// Live entities with a `targetname`, in source-slot order (TS
    /// `targets`); the empty name matches nothing.
    pub fn targets(&self, name: &str) -> Vec<u32> {
        if name.is_empty() {
            return Vec::new();
        }
        self.actors_in_slot_order()
            .into_iter()
            .filter(|actor| self.entities[actor].targetname == name)
            .collect()
    }

    /// One of the first eight target matches (TS `pickTarget` /
    /// `G_PickTarget`): `floor(random * count)` over the capped
    /// match list, reusing [`pick_target_index`].
    pub fn pick_target(&self, name: &str, random: f64) -> Option<u32> {
        let targets = self.targets(name);
        pick_target_index(targets.len(), random).map(|index| targets[index])
    }

    /// Walk the team chain (TS `pushTeam`): resolve through
    /// `team_master` first, then follow `team_chain` from the
    /// master. A handler-authored cycle stops at the repeat.
    pub fn push_team(&self, actor: u32) -> Vec<u32> {
        let Some(entity) = self.entities.get(&actor) else {
            return Vec::new();
        };
        let master = entity
            .team_master
            .filter(|candidate| self.entities.contains_key(candidate))
            .unwrap_or(actor);
        let mut members: Vec<u32> = Vec::new();
        let mut current = Some(master);
        while let Some(member) = current {
            if members.contains(&member) {
                break;
            }
            members.push(member);
            current = self.entities.get(&member).and_then(|entity| entity.team_chain);
        }
        members
    }

    /// Team name of a live actor, if any (the [`team_name`] kernel).
    fn team_of(&self, actor: u32) -> Option<String> {
        self.entities
            .get(&actor)
            .and_then(|entity| team_name(&entity.spawn).map(|name| name.to_string()))
    }

    /// `G_FindTeams`, followed by the rerelease `G_FixTeams` train
    /// repair (TS `findTeams` in `foundation/runtime.ts`): in slot
    /// order, the first unflagged member of each `team` becomes its
    /// master (rerelease also sets the master flag) and later
    /// members chain onto it flagged; rerelease `func_train`s with
    /// spawnflag 8 that ended unflagged are then re-mastered over
    /// their whole team with speed propagation and `push` motion.
    pub fn find_teams(&mut self) {
        let ordered = self.actors_in_slot_order();
        for master in &ordered {
            let master = *master;
            let Some(name) = self.team_of(master) else {
                continue;
            };
            let Some((master_slot, flagged)) = self
                .entities
                .get(&master)
                .map(|entity| (entity.source_slot, entity.flags & TEAM_MEMBER_FLAG != 0))
            else {
                continue;
            };
            if flagged {
                continue;
            }
            if let Some(entity) = self.entities.get_mut(&master) {
                entity.team_master = Some(master);
                if self.rerelease {
                    entity.flags |= TEAM_MASTER_FLAG_RERELEASE;
                }
            }
            let mut chain = master;
            for member in &ordered {
                let member = *member;
                let eligible = self.entities.get(&member).is_some_and(|entity| {
                    team_member_eligible(
                        member == master,
                        entity.source_slot,
                        master_slot,
                        team_name(&entity.spawn) == Some(name.as_str()),
                        entity.flags & TEAM_MEMBER_FLAG != 0,
                    )
                });
                if !eligible {
                    continue;
                }
                if let Some(previous) = self.entities.get_mut(&chain) {
                    previous.team_chain = Some(member);
                }
                if let Some(entity) = self.entities.get_mut(&member) {
                    entity.team_master = Some(master);
                    entity.flags |= TEAM_MEMBER_FLAG;
                }
                chain = member;
            }
        }
        if !self.rerelease {
            return;
        }
        for master in &ordered {
            let master = *master;
            let Some(name) = self.team_of(master) else {
                continue;
            };
            let Some(speed) = self.entities.get(&master).and_then(|entity| {
                (entity.classname == "func_train"
                    && entity.spawnflags & 8 != 0
                    && entity.flags & TEAM_MEMBER_FLAG == 0)
                    .then_some(entity.speed)
            }) else {
                continue;
            };
            if let Some(entity) = self.entities.get_mut(&master) {
                entity.team_master = Some(master);
                entity.team_chain = None;
                entity.flags = (entity.flags & !TEAM_MEMBER_FLAG) | TEAM_MASTER_FLAG_RERELEASE;
            }
            let mut chain = master;
            for member in &ordered {
                let member = *member;
                if member == master || self.team_of(member).as_deref() != Some(name.as_str()) {
                    continue;
                }
                if let Some(previous) = self.entities.get_mut(&chain) {
                    previous.team_chain = Some(member);
                }
                if let Some(entity) = self.entities.get_mut(&member) {
                    entity.team_master = Some(master);
                    entity.team_chain = None;
                    entity.flags = (entity.flags & !TEAM_MASTER_FLAG_RERELEASE) | TEAM_MEMBER_FLAG;
                    entity.speed = speed;
                    entity.motion = "push".to_string();
                }
                chain = member;
            }
        }
    }

    /// Authored map admission (TS `Q2Foundation::load` without the
    /// monster-admission replacement pass, which `q2_runtime` owns):
    /// parse the entity string, keep-filter (ordinal 0 always
    /// spawns, via [`keep_spawn`]), inhibit-gate, execute the spawn
    /// dispatch in authored order, split live spawns from
    /// `removed_by_source`, then `findTeams`.
    pub fn load(
        &mut self,
        source: &str,
        keep: Option<&HashSet<usize>>,
    ) -> Result<Q2LiveSpawnReport, String> {
        let parsed = parse_q2_entities(source, self.rerelease)?;
        let mut report = Q2LiveSpawnReport {
            authored: parsed.len(),
            ..Q2LiveSpawnReport::default()
        };
        for field in parsed {
            let ordinal = field.ordinal;
            if !keep_spawn(keep, ordinal) {
                continue;
            }
            if inhibit_q2_spawn(&field, self.deathmatch, self.rerelease, self.coop, self.skill) {
                report.inhibited_ordinals.push(ordinal);
                continue;
            }
            let actor = self.spawn(field)?;
            if !self.is_live(actor) {
                report.removed_by_source.push(ordinal);
                continue;
            }
            report.entities.push(actor);
            if self
                .entity(actor)
                .map(|entity| entity.kind() == Q2EntityKind::Monster)
                .unwrap_or(false)
            {
                report.monsters.push(actor);
            }
        }
        self.find_teams();
        let mut unsupported: Vec<&Q2UnsupportedSpawn> = self.unsupported.iter().collect();
        unsupported.sort_by_key(|entry| entry.source_slot);
        report.unsupported_classnames = unsupported
            .iter()
            .map(|entry| entry.classname.clone())
            .collect();
        report.inhibited = report.inhibited_ordinals.len();
        report.spawned = report.entities.len();
        report.unsupported = report.unsupported_classnames.len();
        Ok(report)
    }

    /// [`Self::load`] over the full authored set (`keep: None`).
    pub fn load_all(&mut self, source: &str) -> Result<Q2LiveSpawnReport, String> {
        self.load(source, None)
    }
}

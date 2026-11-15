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

// SPDX-License-Identifier: GPL-2.0-or-later
//! Quake II rerelease `g_save.cpp` source-JSON codec and record helpers.
//! Port of `src/persistence/q2-rerelease.ts`. Dotted FIELD_AUTO names
//! remain flat JSON keys.

use crate::save_value::SaveFormatError;
use crate::source_json::{
    parse_source_json, source_number, source_object, write_source_json, SaveNumber, SourceValue,
};

/// Game save: root, game object, client objects.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseGameSave {
    pub root: SourceValue,
    pub game: SourceValue,
    pub clients: Vec<SourceValue>,
}

/// Level save: root, level object, entity slots (index-keyed records).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseLevelSave {
    pub root: SourceValue,
    pub level: SourceValue,
    pub entities: Vec<(i64, SourceValue)>,
}

fn err(path: &str, message: &str) -> SaveFormatError {
    SaveFormatError {
        path: path.to_string(),
        message: message.to_string(),
    }
}

fn get<'a>(fields: &'a [(String, SourceValue)], key: &str) -> Option<&'a SourceValue> {
    fields.iter().find(|(name, _)| name == key).map(|(_, v)| v)
}

fn root_of(text: &str) -> Result<SourceValue, SaveFormatError> {
    let parsed = parse_source_json(text)?;
    let root = source_object(Some(&parsed), "q2-rerelease")?;
    if source_number(get(root, "save_version"), "save_version", 0.0)? != 1.0 {
        return Err(err("q2-rerelease", "unsupported game save version"));
    }
    Ok(parsed)
}

/// Decode a rerelease game save.
pub fn decode_q2_rerelease_game(text: &str) -> Result<Q2RereleaseGameSave, SaveFormatError> {
    let root = root_of(text)?;
    let fields = source_object(Some(&root), "q2-rerelease")?;
    let game = source_object(get(fields, "game"), "game")?.to_vec();
    let clients = match get(fields, "clients") {
        Some(SourceValue::Array(clients)) => clients,
        _ => return Err(err("clients", "expected client array")),
    };
    let mut decoded = Vec::new();
    for (index, client) in clients.iter().enumerate() {
        source_object(Some(client), &format!("clients[{index}]"))?;
        decoded.push(client.clone());
    }
    Ok(Q2RereleaseGameSave {
        root,
        game: SourceValue::Object(game),
        clients: decoded,
    })
}

/// Encode a rerelease game save.
pub fn encode_q2_rerelease_game(save: &Q2RereleaseGameSave) -> String {
    let root = source_object(Some(&save.root), "q2-rerelease").expect("root is an object");
    let mut fields: Vec<(String, SourceValue)> = root
        .iter()
        .filter(|(name, _)| name != "game" && name != "clients")
        .cloned()
        .collect();
    fields.push(("game".to_string(), save.game.clone()));
    fields.push((
        "clients".to_string(),
        SourceValue::Array(save.clients.clone()),
    ));
    write_source_json(&SourceValue::Object(fields))
}

/// Decode a rerelease level save.
pub fn decode_q2_rerelease_level(text: &str) -> Result<Q2RereleaseLevelSave, SaveFormatError> {
    let root = root_of(text)?;
    let fields = source_object(Some(&root), "q2-rerelease")?;
    let level = source_object(get(fields, "level"), "level")?.to_vec();
    let records = source_object(get(fields, "entities"), "entities")?;
    let mut entities = Vec::new();
    for (key, record) in records {
        let slot = key.parse::<i64>().map_err(|_| {
            err(&format!("entities.{key}"), "invalid source entity index")
        })?;
        if slot < 0 || slot.to_string() != *key {
            return Err(err(
                &format!("entities.{key}"),
                "invalid source entity index",
            ));
        }
        let entity = source_object(Some(record), &format!("entities.{key}"))?.to_vec();
        entities.push((slot, SourceValue::Object(entity)));
    }
    Ok(Q2RereleaseLevelSave {
        root,
        level: SourceValue::Object(level),
        entities,
    })
}

/// Encode a rerelease level save.
pub fn encode_q2_rerelease_level(save: &Q2RereleaseLevelSave) -> String {
    let root = source_object(Some(&save.root), "q2-rerelease").expect("root is an object");
    let mut fields: Vec<(String, SourceValue)> = root
        .iter()
        .filter(|(name, _)| name != "level" && name != "entities")
        .cloned()
        .collect();
    fields.push(("level".to_string(), save.level.clone()));
    fields.push((
        "entities".to_string(),
        SourceValue::Object(
            save.entities
                .iter()
                .map(|(slot, entity)| (slot.to_string(), entity.clone()))
                .collect(),
        ),
    ));
    write_source_json(&SourceValue::Object(fields))
}

/// A 3D source vector (missing reads as zero).
pub type Q2Vec3 = (f64, f64, f64);

fn vector(value: Option<&SourceValue>, path: &str) -> Result<Q2Vec3, SaveFormatError> {
    match value {
        None => Ok((0.0, 0.0, 0.0)),
        Some(SourceValue::Array(items)) if items.len() == 3 => Ok((
            source_number(Some(&items[0]), path, 0.0)?,
            source_number(Some(&items[1]), path, 0.0)?,
            source_number(Some(&items[2]), path, 0.0)?,
        )),
        _ => Err(err(path, "expected source vec3")),
    }
}

fn vector_value(v: &Q2Vec3) -> SourceValue {
    SourceValue::Array(vec![number(v.0), number(v.1), number(v.2)])
}

fn number(value: f64) -> SourceValue {
    SourceValue::Number(SaveNumber {
        text: value.to_string(),
    })
}

fn boolean(record: &[(String, SourceValue)], key: &str) -> Result<bool, SaveFormatError> {
    match get(record, key) {
        None => Ok(false),
        Some(SourceValue::Boolean(value)) => Ok(*value),
        _ => Err(err(key, "expected boolean")),
    }
}

fn set(record: &mut Vec<(String, SourceValue)>, key: &str, value: SourceValue) {
    if let Some((_, current)) = record.iter_mut().find(|(name, _)| name == key) {
        *current = value;
    } else {
        record.push((key.to_string(), value));
    }
}

fn number_field(record: &[(String, SourceValue)], key: &str) -> Result<f64, SaveFormatError> {
    source_number(get(record, key), key, 0.0)
}

/// Fog save record fields.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2FogSave {
    pub color: Q2Vec3,
    pub density: f64,
    pub color_off: Q2Vec3,
    pub density_off: f64,
    pub sky_factor: f64,
    pub sky_factor_off: f64,
}

/// Height fog save record fields.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2HeightFogSave {
    pub falloff: f64,
    pub density: f64,
    pub start_color: Q2Vec3,
    pub start_distance: f64,
    pub end_color: Q2Vec3,
    pub end_distance: f64,
    pub falloff_off: f64,
    pub density_off: f64,
    pub start_color_off: Q2Vec3,
    pub start_distance_off: f64,
    pub end_color_off: Q2Vec3,
    pub end_distance_off: f64,
}

/// Brush animation save record fields.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2BrushAnimationSave {
    pub start: f64,
    pub end: f64,
    pub style: f64,
    pub speed: f64,
    pub no_wrap: bool,
    pub alternate_start: f64,
    pub alternate_end: f64,
    pub alternate_style: f64,
    pub alternate_speed: f64,
    pub alternate_no_wrap: bool,
    pub enabled: bool,
    pub alternate: bool,
    pub currently_alternate: bool,
    pub next_tick: f64,
}

/// Point-of-interest save record fields.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PoiSave {
    pub valid: bool,
    pub point: Q2Vec3,
    pub stage: f64,
    pub image: f64,
    pub dynamic_entity: Option<f64>,
}

/// Read a fog record.
pub fn read_q2_fog(record: &[(String, SourceValue)]) -> Result<Q2FogSave, SaveFormatError> {
    Ok(Q2FogSave {
        color: vector(get(record, "fog.color"), "fog.color")?,
        density: number_field(record, "fog.density")?,
        color_off: vector(get(record, "fog.color_off"), "fog.color_off")?,
        density_off: number_field(record, "fog.density_off")?,
        sky_factor: number_field(record, "fog.sky_factor")?,
        sky_factor_off: number_field(record, "fog.sky_factor_off")?,
    })
}

/// Write a fog record in place.
pub fn write_q2_fog(record: &mut Vec<(String, SourceValue)>, fog: &Q2FogSave) {
    set(record, "fog.color", vector_value(&fog.color));
    set(record, "fog.density", number(fog.density));
    set(record, "fog.color_off", vector_value(&fog.color_off));
    set(record, "fog.density_off", number(fog.density_off));
    set(record, "fog.sky_factor", number(fog.sky_factor));
    set(record, "fog.sky_factor_off", number(fog.sky_factor_off));
}

/// Read a height fog record.
pub fn read_q2_height_fog(record: &[(String, SourceValue)]) -> Result<Q2HeightFogSave, SaveFormatError> {
    let n = |key: &str| source_number(get(record, &format!("heightfog.{key}")), &format!("heightfog.{key}"), 0.0);
    let v = |key: &str| vector(get(record, &format!("heightfog.{key}")), &format!("heightfog.{key}"));
    Ok(Q2HeightFogSave {
        falloff: n("falloff")?,
        density: n("density")?,
        start_color: v("start_color")?,
        start_distance: n("start_dist")?,
        end_color: v("end_color")?,
        end_distance: n("end_dist")?,
        falloff_off: n("falloff_off")?,
        density_off: n("density_off")?,
        start_color_off: v("start_color_off")?,
        start_distance_off: n("start_dist_off")?,
        end_color_off: v("end_color_off")?,
        end_distance_off: n("end_dist_off")?,
    })
}

/// Write a height fog record in place.
pub fn write_q2_height_fog(record: &mut Vec<(String, SourceValue)>, fog: &Q2HeightFogSave) {
    for (key, value) in [
        ("falloff", fog.falloff),
        ("density", fog.density),
        ("start_dist", fog.start_distance),
        ("end_dist", fog.end_distance),
        ("falloff_off", fog.falloff_off),
        ("density_off", fog.density_off),
        ("start_dist_off", fog.start_distance_off),
        ("end_dist_off", fog.end_distance_off),
    ] {
        set(record, &format!("heightfog.{key}"), number(value));
    }
    for (key, value) in [
        ("start_color", &fog.start_color),
        ("end_color", &fog.end_color),
        ("start_color_off", &fog.start_color_off),
        ("end_color_off", &fog.end_color_off),
    ] {
        set(record, &format!("heightfog.{key}"), vector_value(value));
    }
}

/// Read a brush animation record.
pub fn read_q2_brush_animation(
    record: &[(String, SourceValue)],
) -> Result<Q2BrushAnimationSave, SaveFormatError> {
    let n = |key: &str| source_number(get(record, &format!("bmodel_anim.{key}")), &format!("bmodel_anim.{key}"), 0.0);
    let b = |key: &str| boolean(record, &format!("bmodel_anim.{key}"));
    Ok(Q2BrushAnimationSave {
        start: n("start")?,
        end: n("end")?,
        style: n("style")?,
        speed: n("speed")?,
        no_wrap: b("nowrap")?,
        alternate_start: n("alt_start")?,
        alternate_end: n("alt_end")?,
        alternate_style: n("alt_style")?,
        alternate_speed: n("alt_speed")?,
        alternate_no_wrap: b("alt_nowrap")?,
        enabled: b("enabled")?,
        alternate: b("alternate")?,
        currently_alternate: b("currently_alternate")?,
        next_tick: n("next_tick")?,
    })
}

/// Write a brush animation record in place.
pub fn write_q2_brush_animation(record: &mut Vec<(String, SourceValue)>, animation: &Q2BrushAnimationSave) {
    for (key, value) in [
        ("start", animation.start),
        ("end", animation.end),
        ("style", animation.style),
        ("speed", animation.speed),
        ("alt_start", animation.alternate_start),
        ("alt_end", animation.alternate_end),
        ("alt_style", animation.alternate_style),
        ("alt_speed", animation.alternate_speed),
        ("next_tick", animation.next_tick),
    ] {
        set(record, &format!("bmodel_anim.{key}"), number(value));
    }
    for (key, value) in [
        ("nowrap", animation.no_wrap),
        ("alt_nowrap", animation.alternate_no_wrap),
        ("enabled", animation.enabled),
        ("alternate", animation.alternate),
        ("currently_alternate", animation.currently_alternate),
    ] {
        set(record, &format!("bmodel_anim.{key}"), SourceValue::Boolean(value));
    }
}

/// Read a point-of-interest record.
pub fn read_q2_poi(level: &[(String, SourceValue)]) -> Result<Q2PoiSave, SaveFormatError> {
    let dynamic = match get(level, "current_dynamic_poi") {
        None | Some(SourceValue::Null) => None,
        Some(value) => Some(source_number(Some(value), "current_dynamic_poi", 0.0)?),
    };
    Ok(Q2PoiSave {
        valid: boolean(level, "valid_poi")?,
        point: vector(get(level, "current_poi"), "current_poi")?,
        stage: number_field(level, "current_poi_stage")?,
        image: number_field(level, "current_poi_image")?,
        dynamic_entity: dynamic,
    })
}

/// Write a point-of-interest record in place.
pub fn write_q2_poi(level: &mut Vec<(String, SourceValue)>, poi: &Q2PoiSave) {
    set(level, "valid_poi", SourceValue::Boolean(poi.valid));
    set(level, "current_poi", vector_value(&poi.point));
    set(level, "current_poi_stage", number(poi.stage));
    set(level, "current_poi_image", number(poi.image));
    set(
        level,
        "current_dynamic_poi",
        poi.dynamic_entity.map(number).unwrap_or(SourceValue::Null),
    );
}

/// Read an ammo capacity record (missing reads as empty).
pub fn read_q2_ammo_capacity(persistent: &[(String, SourceValue)]) -> Result<Vec<f64>, SaveFormatError> {
    match get(persistent, "max_ammo") {
        None => Ok(Vec::new()),
        Some(SourceValue::Array(values)) => values
            .iter()
            .enumerate()
            .map(|(index, value)| source_number(Some(value), &format!("max_ammo[{index}]"), 0.0))
            .collect(),
        _ => Err(err("max_ammo", "expected ammo capacity array")),
    }
}

/// Write an ammo capacity record in place.
pub fn write_q2_ammo_capacity(persistent: &mut Vec<(String, SourceValue)>, values: &[f64]) {
    set(persistent, "max_ammo", SourceValue::Array(values.iter().map(|v| number(*v)).collect()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_and_level_round_trip() {
        let text = r#"{"save_version":1,"game":{"time":5},"clients":[{"name":"player"}]}"#;
        let save = decode_q2_rerelease_game(text).unwrap();
        assert_eq!(save.clients.len(), 1);
        let again = decode_q2_rerelease_game(&encode_q2_rerelease_game(&save)).unwrap();
        assert_eq!(again.clients, save.clients);
        let bad = r#"{"save_version":2,"game":{},"clients":[]}"#;
        assert_eq!(
            decode_q2_rerelease_game(bad).unwrap_err().path,
            "q2-rerelease"
        );

        let text = r#"{"save_version":1,"level":{"name":"base1"},"entities":{"3":{"health":20}}}"#;
        let save = decode_q2_rerelease_level(text).unwrap();
        assert_eq!(save.entities.len(), 1);
        assert_eq!(save.entities[0].0, 3);
        let again = decode_q2_rerelease_level(&encode_q2_rerelease_level(&save)).unwrap();
        assert_eq!(again.entities[0].0, 3);
    }

    #[test]
    fn fog_and_poi_helpers() {
        let mut record: Vec<(String, SourceValue)> = Vec::new();
        let fog = Q2FogSave {
            color: (1.0, 2.0, 3.0),
            density: 0.5,
            color_off: (0.0, 0.0, 0.0),
            density_off: 0.0,
            sky_factor: 1.0,
            sky_factor_off: 0.0,
        };
        write_q2_fog(&mut record, &fog);
        assert_eq!(read_q2_fog(&record).unwrap(), fog);
        let anim = Q2BrushAnimationSave {
            start: 0.0,
            end: 2.0,
            style: 0.0,
            speed: 1.0,
            no_wrap: true,
            alternate_start: 0.0,
            alternate_end: 0.0,
            alternate_style: 0.0,
            alternate_speed: 0.0,
            alternate_no_wrap: false,
            enabled: true,
            alternate: false,
            currently_alternate: false,
            next_tick: 5.0,
        };
        write_q2_brush_animation(&mut record, &anim);
        assert_eq!(read_q2_brush_animation(&record).unwrap(), anim);
        let poi = Q2PoiSave {
            valid: true,
            point: (1.0, 2.0, 3.0),
            stage: 2.0,
            image: 7.0,
            dynamic_entity: None,
        };
        write_q2_poi(&mut record, &poi);
        assert_eq!(read_q2_poi(&record).unwrap(), poi);
        write_q2_ammo_capacity(&mut record, &[10.0, 25.0]);
        assert_eq!(read_q2_ammo_capacity(&record).unwrap(), vec![10.0, 25.0]);
        assert_eq!(read_q2_ammo_capacity(&[]).unwrap(), Vec::<f64>::new());
    }
}

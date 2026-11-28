// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM component source entity extraction and component state/spatial.
//! Port of `qvmWeaponInitializationEntities`, `QvmComponentState`,
//! `QvmComponentSpatialOptions`, and `qvmComponentSpatial` from
//! `src/app/bootstrap/simulation/qvm-component-state.ts`.

use quake_formats::{parse_q1_entities, q1_entity_value};

use std::collections::BTreeMap;

use quake_contracts::common::CommandDialect;
use quake_contracts::identity::ActorId;
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::scene_trace::{
    PointContentsQuery, PointContentsResult, QueryTarget, TraceHit, TracePolicy, TraceQuery,
    TraceResult, TraceShape,
};
use quake_core::command_buffer::dialect_name;
use quake_core::common_parse::{CommonParseCursor, CommonParseState};
use quake_core::cvars::{CvarRegistry, CvarSaveState, CvarState};
use quake_guest::qvm_game_data_view::{GameDataView, QvmGameDataState};
use quake_guest::qvm_server_game::QvmServerTraceQuery;
use quake_guest::qvm_shared_entity::{
    qvm_shared_entity_bytes, read_qvm_shared_entity, QvmSharedEntity,
};
use quake_guest::qvm_trace_record::{QvmTraceRecord, SourceTracePlane};
use quake_guest::qvm_user_command::QvmAbiProfile;
use quake_persistence::save_value::{restore_parse_state, save_parse_state, SaveReader};
use quake_world::spatial::SpatialActor;
use quake_world::SharedSceneQueries;
use serde_json::{json, Value};

const INITIALIZATION_CLASSES: &[&str] = &[
    "worldspawn",
    "info_player_start",
    "info_player_deathmatch",
    "info_player_intermission",
    "team_CTF_redplayer",
    "team_CTF_blueplayer",
    "team_CTF_redspawn",
    "team_CTF_bluespawn",
];

fn quote(value: &str) -> Result<String, String> {
    if value.contains('"') || value.contains('\0') {
        return Err("Unquotable QVM spawn field".to_string());
    }
    Ok(format!("\"{value}\""))
}

/// `qvmWeaponInitializationEntities`: keep only source initialization
/// entities and require exactly one authored worldspawn.
pub fn qvm_weapon_initialization_entities(text: &str) -> Result<String, String> {
    let entities = parse_q1_entities(text)?;
    let selected: Vec<_> = entities
        .iter()
        .filter(|entity| {
            INITIALIZATION_CLASSES.contains(&q1_entity_value(entity, "classname").unwrap_or(""))
        })
        .collect();
    if selected
        .iter()
        .filter(|entity| q1_entity_value(entity, "classname") == Some("worldspawn"))
        .count()
        != 1
    {
        return Err("QVM component requires one authored worldspawn".to_string());
    }
    let mut out = String::new();
    for entity in selected {
        out.push_str("{\n");
        let mut fields = Vec::new();
        for property in &entity.properties {
            fields.push(format!(
                "{} {}",
                quote(&property.key)?,
                quote(&property.value)?
            ));
        }
        out.push_str(&fields.join("\n"));
        out.push('\n');
        out.push_str("}\n");
    }
    Ok(out)
}

const CLIENTS: i64 = 64;
const CONFIGSTRINGS: i64 = 1024;

/// File checkpoint seam for [`QvmComponentState`].
/// `quake_guest::qvm_file_syscalls::QvmFiles` has no
/// `captureCheckpoint`/`restoreCheckpoint` yet; the orchestrator
/// adds it there. Callers adapt their file owner to this trait.
pub trait QvmComponentFiles {
    fn capture_checkpoint(&self) -> Result<Value, String>;
    fn restore_checkpoint(&mut self, value: &Value) -> Result<(), String>;
}

/// Host state every QVM component source keeps for its borrowed qagame image.
/// Port of `QvmComponentState` in `qvm-component-state.ts`.
pub struct QvmComponentState {
    configstrings: BTreeMap<i64, String>,
    userinfo: BTreeMap<i64, String>,
    parser: CommonParseState,
    cursor: CommonParseCursor,
    cvars: CvarRegistry,
}

impl QvmComponentState {
    pub fn new(entity_text: &str, cvars: CvarRegistry) -> Result<Self, String> {
        let filtered = qvm_weapon_initialization_entities(entity_text)?;
        Ok(Self {
            configstrings: BTreeMap::new(),
            userinfo: BTreeMap::new(),
            parser: CommonParseState::new(),
            cursor: CommonParseCursor::new(&filtered),
            cvars,
        })
    }

    pub fn configstrings(&self) -> &BTreeMap<i64, String> {
        &self.configstrings
    }

    pub fn configstrings_mut(&mut self) -> &mut BTreeMap<i64, String> {
        &mut self.configstrings
    }

    pub fn userinfo(&self) -> &BTreeMap<i64, String> {
        &self.userinfo
    }

    pub fn userinfo_mut(&mut self) -> &mut BTreeMap<i64, String> {
        &mut self.userinfo
    }

    pub fn parser(&self) -> &CommonParseState {
        &self.parser
    }

    pub fn parser_mut(&mut self) -> &mut CommonParseState {
        &mut self.parser
    }

    pub fn cursor(&self) -> &CommonParseCursor {
        &self.cursor
    }

    pub fn cursor_mut(&mut self) -> &mut CommonParseCursor {
        &mut self.cursor
    }

    pub fn cvars(&self) -> &CvarRegistry {
        &self.cvars
    }

    pub fn cvars_mut(&mut self) -> &mut CvarRegistry {
        &mut self.cvars
    }

    /// Source-neutral part of the host checkpoint; callers add their
    /// own scalar fields.
    pub fn capture(
        &self,
        data: &GameDataView,
        files: &dyn QvmComponentFiles,
    ) -> Result<Value, String> {
        let state = data.checkpoint();
        let configstrings: Vec<Value> = self
            .configstrings
            .iter()
            .map(|(index, value)| json!({"index": index, "value": value}))
            .collect();
        let userinfo: Vec<Value> = self
            .userinfo
            .iter()
            .map(|(slot, value)| json!({"slot": slot, "value": value}))
            .collect();
        let cursor = match self.cursor.offset() {
            Some(offset) => json!(offset),
            None => Value::Null,
        };
        Ok(json!({
            "data": {
                "entitiesWord": state.entities_word,
                "numEntities": state.num_entities,
                "entityStride": state.entity_stride,
                "clientsWord": state.clients_word,
                "clientStride": state.client_stride,
            },
            "cvars": cvar_save_state_to_value(&self.cvars.capture_save_state()?),
            "configstrings": configstrings,
            "userinfo": userinfo,
            "files": files.capture_checkpoint()?,
            "entityText": self.cursor.source(),
            "cursor": cursor,
            "parser": save_parse_state(&self.parser),
        }))
    }

    pub fn restore(
        &mut self,
        reader: &SaveReader<'_>,
        data: &mut GameDataView,
        files: &mut dyn QvmComponentFiles,
        label: &str,
    ) -> Result<(), String> {
        reader
            .field("entityText")
            .map_err(|e| e.to_string())?
            .literal_string(self.cursor.source())
            .map_err(|e| e.to_string())?;
        let saved = reader.field("data").map_err(|e| e.to_string())?;
        data.restore(QvmGameDataState {
            entities_word: i32_from_reader(&saved, "entitiesWord", i64::MIN)?,
            num_entities: i32_from_reader(&saved, "numEntities", 0)?,
            entity_stride: i32_from_reader(&saved, "entityStride", 0)?,
            clients_word: i32_from_reader(&saved, "clientsWord", i64::MIN)?,
            client_stride: i32_from_reader(&saved, "clientStride", 0)?,
        })?;
        let cvars_state =
            cvar_save_state_from_reader(&reader.field("cvars").map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        self.cvars.restore_save_state(&cvars_state)?;
        self.configstrings.clear();
        self.userinfo.clear();
        let userinfo = reader
            .field("userinfo")
            .map_err(|e| e.to_string())?
            .list(|cell| {
                Ok::<_, quake_persistence::save_value::SaveFormatError>((
                    cell.field("slot")?.integer(0)?,
                    cell.field("value")?.string()?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for (slot, value) in userinfo {
            if slot >= CLIENTS || self.userinfo.contains_key(&slot) {
                return Err(format!("Invalid saved {label} client"));
            }
            self.userinfo.insert(slot, value);
        }
        let configstrings = reader
            .field("configstrings")
            .map_err(|e| e.to_string())?
            .list(|cell| {
                Ok::<_, quake_persistence::save_value::SaveFormatError>((
                    cell.field("index")?.integer(0)?,
                    cell.field("value")?.string()?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for (index, value) in configstrings {
            if index >= CONFIGSTRINGS || self.configstrings.contains_key(&index) {
                return Err(format!("Invalid saved {label} configstring"));
            }
            self.configstrings.insert(index, value);
        }
        let cursor = reader
            .field("cursor")
            .map_err(|e| e.to_string())?
            .nullable(|cell| cell.integer(0))
            .map_err(|e| e.to_string())?;
        match cursor {
            Some(offset) => {
                if offset as usize > self.cursor.terminator() {
                    return Err("COM_Parse cursor is outside its C byte string".to_string());
                }
                self.cursor.set_offset(Some(offset as usize));
            }
            None => self.cursor.set_offset(None),
        }
        let parser_value = reader
            .field("parser")
            .map_err(|e| e.to_string())?
            .raw()
            .cloned()
            .ok_or_else(|| "expected a record".to_string())?;
        restore_parse_state(&mut self.parser, &parser_value).map_err(|e| e.to_string())?;
        let files_value = reader
            .field("files")
            .map_err(|e| e.to_string())?
            .raw()
            .cloned()
            .ok_or_else(|| "expected a record".to_string())?;
        files.restore_checkpoint(&files_value)?;
        Ok(())
    }
}

fn i32_from_reader(reader: &SaveReader<'_>, name: &str, minimum: i64) -> Result<i32, String> {
    let value = reader
        .field(name)
        .map_err(|e| e.to_string())?
        .integer(minimum)
        .map_err(|e| e.to_string())?;
    i32::try_from(value).map_err(|_| "expected an integer in range".to_string())
}

fn dialect_from_name(name: &str) -> Option<CommandDialect> {
    match name {
        "q1-netquake" => Some(CommandDialect::Q1Netquake),
        "q1-quakeworld" => Some(CommandDialect::Q1Quakeworld),
        "q2-classic" => Some(CommandDialect::Q2Classic),
        "q2-rerelease" => Some(CommandDialect::Q2Rerelease),
        "q3" => Some(CommandDialect::Q3),
        _ => None,
    }
}

fn cvar_save_state_to_value(state: &CvarSaveState) -> Value {
    let variables: Vec<Value> = state
        .variables
        .iter()
        .map(|variable| {
            json!({
                "name": variable.name,
                "value": variable.value,
                "resetValue": variable.reset_value,
                "latchedValue": variable.latched_value,
                "flags": variable.flags,
                "modified": variable.modified,
                "modificationCount": variable.modification_count,
                "numericValue": variable.numeric_value,
                "integerValue": variable.integer_value,
            })
        })
        .collect();
    json!({
        "dialect": dialect_name(state.dialect),
        "variables": variables,
        "order": state.order,
        "changedFlags": state.changed_flags,
        "cheatsEnabled": state.cheats_enabled,
        "serverActive": state.server_active,
        "clientConnected": state.client_connected,
        "highCharacters": state.high_characters,
        "clientInfo": state.client_info,
        "serverInfo": state.server_info,
        "userinfoDirty": state.userinfo_dirty,
        "consoleVariables": state.console_variables,
    })
}

fn cvar_save_state_from_reader(
    reader: &SaveReader<'_>,
) -> Result<CvarSaveState, quake_persistence::save_value::SaveFormatError> {
    let dialect_text = reader.field("dialect")?.string()?;
    let dialect = dialect_from_name(&dialect_text).ok_or_else(|| {
        quake_persistence::save_value::SaveFormatError {
            path: format!("{}.dialect", "cvars"),
            message: "expected a cvar dialect".to_string(),
        }
    })?;
    // `prepareRegistryRestore` in `src/core/cvars/index.ts`: deleted
    // variables serialize as `null` holes and are skipped on restore.
    let variables_raw = reader.field("variables")?.list(|cell| {
        cell.nullable(|item| {
            Ok::<_, quake_persistence::save_value::SaveFormatError>((
                item.field("name")?.string()?,
                item.field("value")?.string()?,
                item.field("resetValue")?.string()?,
                item.field("latchedValue")?
                    .nullable(|field| field.string())?,
                item.field("flags")?.integer(0)?,
                item.field("modified")?.boolean()?,
                item.field("modificationCount")?.integer(0)?,
                item.field("numericValue")?.number()?,
                item.field("integerValue")?.integer(i64::MIN)?,
            ))
        })
    })?;
    let mut variables: Vec<CvarState> = Vec::with_capacity(variables_raw.len());
    for (
        index,
        (
            name,
            value,
            reset_value,
            latched_value,
            flags,
            modified,
            modification_count,
            numeric_value,
            integer_value,
        ),
    ) in variables_raw.into_iter().flatten().enumerate()
    {
        let flags_u32 =
            u32::try_from(flags).map_err(|_| quake_persistence::save_value::SaveFormatError {
                path: "cvars.variables".to_string(),
                message: "expected an integer in range".to_string(),
            })?;
        let integer_i32 = i32::try_from(integer_value).map_err(|_| {
            quake_persistence::save_value::SaveFormatError {
                path: "cvars.variables".to_string(),
                message: "expected an integer in range".to_string(),
            }
        })?;
        variables.push(CvarState {
            index,
            name,
            value,
            reset_value,
            latched_value,
            flags: flags_u32,
            modified,
            modification_count,
            numeric_value: numeric_value as f32,
            integer_value: integer_i32,
        });
    }
    let order = reader.field("order")?.list(|item| item.string())?;
    let changed_flags = reader.field("changedFlags")?.integer(0)?;
    let changed_flags_u32 = u32::try_from(changed_flags).map_err(|_| {
        quake_persistence::save_value::SaveFormatError {
            path: "cvars.changedFlags".to_string(),
            message: "expected an integer in range".to_string(),
        }
    })?;
    Ok(CvarSaveState {
        dialect,
        variables,
        order,
        changed_flags: changed_flags_u32,
        cheats_enabled: reader.field("cheatsEnabled")?.boolean()?,
        server_active: reader.field("serverActive")?.boolean()?,
        client_connected: reader.field("clientConnected")?.boolean()?,
        high_characters: reader.field("highCharacters")?.boolean()?,
        client_info: reader.field("clientInfo")?.string()?,
        server_info: reader.field("serverInfo")?.string()?,
        userinfo_dirty: reader.field("userinfoDirty")?.boolean()?,
        console_variables: reader
            .field("consoleVariables")?
            .list(|item| item.string())?,
    })
}

fn entity_field_offset(profile: QvmAbiProfile, modern: usize) -> usize {
    match profile {
        QvmAbiProfile::Modern => modern,
        QvmAbiProfile::LegacyBase => {
            if modern < 428 {
                modern - 8
            } else {
                modern - 12
            }
        }
    }
}

fn read_entity(data: &GameDataView, slot: i32) -> Result<QvmSharedEntity, String> {
    let offset = data.entity_offset(slot as i64)?;
    let bytes = qvm_shared_entity_bytes(data.abi_profile);
    let view = data.memory().copy_bytes(offset, bytes)?;
    read_qvm_shared_entity(&view, data.abi_profile)
}

fn write_entity_word(
    data: &mut GameDataView,
    slot: i32,
    modern_offset: usize,
    value: i32,
) -> Result<(), String> {
    let offset = data.entity_offset(slot as i64)?;
    let field = entity_field_offset(data.abi_profile, modern_offset);
    data.memory_mut()
        .write_i32(offset + field, value)
        .map(|_| ())
}

fn write_entity_vec(
    data: &mut GameDataView,
    slot: i32,
    modern_offset: usize,
    value: Vec3,
) -> Result<(), String> {
    let offset = data.entity_offset(slot as i64)?;
    let field = entity_field_offset(data.abi_profile, modern_offset);
    data.memory_mut()
        .write_vec3(offset + field, value)
        .map(|_| ())
}

/// Shared scene queries used by [`qvm_component_spatial`].
/// Port of the `SharedSceneQueries` surface consumed by
/// `qvm-component-state.ts` (`trace`, `pointContents`, `queryActors`,
/// `pointLeaf`, `leafCluster`, `leafArea`, `clusterVisible`,
/// `areasConnected`). The Rust dispatcher exposes `queryActors`
/// only for the Q1 family; Q2/Q3 return no actors.
pub trait QvmComponentScene {
    fn trace(&mut self, query: &TraceQuery) -> TraceResult;
    fn point_contents(&self, query: &PointContentsQuery) -> PointContentsResult;
    fn query_actors(&self, bounds: &Bounds) -> Vec<SpatialActor>;
    fn point_leaf(&self, point: Vec3) -> i32;
    fn leaf_cluster(&self, leaf: i32) -> i32;
    fn leaf_area(&self, leaf: i32) -> i32;
    fn cluster_visible(&mut self, from: i32, to: i32, phs: bool) -> bool;
    fn areas_connected(&self, first: i32, second: i32) -> bool;
}

impl<'a> QvmComponentScene for SharedSceneQueries<'a> {
    fn trace(&mut self, query: &TraceQuery) -> TraceResult {
        SharedSceneQueries::trace(self, query)
    }

    fn point_contents(&self, query: &PointContentsQuery) -> PointContentsResult {
        SharedSceneQueries::point_contents(self, query)
    }

    fn query_actors(&self, bounds: &Bounds) -> Vec<SpatialActor> {
        match self {
            SharedSceneQueries::Q1(scene) => scene.spatial.query(bounds, None),
            SharedSceneQueries::Q2(_) | SharedSceneQueries::Q3(_) => Vec::new(),
        }
    }

    fn point_leaf(&self, point: Vec3) -> i32 {
        SharedSceneQueries::point_leaf(self, point)
    }

    fn leaf_cluster(&self, leaf: i32) -> i32 {
        SharedSceneQueries::leaf_cluster(self, leaf)
    }

    fn leaf_area(&self, leaf: i32) -> i32 {
        SharedSceneQueries::leaf_area(self, leaf)
    }

    fn cluster_visible(&mut self, from: i32, to: i32, phs: bool) -> bool {
        SharedSceneQueries::cluster_visible(self, from, to, phs)
    }

    fn areas_connected(&self, first: i32, second: i32) -> bool {
        SharedSceneQueries::areas_connected(self, first, second)
    }
}

/// Options for [`qvm_component_spatial`].
/// Port of `QvmComponentSpatialOptions` in `qvm-component-state.ts`.
pub struct QvmComponentSpatialOptions<'a> {
    pub scene: &'a mut dyn QvmComponentScene,
    pub cvars: &'a CvarRegistry,
    pub data: &'a mut GameDataView,
    pub label: String,
    pub actor_for_slot: &'a dyn Fn(i32) -> Option<ActorId>,
    pub slot_of: &'a dyn Fn(&ActorId) -> i32,
    pub hidden: Option<&'a dyn Fn(&ActorId) -> bool>,
    pub reject: &'a dyn Fn(&str) -> std::convert::Infallible,
}

/// Spatial imports shared by the QVM component sources: collision,
/// contents, PVS and entity linking all come from shared scene queries.
/// Port of `qvmComponentSpatial` in `qvm-component-state.ts`.
pub struct QvmComponentSpatial<'a> {
    scene: &'a mut dyn QvmComponentScene,
    cvars: &'a CvarRegistry,
    data: &'a mut GameDataView,
    label: String,
    actor_for_slot: &'a dyn Fn(i32) -> Option<ActorId>,
    slot_of: &'a dyn Fn(&ActorId) -> i32,
    hidden: Option<&'a dyn Fn(&ActorId) -> bool>,
    reject: &'a dyn Fn(&str) -> std::convert::Infallible,
}

impl<'a> QvmComponentSpatial<'a> {
    pub fn trace(&mut self, input: &QvmServerTraceQuery) -> Result<QvmTraceRecord, String> {
        let shape = if input.capsule {
            TraceShape::Capsule {
                bounds: Bounds {
                    min: input.min,
                    max: input.max,
                },
            }
        } else {
            TraceShape::Box {
                bounds: Bounds {
                    min: input.min,
                    max: input.max,
                },
            }
        };
        let curves = self.cvars.variable_value("cm_noCurves") == 0.0;
        let query = TraceQuery {
            start: input.start,
            end: input.end,
            shape,
            target: QueryTarget::World,
            policy: TracePolicy::Q3 {
                contents_mask: input.mask,
                curves,
                player_curve_clip: self.cvars.variable_value("cm_playerCurveClip") != 0.0,
            },
            pass_actor: (self.actor_for_slot)(input.pass_entity_num),
        };
        let result = self.scene.trace(&query);
        match result {
            TraceResult::Q3 {
                fields,
                contents,
                surface_flags,
                source_plane,
            } => Ok(QvmTraceRecord {
                all_solid: fields.all_solid,
                start_solid: fields.start_solid,
                fraction: fields.fraction,
                end: fields.end,
                plane: SourceTracePlane {
                    normal: source_plane.plane.normal,
                    distance: source_plane.plane.distance,
                    plane_type: source_plane.plane_type as u8,
                    signbits: source_plane.signbits as u8,
                },
                surface_flags,
                contents,
                entity_num: match fields.hit {
                    TraceHit::Actor { actor } => (self.slot_of)(&actor),
                    _ => {
                        if fields.fraction == 1.0 {
                            1023
                        } else {
                            1022
                        }
                    }
                },
            }),
            _ => Err(format!("{} trace lost its source policy", self.label)),
        }
    }

    pub fn point_contents(&mut self, point: Vec3, pass: i32) -> Result<i32, String> {
        let sample = self.scene.point_contents(&PointContentsQuery {
            point,
            target: QueryTarget::World,
            policy: TracePolicy::Q3 {
                contents_mask: -1,
                curves: true,
                player_curve_clip: true,
            },
            pass_actor: (self.actor_for_slot)(pass),
        });
        match sample {
            PointContentsResult::Q3 { contents } => Ok(contents),
            _ => Err(format!("{} contents lost its source policy", self.label)),
        }
    }

    pub fn area_entities(&mut self, bounds: Bounds, maximum: i32) -> Vec<i32> {
        let found = self.scene.query_actors(&bounds);
        let mut actors = found;
        if let Some(hidden) = self.hidden {
            actors.retain(|entry| !hidden(&entry.body.actor));
        }
        let sliced = if maximum < 0 {
            actors
        } else {
            actors
                .into_iter()
                .take(maximum as usize)
                .collect::<Vec<_>>()
        };
        sliced
            .into_iter()
            .map(|entry| (self.slot_of)(&entry.body.actor))
            .collect()
    }

    pub fn entity_contact(&mut self, _bounds: Bounds, _slot: i64, _capsule: bool) -> ! {
        match (self.reject)("perform undeclared brush contact") {}
    }

    pub fn set_brush_model(&mut self, _slot: i64, _name: &str) -> ! {
        match (self.reject)("bind a primary brush") {}
    }

    pub fn adjust_area_portal_state(&mut self, _slot: i64, _open: bool) -> ! {
        match (self.reject)("change world portals") {}
    }

    pub fn in_pvs(&mut self, first: Vec3, second: Vec3, ignore_portals: bool) -> bool {
        let a = self.scene.point_leaf(first);
        let b = self.scene.point_leaf(second);
        self.scene.cluster_visible(
            self.scene.leaf_cluster(a),
            self.scene.leaf_cluster(b),
            false,
        ) && (ignore_portals
            || self
                .scene
                .areas_connected(self.scene.leaf_area(a), self.scene.leaf_area(b)))
    }

    pub fn areas_connected(&mut self, first: i32, second: i32) -> bool {
        self.scene.areas_connected(first, second)
    }

    pub fn link(&mut self, slot: i32) -> Result<(), String> {
        let entity = read_entity(self.data, slot)?;
        let origin = entity.r.current_origin;
        let mins = entity.r.mins;
        let maxs = entity.r.maxs;
        write_entity_word(self.data, slot, 416, 1)?;
        write_entity_vec(
            self.data,
            slot,
            464,
            Vec3 {
                x: origin.x + mins.x - 1.0,
                y: origin.y + mins.y - 1.0,
                z: origin.z + mins.z - 1.0,
            },
        )?;
        write_entity_vec(
            self.data,
            slot,
            476,
            Vec3 {
                x: origin.x + maxs.x + 1.0,
                y: origin.y + maxs.y + 1.0,
                z: origin.z + maxs.z + 1.0,
            },
        )?;
        Ok(())
    }

    pub fn unlink(&mut self, slot: i32) -> Result<(), String> {
        write_entity_word(self.data, slot, 416, 0)?;
        Ok(())
    }
}

/// Spatial imports shared by the QVM component sources.
/// Port of `qvmComponentSpatial` in `qvm-component-state.ts`.
pub fn qvm_component_spatial(options: QvmComponentSpatialOptions<'_>) -> QvmComponentSpatial<'_> {
    QvmComponentSpatial {
        scene: options.scene,
        cvars: options.cvars,
        data: options.data,
        label: options.label,
        actor_for_slot: options.actor_for_slot,
        slot_of: options.slot_of,
        hidden: options.hidden,
        reject: options.reject,
    }
}

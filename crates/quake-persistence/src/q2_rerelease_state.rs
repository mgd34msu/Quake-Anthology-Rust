// SPDX-License-Identifier: GPL-2.0-or-later
//! Quake II rerelease state checkpoints.
//! Port of `src/persistence/q2-rerelease-state.ts` (fog state, player
//! state, players checkpoint, module checkpoint incl. Q64 eyes/cameras/
//! dummies, and encode/decode trios).

use serde_json::Value;

use crate::q1_foundation::read_saved_actor;
use crate::save_image::SavedActorId;
use crate::save_profiles::read_vector;
use crate::save_value::{decode_checkpoint_value, encode_checkpoint_value, SaveFormatError, SaveReader};

/// Fog state.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2FogState {
    pub density: f64,
    pub color: (f64, f64, f64),
    pub sky_factor: f64,
}

/// Height fog state.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2HeightFogState {
    pub start_color: (f64, f64, f64),
    pub start_distance: f64,
    pub end_color: (f64, f64, f64),
    pub end_distance: f64,
    pub falloff: f64,
    pub density: f64,
}

/// Fog state plus height fog.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2FogPair {
    pub fog: Q2FogState,
    pub height_fog: Q2HeightFogState,
}

/// Pending landmark change.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PendingLandmark {
    pub name: String,
    pub relative_origin: (f64, f64, f64),
    pub relative_velocity: (f64, f64, f64),
    pub relative_view_angles: (f64, f64, f64),
}

/// One rerelease player state.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleasePlayerState {
    pub spawned: bool,
    pub game_help1_changed: f64,
    pub game_help2_changed: f64,
    pub help_changed: f64,
    pub help_time: f64,
    pub seat: i64,
    pub social_id: String,
    pub auto_switch: i64,
    pub auto_shield: f64,
    pub dogtag: String,
    pub slime_debounce: f64,
    pub wind_sound_time: f64,
    pub animation_time: f64,
    pub flash_time: f64,
    pub flashes: f64,
    pub last_damage_until: f64,
    pub last_firing_until: f64,
    pub lives: f64,
    pub invisibility_until: f64,
    pub invisibility_fade_until: f64,
    pub coop_respawn_state: String,
    pub flashlight: bool,
    pub fog: Q2FogPair,
    pub wanted_fog: Q2FogPair,
    pub fog_transition: f64,
    pub bob_skip: bool,
    pub impact_delta: f64,
    pub on_ladder: bool,
    pub grapple_released_until: f64,
    pub grapple_attached: bool,
    pub awaiting_respawn: bool,
    pub respawn_timeout: f64,
    pub pending_landmark: Option<Q2PendingLandmark>,
    pub slow_view_angles: (f64, f64, f64),
    pub quake_time: f64,
    pub help_location: (f64, f64, f64),
    pub help_image: String,
    pub help_points: Vec<(f64, f64, f64)>,
    pub help_index: f64,
    pub help_draw_time: f64,
    pub help_marker_until: f64,
}

/// Rerelease player options.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseOptions {
    pub coop_squad_respawn: bool,
    pub coop_instanced_items: bool,
    pub coop_lives: bool,
    pub coop_num_lives: f64,
    pub deathmatch_force_respawn: bool,
    pub deathmatch_no_fall_damage: bool,
    pub deathmatch_allow_exit: bool,
    pub deathmatch_spawn_farthest: bool,
    pub deathmatch_force_respawn_time: f64,
    pub coop_player_collision: bool,
    pub auto_save_minimum_time: f64,
}

/// Intermission camera.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2IntermissionCamera {
    pub origin: (f64, f64, f64),
    pub angles: (f64, f64, f64),
}

/// One squad spawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2SquadSpawn {
    pub actor: SavedActorId,
    pub origin: (f64, f64, f64),
    pub angles: (f64, f64, f64),
}

/// The rerelease players checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleasePlayersCheckpoint {
    pub version: i64,
    pub options: Q2RereleaseOptions,
    pub coop_restart_time: f64,
    pub intermission_flags: f64,
    pub intermission_fade_until: Option<f64>,
    pub intermission_camera: Option<Q2IntermissionCamera>,
    pub intermission_camera_set: bool,
    pub deadly_kill_box: bool,
    pub players: Vec<(SavedActorId, Q2RereleasePlayerState)>,
    pub squad_spawns: Vec<Q2SquadSpawn>,
}

/// Sky state.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2SkyState {
    pub name: String,
    pub rotation: f64,
    pub auto_rotate: bool,
    pub axis: (f64, f64, f64),
}

/// Point of interest state.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PoiState {
    pub actor: SavedActorId,
    pub origin: (f64, f64, f64),
    pub image: String,
    pub dynamic: Option<SavedActorId>,
}

/// Mission state.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2MissionState {
    pub primary: String,
    pub secondary: String,
    pub primary_changes: f64,
    pub secondary_changes: f64,
}

/// One visited level in the campaign.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2CampaignLevel {
    pub map: String,
    pub name: String,
    pub visit_order: f64,
    pub total_secrets: f64,
    pub found_secrets: f64,
    pub total_monsters: f64,
    pub killed_monsters: f64,
    pub time: f64,
}

/// Campaign state.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2CampaignState {
    pub mission: Q2MissionState,
    pub cross_unit_flags: f64,
    pub visited_maps: Vec<String>,
    pub levels: Vec<Q2CampaignLevel>,
}

/// One Q64 eye.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Q64Eye {
    pub actor: SavedActorId,
    pub neutral_angles: (f64, f64, f64),
    pub eye_position: (f64, f64, f64),
    pub vision_cone: f64,
}

/// One Q64 camera.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Q64Camera {
    pub actor: SavedActorId,
    pub remaining: f64,
    pub distance: f64,
    pub speed: f64,
    pub angles: (f64, f64, f64),
}

/// One Q64 dummy.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Q64Dummy {
    pub actor: SavedActorId,
    pub fade_remaining: f64,
    pub fade_duration: f64,
    pub fading: bool,
}

/// Q64 checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Q64Checkpoint {
    pub eyes: Vec<Q2Q64Eye>,
    pub cameras: Vec<Q2Q64Camera>,
    pub dummies: Vec<Q2Q64Dummy>,
}

/// One health bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2HealthBar {
    pub controller: SavedActorId,
    pub target: SavedActorId,
    pub dead_until: Option<f64>,
}

/// One picked-up entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PickedUp {
    pub actor: SavedActorId,
    pub slots: Vec<i64>,
}

/// The rerelease module checkpoint.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseModuleCheckpoint {
    pub version: i64,
    pub world_fog: Q2FogPair,
    pub story: String,
    pub sky: Q2SkyState,
    pub poi: Option<Q2PoiState>,
    pub poi_stage: f64,
    pub last_auto_save: f64,
    pub goals: Option<String>,
    pub goal_number: f64,
    pub campaign: Q2CampaignState,
    pub q64: Q2Q64Checkpoint,
    pub lights: Vec<(SavedActorId, bool)>,
    pub health_bars: Vec<Option<Q2HealthBar>>,
    pub health_targets: Vec<(SavedActorId, SavedActorId)>,
    pub picked_up_by: Vec<Q2PickedUp>,
    pub trigger_sound_times: Vec<(SavedActorId, f64)>,
}

/// Read a fog state.
pub fn read_q2_fog_state(reader: &SaveReader<'_>) -> Result<Q2FogPair, SaveFormatError> {
    let fog = reader.field("fog")?;
    let height = reader.field("heightFog")?;
    Ok(Q2FogPair {
        fog: Q2FogState {
            density: fog.field("density")?.number()?,
            color: read_vector(&fog.field("color")?)?,
            sky_factor: fog.field("skyFactor")?.number()?,
        },
        height_fog: Q2HeightFogState {
            start_color: read_vector(&height.field("startColor")?)?,
            start_distance: height.field("startDistance")?.number()?,
            end_color: read_vector(&height.field("endColor")?)?,
            end_distance: height.field("endDistance")?.number()?,
            falloff: height.field("falloff")?.number()?,
            density: height.field("density")?.number()?,
        },
    })
}

fn read_player(reader: &SaveReader<'_>) -> Result<Q2RereleasePlayerState, SaveFormatError> {
    let n = |key: &str| reader.field(key).and_then(|f| f.number());
    let b = |key: &str| reader.field(key).and_then(|f| f.boolean());
    let marker_field = reader.field("helpMarkerUntil")?;
    let help_marker_until = if marker_field.raw().is_none() {
        0.0
    } else {
        marker_field.finite()?
    };
    Ok(Q2RereleasePlayerState {
        spawned: b("spawned")?,
        game_help1_changed: n("gameHelp1Changed")?,
        game_help2_changed: n("gameHelp2Changed")?,
        help_changed: n("helpChanged")?,
        help_time: n("helpTime")?,
        seat: reader.field("seat")?.integer(0)?,
        social_id: reader.field("socialId")?.string()?,
        auto_switch: reader.field("autoSwitch")?.choice_i64(&[0, 1, 2, 3])?,
        auto_shield: n("autoShield")?,
        dogtag: reader.field("dogtag")?.string()?,
        slime_debounce: n("slimeDebounce")?,
        wind_sound_time: n("windSoundTime")?,
        animation_time: n("animationTime")?,
        flash_time: n("flashTime")?,
        flashes: n("flashes")?,
        last_damage_until: n("lastDamageUntil")?,
        last_firing_until: n("lastFiringUntil")?,
        lives: n("lives")?,
        invisibility_until: reader.field("invisibilityUntil")?.finite()?,
        invisibility_fade_until: reader.field("invisibilityFadeUntil")?.finite()?,
        coop_respawn_state: reader.field("coopRespawnState")?.choice(&[
            "none",
            "in-combat",
            "bad-area",
            "blocked",
            "waiting",
            "no-lives",
        ])?,
        flashlight: b("flashlight")?,
        fog: read_q2_fog_state(&reader.field("fog")?)?,
        wanted_fog: read_q2_fog_state(&reader.field("wantedFog")?)?,
        fog_transition: n("fogTransition")?,
        bob_skip: b("bobSkip")?,
        impact_delta: n("impactDelta")?,
        on_ladder: b("onLadder")?,
        grapple_released_until: n("grappleReleasedUntil")?,
        grapple_attached: b("grappleAttached")?,
        awaiting_respawn: b("awaitingRespawn")?,
        respawn_timeout: n("respawnTimeout")?,
        pending_landmark: reader.field("pendingLandmark")?.nullable(|value| {
            Ok(Q2PendingLandmark {
                name: value.field("name")?.string()?,
                relative_origin: read_vector(&value.field("relativeOrigin")?)?,
                relative_velocity: read_vector(&value.field("relativeVelocity")?)?,
                relative_view_angles: read_vector(&value.field("relativeViewAngles")?)?,
            })
        })?,
        slow_view_angles: read_vector(&reader.field("slowViewAngles")?)?,
        quake_time: n("quakeTime")?,
        help_location: read_vector(&reader.field("helpLocation")?)?,
        help_image: reader.field("helpImage")?.string()?,
        help_points: reader
            .field("helpPoints")?
            .list(|value| read_vector(&value))?,
        help_index: n("helpIndex")?,
        help_draw_time: n("helpDrawTime")?,
        help_marker_until,
    })
}

/// Read the rerelease players checkpoint.
pub fn read_q2_rerelease_players_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<Q2RereleasePlayersCheckpoint, SaveFormatError> {
    let options = reader.field("options")?;
    let b = |key: &str| options.field(key).and_then(|f| f.boolean());
    Ok(Q2RereleasePlayersCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        options: Q2RereleaseOptions {
            coop_squad_respawn: b("coopSquadRespawn")?,
            coop_instanced_items: b("coopInstancedItems")?,
            coop_lives: b("coopLives")?,
            coop_num_lives: options.field("coopNumLives")?.number()?,
            deathmatch_force_respawn: b("deathmatchForceRespawn")?,
            deathmatch_no_fall_damage: b("deathmatchNoFallDamage")?,
            deathmatch_allow_exit: b("deathmatchAllowExit")?,
            deathmatch_spawn_farthest: b("deathmatchSpawnFarthest")?,
            deathmatch_force_respawn_time: options.field("deathmatchForceRespawnTime")?.number()?,
            coop_player_collision: b("coopPlayerCollision")?,
            auto_save_minimum_time: options.field("autoSaveMinimumTime")?.number()?,
        },
        coop_restart_time: reader.field("coopRestartTime")?.number()?,
        intermission_flags: reader.field("intermissionFlags")?.number()?,
        intermission_fade_until: reader
            .field("intermissionFadeUntil")?
            .nullable(|v| v.number())?,
        intermission_camera: reader
            .field("intermissionCamera")?
            .nullable(|value| {
                Ok(Q2IntermissionCamera {
                    origin: read_vector(&value.field("origin")?)?,
                    angles: read_vector(&value.field("angles")?)?,
                })
            })?,
        intermission_camera_set: reader.field("intermissionCameraSet")?.boolean()?,
        deadly_kill_box: reader.field("deadlyKillBox")?.boolean()?,
        players: reader.field("players")?.list(|value| {
            Ok((
                read_saved_actor(&value.field("actor")?)?,
                read_player(&value.field("state")?)?,
            ))
        })?,
        squad_spawns: reader.field("squadSpawns")?.list(|value| {
            Ok(Q2SquadSpawn {
                actor: read_saved_actor(&value.field("actor")?)?,
                origin: read_vector(&value.field("origin")?)?,
                angles: read_vector(&value.field("angles")?)?,
            })
        })?,
    })
}

/// Read the Q64 checkpoint.
pub fn read_q2_rerelease_q64_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<Q2Q64Checkpoint, SaveFormatError> {
    Ok(Q2Q64Checkpoint {
        eyes: reader.field("eyes")?.list(|value| {
            let state = value.field("state")?;
            Ok(Q2Q64Eye {
                actor: read_saved_actor(&value.field("actor")?)?,
                neutral_angles: read_vector(&state.field("neutralAngles")?)?,
                eye_position: read_vector(&state.field("eyePosition")?)?,
                vision_cone: state.field("visionCone")?.number()?,
            })
        })?,
        cameras: reader.field("cameras")?.list(|value| {
            let state = value.field("state")?;
            Ok(Q2Q64Camera {
                actor: read_saved_actor(&value.field("actor")?)?,
                remaining: state.field("remaining")?.number()?,
                distance: state.field("distance")?.number()?,
                speed: state.field("speed")?.number()?,
                angles: read_vector(&state.field("angles")?)?,
            })
        })?,
        dummies: reader.field("dummies")?.list(|value| {
            let state = value.field("state")?;
            Ok(Q2Q64Dummy {
                actor: read_saved_actor(&value.field("actor")?)?,
                fade_remaining: state.field("fadeRemaining")?.number()?,
                fade_duration: state.field("fadeDuration")?.number()?,
                fading: state.field("fading")?.boolean()?,
            })
        })?,
    })
}

/// Read the rerelease module checkpoint.
pub fn read_q2_rerelease_module_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<Q2RereleaseModuleCheckpoint, SaveFormatError> {
    let sky = reader.field("sky")?;
    let campaign = reader.field("campaign")?;
    let mission = campaign.field("mission")?;
    let goals = reader.field("goals")?;
    Ok(Q2RereleaseModuleCheckpoint {
        version: reader.field("version")?.literal_i64(1)?,
        world_fog: read_q2_fog_state(&reader.field("worldFog")?)?,
        story: reader.field("story")?.string()?,
        sky: Q2SkyState {
            name: sky.field("name")?.string()?,
            rotation: sky.field("rotation")?.number()?,
            auto_rotate: sky.field("autoRotate")?.boolean()?,
            axis: read_vector(&sky.field("axis")?)?,
        },
        poi: reader.field("poi")?.nullable(|value| {
            Ok(Q2PoiState {
                actor: read_saved_actor(&value.field("actor")?)?,
                origin: read_vector(&value.field("origin")?)?,
                image: value.field("image")?.string()?,
                dynamic: value.field("dynamic")?.nullable(|v| read_saved_actor(&v))?,
            })
        })?,
        poi_stage: reader.field("poiStage")?.number()?,
        last_auto_save: reader.field("lastAutoSave")?.number()?,
        goals: goals.field("goals")?.nullable(|v| v.string())?,
        goal_number: goals.field("goalNumber")?.number()?,
        campaign: Q2CampaignState {
            mission: Q2MissionState {
                primary: mission.field("primary")?.string()?,
                secondary: mission.field("secondary")?.string()?,
                primary_changes: mission.field("primaryChanges")?.number()?,
                secondary_changes: mission.field("secondaryChanges")?.number()?,
            },
            cross_unit_flags: campaign.field("crossUnitFlags")?.number()?,
            visited_maps: campaign.field("visitedMaps")?.list(|v| v.string())?,
            levels: campaign.field("levels")?.list(|value| {
                Ok(Q2CampaignLevel {
                    map: value.field("map")?.string()?,
                    name: value.field("name")?.string()?,
                    visit_order: value.field("visitOrder")?.number()?,
                    total_secrets: value.field("totalSecrets")?.number()?,
                    found_secrets: value.field("foundSecrets")?.number()?,
                    total_monsters: value.field("totalMonsters")?.number()?,
                    killed_monsters: value.field("killedMonsters")?.number()?,
                    time: value.field("time")?.number()?,
                })
            })?,
        },
        q64: read_q2_rerelease_q64_checkpoint(&reader.field("q64")?)?,
        lights: reader.field("lights")?.list(|value| {
            Ok((
                read_saved_actor(&value.field("actor")?)?,
                value.field("active")?.boolean()?,
            ))
        })?,
        health_bars: reader.field("healthBars")?.list(|value| {
            value.nullable(|bar| {
                Ok(Q2HealthBar {
                    controller: read_saved_actor(&bar.field("controller")?)?,
                    target: read_saved_actor(&bar.field("target")?)?,
                    dead_until: bar.field("deadUntil")?.nullable(|time| time.number())?,
                })
            })
        })?,
        health_targets: reader.field("healthTargets")?.list(|value| {
            Ok((
                read_saved_actor(&value.field("controller")?)?,
                read_saved_actor(&value.field("target")?)?,
            ))
        })?,
        picked_up_by: reader.field("pickedUpBy")?.list(|value| {
            Ok(Q2PickedUp {
                actor: read_saved_actor(&value.field("actor")?)?,
                slots: value.field("slots")?.list(|slot| slot.integer(0))?,
            })
        })?,
        trigger_sound_times: reader.field("triggerSoundTimes")?.list(|value| {
            Ok((
                read_saved_actor(&value.field("actor")?)?,
                value.field("time")?.number()?,
            ))
        })?,
    })
}

fn actor(actor: &SavedActorId) -> Value {
    serde_json::json!({"slot": actor.slot, "generation": actor.generation})
}

fn actor_option(saved: &Option<SavedActorId>) -> Value {
    match saved {
        Some(saved) => actor(saved),
        None => Value::Null,
    }
}

fn vec3(v: &(f64, f64, f64)) -> Value {
    serde_json::json!({"x": v.0, "y": v.1, "z": v.2})
}

fn fog_value(pair: &Q2FogPair) -> Value {
    serde_json::json!({
        "fog": serde_json::json!({
            "density": pair.fog.density,
            "color": vec3(&pair.fog.color),
            "skyFactor": pair.fog.sky_factor,
        }),
        "heightFog": serde_json::json!({
            "startColor": vec3(&pair.height_fog.start_color),
            "startDistance": pair.height_fog.start_distance,
            "endColor": vec3(&pair.height_fog.end_color),
            "endDistance": pair.height_fog.end_distance,
            "falloff": pair.height_fog.falloff,
            "density": pair.height_fog.density,
        }),
    })
}

fn player_value(state: &Q2RereleasePlayerState) -> Value {
    serde_json::json!({
        "spawned": state.spawned,
        "gameHelp1Changed": state.game_help1_changed,
        "gameHelp2Changed": state.game_help2_changed,
        "helpChanged": state.help_changed,
        "helpTime": state.help_time,
        "seat": state.seat,
        "socialId": state.social_id,
        "autoSwitch": state.auto_switch,
        "autoShield": state.auto_shield,
        "dogtag": state.dogtag,
        "slimeDebounce": state.slime_debounce,
        "windSoundTime": state.wind_sound_time,
        "animationTime": state.animation_time,
        "flashTime": state.flash_time,
        "flashes": state.flashes,
        "lastDamageUntil": state.last_damage_until,
        "lastFiringUntil": state.last_firing_until,
        "lives": state.lives,
        "invisibilityUntil": state.invisibility_until,
        "invisibilityFadeUntil": state.invisibility_fade_until,
        "coopRespawnState": state.coop_respawn_state,
        "flashlight": state.flashlight,
        "fog": fog_value(&state.fog),
        "wantedFog": fog_value(&state.wanted_fog),
        "fogTransition": state.fog_transition,
        "bobSkip": state.bob_skip,
        "impactDelta": state.impact_delta,
        "onLadder": state.on_ladder,
        "grappleReleasedUntil": state.grapple_released_until,
        "grappleAttached": state.grapple_attached,
        "awaitingRespawn": state.awaiting_respawn,
        "respawnTimeout": state.respawn_timeout,
        "pendingLandmark": match &state.pending_landmark {
            Some(landmark) => serde_json::json!({
                "name": landmark.name,
                "relativeOrigin": vec3(&landmark.relative_origin),
                "relativeVelocity": vec3(&landmark.relative_velocity),
                "relativeViewAngles": vec3(&landmark.relative_view_angles),
            }),
            None => Value::Null,
        },
        "slowViewAngles": vec3(&state.slow_view_angles),
        "quakeTime": state.quake_time,
        "helpLocation": vec3(&state.help_location),
        "helpImage": state.help_image,
        "helpPoints": state.help_points.iter().map(vec3).collect::<Vec<_>>(),
        "helpIndex": state.help_index,
        "helpDrawTime": state.help_draw_time,
        "helpMarkerUntil": state.help_marker_until,
    })
}

fn q2_rerelease_players_value(checkpoint: &Q2RereleasePlayersCheckpoint) -> Value {
    serde_json::json!({
        "version": checkpoint.version,
        "options": serde_json::json!({
            "coopSquadRespawn": checkpoint.options.coop_squad_respawn,
            "coopInstancedItems": checkpoint.options.coop_instanced_items,
            "coopLives": checkpoint.options.coop_lives,
            "coopNumLives": checkpoint.options.coop_num_lives,
            "deathmatchForceRespawn": checkpoint.options.deathmatch_force_respawn,
            "deathmatchNoFallDamage": checkpoint.options.deathmatch_no_fall_damage,
            "deathmatchAllowExit": checkpoint.options.deathmatch_allow_exit,
            "deathmatchSpawnFarthest": checkpoint.options.deathmatch_spawn_farthest,
            "deathmatchForceRespawnTime": checkpoint.options.deathmatch_force_respawn_time,
            "coopPlayerCollision": checkpoint.options.coop_player_collision,
            "autoSaveMinimumTime": checkpoint.options.auto_save_minimum_time,
        }),
        "coopRestartTime": checkpoint.coop_restart_time,
        "intermissionFlags": checkpoint.intermission_flags,
        "intermissionFadeUntil": checkpoint.intermission_fade_until,
        "intermissionCamera": match &checkpoint.intermission_camera {
            Some(camera) => serde_json::json!({
                "origin": vec3(&camera.origin),
                "angles": vec3(&camera.angles),
            }),
            None => Value::Null,
        },
        "intermissionCameraSet": checkpoint.intermission_camera_set,
        "deadlyKillBox": checkpoint.deadly_kill_box,
        "players": checkpoint.players.iter().map(|(saved, state)| serde_json::json!({
            "actor": actor(saved),
            "state": player_value(state),
        })).collect::<Vec<_>>(),
        "squadSpawns": checkpoint.squad_spawns.iter().map(|spawn| serde_json::json!({
            "actor": actor(&spawn.actor),
            "origin": vec3(&spawn.origin),
            "angles": vec3(&spawn.angles),
        })).collect::<Vec<_>>(),
    })
}

/// Encode the rerelease players checkpoint.
pub fn encode_q2_rerelease_players_checkpoint(
    checkpoint: &Q2RereleasePlayersCheckpoint,
) -> Result<Vec<u8>, SaveFormatError> {
    encode_checkpoint_value(&q2_rerelease_players_value(checkpoint))
}

/// Decode the rerelease players checkpoint.
pub fn decode_q2_rerelease_players_checkpoint(
    bytes: &[u8],
) -> Result<Q2RereleasePlayersCheckpoint, SaveFormatError> {
    let value = decode_checkpoint_value(bytes)?;
    read_q2_rerelease_players_checkpoint(&SaveReader::with_path(&value, "q2-rerelease-players"))
}

fn q64_value(q64: &Q2Q64Checkpoint) -> Value {
    serde_json::json!({
        "eyes": q64.eyes.iter().map(|eye| serde_json::json!({
            "actor": actor(&eye.actor),
            "state": serde_json::json!({
                "neutralAngles": vec3(&eye.neutral_angles),
                "eyePosition": vec3(&eye.eye_position),
                "visionCone": eye.vision_cone,
            }),
        })).collect::<Vec<_>>(),
        "cameras": q64.cameras.iter().map(|camera| serde_json::json!({
            "actor": actor(&camera.actor),
            "state": serde_json::json!({
                "remaining": camera.remaining,
                "distance": camera.distance,
                "speed": camera.speed,
                "angles": vec3(&camera.angles),
            }),
        })).collect::<Vec<_>>(),
        "dummies": q64.dummies.iter().map(|dummy| serde_json::json!({
            "actor": actor(&dummy.actor),
            "state": serde_json::json!({
                "fadeRemaining": dummy.fade_remaining,
                "fadeDuration": dummy.fade_duration,
                "fading": dummy.fading,
            }),
        })).collect::<Vec<_>>(),
    })
}

fn q2_rerelease_module_value(checkpoint: &Q2RereleaseModuleCheckpoint) -> Value {
    serde_json::json!({
        "version": checkpoint.version,
        "worldFog": fog_value(&checkpoint.world_fog),
        "story": checkpoint.story,
        "sky": serde_json::json!({
            "name": checkpoint.sky.name,
            "rotation": checkpoint.sky.rotation,
            "autoRotate": checkpoint.sky.auto_rotate,
            "axis": vec3(&checkpoint.sky.axis),
        }),
        "poi": match &checkpoint.poi {
            Some(poi) => serde_json::json!({
                "actor": actor(&poi.actor),
                "origin": vec3(&poi.origin),
                "image": poi.image,
                "dynamic": actor_option(&poi.dynamic),
            }),
            None => Value::Null,
        },
        "poiStage": checkpoint.poi_stage,
        "lastAutoSave": checkpoint.last_auto_save,
        "goals": serde_json::json!({
            "goals": checkpoint.goals,
            "goalNumber": checkpoint.goal_number,
        }),
        "campaign": serde_json::json!({
            "mission": serde_json::json!({
                "primary": checkpoint.campaign.mission.primary,
                "secondary": checkpoint.campaign.mission.secondary,
                "primaryChanges": checkpoint.campaign.mission.primary_changes,
                "secondaryChanges": checkpoint.campaign.mission.secondary_changes,
            }),
            "crossUnitFlags": checkpoint.campaign.cross_unit_flags,
            "visitedMaps": checkpoint.campaign.visited_maps,
            "levels": checkpoint.campaign.levels.iter().map(|level| serde_json::json!({
                "map": level.map,
                "name": level.name,
                "visitOrder": level.visit_order,
                "totalSecrets": level.total_secrets,
                "foundSecrets": level.found_secrets,
                "totalMonsters": level.total_monsters,
                "killedMonsters": level.killed_monsters,
                "time": level.time,
            })).collect::<Vec<_>>(),
        }),
        "q64": q64_value(&checkpoint.q64),
        "lights": checkpoint.lights.iter().map(|(saved, active)| serde_json::json!({
            "actor": actor(saved),
            "active": active,
        })).collect::<Vec<_>>(),
        "healthBars": checkpoint.health_bars.iter().map(|bar| match bar {
            Some(bar) => serde_json::json!({
                "controller": actor(&bar.controller),
                "target": actor(&bar.target),
                "deadUntil": bar.dead_until,
            }),
            None => Value::Null,
        }).collect::<Vec<_>>(),
        "healthTargets": checkpoint.health_targets.iter().map(|(controller, target)| serde_json::json!({
            "controller": actor(controller),
            "target": actor(target),
        })).collect::<Vec<_>>(),
        "pickedUpBy": checkpoint.picked_up_by.iter().map(|entry| serde_json::json!({
            "actor": actor(&entry.actor),
            "slots": entry.slots,
        })).collect::<Vec<_>>(),
        "triggerSoundTimes": checkpoint.trigger_sound_times.iter().map(|(saved, time)| serde_json::json!({
            "actor": actor(saved),
            "time": time,
        })).collect::<Vec<_>>(),
    })
}

/// Encode the rerelease module checkpoint.
pub fn encode_q2_rerelease_module_checkpoint(
    checkpoint: &Q2RereleaseModuleCheckpoint,
) -> Result<Vec<u8>, SaveFormatError> {
    encode_checkpoint_value(&q2_rerelease_module_value(checkpoint))
}

/// Decode the rerelease module checkpoint.
pub fn decode_q2_rerelease_module_checkpoint(
    bytes: &[u8],
) -> Result<Q2RereleaseModuleCheckpoint, SaveFormatError> {
    let value = decode_checkpoint_value(bytes)?;
    read_q2_rerelease_module_checkpoint(&SaveReader::with_path(&value, "q2-rerelease-module"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn actor(slot: i64) -> SavedActorId {
        SavedActorId {
            slot,
            generation: 0,
        }
    }

    fn fog_pair() -> Q2FogPair {
        Q2FogPair {
            fog: Q2FogState {
                density: 0.01,
                color: (0.5, 0.5, 0.5),
                sky_factor: 1.0,
            },
            height_fog: Q2HeightFogState {
                start_color: (0.0, 0.0, 0.0),
                start_distance: 100.0,
                end_color: (1.0, 1.0, 1.0),
                end_distance: 1000.0,
                falloff: 0.5,
                density: 0.02,
            },
        }
    }

    #[test]
    fn players_round_trip() {
        let checkpoint = Q2RereleasePlayersCheckpoint {
            version: 1,
            options: Q2RereleaseOptions {
                coop_squad_respawn: true,
                coop_instanced_items: false,
                coop_lives: false,
                coop_num_lives: 3.0,
                deathmatch_force_respawn: false,
                deathmatch_no_fall_damage: true,
                deathmatch_allow_exit: false,
                deathmatch_spawn_farthest: false,
                deathmatch_force_respawn_time: 0.0,
                coop_player_collision: true,
                auto_save_minimum_time: 60.0,
            },
            coop_restart_time: 0.0,
            intermission_flags: 0.0,
            intermission_fade_until: None,
            intermission_camera: None,
            intermission_camera_set: false,
            deadly_kill_box: false,
            players: vec![],
            squad_spawns: vec![],
        };
        let bytes = encode_q2_rerelease_players_checkpoint(&checkpoint).unwrap();
        let decoded = decode_q2_rerelease_players_checkpoint(&bytes).unwrap();
        assert_eq!(decoded, checkpoint);
        assert_eq!(decoded.options.coop_squad_respawn, true);
    }

    #[test]
    fn module_round_trip() {
        let checkpoint = Q2RereleaseModuleCheckpoint {
            version: 1,
            world_fog: fog_pair(),
            story: "intro".to_string(),
            sky: Q2SkyState {
                name: "sky".to_string(),
                rotation: 0.0,
                auto_rotate: false,
                axis: (0.0, 0.0, 1.0),
            },
            poi: None,
            poi_stage: 0.0,
            last_auto_save: 0.0,
            goals: None,
            goal_number: 0.0,
            campaign: Q2CampaignState {
                mission: Q2MissionState {
                    primary: "".to_string(),
                    secondary: "".to_string(),
                    primary_changes: 0.0,
                    secondary_changes: 0.0,
                },
                cross_unit_flags: 0.0,
                visited_maps: vec![],
                levels: vec![],
            },
            q64: Q2Q64Checkpoint {
                eyes: vec![],
                cameras: vec![],
                dummies: vec![],
            },
            lights: vec![(actor(1), true)],
            health_bars: vec![None],
            health_targets: vec![],
            picked_up_by: vec![Q2PickedUp {
                actor: actor(2),
                slots: vec![0],
            }],
            trigger_sound_times: vec![],
        };
        let bytes = encode_q2_rerelease_module_checkpoint(&checkpoint).unwrap();
        let decoded = decode_q2_rerelease_module_checkpoint(&bytes).unwrap();
        assert_eq!(decoded, checkpoint);
        assert_eq!(decoded.lights[0].1, true);
    }

    #[test]
    fn player_marker_defaults() {
        let mut state = json!({
            "spawned": true, "gameHelp1Changed": 0.0, "gameHelp2Changed": 0.0,
            "helpChanged": 0.0, "helpTime": 0.0, "seat": 0, "socialId": "", "autoSwitch": 0,
            "autoShield": 0.0, "dogtag": "", "slimeDebounce": 0.0, "windSoundTime": 0.0,
            "animationTime": 0.0, "flashTime": 0.0, "flashes": 0.0, "lastDamageUntil": 0.0,
            "lastFiringUntil": 0.0, "lives": 0.0, "invisibilityUntil": 0.0,
            "invisibilityFadeUntil": 0.0, "coopRespawnState": "none", "flashlight": false,
            "fog": {"fog": {"density": 0.0, "color": {"x": 0.0, "y": 0.0, "z": 0.0}, "skyFactor": 0.0}, "heightFog": {"startColor": {"x": 0.0, "y": 0.0, "z": 0.0}, "startDistance": 0.0, "endColor": {"x": 0.0, "y": 0.0, "z": 0.0}, "endDistance": 0.0, "falloff": 0.0, "density": 0.0}},
            "wantedFog": {"fog": {"density": 0.0, "color": {"x": 0.0, "y": 0.0, "z": 0.0}, "skyFactor": 0.0}, "heightFog": {"startColor": {"x": 0.0, "y": 0.0, "z": 0.0}, "startDistance": 0.0, "endColor": {"x": 0.0, "y": 0.0, "z": 0.0}, "endDistance": 0.0, "falloff": 0.0, "density": 0.0}},
            "fogTransition": 0.0, "bobSkip": false, "impactDelta": 0.0, "onLadder": false,
            "grappleReleasedUntil": 0.0, "grappleAttached": false, "awaitingRespawn": false,
            "respawnTimeout": 0.0, "pendingLandmark": null,
            "slowViewAngles": {"x": 0.0, "y": 0.0, "z": 0.0}, "quakeTime": 0.0,
            "helpLocation": {"x": 0.0, "y": 0.0, "z": 0.0}, "helpImage": "",
            "helpPoints": [], "helpIndex": 0.0, "helpDrawTime": 0.0,
        });
        let parsed = read_player(&SaveReader::with_path(&state, "state")).unwrap();
        assert_eq!(parsed.help_marker_until, 0.0);
        state["helpMarkerUntil"] = json!(7.0);
        let parsed = read_player(&SaveReader::with_path(&state, "state")).unwrap();
        assert_eq!(parsed.help_marker_until, 7.0);
    }
}

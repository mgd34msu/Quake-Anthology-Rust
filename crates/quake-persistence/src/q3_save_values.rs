// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 save value decoders.
//! Port of `read*Values`/`readVector` from
//! `src/content/q3/base/game/save-values.ts` (the capture/restore
//! halves live in `quake-content::game_state`; this file needs the
//! `SaveReader`, which content cannot depend on).

use quake_contracts::math::Vec3;
use quake_content::game_state::{
    ClientValues, EntityValues, LevelValues, NetworkValues, PersistantValues, PlayerValues,
    SessionValues, TeamValues,
};

use crate::save_value::{SaveFormatError, SaveReader};

fn num(reader: &SaveReader<'_>, name: &str) -> Result<i32, SaveFormatError> {
    Ok(reader.field(name)?.number()? as i32)
}

fn boolean(reader: &SaveReader<'_>, name: &str) -> Result<bool, SaveFormatError> {
    reader.field(name)?.boolean()
}

fn text_or_null(reader: &SaveReader<'_>, name: &str) -> Result<Option<String>, SaveFormatError> {
    reader.field(name)?.nullable(|value| value.string())
}

/// `readVector`.
pub fn read_vector(reader: &SaveReader<'_>) -> Result<Vec3, SaveFormatError> {
    Ok(Vec3 {
        x: reader.field("x")?.number()? as f32,
        y: reader.field("y")?.number()? as f32,
        z: reader.field("z")?.number()? as f32,
    })
}

/// `readEntityValues`.
pub fn read_entity_values(reader: &SaveReader<'_>) -> Result<EntityValues, SaveFormatError> {
    Ok(EntityValues {
        spawnflags: num(reader, "spawnflags")?,
        never_free: boolean(reader, "neverFree")?,
        flags: num(reader, "flags")?,
        model: text_or_null(reader, "model")?,
        model2: text_or_null(reader, "model2")?,
        freetime: num(reader, "freetime")?,
        event_time: num(reader, "eventTime")?,
        free_after_event: boolean(reader, "freeAfterEvent")?,
        unlink_after_event: boolean(reader, "unlinkAfterEvent")?,
        physics_object: boolean(reader, "physicsObject")?,
        physics_bounce: num(reader, "physicsBounce")?,
        clipmask: num(reader, "clipmask")?,
        mover_state: num(reader, "moverState")?,
        sound_pos1: num(reader, "soundPos1")?,
        sound1to2: num(reader, "sound1to2")?,
        sound2to1: num(reader, "sound2to1")?,
        sound_pos2: num(reader, "soundPos2")?,
        sound_loop: num(reader, "soundLoop")?,
        pos1: read_vector(&reader.field("pos1")?)?,
        pos2: read_vector(&reader.field("pos2")?)?,
        message: text_or_null(reader, "message")?,
        timestamp: num(reader, "timestamp")?,
        angle: num(reader, "angle")?,
        target: text_or_null(reader, "target")?,
        targetname: text_or_null(reader, "targetname")?,
        team: text_or_null(reader, "team")?,
        target_shader_name: text_or_null(reader, "targetShaderName")?,
        target_shader_new_name: text_or_null(reader, "targetShaderNewName")?,
        speed: num(reader, "speed")?,
        movedir: read_vector(&reader.field("movedir")?)?,
        pain_debounce_time: num(reader, "painDebounceTime")?,
        fly_sound_debounce_time: num(reader, "flySoundDebounceTime")?,
        last_move_time: num(reader, "lastMoveTime")?,
        damage: num(reader, "damage")?,
        splash_damage: num(reader, "splashDamage")?,
        splash_radius: num(reader, "splashRadius")?,
        method_of_death: num(reader, "methodOfDeath")?,
        splash_method_of_death: num(reader, "splashMethodOfDeath")?,
        count: num(reader, "count")?,
        kamikaze_time: num(reader, "kamikazeTime")?,
        kamikaze_shock_time: num(reader, "kamikazeShockTime")?,
        watertype: num(reader, "watertype")?,
        waterlevel: num(reader, "waterlevel")?,
        noise_index: num(reader, "noiseIndex")?,
        wait: num(reader, "wait")?,
        random: num(reader, "random")?,
    })
}

/// `readClientValues`.
pub fn read_client_values(reader: &SaveReader<'_>) -> Result<ClientValues, SaveFormatError> {
    Ok(ClientValues {
        ready_to_exit: boolean(reader, "readyToExit")?,
        noclip: boolean(reader, "noclip")?,
        last_cmd_time: num(reader, "lastCmdTime")?,
        buttons: num(reader, "buttons")?,
        old_buttons: num(reader, "oldButtons")?,
        latched_buttons: num(reader, "latchedButtons")?,
        old_origin: read_vector(&reader.field("oldOrigin")?)?,
        damage_armor: num(reader, "damageArmor")?,
        damage_blood: num(reader, "damageBlood")?,
        damage_knockback: num(reader, "damageKnockback")?,
        damage_from: read_vector(&reader.field("damageFrom")?)?,
        damage_from_world: boolean(reader, "damageFromWorld")?,
        accurate_count: num(reader, "accurateCount")?,
        accuracy_shots: num(reader, "accuracyShots")?,
        accuracy_hits: num(reader, "accuracyHits")?,
        last_killed_client: num(reader, "lastKilledClient")?,
        last_hurt_client: num(reader, "lastHurtClient")?,
        last_hurt_mod: num(reader, "lastHurtMod")?,
        respawn_time: num(reader, "respawnTime")?,
        inactivity_time: num(reader, "inactivityTime")?,
        inactivity_warning: boolean(reader, "inactivityWarning")?,
        reward_time: num(reader, "rewardTime")?,
        air_out_time: num(reader, "airOutTime")?,
        last_kill_time: num(reader, "lastKillTime")?,
        fire_held: boolean(reader, "fireHeld")?,
        switch_team_time: num(reader, "switchTeamTime")?,
        time_residual: num(reader, "timeResidual")?,
        portal_id: num(reader, "portalID")?,
        invulnerability_time: num(reader, "invulnerabilityTime")?,
    })
}

/// `readPlayerValues`.
pub fn read_player_values(reader: &SaveReader<'_>) -> Result<PlayerValues, SaveFormatError> {
    Ok(PlayerValues {
        command_time: num(reader, "commandTime")?,
        pm_type: num(reader, "pmType")?,
        bob_cycle: num(reader, "bobCycle")?,
        pm_flags: num(reader, "pmFlags")?,
        pm_time: num(reader, "pmTime")?,
        weapon_time: num(reader, "weaponTime")?,
        gravity: num(reader, "gravity")?,
        speed: num(reader, "speed")?,
        delta_angles: read_vector(&reader.field("deltaAngles")?)?,
        ground_entity_num: num(reader, "groundEntityNum")?,
        legs_timer: num(reader, "legsTimer")?,
        legs_anim: num(reader, "legsAnim")?,
        torso_timer: num(reader, "torsoTimer")?,
        torso_anim: num(reader, "torsoAnim")?,
        movement_dir: num(reader, "movementDir")?,
        grapple_point: read_vector(&reader.field("grapplePoint")?)?,
        e_flags: num(reader, "eFlags")?,
        event_sequence: num(reader, "eventSequence")?,
        external_event: num(reader, "externalEvent")?,
        external_event_parm: num(reader, "externalEventParm")?,
        external_event_time: num(reader, "externalEventTime")?,
        client_num: num(reader, "clientNum")?,
        weapon: num(reader, "weapon")?,
        weapon_state: num(reader, "weaponState")?,
        viewangles: read_vector(&reader.field("viewangles")?)?,
        viewheight: num(reader, "viewheight")?,
        damage_event: num(reader, "damageEvent")?,
        damage_yaw: num(reader, "damageYaw")?,
        damage_pitch: num(reader, "damagePitch")?,
        damage_count: num(reader, "damageCount")?,
        generic1: num(reader, "generic1")?,
        loop_sound: num(reader, "loopSound")?,
        jumppad_ent: num(reader, "jumppadEnt")?,
        ping: num(reader, "ping")?,
        pmove_framecount: num(reader, "pmoveFramecount")?,
        jumppad_frame: num(reader, "jumppadFrame")?,
        entity_event_sequence: num(reader, "entityEventSequence")?,
    })
}

/// `readPersistantValues`.
pub fn read_persistant_values(reader: &SaveReader<'_>) -> Result<PersistantValues, SaveFormatError> {
    Ok(PersistantValues {
        connected: num(reader, "connected")?,
        local_client: boolean(reader, "localClient")?,
        initial_spawn: boolean(reader, "initialSpawn")?,
        predict_item_pickup: boolean(reader, "predictItemPickup")?,
        pmove_fixed: boolean(reader, "pmoveFixed")?,
        netname: reader.field("netname")?.string()?,
        max_health: num(reader, "maxHealth")?,
        enter_time: num(reader, "enterTime")?,
        vote_count: num(reader, "voteCount")?,
        team_vote_count: num(reader, "teamVoteCount")?,
        team_info: boolean(reader, "teamInfo")?,
    })
}

/// `readTeamValues`.
pub fn read_team_values(reader: &SaveReader<'_>) -> Result<TeamValues, SaveFormatError> {
    Ok(TeamValues {
        state: num(reader, "state")?,
        location: num(reader, "location")?,
        captures: num(reader, "captures")?,
        base_defense: num(reader, "baseDefense")?,
        carrier_defense: num(reader, "carrierDefense")?,
        flag_recovery: num(reader, "flagRecovery")?,
        frag_carrier: num(reader, "fragCarrier")?,
        assists: num(reader, "assists")?,
        last_hurt_carrier: num(reader, "lastHurtCarrier")?,
        last_returned_flag: num(reader, "lastReturnedFlag")?,
        flag_since: num(reader, "flagSince")?,
        last_fragged_carrier: num(reader, "lastFraggedCarrier")?,
    })
}

/// `readSessionValues`.
pub fn read_session_values(reader: &SaveReader<'_>) -> Result<SessionValues, SaveFormatError> {
    Ok(SessionValues {
        session_team: num(reader, "sessionTeam")?,
        spectator_time: num(reader, "spectatorTime")?,
        spectator_state: num(reader, "spectatorState")?,
        spectator_client: num(reader, "spectatorClient")?,
        wins: num(reader, "wins")?,
        losses: num(reader, "losses")?,
        team_leader: num(reader, "teamLeader")?,
    })
}

/// `readNetworkValues` (trajectories are saved elsewhere).
pub fn read_network_values(reader: &SaveReader<'_>) -> Result<NetworkValues, SaveFormatError> {
    Ok(NetworkValues {
        number: num(reader, "number")?,
        e_type: num(reader, "eType")?,
        e_flags: num(reader, "eFlags")?,
        time: num(reader, "time")?,
        time2: num(reader, "time2")?,
        origin: read_vector(&reader.field("origin")?)?,
        origin2: read_vector(&reader.field("origin2")?)?,
        angles: read_vector(&reader.field("angles")?)?,
        angles2: read_vector(&reader.field("angles2")?)?,
        other_entity_num: num(reader, "otherEntityNum")?,
        other_entity_num2: num(reader, "otherEntityNum2")?,
        ground_entity_num: num(reader, "groundEntityNum")?,
        constant_light: num(reader, "constantLight")?,
        loop_sound: num(reader, "loopSound")?,
        modelindex: num(reader, "modelindex")?,
        modelindex2: num(reader, "modelindex2")?,
        client_num: num(reader, "clientNum")?,
        frame: num(reader, "frame")?,
        solid: num(reader, "solid")?,
        event: num(reader, "event")?,
        event_parm: num(reader, "eventParm")?,
        powerups: num(reader, "powerups")?,
        weapon: num(reader, "weapon")?,
        legs_anim: num(reader, "legsAnim")?,
        torso_anim: num(reader, "torsoAnim")?,
        generic1: num(reader, "generic1")?,
    })
}

/// `readLevelValues`.
pub fn read_level_values(reader: &SaveReader<'_>) -> Result<LevelValues, SaveFormatError> {
    Ok(LevelValues {
        time: num(reader, "time")?,
        start_time: num(reader, "startTime")?,
        warmup_time: num(reader, "warmupTime")?,
        warmup_modification_count: num(reader, "warmupModificationCount")?,
        restarted: boolean(reader, "restarted")?,
        num_connected_clients: num(reader, "numConnectedClients")?,
        num_non_spectator_clients: num(reader, "numNonSpectatorClients")?,
        num_playing_clients: num(reader, "numPlayingClients")?,
        num_voting_clients: num(reader, "numVotingClients")?,
        follow1: num(reader, "follow1")?,
        follow2: num(reader, "follow2")?,
        intermission_time: num(reader, "intermissionTime")?,
        intermission_queued: num(reader, "intermissionQueued")?,
        intermission_origin: read_vector(&reader.field("intermissionOrigin")?)?,
        intermission_angle: read_vector(&reader.field("intermissionAngle")?)?,
        changemap: text_or_null(reader, "changemap")?,
        ready_to_exit: boolean(reader, "readyToExit")?,
        exit_time: num(reader, "exitTime")?,
        frame_num: num(reader, "frameNum")?,
        previous_time: num(reader, "previousTime")?,
        new_session: boolean(reader, "newSession")?,
        fry_sound: num(reader, "frySound")?,
    })
}

#[cfg(test)]
mod q3_save_values_tests {
    use super::*;
    use serde_json::{json, Value};

    fn entity_json() -> Value {
        let text = r#"{"spawnflags":3,"neverFree":false,"flags":0,"model":"models/x.md3","model2":null,"freetime":0,"eventTime":0,"freeAfterEvent":false,"unlinkAfterEvent":false,"physicsObject":false,"physicsBounce":0,"clipmask":1,"moverState":1,"soundPos1":0,"sound1to2":0,"sound2to1":0,"soundPos2":0,"soundLoop":0,"pos1":{"x":1.0,"y":2.0,"z":3.0},"pos2":{"x":0.0,"y":0.0,"z":0.0},"message":null,"timestamp":0,"angle":0,"target":null,"targetname":null,"team":null,"targetShaderName":null,"targetShaderNewName":null,"speed":0,"movedir":{"x":0.0,"y":0.0,"z":0.0},"painDebounceTime":0,"flySoundDebounceTime":0,"lastMoveTime":0,"damage":0,"splashDamage":0,"splashRadius":0,"methodOfDeath":0,"splashMethodOfDeath":0,"count":0,"kamikazeTime":0,"kamikazeShockTime":0,"watertype":0,"waterlevel":0,"noiseIndex":0,"wait":0,"random":0}"#;
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn reads_entity_and_vector() {
        let value = entity_json();
        let decoded = read_entity_values(&SaveReader::with_path(&value, "values")).unwrap();
        assert_eq!(decoded.spawnflags, 3);
        assert_eq!(decoded.mover_state, 1);
        assert_eq!(decoded.model.as_deref(), Some("models/x.md3"));
        assert_eq!(decoded.model2, None);
        assert_eq!(decoded.pos1, Vec3 { x: 1.0, y: 2.0, z: 3.0 });
    }

    #[test]
    fn rejects_missing_fields() {
        let value = json!({});
        assert!(read_entity_values(&SaveReader::with_path(&value, "values")).is_err());
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 weapons checkpoint.
//! Port of `src/persistence/q2-weapons.ts` (`readQ2WeaponInput`,
//! `readQ2WeaponState`, `readQ2WeaponsCheckpoint` and the encode/decode
//! trio). Version 2 also carried per-actor noise records and the two
//! global sound entities, which nothing reads; they are ignored.

use serde_json::Value;

use crate::q1_foundation::read_saved_actor;
use crate::save_image::SavedActorId;
use crate::save_profiles::read_vector;
use crate::save_value::{decode_checkpoint_value, encode_checkpoint_value, SaveFormatError, SaveReader};

/// One weapon input.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2WeaponInput {
    pub attack: bool,
    pub latched_attack: bool,
    pub holster: bool,
    pub angles: (f64, f64, f64),
    pub ducked: bool,
    pub spectator: bool,
    pub notarget: bool,
    pub hand: String,
    pub animate_player: bool,
    pub quad_until: f64,
    pub double_until: f64,
    pub quad_fire_until: f64,
    pub haste: bool,
    pub no_stack_double: bool,
    pub instant_switch: bool,
    pub quick_switch: bool,
    pub infinite_ammo: bool,
    pub players_collide: bool,
    pub gravity: f64,
    pub weapon_thunk: bool,
}

/// Hand reservation kind.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2HandReservation {
    pub kind: String,
}

/// One weapon state.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2WeaponState {
    pub primary_handoff: String,
    pub hand_reservation: Q2HandReservation,
    pub source_firing: bool,
    pub weapon: Option<String>,
    pub last_weapon: Option<String>,
    pub pending: Option<String>,
    pub phase: String,
    pub frame: f64,
    pub think_time: f64,
    pub fire_finished: f64,
    pub fire_buffered: bool,
    pub latched_attack: bool,
    pub machinegun_shots: f64,
    pub empty_sound_time: f64,
    pub grenade_time: f64,
    pub grenade_finished: f64,
    pub grenade_blew_up: bool,
    pub kick_origin: (f64, f64, f64),
    pub kick_angles: (f64, f64, f64),
    pub kick_time: f64,
    pub kick_until: f64,
    pub kick_duration: f64,
    pub loop_sound: String,
    pub view_model: Option<String>,
    pub view_skin: f64,
    pub last_firing_time: f64,
    pub gun_rate: f64,
}

/// The q2-weapons checkpoint (format version 3).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2WeaponsCheckpoint {
    pub format_version: i64,
    pub silencer_charges: Vec<(SavedActorId, i64)>,
    pub source_rules: String,
    pub registered: Vec<String>,
    pub fallback_order: Option<Vec<String>>,
    pub states: Vec<(SavedActorId, Q2WeaponState)>,
    pub inputs: Vec<(SavedActorId, Q2WeaponInput)>,
    pub blaster_causes: Vec<(SavedActorId, i64)>,
}

/// Read a weapon input.
pub fn read_q2_weapon_input(reader: &SaveReader<'_>) -> Result<Q2WeaponInput, SaveFormatError> {
    let n = |key: &str| reader.field(key).and_then(|f| f.number());
    let b = |key: &str| reader.field(key).and_then(|f| f.boolean());
    Ok(Q2WeaponInput {
        attack: b("attack")?,
        latched_attack: b("latchedAttack")?,
        holster: b("holster")?,
        angles: read_vector(&reader.field("angles")?)?,
        ducked: b("ducked")?,
        spectator: b("spectator")?,
        notarget: b("notarget")?,
        hand: reader.field("hand")?.choice(&["right", "left", "center"])?,
        animate_player: b("animatePlayer")?,
        quad_until: n("quadUntil")?,
        double_until: n("doubleUntil")?,
        quad_fire_until: n("quadFireUntil")?,
        haste: b("haste")?,
        no_stack_double: b("noStackDouble")?,
        instant_switch: b("instantSwitch")?,
        quick_switch: b("quickSwitch")?,
        infinite_ammo: b("infiniteAmmo")?,
        players_collide: b("playersCollide")?,
        gravity: n("gravity")?,
        weapon_thunk: b("weaponThunk")?,
    })
}

fn hand_reservation(
    reader: &SaveReader<'_>,
    weapon: &Option<String>,
    phase: &str,
) -> Result<Q2HandReservation, SaveFormatError> {
    if reader.raw().is_none() {
        if weapon.as_deref() == Some("grenades") && phase == "firing" {
            return reader.fail("legacy active hand grenade has no ammunition reservation");
        }
        return Ok(Q2HandReservation {
            kind: "none".to_string(),
        });
    }
    let kind = reader.field("kind")?.choice(&["none", "finite", "infinite"])?;
    if kind != "none" && (weapon.as_deref() != Some("grenades") || phase != "firing") {
        return reader.fail("hand reservation requires a firing hand grenade weapon");
    }
    Ok(Q2HandReservation { kind })
}

/// Read a weapon state.
pub fn read_q2_weapon_state(reader: &SaveReader<'_>) -> Result<Q2WeaponState, SaveFormatError> {
    let n = |key: &str| reader.field(key).and_then(|f| f.number());
    let b = |key: &str| reader.field(key).and_then(|f| f.boolean());
    let name = |key: &str| reader.field(key).and_then(|f| f.nullable(|v| v.string()));
    let weapon = name("weapon")?;
    let phase = reader
        .field("phase")?
        .choice(&["activating", "ready", "firing", "dropping"])?;
    let handoff_field = reader.field("primaryHandoff")?;
    let primary_handoff = if handoff_field.raw().is_none() {
        "active".to_string()
    } else {
        handoff_field.choice(&["active", "holstering", "holstered"])?
    };
    let kick_field = reader.field("kickTime")?;
    let kick_until = n("kickUntil")?;
    let kick_duration = n("kickDuration")?;
    let kick_time = if kick_field.raw().is_none() {
        kick_until - kick_duration
    } else {
        n("kickTime")?
    };
    Ok(Q2WeaponState {
        primary_handoff,
        hand_reservation: hand_reservation(&reader.field("handReservation")?, &weapon, &phase)?,
        source_firing: b("sourceFiring")?,
        weapon,
        last_weapon: name("lastWeapon")?,
        pending: name("pending")?,
        phase,
        frame: n("frame")?,
        think_time: n("thinkTime")?,
        fire_finished: n("fireFinished")?,
        fire_buffered: b("fireBuffered")?,
        latched_attack: b("latchedAttack")?,
        machinegun_shots: n("machinegunShots")?,
        empty_sound_time: n("emptySoundTime")?,
        grenade_time: n("grenadeTime")?,
        grenade_finished: n("grenadeFinished")?,
        grenade_blew_up: b("grenadeBlewUp")?,
        kick_origin: read_vector(&reader.field("kickOrigin")?)?,
        kick_angles: read_vector(&reader.field("kickAngles")?)?,
        kick_time,
        kick_until,
        kick_duration,
        loop_sound: reader.field("loopSound")?.string()?,
        view_model: name("viewModel")?,
        view_skin: n("viewSkin")?,
        last_firing_time: n("lastFiringTime")?,
        gun_rate: n("gunRate")?,
    })
}

/// Read the q2-weapons checkpoint.
pub fn read_q2_weapons_checkpoint(
    reader: &SaveReader<'_>,
) -> Result<Q2WeaponsCheckpoint, SaveFormatError> {
    let version = reader.field("formatVersion")?.integer(i64::MIN)?;
    if version != 2 && version != 3 {
        return reader.fail("unsupported Q2 weapon checkpoint format");
    }
    Ok(Q2WeaponsCheckpoint {
        format_version: 3,
        silencer_charges: reader
            .field("silencerCharges")?
            .list(|value| {
                Ok((
                    read_saved_actor(&value.field("actor")?)?,
                    value.field("charges")?.integer(i64::MIN)?,
                ))
            })?,
        source_rules: reader
            .field("sourceRules")?
            .choice(&["base", "ctf", "lmctf"])?,
        registered: reader.field("registered")?.list(|v| v.string())?,
        fallback_order: reader
            .field("fallbackOrder")?
            .nullable(|v| v.list(|name| name.string()))?,
        states: reader.field("states")?.list(|value| {
            Ok((
                read_saved_actor(&value.field("actor")?)?,
                read_q2_weapon_state(&value.field("state")?)?,
            ))
        })?,
        inputs: reader.field("inputs")?.list(|value| {
            Ok((
                read_saved_actor(&value.field("actor")?)?,
                read_q2_weapon_input(&value.field("input")?)?,
            ))
        })?,
        blaster_causes: reader
            .field("blasterCauses")?
            .list(|value| {
                Ok((
                    read_saved_actor(&value.field("actor")?)?,
                    value.field("meansOfDeath")?.integer(i64::MIN)?,
                ))
            })?,
    })
}

/// Encode a q2-weapons checkpoint.
pub fn encode_q2_weapons_checkpoint(
    checkpoint: &Q2WeaponsCheckpoint,
) -> Result<Vec<u8>, SaveFormatError> {
    encode_checkpoint_value(&q2_weapons_value(checkpoint))
}

/// Decode a q2-weapons checkpoint.
pub fn decode_q2_weapons_checkpoint(bytes: &[u8]) -> Result<Q2WeaponsCheckpoint, SaveFormatError> {
    let value = decode_checkpoint_value(bytes)?;
    read_q2_weapons_checkpoint(&SaveReader::with_path(&value, "q2-weapons"))
}

fn q2_weapons_value(checkpoint: &Q2WeaponsCheckpoint) -> Value {
    use serde_json::json;
    fn actor(actor: &SavedActorId) -> Value {
        json!({"slot": actor.slot, "generation": actor.generation})
    }
    fn vec3(v: &(f64, f64, f64)) -> Value {
        json!({"x": v.0, "y": v.1, "z": v.2})
    }
    fn state_value(state: &Q2WeaponState) -> Value {
        json!({
            "primaryHandoff": state.primary_handoff,
            "handReservation": json!({"kind": state.hand_reservation.kind}),
            "sourceFiring": state.source_firing,
            "weapon": state.weapon,
            "lastWeapon": state.last_weapon,
            "pending": state.pending,
            "phase": state.phase,
            "frame": state.frame,
            "thinkTime": state.think_time,
            "fireFinished": state.fire_finished,
            "fireBuffered": state.fire_buffered,
            "latchedAttack": state.latched_attack,
            "machinegunShots": state.machinegun_shots,
            "emptySoundTime": state.empty_sound_time,
            "grenadeTime": state.grenade_time,
            "grenadeFinished": state.grenade_finished,
            "grenadeBlewUp": state.grenade_blew_up,
            "kickOrigin": vec3(&state.kick_origin),
            "kickAngles": vec3(&state.kick_angles),
            "kickTime": state.kick_time,
            "kickUntil": state.kick_until,
            "kickDuration": state.kick_duration,
            "loopSound": state.loop_sound,
            "viewModel": state.view_model,
            "viewSkin": state.view_skin,
            "lastFiringTime": state.last_firing_time,
            "gunRate": state.gun_rate,
        })
    }
    json!({
        "formatVersion": 3,
        "silencerCharges": checkpoint.silencer_charges.iter().map(|(saved, charges)| json!({
            "actor": actor(saved), "charges": charges,
        })).collect::<Vec<_>>(),
        "sourceRules": checkpoint.source_rules,
        "registered": checkpoint.registered,
        "fallbackOrder": checkpoint.fallback_order,
        "states": checkpoint.states.iter().map(|(saved, state)| json!({
            "actor": actor(saved), "state": state_value(state),
        })).collect::<Vec<_>>(),
        "inputs": checkpoint.inputs.iter().map(|(saved, input)| json!({
            "actor": actor(saved),
            "input": json!({
                "attack": input.attack,
                "latchedAttack": input.latched_attack,
                "holster": input.holster,
                "angles": vec3(&input.angles),
                "ducked": input.ducked,
                "spectator": input.spectator,
                "notarget": input.notarget,
                "hand": input.hand,
                "animatePlayer": input.animate_player,
                "quadUntil": input.quad_until,
                "doubleUntil": input.double_until,
                "quadFireUntil": input.quad_fire_until,
                "haste": input.haste,
                "noStackDouble": input.no_stack_double,
                "instantSwitch": input.instant_switch,
                "quickSwitch": input.quick_switch,
                "infiniteAmmo": input.infinite_ammo,
                "playersCollide": input.players_collide,
                "gravity": input.gravity,
                "weaponThunk": input.weapon_thunk,
            }),
        })).collect::<Vec<_>>(),
        "blasterCauses": checkpoint.blaster_causes.iter().map(|(saved, means)| json!({
            "actor": actor(saved), "meansOfDeath": means,
        })).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(slot: i64) -> SavedActorId {
        SavedActorId {
            slot,
            generation: 0,
        }
    }

    fn state() -> Q2WeaponState {
        Q2WeaponState {
            primary_handoff: "active".to_string(),
            hand_reservation: Q2HandReservation {
                kind: "none".to_string(),
            },
            source_firing: false,
            weapon: Some("blaster".to_string()),
            last_weapon: None,
            pending: None,
            phase: "ready".to_string(),
            frame: 0.0,
            think_time: 0.0,
            fire_finished: 0.0,
            fire_buffered: false,
            latched_attack: false,
            machinegun_shots: 0.0,
            empty_sound_time: 0.0,
            grenade_time: 0.0,
            grenade_finished: 0.0,
            grenade_blew_up: false,
            kick_origin: (0.0, 0.0, 0.0),
            kick_angles: (0.0, 0.0, 0.0),
            kick_time: 5.0,
            kick_until: 8.0,
            kick_duration: 3.0,
            loop_sound: String::new(),
            view_model: None,
            view_skin: 0.0,
            last_firing_time: 0.0,
            gun_rate: 0.1,
        }
    }

    fn input() -> Q2WeaponInput {
        Q2WeaponInput {
            attack: false,
            latched_attack: false,
            holster: false,
            angles: (0.0, 90.0, 0.0),
            ducked: false,
            spectator: false,
            notarget: false,
            hand: "right".to_string(),
            animate_player: true,
            quad_until: 0.0,
            double_until: 0.0,
            quad_fire_until: 0.0,
            haste: false,
            no_stack_double: false,
            instant_switch: false,
            quick_switch: false,
            infinite_ammo: false,
            players_collide: false,
            gravity: 800.0,
            weapon_thunk: false,
        }
    }

    fn sample() -> Q2WeaponsCheckpoint {
        Q2WeaponsCheckpoint {
            format_version: 3,
            silencer_charges: vec![(actor(1), 2)],
            source_rules: "base".to_string(),
            registered: vec!["blaster".to_string()],
            fallback_order: None,
            states: vec![(actor(1), state())],
            inputs: vec![(actor(1), input())],
            blaster_causes: vec![(actor(1), 5)],
        }
    }

    #[test]
    fn round_trips() {
        let checkpoint = sample();
        let bytes = encode_q2_weapons_checkpoint(&checkpoint).unwrap();
        let decoded = decode_q2_weapons_checkpoint(&bytes).unwrap();
        assert_eq!(decoded, checkpoint);
    }

    #[test]
    fn kick_time_legacy_and_reservation() {
        let mut value = q2_weapons_value(&sample());
        value["states"][0]["state"].as_object_mut().unwrap().remove("kickTime");
        let parsed = read_q2_weapons_checkpoint(&SaveReader::with_path(&value, "q2-weapons")).unwrap();
        assert_eq!(parsed.states[0].1.kick_time, 5.0);
        let mut bad = q2_weapons_value(&sample());
        bad["formatVersion"] = serde_json::json!(1);
        assert!(read_q2_weapons_checkpoint(&SaveReader::with_path(&bad, "q2-weapons")).is_err());
        let mut grenade = q2_weapons_value(&sample());
        grenade["states"][0]["state"]["weapon"] = serde_json::json!("grenades");
        grenade["states"][0]["state"]["phase"] = serde_json::json!("firing");
        grenade["states"][0]["state"].as_object_mut().unwrap().remove("handReservation");
        assert!(read_q2_weapons_checkpoint(&SaveReader::with_path(&grenade, "q2-weapons")).is_err());
    }
}

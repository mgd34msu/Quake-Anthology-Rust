// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 entity/command/player adapters.
//! Pure core of `src/network/q2/adapters.ts`: `fromQ2Entity`,
//! `toQ2Entity`, `toQ2RereleaseEntity`, `fromQ2Command`,
//! `toQ2Command`, `toQ2RereleaseCommand`, `fromQ2Player`,
//! `toQ2Player`, `toQ2RereleasePlayer`.

use crate::kex_usercmd::{angle2short, short2angle};
use crate::q2_vanilla::{Q2EntityState, Q2PlayerState, Q2_MAX_STATS_STORAGE};

/// Interactive entity state (classic).
#[derive(Clone, Debug, PartialEq)]
pub struct ContractQ2Entity {
    pub number: usize,
    pub origin: [f32; 3],
    pub angles: [f32; 3],
    pub old_origin: [f32; 3],
    pub model_indexes: [i32; 4],
    pub frame: i32,
    pub skin: i32,
    pub effects: i32,
    pub render_effects: i32,
    pub solid: i32,
    pub sound: u8,
    pub event: u8,
}

/// Interactive entity state (rerelease): 64-bit effects plus
/// alpha/scale/etc.
#[derive(Clone, Debug, PartialEq)]
pub struct ContractQ2RereleaseEntity {
    pub classic: ContractQ2Entity,
    pub effects_u64: u64,
    pub alpha: f32,
    pub scale: f32,
    pub instance_bits: u32,
    pub loop_volume: i32,
    pub loop_attenuation: i32,
    pub owner: i32,
    pub old_frame: i32,
}

/// `fromQ2Entity` (classic arm).
pub fn from_q2_entity(state: &ContractQ2Entity) -> Q2EntityState {
    Q2EntityState {
        number: state.number,
        origin: state.origin,
        angles: state.angles,
        old_origin: state.old_origin,
        modelindex: state.model_indexes[0] as u8,
        modelindex2: state.model_indexes[1] as u8,
        modelindex3: state.model_indexes[2] as u8,
        modelindex4: state.model_indexes[3] as u8,
        frame: state.frame,
        skinnum: state.skin,
        effects: state.effects,
        renderfx: state.render_effects,
        solid: state.solid as i16,
        sound: state.sound,
        event: state.event,
    }
}

/// `toQ2Entity`.
pub fn to_q2_entity(wire: &Q2EntityState) -> ContractQ2Entity {
    ContractQ2Entity {
        number: wire.number,
        origin: wire.origin,
        angles: wire.angles,
        old_origin: wire.old_origin,
        model_indexes: [
            wire.modelindex as i32,
            wire.modelindex2 as i32,
            wire.modelindex3 as i32,
            wire.modelindex4 as i32,
        ],
        frame: wire.frame,
        skin: wire.skinnum,
        effects: wire.effects,
        render_effects: wire.renderfx,
        solid: wire.solid as i32,
        sound: wire.sound,
        event: wire.event,
    }
}

/// `toQ2RereleaseEntity`.
pub fn to_q2_rerelease_entity(wire: &Q2EntityState) -> ContractQ2RereleaseEntity {
    ContractQ2RereleaseEntity {
        classic: to_q2_entity(wire),
        effects_u64: wire.effects as u32 as u64,
        alpha: 0.0,
        scale: 0.0,
        instance_bits: 0,
        loop_volume: 0,
        loop_attenuation: 0,
        owner: 0,
        old_frame: 0,
    }
}

/// Interactive command (classic).
#[derive(Clone, Debug, PartialEq)]
pub struct ContractQ2Command {
    pub milliseconds: u8,
    pub angle_shorts: [i16; 3],
    pub forward_move: f32,
    pub side_move: f32,
    pub up_move: f32,
    pub buttons: u8,
    pub impulse: i32,
    pub light_level: i32,
}

/// Interactive command (rerelease).
#[derive(Clone, Debug, PartialEq)]
pub struct ContractQ2RereleaseCommand {
    pub milliseconds: u8,
    pub angles: [f32; 3],
    pub forward_move: f32,
    pub side_move: f32,
    pub buttons: u8,
    pub server_frame: i32,
}

/// Interactive command: either flavor.
#[derive(Clone, Debug, PartialEq)]
pub enum ContractCommand {
    Classic(ContractQ2Command),
    Rerelease(ContractQ2RereleaseCommand),
}

// The command adapters target the generic `Usercmd` wire type.
use crate::kex_usercmd::Usercmd;

/// `fromQ2Command`.
pub fn from_q2_command(command: &ContractCommand) -> Usercmd {
    let mut wire = Usercmd::default();
    match command {
        ContractCommand::Classic(classic) => {
            wire.msec = classic.milliseconds;
            wire.forwardmove = classic.forward_move;
            wire.sidemove = classic.side_move;
            wire.buttons = classic.buttons;
            wire.angles = classic.angle_shorts;
            wire.upmove = classic.up_move;
            wire.impulse = classic.impulse;
            wire.lightlevel = classic.light_level;
        }
        ContractCommand::Rerelease(rerelease) => {
            wire.msec = rerelease.milliseconds;
            wire.forwardmove = rerelease.forward_move;
            wire.sidemove = rerelease.side_move;
            wire.buttons = rerelease.buttons;
            wire.angles = [
                angle2short(rerelease.angles[0]),
                angle2short(rerelease.angles[1]),
                angle2short(rerelease.angles[2]),
            ];
            wire.server_frame = rerelease.server_frame;
        }
    }
    wire
}

/// `toQ2Command`.
pub fn to_q2_command(wire: &Usercmd) -> ContractQ2Command {
    ContractQ2Command {
        milliseconds: wire.msec,
        angle_shorts: wire.angles,
        forward_move: wire.forwardmove,
        side_move: wire.sidemove,
        up_move: wire.upmove,
        buttons: wire.buttons,
        impulse: wire.impulse,
        light_level: wire.lightlevel,
    }
}

/// Semantic Q2 player view (shared by classic and rerelease).
#[derive(Clone, Debug, PartialEq)]
pub struct ContractQ2PlayerView {
    pub view_angles: [f32; 3],
    pub view_offset: [f32; 3],
    pub kick_angles: [f32; 3],
    pub gun_angles: [f32; 3],
    pub gun_offset: [f32; 3],
    pub gun_index: i32,
    pub gun_frame: i32,
    pub fov: i32,
    pub render_flags: i32,
    pub stats: Vec<i16>,
}

/// Semantic Q2 player state (classic movement arm).
#[derive(Clone, Debug, PartialEq)]
pub struct ContractQ2Player {
    pub view: ContractQ2PlayerView,
    pub movement_type: i32,
    pub origin_eighths: [i32; 3],
    pub velocity_eighths: [i32; 3],
    pub movement_flags: i32,
    pub time_eight_milliseconds: i32,
    pub gravity: i32,
    pub delta_angle_shorts: [i16; 3],
    pub blend: [f32; 4],
}

/// Semantic Q2 player state (rerelease movement arm).
#[derive(Clone, Debug, PartialEq)]
pub struct ContractQ2RereleasePlayer {
    pub view: ContractQ2PlayerView,
    pub movement_type: i32,
    pub origin: [f32; 3],
    pub velocity: [f32; 3],
    pub movement_flags: i32,
    pub time_milliseconds: i32,
    pub gravity: i32,
    pub delta_angles: [f32; 3],
    pub view_height: i32,
    pub gun_skin: i32,
    pub gun_rate: i32,
    pub screen_blend: [f32; 4],
    pub damage_blend: [f32; 4],
    pub team_id: i32,
}

fn view_of(state: &Q2PlayerState) -> ContractQ2PlayerView {
    ContractQ2PlayerView {
        view_angles: state.viewangles,
        view_offset: state.viewoffset,
        kick_angles: state.kick_angles,
        gun_angles: state.gunangles,
        gun_offset: state.gunoffset,
        gun_index: state.gunindex,
        gun_frame: state.gunframe,
        fov: state.fov,
        render_flags: state.rdflags,
        stats: state.stats.to_vec(),
    }
}

fn view_from(wire: &mut Q2PlayerState, view: &ContractQ2PlayerView) {
    wire.viewangles = view.view_angles;
    wire.viewoffset = view.view_offset;
    wire.kick_angles = view.kick_angles;
    wire.gunangles = view.gun_angles;
    wire.gunoffset = view.gun_offset;
    wire.gunindex = view.gun_index;
    wire.gunframe = view.gun_frame;
    wire.fov = view.fov;
    wire.rdflags = view.render_flags;
}

/// `fromQ2Player` (classic arm).
pub fn from_q2_player(state: &ContractQ2Player) -> Result<Q2PlayerState, String> {
    if state.view.stats.len() > Q2_MAX_STATS_STORAGE {
        return Err("Q2 wire has at most 64 player stats".to_string());
    }
    let mut wire = Q2PlayerState::default();
    view_from(&mut wire, &state.view);
    for (index, stat) in state.view.stats.iter().enumerate() {
        wire.stats[index] = *stat;
    }
    wire.pmove.pm_type = state.movement_type;
    wire.pmove.origin = state.origin_eighths;
    wire.pmove.velocity = state.velocity_eighths;
    wire.pmove.pm_flags = state.movement_flags;
    wire.pmove.pm_time = state.time_eight_milliseconds;
    wire.pmove.gravity = state.gravity;
    wire.pmove.delta_angles = state.delta_angle_shorts;
    wire.blend = state.blend;
    Ok(wire)
}

/// `toQ2Player`.
pub fn to_q2_player(wire: &Q2PlayerState) -> ContractQ2Player {
    let view = view_of(wire);
    let mut stats = view.stats.clone();
    stats.truncate(32);
    ContractQ2Player {
        view: ContractQ2PlayerView { stats, ..view },
        movement_type: wire.pmove.pm_type,
        origin_eighths: wire.pmove.origin,
        velocity_eighths: wire.pmove.velocity,
        movement_flags: wire.pmove.pm_flags,
        time_eight_milliseconds: wire.pmove.pm_time,
        gravity: wire.pmove.gravity,
        delta_angle_shorts: wire.pmove.delta_angles,
        blend: wire.blend,
    }
}

/// `fromQ2Player` rerelease arm spelled out (classic-then-rerelease).
pub fn from_q2_rerelease_player(state: &ContractQ2RereleasePlayer) -> Result<Q2PlayerState, String> {
    if state.view.stats.len() > Q2_MAX_STATS_STORAGE {
        return Err("Q2 wire has at most 64 player stats".to_string());
    }
    let mut wire = Q2PlayerState::default();
    view_from(&mut wire, &state.view);
    for (index, stat) in state.view.stats.iter().enumerate() {
        if index < wire.stats.len() {
            wire.stats[index] = *stat;
        }
    }
    wire.pmove.pm_type = state.movement_type;
    wire.pmove.pm_flags = state.movement_flags;
    wire.pmove.gravity = state.gravity;
    wire.pmove.delta_angles_f = state.delta_angles;
    wire.pmove.delta_angle_float = true;
    wire.pmove.origin_f = state.origin;
    wire.pmove.velocity_f = state.velocity;
    wire.pmove.pm_time = state.time_milliseconds;
    wire.pmove.viewheight = state.view_height;
    wire.pmove.delta_angles = [
        angle2short(state.delta_angles[0]),
        angle2short(state.delta_angles[1]),
        angle2short(state.delta_angles[2]),
    ];
    wire.blend = state.screen_blend;
    wire.damage_blend = state.damage_blend;
    wire.gunskin = state.gun_skin;
    wire.gunrate = state.gun_rate;
    wire.team_id = state.team_id;
    Ok(wire)
}

/// `toQ2RereleasePlayer`.
pub fn to_q2_rerelease_player(wire: &Q2PlayerState) -> ContractQ2RereleasePlayer {
    let delta_angles = if wire.pmove.delta_angle_float {
        wire.pmove.delta_angles_f
    } else {
        [
            short2angle(wire.pmove.delta_angles[0]),
            short2angle(wire.pmove.delta_angles[1]),
            short2angle(wire.pmove.delta_angles[2]),
        ]
    };
    ContractQ2RereleasePlayer {
        view: view_of(wire),
        movement_type: wire.pmove.pm_type,
        origin: wire.pmove.origin_f,
        velocity: wire.pmove.velocity_f,
        movement_flags: wire.pmove.pm_flags,
        time_milliseconds: wire.pmove.pm_time,
        gravity: wire.pmove.gravity,
        delta_angles,
        view_height: wire.pmove.viewheight,
        gun_skin: wire.gunskin,
        gun_rate: wire.gunrate,
        screen_blend: wire.blend,
        damage_blend: wire.damage_blend,
        team_id: wire.team_id,
    }
}

/// `toQ2RereleaseCommand`.
pub fn to_q2_rerelease_command(wire: &Usercmd, server_frame: i32) -> ContractQ2RereleaseCommand {
    ContractQ2RereleaseCommand {
        milliseconds: wire.msec,
        angles: [
            short2angle(wire.angles[0]),
            short2angle(wire.angles[1]),
            short2angle(wire.angles[2]),
        ],
        forward_move: wire.forwardmove,
        side_move: wire.sidemove,
        buttons: wire.buttons,
        server_frame,
    }
}

#[cfg(test)]
mod q2_adapters_tests {
    use super::*;

    fn entity() -> ContractQ2Entity {
        ContractQ2Entity {
            number: 7,
            origin: [1.0, 2.0, 3.0],
            angles: [90.0, 0.0, 180.0],
            old_origin: [0.5, 0.5, 0.5],
            model_indexes: [1, 2, 3, 4],
            frame: 42,
            skin: 5,
            effects: -1,
            render_effects: 8,
            solid: -1,
            sound: 9,
            event: 3,
        }
    }

    #[test]
    fn entity_roundtrip() {
        let contract = entity();
        let wire = from_q2_entity(&contract);
        assert_eq!((wire.number, wire.frame, wire.skinnum), (7, 42, 5));
        assert_eq!(wire.modelindex, 1);
        assert_eq!(wire.solid, -1);
        let back = to_q2_entity(&wire);
        assert_eq!(back, contract);
        let rerelease = to_q2_rerelease_entity(&wire);
        assert_eq!(rerelease.effects_u64, 0xffff_ffff);
        assert_eq!(rerelease.classic, contract);
    }

    #[test]
    fn command_roundtrip() {
        let classic = ContractQ2Command {
            milliseconds: 33,
            angle_shorts: [1000, -2000, 3000],
            forward_move: 127.0,
            side_move: -42.0,
            up_move: 0.0,
            buttons: 1,
            impulse: 9,
            light_level: 200,
        };
        let wire = from_q2_command(&ContractCommand::Classic(classic.clone()));
        assert_eq!(to_q2_command(&wire), classic);
        let rerelease = ContractQ2RereleaseCommand {
            milliseconds: 16,
            angles: [90.0, 135.0, 0.0],
            forward_move: 10.0,
            side_move: 20.0,
            buttons: 2,
            server_frame: 1234,
        };
        let wire = from_q2_command(&ContractCommand::Rerelease(rerelease.clone()));
        assert_eq!(to_q2_rerelease_command(&wire, 1234), rerelease);
        assert_eq!(wire.server_frame, 1234);
    }

    fn player_view() -> ContractQ2PlayerView {
        player_view_stats(32)
    }

    fn player_view_stats(count: usize) -> ContractQ2PlayerView {
        ContractQ2PlayerView {
            view_angles: [0.0, 90.0, 0.0],
            view_offset: [0.0, 0.0, 2.0],
            kick_angles: [0.0, 0.0, 0.0],
            gun_angles: [1.0, 2.0, 3.0],
            gun_offset: [4.0, 5.0, 6.0],
            gun_index: 2,
            gun_frame: 7,
            fov: 90,
            render_flags: 5,
            stats: (0..count).map(|index| index as i16).collect(),
        }
    }

    #[test]
    fn player_classic_roundtrip() {
        let classic = ContractQ2Player {
            view: player_view(),
            movement_type: 1,
            origin_eighths: [8, 16, 24],
            velocity_eighths: [1, 2, 3],
            movement_flags: 4,
            time_eight_milliseconds: 64,
            gravity: 800,
            delta_angle_shorts: [100, -200, 300],
            blend: [0.5, 0.25, 0.125, 1.0],
        };
        let wire = from_q2_player(&classic).unwrap();
        assert_eq!(wire.pmove.origin, [8, 16, 24]);
        assert_eq!(wire.blend, [0.5, 0.25, 0.125, 1.0]);
        let back = to_q2_player(&wire);
        assert_eq!(back, classic);
        // Stats above 64 are rejected; to_q2_player truncates to 32.
        let mut big = classic.clone();
        big.view.stats = vec![0; Q2_MAX_STATS_STORAGE + 1];
        assert!(from_q2_player(&big).is_err());
    }

    #[test]
    fn player_rerelease_roundtrip() {
        let rerelease = ContractQ2RereleasePlayer {
            view: player_view_stats(64),
            movement_type: 2,
            origin: [10.0, 20.0, 30.0],
            velocity: [1.0, 2.0, 3.0],
            movement_flags: 4,
            time_milliseconds: 1000,
            gravity: 800,
            delta_angles: [1.0, 2.0, 3.0],
            view_height: 22,
            gun_skin: 3,
            gun_rate: 4,
            screen_blend: [0.1, 0.2, 0.3, 1.0],
            damage_blend: [0.4, 0.5, 0.6, 0.7],
            team_id: 9,
        };
        let wire = from_q2_rerelease_player(&rerelease).unwrap();
        assert!(wire.pmove.delta_angle_float);
        assert_eq!(wire.pmove.origin_f, [10.0, 20.0, 30.0]);
        assert_eq!(wire.team_id, 9);
        let back = to_q2_rerelease_player(&wire);
        assert_eq!(back, rerelease);
        // Short-encoded wire angles decode through SHORT2ANGLE.
        let mut wire = wire;
        wire.pmove.delta_angle_float = false;
        wire.pmove.delta_angles = [16384, 0, 0];
        let decoded = to_q2_rerelease_player(&wire);
        assert_eq!(decoded.delta_angles[0], 90.0);
    }
}

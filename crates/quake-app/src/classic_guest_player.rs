// SPDX-License-Identifier: GPL-2.0-or-later
//! Classic guest player view.
//! Pure core of `classicGuestPlayerView` from
//! `src/app/bootstrap/simulation/classic-guest-player.ts`: API 3
//! exposes the same player state as a native client, independent of
//! private gclient fields.

/// 3D vector.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

use std::collections::HashMap;

use quake_contracts::math::{Vec3 as ContractsVec3, Vec4 as ContractsVec4};
use quake_contracts::protocol::{Q2PlayerState, Q2UserCommand};
use quake_contracts::session::{ActorCommand, CommandSource};
use quake_persistence::armor::{ArmorState, PoweredProtection, RegularArmor};
use quake_persistence::recipe::ProviderReference;
use quake_persistence::unified_frame_values::{AmmoEntry, PlayerUi};

/// Classic public player view (`PlayerView`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicPlayerView {
    pub origin: ContractsVec3,
    pub view_height: f32,
    pub angles: ContractsVec3,
    pub kick_angles: ContractsVec3,
    pub field_of_view: f32,
    pub blend: ContractsVec4,
}

/// Player view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerView {
    pub origin: Vec3,
    pub view_height: f64,
    pub angles: Vec3,
    pub kick_angles: Vec3,
    pub field_of_view: f64,
    pub blend: Vec3,
}

/// `classicGuestLocalCommand`: native ClientThink adds
/// pmove.delta_angles to the wire command; local input contains
/// absolute aim instead.
pub fn classic_guest_local_command(
    angle_shorts: &[i32; 3],
    delta_angle_shorts: &[i32; 3],
) -> [i32; 3] {
    [
        (angle_shorts[0] - delta_angle_shorts[0]) & 65535,
        (angle_shorts[1] - delta_angle_shorts[1]) & 65535,
        (angle_shorts[2] - delta_angle_shorts[2]) & 65535,
    ]
}

/// `classicGuestPlayerView`.
pub fn classic_guest_player_view(
    origin_eighths: (f64, f64, f64),
    view_offset: Vec3,
    view_angles: Vec3,
    kick_angles: Vec3,
    fov: f64,
    blend: Vec3,
) -> PlayerView {
    PlayerView {
        origin: Vec3 {
            x: origin_eighths.0 / 8.0 + view_offset.x,
            y: origin_eighths.1 / 8.0 + view_offset.y,
            z: origin_eighths.2 / 8.0,
        },
        view_height: view_offset.z,
        angles: view_angles,
        kick_angles,
        field_of_view: fov,
        blend,
    }
}

/// `classicGuestPlayerView` over the contract player record.
pub fn classic_guest_player_view_state(state: &Q2PlayerState) -> ClassicPlayerView {
    let origin = state.movement.origin_eighths;
    let offset = state.view_offset;
    ClassicPlayerView {
        origin: ContractsVec3 {
            x: origin[0] as f32 / 8.0 + offset.x,
            y: origin[1] as f32 / 8.0 + offset.y,
            z: origin[2] as f32 / 8.0,
        },
        view_height: offset.z,
        angles: state.view_angles,
        kick_angles: state.kick_angles,
        field_of_view: state.fov,
        blend: state.blend,
    }
}

/// `classicGuestPlayerUi`: only the selected weapon's ammo is public.
pub fn classic_guest_player_ui(
    state: &Q2PlayerState,
    configstrings: &HashMap<i64, String>,
    source: ProviderReference,
) -> PlayerUi {
    let model = if state.gun_index == 0 {
        None
    } else {
        configstrings.get(&(32 + state.gun_index as i64))
    };
    let weapon = model.and_then(|model| {
        quake_content::q2_weapon_definitions::Q2_BASE_WEAPONS
            .iter()
            .find(|definition| definition.view_model == model.as_str())
    });
    let stat = |index: usize| state.stats.get(index).copied().unwrap_or(0) as f64;
    let (health, armor, ammo) = (stat(1), stat(5), stat(3));
    let weapon_status = crate::weapon_status::q2_weapon_status(
        weapon,
        &|_| ammo,
        ProviderReference {
            provider: source.provider.clone(),
            content: source.content.clone(),
        },
    );
    PlayerUi {
        selected_arsenal: false,
        native_inventory: None,
        health,
        armor: ArmorState {
            regular: if armor == 0.0 {
                RegularArmor::None
            } else {
                RegularArmor::Q2 {
                    points: armor,
                    normal_protection: 0.0,
                    energy_protection: 0.0,
                    item: "q2:remote-armor".to_string(),
                }
            },
            powered: PoweredProtection::None,
        },
        active_weapon: weapon.map(|weapon| weapon.item.to_string()),
        ammo: match weapon {
            Some(weapon) if weapon.ammo.is_some() => Some(AmmoEntry {
                item: weapon.ammo.unwrap().to_string(),
                count: ammo,
            }),
            _ => None,
        },
        inventory: Vec::new(),
        arsenal_warning: "none".to_string(),
        powerups: Vec::new(),
        items: Vec::new(),
        weapon_status,
    }
}

/// `classicGuestLocalCommand`: remove native delta angles from local aim.
pub fn classic_guest_local_command_state(
    input: &ActorCommand,
    state: &Q2PlayerState,
) -> Result<Q2UserCommand, String> {
    if matches!(input.source, CommandSource::RemoteClient { .. }) {
        return Err(
            "Native remote commands must enter ClientThink through their wire endpoint".to_string(),
        );
    }
    let quake_contracts::protocol::UserCommand::Q2Classic(command) = &input.command else {
        return Err(
            "An API 3 native player requires classic Quake II movement commands".to_string(),
        );
    };
    Ok(Q2UserCommand {
        angle_shorts: classic_guest_local_command(
            &command.angle_shorts,
            &state.movement.delta_angle_shorts,
        ),
        ..command.clone()
    })
}

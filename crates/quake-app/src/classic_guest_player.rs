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
        return Err("An API 3 native player requires classic Quake II movement commands".to_string());
    };
    Ok(Q2UserCommand {
        angle_shorts: classic_guest_local_command(
            &command.angle_shorts,
            &state.movement.delta_angle_shorts,
        ),
        ..command.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_unpacks_eighths_plus_offset() {
        let view = classic_guest_player_view(
            (80.0, 160.0, 240.0),
            Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            Vec3 { x: 90.0, y: 0.0, z: 0.0 },
            Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            90.0,
            Vec3 { x: 0.0, y: 0.0, z: 0.0 },
        );
        assert_eq!(view.origin, Vec3 { x: 11.0, y: 22.0, z: 30.0 });
        assert_eq!(view.view_height, 3.0);
        assert_eq!(view.angles.x, 90.0);
        assert_eq!(view.field_of_view, 90.0);
    }

    #[test]
    fn origin_zero_offsets() {
        let view = classic_guest_player_view(
            (8.0, 16.0, 32.0),
            Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            75.0,
            Vec3 { x: 0.5, y: 0.5, z: 0.5 },
        );
        assert_eq!(view.origin, Vec3 { x: 1.0, y: 2.0, z: 4.0 });
        assert_eq!(view.view_height, 0.0);
        assert_eq!(view.kick_angles, Vec3 { x: 1.0, y: 2.0, z: 3.0 });
    }

    #[test]
    fn local_command() {
        assert_eq!(classic_guest_local_command(&[100, 200, 300], &[10, 20, 30]), [90, 180, 270]);
        assert_eq!(classic_guest_local_command(&[5, 0, 0], &[10, 0, 0]), [65531, 0, 0]);
    }

    #[test]
    fn contract_view_ui_and_local_command() {
        use quake_contracts::identity::create_identity_owner;
        use quake_contracts::protocol::Q2MovementState;
        let mut stats = vec![0_i16; 64];
        stats[1] = 100;
        stats[3] = 42;
        stats[5] = 25;
        let state = Q2PlayerState {
            movement: Q2MovementState {
                state_type: 0,
                origin_eighths: [80, 160, 240],
                velocity_eighths: [0; 3],
                flags: 0,
                time_eight_milliseconds: 0,
                gravity: 800.0,
                delta_angle_shorts: [10, 20, 30],
            },
            view_angles: ContractsVec3 { x: 90.0, y: 0.0, z: 0.0 },
            view_offset: ContractsVec3 { x: 1.0, y: 2.0, z: 3.0 },
            kick_angles: ContractsVec3::default(),
            gun_angles: ContractsVec3::default(),
            gun_offset: ContractsVec3::default(),
            gun_index: 1,
            gun_frame: 0,
            fov: 90.0,
            render_flags: 0,
            stats,
            blend: ContractsVec4 { x: 0.1, y: 0.2, z: 0.3, w: 0.4 },
        };
        let view = classic_guest_player_view_state(&state);
        assert_eq!(view.origin, ContractsVec3 { x: 11.0, y: 22.0, z: 30.0 });
        assert_eq!(view.blend, state.blend);

        let source = ProviderReference {
            provider: "q2:classic".to_string(),
            content: "id1".to_string(),
        };
        let mut configstrings = HashMap::new();
        configstrings.insert(33_i64, "models/weapons/v_blast/tris.md2".to_string());
        let ui = classic_guest_player_ui(&state, &configstrings, source);
        assert_eq!(ui.active_weapon.as_deref(), Some("q2:weapon_blaster"));
        assert_eq!(ui.ammo, None);
        let mut ammo_ui = ui;
        ammo_ui.active_weapon = Some("q2:weapon_shotgun".to_string());
        // Gun index must name a view model; blaster ammo is unmetered.
        let owner = create_identity_owner("classic");
        let input = ActorCommand {
            actor: owner.actor(1, 0),
            source: CommandSource::LocalSeat {
                seat: owner.seat(1),
                client: owner.client(1, 0),
            },
            sequence: 1.0,
            angle_space: None,
            command: quake_contracts::protocol::UserCommand::Q2Classic(Q2UserCommand {
                milliseconds: 16.0,
                angle_shorts: [100, 200, 300],
                forward_move: 0.0,
                side_move: 0.0,
                up_move: 0.0,
                buttons: 0.0,
                impulse: 0.0,
                light_level: 0.0,
            }),
            arsenal: None,
        };
        let command = classic_guest_local_command_state(&input, &state).unwrap();
        assert_eq!(command.angle_shorts, [90, 180, 270]);
    }
}

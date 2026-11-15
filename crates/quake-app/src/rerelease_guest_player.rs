// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease guest player presentation.
//! Port of `src/app/bootstrap/simulation/rerelease-guest-player.ts`:
//! player view, public UI, and local command conversion.

use std::collections::HashMap;

use quake_contracts::math::{Vec3, Vec4};
use quake_contracts::protocol::{Q2RereleasePlayerState, Q2RereleaseUserCommand, UserCommand};
use quake_contracts::session::{ActorCommand, CommandSource};
use quake_persistence::armor::{ArmorState, PoweredProtection, RegularArmor};
use quake_persistence::recipe::ProviderReference;
use quake_persistence::unified_frame_values::{AmmoEntry, PlayerUi};

/// Rerelease public player view (`PlayerView` plus `damageBlend`).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleasePlayerView {
    pub origin: Vec3,
    pub view_height: f64,
    pub angles: Vec3,
    pub kick_angles: Vec3,
    pub field_of_view: f64,
    pub blend: Vec4,
    pub damage_blend: Vec4,
}

fn f32(value: f64) -> f32 {
    value as f32
}

/// `rereleaseGuestPlayerView`: stance height remains in pmove, separately
/// from camera bob and damage kick.
pub fn rerelease_guest_player_view(state: &Q2RereleasePlayerState) -> RereleasePlayerView {
    let origin = state.movement.origin;
    let offset = state.view_offset;
    RereleasePlayerView {
        origin: Vec3 {
            x: f32(origin.x as f64 + offset.x as f64),
            y: f32(origin.y as f64 + offset.y as f64),
            z: f32(origin.z as f64 + offset.z as f64),
        },
        view_height: state.movement.view_height,
        angles: state.view_angles,
        kick_angles: state.kick_angles,
        field_of_view: state.fov as f64,
        blend: state.screen_blend,
        damage_blend: state.damage_blend,
    }
}

/// `rereleaseGuestPlayerUi`: weapon identity comes from the selected
/// provider and public gun-model configstring.
pub fn rerelease_guest_player_ui(
    state: &Q2RereleasePlayerState,
    configstrings: &HashMap<i64, String>,
    source: ProviderReference,
) -> PlayerUi {
    let model = if state.gun_index == 0 {
        None
    } else {
        configstrings.get(&(62 + state.gun_index as i64))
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

/// `rereleaseGuestLocalCommand`: native ClientThink adds float delta
/// angles; local input already contains absolute aim.
pub fn rerelease_guest_local_command(
    input: &ActorCommand,
    state: &Q2RereleasePlayerState,
) -> Result<Q2RereleaseUserCommand, String> {
    if matches!(input.source, CommandSource::RemoteClient { .. }) {
        return Err(
            "Native remote commands must enter ClientThink through their wire endpoint".to_string(),
        );
    }
    let UserCommand::Q2Rerelease(command) = &input.command else {
        return Err(
            "An API2023 native player requires rerelease Quake II movement commands".to_string(),
        );
    };
    let delta = state.movement.delta_angles;
    Ok(Q2RereleaseUserCommand {
        angles: Vec3 {
            x: f32(command.angles.x as f64 - delta.x as f64),
            y: f32(command.angles.y as f64 - delta.y as f64),
            z: f32(command.angles.z as f64 - delta.z as f64),
        },
        ..command.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::protocol::Q2RereleaseMovementState;

    fn player() -> Q2RereleasePlayerState {
        let mut stats = vec![0_i16; 64];
        stats[1] = 100;
        stats[3] = 42;
        stats[5] = 25;
        Q2RereleasePlayerState {
            movement: Q2RereleaseMovementState {
                state_type: 0,
                origin: Vec3 { x: 1.5, y: 2.5, z: 3.5 },
                velocity: Vec3::default(),
                flags: 0,
                time_milliseconds: 0,
                gravity: 800.0,
                delta_angles: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
                view_height: 26.0,
            },
            view_angles: Vec3 { x: 90.0, y: 0.0, z: 0.0 },
            view_offset: Vec3 { x: 0.5, y: 0.5, z: 0.5 },
            kick_angles: Vec3::default(),
            gun_angles: Vec3::default(),
            gun_offset: Vec3::default(),
            gun_index: 1,
            gun_skin: 0,
            gun_frame: 0,
            gun_rate: 0,
            screen_blend: Vec4 { x: 0.1, y: 0.2, z: 0.3, w: 0.4 },
            damage_blend: Vec4 { x: 1.0, y: 0.0, z: 0.0, w: 0.5 },
            fov: 90.0,
            render_flags: 0,
            stats,
            team_id: 0,
        }
    }

    #[test]
    fn view_and_ui() {
        let state = player();
        let view = rerelease_guest_player_view(&state);
        assert_eq!(view.origin, Vec3 { x: 2.0, y: 3.0, z: 4.0 });
        assert_eq!(view.view_height, 26.0);
        assert_eq!(view.damage_blend, state.damage_blend);
        let source = ProviderReference {
            provider: "q2:classic".to_string(),
            content: "id1".to_string(),
        };
        let mut configstrings = HashMap::new();
        configstrings.insert(63_i64, "models/weapons/v_blast/tris.md2".to_string());
        let ui = rerelease_guest_player_ui(&state, &configstrings, source);
        assert_eq!(ui.health, 100.0);
        assert_eq!(ui.active_weapon.as_deref(), Some("q2:weapon_blaster"));
        assert_eq!(ui.ammo, None);
    }

    #[test]
    fn local_command_removes_delta_angles() {
        let owner = create_identity_owner("rerelease");
        let state = player();
        let input = ActorCommand {
            actor: owner.actor(1, 0),
            source: CommandSource::LocalSeat {
                seat: owner.seat(1),
                client: owner.client(1, 0),
            },
            sequence: 1.0,
            angle_space: None,
            command: UserCommand::Q2Rerelease(Q2RereleaseUserCommand {
                milliseconds: 16.0,
                angles: Vec3 { x: 91.0, y: 42.0, z: 33.0 },
                forward_move: 200.0,
                side_move: -100.0,
                buttons: 1.0,
                server_frame: 0.0,
            }),
            arsenal: None,
        };
        let command = rerelease_guest_local_command(&input, &state).unwrap();
        assert_eq!(command.angles, Vec3 { x: 90.0, y: 40.0, z: 30.0 });
    }
}

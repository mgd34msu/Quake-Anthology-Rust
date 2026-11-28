// SPDX-License-Identifier: GPL-2.0-or-later
//! Native mod camera projection.
//! Port of `src/app/bootstrap/simulation/native-mod-camera.ts`:
//! API3/API2023 prediction flags select source or selected movement view.

use quake_contracts::math::{Vec3, Vec4};
use quake_contracts::protocol::{Q2PlayerState, Q2RereleasePlayerState};

use crate::{classic_guest_player, rerelease_guest_player};

/// Native command-view metadata.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModCameraMetadata {
    pub edition: &'static str,
    pub movement_origin: Vec3,
    pub render_flags: u8,
    pub position_prediction: bool,
    pub angular_prediction: bool,
    pub weapon_visible: bool,
}

/// Native mod camera view (`NativeModCameraView`).
#[derive(Clone, Debug, PartialEq)]
pub struct NativeModCameraView {
    pub origin: Vec3,
    pub angles: Vec3,
    pub view_height: f32,
    pub kick_angles: Vec3,
    pub field_of_view: f32,
    pub blend: Vec4,
    pub damage_blend: Option<Vec4>,
    pub native: NativeModCameraMetadata,
}

/// Resolved player view after optional movement/angle prediction.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedModCameraView {
    pub origin: Vec3,
    pub angles: Vec3,
    pub view_height: f32,
    pub kick_angles: Vec3,
    pub field_of_view: f32,
    pub blend: Vec4,
    pub damage_blend: Option<Vec4>,
}

/// Q2 classic or rerelease player record.
pub enum NativeCameraPlayerState<'a> {
    Classic(&'a Q2PlayerState),
    Rerelease(&'a Q2RereleasePlayerState),
}

/// `nativeModCamera`.
pub fn native_mod_camera(state: NativeCameraPlayerState) -> NativeModCameraView {
    match state {
        NativeCameraPlayerState::Classic(state) => {
            let view = classic_guest_player::classic_guest_player_view_state(state);
            let origin = state.movement.origin_eighths;
            let movement_origin = Vec3 {
                x: origin[0] as f32 / 8.0,
                y: origin[1] as f32 / 8.0,
                z: origin[2] as f32 / 8.0,
            };
            NativeModCameraView {
                origin: view.origin,
                angles: view.angles,
                view_height: view.view_height,
                kick_angles: view.kick_angles,
                field_of_view: view.field_of_view,
                blend: view.blend,
                damage_blend: None,
                native: NativeModCameraMetadata {
                    edition: "classic",
                    movement_origin,
                    render_flags: state.render_flags,
                    position_prediction: state.movement.state_type != 4
                        && (state.movement.flags & 64) == 0,
                    angular_prediction: state.movement.state_type < 2,
                    weapon_visible: state.gun_index != 0 && state.fov <= 90.0,
                },
            }
        }
        NativeCameraPlayerState::Rerelease(state) => {
            let view = rerelease_guest_player::rerelease_guest_player_view(state);
            let movement = &state.movement;
            NativeModCameraView {
                origin: view.origin,
                angles: view.angles,
                view_height: view.view_height as f32,
                kick_angles: view.kick_angles,
                field_of_view: view.field_of_view as f32,
                blend: view.blend,
                damage_blend: Some(view.damage_blend),
                native: NativeModCameraMetadata {
                    edition: "rerelease",
                    movement_origin: movement.origin,
                    render_flags: state.render_flags,
                    position_prediction: movement.state_type != 6 && (movement.flags & 64) == 0,
                    angular_prediction: movement.state_type < 4 && (movement.flags & 256) == 0,
                    weapon_visible: state.gun_index != 0,
                },
            }
        }
    }
}

/// `resolveNativeModCamera`.
pub fn resolve_native_mod_camera(
    view: &NativeModCameraView,
    origin: Option<Vec3>,
    angles: Vec3,
) -> ResolvedModCameraView {
    let source = &view.native;
    ResolvedModCameraView {
        origin: match (source.position_prediction, origin) {
            (true, Some(origin)) => Vec3 {
                x: origin.x + view.origin.x - source.movement_origin.x,
                y: origin.y + view.origin.y - source.movement_origin.y,
                z: origin.z + view.origin.z - source.movement_origin.z,
            },
            _ => view.origin,
        },
        angles: if source.angular_prediction {
            angles
        } else {
            view.angles
        },
        view_height: view.view_height,
        kick_angles: view.kick_angles,
        field_of_view: view.field_of_view,
        blend: view.blend,
        damage_blend: view.damage_blend,
    }
}

// NEEDS-LIB-REGISTRATION: pub mod app_q3client_view; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client view helpers.
//! Port of `src/app/bootstrap/q3-client/view.ts`
//! (`q3WeaponCamera`, `offsetQ3ViewEntity`, `offsetQ3ViewReference`):
//! weapon-camera projection scaling for wide split-screen seats
//! and first-person entity translation. Scale kernel lives in
//! [`crate::scores::q3_weapon_scale`]; this module applies it to
//! the live `SceneCamera` / `SceneEntity` shapes.

use quake_content::q3_ref_entity::RefEntity;
use quake_contracts::math::Vec3;
use quake_contracts::render::{SceneCamera, SceneClip};
use quake_contracts::scene::SceneEntity;

use crate::scores;

/// `q3WeaponCamera` in TS: keep the original weapon vertical framing
/// inside a wide split-screen seat. Portal clips and 4:3-or-narrower
/// viewports keep the source projection.
pub fn q3_weapon_camera(camera: &SceneCamera, split_screen: bool) -> SceneCamera {
    if camera.viewport.height == 0.0 {
        return camera.clone();
    }
    let aspect = camera.viewport.width / camera.viewport.height;
    let portal = matches!(camera.clip, SceneClip::Portal { .. });
    let scale = scores::q3_weapon_scale(split_screen, aspect, portal);
    if scale == 1.0 {
        return camera.clone();
    }
    let mut out = camera.clone();
    let s = scale as f32;
    out.projection[0] *= s;
    out.projection[5] *= s;
    out
}

fn add3(a: Vec3, b: Vec3) -> Vec3 {
    Vec3 {
        x: a.x + b.x,
        y: a.y + b.y,
        z: a.z + b.z,
    }
}

/// `offsetQ3ViewEntity` in TS: keep the original first-person mesh
/// attached to its translated camera. `None` delta is the identity.
pub fn offset_q3_view_entity(entity: &SceneEntity, delta: Option<Vec3>) -> SceneEntity {
    let Some(delta) = delta else {
        return entity.clone();
    };
    let mut out = entity.clone();
    out.transform.origin = add3(out.transform.origin, delta);
    out.previous_origin = add3(out.previous_origin, delta);
    out.lighting_origin = add3(out.lighting_origin, delta);
    out.shadow_plane = scores::shadow_plane_z(out.shadow_plane as f64, delta.z as f64) as i32;
    for part in &mut out.attachments {
        let inner = offset_q3_view_entity(&part.entity, Some(delta));
        *part.entity = inner;
    }
    out
}

/// `offsetQ3ViewReference` in TS: translate admitted ref entities.
/// Polys and portal surfaces are never offset; sprites move only the
/// origin; models carry the full lighting/shadow set; beams, rails
/// and lightning move origin + old origin.
pub fn offset_q3_view_reference(entity: &RefEntity, delta: Option<Vec3>) -> RefEntity {
    let Some(delta) = delta else {
        return entity.clone();
    };
    match entity {
        RefEntity::Poly(_) | RefEntity::Portal(_) => entity.clone(),
        RefEntity::Model(record) => {
            let mut next = record.clone();
            next.origin = add3(next.origin, delta);
            next.old_origin = add3(next.old_origin, delta);
            next.lighting_origin = add3(next.lighting_origin, delta);
            next.shadow_plane = scores::shadow_plane_z(next.shadow_plane, delta.z as f64);
            RefEntity::Model(next)
        }
        RefEntity::Sprite(record) => {
            let mut next = record.clone();
            next.origin = add3(next.origin, delta);
            RefEntity::Sprite(next)
        }
        RefEntity::Beam(record) => {
            let mut next = record.clone();
            next.origin = add3(next.origin, delta);
            next.old_origin = add3(next.old_origin, delta);
            RefEntity::Beam(next)
        }
        RefEntity::RailCore(record) => {
            let mut next = record.clone();
            next.origin = add3(next.origin, delta);
            next.old_origin = add3(next.old_origin, delta);
            RefEntity::RailCore(next)
        }
    }
}

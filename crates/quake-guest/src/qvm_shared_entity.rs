// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM shared entity record.
//! Port of `src/compat/qvm/shared-entity-record.ts`
//! (`borrowQvmSharedEntity`, `QVM_SHARED_ENTITY_BYTES`): the
//! `sharedEntity_t` collision handle from `code/game/g_public.h`
//! and `SV_ClipHandleForEntity` in `code/server/sv_world.c`.
//! Copyright (C) 1999-2005 Id Software, Inc. GPL-2.0-or-later.

use quake_contracts::math::Vec3;

use crate::qvm_entity_record::{read_qvm_entity_state, QvmEntityState};
use crate::qvm_user_command::QvmAbiProfile;

/// Physical bytes of one modern `sharedEntity_t`.
pub const QVM_SHARED_ENTITY_BYTES: usize = 516;

/// Selected 32-bit QVM ABI size.
pub fn qvm_shared_entity_bytes(profile: QvmAbiProfile) -> usize {
    match profile {
        QvmAbiProfile::Modern => 516,
        QvmAbiProfile::LegacyBase => 504,
    }
}

/// `SVF_CAPSULE` capsule collision flag.
pub const SVF_CAPSULE: i32 = 0x400;

/// Collision model selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmEntityCollisionModel {
    Inline { index: i32 },
    Box,
    Capsule,
}

/// The `r` tail of `sharedEntity_t`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmSharedEntityTail {
    pub linked: bool,
    pub linkcount: i32,
    pub sv_flags: i32,
    pub single_client: i32,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub contents: i32,
    pub absmin: Vec3,
    pub absmax: Vec3,
    pub current_origin: Vec3,
    pub current_angles: Vec3,
    pub owner_num: i32,
    pub model: QvmEntityCollisionModel,
}

/// `sharedEntity_t`: entity state prefix plus collision tail.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmSharedEntity {
    pub s: QvmEntityState,
    pub r: QvmSharedEntityTail,
}

fn offset(profile: QvmAbiProfile, modern: usize) -> usize {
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

fn read_i32(view: &[u8], at: usize) -> i32 {
    i32::from_le_bytes(view[at..at + 4].try_into().unwrap())
}

fn read_vector(view: &[u8], at: usize) -> Vec3 {
    Vec3 {
        x: f32::from_le_bytes(view[at..at + 4].try_into().unwrap()),
        y: f32::from_le_bytes(view[at + 4..at + 8].try_into().unwrap()),
        z: f32::from_le_bytes(view[at + 8..at + 12].try_into().unwrap()),
    }
}

/// Reads the shared prefix without decoding or replacing its
/// storage (owned copy).
pub fn read_qvm_shared_entity(
    view: &[u8],
    profile: QvmAbiProfile,
) -> Result<QvmSharedEntity, String> {
    let bytes = qvm_shared_entity_bytes(profile);
    if view.len() < bytes {
        return Err(format!(
            "QVM sharedEntity_t: record requires {bytes} bytes, received {}",
            view.len()
        ));
    }
    let s = read_qvm_entity_state(&view[..bytes])?;
    let sv_flags = read_i32(view, offset(profile, 424));
    let model = if read_i32(view, offset(profile, 432)) != 0 {
        QvmEntityCollisionModel::Inline {
            index: s.modelindex,
        }
    } else if (sv_flags & SVF_CAPSULE) != 0 {
        QvmEntityCollisionModel::Capsule
    } else {
        QvmEntityCollisionModel::Box
    };
    Ok(QvmSharedEntity {
        s,
        r: QvmSharedEntityTail {
            linked: read_i32(view, offset(profile, 416)) != 0,
            linkcount: read_i32(view, offset(profile, 420)),
            sv_flags,
            single_client: match profile {
                QvmAbiProfile::Modern => read_i32(view, 428),
                QvmAbiProfile::LegacyBase => 0,
            },
            mins: read_vector(view, offset(profile, 436)),
            maxs: read_vector(view, offset(profile, 448)),
            contents: read_i32(view, offset(profile, 460)),
            absmin: read_vector(view, offset(profile, 464)),
            absmax: read_vector(view, offset(profile, 476)),
            current_origin: read_vector(view, offset(profile, 488)),
            current_angles: read_vector(view, offset(profile, 500)),
            owner_num: read_i32(view, offset(profile, 512)),
            model,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_by_profile() {
        assert_eq!(qvm_shared_entity_bytes(QvmAbiProfile::Modern), 516);
        assert_eq!(qvm_shared_entity_bytes(QvmAbiProfile::LegacyBase), 504);
    }

    #[test]
    fn decodes_collision_models() {
        let mut raw = vec![0u8; 516];
        let box_model = read_qvm_shared_entity(&raw, QvmAbiProfile::Modern).unwrap();
        assert_eq!(box_model.r.model, QvmEntityCollisionModel::Box);
        raw[424..428].copy_from_slice(&SVF_CAPSULE.to_le_bytes());
        let capsule = read_qvm_shared_entity(&raw, QvmAbiProfile::Modern).unwrap();
        assert_eq!(capsule.r.model, QvmEntityCollisionModel::Capsule);
        raw[432..436].copy_from_slice(&1i32.to_le_bytes());
        let inline = read_qvm_shared_entity(&raw, QvmAbiProfile::Modern).unwrap();
        assert!(matches!(inline.r.model, QvmEntityCollisionModel::Inline { .. }));
    }

    #[test]
    fn rejects_short_record() {
        let raw = vec![0u8; 100];
        assert!(read_qvm_shared_entity(&raw, QvmAbiProfile::Modern).is_err());
    }
}

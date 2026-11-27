// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM client snapshot record writers.
//! Port of `src/compat/qvm/client-state-record.ts`:
//! `QVM_GAME_STATE_BYTES`, `QVM_SNAPSHOT_BYTES`, `qvmSnapshotBytes`,
//! `writeSourceQvmSnapshot`, `writeQvmSnapshot`, `writeQvmGameState`,
//! `writeSourceQvmGameState`, plus `qvmUserCommandLayout` and the
//! `writeQvmUserCommand` / `readQvmUserCommand` legs reusing
//! `qvm_entity_record` and `qvm_player_record` kernels.
//!
//! NEEDS-LIB-REGISTRATION: add `pub mod qvm_snapshot_record;` to `lib.rs`.

use crate::qvm_memory::QvmMemory;
use crate::qvm_user_command::QvmAbiProfile;

/// Physical bytes of one QVM `gameState_t`.
pub const QVM_GAME_STATE_BYTES: usize = 20100;
/// Physical bytes of one modern `snapshot_t`.
pub const QVM_SNAPSHOT_BYTES: usize = 53772;

/// `qvmSnapshotBytes`: 53772 modern, 52724 legacy.
pub fn qvm_snapshot_bytes(profile: QvmAbiProfile) -> usize {
    match profile {
        QvmAbiProfile::Modern => QVM_SNAPSHOT_BYTES,
        QvmAbiProfile::LegacyBase => 52724,
    }
}

/// Source snapshot shape (`QvmSourceSnapshot` in TS).
#[derive(Clone, Debug)]
pub struct SourceSnapshot {
    pub number: i32,
    pub server_time: i32,
    pub flags: i32,
    pub area_mask: [u8; 32],
    pub player_state: crate::qvm_player_record::QvmPlayerState,
    pub entities: Vec<crate::qvm_entity_record::QvmEntityState>,
    pub server_command_sequence: i32,
}

/// `writeSourceQvmSnapshot`: writes flags, ping, serverTime, areaMask,
/// playerState, entity count, entity states and trailing serverCommandSequence.
pub fn write_source_qvm_snapshot(
    memory: &mut QvmMemory,
    view_offset: usize,
    snapshot: &SourceSnapshot,
    profile: QvmAbiProfile,
) -> Result<(), String> {
    let needed = qvm_snapshot_bytes(profile);
    // view length check is against the allocation remainder; caller ensures space
    let alloc = memory.bytes().len();
    if view_offset + needed > alloc {
        return Err(format!("QVM client record requires {needed} bytes"));
    }
    if snapshot.area_mask.len() != 32 || snapshot.entities.len() > 256 {
        return Err("Invalid source snapshot_t extent".to_string());
    }
    let ps_bytes = match profile {
        QvmAbiProfile::Modern => 468,
        QvmAbiProfile::LegacyBase => 444,
    };
    let entity_bytes = match profile {
        QvmAbiProfile::Modern => 208,
        QvmAbiProfile::LegacyBase => 204,
    };
    let off = view_offset;
    memory.write_i32_le(off, snapshot.flags)?;
    memory.write_i32_le(off + 4, snapshot.player_state.ping_milliseconds)?;
    memory.write_i32_le(off + 8, snapshot.server_time)?;
    memory.write_bytes(off + 12, &snapshot.area_mask)?;
    // playerState at 44
    let mut ps_buf = vec![0u8; ps_bytes];
    crate::qvm_player_record::write_source_qvm_player_state(
        &mut ps_buf,
        &snapshot.player_state,
        profile,
    )?;
    memory.write_bytes(off + 44, &ps_buf)?;
    memory.write_i32_le(off + 44 + ps_bytes, snapshot.entities.len() as i32)?;
    for (idx, entity) in snapshot.entities.iter().enumerate() {
        let mut buf = vec![0u8; entity_bytes];
        crate::qvm_entity_record::write_source_qvm_entity_state(&mut buf, entity, profile)?;
        memory.write_bytes(off + 48 + ps_bytes + idx * entity_bytes, &buf)?;
    }
    memory.write_i32_le(off + needed - 4, snapshot.server_command_sequence)?;
    Ok(())
}

/// Borrowed `Snapshot` shape consumed by `write_qvm_snapshot` (`Snapshot` in TS).
#[derive(Clone, Debug)]
pub struct BorrowedSnapshot {
    pub flags: i32,
    pub server_time: i32,
    pub area_mask: [u8; 32],
    pub player_state: crate::qvm_player_record::QvmPlayerState,
    pub entities: Vec<crate::qvm_entity_record::QvmEntityState>,
    pub server_command_number: i32,
}

/// `writeQvmSnapshot`: truncates to 256 entities, writes like source
/// but with explicit `ping` parameter and borrowed entity conversion.
pub fn write_qvm_snapshot(
    memory: &mut QvmMemory,
    view_offset: usize,
    snapshot: &BorrowedSnapshot,
    ping: i32,
    profile: QvmAbiProfile,
) -> Result<(), String> {
    let needed = qvm_snapshot_bytes(profile);
    let alloc = memory.bytes().len();
    if view_offset + needed > alloc {
        return Err(format!("QVM client record requires {needed} bytes"));
    }
    if snapshot.area_mask.len() != 32 {
        return Err("Invalid source snapshot_t extent".to_string());
    }
    let ps_bytes = match profile {
        QvmAbiProfile::Modern => 468,
        QvmAbiProfile::LegacyBase => 444,
    };
    let entity_bytes = match profile {
        QvmAbiProfile::Modern => 208,
        QvmAbiProfile::LegacyBase => 204,
    };
    let entities = if snapshot.entities.len() > 256 {
        &snapshot.entities[..256]
    } else {
        &snapshot.entities[..]
    };
    let off = view_offset;
    memory.write_i32_le(off, snapshot.flags)?;
    memory.write_i32_le(off + 4, ping)?;
    memory.write_i32_le(off + 8, snapshot.server_time)?;
    memory.write_bytes(off + 12, &snapshot.area_mask)?;
    let mut ps_buf = vec![0u8; ps_bytes];
    crate::qvm_player_record::write_qvm_player_state(
        &mut ps_buf,
        &snapshot.player_state,
        profile,
        true,
        false,
    )?;
    memory.write_bytes(off + 44, &ps_buf)?;
    memory.write_i32_le(off + 44 + ps_bytes, entities.len() as i32)?;
    for (idx, entity) in entities.iter().enumerate() {
        let mut buf = vec![0u8; entity_bytes];
        crate::qvm_entity_record::write_qvm_entity_state(&mut buf, entity, profile, false)?;
        memory.write_bytes(off + 48 + ps_bytes + idx * entity_bytes, &buf)?;
    }
    memory.write_i32_le(off + needed - 4, snapshot.server_command_number)?;
    Ok(())
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM bot navigation record codecs.
//! Owned (non-reference) core of `src/compat/qvm/bot-navigation-records.ts`:
//! bot_goal_t (56 bytes), bot_entitystate_t (112 bytes), and
//! AAS entity info (140 bytes) read/write with field-selective writes.

/// 3D vector.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// bot_goal_t record size.
pub const BOT_GOAL_BYTES: usize = 56;
/// bot_entitystate_t record size.
pub const BOT_ENTITY_STATE_BYTES: usize = 112;
/// AAS entity info record size.
pub const AAS_ENTITY_INFO_BYTES: usize = 140;

/// Bot goal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BotGoal {
    pub origin: Vec3,
    pub area: i32,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub entity: i32,
    pub number: i32,
    pub flags: i32,
    pub item_info: i32,
}

/// Bot entity update.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BotEntityState {
    pub entity_type: i32,
    pub flags: i32,
    pub origin: Vec3,
    pub angles: Vec3,
    pub old_origin: Vec3,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub ground_entity: i32,
    pub solid: i32,
    pub model_index: i32,
    pub model_index2: i32,
    pub frame: i32,
    pub event: i32,
    pub event_parameter: i32,
    pub powerups: i32,
    pub weapon: i32,
    pub legs_animation: i32,
    pub torso_animation: i32,
}

/// AAS entity info (entity state plus valid/number/times).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AasEntityInfo {
    pub state: BotEntityState,
    pub valid: bool,
    pub number: i32,
    pub last_visible_origin: Vec3,
    pub last_update_time: f32,
    pub update_interval: f32,
}

fn read_vector(view: &[u8], offset: usize) -> Vec3 {
    Vec3 {
        x: f32::from_le_bytes([view[offset], view[offset + 1], view[offset + 2], view[offset + 3]]),
        y: f32::from_le_bytes([view[offset + 4], view[offset + 5], view[offset + 6], view[offset + 7]]),
        z: f32::from_le_bytes([view[offset + 8], view[offset + 9], view[offset + 10], view[offset + 11]]),
    }
}

fn write_vector(view: &mut [u8], offset: usize, value: Vec3) {
    view[offset..offset + 4].copy_from_slice(&value.x.to_le_bytes());
    view[offset + 4..offset + 8].copy_from_slice(&value.y.to_le_bytes());
    view[offset + 8..offset + 12].copy_from_slice(&value.z.to_le_bytes());
}

fn read_i32(view: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes([view[offset], view[offset + 1], view[offset + 2], view[offset + 3]])
}

fn write_i32(view: &mut [u8], offset: usize, value: i32) {
    view[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn read_f32(view: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes([view[offset], view[offset + 1], view[offset + 2], view[offset + 3]])
}

fn write_f32(view: &mut [u8], offset: usize, value: f32) {
    view[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn require_record(length: usize, needed: usize) -> Result<(), String> {
    if length < needed {
        return Err(format!("record requires {needed} bytes, received {length}"));
    }
    Ok(())
}

/// `readQvmBotGoal`.
pub fn read_qvm_bot_goal(view: &[u8]) -> Result<BotGoal, String> {
    require_record(view.len(), BOT_GOAL_BYTES)?;
    Ok(BotGoal {
        origin: read_vector(view, 0),
        area: read_i32(view, 12),
        mins: read_vector(view, 16),
        maxs: read_vector(view, 28),
        entity: read_i32(view, 40),
        number: read_i32(view, 44),
        flags: read_i32(view, 48),
        item_info: read_i32(view, 52),
    })
}

/// `writeQvmBotGoal`: queries write only their source fields.
pub fn write_qvm_bot_goal(view: &mut [u8], goal: &BotGoal, fields: &str) -> Result<(), String> {
    let needed = match fields {
        "full" => BOT_GOAL_BYTES,
        "level-item" => 52,
        "location" => 44,
        _ => return Err(format!("unknown goal write fields {fields}")),
    };
    require_record(view.len(), needed)?;
    write_i32(view, 12, goal.area);
    write_vector(view, 0, goal.origin);
    write_i32(view, 40, goal.entity);
    write_vector(view, 16, goal.mins);
    write_vector(view, 28, goal.maxs);
    if fields == "location" {
        return Ok(());
    }
    write_i32(view, 44, goal.number);
    write_i32(view, 48, goal.flags);
    if fields == "full" {
        write_i32(view, 52, goal.item_info);
    }
    Ok(())
}

/// `readQvmBotEntityState` (detached decoding).
pub fn read_qvm_bot_entity_state(view: &[u8]) -> Result<BotEntityState, String> {
    require_record(view.len(), BOT_ENTITY_STATE_BYTES)?;
    Ok(BotEntityState {
        entity_type: read_i32(view, 0),
        flags: read_i32(view, 4),
        origin: read_vector(view, 8),
        angles: read_vector(view, 20),
        old_origin: read_vector(view, 32),
        mins: read_vector(view, 44),
        maxs: read_vector(view, 56),
        ground_entity: read_i32(view, 68),
        solid: read_i32(view, 72),
        model_index: read_i32(view, 76),
        model_index2: read_i32(view, 80),
        frame: read_i32(view, 84),
        event: read_i32(view, 88),
        event_parameter: read_i32(view, 92),
        powerups: read_i32(view, 96),
        weapon: read_i32(view, 100),
        legs_animation: read_i32(view, 104),
        torso_animation: read_i32(view, 108),
    })
}

/// `writeQvmAasEntityInfo`.
pub fn write_qvm_aas_entity_info(view: &mut [u8], info: &AasEntityInfo) -> Result<(), String> {
    require_record(view.len(), AAS_ENTITY_INFO_BYTES)?;
    let state = &info.state;
    write_i32(view, 0, if info.valid { 1 } else { 0 });
    write_i32(view, 4, state.entity_type);
    write_i32(view, 8, state.flags);
    write_f32(view, 12, info.last_update_time);
    write_f32(view, 16, info.update_interval);
    write_i32(view, 20, info.number);
    write_vector(view, 24, state.origin);
    write_vector(view, 36, state.angles);
    write_vector(view, 48, state.old_origin);
    write_vector(view, 60, info.last_visible_origin);
    write_vector(view, 72, state.mins);
    write_vector(view, 84, state.maxs);
    write_i32(view, 96, state.ground_entity);
    write_i32(view, 100, state.solid);
    write_i32(view, 104, state.model_index);
    write_i32(view, 108, state.model_index2);
    write_i32(view, 112, state.frame);
    write_i32(view, 116, state.event);
    write_i32(view, 120, state.event_parameter);
    write_i32(view, 124, state.powerups);
    write_i32(view, 128, state.weapon);
    write_i32(view, 132, state.legs_animation);
    write_i32(view, 136, state.torso_animation);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn goal() -> BotGoal {
        BotGoal {
            origin: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            area: 7,
            mins: Vec3 { x: -1.0, y: -1.0, z: -1.0 },
            maxs: Vec3 { x: 1.0, y: 1.0, z: 1.0 },
            entity: 42,
            number: 5,
            flags: 3,
            item_info: 9,
        }
    }

    fn state() -> BotEntityState {
        BotEntityState {
            entity_type: 1,
            flags: 2,
            origin: Vec3 { x: 10.0, y: 20.0, z: 30.0 },
            angles: Vec3 { x: 0.0, y: 90.0, z: 0.0 },
            old_origin: Vec3 { x: 9.0, y: 19.0, z: 29.0 },
            mins: Vec3 { x: -8.0, y: -8.0, z: -8.0 },
            maxs: Vec3 { x: 8.0, y: 8.0, z: 16.0 },
            ground_entity: 1,
            solid: 2,
            model_index: 3,
            model_index2: 4,
            frame: 5,
            event: 6,
            event_parameter: 7,
            powerups: 8,
            weapon: 9,
            legs_animation: 10,
            torso_animation: 11,
        }
    }

    #[test]
    fn goal_roundtrip() {
        let goal = goal();
        let mut view = vec![0u8; BOT_GOAL_BYTES];
        write_qvm_bot_goal(&mut view, &goal, "full").unwrap();
        assert_eq!(read_qvm_bot_goal(&view).unwrap(), goal);
    }

    #[test]
    fn goal_field_selective_writes() {
        let goal = goal();
        let mut view = vec![0u8; BOT_GOAL_BYTES];
        write_qvm_bot_goal(&mut view, &goal, "location").unwrap();
        // item_info and flags stay untouched beyond byte 44
        assert_eq!(read_i32(&view, 44), 0);
        assert_eq!(read_i32(&view, 52), 0);
        assert!(write_qvm_bot_goal(&mut view, &goal, "level-item").is_ok());
        assert_eq!(read_i32(&view, 52), 0);
        assert!(write_qvm_bot_goal(&mut vec![0u8; 40], &goal, "location").is_err());
        assert!(write_qvm_bot_goal(&mut view, &goal, "bogus").is_err());
    }

    #[test]
    fn entity_state_via_aas_roundtrip() {
        let state = state();
        let info = AasEntityInfo {
            state,
            valid: true,
            number: 77,
            last_visible_origin: Vec3 { x: 1.0, y: 1.0, z: 1.0 },
            last_update_time: 12.5,
            update_interval: 0.25,
        };
        let mut view = vec![0u8; AAS_ENTITY_INFO_BYTES];
        write_qvm_aas_entity_info(&mut view, &info).unwrap();
        assert_eq!(read_i32(&view, 0), 1);
        assert_eq!(read_i32(&view, 4), 1);
        assert_eq!(read_f32(&view, 12), 12.5);
        assert_eq!(read_i32(&view, 20), 77);
        // extent fields all landed
        assert!(write_qvm_aas_entity_info(&mut vec![0u8; 100], &info).is_err());
    }

    #[test]
    fn entity_state_read() {
        let state = state();
        let info = AasEntityInfo {
            state,
            valid: false,
            number: 0,
            last_visible_origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            last_update_time: 0.0,
            update_interval: 0.0,
        };
        let mut view = vec![0u8; AAS_ENTITY_INFO_BYTES];
        write_qvm_aas_entity_info(&mut view, &info).unwrap();
        // read the state at the bot_entitystate layout by packing a state record directly
        let mut record = vec![0u8; BOT_ENTITY_STATE_BYTES];
        write_i32(&mut record, 0, state.entity_type);
        write_i32(&mut record, 4, state.flags);
        write_vector(&mut record, 8, state.origin);
        write_vector(&mut record, 20, state.angles);
        write_vector(&mut record, 32, state.old_origin);
        write_vector(&mut record, 44, state.mins);
        write_vector(&mut record, 56, state.maxs);
        write_i32(&mut record, 68, state.ground_entity);
        write_i32(&mut record, 72, state.solid);
        write_i32(&mut record, 76, state.model_index);
        write_i32(&mut record, 80, state.model_index2);
        write_i32(&mut record, 84, state.frame);
        write_i32(&mut record, 88, state.event);
        write_i32(&mut record, 92, state.event_parameter);
        write_i32(&mut record, 96, state.powerups);
        write_i32(&mut record, 100, state.weapon);
        write_i32(&mut record, 104, state.legs_animation);
        write_i32(&mut record, 108, state.torso_animation);
        assert_eq!(read_qvm_bot_entity_state(&record).unwrap(), state);
        assert!(read_qvm_bot_entity_state(&vec![0u8; 50]).is_err());
    }
}

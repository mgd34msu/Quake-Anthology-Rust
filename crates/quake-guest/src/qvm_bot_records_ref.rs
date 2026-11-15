// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM bot navigation record references (lazy, pointer-based).
//! Port of the reference half of `src/compat/qvm/bot-navigation-records.ts`:
//! reads re-resolve the owning pointer per access and observe writes through
//! overlapping VM pointers. The owned codecs live in `qvm_bot_records`.

use crate::qvm_bot_records::Vec3;

/// A resolved guest pointer: each access re-resolves the underlying bytes.
pub trait BotRecordPointer {
    fn read_word(&mut self, offset: usize) -> Result<[u8; 4], String>;
    fn write_word(&mut self, offset: usize, bytes: [u8; 4]) -> Result<(), String>;
    fn length(&mut self) -> Result<usize, String>;
}

fn field_word(ptr: &mut dyn BotRecordPointer, offset: usize, what: &str) -> Result<[u8; 4], String> {
    let length = ptr.length()?;
    if offset + 4 > length {
        return Err(format!("QVM {what} field exceeds {length}-byte allocation"));
    }
    ptr.read_word(offset)
}

fn read_i32(ptr: &mut dyn BotRecordPointer, offset: usize, what: &str) -> Result<i32, String> {
    Ok(i32::from_le_bytes(field_word(ptr, offset, what)?))
}

fn read_f32(ptr: &mut dyn BotRecordPointer, offset: usize, what: &str) -> Result<f32, String> {
    Ok(f32::from_le_bytes(field_word(ptr, offset, what)?))
}

fn write_i32(ptr: &mut dyn BotRecordPointer, offset: usize, value: i32) -> Result<(), String> {
    let length = ptr.length()?;
    if offset + 4 > length {
        return Err(format!("QVM bot movement field exceeds {length}-byte allocation"));
    }
    ptr.write_word(offset, value.to_le_bytes())
}

fn write_f32(ptr: &mut dyn BotRecordPointer, offset: usize, value: f32) -> Result<(), String> {
    let length = ptr.length()?;
    if offset + 4 > length {
        return Err(format!("QVM bot movement field exceeds {length}-byte allocation"));
    }
    ptr.write_word(offset, value.to_le_bytes())
}

fn read_vector(
    ptr: &mut dyn BotRecordPointer,
    offset: usize,
    what: &str,
) -> Result<Vec3, String> {
    Ok(Vec3 {
        x: read_f32(ptr, offset, what)?,
        y: read_f32(ptr, offset + 4, what)?,
        z: read_f32(ptr, offset + 8, what)?,
    })
}

fn write_vector(
    ptr: &mut dyn BotRecordPointer,
    offset: usize,
    value: Vec3,
) -> Result<(), String> {
    write_f32(ptr, offset, value.x)?;
    write_f32(ptr, offset + 4, value.y)?;
    write_f32(ptr, offset + 8, value.z)
}

/// Live reference to a `bot_goal_t` through a re-resolving pointer.
pub struct BotGoalReference<'p> {
    ptr: &'p mut dyn BotRecordPointer,
}

impl<'p> BotGoalReference<'p> {
    pub fn new(ptr: &'p mut dyn BotRecordPointer) -> Self {
        Self { ptr }
    }

    pub fn origin(&mut self) -> Result<Vec3, String> {
        reference_vector(self.ptr, 0)
    }
    pub fn area(&mut self) -> Result<i32, String> {
        reference_i32(self.ptr, 12)
    }
    pub fn mins(&mut self) -> Result<Vec3, String> {
        reference_vector(self.ptr, 16)
    }
    pub fn maxs(&mut self) -> Result<Vec3, String> {
        reference_vector(self.ptr, 28)
    }
    pub fn entity(&mut self) -> Result<i32, String> {
        reference_i32(self.ptr, 40)
    }
    pub fn number(&mut self) -> Result<i32, String> {
        reference_i32(self.ptr, 44)
    }
    pub fn flags(&mut self) -> Result<i32, String> {
        reference_i32(self.ptr, 48)
    }
    pub fn item_info(&mut self) -> Result<i32, String> {
        reference_i32(self.ptr, 52)
    }
}

/// `readQvmBotGoalReference`.
pub fn read_qvm_bot_goal_reference<'p>(
    ptr: &'p mut dyn BotRecordPointer,
) -> BotGoalReference<'p> {
    BotGoalReference::new(ptr)
}

fn reference_i32(ptr: &mut dyn BotRecordPointer, offset: usize) -> Result<i32, String> {
    let length = ptr.length()?;
    if offset + 4 > length {
        return Err("QVM bot goal input exceeds allocation".to_string());
    }
    read_i32(ptr, offset, "bot goal")
}

fn reference_vector(ptr: &mut dyn BotRecordPointer, offset: usize) -> Result<Vec3, String> {
    read_vector(ptr, offset, "bot goal")
}

/// Live reference to a `bot_init_move` record.
pub struct BotInitMoveReference<'p> {
    ptr: &'p mut dyn BotRecordPointer,
}

impl<'p> BotInitMoveReference<'p> {
    pub fn new(ptr: &'p mut dyn BotRecordPointer) -> Self {
        Self { ptr }
    }

    pub fn origin(&mut self) -> Result<Vec3, String> {
        read_vector(self.ptr, 0, "bot movement")
    }
    pub fn velocity(&mut self) -> Result<Vec3, String> {
        read_vector(self.ptr, 12, "bot movement")
    }
    pub fn view_offset(&mut self) -> Result<Vec3, String> {
        read_vector(self.ptr, 24, "bot movement")
    }
    pub fn entity_num(&mut self) -> Result<i32, String> {
        read_i32(self.ptr, 36, "bot movement")
    }
    pub fn client(&mut self) -> Result<i32, String> {
        read_i32(self.ptr, 40, "bot movement")
    }
    pub fn think_time(&mut self) -> Result<f32, String> {
        read_f32(self.ptr, 44, "bot movement")
    }
    pub fn presence_type(&mut self) -> Result<i32, String> {
        read_i32(self.ptr, 48, "bot movement")
    }
    pub fn view_angles(&mut self) -> Result<Vec3, String> {
        read_vector(self.ptr, 52, "bot movement")
    }
    pub fn or_move_flags(&mut self) -> Result<i32, String> {
        read_i32(self.ptr, 64, "bot movement")
    }
}

/// `qvmBotInitMoveReference`.
pub fn qvm_bot_init_move_reference<'p>(
    ptr: &'p mut dyn BotRecordPointer,
) -> BotInitMoveReference<'p> {
    BotInitMoveReference::new(ptr)
}

/// Live reference to a `bot_move_result` record.
pub struct BotMoveResultReference<'p> {
    ptr: &'p mut dyn BotRecordPointer,
}

impl<'p> BotMoveResultReference<'p> {
    pub fn new(ptr: &'p mut dyn BotRecordPointer) -> Self {
        Self { ptr }
    }

    pub fn failure(&mut self) -> Result<bool, String> {
        Ok(read_i32(self.ptr, 0, "bot movement")? != 0)
    }
    pub fn set_failure(&mut self, value: bool) -> Result<(), String> {
        write_i32(self.ptr, 0, value as i32)
    }
    pub fn type_id(&mut self) -> Result<i32, String> {
        read_i32(self.ptr, 4, "bot movement")
    }
    pub fn set_type_id(&mut self, value: i32) -> Result<(), String> {
        write_i32(self.ptr, 4, value)
    }
    pub fn blocked(&mut self) -> Result<bool, String> {
        Ok(read_i32(self.ptr, 8, "bot movement")? != 0)
    }
    pub fn set_blocked(&mut self, value: bool) -> Result<(), String> {
        write_i32(self.ptr, 8, value as i32)
    }
    pub fn block_entity(&mut self) -> Result<i32, String> {
        read_i32(self.ptr, 12, "bot movement")
    }
    pub fn set_block_entity(&mut self, value: i32) -> Result<(), String> {
        write_i32(self.ptr, 12, value)
    }
    pub fn travel_type(&mut self) -> Result<i32, String> {
        read_i32(self.ptr, 16, "bot movement")
    }
    pub fn set_travel_type(&mut self, value: i32) -> Result<(), String> {
        write_i32(self.ptr, 16, value)
    }
    pub fn flags(&mut self) -> Result<i32, String> {
        read_i32(self.ptr, 20, "bot movement")
    }
    pub fn set_flags(&mut self, value: i32) -> Result<(), String> {
        write_i32(self.ptr, 20, value)
    }
    pub fn weapon(&mut self) -> Result<i32, String> {
        read_i32(self.ptr, 24, "bot movement")
    }
    pub fn set_weapon(&mut self, value: i32) -> Result<(), String> {
        write_i32(self.ptr, 24, value)
    }
    pub fn move_direction(&mut self) -> Result<Vec3, String> {
        read_vector(self.ptr, 28, "bot movement")
    }
    pub fn set_move_direction(&mut self, value: Vec3) -> Result<(), String> {
        write_vector(self.ptr, 28, value)
    }
    pub fn ideal_view_angles(&mut self) -> Result<Vec3, String> {
        read_vector(self.ptr, 40, "bot movement")
    }
    pub fn set_ideal_view_angles(&mut self, value: Vec3) -> Result<(), String> {
        write_vector(self.ptr, 40, value)
    }
}

/// `qvmBotMoveResultReference`.
pub fn qvm_bot_move_result_reference<'p>(
    ptr: &'p mut dyn BotRecordPointer,
) -> BotMoveResultReference<'p> {
    BotMoveResultReference::new(ptr)
}

/// `qvmBotMovementVector`.
pub fn qvm_bot_movement_vector(
    ptr: &mut dyn BotRecordPointer,
) -> Result<Vec3, String> {
    read_vector(ptr, 0, "bot movement")
}

/// Live reference to a movement target vector.
pub struct MovementTargetReference<'p> {
    ptr: &'p mut dyn BotRecordPointer,
}

impl<'p> MovementTargetReference<'p> {
    pub fn new(ptr: &'p mut dyn BotRecordPointer) -> Self {
        Self { ptr }
    }

    /// `value` getter.
    pub fn value(&mut self) -> Result<Vec3, String> {
        read_vector(self.ptr, 0, "bot movement")
    }

    /// `value` setter: writes are visible immediately.
    pub fn set_value(&mut self, value: Vec3) -> Result<(), String> {
        write_vector(self.ptr, 0, value)
    }
}

/// `qvmBotMovementTarget`.
pub fn qvm_bot_movement_target<'p>(
    ptr: &'p mut dyn BotRecordPointer,
) -> MovementTargetReference<'p> {
    MovementTargetReference::new(ptr)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct SlicePointer<'a> {
        memory: &'a mut Vec<u8>,
    }

    impl BotRecordPointer for SlicePointer<'_> {
        fn read_word(&mut self, offset: usize) -> Result<[u8; 4], String> {
            Ok(self.memory[offset..offset + 4].try_into().unwrap())
        }
        fn write_word(&mut self, offset: usize, bytes: [u8; 4]) -> Result<(), String> {
            self.memory[offset..offset + 4].copy_from_slice(&bytes);
            Ok(())
        }
        fn length(&mut self) -> Result<usize, String> {
            Ok(self.memory.len())
        }
    }

    fn vec3(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3 { x, y, z }
    }

    #[test]
    fn goal_reference_reads_live_fields() {
        let mut memory = vec![0u8; 56];
        memory[0..4].copy_from_slice(&1.0f32.to_le_bytes());
        memory[12..16].copy_from_slice(&7i32.to_le_bytes());
        let mut pointer = SlicePointer { memory: &mut memory };
        let mut goal = read_qvm_bot_goal_reference(&mut pointer);
        assert_eq!(goal.origin().unwrap().x, 1.0);
        assert_eq!(goal.area().unwrap(), 7);
        // Underlying bytes mutate: the next access observes them.
        goal.ptr.write_word(28, 2.0f32.to_le_bytes()).unwrap();
        assert_eq!(goal.maxs().unwrap().x, 2.0);
    }

    #[test]
    fn move_result_getter_setter_roundtrip() {
        let mut memory = vec![0u8; 52];
        let mut pointer = SlicePointer { memory: &mut memory };
        let mut result = qvm_bot_move_result_reference(&mut pointer);
        assert!(!result.failure().unwrap());
        result.set_failure(true).unwrap();
        assert!(result.failure().unwrap());
        result.set_move_direction(vec3(1.0, 2.0, 3.0)).unwrap();
        assert_eq!(result.move_direction().unwrap().y, 2.0);
        assert!(result.blocked().unwrap() == false);
        result.set_block_entity(42).unwrap();
        assert_eq!(result.block_entity().unwrap(), 42);
    }

    #[test]
    fn init_move_and_target_references() {
        let mut memory = vec![0u8; 68];
        memory[36..40].copy_from_slice(&3i32.to_le_bytes());
        let mut pointer = SlicePointer { memory: &mut memory };
        let mut init = qvm_bot_init_move_reference(&mut pointer);
        assert_eq!(init.entity_num().unwrap(), 3);
        assert_eq!(init.think_time().unwrap(), 0.0);
        let mut target = qvm_bot_movement_target(&mut pointer);
        target.set_value(vec3(4.0, 5.0, 6.0)).unwrap();
        assert_eq!(target.value().unwrap().z, 6.0);
        assert_eq!(qvm_bot_movement_vector(&mut pointer).unwrap().x, 4.0);
    }
}

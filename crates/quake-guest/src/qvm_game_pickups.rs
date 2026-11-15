// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM game pickups binding.
//! Port of `src/compat/qvm/game-pickups.ts` (`QvmPrimaryPickups`):
//! original Touch_Item keeps its caller stack, feedback, targets
//! and item lifecycle. The memory-backed part ported here covers
//! profile admission (field bounds, entry/call-site qualification,
//! lifecycle returns), touch-offer construction from entity words,
//! grant-target and lifecycle gating, and the project/restore
//! word helpers the supply path publishes through.

use crate::qvm_game_data_view::GameDataView;
use crate::qvm_image::{QvmImage, QvmOpcode};

/// Pickup entity fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickupFields {
    pub inuse: i32,
    pub client: i32,
    pub health: i32,
    pub item: i32,
    pub count: i32,
    pub flags: i32,
}

/// Gate / targets call qualification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallSite {
    pub entry: usize,
    pub calls: Vec<usize>,
    pub item_argument: usize,
    pub player_argument: usize,
}

/// Grant operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrantKind {
    Return { accepted_return: usize },
    Region { entry: usize, join: usize },
}

/// One pickup grant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickupGrant {
    pub item_type: i32,
    pub entry: usize,
    pub calls: Vec<usize>,
    pub kind: GrantKind,
}

/// Pickup profile.
#[derive(Clone, Debug)]
pub struct PickupProfile {
    pub entity_stride: i32,
    pub client_stride: i32,
    pub fields: PickupFields,
    pub dropped_flag: i32,
    pub touch: usize,
    pub gate: CallSite,
    pub targets_entry: usize,
    pub targets_calls: Vec<usize>,
    pub free: usize,
    pub objective_types: Vec<i32>,
    pub grants: Vec<PickupGrant>,
}

/// Built for one `Touch_Item` invocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickupOffer {
    pub item_slot: i64,
    pub recipient_slot: i64,
    pub item_pointer: i32,
    pub player_pointer: i32,
    pub item_type: i32,
    pub item_record: usize,
    pub count: i32,
    pub dropped: bool,
    pub objective: bool,
}

/// Validate one call site: every index is an OP_CALL whose previous
/// OP_CONST names the entry; record the return PCs.
pub fn qualify_calls(
    image: &QvmImage,
    entry: usize,
    calls: &[usize],
    return_pcs: &mut Vec<(usize, usize)>,
) -> Result<(), String> {
    let is_enter = |index: usize| {
        image
            .instructions
            .get(index)
            .map_or(false, |instruction| instruction.opcode == QvmOpcode::Enter as u8)
    };
    if !is_enter(entry) {
        return Err("Original pickup requires a source function entry".to_string());
    }
    for &index in calls {
        let (instruction, previous) = (image.instructions.get(index), image.instructions.get(index.wrapping_sub(1)));
        match (instruction, previous) {
            (Some(instruction), Some(previous))
                if instruction.opcode == QvmOpcode::Call as u8
                    && previous.opcode == QvmOpcode::Const as u8
                    && previous.operand == entry as i32 =>
            {
                return_pcs.push((index, instruction.byte_offset + 1));
            }
            _ => return Err("Original pickup call site differs from its qualified target".to_string()),
        }
    }
    Ok(())
}

/// Profile admission.
pub fn validate_pickup_profile(image: &QvmImage, profile: &PickupProfile) -> Result<(), String> {
    for &field in &[
        profile.fields.inuse,
        profile.fields.client,
        profile.fields.health,
        profile.fields.item,
        profile.fields.count,
        profile.fields.flags,
    ] {
        if field % 4 != 0 || field < 0 || field + 4 > profile.entity_stride {
            return Err("Original pickup field is outside its entity record".to_string());
        }
    }
    let is_enter = |index: usize| {
        image
            .instructions
            .get(index)
            .map_or(false, |instruction| instruction.opcode == QvmOpcode::Enter as u8)
    };
    for entry in [profile.touch, profile.free] {
        if !is_enter(entry) {
            return Err("Original pickup requires a source function entry".to_string());
        }
    }
    let mut return_pcs: Vec<(usize, usize)> = Vec::new();
    qualify_calls(image, profile.gate.entry, &profile.gate.calls, &mut return_pcs)?;
    qualify_calls(image, profile.targets_entry, &profile.targets_calls, &mut return_pcs)?;
    let mut types: Vec<i32> = Vec::new();
    for grant in &profile.grants {
        if types.contains(&grant.item_type) {
            return Err("Original pickup has duplicate grant types".to_string());
        }
        types.push(grant.item_type);
        qualify_calls(image, grant.entry, &grant.calls, &mut return_pcs)?;
        if let GrantKind::Return { accepted_return } = grant.kind {
            let (value, leave) = (
                image.instructions.get(accepted_return),
                image.instructions.get(accepted_return + 1),
            );
            match (value, leave) {
                (Some(value), Some(leave))
                    if value.opcode == QvmOpcode::Const as u8
                        && leave.opcode == QvmOpcode::Leave as u8
                        && value.operand != 0 => {}
                _ => {
                    return Err(
                        "Original pickup lifecycle return is not a qualified source constant".to_string(),
                    )
                }
            }
            let mut owner = accepted_return;
            while owner > 0 && !is_enter(owner) {
                owner -= 1;
            }
            if owner != grant.entry {
                return Err("Original pickup lifecycle return belongs to another source function".to_string());
            }
        }
    }
    Ok(())
}

/// Whether the live return PC at `byte_offset` matches a recorded
/// call site (OP_CALL writes its return PC eight bytes before the
/// argument words).
pub fn from_call_site(byte_offset: usize, return_pcs: &[(usize, usize)]) -> bool {
    return_pcs.iter().any(|&(_, pc)| pc == byte_offset)
}

/// Whether a touched item must yield to the source: dead recipient
/// or a missing player pointer.
pub fn touch_proceeds(data: &GameDataView, recipient_slot: i64, profile: &PickupProfile) -> Result<bool, String> {
    let view = data.entity_view(recipient_slot)?;
    let player = data.memory().read_i32(view + profile.fields.client as usize)?;
    let health = data.memory().read_i32(view + profile.fields.health as usize)?;
    Ok(player != 0 && health >= 1)
}

/// Build the offer for one touch: item slot from the item pointer,
/// record address/index from the entity words.
pub fn build_offer(
    data: &GameDataView,
    item_pointer: i32,
    recipient_pointer: i32,
    profile: &PickupProfile,
    item_record_at: &dyn Fn(i32, usize) -> Option<(usize, i32)>,
) -> Result<PickupOffer, String> {
    if data.entity_stride_bytes() != profile.entity_stride as usize
        || data.client_stride_bytes() != profile.client_stride as usize
    {
        return Err("Original pickup source records differ from their profile".to_string());
    }
    let item_slot = data.number_from_pointer(item_pointer)?;
    let recipient_slot = data.number_from_pointer(recipient_pointer)?;
    let view = data.entity_view(item_slot)?;
    let item_address = data.memory().read_i32(view + profile.fields.item as usize)?;
    let item_index = data.memory().read_i32(view + 160)?;
    let (record, item_type) = item_record_at(item_address, item_index as usize)
        .ok_or_else(|| "Original pickup has an undeclared source item descriptor".to_string())?;
    let recipient = data.entity_view(recipient_slot)?;
    let player_pointer = data.memory().read_i32(recipient + profile.fields.client as usize)?;
    let count = data.memory().read_i32(view + profile.fields.count as usize)?;
    let flags = data.memory().read_i32(view + profile.fields.flags as usize)?;
    Ok(PickupOffer {
        item_slot,
        recipient_slot,
        item_pointer,
        player_pointer,
        item_type,
        item_record: record,
        count,
        dropped: (flags & profile.dropped_flag) != 0,
        objective: profile.objective_types.contains(&item_type),
    })
}

/// Whether the recipient still holds the recorded player pointer.
pub fn recipient_holds_player(data: &GameDataView, offer: &PickupOffer, profile: &PickupProfile) -> Result<bool, String> {
    let view = data.entity_view(offer.recipient_slot)?;
    Ok(data.memory().read_i32(view + profile.fields.client as usize)? == offer.player_pointer)
}

/// `project`: write words and return the restore closure.
pub fn project(
    data: &mut GameDataView,
    writes: &[(usize, i32)],
) -> Result<Vec<(usize, i32)>, String> {
    let before = writes
        .iter()
        .map(|&(address, _)| data.memory().read_i32(address).map(|value| (address, value)))
        .collect::<Result<Vec<_>, String>>()?;
    for &(address, value) in writes {
        data.memory_mut().write_i32(address, value)?;
    }
    Ok(before)
}

/// `restore`: write back the saved words in order.
pub fn restore(data: &mut GameDataView, writes: &[(usize, i32)], before: &[(usize, i32)]) -> Result<(), String> {
    for (&(address, _), &(saved_address, value)) in writes.iter().zip(before.iter()) {
        debug_assert_eq!(address, saved_address);
        data.memory_mut().write_i32(address, value)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_game_memory::GameMemory;
    use crate::qvm_memory::QvmMemory;
    use crate::qvm_user_command::QvmAbiProfile;

    fn instruction(opcode: QvmOpcode, operand: i32, byte_offset: usize) -> crate::qvm_image::QvmInstruction {
        crate::qvm_image::QvmInstruction { byte_offset, opcode: opcode as u8, operand_width: 0, operand }
    }

    fn image() -> QvmImage {
        // 0: ENTER (touch) 1: ENTER (gate) 2: CONST 3: CALL 4: ENTER (free)
        // 5: ENTER (grant) 6: CONST 7: CALL 8: CONST(return) 9: LEAVE
        QvmImage {
            instructions: vec![
                instruction(QvmOpcode::Enter, 0, 0),
                instruction(QvmOpcode::Enter, 0, 1),
                instruction(QvmOpcode::Const, 1, 2),
                instruction(QvmOpcode::Call, 0, 3),
                instruction(QvmOpcode::Enter, 0, 4),
                instruction(QvmOpcode::Enter, 0, 5),
                instruction(QvmOpcode::Const, 5, 6),
                instruction(QvmOpcode::Call, 0, 7),
                instruction(QvmOpcode::Const, 9, 8),
                instruction(QvmOpcode::Leave, 0, 9),
            ],
            code_offset: 0,
            code_length: 32,
            initialized_data: vec![0u8; 4096],
            data_length: 4000,
            literal_length: 96,
            bss_length: 0,
            allocated_data_length: 1 << 20,
            data_mask: 0,
        }
    }

    fn profile() -> PickupProfile {
        PickupProfile {
            entity_stride: 516,
            client_stride: 468,
            fields: PickupFields { inuse: 0, client: 148, health: 152, item: 100, count: 104, flags: 108 },
            dropped_flag: 1,
            touch: 0,
            gate: CallSite { entry: 1, calls: vec![3], item_argument: 0, player_argument: 1 },
            targets_entry: 1,
            targets_calls: vec![],
            free: 4,
            objective_types: vec![7],
            grants: vec![PickupGrant {
                item_type: 7,
                entry: 5,
                calls: vec![7],
                kind: GrantKind::Return { accepted_return: 8 },
            }],
        }
    }

    fn data() -> GameDataView {
        let mut data = GameDataView::new(
            GameMemory::new(QvmMemory::new(vec![0u8; 65536]).unwrap()),
            QvmAbiProfile::Modern,
        );
        data.locate(1024, 100, 516, 60000, 468).unwrap();
        data
    }

    #[test]
    fn profile_admission_and_call_sites() {
        let image = image();
        let mut return_pcs = Vec::new();
        validate_pickup_profile(&image, &profile()).unwrap();
        qualify_calls(&image, 1, &[3], &mut return_pcs).unwrap();
        assert_eq!(return_pcs, vec![(3, 4)]);
        assert!(from_call_site(4, &return_pcs));
        assert!(!from_call_site(5, &return_pcs));
        assert!(qualify_calls(&image, 1, &[4], &mut return_pcs).is_err());
    }

    #[test]
    fn offers_and_projection_round_trip() {
        let mut data = data();
        let profile = profile();
        let item_ptr = 1024 + 5 * 516;
        let recip_ptr = 1024 + 6 * 516;
        let item_view = data.entity_view(5).unwrap();
        data.memory_mut().write_i32(item_view + 100, 77).unwrap();
        data.memory_mut().write_i32(item_view + 160, 2).unwrap();
        data.memory_mut().write_i32(item_view + 104, 3).unwrap();
        data.memory_mut().write_i32(item_view + 108, 1).unwrap();
        data.memory_mut().write_i32(item_view, 1).unwrap();
        let recip_view = data.entity_view(6).unwrap();
        data.memory_mut().write_i32(recip_view + 148, 60000 + 6 * 468).unwrap();
        data.memory_mut().write_i32(recip_view + 152, 50).unwrap();
        data.memory_mut().write_i32(recip_view, 1).unwrap();
        assert!(touch_proceeds(&data, 6, &profile).unwrap());
        let offer = build_offer(&data, item_ptr as i32, recip_ptr as i32, &profile, &|address, index| {
            (address == 77 && index == 2).then_some((1000usize, 7))
        })
        .unwrap();
        assert_eq!(offer.count, 3);
        assert!(offer.dropped);
        assert!(offer.objective);
        assert!(recipient_holds_player(&data, &offer, &profile).unwrap());
        let writes = vec![(item_view + 104, 99)];
        let before = project(&mut data, &writes).unwrap();
        assert_eq!(data.memory().read_i32(item_view + 104).unwrap(), 99);
        restore(&mut data, &writes, &before).unwrap();
        assert_eq!(data.memory().read_i32(item_view + 104).unwrap(), 3);
    }
}

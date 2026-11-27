// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM primary pickup profile validation.
//! Port of the instruction/offset validation kernels in
//! `src/compat/qvm/primary-pickup-profile.ts`
//! (`readQvmPrimaryPickupProfile`): entry checks, call-site
//! checks, argument bounds, accepted-return checks, quantity
//! frame checks, branch distinctness, stride alignment, and
//! field bounds.

use crate::qvm_image::{QvmImage, QvmOpcode, QVM_MAX_PRIVATE_ARGUMENT_WORDS};
use crate::qvm_regions::QvmRegionEvaluation;

fn opcode_at(image: &QvmImage, index: usize) -> Option<u8> {
    image
        .instructions
        .get(index)
        .map(|instruction| instruction.opcode)
}

/// `entry`: the index must name an `OP_ENTER`.
pub fn check_entry(image: &QvmImage, value: usize) -> Result<usize, String> {
    if opcode_at(image, value) != Some(QvmOpcode::Enter as u8) {
        return Err("pickup requires an original function entry".to_string());
    }
    Ok(value)
}

/// `ownerEnd`: end of the function owning `owner`.
pub fn owner_end(image: &QvmImage, owner: usize) -> usize {
    let mut end = owner + 1;
    while end < image.instructions.len() && opcode_at(image, end) != Some(QvmOpcode::Enter as u8) {
        end += 1;
    }
    end
}

/// `calls`: each call must be `Const owner ; Call`.
pub fn check_calls(
    image: &QvmImage,
    owner: usize,
    indexes: &[usize],
) -> Result<Vec<usize>, String> {
    for index in indexes {
        let target = image.instructions.get(index.wrapping_sub(1));
        let call_ok = opcode_at(image, *index) == Some(QvmOpcode::Call as u8)
            && target.is_some_and(|target| {
                target.opcode == QvmOpcode::Const as u8 && target.operand as usize == owner
            });
        if !call_ok {
            return Err("pickup call differs from its declared original target".to_string());
        }
    }
    Ok(indexes.to_vec())
}

/// `argument`: index below `QVM_MAX_PRIVATE_ARGUMENT_WORDS`.
pub fn check_argument(index: i64) -> Result<usize, String> {
    if (index as usize) >= QVM_MAX_PRIVATE_ARGUMENT_WORDS || index < 0 {
        return Err("pickup argument is outside the source ABI".to_string());
    }
    Ok(index as usize)
}

/// Accepted return: nonzero `CONST` followed by `LEAVE`, inside
/// the owning function.
pub fn check_accepted_return(
    image: &QvmImage,
    source_entry: usize,
    accepted_return: usize,
) -> Result<(), String> {
    let value = image.instructions.get(accepted_return);
    let ok = accepted_return + 1 < owner_end(image, source_entry)
        && value.is_some_and(|value| value.opcode == QvmOpcode::Const as u8 && value.operand != 0)
        && opcode_at(image, accepted_return + 1) == Some(QvmOpcode::Leave as u8);
    if !ok {
        return Err(
            "pickup accepted return must be original nonzero CONST/LEAVE in its owning function"
                .to_string(),
        );
    }
    Ok(())
}

/// Quantity word inside the qualified local frame.
pub fn check_quantity(quantity: usize, frame: usize) -> Result<usize, String> {
    if !quantity.is_multiple_of(4) || quantity + 4 > frame {
        return Err("pickup quantity is outside the original local frame".to_string());
    }
    Ok(quantity)
}

/// Eligibility branch: distinct conditional inside the gate.
pub fn check_branches(
    image: &QvmImage,
    gate_entry: usize,
    indexes: &[usize],
) -> Result<Vec<usize>, String> {
    let mut seen: Vec<usize> = Vec::new();
    for index in indexes {
        let opcode = opcode_at(image, *index);
        let conditional = opcode
            .is_some_and(|opcode| opcode >= QvmOpcode::Eq as u8 && opcode <= QvmOpcode::Gef as u8);
        if *index >= owner_end(image, gate_entry)
            || opcode.is_none()
            || !conditional
            || seen.contains(index)
        {
            return Err(
                "eligibility override must name a distinct original conditional inside the gate"
                    .to_string(),
            );
        }
        seen.push(*index);
    }
    Ok(indexes.to_vec())
}

/// Source record stride alignment.
pub fn check_strides(entity_stride: i64, client_stride: i64) -> Result<(), String> {
    if entity_stride % 4 != 0 || client_stride % 4 != 0 {
        return Err("source record strides must be aligned".to_string());
    }
    Ok(())
}

/// Field bound inside its aligned entity record.
pub fn check_field(value: i64, entity_stride: i64) -> Result<i64, String> {
    if value % 4 != 0 || value + 4 > entity_stride {
        return Err("pickup field is outside its aligned entity record".to_string());
    }
    Ok(value)
}

/// One `entry` / `calls` pair (`functionCalls` in
/// `primary-pickup-profile.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickupFunctionCalls {
    pub entry: usize,
    pub calls: Vec<usize>,
}

/// Pickup gate: the target entry plus its item/player arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickupGate {
    pub entry: usize,
    pub calls: Vec<usize>,
    pub item_argument: usize,
    pub player_argument: usize,
}

/// Weapon quantity evaluation of a region grant.
#[derive(Clone, Debug, PartialEq)]
pub struct PickupWeapon {
    pub inventory_storage: bool,
    pub bits_offset: i64,
    pub ammo_offset: i64,
    pub quantity: QvmRegionEvaluation,
}

/// Region grant operation (`operation.kind === "region"`).
#[derive(Clone, Debug, PartialEq)]
pub struct PickupRegion {
    pub entry: usize,
    pub join: usize,
    pub quantity: usize,
    pub weapon: Option<PickupWeapon>,
}

/// Grant operation (`operation.kind === "return" | "region"`).
#[derive(Clone, Debug, PartialEq)]
pub enum PickupGrantOperation {
    Return { accepted_return: usize },
    Region(PickupRegion),
}

/// One pickup grant.
#[derive(Clone, Debug, PartialEq)]
pub struct PickupGrant {
    pub entry: usize,
    pub calls: Vec<usize>,
    pub item_type: i64,
    pub operation: PickupGrantOperation,
    pub branches: Vec<usize>,
}

/// Aligned entity fields (`fields` in the pickup declaration).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickupFields {
    pub inuse: i64,
    pub client: i64,
    pub health: i64,
    pub item: i64,
    pub count: i64,
    pub flags: i64,
}

/// Validated pickup profile (`readQvmPrimaryPickupProfile`
/// composition; instruction/entry/branch kernels above).
#[derive(Clone, Debug, PartialEq)]
pub struct PrimaryPickup {
    pub entity_stride: i64,
    pub client_stride: i64,
    pub fields: PickupFields,
    pub dropped_flag: i64,
    pub touch: usize,
    pub gate: PickupGate,
    pub targets: PickupFunctionCalls,
    pub free: usize,
    pub objective_types: Vec<i64>,
    pub grants: Vec<PickupGrant>,
}

/// `readQvmPrimaryPickupProfile` composition: role gate, stride
/// alignment, field bounds, gate/targets/touch/free entries,
/// grants (return/region operations, quantity frames, weapon
/// storage), and eligibility branches.
#[allow(clippy::too_many_arguments)]
pub fn validate_primary_pickup(
    is_qagame: bool,
    image: &QvmImage,
    entity_stride: i64,
    client_stride: i64,
    fields: PickupFields,
    dropped_flag: i64,
    touch: usize,
    gate: PickupGate,
    targets: PickupFunctionCalls,
    free: usize,
    objective_types: Vec<i64>,
    grants: Vec<PickupGrant>,
) -> Result<PrimaryPickup, String> {
    if !is_qagame {
        return Err("primary pickup declarations require a qagame ABI".to_string());
    }
    check_strides(entity_stride, client_stride)?;
    for value in [
        fields.inuse,
        fields.client,
        fields.health,
        fields.item,
        fields.count,
        fields.flags,
    ] {
        check_field(value, entity_stride)?;
    }
    if dropped_flag < 0 || objective_types.iter().any(|value| *value < 0) {
        return Err("pickup field is outside its aligned entity record".to_string());
    }
    check_entry(image, touch)?;
    check_entry(image, gate.entry)?;
    check_calls(image, gate.entry, &gate.calls)?;
    check_argument(gate.item_argument as i64)?;
    check_argument(gate.player_argument as i64)?;
    check_entry(image, targets.entry)?;
    check_calls(image, targets.entry, &targets.calls)?;
    check_entry(image, free)?;
    let instructions = crate::qvm_primary_player::region_instructions(image);
    for grant in &grants {
        if grant.item_type < 0 {
            return Err("pickup field is outside its aligned entity record".to_string());
        }
        check_entry(image, grant.entry)?;
        check_calls(image, grant.entry, &grant.calls)?;
        match &grant.operation {
            PickupGrantOperation::Return { accepted_return } => {
                check_accepted_return(image, grant.entry, *accepted_return)?;
            }
            PickupGrantOperation::Region(region) => {
                let frame = crate::qvm_regions::qualify_qvm_region(
                    &instructions,
                    grant.entry,
                    region.entry,
                    region.join,
                )?;
                if region.quantity < 8 {
                    return Err("pickup quantity is outside the original local frame".to_string());
                }
                check_quantity(region.quantity, frame)?;
                if let Some(weapon) = &region.weapon {
                    // A declared weapon storage is the literal
                    // `inventory`; otherwise the declared
                    // bits/ammo offsets apply as read.
                    crate::qvm_regions::qualify_qvm_region_evaluation(
                        &instructions,
                        grant.entry,
                        &weapon.quantity,
                        false,
                    )?;
                }
            }
        }
        check_branches(image, gate.entry, &grant.branches)?;
    }
    Ok(PrimaryPickup {
        entity_stride,
        client_stride,
        fields,
        dropped_flag,
        touch,
        gate,
        targets,
        free,
        objective_types,
        grants,
    })
}

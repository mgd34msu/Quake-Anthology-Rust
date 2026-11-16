// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM primary profile agreement.
//! Port of the cross-interface agreement checks in
//! `src/compat/qvm/primary-profile.ts`
//! (`readQvmPrimaryProfile`): stride/pointer/movement agreement
//! and inventory storage agreement. Profile parsing stays
//! host-bound.

use crate::qvm_primary_player::{
    aligned_word, argument_index, check_entry, layout_strides, ranged_integer,
    validate_intermission, PrimaryInputEntries, WeaponPredicate, WeaponSelection,
};
use crate::qvm_regions::QvmRegionEvaluation;
use crate::qvm_user_command::QvmAbiProfile;

/// Stride/pointer view shared by input, weapons, pickups, combat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrimaryStrides {
    pub entity_stride: i64,
    pub client_stride: i64,
    pub client_pointer: i64,
}

/// Movement entry pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MovementEntries {
    pub move_entry: i64,
    pub slice_entry: i64,
}

/// `readQvmPrimaryProfile` agreement checks.
pub fn check_primary_agreement(
    input: &PrimaryStrides,
    weapons: &PrimaryStrides,
    pickups: &PrimaryStrides,
    combat: &PrimaryStrides,
    input_entries: &MovementEntries,
    weapon_entries: &MovementEntries,
) -> Result<(), String> {
    let disagree = input.entity_stride != weapons.entity_stride
        || input.client_stride != weapons.client_stride
        || input.client_pointer != weapons.client_pointer
        || input.entity_stride != pickups.entity_stride
        || input.client_stride != pickups.client_stride
        || input.client_pointer != pickups.client_pointer
        || input.entity_stride != combat.entity_stride
        || input.client_stride != combat.client_stride
        || input.client_pointer != combat.client_pointer
        || input_entries.move_entry != weapon_entries.move_entry
        || input_entries.slice_entry != weapon_entries.slice_entry;
    if disagree {
        return Err(
            "primary interfaces disagree about their original player records or movement entries"
                .to_string(),
        );
    }
    Ok(())
}

/// Private-inventory agreement: weapon selection values must have
/// private storage; drop projection must be inventory; region
/// grants with weapons must project through inventory storage.
pub fn check_private_inventory(
    selection_values: &[i64],
    stored_items: &[i64],
    drop_ammo_is_inventory: bool,
    region_grants_project_inventory: bool,
) -> Result<(), String> {
    if selection_values.iter().any(|value| !stored_items.contains(value)) {
        return Err("original weapon selection lacks private inventory storage".to_string());
    }
    if !drop_ammo_is_inventory || !region_grants_project_inventory {
        return Err(
            "private inventory requires original pickup/drop projection through its declared storage"
                .to_string(),
        );
    }
    Ok(())
}

/// Public-inventory agreement: selection values fit 16-bit words.
pub fn check_public_inventory(selection_values: &[i64]) -> Result<(), String> {
    if selection_values.iter().any(|value| *value > 15) {
        return Err("original weapon selection exceeds public inventory storage".to_string());
    }
    Ok(())
}

/// `QvmPrimaryProfile` in `primary-profile.ts`: the complete
/// original-source interface, admitted never piecemeal.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmPrimaryProfile {
    pub has_declaration: bool,
    pub input: Option<PrimaryInputProfile>,
    pub weapons: Option<PrimaryWeaponProfile>,
    pub has_inventory: bool,
    pub pickups: Option<PrimaryPickupProfile>,
    pub combat: Option<PrimaryCombatProfile>,
}

/// `readQvmPrimaryInput` in `primary-player-profile.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PrimaryInputProfile {
    pub entity_stride: i64,
    pub client_stride: i64,
    pub client_pointer: i64,
    pub movement_modes: Option<(i64, i64, i64)>,
    pub intermission: Vec<i64>,
    pub entries: PrimaryInputEntries,
}

/// `readQvmPrimaryWeapons` in `primary-player-profile.ts`
/// (parsed subset).
#[derive(Clone, Debug, PartialEq)]
pub struct PrimaryWeaponProfile {
    pub entity_stride: i64,
    pub client_stride: i64,
    pub client_pointer: i64,
    pub max_health: i64,
    pub persistent_max_health: i64,
    pub dispatcher_entry: usize,
    pub request_entry: usize,
    pub request_argument: i64,
    pub selection: Vec<WeaponSelection>,
    pub equipment_move: usize,
    pub equipment_slice: usize,
    pub damage_entry: usize,
    pub teleport_entry: usize,
    pub give_entry: usize,
    pub drop_entry: usize,
    pub drop_ammo: Option<i64>,
    pub drop_ammo_is_inventory: bool,
}

/// `readQvmPrimaryCombat` in `primary-player-profile.ts`
/// (parsed subset).
#[derive(Clone, Debug, PartialEq)]
pub struct PrimaryCombatProfile {
    pub entity_stride: i64,
    pub client_stride: i64,
    pub client_field: i64,
    pub health_stat: i64,
    pub team_stat: i64,
    pub team_values: Vec<i64>,
    pub flags: Vec<i64>,
    pub damage_flags: Vec<i64>,
    pub grapple_method: i64,
    pub armor_stat: i64,
    pub armor_protection: f32,
    pub tier_stat: Option<i64>,
    pub tier_when_any_len: usize,
    pub tier_values_len: usize,
    pub tier_values: Vec<i64>,
    pub mass_kind: MassKind,
}

/// Mass storage kind (`state.mass` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MassKind {
    Constant,
    Entity,
}

/// Pickup profile subset (`readQvmPrimaryPickupProfile`).
#[derive(Clone, Debug, PartialEq)]
pub struct PrimaryPickupProfile {
    pub entity_stride: i64,
    pub client_stride: i64,
    pub client_field: i64,
    pub items_match: bool,
}

/// `movementModes` shape gate (`normal` / `noclip` / `freeze`).
pub fn check_movement_modes(modes: Option<(i64, i64, i64)>) -> Result<(), String> {
    if let Some((normal, noclip, freeze)) = modes {
        for value in [normal, noclip, freeze] {
            ranged_integer(value, i64::MIN, i64::MAX)?;
        }
    }
    Ok(())
}

/// `readQvmPrimaryInput` body: layout strides, aligned client
/// pointer, movement modes, intermission, and the five original
/// entries.
pub fn validate_primary_input(
    entity_stride: i64,
    client_stride: i64,
    allocated: usize,
    abi_profile: QvmAbiProfile,
    is_qagame: bool,
    client_pointer: i64,
    movement_modes: Option<(i64, i64, i64)>,
    image: &crate::qvm_image::QvmImage,
    entries: &PrimaryInputEntries,
) -> Result<PrimaryInputProfile, String> {
    validate_primary_input_full(
        entity_stride,
        client_stride,
        allocated,
        abi_profile,
        is_qagame,
        client_pointer,
        movement_modes,
        &[],
        image,
        entries,
    )
}

/// Full `readQvmPrimaryInput` body with the declared
/// intermission list.
#[allow(clippy::too_many_arguments)]
pub fn validate_primary_input_full(
    entity_stride: i64,
    client_stride: i64,
    allocated: usize,
    abi_profile: QvmAbiProfile,
    is_qagame: bool,
    client_pointer: i64,
    movement_modes: Option<(i64, i64, i64)>,
    intermission: &[i64],
    image: &crate::qvm_image::QvmImage,
    entries: &PrimaryInputEntries,
) -> Result<PrimaryInputProfile, String> {
    if !is_qagame {
        return Err("primary player services require a qagame ABI".to_string());
    }
    layout_strides(entity_stride, client_stride, allocated, abi_profile)?;
    let client_pointer = aligned_word(client_pointer, entity_stride, 4)?;
    check_movement_modes(movement_modes)?;
    let intermission = validate_intermission(intermission)?;
    crate::qvm_primary_player::validate_primary_input_entries(image, entries)?;
    Ok(PrimaryInputProfile {
        entity_stride,
        client_stride,
        client_pointer,
        movement_modes,
        intermission,
        entries: *entries,
    })
}

/// Region/effect legs of `readQvmPrimaryWeapons`:
/// slice-to-locomotion, damage stop, delay/teleport
/// evaluations, give/drop regions, give completion, and the
/// named-grant frame.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponEffects {
    pub locomotion: (usize, usize),
    pub damage_stop: (usize, usize),
    pub delay: QvmRegionEvaluation,
    pub teleport_region: QvmRegionEvaluation,
    pub teleport_objectives: QvmRegionEvaluation,
    pub give_named: (usize, usize),
    pub drop_region: (usize, usize),
    pub give_weapons_pc: usize,
    pub give_ammo_pc: usize,
    pub named_name: usize,
    pub named_item: usize,
    pub predicates: Vec<WeaponPredicate>,
    pub settled_count: usize,
    pub accepted_count: usize,
    pub duck_entry: usize,
}

/// `readQvmPrimaryWeapons` body: dispatcher/request entries,
/// selection digest gate, drop-ammo indexing gate, and entry
/// ownership.
pub fn validate_primary_weapons(
    entity_stride: i64,
    client_stride: i64,
    allocated: usize,
    abi_profile: QvmAbiProfile,
    is_qagame: bool,
    dispatcher_entry: usize,
    request_entry: usize,
    request_argument: i64,
    selection: &[WeaponSelection],
    catalog: Option<&[(i64, &'static str)]>,
    equipment_move: usize,
    equipment_slice: usize,
    damage_entry: usize,
    teleport_entry: usize,
    give_entry: usize,
    drop_entry: usize,
    drop_ammo: Option<i64>,
    drop_ammo_is_inventory: bool,
    image: &crate::qvm_image::QvmImage,
) -> Result<PrimaryWeaponProfile, String> {
    validate_primary_weapons_full(
        entity_stride,
        client_stride,
        allocated,
        abi_profile,
        is_qagame,
        0,
        0,
        0,
        dispatcher_entry,
        request_entry,
        request_argument,
        selection,
        catalog,
        equipment_move,
        equipment_slice,
        damage_entry,
        teleport_entry,
        give_entry,
        drop_entry,
        drop_ammo,
        drop_ammo_is_inventory,
        None,
        image,
    )
}

/// Full `readQvmPrimaryWeapons` body: aligned client
/// pointer/health words, dispatcher predicates, region
/// qualifications, give completion, named-grant frames, and the
/// extended ownership check (including the duck entry).
#[allow(clippy::too_many_arguments)]
pub fn validate_primary_weapons_full(
    entity_stride: i64,
    client_stride: i64,
    allocated: usize,
    abi_profile: QvmAbiProfile,
    is_qagame: bool,
    client_pointer: i64,
    max_health: i64,
    persistent_max_health: i64,
    dispatcher_entry: usize,
    request_entry: usize,
    request_argument: i64,
    selection: &[WeaponSelection],
    catalog: Option<&[(i64, &'static str)]>,
    equipment_move: usize,
    equipment_slice: usize,
    damage_entry: usize,
    teleport_entry: usize,
    give_entry: usize,
    drop_entry: usize,
    drop_ammo: Option<i64>,
    drop_ammo_is_inventory: bool,
    effects: Option<&WeaponEffects>,
    image: &crate::qvm_image::QvmImage,
) -> Result<PrimaryWeaponProfile, String> {
    if !is_qagame {
        return Err("primary player services require a qagame ABI".to_string());
    }
    layout_strides(entity_stride, client_stride, allocated, abi_profile)?;
    let client_pointer = aligned_word(client_pointer, entity_stride, 4)?;
    let max_health = aligned_word(max_health, client_stride, 4)?;
    let persistent_max_health = aligned_word(persistent_max_health, client_stride, 4)?;
    check_entry(image, dispatcher_entry)?;
    check_entry(image, request_entry)?;
    argument_index(request_argument)?;
    crate::qvm_primary_player::validate_weapon_selection_digest(selection, catalog)?;
    crate::qvm_primary_player::validate_drop_ammo_indexing(drop_ammo, selection, client_stride)?;
    let mut ownership = vec![
        dispatcher_entry,
        request_entry,
        equipment_move,
        give_entry,
        drop_entry,
        damage_entry,
        teleport_entry,
    ];
    if let Some(effects) = effects {
        crate::qvm_primary_player::validate_weapon_dispatcher(
            dispatcher_entry,
            request_entry,
            request_argument,
            &effects.predicates,
            effects.settled_count,
            effects.accepted_count,
            image,
        )?;
        crate::qvm_primary_player::qualify_weapon_regions(
            image,
            equipment_slice,
            effects.locomotion,
            (
                damage_entry,
                effects.damage_stop.0,
                effects.damage_stop.1,
            ),
            (
                dispatcher_entry,
                effects.delay.clone(),
            ),
            (
                teleport_entry,
                effects.teleport_region.clone(),
            ),
            (
                teleport_entry,
                effects.teleport_objectives.clone(),
            ),
            (
                give_entry,
                effects.give_named.0,
                effects.give_named.1,
            ),
            (drop_entry, effects.drop_region.0, effects.drop_region.1),
        )?;
        crate::qvm_primary_player::validate_effect_region_inputs(
            effects.delay.inputs.len(),
            effects.delay.result.is_some(),
            effects.teleport_region.inputs.len(),
            effects.teleport_objectives.inputs.len(),
        )?;
        crate::qvm_primary_player::validate_give_completion(
            image,
            give_entry,
            effects.give_weapons_pc,
            effects.give_ammo_pc,
        )?;
        let frame = image
            .instructions
            .get(give_entry)
            .map(|instruction| instruction.operand as usize)
            .unwrap_or(0);
        crate::qvm_primary_player::check_named_grant_frame(effects.named_name, frame)?;
        crate::qvm_primary_player::check_named_grant_frame(effects.named_item, frame)?;
        ownership.push(effects.duck_entry);
    }
    crate::qvm_primary_player::validate_weapon_entry_ownership(&ownership)?;
    check_entry(image, damage_entry)?;
    check_entry(image, teleport_entry)?;
    check_entry(image, give_entry)?;
    check_entry(image, drop_entry)?;
    Ok(PrimaryWeaponProfile {
        entity_stride,
        client_stride,
        client_pointer,
        max_health,
        persistent_max_health,
        dispatcher_entry,
        request_entry,
        request_argument,
        selection: selection.to_vec(),
        equipment_move,
        equipment_slice,
        damage_entry,
        teleport_entry,
        give_entry,
        drop_entry,
        drop_ammo,
        drop_ammo_is_inventory,
    })
}

/// `fraction` in `readQvmPrimaryCombat`: a binary32 armor fraction.
pub fn check_fraction(value: f32) -> Result<f32, String> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err("expected an original binary32 armor fraction".to_string());
    }
    Ok(value)
}

/// `mask` in `readQvmPrimaryCombat`: one individual flag.
pub fn check_flag_mask(value: i64) -> Result<i64, String> {
    let mask = ranged_integer(value, 1, 0xffff_ffff)?;
    if (mask & (mask - 1)) != 0 {
        return Err("expected an individual source flag".to_string());
    }
    Ok(mask)
}

/// `readQvmPrimaryCombat` body: private-field bounds, stat ranges,
/// mass/team/flag/tier gates, and combat-call validation. Combat
/// call validation itself stays with `qvm_combat_words`.
pub fn validate_primary_combat(
    entity_stride: i64,
    client_stride: i64,
    allocated: usize,
    abi_profile: QvmAbiProfile,
    is_qagame: bool,
    client_field: i64,
    health_stat: i64,
    team_stat: i64,
    team_values: &[i64],
    flags: &[i64],
    damage_flags: &[i64],
    armor_stat: i64,
    armor_protection: f32,
    tier_stat: Option<i64>,
    tier_when_any_len: usize,
    tier_values: &[i64],
    mass_kind: MassKind,
    mass_value: f32,
) -> Result<PrimaryCombatProfile, String> {
    validate_primary_combat_full(
        entity_stride,
        client_stride,
        allocated,
        abi_profile,
        is_qagame,
        client_field,
        health_stat,
        team_stat,
        team_values,
        flags,
        damage_flags,
        0,
        armor_stat,
        armor_protection,
        tier_stat,
        tier_when_any_len,
        tier_values,
        mass_kind,
        mass_value,
    )
}

/// Full `readQvmPrimaryCombat` body with the declared grapple
/// damage method.
#[allow(clippy::too_many_arguments)]
pub fn validate_primary_combat_full(
    entity_stride: i64,
    client_stride: i64,
    allocated: usize,
    abi_profile: QvmAbiProfile,
    is_qagame: bool,
    client_field: i64,
    health_stat: i64,
    team_stat: i64,
    team_values: &[i64],
    flags: &[i64],
    damage_flags: &[i64],
    grapple_method: i64,
    armor_stat: i64,
    armor_protection: f32,
    tier_stat: Option<i64>,
    tier_when_any_len: usize,
    tier_values: &[i64],
    mass_kind: MassKind,
    mass_value: f32,
) -> Result<PrimaryCombatProfile, String> {
    if !is_qagame {
        return Err("primary player services require a qagame ABI".to_string());
    }
    layout_strides(entity_stride, client_stride, allocated, abi_profile)?;
    crate::qvm_primary_player::validate_private_combat_field(client_field, entity_stride, abi_profile)?;
    ranged_integer(health_stat, 0, 15)?;
    ranged_integer(team_stat, 0, 15)?;
    ranged_integer(armor_stat, 0, 15)?;
    ranged_integer(grapple_method, 0, i64::MAX)?;
    check_fraction(armor_protection)?;
    if mass_kind == MassKind::Constant && mass_value < 0.0 {
        return Err("source mass must be nonnegative".to_string());
    }
    let mut seen_teams = std::collections::HashSet::new();
    for value in team_values {
        if !seen_teams.insert(*value) {
            return Err("source team values must be unique".to_string());
        }
    }
    // Both flag groups must hold distinct single-bit masks.
    for flag in flags.iter().chain(damage_flags.iter()) {
        check_flag_mask(*flag)?;
    }
    // Check overlap within each group (TS checks each group separately).
    crate::qvm_primary_player::validate_combat_flags(flags)?;
    crate::qvm_primary_player::validate_combat_flags(damage_flags)?;
    if let Some(stat) = tier_stat {
        ranged_integer(stat, 0, 15)?;
        let mut seen_tiers = std::collections::HashSet::new();
        for tier in tier_values {
            ranged_integer(*tier, i64::MIN, i64::MAX)?;
            if !seen_tiers.insert(*tier) {
                return Err("armor tier declaration is empty or ambiguous".to_string());
            }
        }
        if stat == armor_stat
            || tier_when_any_len == 0
            || tier_values.is_empty()
            || seen_tiers.len() != tier_values.len()
        {
            return Err("armor tier declaration is empty or ambiguous".to_string());
        }
    }
    Ok(PrimaryCombatProfile {
        entity_stride,
        client_stride,
        client_field,
        health_stat,
        team_stat,
        team_values: team_values.to_vec(),
        flags: flags.to_vec(),
        damage_flags: damage_flags.to_vec(),
        grapple_method,
        armor_stat,
        armor_protection,
        tier_stat,
        tier_when_any_len,
        tier_values_len: tier_values.len(),
        tier_values: tier_values.to_vec(),
        mass_kind,
    })
}

/// `isDeepStrictEqual(items, pickups.items)` catalog gate.
pub fn check_items_match(items_match: bool) -> Result<(), String> {
    if !items_match {
        return Err("primary catalog and pickup interfaces name different item tables".to_string());
    }
    Ok(())
}

/// `reactionCall` in `primary-player-profile.ts`: argument count
/// and distinct role positions.
pub fn check_reaction_call(arguments: i64, roles: &[i64]) -> Result<(), String> {
    ranged_integer(arguments, 2, 62)?;
    if roles.len() != 2 {
        return Err("invalid source reaction arguments".to_string());
    }
    for role in roles {
        ranged_integer(*role, 0, 61)?;
    }
    if roles[0] == roles[1] {
        return Err("invalid source reaction arguments".to_string());
    }
    Ok(())
}

/// `combatExtras` in `primary-player-profile.ts`.
pub fn check_combat_extra_index(index: i64) -> Result<i64, String> {
    ranged_integer(index, 0, 61)
}

/// Inventory agreement branch (`readQvmPrimaryProfile`):
/// private storage or public 16-bit words.
#[derive(Clone, Debug, PartialEq)]
pub enum PrimaryInventoryAgreement {
    /// `"storage" in inventory`: selection items must have
    /// private storage and pickup/drop projection must be
    /// inventory.
    Private {
        selection_values: Vec<i64>,
        stored_items: Vec<i64>,
        drop_ammo_is_inventory: bool,
        region_grants_project_inventory: bool,
    },
    /// Public storage: selection values fit 16-bit words.
    Public { selection_values: Vec<i64> },
}

/// `readQvmPrimaryProfile` tail: stride/pointer/movement
/// agreement, the item-table agreement, and the inventory
/// storage agreement over the already-validated sub-profiles.
/// An external primary is admitted as a complete interface,
/// never piecemeal.
pub fn assemble_primary_profile(
    has_declaration: bool,
    input: PrimaryInputProfile,
    weapons: PrimaryWeaponProfile,
    pickups: PrimaryPickupProfile,
    combat: PrimaryCombatProfile,
    items_match: bool,
    inventory: PrimaryInventoryAgreement,
) -> Result<QvmPrimaryProfile, String> {
    let input_strides = PrimaryStrides {
        entity_stride: input.entity_stride,
        client_stride: input.client_stride,
        client_pointer: input.client_pointer,
    };
    let weapon_strides = PrimaryStrides {
        entity_stride: weapons.entity_stride,
        client_stride: weapons.client_stride,
        client_pointer: weapons.client_pointer,
    };
    let pickup_strides = PrimaryStrides {
        entity_stride: pickups.entity_stride,
        client_stride: pickups.client_stride,
        client_pointer: pickups.client_field,
    };
    let combat_strides = PrimaryStrides {
        entity_stride: combat.entity_stride,
        client_stride: combat.client_stride,
        client_pointer: combat.client_field,
    };
    check_primary_agreement(
        &input_strides,
        &weapon_strides,
        &pickup_strides,
        &combat_strides,
        &MovementEntries {
            move_entry: input.entries.move_entry as i64,
            slice_entry: input.entries.slice as i64,
        },
        &MovementEntries {
            move_entry: weapons.equipment_move as i64,
            slice_entry: weapons.equipment_slice as i64,
        },
    )?;
    check_items_match(items_match)?;
    match inventory {
        PrimaryInventoryAgreement::Private {
            selection_values,
            stored_items,
            drop_ammo_is_inventory,
            region_grants_project_inventory,
        } => {
            check_private_inventory(
                &selection_values,
                &stored_items,
                drop_ammo_is_inventory,
                region_grants_project_inventory,
            )?;
        }
        PrimaryInventoryAgreement::Public { selection_values } => {
            check_public_inventory(&selection_values)?;
        }
    }
    Ok(QvmPrimaryProfile {
        has_declaration,
        input: Some(input),
        weapons: Some(weapons),
        has_inventory: true,
        pickups: Some(pickups),
        combat: Some(combat),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_agreement() {
        let strides = PrimaryStrides {
            entity_stride: 516,
            client_stride: 468,
            client_pointer: 90000,
        };
        let entries = MovementEntries { move_entry: 10, slice_entry: 11 };
        assert!(check_primary_agreement(
            &strides, &strides, &strides, &strides, &entries, &entries
        )
        .is_ok());
        let mut other = strides.clone();
        other.client_stride = 1;
        assert!(check_primary_agreement(
            &strides, &strides, &strides, &other, &entries, &entries
        )
        .is_err());
        let mut bad_entries = entries;
        bad_entries.move_entry = 99;
        assert!(check_primary_agreement(
            &strides, &strides, &strides, &strides, &entries, &bad_entries
        )
        .is_err());
        assert!(check_private_inventory(&[1, 2], &[1, 2, 3], true, true).is_ok());
        assert!(check_private_inventory(&[1, 2], &[1], true, true).is_err());
        assert!(check_private_inventory(&[1], &[1], false, true).is_err());
        assert!(check_public_inventory(&[0, 15]).is_ok());
        assert!(check_public_inventory(&[16]).is_err());
    }
}

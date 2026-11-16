// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM primary profile agreement.
//! Port of the cross-interface agreement checks in
//! `src/compat/qvm/primary-profile.ts`
//! (`readQvmPrimaryProfile`): stride/pointer/movement agreement
//! and inventory storage agreement. Profile parsing stays
//! host-bound.

use crate::qvm_primary_player::{
    aligned_word, argument_index, check_entry, layout_strides, ranged_integer, PrimaryInputEntries,
    WeaponSelection,
};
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
/// pointer, movement modes, and the five original entries.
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
    if !is_qagame {
        return Err("primary player services require a qagame ABI".to_string());
    }
    layout_strides(entity_stride, client_stride, allocated, abi_profile)?;
    let client_pointer = aligned_word(client_pointer, entity_stride, 4)?;
    check_movement_modes(movement_modes)?;
    crate::qvm_primary_player::validate_primary_input_entries(image, entries)?;
    Ok(PrimaryInputProfile {
        entity_stride,
        client_stride,
        client_pointer,
        movement_modes,
        intermission: Vec::new(),
        entries: *entries,
    })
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
    if !is_qagame {
        return Err("primary player services require a qagame ABI".to_string());
    }
    layout_strides(entity_stride, client_stride, allocated, abi_profile)?;
    check_entry(image, dispatcher_entry)?;
    check_entry(image, request_entry)?;
    argument_index(request_argument)?;
    crate::qvm_primary_player::validate_weapon_selection_digest(selection, catalog)?;
    crate::qvm_primary_player::validate_drop_ammo_indexing(drop_ammo, selection, client_stride)?;
    crate::qvm_primary_player::validate_weapon_entry_ownership(&[
        dispatcher_entry,
        request_entry,
        equipment_move,
        give_entry,
        drop_entry,
        damage_entry,
        teleport_entry,
    ])?;
    check_entry(image, damage_entry)?;
    check_entry(image, teleport_entry)?;
    check_entry(image, give_entry)?;
    check_entry(image, drop_entry)?;
    Ok(PrimaryWeaponProfile {
        entity_stride,
        client_stride,
        client_pointer: 0,
        max_health: 0,
        persistent_max_health: 0,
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
    if !is_qagame {
        return Err("primary player services require a qagame ABI".to_string());
    }
    layout_strides(entity_stride, client_stride, allocated, abi_profile)?;
    crate::qvm_primary_player::validate_private_combat_field(client_field, entity_stride, abi_profile)?;
    ranged_integer(health_stat, 0, 15)?;
    ranged_integer(team_stat, 0, 15)?;
    ranged_integer(armor_stat, 0, 15)?;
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
        grapple_method: 0,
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

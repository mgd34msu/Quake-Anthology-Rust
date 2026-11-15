// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease pickup profile + builtin primary glue.
//! Port of `compat/q2/rerelease/pickup-profile.ts`
//! (`rereleasePickupProfile`) and the `builtinNativePrimary`
//! assembly in `compat/q2/native-primary.ts`. The client authority
//! check dereferences the caller-supplied retail authority digest.

use crate::native_primary_builtin::{RETAIL_DIGEST, XATRIX_DIGEST};
use crate::native_primary_builtin2::classic_pickup_profile;
use crate::native_primary_profiles::{NativePickupConsumer, NativePickupGrant, NativePrimaryPickups};
use crate::native_primary_reader::GuestSignature;
use crate::rerelease_world::RereleaseWorldProfile;
use crate::native_primary_world::ClassicWorldProfile;

fn sig(params: &[&str], result: &str) -> GuestSignature {
    GuestSignature {
        parameters: params.iter().map(|p| (*p).to_owned()).collect(),
        result: result.to_owned(),
        variadic: false,
    }
}

fn consumers() -> Vec<NativePickupConsumer> {
    vec![NativePickupConsumer {
        entry: 0x666c0,
        signature: sig(&["pointer"], "void"),
        protection: "powered".to_owned(),
    }]
}

/// `rereleasePickupProfile` in
/// `compat/q2/rerelease/pickup-profile.ts` (icon at `0x195320`,
/// `fieldOffset` inputs are caller-supplied layouts).
pub fn rerelease_pickup_profile(
    digest: &str,
    authority_digest: &str,
    inuse_offset: u32,
    spawn_count_offset: u32,
) -> Option<NativePrimaryPickups> {
    if digest != RETAIL_DIGEST || authority_digest != digest {
        return None;
    }
    let grants = vec![
        NativePickupGrant {
            entry: 0x67740,
            recipient: (0x677d4, 0x678e8),
            resource: "regular".to_owned(),
            consumers: Vec::new(),
            supply_kind: None,
            supply_entry: None,
            supply_amount: None,
            supply_ammo_return: None,
            supply_settle: None,
            supply_autoswitch: None,
        },
        NativePickupGrant {
            entry: 0x671e0,
            recipient: (0x67209, 0x67357),
            resource: "inventory".to_owned(),
            consumers: consumers(),
            supply_kind: Some("ammo".to_owned()),
            supply_entry: Some(0x67250),
            supply_amount: Some("rcx".to_owned()),
            supply_ammo_return: None,
            supply_settle: None,
            supply_autoswitch: None,
        },
        NativePickupGrant {
            entry: 0xefd80,
            recipient: (0xefe19, 0xefe31),
            resource: "inventory".to_owned(),
            consumers: consumers(),
            supply_kind: Some("weapon".to_owned()),
            supply_entry: None,
            supply_amount: None,
            supply_ammo_return: Some(0xefeac),
            supply_settle: Some(0xefeb3),
            supply_autoswitch: Some((0xeff20, 0xeff33)),
        },
        NativePickupGrant {
            entry: 0x667b0,
            recipient: (0x667c4, 0x66918),
            resource: "inventory".to_owned(),
            consumers: consumers(),
            supply_kind: None,
            supply_entry: None,
            supply_amount: None,
            supply_ammo_return: None,
            supply_settle: None,
            supply_autoswitch: None,
        },
        NativePickupGrant {
            entry: 0x66960,
            recipient: (0x66974, 0x66ce4),
            resource: "inventory".to_owned(),
            consumers: consumers(),
            supply_kind: None,
            supply_entry: None,
            supply_amount: None,
            supply_ammo_return: None,
            supply_settle: None,
            supply_autoswitch: None,
        },
    ];
    Some(NativePrimaryPickups {
        touch: 0x67be0,
        grant_return: 0x67c95,
        targets_return: 0x67f27,
        touch_signature: sig(&["pointer", "pointer", "pointer", "uint8"], "void"),
        grant_signature: sig(&["pointer", "pointer"], "uint8"),
        grants,
        items_table: 0x195320,
        items_stride: 192,
        items_count: 84,
        items_classname: 8,
        items_pickup: 16,
        entity_item: 0x860,
        entity_count: 0x7b8,
        entity_spawnflags: 0x5f0,
        entity_inuse: inuse_offset,
        entity_inuse_bytes: 1,
        entity_generation: Some(spawn_count_offset),
        time_address: 0x241b28,
        time_storage: "int64-milliseconds".to_owned(),
        supply_client: 0x78,
        supply_inventory: 0xa80,
        supply_flags: 0x7c,
        supply_weapon_flag: 1,
        ammo_entry: 0x670e0,
        ammo_signature: sig(&["pointer", "pointer", "int32"], "uint8"),
        ammo_stop: Some(0x6712e),
        ammo_tag: 0x90,
        ammo_capacities: (0..12).map(|tag| 0xbd0 + tag * 2).collect(),
        ammo_capacity_bytes: 2,
    })
}

/// Edition tag for the `builtinNativePrimary` assembly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrimaryEdition {
    Classic,
    Rerelease,
}

/// `builtinNativePrimary` assembly in
/// `compat/q2/native-primary.ts` (digest+edition dispatch over
/// the built-in profiles; world profiles come from the caller's
/// reader since they are JSON-declared).
pub fn builtin_primary_available(digest: &str, edition: PrimaryEdition) -> bool {
    use crate::native_primary_builtin::native_primary_weapon_profile;
    use crate::native_primary_builtin2::{
        native_primary_command_profile, native_primary_drop_profile,
        native_primary_inventory_profile, native_primary_player_profile,
    };
    let pickups = match edition {
        PrimaryEdition::Classic => classic_pickup_profile(digest),
        PrimaryEdition::Rerelease => rerelease_pickup_profile(digest, digest, 0, 0),
    };
    native_primary_weapon_profile(digest).is_some()
        && native_primary_player_profile(digest).is_some()
        && native_primary_command_profile(digest).is_some()
        && native_primary_inventory_profile(digest).is_some()
        && native_primary_drop_profile(digest).is_some()
        && pickups.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rerelease_pickups() {
        assert!(rerelease_pickup_profile("sha256:unknown", "sha256:unknown", 0, 0).is_none());
        let profile = rerelease_pickup_profile(RETAIL_DIGEST, RETAIL_DIGEST, 88, 92).unwrap();
        assert_eq!(profile.items_count, 84);
        assert_eq!(profile.grants.len(), 5);
        assert_eq!(profile.ammo_capacities.len(), 12);
        assert_eq!(profile.entity_inuse, 88);
    }

    #[test]
    fn builtin_availability() {
        assert!(builtin_primary_available(XATRIX_DIGEST, PrimaryEdition::Classic));
        assert!(builtin_primary_available(RETAIL_DIGEST, PrimaryEdition::Rerelease));
        assert!(!builtin_primary_available("sha256:unknown", PrimaryEdition::Classic));
    }
}

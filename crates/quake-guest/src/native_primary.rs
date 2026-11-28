// SPDX-License-Identifier: GPL-2.0-or-later
//! Native primary service profiles.
//! Port of `src/compat/q2/native-primary.ts` and the
//! `preparedNativePrimary` helper in
//! `src/app/bootstrap/simulation/q2-native-world.ts`: only the
//! known Xatrix classic builds and the rerelease build have a
//! complete native primary service set.

use crate::classic_combat_profile::classic_combat_profile;
use crate::native_primary_player_profile::{native_primary_player_profile, PlayerProfile};
use crate::native_primary_profiles::{
    native_primary_command_profile, native_primary_drop_profile, native_primary_inventory_profile,
    CommandProfile, DropProfile, InventoryProfile, RERELEASE_DIGEST,
};
use crate::native_primary_weapon_profile::{native_primary_weapon_profile, WeaponProfile};
use crate::q2_native_world::Q2NativeWorldKind;

/// Complete native-primary profile for one guest artifact.
#[derive(Clone, Debug, PartialEq)]
pub struct NativePrimaryProfile {
    pub digest: &'static str,
    pub edition: Q2NativeWorldKind,
    pub weapons: WeaponProfile,
    pub player: PlayerProfile,
    pub commands: CommandProfile,
    pub inventory: InventoryProfile,
    pub drop: DropProfile,
    pub world_digest: &'static str,
    pub pickup_digest: &'static str,
}

/// `builtinNativePrimary`.
pub fn builtin_native_primary(
    digest: &str,
    edition: Q2NativeWorldKind,
) -> Option<NativePrimaryProfile> {
    let weapons = native_primary_weapon_profile(digest)?;
    let player = native_primary_player_profile(digest)?;
    let commands = native_primary_command_profile(digest)?;
    let inventory = native_primary_inventory_profile(digest)?;
    let drop = native_primary_drop_profile(digest)?;
    let world_digest = match edition {
        Q2NativeWorldKind::Classic => classic_combat_profile(digest)?.digest,
        Q2NativeWorldKind::Rerelease if digest == RERELEASE_DIGEST => RERELEASE_DIGEST,
        Q2NativeWorldKind::Rerelease => return None,
    };
    let pickup_digest = match edition {
        Q2NativeWorldKind::Classic => classic_combat_profile(digest)?.digest,
        Q2NativeWorldKind::Rerelease if digest == RERELEASE_DIGEST => RERELEASE_DIGEST,
        Q2NativeWorldKind::Rerelease => return None,
    };
    Some(NativePrimaryProfile {
        digest: weapons.digest,
        edition,
        weapons,
        player,
        commands,
        inventory,
        drop,
        world_digest,
        pickup_digest,
    })
}

/// `preparedNativePrimary`: a declared primary wins; otherwise use
/// the built-in profile for the artifact digest and edition.
pub fn prepared_native_primary(
    digest: &str,
    edition: Q2NativeWorldKind,
    primary: Option<NativePrimaryProfile>,
) -> Option<NativePrimaryProfile> {
    primary.or_else(|| builtin_native_primary(digest, edition))
}

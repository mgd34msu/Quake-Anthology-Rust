// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 profiles kernel. Pure core of `src/content/q3/input-profile.ts`,
//! `product-restriction.ts`, and `guest-items.ts`.

/// QVM input profile: strides, movement modes, and entry points.
pub struct QvmInputProfile {
    pub entity_stride: i32,
    pub client_stride: i32,
    pub client_pointer: i32,
    pub movement_normal: i32,
    pub movement_noclip: i32,
    pub movement_freeze: i32,
    pub intermission: (i32, i32),
    pub client_think: i32,
    pub run_client: i32,
    pub client_spawn: i32,
    pub move_entry: i32,
    pub slice: i32,
}

/// LRCTF grapple profile.
pub const LRCTF_PROFILE: QvmInputProfile = QvmInputProfile {
    entity_stride: 856,
    client_stride: 872,
    client_pointer: 516,
    movement_normal: 0,
    movement_noclip: 1,
    movement_freeze: 4,
    intermission: (5, 6),
    client_think: 114858,
    run_client: 114917,
    client_spawn: 125027,
    move_entry: 22369,
    slice: 21620,
};

/// Threewave grapple profile.
pub const THREEWAVE_PROFILE: QvmInputProfile = QvmInputProfile {
    entity_stride: 876,
    client_stride: 944,
    client_pointer: 516,
    movement_normal: 0,
    movement_noclip: 1,
    movement_freeze: 4,
    intermission: (7, 8),
    client_think: 120292,
    run_client: 120383,
    client_spawn: 132015,
    move_entry: 35535,
    slice: 34707,
};

/// Product-id scramble seed.
pub const PRODUCT_ID_SEED: i64 = 5000;
/// Scramble multiplier.
pub const PRODUCT_ID_MULTIPLIER: i64 = 69069;

/// Next scramble seed: imul(69069, seed) + 1 (int32).
pub fn next_scramble_seed(seed: i64) -> i64 {
    ((PRODUCT_ID_MULTIPLIER as i32)
        .wrapping_mul(seed as i32)
        .wrapping_add(1)) as i64
}

/// Guest item layout for the threewave module.
pub const GUEST_LAYOUT_ADDRESS: i32 = 5356;
pub const GUEST_LAYOUT_COUNT: i32 = 49;
pub const GUEST_LAYOUT_STRIDE: i32 = 52;
pub const GUEST_FIELD_CLASSNAME: i32 = 0;
pub const GUEST_FIELD_PICKUPNAME: i32 = 28;
pub const GUEST_FIELD_TYPE: i32 = 36;
pub const GUEST_FIELD_TAG: i32 = 40;
pub const GUEST_WEAPON_TYPE: i32 = 1;
pub const GUEST_AMMO_TYPE: i32 = 2;

/// Base guest weapons include weapons <= 10.
pub fn base_guest_weapon(weapon: i32) -> bool {
    weapon <= 10
}

#[cfg(test)]
mod q3_profiles_tests {
    use super::*;

    #[test]
    fn input_profiles() {
        assert_eq!(LRCTF_PROFILE.entity_stride, 856);
        assert_eq!(LRCTF_PROFILE.client_stride, 872);
        assert_eq!(LRCTF_PROFILE.client_pointer, 516);
        assert_eq!(LRCTF_PROFILE.intermission, (5, 6));
        assert_eq!(LRCTF_PROFILE.client_spawn, 125027);
        assert_eq!(LRCTF_PROFILE.move_entry, 22369);
        assert_eq!(THREEWAVE_PROFILE.entity_stride, 876);
        assert_eq!(THREEWAVE_PROFILE.client_stride, 944);
        assert_eq!(THREEWAVE_PROFILE.intermission, (7, 8));
        assert_eq!(THREEWAVE_PROFILE.run_client, 120383);
    }

    #[test]
    fn scramble_and_guest() {
        assert_eq!(PRODUCT_ID_SEED, 5000);
        assert_eq!(next_scramble_seed(5000), 345_345_001);
        assert_eq!(PRODUCT_ID_MULTIPLIER, 69069);
        assert_eq!(GUEST_LAYOUT_ADDRESS, 5356);
        assert_eq!(GUEST_LAYOUT_COUNT, 49);
        assert_eq!(GUEST_LAYOUT_STRIDE, 52);
        assert_eq!(GUEST_FIELD_PICKUPNAME, 28);
        assert_eq!(GUEST_WEAPON_TYPE, 1);
        assert_eq!(GUEST_AMMO_TYPE, 2);
        assert!(base_guest_weapon(10));
        assert!(!base_guest_weapon(11));
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 QVM input profiles. Pure core of
//! `src/content/q3/input-profile.ts`.

/// Input profile: strides/pointer/modes/entries.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InputProfile {
    pub digest: &'static str,
    pub entity_stride: usize,
    pub client_stride: usize,
    pub client_pointer: usize,
    pub intermission: [i32; 2],
    pub client_think: usize,
    pub run_client: usize,
    pub client_spawn: usize,
    pub movement: usize,
    pub slice: usize,
}
/// LRCTF profile.
pub const LRCTF_PROFILE: InputProfile = InputProfile {
    digest: "lrctf",
    entity_stride: 856,
    client_stride: 872,
    client_pointer: 516,
    intermission: [5, 6],
    client_think: 114858,
    run_client: 114917,
    client_spawn: 125027,
    movement: 22369,
    slice: 21620,
};
/// Threewave profile.
pub const THREEWAVE_PROFILE: InputProfile = InputProfile {
    digest: "threewave",
    entity_stride: 876,
    client_stride: 944,
    client_pointer: 516,
    intermission: [7, 8],
    client_think: 120292,
    run_client: 120383,
    client_spawn: 132015,
    movement: 35535,
    slice: 34707,
};
/// Base guest weapons: weapon <= 10.
pub const BASE_GUEST_MAX_WEAPON: i32 = 10;
/// Base guest filter.
pub fn base_guest(weapon: i32) -> bool {
    weapon <= BASE_GUEST_MAX_WEAPON
}
/// Product-id scramble seed.
pub const PRODUCT_SEED: i32 = 5000;
/// Product-id scramble multiplier.
pub const PRODUCT_MULTIPLIER: i32 = 69069;
/// Product-id step.
pub fn product_step(seed: i32) -> i32 {
    seed.wrapping_mul(PRODUCT_MULTIPLIER).wrapping_add(1)
}
/// Intermission phase for a profile.
pub fn intermission(profile: &InputProfile, phase: i32) -> bool {
    profile.intermission.contains(&phase)
}

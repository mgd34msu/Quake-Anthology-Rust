// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 packet entity kernels. Pure core of
//! `src/content/q3/presentation/entities.ts` (cg_ents.c): channels, light
//! packing, missile directions, and item bob terms.

pub const SOLID_BMODEL: i32 = 0xff_ffff;
pub const CHAN_ITEM: i32 = 4;
pub const CHAN_BODY: i32 = 5;
pub const ENTITYNUM_WORLD: i32 = 1022;
pub const ITEM_SPRITE_RADIUS: f64 = 14.0;
pub const ITEM_BOB_BASE: f64 = 4.0;
pub const ITEM_BOB_SHIFT: f64 = 1000.0;
pub const ITEM_SCALE_BASE: f64 = 0.005;
pub const ITEM_SCALE_STEP: f64 = 0.00001;
pub const SPEAKER_FRAME_STEP: i32 = 100;
pub const SPEAKER_CLIENT_STEP: i32 = 100;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Missile direction: zero deltas fall back to +z.
pub fn missile_direction(delta: [f64; 3], length: f64) -> [f64; 3] {
    if length == 0.0 {
        [0.0, 0.0, 1.0]
    } else {
        [delta[0] / length, delta[1] / length, delta[2] / length]
    }
}

/// Constant-light radius from the packed light word.
pub fn light_radius(light: i32) -> i32 {
    ((light >> 24) & 255) * 4
}

/// Constant-light color channels from the packed light word.
pub fn light_color(light: i32) -> [i32; 3] {
    [light & 255, (light >> 8) & 255, (light >> 16) & 255]
}

/// Item bob scale for an entity number.
pub fn item_scale(entity_number: i32) -> f64 {
    f(ITEM_SCALE_BASE + f(f(entity_number as f64) * f(ITEM_SCALE_STEP)))
}

/// Item bob height offset at a time.
pub fn item_bob(time: i32, entity_number: i32) -> f64 {
    let scale = item_scale(entity_number);
    let phase = f(f((time.wrapping_add(1000)) as f64) * scale);
    f(ITEM_BOB_BASE + f(f(phase.cos()) * 4.0))
}

/// Mover adjustment valid mover range: (0, 1022).
pub fn mover_in_range(mover_num: i32) -> bool {
    mover_num > 0 && mover_num < ENTITYNUM_WORLD
}

/// Speaker reschedule: time + frame*100 plus clientNum*100*crandom.
pub fn speaker_misc_time(time: i32, frame: i32, client_num: i32, crandom: f64) -> i32 {
    let base = time.wrapping_add(frame.wrapping_mul(SPEAKER_FRAME_STEP));
    f(f(base as f64) + f(f(client_num.wrapping_mul(SPEAKER_CLIENT_STEP) as f64) * crandom)) as i32
}

#[cfg(test)]
mod q3_entities_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(SOLID_BMODEL, 0xffffff);
        assert_eq!(CHAN_ITEM, 4);
        assert_eq!(CHAN_BODY, 5);
        assert_eq!(ENTITYNUM_WORLD, 1022);
        assert_eq!(ITEM_SPRITE_RADIUS, 14.0);
    }

    #[test]
    fn packed() {
        assert_eq!(missile_direction([0.0, 0.0, 5.0], 5.0), [0.0, 0.0, 1.0]);
        assert_eq!(missile_direction([0.0, 0.0, 0.0], 0.0), [0.0, 0.0, 1.0]);
        assert_eq!(missile_direction([3.0, 4.0, 0.0], 5.0), [0.6, 0.8, 0.0]);
        let light: i32 = (50 << 24) | (30 << 16) | (20 << 8) | 10;
        assert_eq!(light_radius(light), 200);
        assert_eq!(light_color(light), [10, 20, 30]);
        assert!(mover_in_range(1));
        assert!(!mover_in_range(0));
        assert!(!mover_in_range(1022));
        assert_eq!(speaker_misc_time(1000, 2, 5, 0.0), 1200);
        assert_eq!(speaker_misc_time(1000, 0, 10, 1.0), 2000);
        let bob = item_bob(0, 0);
        assert!((0.0..=8.0).contains(&bob));
        assert_eq!(item_scale(0), f(0.005));
    }
}

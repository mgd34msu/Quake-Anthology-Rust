// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 target kernels. Pure core of
//! `src/content/q3/base/game/targets.ts`: masks, MOD constants, speaker
//! paths, delay scheduling, laser and push parameters.

pub const CS_LOCATIONS: i32 = 608;
pub const MASK_TARGET_LASER: i32 = 0x1 | 0x200_0000 | 0x400_0000;
pub const MOD_TELEFRAG: i32 = 18;
pub const MOD_TARGET_LASER: i32 = 21;
pub const LASER_LENGTH: f64 = 2048.0;
pub const LASER_THINK: i32 = 100;
pub const LOCATION_THINK: i32 = 200;
pub const KILL_DAMAGE: i32 = 100_000;
pub const FLY_SOUND_DEBOUNCE: i32 = 1500;
pub const PUSH_DEFAULT_SPEED: f64 = 1000.0;
pub const SPEAKER_PATH_MAX: usize = 64;
pub const JUMPPAD_SOUND: &str = "sound/world/jumppad.wav";
pub const WINDFLY_SOUND: &str = "sound/misc/windfly.wav";

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Float32 schedule: time + fround(seconds) * 1000, int-truncated.
pub fn float_schedule(time: i32, seconds: f64) -> i32 {
    let milliseconds = f(f(seconds) * 1000.0);
    (f(time as f64) + milliseconds) as i32
}

/// Target delay variance: random * crandom (float32 chained).
pub fn delay_variance(random: f64, crandom: f64) -> f64 {
    f(f(random) * crandom)
}

/// Speaker sound path: append .wav unless present, capped at 64 chars.
pub fn speaker_sound_path(noise: &str) -> String {
    let path = if noise.contains(".wav") {
        noise.to_string()
    } else {
        format!("{}.wav", noise)
    };
    path.chars().take(SPEAKER_PATH_MAX).collect()
}

/// Speaker frame/clientNum packing: wait*10 and random*10, int-truncated.
pub fn speaker_frame(wait: f64) -> i32 {
    f(wait * 10.0) as i32
}
pub fn speaker_client_num(random: f64) -> i32 {
    f(random * 10.0) as i32
}

/// Target delay default: delay key wins, else wait default 1, zero becomes 1.
pub fn target_delay_wait(delay_present: bool, delay: f64, wait: f64) -> f64 {
    let mut value = if delay_present { delay } else { wait };
    if value == 0.0 {
        value = 1.0;
    }
    value
}

/// Target score default count.
pub fn target_score_count(count: i32) -> i32 {
    if count == 0 {
        1
    } else {
        count
    }
}

/// Target push default speed.
pub fn push_speed(speed: f64) -> f64 {
    if speed == 0.0 {
        PUSH_DEFAULT_SPEED
    } else {
        speed
    }
}

/// Laser target-center blend: origin + 0.5*mins + 0.5*maxs per axis.
pub fn laser_center(origin: [f64; 3], mins: [f64; 3], maxs: [f64; 3]) -> [f64; 3] {
    [
        origin[0] + 0.5 * mins[0] + 0.5 * maxs[0],
        origin[1] + 0.5 * mins[1] + 0.5 * maxs[1],
        origin[2] + 0.5 * mins[2] + 0.5 * maxs[2],
    ]
}

#[cfg(test)]
mod q3_targets_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(CS_LOCATIONS, 608);
        assert_eq!(MASK_TARGET_LASER, 0x1 | 0x2000000 | 0x4000000);
        assert_eq!(MOD_TELEFRAG, 18);
        assert_eq!(MOD_TARGET_LASER, 21);
        assert_eq!(LASER_LENGTH, 2048.0);
        assert_eq!(LASER_THINK, 100);
        assert_eq!(LOCATION_THINK, 200);
        assert_eq!(KILL_DAMAGE, 100_000);
        assert_eq!(FLY_SOUND_DEBOUNCE, 1500);
        assert_eq!(PUSH_DEFAULT_SPEED, 1000.0);
    }

    #[test]
    fn schedules_and_paths() {
        assert_eq!(float_schedule(1000, 1.5), 2500);
        assert_eq!(float_schedule(0, 0.5), 500);
        assert_eq!(delay_variance(2.0, 0.5), 1.0);
        assert_eq!(speaker_sound_path("ambience/demo"), "ambience/demo.wav");
        assert_eq!(speaker_sound_path("a/b.wav"), "a/b.wav");
        let long = "x".repeat(100);
        assert_eq!(speaker_sound_path(&long).len(), 64);
        assert_eq!(speaker_frame(2.5), 25);
        assert_eq!(speaker_client_num(1.5), 15);
        assert_eq!(target_delay_wait(true, 3.0, 1.0), 3.0);
        assert_eq!(target_delay_wait(false, 0.0, 0.0), 1.0);
        assert_eq!(target_delay_wait(false, 0.0, 2.0), 2.0);
        assert_eq!(target_score_count(0), 1);
        assert_eq!(target_score_count(5), 5);
        assert_eq!(push_speed(0.0), 1000.0);
        assert_eq!(push_speed(250.0), 250.0);
        assert_eq!(
            laser_center([0.0, 0.0, 0.0], [-8.0, -8.0, 0.0], [8.0, 8.0, 16.0]),
            [0.0, 0.0, 8.0]
        );
        assert_eq!(JUMPPAD_SOUND, "sound/world/jumppad.wav");
        assert_eq!(WINDFLY_SOUND, "sound/misc/windfly.wav");
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 character resources. Pure core of
//! `src/content/q2/base/player/resources.ts`, `landmarks.ts`.

/// Character precache sounds (39).
pub const CHARACTER_SOUNDS: [&str; 39] = [
    "*death1.wav",
    "*death2.wav",
    "*death3.wav",
    "*death4.wav",
    "*fall1.wav",
    "*fall2.wav",
    "*gurp1.wav",
    "*gurp2.wav",
    "*jump1.wav",
    "*pain25_1.wav",
    "*pain25_2.wav",
    "*pain50_1.wav",
    "*pain50_2.wav",
    "*pain75_1.wav",
    "*pain75_2.wav",
    "*pain100_1.wav",
    "*pain100_2.wav",
    "player/fry.wav",
    "player/lava1.wav",
    "player/lava2.wav",
    "player/lava_in.wav",
    "player/burn1.wav",
    "player/burn2.wav",
    "player/drown1.wav",
    "player/gasp1.wav",
    "player/gasp2.wav",
    "player/watr_in.wav",
    "player/watr_out.wav",
    "player/watr_un.wav",
    "player/u_breath1.wav",
    "player/u_breath2.wav",
    "player/land1.wav",
    "misc/udeath.wav",
    "misc/h2ohit1.wav",
    "world/land.wav",
    "player/step1.wav",
    "player/step2.wav",
    "player/step3.wav",
    "player/step4.wav",
];
/// Character gib models.
pub const GIB_BASES: [&str; 7] = ["sm_meat", "arm", "bone", "bone2", "chest", "skull", "head2"];

/// Gib model path.
pub fn gib_model(name: &str) -> String {
    format!("models/objects/gibs/{name}/tris.md2")
}
/// Is a gib base.
pub fn is_gib(name: &str) -> bool {
    GIB_BASES.contains(&name)
}
/// Character sound valid.
pub fn sound_valid(name: &str) -> bool {
    CHARACTER_SOUNDS.contains(&name)
}
/// Rotate a landmark vector: pitch on x, roll on z, yaw on y (degrees).
pub fn rotate_landmark(vector: [f64; 3], angles: [f64; 3]) -> [f64; 3] {
    let pitch = angles[0] * std::f64::consts::PI / 180.0;
    let roll = angles[2] * std::f64::consts::PI / 180.0;
    let yaw = angles[1] * std::f64::consts::PI / 180.0;
    let x = [
        vector[0],
        vector[1] * pitch.cos() - vector[2] * pitch.sin(),
        vector[1] * pitch.sin() + vector[2] * pitch.cos(),
    ];
    let y = [
        x[0] * roll.cos() + x[2] * roll.sin(),
        x[1],
        -x[0] * roll.sin() + x[2] * roll.cos(),
    ];
    [
        y[0] * yaw.cos() - y[1] * yaw.sin(),
        y[0] * yaw.sin() + y[1] * yaw.cos(),
        y[2],
    ]
}

#[cfg(test)]
mod q2_character_resources_tests {
    use super::*;

    #[test]
    fn sounds() {
        assert_eq!(CHARACTER_SOUNDS.len(), 39);
        assert_eq!(CHARACTER_SOUNDS[0], "*death1.wav");
        assert_eq!(CHARACTER_SOUNDS[38], "player/step4.wav");
        assert!(sound_valid("player/lava1.wav"));
        assert!(!sound_valid("player/fry2.wav"));
        assert_eq!(GIB_BASES.len(), 7);
        assert_eq!(gib_model("arm"), "models/objects/gibs/arm/tris.md2");
        assert!(is_gib("skull"));
        assert!(!is_gib("head"));
    }

    #[test]
    fn rotate() {
        let origin = rotate_landmark([1.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
        assert_eq!(origin, [1.0, 0.0, 0.0]);
        let yaw90 = rotate_landmark([1.0, 0.0, 0.0], [0.0, 90.0, 0.0]);
        assert!(yaw90[0].abs() < 1e-12);
        assert!((yaw90[1] - 1.0).abs() < 1e-12);
    }
}

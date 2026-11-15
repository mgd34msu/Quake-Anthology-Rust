// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 character resources. Port of
//! `src/content/q2/base/player/resources.ts`: the SP_worldspawn precache
//! tables for player environment/death callbacks.

/// Player sounds: deaths, falls, pain levels, hazards, footsteps.
pub const Q2_CHARACTER_SOUNDS: [&str; 39] = [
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

/// Player gib models.
pub const Q2_CHARACTER_MODELS: [&str; 7] = [
    "models/objects/gibs/sm_meat/tris.md2",
    "models/objects/gibs/arm/tris.md2",
    "models/objects/gibs/bone/tris.md2",
    "models/objects/gibs/bone2/tris.md2",
    "models/objects/gibs/chest/tris.md2",
    "models/objects/gibs/skull/tris.md2",
    "models/objects/gibs/head2/tris.md2",
];

/// Number of sound precaches.
pub fn sound_count() -> usize {
    Q2_CHARACTER_SOUNDS
        .iter()
        .filter(|name| !name.is_empty())
        .count()
}

/// Model precache count.
pub fn model_count() -> usize {
    Q2_CHARACTER_MODELS.len()
}

#[cfg(test)]
mod q2_resources_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(sound_count(), 39);
        assert_eq!(model_count(), 7);
        assert_eq!(Q2_CHARACTER_SOUNDS[0], "*death1.wav");
        assert_eq!(Q2_CHARACTER_SOUNDS[8], "*jump1.wav");
        assert_eq!(Q2_CHARACTER_SOUNDS[9], "*pain25_1.wav");
        assert_eq!(Q2_CHARACTER_SOUNDS[16], "*pain100_2.wav");
        assert_eq!(Q2_CHARACTER_SOUNDS[34], "world/land.wav");
        assert_eq!(Q2_CHARACTER_SOUNDS[35], "player/step1.wav");
        assert_eq!(
            Q2_CHARACTER_MODELS[0],
            "models/objects/gibs/sm_meat/tris.md2"
        );
        assert_eq!(Q2_CHARACTER_MODELS[6], "models/objects/gibs/head2/tris.md2");
    }
}

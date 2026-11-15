// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 weapon model grip attachments.
//! Generated from `src/content/q2/foundation/weapon-attachments.ts` (
//! digest tables + `ModelTransform` carriers); do not edit by hand.

/// Q2 weapon grip transform (origin + 3x3 axis, scale always 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GripTransform {
    pub origin: [f64; 3],
    pub axis: [[f64; 3]; 3],
}

/// Model attachment definition (`ModelAttachmentDefinition`).
#[derive(Clone, Debug, PartialEq)]
pub struct AttachmentDefinition {
    pub digest: &'static str,
    pub reference_frame: u32,
    pub vertices: [u32; 3],
    pub grip: GripTransform,
}

/// Grip `female`.
pub const GRIP_FEMALE: GripTransform = GripTransform {
    origin: [1.5657100677490234, -5.886165618896484, 1.9254425764083862],
    axis: [[0.9919583797454834, 0.036155037581920624, -0.12129008769989014], [-0.03602835536003113, 0.9993454813957214, 0.003238283796235919], [0.12132780998945236, 0.0011576636461541057, 0.992611825466156]],
};

/// Grip `femaleClassic`.
pub const GRIP_FEMALE_CLASSIC: GripTransform = GripTransform {
    origin: [1.8566161394119263, -5.973968029022217, 2.301879405975342],
    axis: [[0.99488365650177, 0.030664639547467232, -0.09626106172800064], [-0.013402743265032768, 0.9844618439674377, 0.17508633434772491], [0.10013430565595627, -0.17290037870407104, 0.9798359870910645]],
};

/// Grip `femaleGrenadesJoint`.
pub const GRIP_FEMALE_GRENADES_JOINT: GripTransform = GripTransform {
    origin: [3.9060494899749756, 6.173057556152344, -0.7284660339355469],
    axis: [[-5.21540641784668e-08, 0.9999999403953552, 1.2773671187460423e-07], [-6.984919309616089e-09, 5.6315911933779716e-08, -1.0], [-1.0, -7.450580596923828e-09, -5.51808625459671e-08]],
};

/// Grip `femaleJoint`.
pub const GRIP_FEMALE_JOINT: GripTransform = GripTransform {
    origin: [3.9060494899749756, 6.173057556152344, -0.7284674644470215],
    axis: [[-7.450580596923828e-09, 1.0, 5.820766091346741e-11], [0.0, 4.132743924856186e-09, -1.0], [-1.0, -7.450580596923828e-09, 0.0]],
};

/// Grip `male`.
pub const GRIP_MALE: GripTransform = GripTransform {
    origin: [-2.5316379070281982, -9.270092010498047, 4.795251846313477],
    axis: [[0.9701912999153137, -0.16778743267059326, -0.17486034333705902], [0.16538193821907043, 0.9858221411705017, -0.02834496460855007], [0.17713716626167297, -0.0014186727348715067, 0.9841850996017456]],
};

/// Grip `maleClassic`.
pub const GRIP_MALE_CLASSIC: GripTransform = GripTransform {
    origin: [-2.198841094970703, -9.209379196166992, 5.1354217529296875],
    axis: [[0.9739808440208435, -0.16668719053268433, -0.15354691445827484], [0.12157008051872253, 0.9560694098472595, -0.26674318313598633], [0.19126416742801666, 0.24113602936267853, 0.9514575004577637]],
};

/// Grip `maleGrenadesJoint`.
pub const GRIP_MALE_GRENADES_JOINT: GripTransform = GripTransform {
    origin: [3.6707301139831543, 6.094974040985107, 0.8551921844482422],
    axis: [[-2.9802322387695312e-08, 1.0, 7.310882210731506e-08], [-5.587935447692871e-09, 3.213062882423401e-08, -0.9999999403953552], [-0.9999999403953552, 0.0, -3.3527612686157227e-08]],
};

/// Grip `maleJoint`.
pub const GRIP_MALE_JOINT: GripTransform = GripTransform {
    origin: [3.670729637145996, 6.094974517822266, 0.8551912307739258],
    axis: [[0.0, 1.0, -9.313225746154785e-09], [-1.862645149230957e-09, 2.3283064365386963e-09, -1.0], [-1.0, 0.0, 0.0]],
};

/// Weapon attachment definitions by content digest.
pub const WEAPON_ATTACHMENTS: &[(&str, [u32; 3], GripTransform)] = &[
    ("sha256:32e4effc4d859237a6b0fbd5ebd2c0854f4705fb3baa577dc63f7f47d1e60e44", [0, 23, 24], GRIP_MALE),
    ("sha256:e66e9297814dadc07f949f4f5a6e2df8595e63391ca048656157c0cf7d91da17", [13, 16, 97], GRIP_MALE),
    ("sha256:ae8330db3742a3c89e240027e5fde1805305937f3a8c9afabb6e2a81b3c0230f", [36, 37, 66], GRIP_MALE),
    ("sha256:d7218a9f908d5cdf5686224bde01a4168c7660c0c634cc4ad7c4d36f4655fa46", [37, 42, 57], GRIP_MALE),
    ("sha256:d14e6475d4bbe7fb9db312c98d60b83b940cfe5b8eeb963575fce523e992f6a9", [68, 71, 85], GRIP_MALE),
    ("sha256:f74348a1ceb113f0622337ec098ac014ab6c3c3c12d67469773795a462f27c29", [41, 67, 68], GRIP_MALE),
    ("sha256:645ab70efa2aa6b1dbe83f822dc9abb4c1b86a67c64ddd5bacf88a68d3cf209f", [42, 69, 79], GRIP_MALE),
    ("sha256:e71f1871813276ee8cb8849b1a83170f9bb0a016b6b7fc185599dc71eede65d8", [8, 44, 55], GRIP_MALE),
    ("sha256:1abd354dbe844d97761a4fad9f7e9b848df25300e39aa8e241e171488f3e42d7", [82, 93, 110], GRIP_MALE),
    ("sha256:6aba815fe8748f6333b7ff80f896d4fc976c4de7003eb1b50dcf35d5d84354c6", [7, 23, 34], GRIP_MALE),
    ("sha256:4a052927e34237e69391cd9fb98e868726cb19b9bcf63c24bae12108f5d3b929", [8, 102, 106], GRIP_MALE),
    ("sha256:56d164f5046f6b83b620713d2d6384c581edf8e8e5beeecd0109d2ff2ebfd1f1", [22, 57, 64], GRIP_MALE),
    ("sha256:d6df8f529b2fe188258e043475fff8d0f78c2a7834377155c7838a7ba4159cd6", [14, 30, 35], GRIP_MALE),
    ("sha256:0090cbf7d7712ecc1715b83a07665adfb438cbf2d206b17b0e22ffc140d382f8", [6, 198, 207], GRIP_MALE),
    ("sha256:bf2eee4f3d5ba00da87e6dbc229c1c7492de339fcb5e8a78fa9e196a89b3b9a8", [25, 29, 90], GRIP_MALE),
    ("sha256:73f67c7af2853aed67b94ecda07c8a48bcc5f2452423439a6c0a1b56f355659b", [13, 16, 97], GRIP_MALE),
    ("sha256:9823b9ccc3803f956ed182e77dba420b07fa439996773be65281834bea93dd1a", [36, 37, 66], GRIP_MALE),
    ("sha256:e2149301a4e8cb0d23f7615abc4372dc8e862b932cb6c66270d769344bfccb46", [37, 42, 57], GRIP_MALE),
    ("sha256:9070c3608064899cd0e793b1569be3d203e9132c33d11d550d9d193fe7a89951", [82, 93, 110], GRIP_MALE),
    ("sha256:6966853fb42a452e9d7d64165265f6f714429d497115a746dacdda51fbb6d8ce", [41, 67, 68], GRIP_MALE),
    ("sha256:e389c40788620e9845c55deb3aff742f5a4460db2f4a93defb7e3858f45ebf74", [41, 69, 81], GRIP_MALE),
    ("sha256:414a0ea1504c149bf046668fa634eb0303964ede042bf7420a63e9bd935520ba", [8, 44, 55], GRIP_MALE),
    ("sha256:0c915db364d5b054443cce87acf9819b8dd320009bba439a88b6191f11f3d7dc", [82, 93, 110], GRIP_MALE),
    ("sha256:d8929d1cd5e6cb8ce16410bf53cdd2dfe19721105c4cff17ea445c9b487e28da", [7, 23, 34], GRIP_MALE),
    ("sha256:467995c58f1fc5377a53549a80c756ea52acec6c619442eefbfab5d5b2b5b5d0", [8, 102, 106], GRIP_MALE),
    ("sha256:5808e32c6c2d1c48344b8235973234fecbdf345e93ddef9b08607ec44c0a54b5", [22, 57, 64], GRIP_MALE),
    ("sha256:8d1684ad6391d5f93f4990ff18f9e862c5ccea33610cb6e77a80eba227fc3fd1", [0, 11, 29], GRIP_FEMALE),
    ("sha256:62489b3793e6f754bccfe4638eb9a6c530c6341a13d10ffee05de84c43f606d1", [3, 67, 94], GRIP_FEMALE),
    ("sha256:ffe43152810fb211fcc4ed41270fd590c275e8d72dacd77a587f87b4ac64c636", [2, 8, 39], GRIP_FEMALE),
    ("sha256:50ff1ccca45c74a5fbfce1b7750c0a44443be18ada7bf5d3da551f3d91d13689", [7, 29, 33], GRIP_FEMALE),
    ("sha256:156e3e14c7a2d269934ad64779564ef866a59dd36f36ec402bf5d7d45f1ebded", [7, 21, 51], GRIP_FEMALE),
    ("sha256:51ac2040388da250bfc471038ab9f20b8c05c9fb977b2d749b6113e51d36fa24", [2, 8, 39], GRIP_FEMALE),
    ("sha256:c67fe7cb4f755cac86783ed7c60c83313fe37dfd2790febd7a84e9e243d72fa4", [7, 29, 33], GRIP_FEMALE),
    ("sha256:4ada1e8d6874644cccb6f6d68a5016209a7a1b1009a1a9b417c1efb83c194075", [7, 21, 51], GRIP_FEMALE),
];

/// `q2WeaponAttachment`: definition for a content digest.
pub fn q2_weapon_attachment(digest: &str) -> Option<AttachmentDefinition> {
    WEAPON_ATTACHMENTS.iter().copied().find(|(entry, _, _)| *entry == digest).map(
        |(entry, vertices, grip)| AttachmentDefinition {
            digest: entry,
            reference_frame: 0,
            vertices,
            grip,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attachments_lookup() {
        assert!(WEAPON_ATTACHMENTS.len() >= 30);
        assert!(q2_weapon_attachment("sha256:none").is_none());
        let known = q2_weapon_attachment(WEAPON_ATTACHMENTS[0].0).unwrap();
        assert_eq!(known.vertices, WEAPON_ATTACHMENTS[0].1);
    }
}

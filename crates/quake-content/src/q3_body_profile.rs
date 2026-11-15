// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 cgame body profile kernels. Pure core of
//! `src/content/q3/presentation/cgame-body-profile.ts`: the two verified
//! artifact body-submission tables keyed by digest.

pub const DIGEST_BASEQ3: &str =
    "sha256:a4744482c9b93852cc71f4d7ce03b3e4337e5d89844d27d272c2c16d74df07fa";
pub const DIGEST_MISSIONPACK: &str =
    "sha256:14858804fb98609ed8b3b3c3b825f0a7cb544063f7e43735c884cd5e4a51157c";
pub const PROFILE_VERSION: i32 = 1;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyPart {
    pub call: i32,
    pub part: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyProfile {
    pub entries: &'static [i32],
    pub player: i32,
    pub entry: i32,
    pub entity_argument: i32,
    pub state_argument: i32,
    pub shader_offset: i32,
    pub parts: &'static [BodyPart],
}

pub const BASEQ3_PROFILE: BodyProfile = BodyProfile {
    entries: &[
        45608, 81284, 46022, 47069, 47502, 47708, 47822, 48149, 47699, 45882, 45800,
    ],
    player: 81284,
    entry: 80824,
    entity_argument: 0,
    state_argument: 1,
    shader_offset: 112,
    parts: &[
        BodyPart {
            call: 82085,
            part: "lower",
        },
        BodyPart {
            call: 82484,
            part: "upper",
        },
        BodyPart {
            call: 82781,
            part: "head",
        },
    ],
};

pub const MISSIONPACK_PROFILE: BodyProfile = BodyProfile {
    entries: &[
        36612, 62937, 36804, 38561, 39712, 39826, 39870, 39534, 40520,
    ],
    player: 62937,
    entry: 61925,
    entity_argument: 0,
    state_argument: 1,
    shader_offset: 112,
    parts: &[
        BodyPart {
            call: 63314,
            part: "lower",
        },
        BodyPart {
            call: 63546,
            part: "upper",
        },
        BodyPart {
            call: 63772,
            part: "head",
        },
    ],
};

/// Body profile lookup by artifact digest.
pub fn body_profile(digest: &str) -> Option<BodyProfile> {
    if digest == DIGEST_BASEQ3 {
        Some(BASEQ3_PROFILE)
    } else if digest == DIGEST_MISSIONPACK {
        Some(MISSIONPACK_PROFILE)
    } else {
        None
    }
}

/// Whether an entry is the player submission.
pub fn is_player_entry(profile: &BodyProfile, entry: i32) -> bool {
    entry == profile.player
}

#[cfg(test)]
mod q3_body_profile_tests {
    use super::*;

    #[test]
    fn profiles() {
        assert_eq!(PROFILE_VERSION, 1);
        let base = body_profile(DIGEST_BASEQ3).unwrap();
        assert_eq!(base.entries.len(), 11);
        assert_eq!(base.player, 81284);
        assert_eq!(base.entry, 80824);
        assert_eq!(base.parts.len(), 3);
        assert_eq!(base.parts[0].part, "lower");
        let mission = body_profile(DIGEST_MISSIONPACK).unwrap();
        assert_eq!(mission.entries.len(), 9);
        assert_eq!(mission.player, 62937);
        assert_eq!(mission.entry, 61925);
        assert_eq!(base.shader_offset, 112);
        assert_eq!(body_profile("sha256:unknown"), None);
        assert!(is_player_entry(&base, 81284));
        assert!(!is_player_entry(&base, 45608));
        assert!(is_player_entry(&mission, 62937));
    }
}

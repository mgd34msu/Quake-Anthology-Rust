// SPDX-License-Identifier: GPL-2.0-or-later
//! Native primary player profiles.
//! Port of `src/compat/q2/native-primary-player-profile.ts`
//! (`nativePrimaryPlayerProfile`).

/// Player profile offsets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativePrimaryPlayerProfile {
    pub digest: String,
    pub score: i32,
    pub teams: Vec<(String, String, Vec<String>)>,
    pub spawn: i32,
    pub objectives: Option<i32>,
    pub command_angles: i32,
    pub velocity: i32,
    pub forward: Option<i32>,
}

/// Xatrix combat profile digests.
pub const XATRIX_1998_DIGEST: &str =
    "sha256:0b0d119ea9ed1abbce02f32fe1243bcb69457d10a34a49b775c473210bcb65a3";
pub const XATRIX_DIGEST: &str =
    "sha256:8187df3fd5b4d435d8227434d3351aad2b47e546236403e52adcd4d275810c45";
pub const ROGUE_DIGEST: &str =
    "sha256:045d49c53722d9b922caf14f168dd28a97d4c514a6e443a3140560f8668baccd";

/// Resolve a native primary player profile by content digest.
///
/// 1998 retail Xatrix DLL (0b0d119e): resp.score 0xd80 and resp.cmd_angles
/// 0xd84 (no resp.spectator in this build), SelectSpawnPoint at 0x307e0.
pub fn native_primary_player_profile(digest: &str) -> Option<NativePrimaryPlayerProfile> {
    match digest {
        XATRIX_1998_DIGEST => Some(NativePrimaryPlayerProfile {
            digest: digest.to_string(),
            score: 0xd80,
            teams: Vec::new(),
            spawn: 0x307e0,
            objectives: None,
            command_angles: 0xd84,
            velocity: 0x178,
            forward: None,
        }),
        XATRIX_DIGEST => Some(NativePrimaryPlayerProfile {
            digest: digest.to_string(),
            score: 0xd88,
            teams: Vec::new(),
            spawn: 0x312a0,
            objectives: None,
            command_angles: 0xd8c,
            velocity: 0x178,
            forward: None,
        }),
        ROGUE_DIGEST => Some(NativePrimaryPlayerProfile {
            digest: digest.to_string(),
            score: 0x17c8,
            teams: vec![
                (
                    "q2:1".to_string(),
                    "team:red".to_string(),
                    vec!["team".to_string(), "red".to_string()],
                ),
                (
                    "q2:2".to_string(),
                    "team:blue".to_string(),
                    vec!["team".to_string(), "blue".to_string()],
                ),
            ],
            spawn: 0xd9050,
            objectives: Some(0x11eb10),
            command_angles: 0x17cc,
            velocity: 0x694,
            forward: Some(0x19a4),
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xatrix_1998_profile() {
        let profile = native_primary_player_profile(XATRIX_1998_DIGEST).unwrap();
        assert_eq!(profile.score, 0xd80);
        assert_eq!(profile.command_angles, 0xd84);
        assert_eq!(profile.spawn, 0x307e0);
        assert_eq!(profile.velocity, 0x178);
        assert!(profile.teams.is_empty());
        assert_eq!(profile.objectives, None);
        assert_eq!(profile.forward, None);
    }

    #[test]
    fn xatrix_profile() {
        let profile = native_primary_player_profile(XATRIX_DIGEST).unwrap();
        assert_eq!(profile.score, 0xd88);
        assert_eq!(profile.command_angles, 0xd8c);
        assert_eq!(profile.spawn, 0x312a0);
    }

    #[test]
    fn rogue_profile() {
        let profile = native_primary_player_profile(ROGUE_DIGEST).unwrap();
        assert_eq!(profile.score, 0x17c8);
        assert_eq!(profile.teams.len(), 2);
        assert_eq!(profile.spawn, 0xd9050);
        assert_eq!(profile.objectives, Some(0x11eb10));
        assert_eq!(profile.forward, Some(0x19a4));
    }

    #[test]
    fn unknown_digest_has_no_profile() {
        assert_eq!(
            native_primary_player_profile("sha256:deadbeef"),
            None
        );
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Native primary player profiles.
//! Pure digest-gated data of `src/compat/q2/native-primary-player-profile.ts`:
//! per-build resp offsets, spawn entries, and client pose fields.

/// Digest of the 1998 retail Xatrix DLL (0b0d119e).
pub const XATRIX_1998_DIGEST: &str = "sha256:0b0d119ea9ed1abbce02f32fe1243bcb69457d10a34a49b775c473210bcb65a3";
/// Digest of the later Xatrix DLL (8187df3f).
pub const XATRIX_DIGEST: &str = "sha256:8187df3fd5b4d435d8227434d3351aad2b47e546236403e52adcd4d275810c45";
/// Digest of the 2022 rerelease build with the team/objective layout.
pub const RERELEASE_TEAMS_DIGEST: &str = "sha256:045d49c53722d9b922caf14f168dd28a97d4c514a6e443a3140560f8668baccd";

/// Team entry.
#[derive(Clone, Debug, PartialEq)]
pub struct TeamEntry {
    pub source: String,
    pub team: String,
    pub arguments: Vec<String>,
}

/// Objectives declaration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Objectives {
    None,
    Entry { entry: i64 },
}

/// Player profile.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerProfile {
    pub digest: &'static str,
    pub match_score: Option<i64>,
    pub teams: Vec<TeamEntry>,
    pub spawn: i64,
    pub objectives: Objectives,
    pub command_angles: i64,
    pub velocity: i64,
    pub forward: Option<i64>,
}

/// `nativePrimaryPlayerProfile`.
pub fn native_primary_player_profile(digest: &str) -> Option<PlayerProfile> {
    let digest: &'static str = match digest {
        XATRIX_1998_DIGEST => XATRIX_1998_DIGEST,
        XATRIX_DIGEST => XATRIX_DIGEST,
        RERELEASE_TEAMS_DIGEST => RERELEASE_TEAMS_DIGEST,
        _ => return None,
    };
    match digest {
        XATRIX_1998_DIGEST => Some(PlayerProfile {
            digest,
            match_score: Some(0xd80),
            teams: vec![],
            spawn: 0x307e0,
            objectives: Objectives::None,
            command_angles: 0xd84,
            velocity: 0x178,
            forward: None,
        }),
        XATRIX_DIGEST => Some(PlayerProfile {
            digest,
            match_score: Some(0xd88),
            teams: vec![],
            spawn: 0x312a0,
            objectives: Objectives::None,
            command_angles: 0xd8c,
            velocity: 0x178,
            forward: None,
        }),
        RERELEASE_TEAMS_DIGEST => Some(PlayerProfile {
            digest,
            match_score: Some(0x17c8),
            teams: vec![
                TeamEntry { source: "q2:1".to_string(), team: "team:red".to_string(), arguments: vec!["team".to_string(), "red".to_string()] },
                TeamEntry { source: "q2:2".to_string(), team: "team:blue".to_string(), arguments: vec!["team".to_string(), "blue".to_string()] },
            ],
            spawn: 0xd9050,
            objectives: Objectives::Entry { entry: 0x11eb10 },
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
    fn xatrix_offsets_differ_between_builds() {
        let older = native_primary_player_profile(XATRIX_1998_DIGEST).unwrap();
        let newer = native_primary_player_profile(XATRIX_DIGEST).unwrap();
        assert_eq!(older.match_score, Some(0xd80));
        assert_eq!(older.command_angles, 0xd84);
        assert_eq!(newer.match_score, Some(0xd88));
        assert_eq!(newer.command_angles, 0xd8c);
        assert_eq!(older.objectives, Objectives::None);
        assert_eq!(newer.forward, None);
    }

    #[test]
    fn rerelease_teams_layout() {
        let profile = native_primary_player_profile(RERELEASE_TEAMS_DIGEST).unwrap();
        assert_eq!(profile.match_score, Some(0x17c8));
        assert_eq!(profile.teams.len(), 2);
        assert_eq!(profile.teams[0].team, "team:red");
        assert_eq!(profile.teams[1].arguments, vec!["team".to_string(), "blue".to_string()]);
        assert_eq!(profile.objectives, Objectives::Entry { entry: 0x11eb10 });
        assert_eq!(profile.forward, Some(0x19a4));
    }

    #[test]
    fn unknown_digest_has_no_profile() {
        assert_eq!(native_primary_player_profile("sha256:0000000000000000000000000000000000000000000000000000000000000000"), None);
    }
}

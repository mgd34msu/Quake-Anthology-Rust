// SPDX-License-Identifier: GPL-2.0-or-later
//! Server-definition selection routing.
//! Port of the dispatch core of `src/settings/server/selection.ts`
//! (`serverDefinitionsForSelection`): only collections with an installed
//! source consumer are admitted. Definition bodies stay in their owners.

use quake_core::server_q2_owner::{collection_ids, ServerCollection};

use crate::q1_match_settings::Q1MatchProgram;

/// Selection routing outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum ServerSelectionKind {
    Q1(Q1MatchProgram),
    Q2 {
        collections: Vec<ServerCollection>,
        rerelease: bool,
    },
    Q3 {
        missionpack: bool,
        combat: bool,
    },
    None,
}

/// `serverDefinitionsForSelection` routing over provider prefixes and
/// content markers.
pub fn server_selection_kind(
    source_provider: &str,
    source_content: &str,
    match_provider: &str,
    match_content: &str,
    combat_provider: &str,
) -> ServerSelectionKind {
    if source_provider.starts_with("q1:") {
        let program = if source_content.contains(":rogue:") {
            Q1MatchProgram::Rogue
        } else if source_content.contains(":ctf:") {
            Q1MatchProgram::Ctf
        } else {
            Q1MatchProgram::Standard
        };
        return ServerSelectionKind::Q1(program);
    }
    if source_provider.starts_with("q2:") {
        let rerelease = source_content.contains(":rerelease:");
        return ServerSelectionKind::Q2 {
            collections: collection_ids(match_provider, combat_provider.starts_with("q2:"), rerelease),
            rerelease,
        };
    }
    if source_provider.starts_with("q3:") {
        return ServerSelectionKind::Q3 {
            missionpack: match_content.contains("missionpack"),
            combat: combat_provider.starts_with("q3:"),
        };
    }
    ServerSelectionKind::None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_q1_programs() {
        assert_eq!(
            server_selection_kind("q1:base", "q1:base", "q1:match", "", "q1:combat"),
            ServerSelectionKind::Q1(Q1MatchProgram::Standard)
        );
        assert_eq!(
            server_selection_kind("q1:rogue", "q1:rogue:map", "q1:match", "", "q1:combat"),
            ServerSelectionKind::Q1(Q1MatchProgram::Rogue)
        );
        assert_eq!(
            server_selection_kind("q1:ctf", "q1:ctf:map", "q1:match", "", "q1:combat"),
            ServerSelectionKind::Q1(Q1MatchProgram::Ctf)
        );
    }

    #[test]
    fn routes_q2_and_q3() {
        let ServerSelectionKind::Q2 { collections, rerelease } =
            server_selection_kind("q2:rerelease", "q2:base:rerelease:map", "q2:lmctf", "", "q2:combat")
        else {
            panic!()
        };
        assert!(rerelease);
        assert!(collections.contains(&ServerCollection::LmctfLimits));
        assert_eq!(
            server_selection_kind("q3:base", "q3:base", "q3:match", "q3:missionpack", "q3:combat"),
            ServerSelectionKind::Q3 { missionpack: true, combat: true }
        );
        assert_eq!(
            server_selection_kind("q3:base", "q3:base", "q3:match", "q3:base", "q1:combat"),
            ServerSelectionKind::Q3 { missionpack: false, combat: false }
        );
        assert_eq!(
            server_selection_kind("unknown:base", "", "", "", ""),
            ServerSelectionKind::None
        );
    }
}

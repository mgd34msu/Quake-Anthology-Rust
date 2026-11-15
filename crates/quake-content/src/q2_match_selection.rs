// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 match-selection dispatch.
//! Port of `src/content/composition/q2/match-selection.ts`
//! (`sourceQ2MatchSelection`).

/// Deathball skin/limit getters, read from cvars at access time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeathballSettings {
    pub team1_skin: &'static str,
    pub team2_skin: &'static str,
    pub goal_limit: f64,
}

/// Q2 match selection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Q2MatchSelection {
    Lmctf { travel: bool },
    Ctf,
    Tag,
    Horde,
    Deathball { settings: DeathballSettings },
    Standard,
}

/// Select the match implementation for a provider id.
///
/// `cvar` resolves variable names (`variableString`/`variableValue`);
/// `travel` records whether LMCTF travel data was supplied.
pub fn source_q2_match_selection(
    provider: &str,
    travel: bool,
    cvar: impl Fn(&str) -> CvarValue,
) -> Q2MatchSelection {
    match provider {
        "q2:lmctf" => Q2MatchSelection::Lmctf { travel },
        "q2:ctf" => Q2MatchSelection::Ctf,
        "q2:tag" => Q2MatchSelection::Tag,
        "q2:horde" => Q2MatchSelection::Horde,
        "q2:deathball" => {
            let team1 = cvar("dball_team1_skin");
            let team2 = cvar("dball_team2_skin");
            let limit = cvar("goallimit");
            Q2MatchSelection::Deathball {
                settings: DeathballSettings {
                    team1_skin: match team1 {
                        CvarValue::Text(text) => text,
                        CvarValue::Number(_) => "",
                    },
                    team2_skin: match team2 {
                        CvarValue::Text(text) => text,
                        CvarValue::Number(_) => "",
                    },
                    goal_limit: match limit {
                        CvarValue::Number(number) => number,
                        CvarValue::Text(_) => 0.0,
                    },
                },
            }
        }
        _ => Q2MatchSelection::Standard,
    }
}

/// Cvar read result.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CvarValue {
    Text(&'static str),
    Number(f64),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_cvar(_: &str) -> CvarValue {
        CvarValue::Text("")
    }

    #[test]
    fn selects_known_matches() {
        assert!(matches!(
            source_q2_match_selection("q2:lmctf", true, no_cvar),
            Q2MatchSelection::Lmctf { travel: true }
        ));
        assert_eq!(
            source_q2_match_selection("q2:ctf", false, no_cvar),
            Q2MatchSelection::Ctf
        );
        assert_eq!(
            source_q2_match_selection("q2:tag", false, no_cvar),
            Q2MatchSelection::Tag
        );
        assert_eq!(
            source_q2_match_selection("q2:horde", false, no_cvar),
            Q2MatchSelection::Horde
        );
        assert_eq!(
            source_q2_match_selection("q2:deathmatch", false, no_cvar),
            Q2MatchSelection::Standard
        );
    }

    #[test]
    fn deathball_reads_skins_and_limit() {
        let selection = source_q2_match_selection("q2:deathball", false, |name| match name {
            "dball_team1_skin" => CvarValue::Text("aliens"),
            "dball_team2_skin" => CvarValue::Text("borg"),
            "goallimit" => CvarValue::Number(5.0),
            _ => CvarValue::Text(""),
        });
        assert_eq!(
            selection,
            Q2MatchSelection::Deathball {
                settings: DeathballSettings {
                    team1_skin: "aliens",
                    team2_skin: "borg",
                    goal_limit: 5.0,
                }
            }
        );
    }
}

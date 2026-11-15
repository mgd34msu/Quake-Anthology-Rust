// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 player obituary. Port of `src/content/q2/base/player/obituary.ts`.

const FRIENDLY_BIT: i32 = 0x8000000;

fn environment(mod_value: i32) -> Option<&'static str> {
    match mod_value {
        23 => Some("suicides"),
        22 => Some("cratered"),
        20 => Some("was squished"),
        17 => Some("sank like a rock"),
        18 => Some("melted"),
        19 => Some("does a back flip into the lava"),
        25 | 26 => Some("blew up"),
        28 => Some("found a way out"),
        30 => Some("saw the light"),
        33 => Some("got blasted"),
        27 | 29 | 31 => Some("was in the wrong place"),
        _ => None,
    }
}

fn kill(mod_value: i32) -> Option<(&'static str, &'static str)> {
    match mod_value {
        1 => Some(("was blasted by", "")),
        2 => Some(("was gunned down by", "")),
        3 => Some(("was blown away by", "'s super shotgun")),
        4 => Some(("was machinegunned by", "")),
        5 => Some(("was cut in half by", "'s chaingun")),
        6 => Some(("was popped by", "'s grenade")),
        7 => Some(("was shredded by", "'s shrapnel")),
        8 => Some(("ate", "'s rocket")),
        9 => Some(("almost dodged", "'s rocket")),
        10 => Some(("was melted by", "'s hyperblaster")),
        11 => Some(("was railed by", "")),
        12 => Some(("saw the pretty lights from", "'s BFG")),
        13 => Some(("was disintegrated by", "'s BFG blast")),
        14 => Some(("couldn't hide from", "'s BFG")),
        15 => Some(("caught", "'s handgrenade")),
        16 => Some(("didn't see", "'s handgrenade")),
        24 => Some(("feels", "'s pain")),
        21 => Some(("tried to invade", "'s personal space")),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q2ObituaryPlayer<'a> {
    pub name: &'a str,
    pub gender: &'a str,
    /// Actor identity (Q2PlayerState slot). TS compares `attacker === victim`
    /// by object identity, not by name/gender value equality.
    pub slot: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2ObituaryResult {
    pub victim_score: i32,
    pub attacker_score: i32,
}

/// Port of `q2Obituary`. The score callback effects are returned as deltas.
pub fn q2_obituary(
    victim: Q2ObituaryPlayer<'_>,
    attacker: Option<Q2ObituaryPlayer<'_>>,
    means: i32,
    deathmatch: bool,
    coop: bool,
) -> (String, Q2ObituaryResult) {
    let friendly = (means & FRIENDLY_BIT) != 0 || (coop && attacker.is_some());
    let mod_value = means & !FRIENDLY_BIT;
    let mut victim_score = 0i32;
    let mut attacker_score = 0i32;
    let mut message = environment(mod_value);
    // TS: `attacker === victim` is referential identity (same Q2PlayerState).
    if attacker.is_some_and(|a| a.slot == victim.slot) {
        let possessive = if victim.gender == "female" {
            "her"
        } else if victim.gender == "neutral" {
            "its"
        } else {
            "his"
        };
        let reflexive = if victim.gender == "female" {
            "herself"
        } else if victim.gender == "neutral" {
            "itself"
        } else {
            "himself"
        };
        message = Some(match mod_value {
            24 => "tried to put the pin back in",
            7 | 16 => match possessive {
                "her" => "tripped on her own grenade",
                "its" => "tripped on its own grenade",
                _ => "tripped on his own grenade",
            },
            9 => match reflexive {
                "herself" => "blew herself up",
                "itself" => "blew itself up",
                _ => "blew himself up",
            },
            13 => "should have used a smaller gun",
            _ => match reflexive {
                "herself" => "killed herself",
                "itself" => "killed itself",
                _ => "killed himself",
            },
        });
    }
    if deathmatch || coop {
        if let Some(message) = message {
            if deathmatch {
                victim_score -= 1;
            }
            return (
                format!("{} {}.\n", victim.name, message),
                Q2ObituaryResult {
                    victim_score,
                    attacker_score,
                },
            );
        }
    }
    if let Some((verb, suffix)) = kill(mod_value) {
        if deathmatch || coop {
            if let Some(attacker) = attacker {
                if deathmatch {
                    if friendly {
                        attacker_score -= 1;
                    } else {
                        attacker_score += 1;
                    }
                }
                return (
                    format!("{} {} {}{}\n", victim.name, verb, attacker.name, suffix),
                    Q2ObituaryResult {
                        victim_score,
                        attacker_score,
                    },
                );
            }
        }
    }
    if deathmatch {
        victim_score -= 1;
    }
    (
        format!("{} died.\n", victim.name),
        Q2ObituaryResult {
            victim_score,
            attacker_score,
        },
    )
}

#[cfg(test)]
mod obituary_tests {
    use super::*;

    fn player(name: &'static str, gender: &'static str, slot: u32) -> Q2ObituaryPlayer<'static> {
        Q2ObituaryPlayer { name, gender, slot }
    }

    #[test]
    fn environment_deaths() {
        let v = player("X", "male", 1);
        // environment hit in DM: victim -1
        let (msg, score) = q2_obituary(v, None, 20, true, false);
        assert_eq!(msg, "X was squished.\n");
        assert_eq!(score.victim_score, -1);
        // friendly bit stripped: mod 20 with bit set
        let (msg, _) = q2_obituary(v, None, 20 | FRIENDLY_BIT, true, false);
        assert_eq!(msg, "X was squished.\n");
        // not in DM: "died."
        let (msg, score) = q2_obituary(v, None, 20, false, false);
        assert_eq!(msg, "X died.\n");
        assert_eq!(score.victim_score, 0);
    }

    #[test]
    fn kill_messages() {
        let v = player("Victim", "male", 1);
        let a = player("Stalker", "male", 2);
        let (msg, score) = q2_obituary(v, Some(a), 3, true, false);
        assert_eq!(msg, "Victim was blown away by Stalker's super shotgun\n");
        assert_eq!(score.attacker_score, 1);
        // friendly bit: attacker -1
        let (msg, score) = q2_obituary(v, Some(a), 3 | FRIENDLY_BIT, true, false);
        assert!(msg.starts_with("Victim was blown away by Stalker"));
        assert_eq!(score.attacker_score, -1);
        // coop non-DM kill: no score
        let (msg, score) = q2_obituary(v, Some(a), 8, false, true);
        assert_eq!(msg, "Victim ate Stalker's rocket\n");
        assert_eq!(score.attacker_score, 0);
        // coop makes everything friendly
        let (_, score) = q2_obituary(v, Some(a), 8, true, true);
        assert_eq!(score.attacker_score, -1);
        // unknown mod in DM: "died.", victim -1
        let (msg, score) = q2_obituary(v, Some(a), 40, true, false);
        assert_eq!(msg, "Victim died.\n");
        assert_eq!(score.victim_score, -1);
    }

    #[test]
    fn suicide_messages() {
        let v = player("Solo", "female", 1);
        let (msg, score) = q2_obituary(v, Some(v), 7, true, false);
        assert_eq!(msg, "Solo tripped on her own grenade.\n");
        assert_eq!(score.victim_score, -1);
        let (msg, _) = q2_obituary(v, Some(v), 9, true, false);
        assert_eq!(msg, "Solo blew herself up.\n");
        let (msg, _) = q2_obituary(v, Some(v), 24, true, false);
        assert_eq!(msg, "Solo tried to put the pin back in.\n");
        let (msg, _) = q2_obituary(v, Some(v), 13, true, false);
        assert_eq!(msg, "Solo should have used a smaller gun.\n");
        let (msg, _) = q2_obituary(v, Some(v), 1, true, false);
        assert_eq!(msg, "Solo killed herself.\n");
        let m = player("M", "male", 2);
        let (msg, _) = q2_obituary(m, Some(m), 16, true, false);
        assert_eq!(msg, "M tripped on his own grenade.\n");
        let n = player("N", "neutral", 3);
        let (msg, _) = q2_obituary(n, Some(n), 2, true, false);
        assert_eq!(msg, "N killed itself.\n");
    }

    #[test]
    fn identity_not_value_equality() {
        // TS: `attacker === victim` is object identity; two distinct states
        // with same name/gender are not a suicide.
        let v = player("Same", "male", 1);
        let a = player("Same", "male", 2);
        // same name/gender values but different slot -> kill path, not suicide
        let (msg, _) = q2_obituary(v, Some(a), 1, true, false);
        assert_eq!(msg, "Same was blasted by Same\n");
        // identical slot but different names still suicide (identity wins)
        let v2 = player("Victim", "male", 9);
        let a2 = Q2ObituaryPlayer { name: "Other", gender: "female", slot: 9 };
        let (msg, _) = q2_obituary(v2, Some(a2), 7, true, false);
        assert_eq!(msg, "Victim tripped on his own grenade.\n");
    }
}

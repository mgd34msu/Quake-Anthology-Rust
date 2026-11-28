// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 player obituary. Port of `src/content/q2/base/player/obituary.ts`.

/// LMCTF 6.0 `MOD_PLASMA` (`34`) and `MOD_CTF_GRAPPLE` (`60`) ordinals.
pub const LMCTF_MOD_PLASMA: i32 = 34;
pub const LMCTF_MOD_CTF_GRAPPLE: i32 = 60;
/// LMCTF 6.0 `CTF_RANDOM_DEATH_MSG` (`16384`) flag bit.
pub const CTF_RANDOM_DEATH_MSG: i32 = 16384;

/// LMCTF 6.0 `Random_MSG_Kills1[44]` (`lmctf60/p_client.c:278-324`).
pub const LMCTF_RANDOM_DEATH_MESSAGES: [&str; 44] = [
    "bit the dust of",
    "visits the Grim Reaper by",
    "becomes one with death by",
    "drops 6 feet under by",
    "takes a high ride in the sky by",
    "camps under a gravestone from",
    "needs a tissue because of",
    "likes the taste of blood from",
    "has a crap connection from",
    "can't see so good from",
    "smokes a peace pipe with the gods and",
    "practices with",
    "cry's home to his momma from",
    "soiled his shorts from",
    "steps into a coffin from",
    "whines of his connection from",
    "would rather play alone than with",
    "gets caught checkin' Briana's booty and takes it from",
    "sees his brain splatter on the wall from",
    "is picking up pieces of his skull from",
    "is busy playing with his joystick and",
    "becomes bored with life from",
    "buys a ticket on the train of death from",
    "paints a pretty picture with his blood from",
    "is stinking up the field from",
    "leaves a poop stain on his seat from",
    "needs help finding his teeth from",
    "bites the big one from",
    "searches for his severed head from",
    "sucks on",
    "get's a lesson from",
    "enjoy's getting killed by",
    "was eeged by",
    "starts to cry from",
    "is hunted by",
    "gets flipped the bird from",
    "curses",
    "gets mud in the face from",
    "plays with",
    "takes it in the cooter from",
    "gets jarred in the jaw from",
    "bleeds in the gut from",
    "chokes on",
    "takes it up the arse from",
];

/// LMCTF 6.0 `ClientObituary` (`lmctf60/p_client.c:276-372,458-484,567-608`):
/// - `MOD_PLASMA = 34`: self `"get's shocked"`, kill `"got an infusion of plasma from"` (with `"'s plasma rifle"` under `CTF_RANDOM_DEATH_MSG`).
/// - `MOD_CTF_GRAPPLE = 60`: kill `"was gored by"` / `"'s grappling hook"`.
/// - `CTF_RANDOM_DEATH_MSG` (`16384`): substitutes `message` from `LMCTF_RANDOM_DEATH_MESSAGES[rand_index % 44]`.
/// - Gates suicide obituaries and score penalties on `can_score` (`Match_CanScore()`).
#[allow(clippy::too_many_arguments)]
pub fn q2_obituary_lmctf(
    victim: Q2ObituaryPlayer<'_>,
    attacker: Option<Q2ObituaryPlayer<'_>>,
    means: i32,
    deathmatch: bool,
    ctf_flags: i32,
    can_score: bool,
    rand_index: usize,
) -> (String, Q2ObituaryResult) {
    let friendly = (means & FRIENDLY_BIT) != 0;
    let mod_value = means & !FRIENDLY_BIT;
    let random_msgs = (ctf_flags & CTF_RANDOM_DEATH_MSG) != 0;
    let self_kill = attacker.is_some_and(|a| a.slot == victim.slot);
    if self_kill {
        if !can_score {
            return (
                String::new(),
                Q2ObituaryResult {
                    victim_score: 0,
                    attacker_score: 0,
                },
            );
        }
        if mod_value == LMCTF_MOD_PLASMA {
            return (
                format!("{} get's shocked.\n", victim.name),
                Q2ObituaryResult {
                    victim_score: if deathmatch { -1 } else { 0 },
                    attacker_score: 0,
                },
            );
        }
        return q2_obituary(victim, attacker, means, deathmatch, false);
    }
    if let Some(att) = attacker {
        if friendly {
            return (
                format!("{} was killed by teammate {}.\n", victim.name, att.name),
                Q2ObituaryResult {
                    victim_score: 0,
                    attacker_score: if deathmatch && can_score { -1 } else { 0 },
                },
            );
        }
        let pair = match mod_value {
            LMCTF_MOD_PLASMA => Some((
                "got an infusion of plasma from",
                if random_msgs { "'s plasma rifle" } else { "" },
            )),
            LMCTF_MOD_CTF_GRAPPLE => Some(("was gored by", "'s grappling hook")),
            24 => Some((
                "feels",
                if random_msgs {
                    "'s paingrenade"
                } else {
                    "'s pain"
                },
            )),
            _ => kill(mod_value),
        };
        if let Some((base_msg, msg2)) = pair {
            let msg = if random_msgs {
                LMCTF_RANDOM_DEATH_MESSAGES[rand_index % LMCTF_RANDOM_DEATH_MESSAGES.len()]
            } else {
                base_msg
            };
            return (
                format!("{} {} {}{}\n", victim.name, msg, att.name, msg2),
                Q2ObituaryResult {
                    victim_score: 0,
                    attacker_score: if deathmatch && can_score { 1 } else { 0 },
                },
            );
        }
    }
    if !can_score && environment(mod_value).is_some() {
        return (
            String::new(),
            Q2ObituaryResult {
                victim_score: 0,
                attacker_score: 0,
            },
        );
    }
    q2_obituary(victim, attacker, means, deathmatch, false)
}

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
mod tests {
    use super::*;

    #[test]
    fn lmctf_obituary_plasma_grapple_random_and_can_score() {
        let victim = Q2ObituaryPlayer {
            name: "Alice",
            gender: "female",
            slot: 1,
        };
        let attacker = Q2ObituaryPlayer {
            name: "Bob",
            gender: "male",
            slot: 2,
        };
        let (msg, res) =
            q2_obituary_lmctf(victim, Some(victim), LMCTF_MOD_PLASMA, true, 0, true, 0);
        assert_eq!(msg, "Alice get's shocked.\n");
        assert_eq!(res.victim_score, -1);

        let (msg_gated, res_gated) =
            q2_obituary_lmctf(victim, Some(victim), LMCTF_MOD_PLASMA, true, 0, false, 0);
        assert!(msg_gated.is_empty());
        assert_eq!(res_gated.victim_score, 0);

        let (msg_grapple, res_grapple) = q2_obituary_lmctf(
            victim,
            Some(attacker),
            LMCTF_MOD_CTF_GRAPPLE,
            true,
            0,
            true,
            0,
        );
        assert_eq!(msg_grapple, "Alice was gored by Bob's grappling hook\n");
        assert_eq!(res_grapple.attacker_score, 1);

        let (msg_rand, _) = q2_obituary_lmctf(
            victim,
            Some(attacker),
            LMCTF_MOD_PLASMA,
            true,
            CTF_RANDOM_DEATH_MSG,
            true,
            0,
        );
        assert_eq!(msg_rand, "Alice bit the dust of Bob's plasma rifle\n");
    }
}

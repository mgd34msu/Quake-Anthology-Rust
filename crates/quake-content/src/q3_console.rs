// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client console commands. Generated from
//! `src/content/q3/presentation/console.ts` (common/mission/forwarded
//! command tables); do not edit by hand.

/// Console command table `COMMON_COMMANDS` (21 names).
pub const COMMON_COMMANDS: &[&str] = &[
    "testgun",
    "testmodel",
    "nextframe",
    "prevframe",
    "nextskin",
    "prevskin",
    "viewpos",
    "+scores",
    "-scores",
    "+zoom",
    "-zoom",
    "sizeup",
    "sizedown",
    "weapnext",
    "weapprev",
    "weapon",
    "tell_target",
    "tell_attacker",
    "vtell_target",
    "vtell_attacker",
    "tcmd",
];

/// Console command table `MISSION_COMMANDS` (24 names).
pub const MISSION_COMMANDS: &[&str] = &[
    "loadhud",
    "nextTeamMember",
    "prevTeamMember",
    "nextOrder",
    "confirmOrder",
    "denyOrder",
    "taskOffense",
    "taskDefense",
    "taskPatrol",
    "taskCamp",
    "taskFollow",
    "taskRetrieve",
    "taskEscort",
    "taskSuicide",
    "taskOwnFlag",
    "tauntKillInsult",
    "tauntPraise",
    "tauntTaunt",
    "tauntDeathInsult",
    "tauntGauntlet",
    "spWin",
    "spLose",
    "scoresDown",
    "scoresUp",
];

/// Console command table `FORWARDED_COMMANDS` (27 names).
pub const FORWARDED_COMMANDS: &[&str] = &[
    "kill",
    "say",
    "say_team",
    "tell",
    "vsay",
    "vsay_team",
    "vtell",
    "vtaunt",
    "vosay",
    "vosay_team",
    "votell",
    "give",
    "god",
    "notarget",
    "noclip",
    "team",
    "follow",
    "levelshot",
    "addbot",
    "setviewpos",
    "callvote",
    "vote",
    "callteamvote",
    "teamvote",
    "stats",
    "teamtask",
    "loaddefered",
];

/// Local command names for a product (common + missionpack + 2 orbit/deferred).
pub fn local_command_names(product: &str) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = COMMON_COMMANDS.to_vec();
    if product == "missionpack" {
        out.extend_from_slice(MISSION_COMMANDS);
    }
    out.push("startOrbit");
    out.push("loaddeferred");
    out
}

/// All client console command names for a product.
pub fn client_command_names(product: &str) -> Vec<&'static str> {
    let mut out = local_command_names(product);
    out.extend_from_slice(FORWARDED_COMMANDS);
    out
}

#[cfg(test)]
mod console_tests {
    use super::*;

    #[test]
    fn tables() {
        assert_eq!(COMMON_COMMANDS.len(), 21);
        assert_eq!(MISSION_COMMANDS.len(), 24);
        assert_eq!(FORWARDED_COMMANDS.len(), 27);
    }

    #[test]
    fn names() {
        let base = local_command_names("baseq3");
        assert_eq!(base.len(), 23);
        assert!(base.contains(&"testgun"));
        assert!(base.contains(&"startOrbit"));
        assert!(base.contains(&"loaddeferred"));
        let mission = local_command_names("missionpack");
        assert_eq!(mission.len(), 47);
        assert!(mission.contains(&"loadhud"));
        let all = client_command_names("baseq3");
        assert_eq!(all.len(), 50);
        assert!(all.contains(&"kill"));
    }
}

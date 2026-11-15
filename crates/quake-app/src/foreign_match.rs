// SPDX-License-Identifier: GPL-2.0-or-later
//! Foreign match helpers.
//! Port of `src/app/bootstrap/simulation/foreign-match-host.ts`
//! helper legs: entity origins, balanced teams, the
//! foreign-match mode gate, and `ForeignMatchSpawns`.

use quake_formats::{parse_q1_entities, q1_entity_value};

/// Spawn-origin selection from a retained map entity lump.
pub struct ForeignMatchSpawns {
    entity_lump: String,
    origins: Option<Vec<[f64; 3]>>,
}

impl ForeignMatchSpawns {
    pub fn new(entity_lump: impl Into<String>) -> Self {
        Self {
            entity_lump: entity_lump.into(),
            origins: None,
        }
    }

    pub fn origins(&mut self) -> Result<&[[f64; 3]], String> {
        if self.origins.is_none() {
            let entities = parse_q1_entities(&self.entity_lump).ok().unwrap_or_default();
            let mut origins = Vec::new();
            let mut fallback = Vec::new();
            for entity in &entities {
                let classname = q1_entity_value(entity, "classname").unwrap_or("");
                if classname != "info_player_deathmatch" && classname != "info_player_start" {
                    continue;
                }
                let Some(origin) = entity_origin(q1_entity_value(entity, "origin")) else {
                    continue;
                };
                if classname == "info_player_deathmatch" {
                    origins.push(origin);
                } else {
                    fallback.push(origin);
                }
            }
            self.origins = Some(if origins.is_empty() { fallback } else { origins });
        }
        Ok(self.origins.as_deref().unwrap_or(&[]))
    }

    /// The spawn farthest from every player, lifted clear of the floor.
    pub fn farthest(&mut self, player_origins: &[[f64; 3]]) -> Option<[f64; 3]> {
        let origins = self.origins().ok()?.to_vec();
        let mut best: Option<[f64; 3]> = None;
        let mut best_distance = -1.0;
        for spot in origins {
            let mut nearest = f64::INFINITY;
            for origin in player_origins {
                let distance = ((spot[0] - origin[0]).powi(2)
                    + (spot[1] - origin[1]).powi(2)
                    + (spot[2] - origin[2]).powi(2))
                    .sqrt();
                nearest = nearest.min(distance);
            }
            if nearest > best_distance {
                best_distance = nearest;
                best = Some(spot);
            }
        }
        best.map(|spot| [spot[0], spot[1], spot[2] + 24.0])
    }
}

/// `entityOrigin`: the finite `origin` of an entity-lump entry.
pub fn entity_origin(origin: Option<&str>) -> Option<[f64; 3]> {
    let text = origin?;
    let parts: Vec<&str> = text.split_whitespace().collect();
    if parts.len() != 3 {
        return None;
    }
    let mut coords = [0.0; 3];
    for (index, part) in parts.iter().enumerate() {
        coords[index] = part.parse::<f64>().ok()?;
        if !coords[index].is_finite() {
            return None;
        }
    }
    Some(coords)
}

/// Auto-balance: the next player joins red unless blue is short.
pub fn balanced_team(teams: &[i32]) -> i32 {
    let red = teams.iter().filter(|team| **team == 1).count() as i32;
    let blue = teams.iter().filter(|team| **team == 2).count() as i32;
    if blue < red { 2 } else { 1 }
}

/// Foreign-match block-checkpoint authority.
#[derive(Clone, Debug)]
pub struct ForeignMatchBlockState {
    pub tag: bool,
    pub flags: bool,
    pub deathball: bool,
    pub horde: bool,
}

impl Default for ForeignMatchBlockState {
    fn default() -> Self {
        Self {
            tag: false,
            flags: false,
            deathball: false,
            horde: false,
        }
    }
}

/// `ForeignMatchRules.blocksCheckpoint`: any active strategy blocks.
pub fn foreign_blocks_checkpoint(state: &ForeignMatchBlockState) -> bool {
    state.tag || state.flags || state.deathball || state.horde
}

/// Horde wave bot target: `min(1+wave, 8, max(1, clients-humans))`.
pub fn horde_target(wave: i64, max_clients: i64, humans: i64) -> i64 {
    (1 + wave).min(8).min((max_clients - humans).max(1))
}

/// Horde pending wave: wraps at 15.
pub fn horde_pending(wave: i64) -> i64 {
    if wave >= 15 {
        1
    } else {
        wave + 1
    }
}

/// Horde admission retry: at most once per second per count.
pub fn horde_retry(now: f64, admission_at: f64, player_count: i64, last_players: i64) -> bool {
    !(player_count == last_players && now - admission_at < 1.0)
}

/// Tag damage: non-owner versus non-owner damage is reduced
/// to 3/4.
pub fn tag_damage(target_is_owner: bool, attacker_is_owner: bool, amount: f64) -> f64 {
    if !target_is_owner && !attacker_is_owner {
        (amount * 3.0 / 4.0).trunc()
    } else {
        amount
    }
}

/// Tag scores: owner frags score 3, token kills score 5.
pub fn tag_score(killed_owner: bool) -> i64 {
    if killed_owner {
        5
    } else {
        3
    }
}

/// Tag carry: owner frags while carrying score 3.
pub fn tag_carrying_score(carrying: bool) -> i64 {
    if carrying {
        3
    } else {
        0
    }
}

/// Deathball ball damage: the ball only takes 1 from every hit.
pub fn deathball_ball_damage(amount: f64) -> f64 {
    1.0
}

/// Deathball team-balance score offset.
pub fn deathball_score(counts: [i32; 2]) -> i64 {
    if counts[0] <= counts[1] {
        1
    } else {
        2
    }
}

/// Q1 expansion selection: mission pack or addon context.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q1Expansion {
    MissionPack,
    Addon,
}

/// `registerSelectedQ1Expansion` program routing.
pub fn q1_expansion_kind(program: &str) -> Q1Expansion {
    match program {
        "hipnotic" | "rogue" => Q1Expansion::MissionPack,
        _ => Q1Expansion::Addon,
    }
}

/// Foreign Q1 official campaign: id1 program only.
pub fn q1_official_campaign(program: &str) -> bool {
    program == "id1"
}

/// Foreign Q2 mission pack selection: rerelease selects both packs,
/// otherwise the program's own pack when present.
pub fn q2_selected_packs(edition: &str, program: &str) -> Vec<&'static str> {
    if edition == "rerelease" {
        vec!["xatrix", "rogue"]
    } else if program == "xatrix" {
        vec!["xatrix"]
    } else if program == "rogue" {
        vec!["rogue"]
    } else {
        vec![]
    }
}

/// Foreign Q2 rerelease expansion name.
pub fn q2_rerelease_expansion(program: &str) -> &'static str {
    match program {
        "baseq2" => "base",
        "mg2" => "mg1",
        _ => "base",
    }
}

/// `ForeignMatchRules` strategy order: horde/tag/flags/deathball.
pub fn foreign_strategy_order() -> [&'static str; 4] {
    ["horde", "tag", "flags", "deathball"]
}

/// `foreignMatchMode`: provider match, deathmatch mode, and a
/// foreign (non-Q2) map family.
pub fn foreign_match_mode(
    provider: &str,
    wanted: &str,
    mode_deathmatch: bool,
    family_is_q2: bool,
) -> bool {
    provider == wanted && mode_deathmatch && !family_is_q2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_helpers() {
        assert_eq!(entity_origin(Some("1 2 3")), Some([1.0, 2.0, 3.0]));
        assert_eq!(entity_origin(Some("1 2")), None);
        assert_eq!(entity_origin(Some("1 2 inf")), None);
        assert_eq!(entity_origin(None), None);
        assert_eq!(balanced_team(&[1, 1]), 2);
        assert_eq!(balanced_team(&[1, 2]), 1);
        assert_eq!(balanced_team(&[]), 1);
        assert!(foreign_match_mode("q2:deathball", "q2:deathball", true, false));
        assert!(!foreign_match_mode("q2:deathball", "q2:deathball", true, true));
        assert!(!foreign_match_mode("q2:deathball", "q2:deathball", false, false));
        assert!(!foreign_blocks_checkpoint(&ForeignMatchBlockState::default()));
        assert!(foreign_blocks_checkpoint(&ForeignMatchBlockState { tag: true, ..Default::default() }));
        assert!(foreign_blocks_checkpoint(&ForeignMatchBlockState { horde: true, ..Default::default() }));
        assert_eq!(foreign_strategy_order(), ["horde", "tag", "flags", "deathball"]);
        assert_eq!(horde_target(1, 16, 1), 2);
        assert_eq!(horde_target(15, 16, 1), 8);
        assert_eq!(horde_target(1, 2, 1), 1);
        assert_eq!(horde_pending(14), 15);
        assert_eq!(horde_pending(15), 1);
        assert!(!horde_retry(0.5, 0.0, 2, 2));
        assert!(horde_retry(1.5, 0.0, 2, 2));
        assert!(horde_retry(0.5, 0.0, 3, 2));
        assert!(q1_official_campaign("id1"));
        assert!(!q1_official_campaign("hipnotic"));
        assert_eq!(q1_expansion_kind("hipnotic"), Q1Expansion::MissionPack);
        assert_eq!(q1_expansion_kind("rogue"), Q1Expansion::MissionPack);
        assert_eq!(q1_expansion_kind("mg3"), Q1Expansion::Addon);
        assert_eq!(tag_damage(false, false, 10.0), 7.0);
        assert_eq!(tag_damage(true, false, 10.0), 10.0);
        assert_eq!(tag_damage(false, true, 10.0), 10.0);
        assert_eq!(tag_score(true), 5);
        assert_eq!(tag_score(false), 3);
        assert_eq!(tag_carrying_score(true), 3);
        assert_eq!(tag_carrying_score(false), 0);
        assert_eq!(deathball_ball_damage(50.0), 1.0);
        assert_eq!(deathball_ball_damage(1.0), 1.0);
        assert_eq!(deathball_score([1, 1]), 1);
        assert_eq!(deathball_score([2, 1]), 2);
        assert_eq!(q2_selected_packs("rerelease", "baseq2"), vec!["xatrix", "rogue"]);
        assert_eq!(q2_selected_packs("classic", "rogue"), vec!["rogue"]);
        assert_eq!(q2_selected_packs("classic", "baseq2"), Vec::<&str>::new());
        assert_eq!(q2_rerelease_expansion("mg2"), "mg1");
        assert_eq!(q2_rerelease_expansion("baseq2"), "base");
    }

    #[test]
    fn foreign_match_spawns_prefer_deathmatch_and_pick_farthest() {
        let lump = "{\n\"classname\" \"info_player_start\"\n\"origin\" \"0 0 0\"\n}\n{\n\"classname\" \"info_player_deathmatch\"\n\"origin\" \"10 0 0\"\n}\n{\n\"classname\" \"info_player_deathmatch\"\n\"origin\" \"20 0 0\"\n}\n";
        let mut spawns = ForeignMatchSpawns::new(lump);
        assert_eq!(spawns.origins().unwrap(), [[10.0, 0.0, 0.0], [20.0, 0.0, 0.0]]);
        assert_eq!(spawns.farthest(&[[0.0, 0.0, 0.0]]), Some([20.0, 0.0, 24.0]));
    }

    #[test]
    fn foreign_match_spawns_fall_back_to_starts() {
        let lump = "{\n\"classname\" \"info_player_start\"\n\"origin\" \"0 0 0\"\n}\n";
        let mut spawns = ForeignMatchSpawns::new(lump);
        assert_eq!(spawns.origins().unwrap(), [[0.0, 0.0, 0.0]]);
    }
}

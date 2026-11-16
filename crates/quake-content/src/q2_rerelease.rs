// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 rerelease edition kernels. Port of
//! `src/content/q2/rerelease/obituary.ts`, `world-text.ts`, `debug-shapes.ts`.

/// Localization-key obituary result (text key + template args).
#[derive(Clone, Debug, PartialEq)]
pub struct ObituaryText {
    pub text: String,
    pub args: Vec<String>,
    pub victim_score: i32,
    pub attacker_score: i32,
}

fn rerelease_generic(means: i32) -> Option<&'static str> {
    Some(match means {
        23 => "suicide",
        22 => "falling",
        20 => "crush",
        17 => "water",
        18 => "slime",
        19 => "lava",
        25 | 26 => "explosive",
        28 => "exit",
        30 => "laser",
        33 => "blaster",
        27 | 29 | 31 => "hurt",
        38 | 36 => "gekk",
        _ => return None,
    })
}

fn rerelease_self(means: i32) -> Option<&'static str> {
    Some(match means {
        24 => "held_grenade",
        16 | 7 => "grenade_splash",
        9 => "rocket_splash",
        13 => "bfg_blast",
        39 => "trap",
        53 => "dopple_explode",
        _ => return None,
    })
}

pub fn rerelease_kill(means: i32) -> Option<&'static str> {
    Some(match means {
        1 => "blaster",
        2 => "shotgun",
        3 => "sshotgun",
        4 => "machinegun",
        5 => "chaingun",
        6 => "grenade",
        7 => "grenade_splash",
        8 => "rocket",
        9 => "rocket_splash",
        10 => "hyperblaster",
        11 => "railgun",
        12 => "bfg_laser",
        13 => "bfg_blast",
        14 => "bfg_effect",
        15 => "handgrenade",
        16 => "handgrenade_splash",
        24 => "held_grenade",
        21 | 57 => "telefrag",
        34 => "ripper",
        35 => "phalanx",
        39 => "trap",
        40 => "chainfist",
        41 => "disintegrator",
        42 => "etf_rifle",
        44 => "heatbeam",
        45 => "tesla",
        46 => "prox",
        47 => "nuke",
        48 => "vengeance_sphere",
        49 => "hunter_sphere",
        50 => "defender_sphere",
        51 => "tracker",
        53 => "dopple_explode",
        54 => "dopple_vengeance",
        55 => "dopple_hunter",
        56 => "grapple",
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RereleaseMode {
    Singleplayer,
    Coop,
    Deathmatch,
}

/// Port of `q2RereleaseObituary`.
pub fn q2_rerelease_obituary(
    victim_name: &str,
    attacker_name: Option<&str>,
    attacker_is_victim: bool,
    cause: i32,
    mode: RereleaseMode,
    no_point_loss: bool,
) -> ObituaryText {
    let means = cause & !0x8000000;
    let friendly =
        (cause & 0x8000000) != 0 || (mode == RereleaseMode::Coop && attacker_name.is_some());
    let mut victim_score = 0i32;
    let mut attacker_score = 0i32;
    let source = if attacker_is_victim {
        Some(format!(
            "$g_mod_self_{}",
            rerelease_self(means).unwrap_or("default")
        ))
    } else {
        rerelease_generic(means).map(|key| format!("$g_mod_generic_{key}"))
    };
    if let Some(source) = source {
        if mode == RereleaseMode::Deathmatch && !no_point_loss {
            victim_score -= 1;
        }
        return ObituaryText {
            text: source,
            args: vec![victim_name.to_string()],
            victim_score,
            attacker_score,
        };
    }
    if let Some(attacker) = attacker_name {
        match mode {
            RereleaseMode::Deathmatch => {
                if !friendly {
                    attacker_score += 1;
                } else if !no_point_loss {
                    attacker_score -= 1;
                }
            }
            RereleaseMode::Singleplayer => {
                victim_score -= 1;
            }
            RereleaseMode::Coop => {}
        }
        return ObituaryText {
            text: format!("$g_mod_kill_{}", rerelease_kill(means).unwrap_or("generic")),
            args: vec![victim_name.to_string(), attacker.to_string()],
            victim_score,
            attacker_score,
        };
    }
    if mode == RereleaseMode::Deathmatch && !no_point_loss {
        victim_score -= 1;
    }
    ObituaryText {
        text: "$g_mod_generic_died".to_string(),
        args: vec![victim_name.to_string()],
        victim_score,
        attacker_score,
    }
}

/// World text: 127-byte glyphs, cell size 8*size, cull factor 0.004.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldText<'a> {
    pub text: String,
    pub billboard: bool,
    pub cell_size: f64,
    pub distance_cull_factor: f64,
    pub font: &'a str,
}

pub fn q2_world_text(text: &str, size: f64, has_angles: bool) -> WorldText<'static> {
    let glyphs: String = text
        .chars()
        .take(127)
        .map(|c| (c as u32 & 0xff) as u8 as char)
        .collect();
    WorldText {
        text: glyphs,
        billboard: !has_angles,
        cell_size: size * 8.0,
        distance_cull_factor: 0.004,
        font: "classic",
    }
}

/// `q2IsN64`: the map is a Nintendo 64 map (`q64/`).
pub fn q2_is_n64(map_name: &str) -> bool {
    map_name.starts_with("q64/")
}

/// `q2UsesInstancedItems`: instanced coop items or squad respawn.
pub fn q2_uses_instanced_items(coop_instanced_items: bool, coop_squad_respawn: bool) -> bool {
    coop_instanced_items || coop_squad_respawn
}

/// Debug lifetime: float seconds to unsigned ms (with fround wrapping).
pub fn rerelease_debug_lifetime(seconds: f64) -> u32 {
    let scaled = ((seconds as f32) as f64 * 1000.0) as f32 as f64;
    (scaled.trunc() as i64) as u64 as u32
}

// ---------------------------------------------------------------------------
// Live hook seam (`rerelease/types.ts` `Q2RereleaseHooks` +
// `Q2RereleaseEvent`). The event union is owned by
// `quake_contracts::session` (see `SimulationPresentation` unions);
// it is re-exported here so rerelease hosts import it from the
// content seam. Seat identity, BSP clipping and navigation stay
// host-owned behind the trait below.
// ---------------------------------------------------------------------------

pub use quake_contracts::session::Q2RereleaseEvent;

use crate::q2_missionpack_state::{ActorId, Q2Entity, Q2GameServices, Vec3};

/// Navigation outcome (`navigation` in `Q2RereleaseHooks`).
#[derive(Clone, Debug, PartialEq)]
pub enum RereleaseNavigation {
    Path {
        distance_squared: f64,
        points: Vec<Vec3>,
    },
    NoNavigation,
    Unreachable,
}

/// Seat identity (`playerIdentity` result).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleasePlayerIdentity {
    pub seat: i32,
    pub social_id: String,
}

/// Expansion powerups (`expansionPowerups` result).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RereleaseExpansionPowerups {
    pub double_until: f64,
    pub quad_fire_until: f64,
    pub ir_until: f64,
}

/// `Q2RereleaseHooks` seam (`rerelease/types.ts`). Optional (`?`)
/// members get `false` / `None` / no-op defaults; the host overrides
/// them when the expansion is installed.
pub trait Q2RereleaseHooks {
    fn emit(&mut self, event: Q2RereleaseEvent);
    fn light_style(&self, style: i32) -> String;
    fn player_identity(&self, actor: ActorId) -> RereleasePlayerIdentity;
    fn clip_trigger(&mut self, trigger: &Q2Entity, player: ActorId, game: &Q2GameServices) -> bool;
    fn navigation(&self, start: Vec3, goal: Vec3, actor: Option<ActorId>) -> RereleaseNavigation;
    fn monsters_searching(&self, player: Option<ActorId>) -> bool;
    fn monster_holds_health_bar(&self, monster: ActorId) -> bool {
        let _ = monster;
        false
    }
    fn expansion_powerups(&self, player: ActorId) -> Option<RereleaseExpansionPowerups> {
        let _ = player;
        None
    }
    fn clear_expansion_powerups(&mut self, player: ActorId) {
        let _ = player;
    }
    fn player_collision(&mut self, player: ActorId, collide: bool) {
        let _ = (player, collide);
    }
    fn grounded_on_world(&self, player: ActorId) -> bool;
    fn push_player(&mut self, player: ActorId, velocity: Vec3);
    fn set_actor_gravity(&mut self, actor: ActorId, gravity: f64);
    fn set_world_gravity(&mut self, gravity: f64);
}

#[cfg(test)]
mod rerelease_tests {
    use super::*;

    #[test]
    fn obituary_cases() {
        let out = q2_rerelease_obituary("V", None, false, 22, RereleaseMode::Deathmatch, false);
        assert_eq!(out.text, "$g_mod_generic_falling");
        assert_eq!(out.victim_score, -1);
        let out = q2_rerelease_obituary("V", Some("V"), true, 24, RereleaseMode::Deathmatch, false);
        assert_eq!(out.text, "$g_mod_self_held_grenade");
        let out = q2_rerelease_obituary("V", Some("V"), true, 1, RereleaseMode::Deathmatch, false);
        assert_eq!(out.text, "$g_mod_self_default");
        let out = q2_rerelease_obituary("V", Some("A"), false, 8, RereleaseMode::Deathmatch, false);
        assert_eq!(out.text, "$g_mod_kill_rocket");
        assert_eq!(out.attacker_score, 1);
        let out =
            q2_rerelease_obituary("V", Some("A"), false, 8, RereleaseMode::Singleplayer, false);
        assert_eq!(out.victim_score, -1);
        assert_eq!(out.attacker_score, 0);
        let out = q2_rerelease_obituary("V", None, false, 99, RereleaseMode::Deathmatch, false);
        assert_eq!(out.text, "$g_mod_generic_died");
        // friendly-bit kill in noPointLoss: neither scores
        let out = q2_rerelease_obituary(
            "V",
            Some("A"),
            false,
            8 | 0x8000000,
            RereleaseMode::Deathmatch,
            true,
        );
        assert_eq!((out.victim_score, out.attacker_score), (0, 0));
        assert_eq!(rerelease_kill(56), Some("grapple"));
        assert_eq!(rerelease_kill(37), None);
    }

    #[test]
    fn text_debug_cases() {
        let t = q2_world_text("hello", 2.0, false);
        assert_eq!(t.text, "hello");
        assert_eq!(t.cell_size, 16.0);
        assert!(t.billboard);
        assert_eq!(t.font, "classic");
        let t = q2_world_text(&"x".repeat(200), 1.0, true);
        assert_eq!(t.text.len(), 127);
        assert!(!t.billboard);
        assert_eq!(rerelease_debug_lifetime(1.5), 1500);
        assert_eq!(rerelease_debug_lifetime(-0.001), 4294967295);
        assert!(q2_is_n64("q64/outpost"));
        assert!(!q2_is_n64("q2dm1"));
        assert!(q2_uses_instanced_items(true, false));
        assert!(q2_uses_instanced_items(false, true));
        assert!(!q2_uses_instanced_items(false, false));
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 addon CTF + MG3 item kernels. Pure core of
//! `src/content/q1/addons/ctf/types.ts`, `ctf/travel.ts`,
//! `src/content/q1/addons/items/common.ts`, `items/lavasuit.ts`.

/// CTF flags.
pub const CTF_HEALTH_PROTECT: i32 = 1;
pub const CTF_ARMOR_PROTECT: i32 = 2;
pub const CTF_REFLECT_DAMAGE: i32 = 4;
pub const CTF_FRAG_PENALTY: i32 = 8;
pub const CTF_DEATH_PENALTY: i32 = 16;
pub const CTF_STATIC_TEAMS: i32 = 64;
pub const CTF_DROP_ITEMS: i32 = 128;
pub const CTF_SELECT_TEAM: i32 = 1024;
pub const CTF_DISABLE_GRAPPLE: i32 = 2048;
/// CTF runes.
pub const CTF_RUNES: [&str; 4] = ["resistance", "strength", "haste", "regeneration"];
/// CTF flag bounds (min/max).
pub const CTF_FLAG_MIN: [f64; 3] = [-16.0, -16.0, 0.0];
pub const CTF_FLAG_MAX: [f64; 3] = [16.0, 16.0, 74.0];
/// Haste nail speed.
pub const CTF_HASTE_NAIL_SPEED: f64 = 2000.0;
/// Haste fire intervals by weapon.
pub fn ctf_haste_interval(weapon: &str) -> Option<f64> {
    match weapon {
        "q1:weapon/axe" | "q1:weapon/shotgun" | "q1:weapon/grenadelauncher" => Some(0.3),
        "q1:weapon/supershotgun" | "q1:weapon/rocketlauncher" => Some(0.4),
        _ => None,
    }
}
/// Dropped-rune respawn delay.
pub const CTF_RUNE_RESPAWN: f64 = 120.0;
/// Dropped-rune spawn offset z.
pub const CTF_RUNE_DROP_Z: f64 = -24.0;
/// Bloody-nightmare shotgun rank.
pub const MG3_BLOODY_SHOTGUN: i32 = 1;
/// Bloody-nightmare super-shotgun rank.
pub const MG3_BLOODY_SUPER_SHOTGUN: i32 = 2;
/// Tette spawn flag.
pub const MG3_TETTE: i32 = 512;

/// `mg3WeaponRank`: MG3 weapon desirability order.
pub fn mg3_weapon_rank(weapon: &str) -> usize {
    match weapon {
        "lightning" => 1,
        "rocketlauncher" => 2,
        "mg3:laser" => 3,
        "supernailgun" => 4,
        "grenadelauncher" => 5,
        "supershotgun" => 6,
        "nailgun" => 7,
        _ => 8,
    }
}

/// `teamNumber`: red 5, blue 14, else 0.
pub fn ctf_team_number(team: Option<&str>) -> i32 {
    match team {
        Some("red") => 5,
        Some("blue") => 14,
        _ => 0,
    }
}

/// `numberTeam`: 5 red, 14 blue, else None.
pub fn ctf_number_team(value: i32) -> Option<&'static str> {
    match value {
        5 => Some("red"),
        14 => Some("blue"),
        _ => None,
    }
}

/// `opposite`: red/blue swap (anything else counts as blue side).
pub fn ctf_opposite(team: &str) -> &'static str {
    if team == "red" {
        "blue"
    } else {
        "red"
    }
}

/// `runeItem`: rune item id.
pub fn ctf_rune_item(rune: &str) -> &'static str {
    match rune {
        "resistance" => "q1:ctf/rune/resistance",
        "strength" => "q1:ctf/rune/strength",
        "haste" => "q1:ctf/rune/haste",
        _ => "q1:ctf/rune/regeneration",
    }
}

/// `checkTeam` balance rule: blue when blue < red, or tied with rand < 0.5.
pub fn ctf_check_team(red: i32, blue: i32, rand: f64) -> &'static str {
    if blue < red || (blue == red && rand < 0.5) {
        "blue"
    } else {
        "red"
    }
}

/// `spawnPoint` classname rule.
pub fn ctf_spawn_classname(start_map: bool, killed: i32, team: Option<&str>) -> &'static str {
    if start_map && killed != 0 {
        "info_vote_destination"
    } else if killed == 0 {
        match team {
            Some("red") => "info_player_team1",
            Some("blue") => "info_player_team2",
            _ => "info_player_deathmatch",
        }
    } else {
        "info_player_deathmatch"
    }
}

/// Observer team impulse range: 100..=104.
pub fn ctf_observer_impulse(impulse: i32) -> bool {
    (100..=104).contains(&impulse)
}

/// `friendly`: distinct attacker sharing a non-null last team.
pub fn ctf_friendly(
    target_same: bool,
    target_team: Option<&str>,
    attacker_team: Option<&str>,
) -> bool {
    if target_same {
        return false;
    }
    match (target_team, attacker_team) {
        (Some(target), Some(attacker)) => target == attacker,
        _ => false,
    }
}

/// `scoreDeath` frag penalty: negative teamplay pays, else teammate frag penalty flag.
pub fn ctf_frag_penalty(teamplay: i32, teammates: bool, frag_penalty_flag: bool) -> i32 {
    if teamplay < 0 {
        -teamplay
    } else if teammates && frag_penalty_flag {
        1
    } else {
        0
    }
}

/// `scoreDeath` carrier bonus window: flag held under 2 seconds.
pub fn ctf_carrier_no_bonus(flag_since: f64, time: f64) -> bool {
    flag_since + 2.0 > time
}

/// Defend radius (shared by carrier/flag bonuses).
pub const CTF_DEFEND_RADIUS: f64 = 550.0;

/// Flag drop height.
pub const CTF_FLAG_DROP_Z: f64 = -24.0;
/// Flag drop upward velocity.
pub const CTF_FLAG_DROP_VELOCITY_Z: f64 = 300.0;
/// Flag return delay at drop.
pub const CTF_FLAG_RETURN_DELAY: f64 = 15.0;
/// Flag movement flags.
pub const CTF_FLAG_MOVEMENT_FLAGS: i32 = 256 | 131072;
/// Flag capture score.
pub const CTF_CAPTURE_SCORE: i32 = 15;
/// Teammate capture score.
pub const CTF_TEAM_CAPTURE_SCORE: i32 = 10;
/// Recovery score.
pub const CTF_RECOVERY_SCORE: i32 = 1;

/// Flag think carry distance by animation frame.
pub fn ctf_flag_distance(frame: i32) -> f64 {
    let mut distance = 14.0;
    if (29..=34).contains(&frame) {
        distance += [2.0, 8.0, 12.0, 11.0, 10.0, 4.0][(frame - 29) as usize];
    } else if (35..=40).contains(&frame) {
        distance += [2.0, 10.0, 10.0, 8.0, 4.0, 2.0][(frame - 35) as usize];
    } else if (103..=118).contains(&frame) {
        distance += if frame <= 106 { 6.0 } else { 7.0 };
    }
    distance
}

/// `tossAmmo` per-type toss limits.
pub fn ctf_ammo_limit(ammo: &str) -> Option<usize> {
    match ammo {
        "q1:ammo/shells" => Some(20),
        "q1:ammo/nails" => Some(20),
        "q1:ammo/rockets" => Some(10),
        "q1:ammo/cells" => Some(20),
        _ => None,
    }
}

/// Drop launch speed.
pub const CTF_DROP_SPEED: f64 = 500.0;
/// Drop remove delay.
pub const CTF_DROP_REMOVE: f64 = 120.0;
/// Thrower backpack grace (seconds remaining).
pub const CTF_BACKPACK_GRACE: f64 = 118.0;
/// Thrower weapon grace.
pub const CTF_WEAPON_GRACE: f64 = 119.0;

/// `spawnArsenal` starting weapon grant (axe always, shotgun live only).
pub fn ctf_startmap_weapon_grant(weapon: &str, start_map: bool) -> i32 {
    if weapon == "axe" || (weapon == "shotgun" && !start_map) {
        1
    } else {
        0
    }
}

/// `spawnArsenal` shells grant at spawn.
pub fn ctf_startmap_shells(start_map: bool) -> i32 {
    if start_map {
        0
    } else {
        40
    }
}

/// CTF weapon rank (pickup rule).
pub fn ctf_weapon_rank(weapon: &str) -> usize {
    match weapon {
        "lightning" => 1,
        "rocketlauncher" => 2,
        "supernailgun" => 3,
        "grenadelauncher" => 4,
        "supershotgun" => 5,
        "nailgun" => 6,
        _ => 7,
    }
}

/// `mapFrame` next-map rotation.
pub fn ctf_next_map(current: &str) -> &'static str {
    match current {
        "ctf1" => "ctf2",
        "ctf2" => "ctf3",
        "ctf3" => "ctf4",
        "ctf4" => "ctf5",
        "ctf5" => "ctf6",
        "ctf6" => "ctf7",
        "ctf7" => "ctf8",
        "ctf8" => "ctf9",
        _ => "ctf1",
    }
}

/// Vote teleport forward speed.
pub const CTF_VOTE_TELEPORT_SPEED: f64 = 300.0;
/// Vote teleport delay.
pub const CTF_VOTE_TELEPORT_DELAY: f64 = 0.7;
/// Vote exit time lead.
pub const CTF_VOTE_EXIT_LEAD: f64 = 60.0;

/// Observer health.
pub const OBSERVER_HEALTH: i32 = 999;
/// Observer bounds half-extent.
pub const OBSERVER_BOUNDS: f64 = 12.0;
/// Observer door-wrap margin.
pub const OBSERVER_DOOR_MARGIN: f64 = 15.0;
/// Observer door-wrap overshoot.
pub const OBSERVER_DOOR_OVERSHOOT: f64 = 25.0;
/// Observer teleporter facing threshold (dot).
pub const OBSERVER_TELEPORT_DOT: f64 = 0.1;

/// Observer teleporter acceptance: direction dot velocity > 0.1.
pub fn observer_teleport_accepts(dot: f64) -> bool {
    dot > OBSERVER_TELEPORT_DOT
}

/// `createGrapple` anchor centered rule: player or slidebox.
pub fn ctf_anchor_centered(is_player: bool, solid: &str) -> bool {
    is_player || solid == "slidebox"
}

/// `createGrapple` attach rule: non-player, free-for-all, or enemy team.
pub fn ctf_can_attach(
    is_player: bool,
    teamplay: i32,
    target_team: Option<&str>,
    owner_team: Option<&str>,
) -> bool {
    if !is_player || teamplay == 0 {
        return true;
    }
    target_team != owner_team
}

/// `createGrapple` pulse rule: non-player, free-for-all, or different last team.
pub fn ctf_can_pulse(
    is_player: bool,
    teamplay: i32,
    target_last: Option<&str>,
    owner_last: Option<&str>,
) -> bool {
    if !is_player || teamplay == 0 {
        return true;
    }
    target_last != owner_last
}

/// `fireHook` gate: grapple enabled, not observer.
pub fn ctf_fire_hook(grapple_enabled: bool, observer: bool) -> bool {
    grapple_enabled && !observer
}

/// Dropped-rune model for rune ordinal.
pub fn ctf_rune_model(ordinal: usize) -> &'static str {
    match ordinal {
        0 => "progs/end1.mdl",
        1 => "progs/end2.mdl",
        2 => "progs/end3.mdl",
        _ => "progs/end4.mdl",
    }
}
/// CTF travel constants.
pub const CTF_START_HEALTH: usize = 100;
pub const CTF_START_SHELLS: usize = 40;
pub const CTF_ARMOR_POINTS: usize = 50;
pub const CTF_ARMOR_ABSORPTION: f64 = 0.3;
pub const CTF_GRAPPLE_ITEM: &str = "q1:ctf/weapon/grapple";
/// Lobby weapon vs live weapon.
pub fn ctf_weapon(lobby: bool) -> &'static str {
    if lobby {
        "axe"
    } else {
        "shotgun"
    }
}
/// Grapple granted: native enabled, not lobby, not disabled.
pub fn ctf_grapple(native: bool, lobby: bool, teamplay: i32) -> bool {
    native && !lobby && (teamplay & CTF_DISABLE_GRAPPLE) == 0
}
/// Server-flag team number.
pub fn ctf_server_team(flag_index: usize) -> usize {
    1 + (flag_index % 2)
}
/// Ring effect volume.
pub const RING_VOLUME: f64 = 0.7;
/// Ring effect particle distance.
pub const RING_DISTANCE: i32 = 48;
/// MG3 item place delay.
pub const MG3_PLACE_DELAY: f64 = 0.2;

/// MG3 item prefix.
pub const MG3_ITEM_PREFIX: &str = "mg3:items:";
/// MG3 spawned-item spawnflag bit.
pub const MG3_SPAWNED_ITEM: i32 = 4;
/// Lavasuit respawn: coop 2.5, deathmatch 60, else wait.
pub fn lavasuit_respawn(coop: bool, deathmatch: i32, wait: f64) -> f64 {
    if coop {
        2.5
    } else if deathmatch != 0 {
        60.0
    } else {
        wait
    }
}
/// Lavasuit expiry warning window: 3 seconds.
pub const LAVASUIT_WARNING: f64 = 3.0;
/// Lavasuit powerup duration.
pub const LAVASUIT_DURATION: f64 = 30.0;

// ---- MG3 items register layer (`items/commands.ts` + `items/index.ts`) ----

use std::sync::Arc;

use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity_services::Q1EntityServices;

/// MG3 item impulse handling (`handleMg3ItemImpulse`): returns whether the
/// impulse was one of the MG3 equipment branches.
pub fn mg3_item_impulse(impulse: i32) -> bool {
    matches!(
        impulse,
        1 | 225 | 10 | 12 | 9 | 99 | 100 | 111..=115 | 118 | 122 | 227 | 228
    )
}

/// Melee selection helper (`melee` in `commands.ts`): Mjolnir if owned.
pub fn mg3_melee(has_mjolnir: bool) -> &'static str {
    if has_mjolnir {
        "mg3:mjolnir"
    } else {
        "axe"
    }
}

/// `enoughAmmo` gate (`ammo_item` is 2-shell/2-nail minimum for supers).
pub fn mg3_enough_ammo(weapon: &str, held: i32) -> bool {
    if weapon == "axe" || weapon == "mg3:mjolnir" {
        return true;
    }
    let minimum = if weapon == "supershotgun" || weapon == "supernailgun" {
        2
    } else {
        1
    };
    held >= minimum
}

/// `registerMg3Items`: requires `mg3`; registers the item callback names and
/// the player extension marker. Sibling item domains (common/pickups/
/// upgrades/weapons/lavasuit) register their spawns alongside.
pub fn register_mg3_items(game: &mut Q1EntityServices, program: &str) -> Result<(), String> {
    if program != "mg3" {
        return Err("MG3 item registration requires its source program".to_string());
    }
    game.named.register("mg3:items:place", {
        let mut handlers = Q1CallbackHandlers::none();
        handlers.action = Some(Arc::new(|game, token| {
            let _ = game.spawn_entity(token);
            Ok(())
        }));
        handlers
    })?;
    Ok(())
}

// ---- CTF grapple live adapter (`addons/ctf/grapple.ts`) ----

use crate::q1_addon_equipment_live::{ThreewaveGrappleLive, ThreewaveHost};

/// Shared grapple release seam (`SharedGrappleControl::release` in
/// `contracts/equipment.ts`): the shell bridges Q1 `u64` tokens to
/// shared slots, so this trait keeps the CTF adapter over Q1 actors
/// (the contracts `ActorId` seam is opaque and owned by `quake-app`).
pub trait CtfSharedGrapple {
    fn release(&mut self, actor: u64);
}

/// `unhook`: native release, or the shared release when native is
/// absent (TS `state.grapple !== null ? state.grapple.release(actor)
/// : state.sharedGrapple?.release(actor)`).
pub fn ctf_unhook(
    grapple: Option<&mut ThreewaveGrappleLive>,
    game: &mut Q1EntityServices,
    actor: u64,
    shared: Option<&mut dyn CtfSharedGrapple>,
) {
    if let Some(machine) = grapple {
        machine.release(game, actor);
    } else if let Some(shared) = shared {
        shared.release(actor);
    }
}

/// `hookTouch`: native touch only, no shared fallback (TS
/// `state.grapple?.touch(hook, other)`).
pub fn ctf_hook_touch(
    grapple: Option<&mut ThreewaveGrappleLive>,
    game: &mut Q1EntityServices,
    host: &dyn ThreewaveHost,
    hook: u64,
    other: u64,
) {
    if let Some(machine) = grapple {
        let _ = machine.touch(game, host, hook, other);
    }
}

/// `grappleTrail`: native trail only, no shared fallback (TS
/// `state.grapple?.trail(actor)`).
pub fn ctf_grapple_trail(
    grapple: Option<&ThreewaveGrappleLive>,
    game: &Q1EntityServices,
    actor: u64,
) {
    if let Some(machine) = grapple {
        machine.trail(game, actor);
    }
}

#[cfg(test)]
mod parity_tests {
    use super::*;

    #[test]
    fn ctf_friendly_requires_distinct_attacker_on_same_team() {
        assert!(!ctf_friendly(true, Some("red"), Some("red")));
        assert!(ctf_friendly(false, Some("red"), Some("red")));
        assert!(!ctf_friendly(false, Some("red"), Some("blue")));
    }
}

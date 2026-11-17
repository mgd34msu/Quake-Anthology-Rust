// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 addon campaign + commands kernels and live impulse/frame layer.
//! Pure core of `src/content/q1/addons/campaign.ts`, `commands.ts`, plus
//! the live `commands.ts` surface (`noKeys`, `omnicideQ1Addons`,
//! `cleanupMarkers`, `handleQ1AddonImpulse`, `frameQ1AddonPlayer`)
//! over [`Q1EntityServices`] and [`Q1AddonContext`].
//!
//! Live seams: campaign flags live on the world actor
//! (`campaign_flags` field, TS `base.campaign.readFlags/writeFlags`);
//! monster counters live on the world actor (`totalMonsters` /
//! `killedMonsters` fields); inventory counts live on the player
//! actor (`inv:<item>` fields, TS `host.inventory.configure`);
//! cvars and the cheat arsenal go through
//! [`Q1AddonCommandServices`] (TS `context.services`); addon events
//! are emitted as [`Q1HostEvent`]s whose `token` carries the subject
//! actor when one exists. `game.travel` has no in-crate body and is
//! emitted as a `travel` host event; `entity.triggerBounds` has no
//! Rust field, so hunter markers use the body bounds.

use crate::q1_addon_context::Q1AddonContext;
use crate::q1_entity::f;
use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

/// MG1 all-sigils mask.
pub const MG1_ALL_SIGILS: i32 = 31;
/// MG1 last-sigil shift.
pub const MG1_LAST_SIGIL_SHIFT: i32 = 6;
/// MG3 rune mask.
pub const MG3_RUNE_MASK: i32 = 15;
/// Bloody Nightmare flags.
pub const BLOODY_ACTIVE: i32 = 64;
pub const BLOODY_DISCOVERED: i32 = 128;
pub const BLOODY_NEWGAME: i32 = 256;
/// Last sigil.
pub fn mg1_last_sigil(flags: i32) -> i32 {
    (flags >> MG1_LAST_SIGIL_SHIFT) & MG1_ALL_SIGILS
}
/// Clear last sigil.
pub fn mg1_clear_last_sigil(flags: i32) -> i32 {
    flags & !(MG1_ALL_SIGILS << MG1_LAST_SIGIL_SHIFT)
}
/// MG3 rune count.
pub fn mg3_rune_count(flags: i32) -> usize {
    [1, 2, 4, 8]
        .iter()
        .filter(|bit| (flags & **bit) != 0)
        .count()
}
/// First missing rune bit.
pub fn first_missing_rune(flags: i32) -> Option<i32> {
    [1, 2, 4, 8].into_iter().find(|bit| (flags & bit) == 0)
}
/// Gib-monster damage.
pub const GIB_MONSTER_DAMAGE: usize = 4000;
/// Omnicide movement flags.
pub const OMNICIDE_MOVE_FLAGS: i32 = 32 | 16384;
/// Developer impulses.
pub fn is_developer_impulse(program: &str, impulse: i32) -> bool {
    if impulse == 219 {
        program == "mg1" || program == "mg3"
    } else {
        program == "mg3"
            && ((100..=105).contains(&impulse)
                || (111..=122).contains(&impulse)
                || impulse == 222
                || impulse == 223
                || impulse == 227
                || impulse == 228)
    }
}
/// noKeys ammo table: (item, count, capacity).
pub const NOKEYS_AMMO: [(&str, usize, usize); 4] = [
    ("q1:ammo/rockets", 100, 100),
    ("q1:ammo/nails", 200, 200),
    ("q1:ammo/shells", 100, 100),
    ("q1:ammo/cells", 200, 100),
];
/// Rune impulse 101-105 flag value.
pub fn rune_impulse_flag(impulse: i32) -> i32 {
    if impulse == 105 {
        15
    } else {
        2i32.pow((impulse - 101) as u32)
    }
}

// ---- addons/commands.ts live layer ----

/// Base weapons granted by `noKeys` (TS `WEAPONS`).
pub const NOKEYS_WEAPONS: [&str; 8] = [
    "axe",
    "shotgun",
    "supershotgun",
    "nailgun",
    "supernailgun",
    "grenadelauncher",
    "rocketlauncher",
    "lightning",
];
/// Hunter marker model (`progs/s_bubble.spr`).
pub const HUNTER_MARKER_MODEL: &str = "progs/s_bubble.spr";
/// Hunter marker pull-back from the trace end.
pub const HUNTER_MARKER_PULLBACK: f64 = 4.0;
/// Live-monster debug-bounds color.
pub const MONSTERHUNTER_COLOR: i32 = 251;
/// Waiting-monster debug-bounds color.
pub const WAITING_MONSTER_COLOR: i32 = 244;
/// Waiting-monster debug box half extent.
pub const WAITING_MONSTER_HALF: f64 = 16.0;
/// Omnicide boss actions (mg3).
pub const OLDNEW_CREDITS_ACTION: &str = "mg3:bosses:oldnew_credits";
pub const BOSS_END_ACTION: &str = "mg3:bosses:boss_end";

/// TS `Q1AddonServices` subset used by `commands.ts`: cvar reads and
/// writes plus the optional cheat-arsenal grant.
pub trait Q1AddonCommandServices {
    /// `services.cvar`.
    fn cvar(&self, name: &str) -> f64;
    /// `services.setCvar`.
    fn set_cvar(&mut self, name: &str, value: &str);
    /// `services.cheatArsenal?.(actor, category) ?? false`: true when
    /// the host already granted that category.
    fn cheat_arsenal(&mut self, actor: u64, category: &str) -> bool {
        let _ = (actor, category);
        false
    }
}

/// Fail-closed services: every cvar reads 0, writes are dropped.
pub struct NoAddonCommandServices;

impl Q1AddonCommandServices for NoAddonCommandServices {
    fn cvar(&self, _name: &str) -> f64 {
        0.0
    }

    fn set_cvar(&mut self, _name: &str, _value: &str) {}
}

fn emit_addon(game: &Q1EntityServices, kind: &str, detail: &str, token: Option<u64>, at: [f64; 3]) {
    game.host.emit(&Q1HostEvent {
        kind: kind.to_string(),
        detail: detail.to_string(),
        token,
        at,
    });
}

/// `base.campaign.readFlags` over the world actor.
fn read_campaign_flags(game: &Q1EntityServices) -> i32 {
    game.world_token
        .and_then(|w| game.entity(w))
        .map(|e| e.number("campaign_flags") as i32)
        .unwrap_or(0)
}

/// `base.campaign.writeFlags` over the world actor.
fn write_campaign_flags(game: &mut Q1EntityServices, flags: i32) {
    if let Some(world) = game.world_token {
        if let Some(actor) = game.entity_mut(world) {
            actor
                .fields
                .insert("campaign_flags".to_string(), format!("{}", f(flags as f64)));
        }
    }
}

fn world_number(game: &Q1EntityServices, key: &str) -> f64 {
    game.world_token
        .and_then(|w| game.entity(w))
        .map(|e| e.number(key))
        .unwrap_or(0.0)
}

fn set_world_number(game: &mut Q1EntityServices, key: &str, value: f64) {
    if let Some(world) = game.world_token {
        if let Some(actor) = game.entity_mut(world) {
            actor
                .fields
                .insert(key.to_string(), format!("{}", f(value)));
        }
    }
}

/// `noKeys` `setCount`: absolute count write; an existing entry keeps
/// its capacity, a fresh entry carries the given one.
fn configure_count(game: &mut Q1EntityServices, actor: u64, item: &str, count: usize, capacity: usize) {
    let key = format!("inv:{item}");
    let exists = game
        .entity(actor)
        .map(|e| e.fields.contains_key(&key))
        .unwrap_or(false);
    if let Some(player) = game.entity_mut(actor) {
        player.fields.insert(key, format!("{count}"));
    }
    let detail = if exists {
        format!("{item}:{count}")
    } else {
        format!("{item}:{count}:{capacity}")
    };
    let at = game.entity(actor).map(|e| e.origin).unwrap_or([0.0, 0.0, 0.0]);
    emit_addon(game, "inventory-configure", &detail, Some(actor), at);
}

/// Binary32 vector ops (TS `vadd`/`vsub`/`vscale`/`normalize`).
fn vadd(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] + b[0]), f(a[1] + b[1]), f(a[2] + b[2])]
}

fn vsub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] - b[0]), f(a[1] - b[1]), f(a[2] - b[2])]
}

fn vscale(a: [f64; 3], scale: f64) -> [f64; 3] {
    [f(a[0] * scale), f(a[1] * scale), f(a[2] * scale)]
}

fn normalize_vec(a: [f64; 3]) -> [f64; 3] {
    let dot = f(f(f(a[0] * a[0]) + f(a[1] * a[1])) + f(a[2] * a[2]));
    let magnitude = f(dot.sqrt());
    if magnitude == 0.0 {
        [0.0, 0.0, 0.0]
    } else {
        vscale(a, 1.0 / magnitude)
    }
}

/// `waitingMg3Monster`: the use hook is a registered `:start` hook.
fn waiting_mg3_monster(game: &Q1EntityServices, token: u64) -> bool {
    let name = match game.entity(token).and_then(|e| e.use_.clone()) {
        Some(name) => name,
        None => return false,
    };
    name.ends_with(":start") && game.named.contains(&name)
}

/// `cleanupMarkers`: remove every entity of one marker classname.
fn cleanup_markers(game: &mut Q1EntityServices, name: &str) -> Result<(), String> {
    let markers: Vec<u64> = game
        .entities
        .iter()
        .filter(|e| e.classname == name)
        .map(|e| e.token)
        .collect();
    for token in markers {
        game.remove(token)?;
    }
    Ok(())
}

/// `noKeys`: full ammo and arsenal, cheats-gated in multiplayer.
fn no_keys<S: Q1AddonCommandServices>(
    game: &mut Q1EntityServices,
    services: &mut S,
    actor: u64,
) -> Result<(), String> {
    if game.entity(actor).is_none() || !game.host.is_player(actor) {
        return Err("Addon command requires an admitted Q1 arsenal".to_string());
    }
    if (game.deathmatch != 0 || game.coop) && services.cvar("sv_cheats") == 0.0 {
        return Ok(());
    }
    let weapons = services.cheat_arsenal(actor, "weapons");
    let ammo = services.cheat_arsenal(actor, "ammo");
    if !ammo {
        for (item, count, capacity) in NOKEYS_AMMO {
            configure_count(game, actor, item, count, capacity);
        }
    }
    if !weapons {
        for weapon in NOKEYS_WEAPONS {
            configure_count(game, actor, &format!("q1:weapon/{weapon}"), 1, 1);
        }
        let _ = crate::q1_selection::select_weapon_live(game, actor, "rocketlauncher");
    }
    Ok(())
}

/// `omnicideQ1Addons`: fire targets, run the mg3 boss endings, remove
/// every live monster-flagged entity, then report the full count.
pub fn omnicide_addons(
    game: &mut Q1EntityServices,
    program: &str,
    actor: u64,
) -> Result<(), String> {
    let snapshot: Vec<u64> = game.entities.iter().map(|e| e.token).collect();
    for token in snapshot {
        let (movement_flags, target, killtarget, classname) = match game.entity(token) {
            Some(e) => (
                e.movement_flags,
                e.target.clone(),
                e.killtarget.clone(),
                e.classname.clone(),
            ),
            None => continue,
        };
        if !game.is_live(token) || (movement_flags & OMNICIDE_MOVE_FLAGS) == 0 {
            continue;
        }
        if !target.is_empty() || !killtarget.is_empty() {
            game.use_targets(token, Some(actor))?;
        }
        if program == "mg3" {
            if classname == "monster_oldone_new" {
                emit_addon(game, "music", "3:3", Some(token), [0.0, 0.0, 0.0]);
                emit_addon(game, "lightstyle", "0:m", Some(token), [0.0, 0.0, 0.0]);
                let handler = game.named.action_handler(OLDNEW_CREDITS_ACTION)?;
                handler(game, token)?;
            } else if classname == "monster_boss" {
                let handler = game.named.action_handler(BOSS_END_ACTION)?;
                handler(game, token)?;
            }
        }
        if game.is_live(token) {
            game.remove(token)?;
        }
    }
    let total = world_number(game, "totalMonsters");
    set_world_number(game, "killedMonsters", total);
    emit_addon(
        game,
        "monster-count",
        &format!("{}", total as i32),
        None,
        [0.0, 0.0, 0.0],
    );
    Ok(())
}

/// `handleQ1AddonImpulse`: returns true when the impulse was handled.
pub fn handle_addon_impulse<S: Q1AddonCommandServices>(
    game: &mut Q1EntityServices,
    ctx: &mut Q1AddonContext,
    services: &mut S,
    actor: u64,
    impulse: i32,
) -> Result<bool, String> {
    if ctx.program == "ctf" {
        return Ok(false);
    }
    if impulse == 219 {
        omnicide_addons(game, &ctx.program, actor)?;
        return Ok(true);
    }
    if ctx.program != "mg3" {
        if impulse == 99 {
            no_keys(game, services, actor)?;
            return Ok(true);
        }
        return Ok(false);
    }
    let flags = read_campaign_flags(game);
    if impulse == 11 {
        match first_missing_rune(flags) {
            Some(rune) => write_campaign_flags(game, flags | rune),
            None => emit_addon(
                game,
                "developer-message",
                "already has all runes!\n",
                Some(actor),
                [0.0, 0.0, 0.0],
            ),
        }
        return Ok(true);
    }
    if (101..=105).contains(&impulse) {
        write_campaign_flags(game, flags | rune_impulse_flag(impulse));
        return Ok(true);
    }
    match impulse {
        116 | 117 => {
            let field = if impulse == 116 {
                "secrethunter"
            } else {
                "exithunter"
            };
            let enabled = ctx.player_number(actor, field) == 0.0;
            ctx.set_player_number(actor, field, if enabled { 1.0 } else { 0.0 })?;
            if !enabled {
                cleanup_markers(
                    game,
                    if impulse == 116 {
                        "secret_marker"
                    } else {
                        "exit_marker"
                    },
                )?;
            }
            Ok(true)
        }
        119 | 121 => {
            let field = if impulse == 119 {
                "monsterhunter"
            } else {
                "buddha"
            };
            let value = if ctx.player_number(actor, field) == 0.0 {
                1.0
            } else {
                0.0
            };
            ctx.set_player_number(actor, field, value)?;
            Ok(true)
        }
        220 => {
            let base = match game.entity(actor) {
                Some(e) => e.effects,
                None => ctx.player_number(actor, "effects") as i32,
            };
            let effects = base | 8;
            if let Some(e) = game.entity_mut(actor) {
                e.effects = effects;
            }
            ctx.set_player_number(actor, "effects", effects as f64)?;
            emit_addon(
                game,
                "actor-effects",
                &format!("{effects}"),
                Some(actor),
                [0.0, 0.0, 0.0],
            );
            Ok(true)
        }
        222 => {
            let map = game.map_name.clone();
            emit_addon(game, "travel", &map, Some(actor), [0.0, 0.0, 0.0]);
            Ok(true)
        }
        223 => {
            if (flags & BLOODY_ACTIVE) != 0 {
                write_campaign_flags(game, flags & !BLOODY_ACTIVE);
            } else {
                write_campaign_flags(game, flags | BLOODY_ACTIVE | BLOODY_DISCOVERED);
                if services.cvar("skill") != 3.0 {
                    services.set_cvar("skill", "3");
                    game.skill = 3;
                }
            }
            Ok(true)
        }
        224 => {
            write_campaign_flags(game, flags ^ BLOODY_NEWGAME);
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// `debug-bounds` event: detail is `min;max;color;lifetime;depthTest`
/// with space-separated components; `at` carries the min corner.
fn emit_debug_bounds(
    game: &Q1EntityServices,
    min: [f64; 3],
    max: [f64; 3],
    color: i32,
    token: Option<u64>,
) {
    let detail = format!(
        "{} {} {};{} {} {};{};0;false",
        min[0], min[1], min[2], max[0], max[1], max[2], color
    );
    emit_addon(game, "debug-bounds", &detail, token, min);
}

/// `frameQ1AddonPlayer`: hunter markers plus monster debug bounds.
pub fn frame_addon_player(
    game: &mut Q1EntityServices,
    ctx: &Q1AddonContext,
    actor: u64,
    view_offset: [f64; 3],
) -> Result<(), String> {
    if ctx.program != "mg3" {
        return Ok(());
    }
    let Some((origin, _, _, _, _)) = game.body_state(actor) else {
        return Ok(());
    };
    let eye = vadd(origin, view_offset);
    for (field, classname, marker_name) in [
        ("secrethunter", "trigger_secret", "secret_marker"),
        ("exithunter", "trigger_changelevel", "exit_marker"),
    ] {
        if ctx.player_number(actor, field) == 0.0 {
            continue;
        }
        cleanup_markers(game, marker_name)?;
        let targets: Vec<u64> = game
            .entities
            .iter()
            .filter(|e| e.classname == classname)
            .map(|e| e.token)
            .collect();
        for token in targets {
            let Some((target_origin, _, _, bounds_min, bounds_max)) = game.body_state(token)
            else {
                continue;
            };
            let middle = vadd(target_origin, vscale(vadd(bounds_min, bounds_max), 0.5));
            let marker = game.create(marker_name, None, None);
            let trace = game.trace(eye, middle, Some(actor), false);
            let at = vsub(
                trace.end,
                vscale(normalize_vec(vsub(middle, eye)), HUNTER_MARKER_PULLBACK),
            );
            if let Some(created) = game.entity_mut(marker) {
                created.model = HUNTER_MARKER_MODEL.to_string();
                created.origin = at;
            }
            game.link(marker);
        }
    }
    if ctx.player_number(actor, "monsterhunter") != 0.0 {
        let snapshot: Vec<u64> = game.entities.iter().map(|e| e.token).collect();
        for token in snapshot {
            let Some((entity_origin, _, _, bounds_min, bounds_max)) = game.body_state(token)
            else {
                continue;
            };
            let movement_flags = game.entity(token).map(|e| e.movement_flags).unwrap_or(0);
            if (movement_flags & 32) != 0 && game.health(token) > 0.0 {
                emit_debug_bounds(
                    game,
                    vadd(entity_origin, bounds_min),
                    vadd(entity_origin, bounds_max),
                    MONSTERHUNTER_COLOR,
                    Some(token),
                );
            } else if waiting_mg3_monster(game, token) {
                let half = [WAITING_MONSTER_HALF; 3];
                emit_debug_bounds(
                    game,
                    vsub(entity_origin, half),
                    vadd(entity_origin, half),
                    WAITING_MONSTER_COLOR,
                    Some(token),
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod q1_addon_commands_tests {
    use super::*;

    #[test]
    fn campaign_flags() {
        assert_eq!(MG1_ALL_SIGILS, 31);
        assert_eq!(MG1_LAST_SIGIL_SHIFT, 6);
        assert_eq!(MG3_RUNE_MASK, 15);
        assert_eq!(mgr_sigil(), 31);
        assert_eq!(mg1_clear_last_sigil(0x7FF), 0x3F);
        assert_eq!(mg3_rune_count(15), 4);
        assert_eq!(mg3_rune_count(0), 0);
        assert_eq!(mg3_rune_count(5), 2);
        assert_eq!(first_missing_rune(5), Some(2));
        assert_eq!(first_missing_rune(15), None);
        assert_eq!(GIB_MONSTER_DAMAGE, 4000);
        assert_eq!(OMNICIDE_MOVE_FLAGS, 16416);
        assert_eq!(rune_impulse_flag(101), 1);
        assert_eq!(rune_impulse_flag(104), 8);
        assert_eq!(rune_impulse_flag(105), 15);
    }

    fn mgr_sigil() -> i32 {
        mg1_last_sigil((31 << 6) | 0x1F)
    }

    #[test]
    fn impulses() {
        assert!(is_developer_impulse("mg1", 219));
        assert!(is_developer_impulse("mg3", 219));
        assert!(!is_developer_impulse("mg2", 219));
        assert!(is_developer_impulse("mg3", 100));
        assert!(is_developer_impulse("mg3", 105));
        assert!(is_developer_impulse("mg3", 111));
        assert!(is_developer_impulse("mg3", 122));
        assert!(is_developer_impulse("mg3", 222));
        assert!(is_developer_impulse("mg3", 228));
        assert!(!is_developer_impulse("mg3", 106));
        assert!(!is_developer_impulse("mg3", 230));
        assert!(!is_developer_impulse("mg1", 100));
        assert_eq!(NOKEYS_AMMO.len(), 4);
        assert_eq!(NOKEYS_AMMO[3], ("q1:ammo/cells", 200, 100));
        assert_eq!(BLOODY_ACTIVE, 64);
        assert_eq!(BLOODY_DISCOVERED, 128);
        assert_eq!(BLOODY_NEWGAME, 256);
    }
}

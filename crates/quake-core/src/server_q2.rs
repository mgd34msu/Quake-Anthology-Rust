// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 server setting tables.
//! Pure core of `src/settings/server/q2.ts`: rerelease toggles,
//! spawn bit masks, and the deathmatch friendly-fire bit.
//!
//! Player/ctf rule defaults stay with the content rules modules.

/// One rerelease toggle: (id, cvar, label, default, applyAt).
pub struct RereleaseToggle {
    pub id: &'static str,
    pub cvar: &'static str,
    pub label: &'static str,
    pub default: bool,
    pub apply_at: &'static str,
}

pub const RERELEASE_TOGGLES: &[RereleaseToggle] = &[
    RereleaseToggle {
        id: "server:q2.random-items",
        cvar: "g_dm_random_items",
        label: "Random item respawns",
        default: false,
        apply_at: "live",
    },
    RereleaseToggle {
        id: "server:q2.no-quadfire-drop",
        cvar: "g_dm_no_quadfire_drop",
        label: "Prevent DualFire drop",
        default: false,
        apply_at: "live",
    },
    RereleaseToggle {
        id: "server:q2.instant-switch",
        cvar: "g_instant_weapon_switch",
        label: "Instant weapon switching",
        default: false,
        apply_at: "next-map",
    },
    RereleaseToggle {
        id: "server:q2.weapons-stay",
        cvar: "g_dm_weapons_stay",
        label: "Weapons stay",
        default: false,
        apply_at: "live",
    },
    RereleaseToggle {
        id: "server:q2.instant-items",
        cvar: "g_dm_instant_items",
        label: "Instant powerups",
        default: true,
        apply_at: "live",
    },
    RereleaseToggle {
        id: "server:q2.same-level",
        cvar: "g_dm_same_level",
        label: "Repeat current level",
        default: false,
        apply_at: "live",
    },
    RereleaseToggle {
        id: "server:q2.no-quad-drop",
        cvar: "g_dm_no_quad_drop",
        label: "Prevent Quad drop",
        default: false,
        apply_at: "live",
    },
    RereleaseToggle {
        id: "server:q2.no-stack-double",
        cvar: "g_dm_no_stack_double",
        label: "Disable stacked Double Damage",
        default: false,
        apply_at: "live",
    },
    RereleaseToggle {
        id: "server:q2.strong-mines",
        cvar: "g_dm_strong_mines",
        label: "Strong proximity mines",
        default: false,
        apply_at: "live",
    },
    RereleaseToggle {
        id: "server:q2.squad-respawn",
        cvar: "g_coop_squad_respawn",
        label: "Respawn near teammates",
        default: true,
        apply_at: "next-map",
    },
    RereleaseToggle {
        id: "server:q2.instanced-items",
        cvar: "g_coop_instanced_items",
        label: "Individual cooperative pickups",
        default: true,
        apply_at: "next-map",
    },
    RereleaseToggle {
        id: "server:q2.coop-lives",
        cvar: "g_coop_enable_lives",
        label: "Limited cooperative lives",
        default: false,
        apply_at: "next-map",
    },
    RereleaseToggle {
        id: "server:q2.player-collision",
        cvar: "g_coop_player_collision",
        label: "Cooperative player collision",
        default: false,
        apply_at: "next-map",
    },
    RereleaseToggle {
        id: "server:q2.force-respawn",
        cvar: "g_dm_force_respawn",
        label: "Force deathmatch respawn",
        default: false,
        apply_at: "live",
    },
    RereleaseToggle {
        id: "server:q2.no-fall-damage",
        cvar: "g_dm_no_fall_damage",
        label: "Disable deathmatch fall damage",
        default: false,
        apply_at: "live",
    },
    RereleaseToggle {
        id: "server:q2.farthest-spawn",
        cvar: "g_dm_spawn_farthest",
        label: "Farthest deathmatch spawn",
        default: true,
        apply_at: "live",
    },
    RereleaseToggle {
        id: "server:q2.allow-exit",
        cvar: "g_dm_allow_exit",
        label: "Allow deathmatch exits",
        default: false,
        apply_at: "live",
    },
];

/// Spawn exclusion bits on `dmflags` (mask, inverted).
pub struct SpawnBit {
    pub id: &'static str,
    pub mask: u32,
    pub inverted: bool,
}

pub const SPAWN_BITS: &[SpawnBit] = &[
    SpawnBit {
        id: "server:q2.no-health",
        mask: 1,
        inverted: false,
    },
    SpawnBit {
        id: "server:q2.no-powerups",
        mask: 2,
        inverted: false,
    },
    SpawnBit {
        id: "server:q2.no-armor",
        mask: 2048,
        inverted: false,
    },
];

/// Deathmatch friendly-fire bit: mask 256, inverted, default on.
pub const FRIENDLY_FIRE_MASK: u32 = 256;
pub const FRIENDLY_FIRE_CVAR: &str = "dmflags";

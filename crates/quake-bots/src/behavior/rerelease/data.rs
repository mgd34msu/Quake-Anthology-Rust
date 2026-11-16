// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease data vocab. Port of `bots/behavior/rerelease/data/`
//! (flag tables + source text + block parser + botdata readers).

pub const ITEM_FLAGS: [&str; 15] = [
    "health",
    "ammo",
    "armor",
    "weapon",
    "powerup",
    "dropped",
    "mega_item",
    "backpack",
    "zap_proof",
    "check_items",
    "objective",
    "rune",
    "key",
    "usable",
    "ignore_limits",
];

pub const WEAPON_FLAGS: [&str; 11] = [
    "melee",
    "hitscan",
    "projectile",
    "parabolic",
    "explosive",
    "sticky",
    "electric",
    "starting",
    "initial",
    "suitable",
    "rocket_jump",
];

pub const MONSTER_FLAGS: [&str; 8] = [
    "melee", "ranged", "aquatic", "flyer", "tank", "sponge", "turret", "neutral",
];

pub const DANGER_FLAGS: [&str; 10] = [
    "takes_damage",
    "ignore_if_team",
    "ignore_if_coop",
    "ignore_if_no_team_dmg",
    "timer_based",
    "nav_hazard",
    "check_velocity",
    "check_beam",
    "exploding_barrel",
    "update_pvs",
];

pub const INTERACTIONS: [&str; 5] = ["push", "shoot", "use", "ride", "touch"];

pub struct BotWeaponBinding {
    pub name: &'static str,
    pub bit: i32,
    pub classname: &'static str,
    pub ammo_classname: &'static str,
}

/// `BotObjectiveBindingT` (`data/knowledge-q2.ts`): one
/// team-owned objective pickup.
pub struct BotObjectiveBinding {
    pub classname: &'static str,
    pub team: i32,
}

pub const BOT_WEAPON_BINDINGS: [BotWeaponBinding; 21] = [
    BotWeaponBinding {
        name: "blaster",
        bit: 1 << 0,
        classname: "weapon_blaster",
        ammo_classname: "",
    },
    BotWeaponBinding {
        name: "chainfist",
        bit: 1 << 1,
        classname: "weapon_chainfist",
        ammo_classname: "",
    },
    BotWeaponBinding {
        name: "shotgun",
        bit: 1 << 2,
        classname: "weapon_shotgun",
        ammo_classname: "ammo_shells",
    },
    BotWeaponBinding {
        name: "super_shotgun",
        bit: 1 << 3,
        classname: "weapon_supershotgun",
        ammo_classname: "ammo_shells",
    },
    BotWeaponBinding {
        name: "machinegun",
        bit: 1 << 4,
        classname: "weapon_machinegun",
        ammo_classname: "ammo_bullets",
    },
    BotWeaponBinding {
        name: "chaingun",
        bit: 1 << 5,
        classname: "weapon_chaingun",
        ammo_classname: "ammo_bullets",
    },
    BotWeaponBinding {
        name: "etf_rifle",
        bit: 1 << 6,
        classname: "weapon_etf_rifle",
        ammo_classname: "ammo_flechettes",
    },
    BotWeaponBinding {
        name: "grenades",
        bit: 1 << 7,
        classname: "ammo_grenades",
        ammo_classname: "ammo_grenades",
    },
    BotWeaponBinding {
        name: "grenade_launcher",
        bit: 1 << 8,
        classname: "weapon_grenadelauncher",
        ammo_classname: "ammo_grenades",
    },
    BotWeaponBinding {
        name: "prox_launcher",
        bit: 1 << 9,
        classname: "weapon_proxlauncher",
        ammo_classname: "ammo_prox",
    },
    BotWeaponBinding {
        name: "rocket_launcher",
        bit: 1 << 10,
        classname: "weapon_rocketlauncher",
        ammo_classname: "ammo_rockets",
    },
    BotWeaponBinding {
        name: "hyperblaster",
        bit: 1 << 11,
        classname: "weapon_hyperblaster",
        ammo_classname: "ammo_cells",
    },
    BotWeaponBinding {
        name: "boomer",
        bit: 1 << 12,
        classname: "weapon_boomer",
        ammo_classname: "ammo_cells",
    },
    BotWeaponBinding {
        name: "plasmabeam",
        bit: 1 << 13,
        classname: "weapon_plasmabeam",
        ammo_classname: "ammo_cells",
    },
    BotWeaponBinding {
        name: "railgun",
        bit: 1 << 14,
        classname: "weapon_railgun",
        ammo_classname: "ammo_slugs",
    },
    BotWeaponBinding {
        name: "phalanx",
        bit: 1 << 15,
        classname: "weapon_phalanx",
        ammo_classname: "ammo_magslug",
    },
    BotWeaponBinding {
        name: "bfg",
        bit: 1 << 16,
        classname: "weapon_bfg",
        ammo_classname: "ammo_cells",
    },
    BotWeaponBinding {
        name: "disintegrator",
        bit: 1 << 17,
        classname: "weapon_disintegrator",
        ammo_classname: "ammo_disruptor",
    },
    BotWeaponBinding {
        name: "tesla",
        bit: 1 << 18,
        classname: "ammo_tesla",
        ammo_classname: "ammo_tesla",
    },
    BotWeaponBinding {
        name: "trap",
        bit: 1 << 19,
        classname: "ammo_trap",
        ammo_classname: "ammo_trap",
    },
    BotWeaponBinding {
        name: "grapple",
        bit: 1 << 20,
        classname: "weapon_grapple",
        ammo_classname: "",
    },
];

pub fn read_bot_source_text(read: &impl Fn(&str) -> Option<Vec<u8>>, path: &str) -> Option<String> {
    let bytes = read(path)?;
    let mut end = bytes.len();
    while end > 0 && bytes[end - 1] == 0 {
        end -= 1;
    }
    Some(bytes[..end].iter().map(|&b| b as char).collect())
}

pub mod blockparse;
pub mod botdata;
pub mod knowledge;
pub mod knowledge_q2;

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 shared definition enums. Pure core of
//! `src/content/q3/base/shared/definitions.ts`: game/team/item/entity-type/
//! persistent/stat indices, stat schemas, and weapon availability.

pub const DEFAULT_GRAVITY: i32 = 800;
pub const GIB_HEALTH: i32 = -40;
pub const ARMOR_PROTECTION: f64 = 0.66;
pub const MAX_ITEMS: usize = 256;
pub const EVENT_VALID_MSEC: i32 = 300;
pub const EV_EVENT_BIT1: i32 = 0x100;
pub const EV_EVENT_BITS: i32 = 0x300;

pub const GT_FFA: i32 = 0;
pub const GT_TOURNAMENT: i32 = 1;
pub const GT_SINGLE_PLAYER: i32 = 2;
pub const GT_TEAM: i32 = 3;
pub const GT_CTF: i32 = 4;
pub const GT_1FCTF: i32 = 5;
pub const GT_OBELISK: i32 = 6;
pub const GT_HARVESTER: i32 = 7;
pub const GT_MAX_GAME_TYPE: i32 = 8;

pub const TEAM_FREE: i32 = 0;
pub const TEAM_RED: i32 = 1;
pub const TEAM_BLUE: i32 = 2;
pub const TEAM_SPECTATOR: i32 = 3;
pub const TEAM_NUM_TEAMS: i32 = 4;

pub const IT_BAD: i32 = 0;
pub const IT_WEAPON: i32 = 1;
pub const IT_AMMO: i32 = 2;
pub const IT_ARMOR: i32 = 3;
pub const IT_HEALTH: i32 = 4;
pub const IT_POWERUP: i32 = 5;
pub const IT_HOLDABLE: i32 = 6;
pub const IT_PERSISTANT_POWERUP: i32 = 7;
pub const IT_TEAM: i32 = 8;

pub const ET_GENERAL: i32 = 0;
pub const ET_PLAYER: i32 = 1;
pub const ET_ITEM: i32 = 2;
pub const ET_MISSILE: i32 = 3;
pub const ET_MOVER: i32 = 4;
pub const ET_BEAM: i32 = 5;
pub const ET_PORTAL: i32 = 6;
pub const ET_SPEAKER: i32 = 7;
pub const ET_PUSH_TRIGGER: i32 = 8;
pub const ET_TELEPORT_TRIGGER: i32 = 9;
pub const ET_INVISIBLE: i32 = 10;
pub const ET_GRAPPLE: i32 = 11;
pub const ET_TEAM: i32 = 12;
pub const ET_EVENTS: i32 = 13;

pub const PERS_SCORE: i32 = 0;
pub const PERS_HITS: i32 = 1;
pub const PERS_RANK: i32 = 2;
pub const PERS_TEAM: i32 = 3;
pub const PERS_SPAWN_COUNT: i32 = 4;
pub const PERS_PLAYEREVENTS: i32 = 5;
pub const PERS_ATTACKER: i32 = 6;
pub const PERS_ATTACKEE_ARMOR: i32 = 7;
pub const PERS_KILLED: i32 = 8;
pub const PERS_IMPRESSIVE_COUNT: i32 = 9;
pub const PERS_EXCELLENT_COUNT: i32 = 10;
pub const PERS_DEFEND_COUNT: i32 = 11;
pub const PERS_ASSIST_COUNT: i32 = 12;
pub const PERS_GAUNTLET_FRAG_COUNT: i32 = 13;
pub const PERS_CAPTURES: i32 = 14;
pub const PERS_SLOTS: usize = 16;

/// Q3 product (`Product` in `definitions.ts`: `"baseq3" | "missionpack"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Product {
    #[default]
    Baseq3,
    Missionpack,
}

impl Product {
    /// Product string literal (`"baseq3"` / `"missionpack"`).
    pub fn as_str(self) -> &'static str {
        match self {
            Product::Baseq3 => "baseq3",
            Product::Missionpack => "missionpack",
        }
    }

    /// Parse a product string literal.
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "baseq3" => Some(Product::Baseq3),
            "missionpack" => Some(Product::Missionpack),
            _ => None,
        }
    }

    /// Whether this product is the missionpack expansion.
    pub fn is_missionpack(self) -> bool {
        self == Product::Missionpack
    }
}

impl From<Product> for bool {
    fn from(product: Product) -> Self {
        product.is_missionpack()
    }
}

impl From<bool> for Product {
    fn from(missionpack: bool) -> Self {
        if missionpack {
            Product::Missionpack
        } else {
            Product::Baseq3
        }
    }
}

/// Game type (`GameType` in `definitions.ts`, `GT_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameType {
    Ffa = 0,
    Tournament = 1,
    SinglePlayer = 2,
    Team = 3,
    Ctf = 4,
    OneFlagCtf = 5,
    Obelisk = 6,
    Harvester = 7,
    MaxGameType = 8,
}

/// Team (`Team` in `definitions.ts`, `TEAM_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Team {
    Free = 0,
    Red = 1,
    Blue = 2,
    Spectator = 3,
    NumTeams = 4,
}

/// Item type (`ItemType` in `definitions.ts`, `IT_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemType {
    Bad = 0,
    Weapon = 1,
    Ammo = 2,
    Armor = 3,
    Health = 4,
    Powerup = 5,
    Holdable = 6,
    PersistantPowerup = 7,
    Team = 8,
}

/// Entity type (`EntityType` in `definitions.ts`, `ET_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityType {
    General = 0,
    Player = 1,
    Item = 2,
    Missile = 3,
    Mover = 4,
    Beam = 5,
    Portal = 6,
    Speaker = 7,
    PushTrigger = 8,
    TeleportTrigger = 9,
    Invisible = 10,
    Grapple = 11,
    Team = 12,
    Events = 13,
}

/// Persistent index (`PersistentIndex` in `definitions.ts`, `PERS_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PersistentIndex {
    Score = 0,
    Hits = 1,
    Rank = 2,
    Team = 3,
    SpawnCount = 4,
    PlayerEvents = 5,
    Attacker = 6,
    AttackeeArmor = 7,
    Killed = 8,
    ImpressiveCount = 9,
    ExcellentCount = 10,
    DefendCount = 11,
    AssistCount = 12,
    GauntletFragCount = 13,
    Captures = 14,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatSchema {
    pub health: i32,
    pub holdable_item: i32,
    pub weapons: i32,
    pub armor: i32,
    pub dead_yaw: i32,
    pub clients_ready: i32,
    pub max_health: i32,
}

/// Base Q3 stat schema.
pub const BASE_STATS: StatSchema = StatSchema {
    health: 0,
    holdable_item: 1,
    weapons: 2,
    armor: 3,
    dead_yaw: 4,
    clients_ready: 5,
    max_health: 6,
};
/// Missionpack stat schema (persistent powerup shifts the rest by one).
pub const MISSIONPACK_STATS: StatSchema = StatSchema {
    health: 0,
    holdable_item: 1,
    weapons: 3,
    armor: 4,
    dead_yaw: 5,
    clients_ready: 6,
    max_health: 7,
};
/// Missionpack persistent-powerup stat index.
pub const STAT_PERSISTANT_POWERUP: i32 = 2;

/// Stat schema for a product (missionpack shifts past index 2).
pub fn stat_schema(missionpack: bool) -> StatSchema {
    if missionpack {
        MISSIONPACK_STATS
    } else {
        BASE_STATS
    }
}

/// Weapon count per product (base 11, missionpack 14).
pub fn weapon_count(missionpack: bool) -> i32 {
    if missionpack {
        14
    } else {
        11
    }
}

/// Weapon availability: strictly between WP_NONE and the product count.
pub fn weapon_available(missionpack: bool, weapon: i32) -> bool {
    weapon > 0 && weapon < weapon_count(missionpack)
}

impl StatSchema {
    /// Shift applied past the persistent-powerup slot.
    pub fn persistent_shift(&self) -> i32 {
        self.max_health - BASE_STATS.max_health
    }
}

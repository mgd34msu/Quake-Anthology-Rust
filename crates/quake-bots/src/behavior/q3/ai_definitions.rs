#![allow(non_camel_case_types)]
// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot constants translated from id Software's `game/ai_main.h`,
//! `ai_dmq3.h`, `inv.h`, `chars.h`, `match.h` and `syn.h`.
//! Port of `bots/behavior/q3/ai-definitions.ts`.

/// Re-exported from the TS original (`export { MAX_ITEMS } from
/// `../../../content/q3/base/shared/definitions.ts``).
pub use super::ai_state::MAX_ITEMS;

pub const BOT_SETTINGS_PATH_LENGTH: usize = 144;
pub const MAX_PROXMINES: usize = 64;
pub const MAX_ACTIVATESTACK: usize = 8;
pub const MAX_ACTIVATEAREAS: usize = 32;
pub const MAX_WAYPOINTS: usize = 128;
pub const MAX_NODESWITCHES: usize = 50;

#[repr(i32)]
pub enum BotFlag {
    STRAFERIGHT = 1,
    ATTACKED = 2,
    ATTACKJUMPED = 4,
    AIMATENEMY = 8,
    AVOIDRIGHT = 16,
    IDEALVIEWSET = 32,
    FIGHTSUICIDAL = 64,
}

#[repr(i32)]
pub enum BotLongTermGoal {
    NONE = 0,
    TEAMHELP = 1,
    TEAMACCOMPANY = 2,
    DEFENDKEYAREA = 3,
    GETFLAG = 4,
    RUSHBASE = 5,
    RETURNFLAG = 6,
    CAMP = 7,
    CAMPORDER = 8,
    PATROL = 9,
    GETITEM = 10,
    KILL = 11,
    HARVEST = 12,
    ATTACKENEMYBASE = 13,
    MAKELOVE_UNDER = 14,
    MAKELOVE_ONTOP = 15,
}

pub const TEAM_HELP_TIME: i32 = 60;
pub const TEAM_ACCOMPANY_TIME: i32 = 600;
pub const TEAM_DEFENDKEYAREA_TIME: i32 = 600;
pub const TEAM_CAMP_TIME: i32 = 600;
pub const TEAM_PATROL_TIME: i32 = 600;
pub const TEAM_LEAD_TIME: i32 = 600;
pub const TEAM_GETITEM_TIME: i32 = 60;
pub const TEAM_KILL_SOMEONE: i32 = 180;
pub const TEAM_ATTACKENEMYBASE_TIME: i32 = 600;
pub const TEAM_HARVEST_TIME: i32 = 120;
pub const CTF_GETFLAG_TIME: i32 = 600;
pub const CTF_RUSHBASE_TIME: i32 = 120;
pub const CTF_RETURNFLAG_TIME: i32 = 180;
pub const CTF_ROAM_TIME: i32 = 60;

#[repr(i32)]
pub enum BotPatrolFlag {
    LOOP = 1,
    REVERSE = 2,
    BACK = 4,
}

#[repr(i32)]
pub enum BotTeamTaskPreference {
    DEFENDER = 1,
    ATTACKER = 2,
}

#[repr(i32)]
pub enum BotCtfStrategy {
    AGRESSIVE = 1,
}

#[repr(i32)]
pub enum BotPresenceType {
    NONE = 1,
    NORMAL = 2,
    CROUCH = 4,
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotCtfFlag {
    NONE = 0,
    RED = 1,
    BLUE = 2,
}

pub const CTF_SKIN_REDTEAM: &str = "red";
pub const CTF_SKIN_BLUETEAM: &str = "blue";

/// `inv.h` indexes shared by both products, including unused holes.
#[repr(i32)]
pub enum BotInventory {
    NONE = 0,
    ARMOR = 1,
    GAUNTLET = 4,
    SHOTGUN = 5,
    MACHINEGUN = 6,
    GRENADELAUNCHER = 7,
    ROCKETLAUNCHER = 8,
    LIGHTNING = 9,
    RAILGUN = 10,
    PLASMAGUN = 11,
    BFG10K = 13,
    GRAPPLINGHOOK = 14,
    NAILGUN = 15,
    PROXLAUNCHER = 16,
    CHAINGUN = 17,
    SHELLS = 18,
    BULLETS = 19,
    GRENADES = 20,
    CELLS = 21,
    LIGHTNINGAMMO = 22,
    ROCKETS = 23,
    SLUGS = 24,
    BFGAMMO = 25,
    NAILS = 26,
    MINES = 27,
    BELT = 28,
    HEALTH = 29,
    TELEPORTER = 30,
    MEDKIT = 31,
    KAMIKAZE = 32,
    PORTAL = 33,
    INVULNERABILITY = 34,
    QUAD = 35,
    ENVIRONMENTSUIT = 36,
    HASTE = 37,
    INVISIBILITY = 38,
    REGEN = 39,
    FLIGHT = 40,
    SCOUT = 41,
    GUARD = 42,
    DOUBLER = 43,
    AMMOREGEN = 44,
    REDFLAG = 45,
    BLUEFLAG = 46,
    NEUTRALFLAG = 47,
    REDCUBE = 48,
    BLUECUBE = 49,
    ENEMY_HORIZONTAL_DIST = 200,
    ENEMY_HEIGHT = 201,
    NUM_VISIBLE_ENEMIES = 202,
    NUM_VISIBLE_TEAMMATES = 203,
}

#[repr(i32)]
pub enum BotModelIndex {
    ARMORSHARD = 1,
    ARMORCOMBAT = 2,
    ARMORBODY = 3,
    HEALTHSMALL = 4,
    HEALTH = 5,
    HEALTHLARGE = 6,
    HEALTHMEGA = 7,
    GAUNTLET = 8,
    SHOTGUN = 9,
    MACHINEGUN = 10,
    GRENADELAUNCHER = 11,
    ROCKETLAUNCHER = 12,
    LIGHTNING = 13,
    RAILGUN = 14,
    PLASMAGUN = 15,
    BFG10K = 16,
    GRAPPLINGHOOK = 17,
    SHELLS = 18,
    BULLETS = 19,
    GRENADES = 20,
    CELLS = 21,
    LIGHTNINGAMMO = 22,
    ROCKETS = 23,
    SLUGS = 24,
    BFGAMMO = 25,
    TELEPORTER = 26,
    MEDKIT = 27,
    QUAD = 28,
    ENVIRONMENTSUIT = 29,
    HASTE = 30,
    INVISIBILITY = 31,
    REGEN = 32,
    FLIGHT = 33,
    REDFLAG = 34,
    BLUEFLAG = 35,
    KAMIKAZE = 36,
    PORTAL = 37,
    INVULNERABILITY = 38,
    NAILS = 39,
    MINES = 40,
    BELT = 41,
    SCOUT = 42,
    GUARD = 43,
    DOUBLER = 44,
    AMMOREGEN = 45,
    NEUTRALFLAG = 46,
    REDCUBE = 47,
    BLUECUBE = 48,
    NAILGUN = 49,
    PROXLAUNCHER = 50,
    CHAINGUN = 51,
}

#[repr(i32)]
pub enum BotCharacteristic {
    NAME = 0,
    GENDER = 1,
    ATTACK_SKILL = 2,
    WEAPONWEIGHTS = 3,
    VIEW_FACTOR = 4,
    VIEW_MAXCHANGE = 5,
    REACTIONTIME = 6,
    AIM_ACCURACY = 7,
    AIM_ACCURACY_MACHINEGUN = 8,
    AIM_ACCURACY_SHOTGUN = 9,
    AIM_ACCURACY_ROCKETLAUNCHER = 10,
    AIM_ACCURACY_GRENADELAUNCHER = 11,
    AIM_ACCURACY_LIGHTNING = 12,
    AIM_ACCURACY_PLASMAGUN = 13,
    AIM_ACCURACY_RAILGUN = 14,
    AIM_ACCURACY_BFG10K = 15,
    AIM_SKILL = 16,
    AIM_SKILL_ROCKETLAUNCHER = 17,
    AIM_SKILL_GRENADELAUNCHER = 18,
    AIM_SKILL_PLASMAGUN = 19,
    AIM_SKILL_BFG10K = 20,
    CHAT_FILE = 21,
    CHAT_NAME = 22,
    CHAT_CPM = 23,
    CHAT_INSULT = 24,
    CHAT_MISC = 25,
    CHAT_STARTENDLEVEL = 26,
    CHAT_ENTEREXITGAME = 27,
    CHAT_KILL = 28,
    CHAT_DEATH = 29,
    CHAT_ENEMYSUICIDE = 30,
    CHAT_HITTALKING = 31,
    CHAT_HITNODEATH = 32,
    CHAT_HITNOKILL = 33,
    CHAT_RANDOM = 34,
    CHAT_REPLY = 35,
    CROUCHER = 36,
    JUMPER = 37,
    WEAPONJUMPING = 38,
    GRAPPLE_USER = 39,
    ITEMWEIGHTS = 40,
    AGGRESSION = 41,
    SELFPRESERVATION = 42,
    VENGEFULNESS = 43,
    CAMPER = 44,
    EASY_FRAGGER = 45,
    ALERTNESS = 46,
    FIRETHROTTLE = 47,
    WALKER = 48,
}

pub const BOT_CHAT_ESCAPE: char = '\u{0019}';

#[repr(i32)]
pub enum BotMatchContext {
    MISC = 2,
    INITIALTEAMCHAT = 4,
    TIME = 8,
    TEAMMATE = 16,
    ADDRESSEE = 32,
    PATROLKEYAREA = 64,
    REPLYCHAT = 128,
    CTF = 256,
}

#[repr(i32)]
pub enum BotMessage {
    NEWLEADER = 1,
    ENTERGAME = 2,
    HELP = 3,
    ACCOMPANY = 4,
    DEFENDKEYAREA = 5,
    RUSHBASE = 6,
    GETFLAG = 7,
    STARTTEAMLEADERSHIP = 8,
    STOPTEAMLEADERSHIP = 9,
    WHOISTEAMLAEDER = 10,
    WAIT = 11,
    WHATAREYOUDOING = 12,
    JOINSUBTEAM = 13,
    LEAVESUBTEAM = 14,
    CREATENEWFORMATION = 15,
    FORMATIONPOSITION = 16,
    FORMATIONSPACE = 17,
    DOFORMATION = 18,
    DISMISS = 19,
    CAMP = 20,
    CHECKPOINT = 21,
    PATROL = 22,
    LEADTHEWAY = 23,
    GETITEM = 24,
    KILL = 25,
    WHEREAREYOU = 26,
    RETURNFLAG = 27,
    WHATISMYCOMMAND = 28,
    WHICHTEAM = 29,
    TASKPREFERENCE = 30,
    ATTACKENEMYBASE = 31,
    HARVEST = 32,
    SUICIDE = 33,
    ME = 100,
    EVERYONE = 101,
    MULTIPLENAMES = 102,
    NAME = 103,
    PATROLKEYAREA = 104,
    MINUTES = 105,
    SECONDS = 106,
    FOREVER = 107,
    FORALONGTIME = 108,
    FORAWHILE = 109,
    CHATALL = 200,
    CHATTEAM = 201,
    CHATTELL = 202,
    CTF = 300,
}

pub struct BotMatchSubtype;
impl BotMatchSubtype {
    pub const SOMEWHERE: i32 = 0;
    pub const NEARITEM: i32 = 1;
    pub const ADDRESSED: i32 = 2;
    pub const METER: i32 = 4;
    pub const FEET: i32 = 8;
    pub const TIME: i32 = 16;
    pub const HERE: i32 = 32;
    pub const THERE: i32 = 64;
    pub const I: i32 = 128;
    pub const MORE: i32 = 256;
    pub const BACK: i32 = 512;
    pub const REVERSE: i32 = 1024;
    pub const SOMEONE: i32 = 2048;
    pub const GOTFLAG: i32 = 4096;
    pub const CAPTUREDFLAG: i32 = 8192;
    pub const RETURNEDFLAG: i32 = 16384;
    pub const TEAM: i32 = 32768;
    pub const ONEFLAG_CTF_GOTFLAG: i32 = 65535;
    pub const DEFENDER: i32 = 1;
    pub const ATTACKER: i32 = 2;
    pub const ROAMER: i32 = 4;
}

pub struct BotMatchVariable;
impl BotMatchVariable {
    pub const THE_ENEMY: i32 = 7;
    pub const THE_TEAM: i32 = 7;
    pub const NETNAME: i32 = 0;
    pub const PLACE: i32 = 1;
    pub const FLAG: i32 = 1;
    pub const MESSAGE: i32 = 2;
    pub const ADDRESSEE: i32 = 2;
    pub const ITEM: i32 = 3;
    pub const TEAMMATE: i32 = 4;
    pub const TEAMNAME: i32 = 4;
    pub const ENEMY: i32 = 4;
    pub const KEYAREA: i32 = 5;
    pub const FORMATION: i32 = 5;
    pub const POSITION: i32 = 5;
    pub const NUMBER: i32 = 5;
    pub const TIME: i32 = 6;
    pub const NAME: i32 = 6;
    pub const MORE: i32 = 6;
}

#[repr(u32)]
pub enum BotSynonymContext {
    ALL = 0xffffffff,
    NORMAL = 1,
    NEARBYITEM = 2,
    CTFREDTEAM = 4,
    CTFBLUETEAM = 8,
    REPLY = 16,
    OBELISKREDTEAM = 32,
    OBELISKBLUETEAM = 64,
    HARVESTERREDTEAM = 128,
    HARVESTERBLUETEAM = 256,
    NAMES = 1024,
}

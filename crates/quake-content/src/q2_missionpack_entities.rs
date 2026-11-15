// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 missionpack entities. Pure core of
//! `src/content/q2/missionpacks/entities/movers.ts` and `rogue.ts`.
//! Entity wiring, trace, and scheduling stay host-bound.

/// Platform speed: (0 -> 20, else *0.1) with deathmatch x2.
pub fn plat_speed(speed: f64, deathmatch: bool) -> f64 {
    let base = if speed == 0.0 { 20.0 } else { speed * 0.1 };
    if deathmatch {
        base * 2.0
    } else {
        base
    }
}
/// Platform lip margin (8).
pub const PLAT_LIP: f64 = 8.0;
/// Bobbing speed/accel/decel (50).
pub const BOB_SPEED: f64 = 50.0;
/// Crusher damage multiplier in deathmatch (2).
pub const CRUSH_MULTIPLIER: f64 = 2.0;
/// Rogue killtarget damage (100000).
pub const KILL_DAMAGE: f64 = 100000.0;

#[cfg(test)]
mod entity_tests {
    use super::*;

    #[test]
    fn movers() {
        assert_eq!(plat_speed(0.0, false), 20.0);
        assert_eq!(plat_speed(100.0, false), 10.0);
        assert_eq!(plat_speed(100.0, true), 20.0);
        assert_eq!(plat_speed(0.0, true), 40.0);
        assert_eq!(PLAT_LIP, 8.0);
        assert_eq!(BOB_SPEED, 50.0);
        assert_eq!(CRUSH_MULTIPLIER, 2.0);
        assert_eq!(KILL_DAMAGE, 100000.0);
    }
}

// ---------------------------------------------------------------------------
// Entity assembly: port of `Q2MissionPackEntities`
// (`src/content/q2/missionpacks/entities/index.ts`): xatrix vs rogue
// sources plus rogue movers, callbacks merged source-then-movers.
// ---------------------------------------------------------------------------

/// Pack selector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityPack {
    Xatrix,
    Rogue,
}

/// Xatrix spawn classnames (`Q2XatrixEntities::spawn` switch).
pub const XATRIX_ENTITY_CLASSNAMES: &[&str] = &[
    "rotating_light",
    "func_object_repair",
    "misc_viper_missile",
    "misc_amb4",
    "misc_nuke",
    "misc_crashviper",
    "misc_transport",
    "target_mal_laser",
];

/// Rogue spawn classnames (`Q2RogueEntities::spawn` switch).
pub const ROGUE_ENTITY_CLASSNAMES: &[&str] = &[
    "info_teleport_destination",
    "trigger_teleport",
    "trigger_disguise",
    "target_steam",
    "target_anger",
    "target_killplayers",
    "target_blacklight",
    "target_orb",
    "misc_nuke_core",
];

/// Rogue mover spawn classnames (`Q2RogueMovers::spawn`).
pub const MOVER_CLASSNAMES: &[&str] = &["func_plat2", "func_door_secret2", "func_force_wall"];

/// Xatrix think callbacks.
pub const XATRIX_THINK: &[&str] = &[
    "rotating_light_alarm",
    "object_repair_sparks",
    "object_repair_dead",
    "object_repair_fx",
    "amb4_think",
    "mal_laser_think",
    "target_laser_think",
];
/// Xatrix use callbacks.
pub const XATRIX_USE: &[&str] = &["rotating_light_use", "misc_viper_missile_use", "use_nuke", "target_mal_laser_use"];
/// Xatrix die callbacks.
pub const XATRIX_DIE: &[&str] = &["rotating_light_killed"];
/// Rogue think callbacks.
pub const ROGUE_THINK: &[&str] = &["target_steam_start", "blacklight_think", "orb_think"];
/// Rogue touch callbacks.
pub const ROGUE_TOUCH: &[&str] = &["trigger_teleport_touch", "trigger_disguise_touch"];
/// Rogue use callbacks.
pub const ROGUE_USE: &[&str] = &[
    "trigger_teleport_use",
    "trigger_disguise_use",
    "use_target_steam",
    "target_anger_use",
    "target_killplayers_use",
    "misc_nuke_core_use",
];
/// Mover think callbacks.
pub const MOVER_THINK: &[&str] = &[
    "plat2_go_up",
    "plat2_go_down",
    "plat2_hit_top",
    "plat2_hit_bottom",
    "fd_secret_move1",
    "fd_secret_move2",
    "fd_secret_move3",
    "fd_secret_move4",
    "fd_secret_move5",
    "fd_secret_move6",
    "fd_secret_done",
    "force_wall_think",
];
/// Mover use callbacks.
pub const MOVER_USE: &[&str] = &["Use_Plat2", "plat2_activate", "fd_secret_use", "force_wall_use"];
/// Mover touch callbacks.
pub const MOVER_TOUCH: &[&str] = &["Touch_Plat_Center2", "secret_touch"];
/// Mover die callbacks.
pub const MOVER_DIE: &[&str] = &["fd_secret_killed"];
/// Mover blocked callbacks.
pub const MOVER_BLOCKED: &[&str] = &["plat2_blocked", "secret_blocked"];

/// Callback tables for an entity classname group.
#[derive(Clone, Debug, PartialEq)]
pub struct EntityCallbacks {
    pub think: Vec<&'static str>,
    pub use_: Vec<&'static str>,
    pub touch: Vec<&'static str>,
    pub die: Vec<&'static str>,
    pub blocked: Vec<&'static str>,
}

/// Pack owning a classname, or None.
pub fn entity_pack(classname: &str) -> Option<EntityPack> {
    if XATRIX_ENTITY_CLASSNAMES.contains(&classname) {
        Some(EntityPack::Xatrix)
    } else if ROGUE_ENTITY_CLASSNAMES.contains(&classname) {
        Some(EntityPack::Rogue)
    } else {
        None
    }
}

/// Whether a classname is a rogue mover.
pub fn is_mover(classname: &str) -> bool {
    MOVER_CLASSNAMES.contains(&classname)
}

/// Spawn dispatch mirroring `Q2MissionPackEntities::spawn`: rogue tries
/// the source first, then movers; xatrix is source-only.
pub fn entity_spawn(classname: &str, pack: EntityPack) -> bool {
    match pack {
        EntityPack::Xatrix => XATRIX_ENTITY_CLASSNAMES.contains(&classname),
        EntityPack::Rogue => ROGUE_ENTITY_CLASSNAMES.contains(&classname) || MOVER_CLASSNAMES.contains(&classname),
    }
}

/// Merged callbacks for a pack (source then movers, TS spread order).
pub fn merged_callbacks(pack: EntityPack) -> EntityCallbacks {
    match pack {
        EntityPack::Xatrix => EntityCallbacks {
            think: XATRIX_THINK.to_vec(),
            use_: XATRIX_USE.to_vec(),
            touch: Vec::new(),
            die: XATRIX_DIE.to_vec(),
            blocked: Vec::new(),
        },
        EntityPack::Rogue => {
            let mut think = ROGUE_THINK.to_vec();
            think.extend(MOVER_THINK.iter().copied());
            let mut use_ = ROGUE_USE.to_vec();
            use_.extend(MOVER_USE.iter().copied());
            let mut touch = ROGUE_TOUCH.to_vec();
            touch.extend(MOVER_TOUCH.iter().copied());
            EntityCallbacks { think, use_, touch, die: MOVER_DIE.to_vec(), blocked: MOVER_BLOCKED.to_vec() }
        }
    }
}

/// Callbacks for one classname: mover / xatrix / rogue / empty.
pub fn callbacks_for(classname: &str) -> EntityCallbacks {
    if is_mover(classname) {
        EntityCallbacks {
            think: MOVER_THINK.to_vec(),
            use_: MOVER_USE.to_vec(),
            touch: MOVER_TOUCH.to_vec(),
            die: MOVER_DIE.to_vec(),
            blocked: MOVER_BLOCKED.to_vec(),
        }
    } else {
        match entity_pack(classname) {
            Some(EntityPack::Xatrix) => merged_callbacks(EntityPack::Xatrix),
            Some(EntityPack::Rogue) => EntityCallbacks {
                think: ROGUE_THINK.to_vec(),
                use_: ROGUE_USE.to_vec(),
                touch: ROGUE_TOUCH.to_vec(),
                die: Vec::new(),
                blocked: Vec::new(),
            },
            None => EntityCallbacks {
                think: Vec::new(),
                use_: Vec::new(),
                touch: Vec::new(),
                die: Vec::new(),
                blocked: Vec::new(),
            },
        }
    }
}

/// Rogue entities checkpoint (`Q2RogueEntitiesCheckpoint`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RogueEntitiesCheckpoint {
    pub steam_id: u32,
}

impl Default for RogueEntitiesCheckpoint {
    fn default() -> Self {
        Self { steam_id: 0 }
    }
}

/// Capture for a pack: rogue captures its steam id, xatrix defaults to 0.
pub fn capture_checkpoint(pack: EntityPack, steam_id: u32) -> RogueEntitiesCheckpoint {
    match pack {
        EntityPack::Rogue => RogueEntitiesCheckpoint { steam_id },
        EntityPack::Xatrix => RogueEntitiesCheckpoint { steam_id: 0 },
    }
}

#[cfg(test)]
mod entity_assembly_tests {
    use super::*;

    #[test]
    fn packs_and_spawn() {
        assert_eq!(entity_pack("rotating_light"), Some(EntityPack::Xatrix));
        assert_eq!(entity_pack("target_steam"), Some(EntityPack::Rogue));
        assert_eq!(entity_pack("monster_gekk"), None);
        assert!(is_mover("func_plat2"));
        assert!(is_mover("func_force_wall"));
        assert!(!is_mover("rotating_light"));
        assert!(entity_spawn("misc_transport", EntityPack::Xatrix));
        assert!(!entity_spawn("target_steam", EntityPack::Xatrix));
        assert!(entity_spawn("target_steam", EntityPack::Rogue));
        assert!(entity_spawn("func_plat2", EntityPack::Rogue));
        assert!(!entity_spawn("func_plat2", EntityPack::Xatrix));
        assert!(!entity_spawn("monster_gekk", EntityPack::Rogue));
    }

    #[test]
    fn callbacks_merge_order() {
        let rogue = merged_callbacks(EntityPack::Rogue);
        assert_eq!(rogue.think.len(), 3 + 12);
        assert_eq!(rogue.think[0], "target_steam_start");
        assert_eq!(rogue.think[3], "plat2_go_up");
        assert_eq!(rogue.use_.len(), 6 + 4);
        assert_eq!(rogue.touch.len(), 2 + 2);
        assert_eq!(rogue.die, vec!["fd_secret_killed"]);
        assert_eq!(rogue.blocked, vec!["plat2_blocked", "secret_blocked"]);
        let xatrix = merged_callbacks(EntityPack::Xatrix);
        assert_eq!(xatrix.think.len(), 7);
        assert_eq!(xatrix.use_.len(), 4);
        assert!(xatrix.touch.is_empty());
        let plat = callbacks_for("func_plat2");
        assert_eq!(plat.think.len(), 12);
        let steam = callbacks_for("target_steam");
        assert_eq!(steam.think.len(), 3);
        assert!(steam.die.is_empty());
        let unknown = callbacks_for("monster_gekk");
        assert!(unknown.think.is_empty());
    }

    #[test]
    fn checkpoint_defaults() {
        assert_eq!(capture_checkpoint(EntityPack::Rogue, 7).steam_id, 7);
        assert_eq!(capture_checkpoint(EntityPack::Xatrix, 7).steam_id, 0);
        assert_eq!(RogueEntitiesCheckpoint::default().steam_id, 0);
        assert_eq!(XATRIX_ENTITY_CLASSNAMES.len(), 8);
        assert_eq!(ROGUE_ENTITY_CLASSNAMES.len(), 9);
        assert_eq!(MOVER_CLASSNAMES.len(), 3);
    }
}

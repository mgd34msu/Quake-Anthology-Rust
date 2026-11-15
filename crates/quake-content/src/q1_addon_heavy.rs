// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 addon heavy monster kernels. Pure core of
//! `src/content/q1/addons/monsters/heavy/*.ts` (non-generated logic).

/// Lavaman health.
pub const LAVAMAN_HEALTH: usize = 1500;
/// Lavaman default yaw speed.
pub const LAVAMAN_YAW_SPEED: f64 = 20.0;
/// Lavaman crush damage vs shambler / others.
pub const LAVAMAN_CRUSH_SHAMBLER: usize = 20;
pub const LAVAMAN_CRUSH_OTHER: usize = 40;
/// Lavaman pain chance gate.
pub const LAVAMAN_PAIN_CHANCE: f64 = 0.05;
/// Rknight health.
pub const RKNIGHT_HEALTH: usize = 250;
/// Rknight nail ammo: floor(rand*8+0.5).
pub fn rknight_nails(rand: f64) -> i32 {
    (rand * 8.0 + 0.5).floor() as i32
}
/// Rknight ranged threshold: dz > 100 -> 0.7 else 0.5.
pub fn rknight_magic_threshold(dz: f64) -> f64 {
    if dz > 100.0 {
        0.7
    } else {
        0.5
    }
}
/// Rknight ranged gate: random >= 0.2 skips.
pub const RKNIGHT_RANGED_GATE: f64 = 0.2;
/// Rknight pain gate: rand*30 > damage skips.
pub const RKNIGHT_PAIN_SCALE: f64 = 30.0;
/// Rknight gib threshold.
pub const RKNIGHT_GIB_HEALTH: f64 = -40.0;
/// Supershambler aim offset law. rand in -1..1.
pub fn supershambler_offset_y(dz: f64, range: f64, rand: f64) -> f64 {
    if dz > 30.0 {
        100.0 + rand * 50.0
    } else if dz < -30.0 {
        -100.0 + rand * 50.0
    } else if range > 300.0 {
        50.0 + rand * 25.0
    } else if range < 150.0 {
        -50.0 + rand * 25.0
    } else {
        0.0
    }
}
/// Supershambler melee cap: 3 + floor(rand*2+0.5).
pub fn supershambler_cap(rand: f64) -> i32 {
    3 + (rand * 2.0 + 0.5).floor() as i32
}
/// Supershambler close-range smash chance.
pub const SUPERSHAMBLER_SMASH_CHANCE: f64 = 0.8;
/// Supershambler close range.
pub const SUPERSHAMBLER_CLOSE: f64 = 110.0;
/// Supershambler missile speeds: hands 500 else 400 (+100/125 z).
pub fn supershambler_speed(hands: bool) -> f64 {
    if hands {
        500.0
    } else {
        400.0
    }
}
/// Supershambler z velocity base.
pub fn supershambler_z(hands: bool) -> f64 {
    if hands {
        100.0
    } else {
        125.0
    }
}

#[cfg(test)]
mod q1_addon_heavy_tests {
    use super::*;

    #[test]
    fn lavaman() {
        assert_eq!(LAVAMAN_HEALTH, 1500);
        assert_eq!(LAVAMAN_YAW_SPEED, 20.0);
        assert_eq!(LAVAMAN_CRUSH_SHAMBLER, 20);
        assert_eq!(LAVAMAN_CRUSH_OTHER, 40);
        assert_eq!(LAVAMAN_PAIN_CHANCE, 0.05);
    }

    #[test]
    fn rknight() {
        assert_eq!(RKNIGHT_HEALTH, 250);
        assert_eq!(rknight_nails(0.0), 0);
        assert_eq!(rknight_nails(0.999), 8);
        assert_eq!(rknight_magic_threshold(101.0), 0.7);
        assert_eq!(rknight_magic_threshold(50.0), 0.5);
        assert_eq!(RKNIGHT_RANGED_GATE, 0.2);
        assert_eq!(RKNIGHT_PAIN_SCALE, 30.0);
        assert_eq!(RKNIGHT_GIB_HEALTH, -40.0);
    }

    #[test]
    fn supershambler() {
        assert_eq!(supershambler_offset_y(40.0, 200.0, 0.5), 125.0);
        assert_eq!(supershambler_offset_y(-40.0, 200.0, 0.5), -75.0);
        assert_eq!(supershambler_offset_y(0.0, 400.0, 1.0), 75.0);
        assert_eq!(supershambler_offset_y(0.0, 100.0, 1.0), -25.0);
        assert_eq!(supershambler_offset_y(0.0, 200.0, 1.0), 0.0);
        assert_eq!(supershambler_cap(0.6), 4);
        assert_eq!(SUPERSHAMBLER_SMASH_CHANCE, 0.8);
        assert_eq!(SUPERSHAMBLER_CLOSE, 110.0);
        assert_eq!(supershambler_speed(true), 500.0);
        assert_eq!(supershambler_speed(false), 400.0);
        assert_eq!(supershambler_z(true), 100.0);
        assert_eq!(supershambler_z(false), 125.0);
    }
}

// ---- Heavy register layer (`monsters/heavy/index.ts` + `runtime.ts`) ----

use std::sync::Arc;

use crate::q1_callbacks::Q1CallbackHandlers;

/// Callback prefix for heavy monsters (`heavyPrefix` in `runtime.ts`).
pub const HEAVY_PREFIX: &str = "mg3:heavy";

/// Heavy species identifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeavyKind {
    SuperShambler,
    RuneKnight,
    LavaMan,
}

impl HeavyKind {
    pub fn classname(self) -> &'static str {
        match self {
            HeavyKind::SuperShambler => "monster_super_shambler",
            HeavyKind::RuneKnight => "monster_ranged_knight",
            HeavyKind::LavaMan => "monster_lava_man",
        }
    }

    pub fn health(self) -> f64 {
        match self {
            HeavyKind::SuperShambler => 2000.0,
            HeavyKind::RuneKnight => RKNIGHT_HEALTH as f64,
            HeavyKind::LavaMan => LAVAMAN_HEALTH as f64,
        }
    }

    pub fn model(self) -> &'static str {
        match self {
            HeavyKind::SuperShambler => "shambler_blood",
            HeavyKind::RuneKnight => "rknight",
            HeavyKind::LavaMan => "lavaman",
        }
    }

    pub fn size(self) -> i64 {
        match self {
            HeavyKind::SuperShambler | HeavyKind::LavaMan => 2,
            HeavyKind::RuneKnight => 1,
        }
    }
}

/// All heavy classnames wired by `registerMg3Heavy`.
pub const HEAVY_CLASSNAMES: [HeavyKind; 3] = [HeavyKind::SuperShambler, HeavyKind::RuneKnight, HeavyKind::LavaMan];

/// Rune-knight melee cycle state (`runeKnightMeleeCycle`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HeavyState {
    pub rune_knight_melee_cycle: i64,
}

/// Heavy runtime table (token -> definition/frame state).
pub struct Q1Mg3Heavy {
    pub monsters: std::collections::HashMap<u64, HeavyKind>,
    pub state: HeavyState,
}

impl Q1Mg3Heavy {
    pub fn new() -> Q1Mg3Heavy {
        Q1Mg3Heavy { monsters: std::collections::HashMap::new(), state: HeavyState::default() }
    }

    pub fn require(&self, token: u64, classname: &str) -> Result<HeavyKind, String> {
        self.monsters.get(&token).copied().ok_or_else(|| format!("Missing MG3 heavy source controller for {classname}"))
    }
}

/// `registerMg3Heavy`: shared monster/startup callbacks, projectile hooks placeholder, spawn wiring.
pub fn register_mg3_heavy(game: &mut crate::q1_entity_services::Q1EntityServices) -> Result<Q1Mg3Heavy, String> {
    game.named.register(
        &format!("{HEAVY_PREFIX}:source_die"),
        {
            let mut handlers = Q1CallbackHandlers::none();
            handlers.action = Some(Arc::new(|game, token| {
                let _ = game.dispatch_die(token, None);
                Ok(())
            }));
            handlers
        },
    )?;
    crate::q1_addon_boss_runtime::register_mg3_monster_startup(game, HEAVY_PREFIX)?;
    let mut runtime = Q1Mg3Heavy::new();
    for kind in HEAVY_CLASSNAMES {
        let classname = kind.classname().to_string();
        let kind_copy = kind;
        game.register_spawn(&classname, Arc::new(move |game, token| {
            heavy_spawn(game, token, kind_copy)?;
            Ok(())
        }))?;
    }
    let _ = &mut runtime;
    Ok(runtime)
}

fn heavy_spawn(game: &mut crate::q1_entity_services::Q1EntityServices, token: u64, kind: HeavyKind) -> Result<(), String> {
    if let Some(actor) = game.entity_mut(token) {
        actor.max_health = kind.health();
        actor.pain = Some(format!("{HEAVY_PREFIX}:monster_pain"));
        actor.die = Some(format!("{HEAVY_PREFIX}:monster_die"));
        actor.path_end = Some(format!("{HEAVY_PREFIX}:monster_stand"));
        actor.fields.insert("allowPathFind".to_string(), "1".to_string());
        actor.fields.insert(
            "combat_style".to_string(),
            match kind {
                HeavyKind::RuneKnight => "1".to_string(),
                HeavyKind::SuperShambler => "3".to_string(),
                HeavyKind::LavaMan => "3".to_string(),
            },
        );
    }
    crate::q1_addon_boss_runtime::init_mg3_monster(game, token, &format!("progs/{}.mdl", kind.model()), 1, kind.size(), HEAVY_PREFIX);
    Ok(())
}

#[cfg(test)]
mod q1_addon_heavy_runtime_tests {
    use super::*;

    #[test]
    fn heavy_register_and_spawn() {
        let mut game = crate::q1_entity_services::Q1EntityServices::default();
        let _runtime = register_mg3_heavy(&mut game).unwrap();
        assert!(game.has_spawn("monster_lava_man"));
        assert!(game.has_spawn("monster_ranged_knight"));
        assert!(game.has_spawn("monster_super_shambler"));
        for kind in HEAVY_CLASSNAMES {
            let token = game.create(kind.classname(), None, None);
            game.spawn_entity(token).unwrap();
            assert_eq!(game.entity(token).unwrap().max_health, kind.health());
            assert_eq!(game.entity(token).unwrap().die, Some(format!("{HEAVY_PREFIX}:monster_die")));
        }
    }
}

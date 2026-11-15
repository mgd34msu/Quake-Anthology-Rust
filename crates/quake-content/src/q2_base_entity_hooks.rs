// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 base entity hook seam. Port of
//! `src/content/q2/base/entities/types.ts` (`Q2BaseEntityHooks`):
//! integrations owned by the existing movement, player, monster and
//! presentation providers. The trait is kept host-shaped exactly as
//! in TS; the shared body / monster-runner authorities stay
//! host-owned behind these seams (no stubs).
//!
//! Related pure kernels live in `q2_movers` (plat/door),
//! `q2_motion_kernels` (linear/angular motion),
//! `q2_base_scenery` (clock text), `q2_ballistics` (fire kernels)
//! and `q2_runtime` (foundation entity table).

/// Live actor id: `(slot, generation)` (`ActorId`).
pub type ActorId = (i32, i32);
/// Live vector (`Vec3`).
pub type Vec3 = [f64; 3];

/// Q2 edition (`Q2GameOptions["edition"]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edition {
    Classic,
    Rerelease,
}

impl Edition {
    /// Source string form.
    pub fn as_str(&self) -> &'static str {
        match self {
            Edition::Classic => "classic",
            Edition::Rerelease => "rerelease",
        }
    }
}

/// Minimal `Q2Entity` view used by the base-entity hooks
/// (`Q2Entity` fields read by the hooks: actor + classname).
/// The full entity (spawn values, callbacks, body link) stays
/// host-owned (`q2_runtime::Q2Entity` is the in-crate core).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Entity {
    pub actor: ActorId,
    pub classname: String,
}

/// Minimal `Q2GameServices` view used by the base-entity hooks.
/// Full game services (entities, bodies, combat, options) stay
/// host-owned; this is only the edition tag the hooks branch on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q2GameServices {
    pub edition: Edition,
}

/// Game mode (`Q2GameOptions["mode"]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameMode {
    Singleplayer,
    Coop,
    Deathmatch,
}

/// Clock time (`localTime()` return).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub hour: i32,
    pub minute: i32,
    pub second: i32,
}

/// Opaque handle to a monster-runner context (`MonsterContext`).
/// `turretDriver` admits the driver's infantry state to the
/// permanent monster runner; `monsterContext` looks up an already
/// restored monster without admitting one. The full monster state
/// stays host-owned.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterContext {
    pub actor: ActorId,
}

/// Mover seam (`Q2MoverModule` subset used by base entities:
/// `resumeTrainAt`, `getTrainDirection`).
pub trait MoverModule {
    fn resume_train_at(&self, train: &Q2Entity, game: &Q2GameServices, corner: &Q2Entity) -> bool;
    fn get_train_direction(&self, entity: &Q2Entity, game: &Q2GameServices) -> Vec3;
}

/// Weapon seam (`Pick<Q2Ballistics, "fireBlaster" | "fireRocket">`).
pub trait BaseEntityWeapons {
    fn fire_blaster(
        &self,
        self_actor: ActorId,
        game: &Q2GameServices,
        start: Vec3,
        direction: Vec3,
        damage: f64,
        speed: f64,
        effects: i32,
        hyper: bool,
        means_of_death: i32,
    ) -> Q2Entity;
    fn fire_rocket(
        &self,
        self_actor: ActorId,
        game: &Q2GameServices,
        start: Vec3,
        direction: Vec3,
        damage: f64,
        speed: f64,
        radius: f64,
        radius_damage: f64,
    ) -> Q2Entity;
}

/// Base-entity hook seam (`Q2BaseEntityHooks`).
pub trait BaseEntityHooks {
    type Movers: MoverModule;
    type Weapons: BaseEntityWeapons;

    fn movers(&self) -> &Self::Movers;
    fn weapons(&self) -> &Self::Weapons;
    fn teleport_player(&mut self, player: ActorId, origin: Vec3, angles: Vec3);
    fn player_push(&mut self, player: ActorId, velocity: Vec3);
    fn set_actor_gravity(&mut self, actor: ActorId, gravity: f64);
    fn local_time(&self) -> LocalTime;
    /// Admits the turret driver's infantry state to the permanent
    /// monster runner.
    fn turret_driver(&self, entity: &Q2Entity, game: &Q2GameServices) -> MonsterContext;
    /// Looks up an already restored monster; must not admit or
    /// spawn one.
    fn monster_context(&self, actor: ActorId) -> Option<MonsterContext>;
    fn resume_monster(&mut self, entity: &Q2Entity, game: &Q2GameServices);
}

/// Base-entity classnames supplied by `Q2BaseEntityModule`
/// (`q2BaseEntityClassnames` in `base/entities/index.ts`).
pub const BASE_ENTITY_CLASSNAMES: &[&str] = &[
    "func_plat",
    "func_door_secret",
    "trigger_elevator",
    "func_conveyor",
    "func_killbox",
    "func_object",
    "trigger_push",
    "trigger_hurt",
    "trigger_gravity",
    "trigger_monsterjump",
    "target_temp_entity",
    "target_spawner",
    "target_blaster",
    "target_crosslevel_trigger",
    "target_crosslevel_target",
    "target_laser",
    "target_lightramp",
    "target_earthquake",
    "target_character",
    "target_string",
    "func_clock",
    "viewthing",
    "misc_blackhole",
    "misc_eastertank",
    "misc_easterchick",
    "misc_easterchick2",
    "monster_commander_body",
    "misc_bigviper",
    "misc_viper_bomb",
    "light_mine1",
    "light_mine2",
    "misc_gib_arm",
    "misc_gib_leg",
    "misc_teleporter",
    "misc_teleporter_dest",
    "turret_base",
    "turret_breach",
    "turret_driver",
];

/// Whether a classname is claimed by the base-entity module
/// (spawn dispatch in `Q2BaseEntityModule::spawn`).
pub fn base_entity_claims(classname: &str) -> bool {
    BASE_ENTITY_CLASSNAMES.contains(&classname)
}

// ---------------------------------------------------------------------------
// Live base-entity spawn dispatch (`Q2BaseEntityModule::spawn` in
// `src/content/q2/base/entities/index.ts`): route each claimed classname
// to its owning base module (movers/triggers/targets/scenery/turrets in
// `src/content/q2/base/entities/*.ts`). Entity bodies and think wiring
// stay host-owned; routing and registration here are pure and fail-closed.

// ---------------------------------------------------------------------------

/// Base-entity spawn group (owning base module file).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BaseEntityGroup {
    Movers,
    Triggers,
    Targets,
    Scenery,
    Turrets,
    Misc,
}

/// Route a claimed classname to its base module, None when the base
/// module does not own it (`base_entity_claims` must hold first).
pub fn base_entity_group(classname: &str) -> Option<BaseEntityGroup> {
    Some(match classname {
        "func_plat" | "func_door_secret" | "trigger_elevator" | "func_conveyor" | "func_killbox"
        | "func_object" => BaseEntityGroup::Movers,
        "trigger_push" | "trigger_hurt" | "trigger_gravity" | "trigger_monsterjump" => {
            BaseEntityGroup::Triggers
        }
        "target_temp_entity" | "target_spawner" | "target_blaster" | "target_crosslevel_trigger"
        | "target_crosslevel_target" | "target_laser" | "target_lightramp" | "target_earthquake"
        | "target_character" | "target_string" => BaseEntityGroup::Targets,
        "turret_base" | "turret_breach" | "turret_driver" => BaseEntityGroup::Turrets,
        "func_clock" | "viewthing" | "misc_blackhole" | "misc_eastertank" | "misc_easterchick"
        | "misc_easterchick2" | "misc_bigviper" | "misc_viper_bomb" | "light_mine1" | "light_mine2"
        | "misc_gib_arm" | "misc_gib_leg" | "misc_teleporter" | "misc_teleporter_dest" => {
            BaseEntityGroup::Scenery
        }
        "monster_commander_body" => BaseEntityGroup::Misc,
        _ => return None,
    })
}

/// `Q2BaseEntityModule::spawn` routing decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BaseEntityRoute {
    Movers,
    Triggers,
    Targets,
    Scenery,
    Turrets,
    Misc,
    Unsupported,
}

/// Spawn routing for a classname.
pub fn base_entity_route(classname: &str) -> BaseEntityRoute {
    match base_entity_group(classname) {
        Some(BaseEntityGroup::Movers) => BaseEntityRoute::Movers,
        Some(BaseEntityGroup::Triggers) => BaseEntityRoute::Triggers,
        Some(BaseEntityGroup::Targets) => BaseEntityRoute::Targets,
        Some(BaseEntityGroup::Scenery) => BaseEntityRoute::Scenery,
        Some(BaseEntityGroup::Turrets) => BaseEntityRoute::Turrets,
        Some(BaseEntityGroup::Misc) => BaseEntityRoute::Misc,
        None => BaseEntityRoute::Unsupported,
    }
}

/// `Q2BaseEntityModule` registration guard: duplicates and classnames
/// the base module does not claim fail closed.
pub fn register_base_entity(existing: &[&str], classname: &str) -> Result<BaseEntityGroup, String> {
    if existing.contains(&classname) {
        return Err(format!("Q2 base entity already registered: {}", classname));
    }
    base_entity_group(classname)
        .ok_or_else(|| format!("Q2 base entity is not registered: {}", classname))
}

#[cfg(test)]
mod base_entity_live_tests {
    use super::*;

    #[test]
    fn group_routing() {
        assert_eq!(base_entity_group("func_plat"), Some(BaseEntityGroup::Movers));
        assert_eq!(base_entity_group("trigger_elevator"), Some(BaseEntityGroup::Movers));
        assert_eq!(base_entity_group("trigger_hurt"), Some(BaseEntityGroup::Triggers));
        assert_eq!(base_entity_group("target_spawner"), Some(BaseEntityGroup::Targets));
        assert_eq!(base_entity_group("func_clock"), Some(BaseEntityGroup::Scenery));
        assert_eq!(base_entity_group("misc_teleporter"), Some(BaseEntityGroup::Scenery));
        assert_eq!(base_entity_group("turret_breach"), Some(BaseEntityGroup::Turrets));
        assert_eq!(base_entity_group("monster_commander_body"), Some(BaseEntityGroup::Misc));
        assert_eq!(base_entity_group("monster_soldier"), None);
        // The 38 claimed classnames all route.
        for name in BASE_ENTITY_CLASSNAMES {
            assert!(base_entity_group(name).is_some(), "{}", name);
        }
        assert_eq!(base_entity_route("func_plat"), BaseEntityRoute::Movers);
        assert_eq!(base_entity_route("nope"), BaseEntityRoute::Unsupported);
    }

    #[test]
    fn registration() {
        assert_eq!(
            register_base_entity(&["func_plat"], "func_plat"),
            Err("Q2 base entity already registered: func_plat".to_string())
        );
        assert_eq!(
            register_base_entity(&[], "monster_soldier"),
            Err("Q2 base entity is not registered: monster_soldier".to_string())
        );
        assert_eq!(
            register_base_entity(&[], "turret_driver"),
            Ok(BaseEntityGroup::Turrets)
        );
    }
}

#[cfg(test)]
mod base_entity_hooks_tests {
    use super::*;

    struct MockMovers;
    impl MoverModule for MockMovers {
        fn resume_train_at(
            &self,
            _train: &Q2Entity,
            _game: &Q2GameServices,
            _corner: &Q2Entity,
        ) -> bool {
            true
        }
        fn get_train_direction(&self, _entity: &Q2Entity, _game: &Q2GameServices) -> Vec3 {
            [0.0, 0.0, 0.0]
        }
    }

    struct MockWeapons;
    impl BaseEntityWeapons for MockWeapons {
        #[allow(clippy::too_many_arguments)]
        fn fire_blaster(
            &self,
            actor: ActorId,
            _game: &Q2GameServices,
            _start: Vec3,
            _dir: Vec3,
            _dmg: f64,
            _spd: f64,
            _fx: i32,
            _hyper: bool,
            _means: i32,
        ) -> Q2Entity {
            Q2Entity {
                actor,
                classname: "bolt".to_string(),
            }
        }
        #[allow(clippy::too_many_arguments)]
        fn fire_rocket(
            &self,
            actor: ActorId,
            _game: &Q2GameServices,
            _start: Vec3,
            _dir: Vec3,
            _dmg: f64,
            _spd: f64,
            _rad: f64,
            _rad_dmg: f64,
        ) -> Q2Entity {
            Q2Entity {
                actor,
                classname: "rocket".to_string(),
            }
        }
    }

    struct MockHooks {
        movers: MockMovers,
        weapons: MockWeapons,
        teleports: Vec<ActorId>,
    }
    impl BaseEntityHooks for MockHooks {
        type Movers = MockMovers;
        type Weapons = MockWeapons;
        fn movers(&self) -> &Self::Movers {
            &self.movers
        }
        fn weapons(&self) -> &Self::Weapons {
            &self.weapons
        }
        fn teleport_player(&mut self, player: ActorId, _origin: Vec3, _angles: Vec3) {
            self.teleports.push(player);
        }
        fn player_push(&mut self, _player: ActorId, _velocity: Vec3) {}
        fn set_actor_gravity(&mut self, _actor: ActorId, _gravity: f64) {}
        fn local_time(&self) -> LocalTime {
            LocalTime {
                hour: 12,
                minute: 34,
                second: 56,
            }
        }
        fn turret_driver(&self, entity: &Q2Entity, _game: &Q2GameServices) -> MonsterContext {
            MonsterContext {
                actor: entity.actor,
            }
        }
        fn monster_context(&self, actor: ActorId) -> Option<MonsterContext> {
            Some(MonsterContext { actor })
        }
        fn resume_monster(&mut self, _entity: &Q2Entity, _game: &Q2GameServices) {}
    }

    #[test]
    fn hooks_surface() {
        let mut hooks = MockHooks {
            movers: MockMovers,
            weapons: MockWeapons,
            teleports: Vec::new(),
        };
        hooks.teleport_player((1, 0), [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
        assert_eq!(hooks.teleports, vec![(1, 0)]);
        assert_eq!(
            hooks.local_time(),
            LocalTime {
                hour: 12,
                minute: 34,
                second: 56
            }
        );
        let game = Q2GameServices {
            edition: Edition::Classic,
        };
        let ent = Q2Entity {
            actor: (2, 0),
            classname: "turret_driver".to_string(),
        };
        assert_eq!(hooks.turret_driver(&ent, &game).actor, (2, 0));
        assert!(hooks.movers().resume_train_at(&ent, &game, &ent));
        assert_eq!(
            hooks.movers().get_train_direction(&ent, &game),
            [0.0, 0.0, 0.0]
        );
        assert_eq!(
            hooks
                .weapons()
                .fire_blaster(
                    (2, 0),
                    &game,
                    [0.0, 0.0, 0.0],
                    [1.0, 0.0, 0.0],
                    10.0,
                    100.0,
                    0,
                    false,
                    33
                )
                .classname,
            "bolt"
        );
        assert_eq!(
            hooks
                .weapons()
                .fire_rocket(
                    (2, 0),
                    &game,
                    [0.0, 0.0, 0.0],
                    [1.0, 0.0, 0.0],
                    10.0,
                    100.0,
                    150.0,
                    10.0
                )
                .classname,
            "rocket"
        );
    }

    #[test]
    fn classnames() {
        assert_eq!(BASE_ENTITY_CLASSNAMES.len(), 38);
        assert!(base_entity_claims("func_plat"));
        assert!(base_entity_claims("turret_driver"));
        assert!(!base_entity_claims("monster_soldier"));
    }
}

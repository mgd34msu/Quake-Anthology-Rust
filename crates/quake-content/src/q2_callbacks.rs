// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 source callback kernels. Pure core of
//! `src/content/q2/foundation/callbacks.ts`, `runtime.ts`.

use std::collections::HashMap;
use std::hash::Hash;

/// Callback families.
pub const CALLBACK_FAMILIES: [&str; 6] = ["think", "use", "touch", "pain", "die", "blocked"];
/// Spawn mass for monster replacements.
pub const SPAWN_MASS: i32 = 100;
/// Free entity callback.
pub const FREE_ENTITY: &str = "freeQ2Entity";
/// Team member flag (`flags & 0x400`).
pub const TEAM_MEMBER_FLAG: i32 = 0x400;
/// Rerelease team-master flag (`flags |= 0x4000000` in `findTeams`).
pub const TEAM_MASTER_RERELEASE: i32 = 0x4000000;
/// Boss explosion think callback name.
pub const BOSS_EXPLODE_THINK: &str = "q2:BossExplode";
/// Gib think/touch/die callback names (see `gibs.ts`).
pub const GIB_THINK_FREE: &str = "gib_free";
pub const GIB_THINK_ANIMATE: &str = "gib_think";
pub const GIB_DIE: &str = "gib_die";
pub const GIB_TOUCH: &str = "gib_touch";
pub const GIB_TOUCH_UPRIGHT: &str = "gib_touch_upright";

/// Callback family discriminant (maps 1:1 to [`CALLBACK_FAMILIES`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CallbackFamily {
    Think,
    Use,
    Touch,
    Pain,
    Die,
    Blocked,
}

impl CallbackFamily {
    /// Source name for this family.
    pub fn name(self) -> &'static str {
        match self {
            CallbackFamily::Think => "think",
            CallbackFamily::Use => "use",
            CallbackFamily::Touch => "touch",
            CallbackFamily::Pain => "pain",
            CallbackFamily::Die => "die",
            CallbackFamily::Blocked => "blocked",
        }
    }

    /// Parse a family name.
    pub fn from_name(name: &str) -> Option<CallbackFamily> {
        match name {
            "think" => Some(CallbackFamily::Think),
            "use" => Some(CallbackFamily::Use),
            "touch" => Some(CallbackFamily::Touch),
            "pain" => Some(CallbackFamily::Pain),
            "die" => Some(CallbackFamily::Die),
            "blocked" => Some(CallbackFamily::Blocked),
            _ => None,
        }
    }
}

/// Family valid.
pub fn family_valid(family: &str) -> bool {
    CALLBACK_FAMILIES.contains(&family)
}
/// Duplicate callback error.
pub fn duplicate_error(name: &str) -> String {
    format!("Duplicate Q2 source callback {name}")
}
/// Unnamed callback error.
pub fn unnamed_error() -> String {
    "Q2 save encountered an unnamed source callback".to_string()
}
/// Resolve failure error.
pub fn resolve_error(name: &str) -> String {
    format!("Q2 restore cannot resolve source callback {name}")
}
/// Duplicate projection error.
pub fn duplicate_projection_error(name: &str) -> String {
    format!("Duplicate Q2 trajectory projection {name}")
}
/// Named-touch requirement.
pub fn trajectory_requires_named() -> String {
    "Trajectory projection requires a named source touch callback".to_string()
}
/// Deathmatch monster skip.
pub fn deathmatch_skip(mode: &str, classname: &str) -> bool {
    mode == "deathmatch" && classname.starts_with("monster_")
}

/// One named callback registration: callback handle is any hashable,
///
/// equatable identifier (host function id). The live host stores the
/// execute closures; this registry owns only the save-table names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallbackRegistration<T> {
    /// Source function name as stored in saves.
    pub name: String,
    /// Host callback handle.
    pub callback: T,
}

/// SourceCallbacks registry (`class SourceCallbacks<T>` in
/// `callbacks.ts`). Generic over the host handle type; the live layer
/// instantiates it with `u32` ids or `&'static str` names.
#[derive(Clone, Debug)]
pub struct SourceCallbacks<T: Eq + Hash + Clone> {
    functions: HashMap<String, T>,
    names: HashMap<T, String>,
}

impl<T: Eq + Hash + Clone> Default for SourceCallbacks<T> {
    fn default() -> Self {
        Self {
            functions: HashMap::new(),
            names: HashMap::new(),
        }
    }
}

impl<T: Eq + Hash + Clone> SourceCallbacks<T> {
    /// Empty registry.
    pub fn new() -> Self {
        Self {
            functions: HashMap::new(),
            names: HashMap::new(),
        }
    }

    /// `register(definitions)`: every entry must agree with any
    /// previous binding for the same name. `None` is a no-op in TS
    /// (`undefined` returns early); here an empty slice is the no-op.
    pub fn register(&mut self, definitions: &[(&str, T)]) -> Result<(), String> {
        for (name, callback) in definitions {
            if let Some(previous) = self.functions.get(*name) {
                if previous != callback {
                    return Err(duplicate_error(name));
                }
            }
            self.functions
                .insert((*name).to_string(), (*callback).clone());
            if !self.names.contains_key(callback) {
                self.names.insert((*callback).clone(), (*name).to_string());
            }
        }
        Ok(())
    }

    /// `name(callback | null)`: null maps to `None`; unnamed handles
    /// fail closed with the save error.
    pub fn name(&self, callback: &T) -> Result<String, String> {
        self.names.get(callback).cloned().ok_or_else(unnamed_error)
    }

    /// `resolve(name | null)`: null maps to `None`; unknown names
    /// fail closed with the restore error.
    pub fn resolve(&self, name: &str) -> Result<T, String> {
        self.functions
            .get(name)
            .cloned()
            .ok_or_else(|| resolve_error(name))
    }

    /// Whether a name is registered.
    pub fn contains(&self, name: &str) -> bool {
        self.functions.contains_key(name)
    }

    /// Number of registered names.
    pub fn len(&self) -> usize {
        self.functions.len()
    }

    /// All registered names (sorted for checkpoint determinism).
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.functions.keys().cloned().collect();
        names.sort();
        names
    }
}

/// Trajectory projection registry: touch-callback name -> projector
/// handle. TS stores the projector closure directly; here the handle
/// is the projector registry key (host owns the closure).
#[derive(Clone, Debug)]
pub struct TrajectoryRegistry<P: Eq + Hash + Clone> {
    projections: HashMap<String, P>,
}

impl<P: Eq + Hash + Clone> Default for TrajectoryRegistry<P> {
    fn default() -> Self {
        Self {
            projections: HashMap::new(),
        }
    }
}

impl<P: Eq + Hash + Clone> TrajectoryRegistry<P> {
    /// Empty registry.
    pub fn new() -> Self {
        Self {
            projections: HashMap::new(),
        }
    }

    /// `register` per-projection: touch must already be named in the
    /// touch family (caller validates via `touch.name(touch)`); a
    /// null touch fails with the named-touch error.
    pub fn register(&mut self, touch_name: Option<&str>, projector: P) -> Result<(), String> {
        let name = touch_name.ok_or_else(trajectory_requires_named)?;
        if let Some(previous) = self.projections.get(name) {
            if previous != &projector {
                return Err(duplicate_projection_error(name));
            }
        }
        self.projections.insert(name.to_string(), projector);
        Ok(())
    }

    /// Look up a projector by touch-callback name.
    pub fn get(&self, touch_name: &str) -> Option<&P> {
        self.projections.get(touch_name)
    }

    /// Whether a touch name has a projector.
    pub fn contains(&self, touch_name: &str) -> bool {
        self.projections.contains_key(touch_name)
    }
}

/// `Q2SourceCallbacks` orchestrator: six families plus trajectories.
/// Live host instantiates the handles with its own callback ids.
#[derive(Clone, Debug)]
pub struct Q2SourceCallbacks<T: Eq + Hash + Clone, P: Eq + Hash + Clone> {
    /// Think family.
    pub think: SourceCallbacks<T>,
    /// Use family.
    pub use_: SourceCallbacks<T>,
    /// Touch family (trajectories key off this family).
    pub touch: SourceCallbacks<T>,
    /// Pain family.
    pub pain: SourceCallbacks<T>,
    /// Die family.
    pub die: SourceCallbacks<T>,
    /// Blocked family.
    pub blocked: SourceCallbacks<T>,
    /// Trajectory projections keyed by touch name.
    pub trajectories: TrajectoryRegistry<P>,
}

impl<T: Eq + Hash + Clone, P: Eq + Hash + Clone> Default for Q2SourceCallbacks<T, P> {
    fn default() -> Self {
        Self {
            think: SourceCallbacks::default(),
            use_: SourceCallbacks::default(),
            touch: SourceCallbacks::default(),
            pain: SourceCallbacks::default(),
            die: SourceCallbacks::default(),
            blocked: SourceCallbacks::default(),
            trajectories: TrajectoryRegistry::default(),
        }
    }
}

impl<T: Eq + Hash + Clone, P: Eq + Hash + Clone> Q2SourceCallbacks<T, P> {
    /// Empty orchestrator.
    pub fn new() -> Self {
        Self {
            think: SourceCallbacks::new(),
            use_: SourceCallbacks::new(),
            touch: SourceCallbacks::new(),
            pain: SourceCallbacks::new(),
            die: SourceCallbacks::new(),
            blocked: SourceCallbacks::new(),
            trajectories: TrajectoryRegistry::new(),
        }
    }

    /// Register one family slice (`think`/`use`/etc). Empty is no-op.
    pub fn register_family(
        &mut self,
        family: CallbackFamily,
        definitions: &[(&str, T)],
    ) -> Result<(), String> {
        match family {
            CallbackFamily::Think => self.think.register(definitions),
            CallbackFamily::Use => self.use_.register(definitions),
            CallbackFamily::Touch => self.touch.register(definitions),
            CallbackFamily::Pain => self.pain.register(definitions),
            CallbackFamily::Die => self.die.register(definitions),
            CallbackFamily::Blocked => self.blocked.register(definitions),
        }
    }

    /// Register a single trajectory projection. `touch` is the touch
    /// handle; its source name is resolved in the touch family —
    /// unnamed touches fail with the named-touch error, exactly as
    /// `Q2SourceCallbacks::register` does in TS.
    pub fn register_trajectory(&mut self, touch: &T, projector: P) -> Result<(), String> {
        let name = match self.touch.name(touch) {
            Ok(name) => name,
            Err(_) => return Err(trajectory_requires_named()),
        };
        self.trajectories.register(Some(&name), projector)
    }

    /// `projectTrajectory`: name the touch handle, then look up its
    /// projector. Returns `None` when the touch is null or has no
    /// registered projector (TS calls `?.`).
    pub fn project_trajectory(&self, touch: &T) -> Option<&P> {
        let name = self.touch.name(touch).ok()?;
        self.trajectories.get(&name)
    }
}

/// `Q2CallbackDefinitions` shape: per-family slices plus trajectory
/// pairs `(touch_handle, projector)`. Missing families are no-ops.
#[derive(Clone, Debug, Default)]
pub struct CallbackDefinitions<T, P> {
    /// Think entries.
    pub think: Vec<(String, T)>,
    /// Use entries.
    pub use_: Vec<(String, T)>,
    /// Touch entries.
    pub touch: Vec<(String, T)>,
    /// Pain entries.
    pub pain: Vec<(String, T)>,
    /// Die entries.
    pub die: Vec<(String, T)>,
    /// Blocked entries.
    pub blocked: Vec<(String, T)>,
    /// Trajectory `(touch_handle, projector)` pairs.
    pub trajectory: Vec<(T, P)>,
}

/// Borrowed view of one definition family for registration.
fn definition_refs<'a, U: Clone>(entries: &'a [(String, U)]) -> Vec<(&'a str, U)> {
    entries
        .iter()
        .map(|(name, callback)| (name.as_str(), callback.clone()))
        .collect()
}

/// Register a full definition bundle into an orchestrator
/// (mirrors `Q2SourceCallbacks::register` ordering: families first,
/// then trajectories).
pub fn register_definitions<T: Eq + Hash + Clone, P: Eq + Hash + Clone>(
    target: &mut Q2SourceCallbacks<T, P>,
    definitions: CallbackDefinitions<T, P>,
) -> Result<(), String> {
    let to_refs = definition_refs::<T>;
    target.think.register(&to_refs(&definitions.think))?;
    target.use_.register(&to_refs(&definitions.use_))?;
    target.touch.register(&to_refs(&definitions.touch))?;
    target.pain.register(&to_refs(&definitions.pain))?;
    target.die.register(&to_refs(&definitions.die))?;
    target.blocked.register(&to_refs(&definitions.blocked))?;
    for (touch, projector) in definitions.trajectory {
        target.register_trajectory(&touch, projector)?;
    }
    Ok(())
}

/// Runtime admission: monster definition mass for replacements
/// (`mass: 100` in `runtime.ts` `load`).
pub fn spawn_mass() -> i32 {
    SPAWN_MASS
}

/// Team-master flag decision for `findTeams`: a master is an entity
/// with a non-empty `team` spawn value that is not already a member.
/// Rerelease also sets [`TEAM_MASTER_RERELEASE`] on masters.
pub fn is_team_master(team: &str, flags: i32) -> bool {
    !team.is_empty() && (flags & TEAM_MEMBER_FLAG) == 0
}
/// Team-member eligibility: same team, after the master, not a master.
pub fn is_team_member(
    member_team: &str,
    master_team: &str,
    member_after: bool,
    member_flags: i32,
) -> bool {
    member_team == master_team && member_after && (member_flags & TEAM_MEMBER_FLAG) == 0
}
/// Rerelease train-repair gate (`func_train` with spawnflag 8 and
/// member flag set).
pub fn train_repair_applies(classname: &str, spawnflags: i32, flags: i32) -> bool {
    classname == "func_train" && (spawnflags & 8) != 0 && (flags & TEAM_MEMBER_FLAG) != 0
}

#[cfg(test)]
mod q2_callbacks_tests {
    use super::*;

    #[test]
    fn families() {
        assert_eq!(CALLBACK_FAMILIES.len(), 6);
        assert!(family_valid("blocked"));
        assert!(!family_valid("trajectory"));
        assert_eq!(SPAWN_MASS, 100);
        assert_eq!(FREE_ENTITY, "freeQ2Entity");
        assert_eq!(CallbackFamily::Think.name(), "think");
        assert_eq!(
            CallbackFamily::from_name("blocked"),
            Some(CallbackFamily::Blocked)
        );
        assert_eq!(CallbackFamily::from_name("nope"), None);
    }

    #[test]
    fn errors() {
        assert_eq!(duplicate_error("x"), "Duplicate Q2 source callback x");
        assert_eq!(
            unnamed_error(),
            "Q2 save encountered an unnamed source callback"
        );
        assert_eq!(
            resolve_error("x"),
            "Q2 restore cannot resolve source callback x"
        );
        assert_eq!(
            duplicate_projection_error("x"),
            "Duplicate Q2 trajectory projection x"
        );
        assert_eq!(
            trajectory_requires_named(),
            "Trajectory projection requires a named source touch callback"
        );
        assert!(deathmatch_skip("deathmatch", "monster_infantry"));
        assert!(!deathmatch_skip("coop", "monster_infantry"));
        assert!(!deathmatch_skip("deathmatch", "item_health"));
    }

    #[test]
    fn registry_register_name_resolve() {
        let mut reg: SourceCallbacks<u32> = SourceCallbacks::new();
        reg.register(&[("freeQ2Entity", 1u32), ("gib_free", 2)])
            .unwrap();
        // Re-registering the same binding is idempotent.
        reg.register(&[("freeQ2Entity", 1)]).unwrap();
        // Conflicting binding for the same name fails closed.
        assert_eq!(
            reg.register(&[("freeQ2Entity", 9)]),
            Err(duplicate_error("freeQ2Entity"))
        );
        assert_eq!(reg.name(&1u32).unwrap(), "freeQ2Entity");
        assert_eq!(reg.resolve("gib_free").unwrap(), 2);
        assert_eq!(reg.name(&99u32), Err(unnamed_error()));
        assert_eq!(reg.resolve("missing"), Err(resolve_error("missing")));
        assert!(reg.contains("freeQ2Entity"));
        assert_eq!(reg.len(), 2);
        assert_eq!(
            reg.names(),
            vec!["freeQ2Entity".to_string(), "gib_free".to_string()]
        );
    }

    #[test]
    fn trajectory_registry() {
        let mut touch: SourceCallbacks<u32> = SourceCallbacks::new();
        touch
            .register(&[("blaster_touch", 10), ("rocket_touch", 11)])
            .unwrap();
        let mut traj: TrajectoryRegistry<u32> = TrajectoryRegistry::new();
        traj.register(Some("blaster_touch"), 100u32).unwrap();
        // Same touch + same projector is idempotent.
        traj.register(Some("blaster_touch"), 100).unwrap();
        assert_eq!(
            traj.register(Some("blaster_touch"), 101),
            Err(duplicate_projection_error("blaster_touch"))
        );
        assert_eq!(traj.register(None, 102), Err(trajectory_requires_named()));
        assert_eq!(traj.get("blaster_touch"), Some(&100));
        assert_eq!(traj.get("rocket_touch"), None);
        assert!(traj.contains("blaster_touch"));
    }

    #[test]
    fn orchestrator_trajectory() {
        let mut callbacks: Q2SourceCallbacks<u32, u32> = Q2SourceCallbacks::new();
        callbacks
            .touch
            .register(&[("Grenade_Touch", 7u32)])
            .unwrap();
        callbacks.register_trajectory(&7u32, 70u32).unwrap();
        assert_eq!(callbacks.project_trajectory(&7u32), Some(&70));
        assert_eq!(callbacks.project_trajectory(&99u32), None);
        // Unnamed touch fails with the named-touch error.
        assert_eq!(
            callbacks.register_trajectory(&99u32, 71),
            Err(trajectory_requires_named())
        );
        // Family dispatch.
        callbacks
            .register_family(CallbackFamily::Think, &[("free", 1u32)])
            .unwrap();
        assert_eq!(callbacks.think.resolve("free").unwrap(), 1);
    }

    #[test]
    fn definitions_bundle() {
        let mut callbacks: Q2SourceCallbacks<&'static str, &'static str> = Q2SourceCallbacks::new();
        let defs = CallbackDefinitions {
            think: vec![("freeQ2Entity".to_string(), "free_id")],
            touch: vec![("gib_touch".to_string(), "gib_touch_id")],
            trajectory: vec![("gib_touch_id", "proj_id")],
            ..Default::default()
        };
        register_definitions(&mut callbacks, defs).unwrap();
        assert_eq!(callbacks.think.resolve("freeQ2Entity").unwrap(), "free_id");
        assert_eq!(
            callbacks.project_trajectory(&"gib_touch_id"),
            Some(&"proj_id")
        );
    }

    #[test]
    fn runtime_team_flags() {
        assert_eq!(TEAM_MEMBER_FLAG, 0x400);
        assert_eq!(TEAM_MASTER_RERELEASE, 0x4000000);
        assert_eq!(spawn_mass(), 100);
        assert!(is_team_master("team_a", 0));
        assert!(!is_team_master("", 0));
        assert!(!is_team_master("team_a", TEAM_MEMBER_FLAG));
        assert!(is_team_member("team_a", "team_a", true, 0));
        assert!(!is_team_member("team_a", "team_a", false, 0));
        assert!(train_repair_applies("func_train", 8, TEAM_MEMBER_FLAG));
        assert!(!train_repair_applies("func_train", 0, TEAM_MEMBER_FLAG));
    }
}

    // --- Live execution layer (see `Q2CallbackLive` below) ---
    //
    // Live dispatcher over `Q2SourceCallbacks`. Handlers are source names
    // (handles are the names themselves); the registry owns the
    // name -> handler association and resolves names before the world
    // executes them, mirroring `Q2SourceCallbacks::register` / TS
    // `sourceCallbacks.think.resolve` / `.name` save semantics.

    /// Outcome of one executed think.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Q2ThinkOutcome {
        /// Callback ran to completion; the entity survives.
        Complete,
        /// The callback removed its own entity (`G_FreeEdict`).
        Removed,
    }

    /// In-crate world the live dispatch executes against. Implemented by
    /// `Q2Foundation` (see `q2_runtime.rs`); the registry resolves names
    /// before execution, exactly like TS `sourceCallbacks.*.resolve`.
    pub trait Q2CallbackWorld {
        /// Execute one think callback by its registered name.
        fn q2_think(
            &mut self,
            name: &str,
            actor: &quake_contracts::identity::ActorId,
        ) -> Result<Q2ThinkOutcome, String>;
        /// Execute one use callback by its registered name.
        fn q2_use(
            &mut self,
            name: &str,
            actor: &quake_contracts::identity::ActorId,
            other: Option<&quake_contracts::identity::ActorId>,
            activator: Option<&quake_contracts::identity::ActorId>,
        ) -> Result<(), String>;
        /// Execute one touch callback by its registered name.
        fn q2_touch(
            &mut self,
            name: &str,
            actor: &quake_contracts::identity::ActorId,
            other: &quake_contracts::identity::ActorId,
        ) -> Result<(), String>;
        /// Execute one pain callback by its registered name.
        fn q2_pain(
            &mut self,
            name: &str,
            actor: &quake_contracts::identity::ActorId,
            damage: f64,
        ) -> Result<(), String>;
        /// Execute one die callback by its registered name.
        fn q2_die(
            &mut self,
            name: &str,
            actor: &quake_contracts::identity::ActorId,
            damage: f64,
        ) -> Result<(), String>;
        /// Execute one blocked callback by its registered name.
        fn q2_blocked(
            &mut self,
            name: &str,
            actor: &quake_contracts::identity::ActorId,
            other: &quake_contracts::identity::ActorId,
        ) -> Result<(), String>;
    }

    /// Live dispatcher: owns a `Q2SourceCallbacks<String, String>` table
    /// where the source name is both the save key and the dispatch handle,
    /// and resolves names before executing them in the world.
    #[derive(Clone, Debug, Default)]
    pub struct Q2CallbackLive {
        callbacks: Q2SourceCallbacks<String, String>,
    }

    impl Q2CallbackLive {
        /// Empty dispatcher.
        pub fn new() -> Self {
            Self {
                callbacks: Q2SourceCallbacks::new(),
            }
        }

        /// `register` one family slice (`think`, `use`, ...).
        pub fn register(
            &mut self,
            family: CallbackFamily,
            definitions: &[(&str, &str)],
        ) -> Result<(), String> {
            let owned: Vec<(String, String)> = definitions
                .iter()
                .map(|(name, handle)| ((*name).to_string(), (*handle).to_string()))
                .collect();
            let refs: Vec<(&str, String)> =
                owned.iter().map(|(name, handle)| (name.as_str(), handle.clone())).collect();
            self.callbacks
                .register_family(family, &refs)
        }

        /// `register` a full definition bundle (families first, then
        /// trajectory projections), mirroring `Q2SourceCallbacks::register`.
        pub fn register_bundles(
            &mut self,
            definitions: CallbackDefinitions<String, String>,
        ) -> Result<(), String> {
            register_definitions(&mut self.callbacks, definitions)
        }

        /// `register` one trajectory projection keyed by a named touch
        /// callback (`Q2SourceCallbacks::register` trajectory leg).
        pub fn register_trajectory(&mut self, touch: &str, projector: &str) -> Result<(), String> {
            self.callbacks
                .register_trajectory(&touch.to_string(), projector.to_string())
        }

        /// `projectTrajectory` name lookup: the touch handle, then its
        /// projector handle. `None` when the touch is unregistered or has
        /// no projector (TS calls `?.`).
        pub fn project_trajectory_name(&self, touch: &str) -> Option<String> {
            self.callbacks
                .project_trajectory(&touch.to_string())
                .cloned()
        }

        /// Whether a name is registered in one family.
        pub fn contains(&self, family: CallbackFamily, name: &str) -> bool {
            match family {
                CallbackFamily::Think => self.callbacks.think.contains(name),
                CallbackFamily::Use => self.callbacks.use_.contains(name),
                CallbackFamily::Touch => self.callbacks.touch.contains(name),
                CallbackFamily::Pain => self.callbacks.pain.contains(name),
                CallbackFamily::Die => self.callbacks.die.contains(name),
                CallbackFamily::Blocked => self.callbacks.blocked.contains(name),
            }
        }

        /// `resolve` one family name to its dispatch handle; unknown names
        /// fail closed with the restore error, exactly like TS
        /// `sourceCallbacks.*.resolve`.
        pub fn resolve(&self, family: CallbackFamily, name: &str) -> Result<String, String> {
            match family {
                CallbackFamily::Think => self.callbacks.think.resolve(name),
                CallbackFamily::Use => self.callbacks.use_.resolve(name),
                CallbackFamily::Touch => self.callbacks.touch.resolve(name),
                CallbackFamily::Pain => self.callbacks.pain.resolve(name),
                CallbackFamily::Die => self.callbacks.die.resolve(name),
                CallbackFamily::Blocked => self.callbacks.blocked.resolve(name),
            }
        }

        /// Dispatch one think callback: `None` completes immediately (TS
        /// `callback !== null` guard in `bindCallbacks`); otherwise the
        /// name is resolved in the think family and executed in the world.
        pub fn dispatch_think(
            &self,
            world: &mut dyn Q2CallbackWorld,
            actor: &quake_contracts::identity::ActorId,
            think: Option<&str>,
        ) -> Result<Q2ThinkOutcome, String> {
            let Some(name) = think else {
                return Ok(Q2ThinkOutcome::Complete);
            };
            let handle = self.callbacks.think.resolve(name)?;
            world.q2_think(&handle, actor)
        }

        /// Dispatch one use callback (TS `use?.(...)` optional chaining).
        pub fn dispatch_use(
            &self,
            world: &mut dyn Q2CallbackWorld,
            actor: &quake_contracts::identity::ActorId,
            use_name: Option<&str>,
            other: Option<&quake_contracts::identity::ActorId>,
            activator: Option<&quake_contracts::identity::ActorId>,
        ) -> Result<(), String> {
            let Some(name) = use_name else {
                return Ok(());
            };
            let handle = self.callbacks.use_.resolve(name)?;
            world.q2_use(&handle, actor, other, activator)
        }

        /// Dispatch one touch callback (TS `touch?.(...)`).
        pub fn dispatch_touch(
            &self,
            world: &mut dyn Q2CallbackWorld,
            actor: &quake_contracts::identity::ActorId,
            touch_name: Option<&str>,
            other: &quake_contracts::identity::ActorId,
        ) -> Result<(), String> {
            let Some(name) = touch_name else {
                return Ok(());
            };
            let handle = self.callbacks.touch.resolve(name)?;
            world.q2_touch(&handle, actor, other)
        }

        /// Dispatch one pain callback (TS `pain?.(...)`).
        pub fn dispatch_pain(
            &self,
            world: &mut dyn Q2CallbackWorld,
            actor: &quake_contracts::identity::ActorId,
            pain_name: Option<&str>,
            damage: f64,
        ) -> Result<(), String> {
            let Some(name) = pain_name else {
                return Ok(());
            };
            let handle = self.callbacks.pain.resolve(name)?;
            world.q2_pain(&handle, actor, damage)
        }

        /// Dispatch one die callback (TS `die?.(...)`).
        pub fn dispatch_die(
            &self,
            world: &mut dyn Q2CallbackWorld,
            actor: &quake_contracts::identity::ActorId,
            die_name: Option<&str>,
            damage: f64,
        ) -> Result<(), String> {
            let Some(name) = die_name else {
                return Ok(());
            };
            let handle = self.callbacks.die.resolve(name)?;
            world.q2_die(&handle, actor, damage)
        }

        /// Dispatch one blocked callback (TS `blocked?.(...)`).
        pub fn dispatch_blocked(
            &self,
            world: &mut dyn Q2CallbackWorld,
            actor: &quake_contracts::identity::ActorId,
            blocked_name: Option<&str>,
            other: &quake_contracts::identity::ActorId,
        ) -> Result<(), String> {
            let Some(name) = blocked_name else {
                return Ok(());
            };
            let handle = self.callbacks.blocked.resolve(name)?;
            world.q2_blocked(&handle, actor, other)
        }
    }

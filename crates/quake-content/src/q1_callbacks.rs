// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 callback kernels. Pure core of
//! `src/content/q1/foundation/callbacks.ts`.

/// Callback families: action, use, touch, pain, die, blocked, trajectory.
pub const CALLBACK_FAMILIES: [&str; 7] = [
    "action",
    "use",
    "touch",
    "pain",
    "die",
    "blocked",
    "trajectory",
];

/// Callback name marker.
pub const NAME_MARKER: &str = "q1CallbackName";

/// Named callback lookup error.
pub fn callback_error(name: &str) -> String {
    format!("Unknown Q1 saved callback: {name}")
}
/// Unnamed callback error.
pub fn unnamed_error() -> String {
    "Q1 save encountered an unnamed source callback".to_string()
}
/// Duplicate callback error.
pub fn duplicate_error(name: &str) -> String {
    format!("Duplicate Q1 callback: {name}")
}
/// Missing handler for family. TS words the action leg
/// `is not an action`; every other family is `is not {family}`.
pub fn handler_error(family: &str, name: &str) -> String {
    if family == "action" {
        format!("Q1 callback is not an action: {name}")
    } else {
        format!("Q1 callback is not {family}: {name}")
    }
}
/// Family valid.
pub fn family_valid(family: &str) -> bool {
    CALLBACK_FAMILIES.contains(&family)
}
/// Duplicate registration detected.
pub fn duplicate_registered(existing: &[&str], name: &str) -> bool {
    existing.contains(&name)
}

/// A stored continuation as the TS save path sees it: `null`, a
/// callable without a string `q1CallbackName`, or a named callable.
/// Live `Q1Actor` slots hold only names, so `Unnamed` is unreachable
/// from them; it keeps the save error reachable for callers that
/// carry foreign callables.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1StoredCallback {
    Absent,
    Unnamed,
    Named(String),
}

impl Q1StoredCallback {
    /// From a live name slot (`Q1Actor.touch` and kin).
    pub fn from_name_slot(slot: &Option<String>) -> Q1StoredCallback {
        match slot {
            None => Q1StoredCallback::Absent,
            Some(name) => Q1StoredCallback::Named(name.clone()),
        }
    }
}

/// `callbackName`: null stays null, a named callable yields its name
/// (an empty string is a string and passes), and anything else is
/// the unnamed-callback save error.
pub fn callback_name(stored: &Q1StoredCallback) -> Result<Option<String>, String> {
    match stored {
        Q1StoredCallback::Absent => Ok(None),
        Q1StoredCallback::Unnamed => Err(unnamed_error()),
        Q1StoredCallback::Named(name) => Ok(Some(name.clone())),
    }
}

/// Trajectory projection handler: TS
/// `trajectory?(game, entity, update): void`. The six sibling aliases
/// live in `crate::q1_entity_services`; this one is defined here in
/// the same token-plus-`Result` shape.
pub type Q1TrajectoryFn = std::sync::Arc<
    dyn Fn(
        &mut crate::q1_entity_services::Q1EntityServices,
        u64,
        &quake_contracts::weapon_behaviors::WeaponTrajectoryUpdate,
    ) -> Result<(), String>,
>;

/// Named QC continuations. Mirrors TS `Q1CallbackHandlers` in
/// `src/content/q1/foundation/callbacks.ts`: only names are saved;
/// handlers are registered by source modules.
pub struct Q1CallbackHandlers {
    pub trajectory: Option<Q1TrajectoryFn>,
    pub action: Option<crate::q1_entity_services::Q1ActionFn>,
    pub use_: Option<crate::q1_entity_services::Q1UseFn>,
    pub touch: Option<crate::q1_entity_services::Q1TouchFn>,
    pub pain: Option<crate::q1_entity_services::Q1PainFn>,
    pub die: Option<crate::q1_entity_services::Q1DieFn>,
    pub blocked: Option<crate::q1_entity_services::Q1BlockedFn>,
}

impl Q1CallbackHandlers {
    pub fn none() -> Q1CallbackHandlers {
        Q1CallbackHandlers {
            trajectory: None,
            action: None,
            use_: None,
            touch: None,
            pain: None,
            die: None,
            blocked: None,
        }
    }
}

/// The named registry: register once, dispatch by name for every family.
pub struct Q1CallbackRegistry {
    handlers: std::collections::HashMap<String, Q1CallbackHandlers>,
}

impl Q1CallbackRegistry {
    pub fn new() -> Q1CallbackRegistry {
        Q1CallbackRegistry {
            handlers: std::collections::HashMap::new(),
        }
    }

    pub fn register(&mut self, name: &str, handlers: Q1CallbackHandlers) -> Result<(), String> {
        if self.handlers.contains_key(name) {
            return Err(duplicate_error(name));
        }
        self.handlers.insert(name.to_string(), handlers);
        Ok(())
    }

    pub fn contains(&self, name: &str) -> bool {
        self.handlers.contains_key(name)
    }

    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.handlers.keys().cloned().collect();
        names.sort();
        names
    }

    fn get(&self, name: &str) -> Result<&Q1CallbackHandlers, String> {
        self.handlers.get(name).ok_or_else(|| callback_error(name))
    }

    pub fn require_action(&self, name: &str) -> Result<(), String> {
        let entry = self.get(name)?;
        if entry.action.is_none() {
            return Err(handler_error("action", name));
        }
        Ok(())
    }

    pub fn require_use(&self, name: &str) -> Result<(), String> {
        let entry = self.get(name)?;
        if entry.use_.is_none() {
            return Err(handler_error("use", name));
        }
        Ok(())
    }

    pub fn require_touch(&self, name: &str) -> Result<(), String> {
        let entry = self.get(name)?;
        if entry.touch.is_none() {
            return Err(handler_error("touch", name));
        }
        Ok(())
    }

    pub fn require_pain(&self, name: &str) -> Result<(), String> {
        let entry = self.get(name)?;
        if entry.pain.is_none() {
            return Err(handler_error("pain", name));
        }
        Ok(())
    }

    pub fn require_die(&self, name: &str) -> Result<(), String> {
        let entry = self.get(name)?;
        if entry.die.is_none() {
            return Err(handler_error("die", name));
        }
        Ok(())
    }

    pub fn require_blocked(&self, name: &str) -> Result<(), String> {
        let entry = self.get(name)?;
        if entry.blocked.is_none() {
            return Err(handler_error("blocked", name));
        }
        Ok(())
    }

    /// Handler lookups return clones so `Q1EntityServices` can dispatch
    /// without aliasing its registry and actor tables.
    pub fn action_handler(&self, name: &str) -> Result<crate::q1_entity_services::Q1ActionFn, String> {
        self.require_action(name)?;
        Ok(self.handlers[name].action.clone().unwrap())
    }

    pub fn use_handler(&self, name: &str) -> Result<crate::q1_entity_services::Q1UseFn, String> {
        self.require_use(name)?;
        Ok(self.handlers[name].use_.clone().unwrap())
    }

    pub fn touch_handler(&self, name: &str) -> Result<crate::q1_entity_services::Q1TouchFn, String> {
        self.require_touch(name)?;
        Ok(self.handlers[name].touch.clone().unwrap())
    }

    pub fn pain_handler(&self, name: &str) -> Result<crate::q1_entity_services::Q1PainFn, String> {
        self.require_pain(name)?;
        Ok(self.handlers[name].pain.clone().unwrap())
    }

    pub fn die_handler(&self, name: &str) -> Result<crate::q1_entity_services::Q1DieFn, String> {
        self.require_die(name)?;
        Ok(self.handlers[name].die.clone().unwrap())
    }

    pub fn blocked_handler(&self, name: &str) -> Result<crate::q1_entity_services::Q1BlockedFn, String> {
        self.require_blocked(name)?;
        Ok(self.handlers[name].blocked.clone().unwrap())
    }

    /// `projectTrajectory`: name the entity touch, then resolve its
    /// trajectory handler under that same name. A null touch and a
    /// known name without a trajectory handler are silent (`None`),
    /// mirroring the TS `?.` call; an unnamed touch or an unknown
    /// name errors. Returns the handler clone for caller dispatch,
    /// like the `*_handler` lookups above.
    pub fn project_trajectory(&self, touch: &Q1StoredCallback) -> Result<Option<Q1TrajectoryFn>, String> {
        match callback_name(touch)? {
            None => Ok(None),
            Some(name) => Ok(self.get(&name)?.trajectory.clone()),
        }
    }
}

impl Default for Q1CallbackRegistry {
    fn default() -> Q1CallbackRegistry {
        Q1CallbackRegistry::new()
    }
}

#[cfg(test)]
mod q1_callbacks_tests {
    use super::*;

    #[test]
    fn families() {
        assert_eq!(CALLBACK_FAMILIES.len(), 7);
        assert!(family_valid("touch"));
        assert!(family_valid("trajectory"));
        assert!(!family_valid("think"));
        assert_eq!(NAME_MARKER, "q1CallbackName");
    }

    #[test]
    fn errors() {
        assert_eq!(callback_error("x"), "Unknown Q1 saved callback: x");
        assert_eq!(
            unnamed_error(),
            "Q1 save encountered an unnamed source callback"
        );
        assert_eq!(duplicate_error("y"), "Duplicate Q1 callback: y");
        assert_eq!(handler_error("use", "y"), "Q1 callback is not use: y");
        assert!(duplicate_registered(&["a", "b"], "a"));
        assert!(!duplicate_registered(&["a"], "b"));
    }

    #[test]
    fn register_and_lookup() {
        use std::sync::Arc;
        let mut registry = Q1CallbackRegistry::new();
        let hits = Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorded = hits.clone();
        let _ = &hits;
        let mut handlers = Q1CallbackHandlers::none();
        handlers.touch = Some(Arc::new(move |_game, token, other, _normal| {
            recorded.lock().unwrap().push((token, other));
            Ok(())
        }));
        registry.register("t", handlers).unwrap();
        assert!(registry.contains("t"));
        assert!(!registry.contains("missing"));
        assert_eq!(registry.names(), vec!["t".to_string()]);
        assert!(registry.require_touch("t").is_ok());
        assert_eq!(
            registry.require_use("t").unwrap_err(),
            "Q1 callback is not use: t"
        );
        assert_eq!(
            registry.require_touch("absent").unwrap_err(),
            "Unknown Q1 saved callback: absent"
        );
        let dup = Q1CallbackHandlers::none();
        assert_eq!(
            registry.register("t", dup).unwrap_err(),
            "Duplicate Q1 callback: t"
        );
    }
}

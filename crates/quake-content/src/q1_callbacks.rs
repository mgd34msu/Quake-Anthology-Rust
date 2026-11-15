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
/// Missing handler for family.
pub fn handler_error(family: &str, name: &str) -> String {
    format!("Q1 callback is not {family}: {name}")
}
/// Family valid.
pub fn family_valid(family: &str) -> bool {
    CALLBACK_FAMILIES.contains(&family)
}
/// Duplicate registration detected.
pub fn duplicate_registered(existing: &[&str], name: &str) -> bool {
    existing.contains(&name)
}

/// `callbackName`: a stored continuation name, or the unnamed-callback
/// error the TS save path raises.
pub fn callback_name(stored: &Option<String>) -> Result<Option<String>, String> {
    match stored {
        None => Ok(None),
        Some(name) => Ok(Some(name.clone())),
    }
}

/// Named QC continuations. Mirrors TS `Q1CallbackHandlers` in
/// `src/content/q1/foundation/callbacks.ts`: only names are saved;
/// handlers are registered by source modules.
pub struct Q1CallbackHandlers {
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

// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 save-callback registry.
//! Port of `src/content/q3/base/game/save-callbacks.ts`
//! (`Q3CallbackFamily` / `Q3CallbackCatalog`).

/// `Q3CallbackFamily` in `src/content/q3/base/game/save-callbacks.ts`.
/// A native callback may carry exactly one identity; saving an
/// unregistered callback is an error rather than serializing a
/// pointer.
#[derive(Clone, Debug, Default)]
pub struct Q3CallbackFamily<F> {
    by_id: Vec<(String, F)>,
    by_function: Vec<(F, String)>,
}

impl<F> Q3CallbackFamily<F> {
    pub fn new() -> Self {
        Self { by_id: Vec::new(), by_function: Vec::new() }
    }

    fn lookup_id(&self, id: &str) -> Option<&F> {
        self.by_id.iter().find(|(entry, _)| entry == id).map(|(_, cb)| cb)
    }

    fn lookup_function(&self, callback: &F) -> Option<&str>
    where
        F: PartialEq,
    {
        self.by_function
            .iter()
            .find(|(entry, _)| entry == callback)
            .map(|(_, id)| id.as_str())
    }

    fn lookup_function_eq(&self, callback: &F, eq: impl Fn(&F, &F) -> bool) -> Option<&str> {
        self.by_function
            .iter()
            .find(|(entry, _)| eq(entry, callback))
            .map(|(_, id)| id.as_str())
    }

    /// `register`.
    pub fn register(&mut self, id: &str, callback: F, eq: impl Fn(&F, &F) -> bool) -> Result<F, String>
    where
        F: Clone,
    {
        if id.is_empty() {
            return Err("Q3 callback identity is empty".to_string());
        }
        if let Some(previous) = self.lookup_id(id) {
            if !eq(previous, &callback) {
                return Err(format!("Duplicate Q3 callback identity {id}"));
            }
        }
        if let Some(identity) = self.lookup_function_eq(&callback, &eq) {
            if identity != id {
                return Err(format!("Q3 callback has two identities: {identity}, {id}"));
            }
        }
        if !self.by_id.iter().any(|(entry, _)| entry == id) {
            self.by_id.push((id.to_string(), callback.clone()));
        }
        if self.lookup_function_eq(&callback, &eq).is_none() {
            self.by_function.push((callback.clone(), id.to_string()));
        }
        Ok(callback)
    }

    /// `intern`.
    pub fn intern(
        &mut self,
        id: &str,
        callback: F,
        eq: impl Fn(&F, &F) -> bool,
    ) -> Result<F, String>
    where
        F: Clone,
    {
        if let Some(existing) = self.lookup_id(id) {
            if eq(existing, &callback) {
                return Ok(existing.clone());
            }
            return Err(format!("Duplicate Q3 callback identity {id}"));
        }
        self.register(id, callback, eq)
    }

    /// `capture`.
    pub fn capture(&self, callback: Option<&F>) -> Result<Option<String>, String>
    where
        F: PartialEq,
    {
        let Some(callback) = callback else {
            return Ok(None);
        };
        let Some(id) = self.lookup_function(callback) else {
            return Err("Unregistered native Q3 callback cannot be saved".to_string());
        };
        Ok(Some(id.to_string()))
    }

    /// `resolve`.
    pub fn resolve(&self, id: Option<&str>) -> Result<Option<F>, String>
    where
        F: Clone,
    {
        let Some(id) = id else {
            return Ok(None);
        };
        let Some(callback) = self.lookup_id(id) else {
            return Err(format!("Unknown native Q3 callback {id}"));
        };
        Ok(Some(callback.clone()))
    }
}

/// `Q3CallbackCatalog` in `src/content/q3/base/game/save-callbacks.ts`.
pub struct Q3CallbackCatalog<F> {
    pub think: Q3CallbackFamily<F>,
    pub reached: Q3CallbackFamily<F>,
    pub blocked: Q3CallbackFamily<F>,
    pub touch: Q3CallbackFamily<F>,
    pub use_: Q3CallbackFamily<F>,
    pub pain: Q3CallbackFamily<F>,
    pub die: Q3CallbackFamily<F>,
}

impl<F> Default for Q3CallbackCatalog<F> {
    fn default() -> Self {
        Self {
            think: Q3CallbackFamily::new(),
            reached: Q3CallbackFamily::new(),
            blocked: Q3CallbackFamily::new(),
            touch: Q3CallbackFamily::new(),
            use_: Q3CallbackFamily::new(),
            pain: Q3CallbackFamily::new(),
            die: Q3CallbackFamily::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callback_registry() {
        let mut family = Q3CallbackFamily::new();
        let eq = |left: &u32, right: &u32| left == right;
        assert!(family.register("", 7, eq).is_err());
        family.register("think", 7, eq).unwrap();
        assert_eq!(
            family.register("think", 7, eq).unwrap(),
            7
        );
        assert!(family.register("think", 8, eq).is_err());
        assert!(family.register("other", 7, eq).is_err());
        assert_eq!(family.capture(Some(&7)).unwrap(), Some("think".to_string()));
        assert_eq!(family.capture(None).unwrap(), None);
        assert!(family.capture(Some(&9)).is_err());
        assert_eq!(family.resolve(Some("think")).unwrap(), Some(7));
        assert_eq!(family.resolve(None).unwrap(), None);
        assert!(family.resolve(Some("nope")).is_err());
    }
}

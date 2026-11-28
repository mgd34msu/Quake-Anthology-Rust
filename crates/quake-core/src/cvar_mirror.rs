// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared cvar mirror.
//! Port of `src/core/cvars/mirror.ts` (`SharedCvarMirror`).

use crate::cvars::{CvarRegistry, CvarValueBinding};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// Mirror of selected cvars from an *owner* registry into a *mirror* registry.
/// See TS `SharedCvarMirror` header: owner and mirror must be distinct
/// registries in same session and dialect; each mirrored name must be declared
/// on the owner at construction (else error).
pub struct SharedCvarMirror {
    pub names: Vec<String>,
    pub owner_ptr: usize,
    pub mirror_ptr: usize,
    pub closed: bool,
    owner: Option<Rc<RefCell<CvarRegistry>>>,
    mirror: Option<Rc<RefCell<CvarRegistry>>>,
    mirror_releases: Vec<Box<dyn Fn(&mut CvarRegistry)>>,
    owner_releases: Vec<Box<dyn Fn(&mut CvarRegistry)>>,
    refreshing: Rc<Cell<bool>>,
}

impl SharedCvarMirror {
    /// Validate mirror construction like TS (distinct registries, same dialect/session).
    pub fn validate(
        owner: &CvarRegistry,
        mirror: &CvarRegistry,
        names: &[&str],
    ) -> Result<(), String> {
        if std::ptr::eq(owner, mirror) {
            return Err(
                "Shared cvar mirror requires distinct registries in the same session and dialect"
                    .to_string(),
            );
        }
        // Session/dialect check via private fields if accessible; compare via dialect and session equality
        if owner.dialect != mirror.dialect {
            return Err(
                "Shared cvar mirror requires distinct registries in the same session and dialect"
                    .to_string(),
            );
        }
        // Compare sessions via debug string since SessionId is opaque but equality is comparable via session field clone.
        // We do a cheap equality: owner.context.session == mirror.context.session via PartialEq if available.
        // Use string debug as fallback.
        if format!("{:?}", owner.context.session) != format!("{:?}", mirror.context.session) {
            return Err(
                "Shared cvar mirror requires distinct registries in the same session and dialect"
                    .to_string(),
            );
        }
        for name in names {
            if owner.get(name).is_none() {
                return Err(format!("Shared engine cvar {name} is not declared"));
            }
        }
        Ok(())
    }

    /// Apply one name from owner to mirror (the `refresh` step for a name).
    pub fn refresh_name(owner: &CvarRegistry, mirror: &mut CvarRegistry, name: &str) {
        let value = owner.get(name).map(|r| r.value).unwrap_or_default();
        if mirror.get(name).is_none() {
            // Register with owner's reset and flags if present.
            if let Some(owner_read) = owner.get(name) {
                mirror.register(name, &owner_read.reset_value, owner_read.flags);
            }
        }
        mirror.set(name, &value);
    }

    /// Refresh all mirrored names from owner into mirror.
    pub fn refresh(owner: &CvarRegistry, mirror: &mut CvarRegistry, names: &[String]) {
        for name in names {
            Self::refresh_name(owner, mirror, name);
        }
    }

    /// Live mirror construction: mirrors `SharedCvarMirror` in `mirror.ts`.
    /// Registers each name on the mirror with the owner's reset/flags,
    /// copies the owner's value (`refresh`), then installs two
    /// `bindValue` subscriptions: mirror→owner (forced) and
    /// owner→mirror via `refresh`. `refreshing` guards the echo.
    pub fn new(
        owner: Rc<RefCell<CvarRegistry>>,
        mirror: Rc<RefCell<CvarRegistry>>,
        names: &[String],
    ) -> Result<Self, String> {
        {
            let owner_ref = owner.borrow();
            let mirror_ref = mirror.borrow();
            if Rc::ptr_eq(&owner, &mirror) {
                return Err("Shared cvar mirror requires distinct registries in the same session and dialect".to_string());
            }
            if owner_ref.dialect != mirror_ref.dialect {
                return Err("Shared cvar mirror requires distinct registries in the same session and dialect".to_string());
            }
            if format!("{:?}", owner_ref.context.session)
                != format!("{:?}", mirror_ref.context.session)
            {
                return Err("Shared cvar mirror requires distinct registries in the same session and dialect".to_string());
            }
            for name in names {
                if owner_ref.get(name).is_none() {
                    return Err(format!("Shared engine cvar {name} is not declared"));
                }
            }
        }
        // Register mirrors with owner reset/flags (TS: mirror.register(name, owner.resetValue, owner.flags)).
        for name in names {
            let (reset, flags) = {
                let owner_ref = owner.borrow();
                let read = owner_ref.get(name).unwrap();
                (read.reset_value.clone(), read.flags)
            };
            if mirror.borrow().get(name).is_none() {
                mirror.borrow_mut().register(name, &reset, flags);
            }
        }
        let refreshing = Rc::new(Cell::new(false));
        let owner_ptr = Rc::as_ptr(&owner) as usize;
        let mirror_ptr = Rc::as_ptr(&mirror) as usize;
        let mut mirror_releases: Vec<Box<dyn Fn(&mut CvarRegistry)>> = Vec::new();
        let mut owner_releases: Vec<Box<dyn Fn(&mut CvarRegistry)>> = Vec::new();
        // Initial refresh (guarded).
        {
            refreshing.set(true);
            for name in names {
                let value = owner.borrow().variable_string(name);
                mirror.borrow_mut().set_with_force(name, &value, true);
            }
            refreshing.set(false);
        }
        // Mirror → owner binding.
        for name in names {
            let binding = MirrorToOwnerBinding {
                owner: owner.clone(),
                name: name.clone(),
                refreshing: refreshing.clone(),
            };
            let release = mirror
                .borrow_mut()
                .bind_value(name, Rc::new(RefCell::new(binding)))?;
            mirror_releases.push(release);
        }
        // Owner → mirror binding (fans out to this mirror).
        for name in names {
            let binding = OwnerToMirrorBinding {
                mirror: mirror.clone(),
                name: name.clone(),
                refreshing: refreshing.clone(),
            };
            let release = owner
                .borrow_mut()
                .bind_value(name, Rc::new(RefCell::new(binding)))?;
            owner_releases.push(release);
        }
        Ok(Self {
            names: names.to_vec(),
            owner_ptr,
            mirror_ptr,
            closed: false,
            owner: Some(owner),
            mirror: Some(mirror),
            mirror_releases,
            owner_releases,
            refreshing,
        })
    }

    /// Copies all mirrored values from owner into mirror (`refresh`).
    pub fn refresh_instance(&self) {
        if self.closed {
            return;
        }
        if let (Some(owner), Some(mirror)) = (&self.owner, &self.mirror) {
            self.refreshing.set(true);
            for name in &self.names {
                let value = owner.borrow().variable_string(name);
                if let Ok(mut mirror_ref) = mirror.try_borrow_mut() {
                    mirror_ref.set_with_force(name, &value, true);
                }
            }
            self.refreshing.set(false);
        }
    }

    /// Releases both `bindValue` subscriptions (`close`).
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        if let Some(mirror) = &self.mirror {
            for release in self.mirror_releases.drain(..) {
                if let Ok(mut registry) = mirror.try_borrow_mut() {
                    release(&mut registry);
                }
            }
        }
        if let Some(owner) = &self.owner {
            for release in self.owner_releases.drain(..) {
                if let Ok(mut registry) = owner.try_borrow_mut() {
                    release(&mut registry);
                }
            }
        }
        self.owner = None;
        self.mirror = None;
    }

    /// No-op for the stateless helpers that lack an instance.
    pub fn is_closed(&self) -> bool {
        self.closed
    }
}

struct MirrorToOwnerBinding {
    owner: Rc<RefCell<CvarRegistry>>,
    name: String,
    refreshing: Rc<Cell<bool>>,
}

impl CvarValueBinding for MirrorToOwnerBinding {
    fn validate(&self, _value: &str) -> Option<String> {
        None
    }
    fn changed(&mut self, value: &str) {
        if self.refreshing.get() {
            return;
        }
        if let Ok(mut owner) = self.owner.try_borrow_mut() {
            owner.set_with_force(&self.name, value, true);
        }
    }
}

struct OwnerToMirrorBinding {
    mirror: Rc<RefCell<CvarRegistry>>,
    name: String,
    refreshing: Rc<Cell<bool>>,
}

impl CvarValueBinding for OwnerToMirrorBinding {
    fn validate(&self, _value: &str) -> Option<String> {
        None
    }
    fn changed(&mut self, value: &str) {
        if self.refreshing.get() {
            return;
        }
        self.refreshing.set(true);
        if let Ok(mut mirror) = self.mirror.try_borrow_mut() {
            mirror.set_with_force(&self.name, value, true);
        }
        self.refreshing.set(false);
    }
}

/// Collection tracking live mirrors per owner registry pointer.
#[derive(Default)]
pub struct MirrorRegistry {
    pub mirrors: HashMap<usize, HashMap<String, HashSet<usize>>>,
}

impl MirrorRegistry {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn register_mirror(&mut self, owner_ptr: usize, names: &[String], mirror_ptr: usize) {
        let entry = self.mirrors.entry(owner_ptr).or_default();
        for name in names {
            entry.entry(name.clone()).or_default().insert(mirror_ptr);
        }
    }
    pub fn unregister_mirror(&mut self, owner_ptr: usize, names: &[String], mirror_ptr: usize) {
        if let Some(entry) = self.mirrors.get_mut(&owner_ptr) {
            for name in names {
                if let Some(clients) = entry.get_mut(name) {
                    clients.remove(&mirror_ptr);
                    if clients.is_empty() {
                        entry.remove(name);
                    }
                }
            }
            if entry.is_empty() {
                self.mirrors.remove(&owner_ptr);
            }
        }
    }
    pub fn clients_for(&self, owner_ptr: usize, name: &str) -> Vec<usize> {
        self.mirrors
            .get(&owner_ptr)
            .and_then(|m| m.get(name))
            .map(|s| s.iter().copied().collect())
            .unwrap_or_default()
    }
    pub fn is_registered(&self, owner_ptr: usize, name: &str) -> bool {
        !self.clients_for(owner_ptr, name).is_empty()
    }
}

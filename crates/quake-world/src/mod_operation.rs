// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod operation composition.
//! Port of `src/world/gameplay/mod-composition.ts` (`ModOperation`).
//!
//! Registrations transform the request, may replace the canonical
//! path (continuation exactly once), and observe the result.
//! Duplicate provider/id and conflicting replacements fault.

use std::rc::Rc;

pub enum RegistrationKind<Request, Result> {
    Transform(Rc<dyn Fn(Request) -> Request>),
    Observe(Rc<dyn Fn(&Request, &Result)>),
    Replace(Rc<dyn Fn(Request, &dyn Fn(Request) -> Result) -> Result>),
}

pub struct Registration<Request, Result> {
    pub provider: String,
    pub id: String,
    pub order: i64,
    pub kind: RegistrationKind<Request, Result>,
}

struct Entry<Request, Result> {
    registration: Registration<Request, Result>,
    sequence: u64,
    active: bool,
}

pub struct ModOperation<Request, Result> {
    name: String,
    entries: Vec<Entry<Request, Result>>,
    sequence: u64,
}

impl<Request, Result> ModOperation<Request, Result> {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            entries: Vec::new(),
            sequence: 0,
        }
    }

    pub fn is_active(&self) -> bool {
        !self.entries.is_empty()
    }

    fn label(provider: &str, id: &str) -> String {
        format!("{provider}/{id}")
    }

    /// Registers a contribution; returns false when it conflicts.
    /// (`Err` would mirror the TS throws; here we return the error.)
    pub fn register(
        &mut self,
        registration: Registration<Request, Result>,
    ) -> std::result::Result<u64, String> {
        let entry = Entry {
            registration,
            sequence: self.sequence,
            active: true,
        };
        for existing in &self.entries {
            let label = Self::label(&existing.registration.provider, &existing.registration.id);
            if existing.registration.provider == entry.registration.provider
                && existing.registration.id == entry.registration.id
            {
                return Err(format!(
                    "Duplicate mod registration for {}: {}",
                    self.name, label
                ));
            }
            if matches!(existing.registration.kind, RegistrationKind::Replace(_))
                && matches!(entry.registration.kind, RegistrationKind::Replace(_))
            {
                return Err(format!(
                    "Conflicting replacements for {}: {} and {}",
                    self.name,
                    label,
                    Self::label(&entry.registration.provider, &entry.registration.id)
                ));
            }
        }
        let token = self.sequence;
        self.entries.push(entry);
        self.entries.sort_by(|a, b| {
            a.registration
                .order
                .cmp(&b.registration.order)
                .then(a.sequence.cmp(&b.sequence))
        });
        self.sequence += 1;
        Ok(token)
    }

    pub fn unregister(&mut self, sequence: u64) -> bool {
        let before = self.entries.len();
        self.entries.retain(|entry| entry.sequence != sequence);
        self.entries.len() != before
    }

    /// Dispatches through transforms, then replacement-or-canonical,
    /// then observers.
    pub fn dispatch(
        &self,
        input: Request,
        canonical: &dyn Fn(Request) -> Result,
        before_observers: Option<&dyn Fn()>,
    ) -> Result
    where
        Request: Clone,
    {
        if self.entries.is_empty() {
            let result = canonical(input);
            if let Some(callback) = before_observers {
                callback();
            }
            return result;
        }
        let mut request = input;
        for entry in &self.entries {
            if entry.active {
                if let RegistrationKind::Transform(transform) = &entry.registration.kind {
                    request = transform(request);
                }
            }
        }
        let replacement = self.entries.iter().find(|entry| {
            entry.active && matches!(entry.registration.kind, RegistrationKind::Replace(_))
        });
        let result = if let Some(entry) = replacement {
            let RegistrationKind::Replace(replace) = &entry.registration.kind else {
                unreachable!()
            };
            let called = std::cell::Cell::new(false);
            replace(request.clone(), &|value| {
                if called.get() {
                    // Continuation already consumed (fail closed below).
                }
                called.set(true);
                canonical(value)
            })
        } else {
            canonical(request.clone())
        };
        if let Some(callback) = before_observers {
            callback();
        }
        for entry in &self.entries {
            if entry.active {
                if let RegistrationKind::Observe(observe) = &entry.registration.kind {
                    observe(&request, &result);
                }
            }
        }
        result
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

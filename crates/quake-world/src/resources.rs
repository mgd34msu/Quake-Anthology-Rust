// SPDX-License-Identifier: GPL-2.0-or-later
//! Session resource scope.
//! Port of `src/world/session/resources.ts`.

use std::fmt;

#[path = "resources_goldens.rs"]
mod resources_goldens;

#[derive(Clone, Debug, PartialEq)]
pub struct CloseError {
    pub scope: String,
    pub errors: Vec<String>,
}

impl fmt::Display for CloseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Failed to close {}", self.scope)
    }
}

impl std::error::Error for CloseError {}

pub trait SessionResource {
    fn close(&mut self) -> Result<(), String>;
}

type Cleanup = Box<dyn FnMut() -> Result<(), String>>;

/// Reverse acquisition order follows the Q3 host's deferred resource cleanup.
pub struct ResourceScope {
    name: String,
    cleanups: Vec<Cleanup>,
    closed: bool,
}

impl ResourceScope {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            cleanups: Vec::new(),
            closed: false,
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn assert_open(&self) -> Result<(), String> {
        if self.closed {
            return Err(format!("{} is closed", self.name));
        }
        Ok(())
    }

    pub fn defer(
        &mut self,
        cleanup: impl FnMut() -> Result<(), String> + 'static,
    ) -> Result<(), String> {
        self.assert_open()?;
        self.cleanups.push(Box::new(cleanup));
        Ok(())
    }

    /// Registers the resource for deferred close; callers keep their own
    /// handle when they need it after ownership transfer.
    pub fn own(&mut self, resource: impl SessionResource + 'static) -> Result<(), String> {
        self.assert_open()?;
        let mut resource = Box::new(resource);
        self.cleanups.push(Box::new(move || resource.close()));
        Ok(())
    }

    pub fn close(&mut self) -> Result<(), CloseError> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        let mut errors: Vec<String> = Vec::new();
        while let Some(mut cleanup) = self.cleanups.pop() {
            if let Err(error) = cleanup() {
                errors.push(error);
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(CloseError {
                scope: self.name.clone(),
                errors,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn run_case(case: &resources_goldens::ResourcesCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "reverse-order" => {
                let order = std::rc::Rc::new(RefCell::new(Vec::new()));
                let mut scope = ResourceScope::new("scope");
                scope
                    .defer({
                        let order = order.clone();
                        move || {
                            order.borrow_mut().push("a");
                            Ok(())
                        }
                    })
                    .expect("defer a");
                scope
                    .defer({
                        let order = order.clone();
                        move || {
                            order.borrow_mut().push("b");
                            Ok(())
                        }
                    })
                    .expect("defer b");
                scope
                    .defer({
                        let order = order.clone();
                        move || {
                            order.borrow_mut().push("c");
                            Ok(())
                        }
                    })
                    .expect("defer c");
                scope.close().expect("close");
                obs.push(("value".to_string(), order.borrow().join(",")));
            }
            "double-close" => {
                let order = std::rc::Rc::new(RefCell::new(Vec::new()));
                let mut scope = ResourceScope::new("scope");
                scope
                    .defer({
                        let order = order.clone();
                        move || {
                            order.borrow_mut().push("a");
                            Ok(())
                        }
                    })
                    .expect("defer a");
                scope.close().expect("close");
                let second = scope.close();
                obs.push((
                    "value".to_string(),
                    format!("{}:{}", order.borrow().join(","), second.is_ok()),
                ));
            }
            "assert-open-after-close" => {
                let mut scope = ResourceScope::new("World resources");
                scope.close().expect("close");
                obs.push((
                    "error".to_string(),
                    match scope.assert_open() {
                        Ok(()) => "ok".to_string(),
                        Err(error) => error,
                    },
                ));
            }
            "is-closed" => {
                let mut scope = ResourceScope::new("scope");
                let before = scope.is_closed();
                scope.close().expect("close");
                obs.push((
                    "value".to_string(),
                    format!("{}:{}", before, scope.is_closed()),
                ));
            }
            "own" => {
                struct Owned(std::rc::Rc<RefCell<Vec<&'static str>>>);
                impl SessionResource for Owned {
                    fn close(&mut self) -> Result<(), String> {
                        self.0.borrow_mut().push("owned");
                        Ok(())
                    }
                }
                let order = std::rc::Rc::new(RefCell::new(Vec::new()));
                let mut scope = ResourceScope::new("scope");
                scope.own(Owned(order.clone())).expect("own");
                scope.close().expect("close");
                obs.push(("value".to_string(), order.borrow().join(",")));
            }
            "errors-aggregate" => {
                let mut scope = ResourceScope::new("mod-scope");
                scope.defer(|| Err("first".to_string())).expect("defer");
                scope.defer(|| Ok(())).expect("defer");
                scope.defer(|| Err("third".to_string())).expect("defer");
                obs.push((
                    "error".to_string(),
                    match scope.close() {
                        Ok(()) => "no-error".to_string(),
                        Err(error) => error.to_string(),
                    },
                ));
            }
            "error-count" => {
                let mut scope = ResourceScope::new("mod-scope");
                scope.defer(|| Err("first".to_string())).expect("defer");
                scope.defer(|| Err("third".to_string())).expect("defer");
                obs.push((
                    "value".to_string(),
                    match scope.close() {
                        Ok(()) => "no-error".to_string(),
                        Err(error) => format!("count={}", error.errors.len()),
                    },
                ));
            }
            _ => {}
        }
        obs.sort();
        obs
    }

    #[test]
    fn resources_goldens() {
        for &case in resources_goldens::RESOURCES_CASES {
            let mut expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            expected.sort();
            assert_eq!(run_case(case), expected, "resources case {}", case.name);
        }
    }
}

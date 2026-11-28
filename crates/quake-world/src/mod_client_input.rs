// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod client input subscription scopes.
//! Port of `src/world/session/mod-client-input.ts`.
//!
//! The journal queues applications and the listener opens one scope per
//! live application. Scope state uses short-lived `RefCell` borrows so a
//! nested application may reenter the same subscription mid-delivery,
//! mirroring the TS ordering where inner scopes update and drain before
//! suspended outer callbacks resume.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use quake_contracts::identity::{ActorId, ClientId};
use quake_contracts::mod_callbacks::{
    ModClientInputBinding, ModClientInputBindingPhase, ModClientInputOutput,
};

use crate::mod_client_applications::{
    ApplicationEvent, ApplicationOutcome, ListenerContext, ModClientApplications,
};
use crate::mod_client_input_values::ModClientApplication;

pub type ModClientInputCleanup = Box<dyn FnOnce() -> Result<(), String>>;

/// The `ModClientServices` input surface used by [`subscribe_mod_client_input`].
pub trait ModClientInputServices {
    fn actor(&self, client: &ClientId) -> Option<ActorId>;
    fn for_actor(&self, actor: &ActorId) -> Option<ClientId>;
}

/// Source operations behind one input subscription.
pub trait ModClientInputOperations<Call, Output> {
    fn open(&self, application: &ModClientApplication) -> Result<ModClientInputCleanup, String>;
    fn invoke(&self, call: &Call, application: &ModClientApplication) -> Result<(), String>;
    fn output(
        &self,
        _outputs: &[Output],
        _application: &ModClientApplication,
        _run: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<Vec<ModClientInputOutput>, String> {
        Err("Source input output adapter is unavailable".to_string())
    }
}

struct Scope {
    cleanup: Option<ModClientInputCleanup>,
    opening: bool,
    retired: bool,
}

struct Shared<Call, Output, Ops> {
    services: Rc<dyn ModClientInputServices>,
    operations: Rc<Ops>,
    bindings: Vec<ModClientInputBinding<Call, Output>>,
    active: RefCell<HashMap<u64, usize>>,
    scopes: RefCell<Vec<Scope>>,
}

impl<Call, Output, Ops> Shared<Call, Output, Ops> {
    fn live(&self, application: &ModClientApplication) -> bool {
        let identity = &application.identity;
        self.services.actor(&identity.client) == Some(identity.actor.clone())
            && self.services.for_actor(&identity.actor) == Some(identity.client.clone())
    }

    fn is_live(&self, invocation: u64, application: &ModClientApplication) -> bool {
        self.active.borrow().contains_key(&invocation) && self.live(application)
    }

    /// Drains retired scopes in LIFO order; returns collected cleanup errors.
    fn drain(&self) -> Vec<String> {
        let mut errors = Vec::new();
        loop {
            let top_retired = {
                let scopes = self.scopes.borrow();
                match scopes.last() {
                    Some(scope) => scope.retired && !scope.opening,
                    None => false,
                }
            };
            if !top_retired {
                break;
            }
            let cleanup = {
                let mut scopes = self.scopes.borrow_mut();
                scopes.pop().expect("top scope present").cleanup
            };
            if let Some(cleanup) = cleanup {
                if let Err(error) = cleanup() {
                    errors.push(error);
                }
            }
        }
        errors
    }

    fn run_calls(
        &self,
        binding: &ModClientInputBinding<Call, Output>,
        invocation: u64,
        application: &ModClientApplication,
    ) -> Vec<String>
    where
        Ops: ModClientInputOperations<Call, Output>,
    {
        let mut errors = Vec::new();
        for call in &binding.calls {
            if !self.is_live(invocation, application) {
                break;
            }
            if let Err(error) = self.operations.invoke(call, application) {
                errors.push(error);
                break;
            }
        }
        errors
    }
}

fn aggregate(errors: Vec<String>, message: &str) -> Result<(), String> {
    match errors.len() {
        0 => Ok(()),
        1 => Err(errors.into_iter().next().expect("counted")),
        _ => Err(message.to_string()),
    }
}

fn run_bindings<Call, Output, Ops>(
    context: &mut ListenerContext<'_>,
    shared: &Shared<Call, Output, Ops>,
    event: &ApplicationEvent,
) -> Vec<String>
where
    Call: Clone,
    Output: Clone,
    Ops: ModClientInputOperations<Call, Output>,
{
    let application = event.application().clone();
    let invocation = application.invocation;
    let mut errors = Vec::new();
    'bindings: for binding in &shared.bindings {
        if binding.scope != application.scope {
            continue;
        }
        match (event, &binding.phase) {
            (ApplicationEvent::Before { .. }, ModClientInputBindingPhase::Before { outputs }) => {
                match outputs {
                    Some(outputs) => {
                        let mut run = || {
                            let mut failures = Vec::new();
                            for call in &binding.calls {
                                if !shared.is_live(invocation, &application) {
                                    break;
                                }
                                if let Err(error) = shared.operations.invoke(call, &application) {
                                    failures.push(error);
                                    break;
                                }
                            }
                            match failures.len() {
                                0 => Ok(()),
                                1 => Err(failures.into_iter().next().expect("counted")),
                                _ => Err(sum_messages(failures)),
                            }
                        };
                        let produced =
                            match shared.operations.output(outputs, &application, &mut run) {
                                Ok(outputs) => outputs,
                                Err(error) => {
                                    errors.push(error);
                                    continue 'bindings;
                                }
                            };
                        if shared.is_live(invocation, &application) {
                            for output in produced {
                                if let Err(error) = context.apply_output(output) {
                                    errors.push(error);
                                }
                            }
                        }
                    }
                    _ => {
                        let failures = shared.run_calls(binding, invocation, &application);
                        if let Some(error) = failures.into_iter().next() {
                            errors.push(error);
                            break 'bindings;
                        }
                    }
                }
            }
            (ApplicationEvent::After { outcome, .. }, ModClientInputBindingPhase::After)
                if *outcome == ApplicationOutcome::Completed =>
            {
                let failures = shared.run_calls(binding, invocation, &application);
                if let Some(error) = failures.into_iter().next() {
                    errors.push(error);
                    break 'bindings;
                }
            }
            _ => {}
        }
    }
    errors
}

fn sum_messages(errors: Vec<String>) -> String {
    errors.join("\n")
}

/// Subscription handle returned by [`subscribe_mod_client_input`].
pub struct ModClientInputSubscription<Call, Output, Ops> {
    token: u64,
    shared: Rc<Shared<Call, Output, Ops>>,
}

impl<Call, Output, Ops> ModClientInputSubscription<Call, Output, Ops> {
    /// Unsubscribes, retires every active scope, and drains cleanups in LIFO order.
    pub fn unsubscribe(self, apps: &mut ModClientApplications<'_>) -> Result<(), String> {
        apps.unsubscribe(self.token);
        {
            let mut active = self.shared.active.borrow_mut();
            let indices: Vec<usize> = active.values().copied().collect();
            active.clear();
            let mut scopes = self.shared.scopes.borrow_mut();
            for index in indices {
                if index < scopes.len() {
                    scopes[index].retired = true;
                }
            }
        }
        aggregate(self.shared.drain(), "Component input cleanup failed")
    }
}

/// Opens a client-input scope per live application and dispatches bound calls.
pub fn subscribe_mod_client_input<Call, Output, Ops>(
    apps: &mut ModClientApplications<'_>,
    services: Rc<dyn ModClientInputServices>,
    bindings: Vec<ModClientInputBinding<Call, Output>>,
    operations: Ops,
) -> ModClientInputSubscription<Call, Output, Ops>
where
    Call: Clone + 'static,
    Ops: ModClientInputOperations<Call, Output> + 'static,
    Output: Clone + 'static,
{
    if bindings.is_empty() {
        return ModClientInputSubscription {
            token: u64::MAX,
            shared: Rc::new(Shared {
                services,
                operations: Rc::new(operations),
                bindings,
                active: RefCell::new(HashMap::new()),
                scopes: RefCell::new(Vec::new()),
            }),
        };
    }
    let shared = Rc::new(Shared {
        services,
        operations: Rc::new(operations),
        bindings,
        active: RefCell::new(HashMap::new()),
        scopes: RefCell::new(Vec::new()),
    });
    let listener_shared = Rc::clone(&shared);
    let token = apps.subscribe(move |context, event| {
        let invocation = event.application().invocation;
        if event.phase() == "before" {
            let application = event.application().clone();
            if !listener_shared.live(&application)
                || !listener_shared
                    .bindings
                    .iter()
                    .any(|binding| binding.scope == application.scope)
            {
                return Ok(());
            }

            let index = {
                let mut scopes = listener_shared.scopes.borrow_mut();
                let index = scopes.len();
                scopes.push(Scope {
                    cleanup: None,
                    opening: true,
                    retired: false,
                });
                index
            };
            listener_shared
                .active
                .borrow_mut()
                .insert(invocation, index);
            let mut errors = Vec::new();
            match listener_shared.operations.open(&application) {
                Ok(cleanup) => {
                    listener_shared.scopes.borrow_mut()[index].cleanup = Some(cleanup);
                }
                Err(error) => {
                    listener_shared.active.borrow_mut().remove(&invocation);
                    listener_shared.scopes.borrow_mut()[index].retired = true;
                    errors.push(error);
                }
            }
            listener_shared.scopes.borrow_mut()[index].opening = false;
            errors.extend(listener_shared.drain());
            aggregate(errors, "Component input opening and cleanup failed")?;
        }
        if !listener_shared.active.borrow().contains_key(&invocation) {
            return Ok(());
        }
        let mut errors = run_bindings(context, &listener_shared, event);
        if event.phase() == "after" {
            if let Some(index) = listener_shared.active.borrow_mut().remove(&invocation) {
                listener_shared.scopes.borrow_mut()[index].retired = true;
                errors.extend(listener_shared.drain());
            }
        }
        aggregate(errors, "Component input callback and cleanup failed")
    });
    ModClientInputSubscription { token, shared }
}

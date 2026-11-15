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

#[path = "clientinput_goldens.rs"]
mod clientinput_goldens;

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
#[cfg(test)]
mod tests {
    use super::*;
    use crate::mod_client_applications::ApplicationInput;
    use crate::mod_client_input_values::{
        ModClientAngleSpace, ModClientApplication, ModClientIdentity,
    };
    use quake_contracts::identity::{create_identity_owner, ActorId, ClientId};
    use quake_contracts::math::vec3;
    use quake_contracts::mod_callbacks::ModClientScope;
    use quake_contracts::protocol::{Q1UserCommand, UserCommand};
    use quake_contracts::time::{FrameContext, FramePhase, SourceTime};

    struct Fixture {
        actor: ActorId,
        client: ClientId,
        live: Rc<std::cell::Cell<bool>>,
    }

    fn fixture() -> Fixture {
        let owner = create_identity_owner("component-input");
        Fixture {
            actor: owner.actor(1, 0),
            client: owner.client(0, 0),
            live: Rc::new(std::cell::Cell::new(true)),
        }
    }

    struct Services {
        actor: ActorId,
        client: ClientId,
        live: Rc<std::cell::Cell<bool>>,
    }

    impl ModClientInputServices for Services {
        fn actor(&self, client: &ClientId) -> Option<ActorId> {
            (self.live.get() && client == &self.client).then(|| self.actor.clone())
        }
        fn for_actor(&self, actor: &ActorId) -> Option<ClientId> {
            (self.live.get() && actor == &self.actor).then(|| self.client.clone())
        }
    }

    fn input_with_fixture(fixture: &Fixture) -> ApplicationInput {
        ApplicationInput {
            identity: ModClientIdentity {
                client: fixture.client.clone(),
                actor: fixture.actor.clone(),
            },
            command: UserCommand::Q1Netquake(Q1UserCommand {
                acknowledged_server_time_seconds: 0.0,
                view_angles: vec3(0.0, 0.0, 0.0),
                forward_move: 0.0,
                side_move: 0.0,
                up_move: 0.0,
                buttons: 0.0,
                impulse: 0.0,
            }),
            absolute_aim: vec3(0.0, 0.0, 0.0),
            frame: FrameContext {
                frame: 1,
                time: SourceTime::Seconds(1.0),
                elapsed: SourceTime::Seconds(0.02),
                phase: FramePhase::FrameEntry,
            },
            accepted: None,
            arsenal: None,
            controls_impulse: None,
            parent_invocation: None,
            scope: ModClientScope::ClientCommand,
            angle_space: ModClientAngleSpace::Absolute,
        }
    }

    #[derive(Default)]
    struct Recorder {
        calls: std::cell::RefCell<Vec<String>>,
        opened: std::cell::Cell<u64>,
        invoked: std::cell::Cell<u64>,
        closed: std::cell::Cell<u64>,
        current: std::cell::Cell<u64>,
    }

    type Apps = ModClientApplications<'static>;

    struct Ctx {
        fixture: Fixture,
        recorder: Rc<Recorder>,
        apps: Apps,
    }

    impl Ctx {
        fn new() -> Self {
            let fixture = fixture();
            let live = Rc::clone(&fixture.live);
            let live_fn: &'static dyn for<'a> Fn(&'a ModClientIdentity) -> bool =
                Box::leak(Box::new(move |_: &ModClientIdentity| live.get()));
            let apps = ModClientApplications::new(live_fn);
            Self {
                fixture,
                recorder: Rc::new(Recorder::default()),
                apps,
            }
        }

        fn services(&self) -> Rc<dyn ModClientInputServices> {
            Rc::new(Services {
                actor: self.fixture.actor.clone(),
                client: self.fixture.client.clone(),
                live: Rc::clone(&self.fixture.live),
            })
        }
        #[allow(dead_code)]
        fn remove(&mut self) {
            self.fixture.live.set(false);
            let actor = self.fixture.actor.clone();
            let _ = self.apps.release(&actor);
        }
    }

    struct NestingOps {
        recorder: Rc<Recorder>,
        apps_ptr: *mut Apps,
        actor: ActorId,
        client: ClientId,
        live: Rc<std::cell::Cell<bool>>,
        retire_at: String,
    }

    unsafe impl Send for NestingOps {}
    unsafe impl Sync for NestingOps {}

    impl NestingOps {
        #[allow(clippy::mut_from_ref)]
        fn apps(&self) -> &mut Apps {
            unsafe { &mut *self.apps_ptr }
        }
        fn remove(&self) {
            self.live.set(false);
            let actor = self.actor.clone();
            let _ = self.apps().release(&actor);
        }
        fn input(&self) -> ApplicationInput {
            ApplicationInput {
                identity: ModClientIdentity {
                    client: self.client.clone(),
                    actor: self.actor.clone(),
                },
                command: UserCommand::Q1Netquake(Q1UserCommand {
                    acknowledged_server_time_seconds: 0.0,
                    view_angles: vec3(0.0, 0.0, 0.0),
                    forward_move: 0.0,
                    side_move: 0.0,
                    up_move: 0.0,
                    buttons: 0.0,
                    impulse: 0.0,
                }),
                absolute_aim: vec3(0.0, 0.0, 0.0),
                frame: FrameContext {
                    frame: 1,
                    time: SourceTime::Seconds(1.0),
                    elapsed: SourceTime::Seconds(0.02),
                    phase: FramePhase::FrameEntry,
                },
                accepted: None,
                arsenal: None,
                controls_impulse: None,
                parent_invocation: None,
                scope: ModClientScope::ClientCommand,
                angle_space: ModClientAngleSpace::Absolute,
            }
        }
    }

    impl ModClientInputOperations<String, String> for NestingOps {
        fn open(
            &self,
            application: &ModClientApplication,
        ) -> Result<ModClientInputCleanup, String> {
            let previous = self.recorder.current.replace(application.invocation);
            if self.retire_at == "open" && application.invocation == 2 {
                self.remove();
            }
            let recorder = Rc::clone(&self.recorder);
            Ok(Box::new(move || {
                recorder
                    .calls
                    .borrow_mut()
                    .push(format!("close:{}", recorder.current.get()));
                if recorder.current.get() != 0 {
                    recorder.closed.set(recorder.closed.get() + 1);
                }
                recorder.current.set(previous);
                Ok(())
            }))
        }
        fn invoke(&self, call: &String, application: &ModClientApplication) -> Result<(), String> {
            self.recorder.invoked.set(self.recorder.invoked.get() + 1);
            if self.recorder.current.get() != application.invocation {
                return Err("wrong context".to_string());
            }
            self.recorder
                .calls
                .borrow_mut()
                .push(format!("{call}:{}", self.recorder.current.get()));
            if call == "enter" && self.recorder.current.get() == 1 {
                let nested = self
                    .apps()
                    .begin(self.input(), None)
                    .expect("begin")
                    .expect("application");
                self.apps()
                    .finish(Some(nested.invocation), false)
                    .expect("finish");
                if self.recorder.current.get() != 1 {
                    return Err("nested leaked".to_string());
                }
            }
            if call == "finish" && self.recorder.current.get() == 1 && self.retire_at.is_empty() {
                self.remove();
            }
            if call == "finish" && application.invocation == 2 && self.retire_at == "after" {
                self.remove();
            }
            if call == "nest" && application.invocation == 1 {
                let begin = self.apps().begin(self.input(), None);
                let nested = begin.expect("begin");
                if let Some(nested) = nested {
                    self.apps()
                        .finish(Some(nested.invocation), false)
                        .expect("finish");
                }
            }
            Ok(())
        }
    }

    struct SimpleOps {
        recorder: Rc<Recorder>,
        fail_open: bool,
        fail_invoke: bool,
        fail_cleanup: bool,
        retire_in_open: bool,
        live: Rc<std::cell::Cell<bool>>,
        #[allow(dead_code)]
        actor: ActorId,
    }

    impl ModClientInputOperations<String, String> for SimpleOps {
        fn open(&self, _: &ModClientApplication) -> Result<ModClientInputCleanup, String> {
            self.recorder.opened.set(self.recorder.opened.get() + 1);
            if self.fail_open {
                return Err("open failed".to_string());
            }
            if self.retire_in_open {
                self.live.set(false);
            }
            let recorder = Rc::clone(&self.recorder);
            let fail_cleanup = self.fail_cleanup;
            Ok(Box::new(move || {
                recorder.closed.set(recorder.closed.get() + 1);
                if fail_cleanup {
                    Err("cleanup failed".to_string())
                } else {
                    Ok(())
                }
            }))
        }
        fn invoke(&self, _: &String, _: &ModClientApplication) -> Result<(), String> {
            self.recorder.invoked.set(self.recorder.invoked.get() + 1);
            if self.fail_invoke {
                Err("source failed".to_string())
            } else {
                Ok(())
            }
        }
    }

    struct OutputOps {
        recorder: Rc<Recorder>,
    }

    impl ModClientInputOperations<String, String> for OutputOps {
        fn open(&self, _: &ModClientApplication) -> Result<ModClientInputCleanup, String> {
            Ok(Box::new(|| Ok(())))
        }
        fn invoke(&self, call: &String, _: &ModClientApplication) -> Result<(), String> {
            self.recorder.calls.borrow_mut().push(call.clone());
            Ok(())
        }
        fn output(
            &self,
            _: &[String],
            _: &ModClientApplication,
            run: &mut dyn FnMut() -> Result<(), String>,
        ) -> Result<Vec<ModClientInputOutput>, String> {
            run()?;
            Ok(vec![ModClientInputOutput::SetScalar {
                input: quake_contracts::mod_callbacks::ModClientScalarInput::Impulse,
                value: 42.0,
            }])
        }
    }

    fn binding_before(calls: &[&str]) -> ModClientInputBinding<String, String> {
        ModClientInputBinding {
            scope: ModClientScope::ClientCommand,
            calls: calls.iter().map(|call| call.to_string()).collect(),
            phase: ModClientInputBindingPhase::Before { outputs: None },
        }
    }

    fn binding_after(calls: &[&str]) -> ModClientInputBinding<String, String> {
        ModClientInputBinding {
            scope: ModClientScope::ClientCommand,
            calls: calls.iter().map(|call| call.to_string()).collect(),
            phase: ModClientInputBindingPhase::After,
        }
    }

    fn run_case(case: &clientinput_goldens::ClientInputCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "nested-contexts" => {
                let mut ctx = Ctx::new();
                let ops = NestingOps {
                    recorder: Rc::clone(&ctx.recorder),
                    apps_ptr: &mut ctx.apps as *mut Apps,
                    actor: ctx.fixture.actor.clone(),
                    client: ctx.fixture.client.clone(),
                    live: Rc::clone(&ctx.fixture.live),
                    retire_at: String::new(),
                };
                let services = ctx.services().clone();
                let stop = subscribe_mod_client_input(
                    &mut ctx.apps,
                    services,
                    vec![
                        binding_before(&["enter"]),
                        binding_after(&["finish", "late"]),
                    ],
                    ops,
                );
                let begin = ctx.apps.begin(input_with_fixture(&ctx.fixture), None);
                let Some(app) = begin.expect("begin") else {
                    panic!("OUTER NONE")
                };
                ctx.apps
                    .finish(Some(app.invocation), false)
                    .expect("finish");
                obs.push(("calls".to_string(), ctx.recorder.calls.borrow().join(" ")));
                obs.push((
                    "current".to_string(),
                    ctx.recorder.current.get().to_string(),
                ));
                obs.push((
                    "checkpoint".to_string(),
                    ctx.apps.checkpoint().expect("checkpoint").to_string(),
                ));
                stop.unsubscribe(&mut ctx.apps).expect("stop");
            }
            "after-only-failures" => {
                let mut ctx = Ctx::new();
                let ops = SimpleOps {
                    recorder: Rc::clone(&ctx.recorder),
                    fail_open: false,
                    fail_invoke: true,
                    fail_cleanup: true,
                    retire_in_open: false,
                    live: ctx.fixture.live.clone(),
                    actor: ctx.fixture.actor.clone(),
                };
                let services = ctx.services().clone();
                let stop = subscribe_mod_client_input(
                    &mut ctx.apps,
                    services,
                    vec![binding_after(&["finish"])],
                    ops,
                );
                let begin = ctx.apps.begin(input_with_fixture(&ctx.fixture), None);
                let Some(app) = begin.expect("begin") else {
                    panic!("OUTER NONE")
                };
                let error = ctx
                    .apps
                    .finish(Some(app.invocation), false)
                    .err()
                    .expect("finish error")
                    .message()
                    .to_string();
                obs.push(("error".to_string(), error));
                obs.push(("opened".to_string(), ctx.recorder.opened.get().to_string()));
                obs.push((
                    "invoked".to_string(),
                    ctx.recorder.invoked.get().to_string(),
                ));
                obs.push(("closed".to_string(), ctx.recorder.closed.get().to_string()));
                obs.push((
                    "checkpoint".to_string(),
                    ctx.apps.checkpoint().expect("checkpoint").to_string(),
                ));
                stop.unsubscribe(&mut ctx.apps).expect("stop");
            }
            "removal-during-open" => {
                let mut ctx = Ctx::new();
                let ops = SimpleOps {
                    recorder: Rc::clone(&ctx.recorder),
                    fail_open: false,
                    fail_invoke: true,
                    fail_cleanup: false,
                    retire_in_open: true,
                    live: ctx.fixture.live.clone(),
                    actor: ctx.fixture.actor.clone(),
                };
                let services = ctx.services().clone();
                let stop = subscribe_mod_client_input(
                    &mut ctx.apps,
                    services,
                    vec![binding_before(&["enter"])],
                    ops,
                );
                let app = ctx
                    .apps
                    .begin(input_with_fixture(&ctx.fixture), None)
                    .expect("begin");
                ctx.apps
                    .finish(app.map(|app| app.invocation), false)
                    .expect("finish");
                obs.push(("closed".to_string(), ctx.recorder.closed.get().to_string()));
                obs.push((
                    "invoked".to_string(),
                    ctx.recorder.invoked.get().to_string(),
                ));
                obs.push((
                    "checkpoint".to_string(),
                    ctx.apps.checkpoint().expect("checkpoint").to_string(),
                ));
                stop.unsubscribe(&mut ctx.apps).expect("stop");
            }
            "nested-retire-open" | "nested-retire-after" => {
                let mut ctx = Ctx::new();
                let retire_at = if case.name == "nested-retire-open" {
                    "open".to_string()
                } else {
                    "after".to_string()
                };
                let ops = NestingOps {
                    recorder: Rc::clone(&ctx.recorder),
                    apps_ptr: &mut ctx.apps as *mut Apps,
                    actor: ctx.fixture.actor.clone(),
                    client: ctx.fixture.client.clone(),
                    live: Rc::clone(&ctx.fixture.live),
                    retire_at,
                };
                let services = ctx.services().clone();
                let stop = subscribe_mod_client_input(
                    &mut ctx.apps,
                    services,
                    vec![binding_before(&["nest"]), binding_after(&["finish"])],
                    ops,
                );

                let begin = ctx.apps.begin(input_with_fixture(&ctx.fixture), None);
                let Some(app) = begin.expect("begin") else {
                    panic!("OUTER NONE")
                };
                ctx.apps
                    .finish(Some(app.invocation), false)
                    .expect("finish");
                let closed = ctx
                    .recorder
                    .calls
                    .borrow()
                    .iter()
                    .filter_map(|entry| entry.strip_prefix("close:"))
                    .collect::<Vec<_>>()
                    .join(",");
                obs.push(("closed".to_string(), closed));
                obs.push((
                    "current".to_string(),
                    ctx.recorder.current.get().to_string(),
                ));
                obs.push((
                    "checkpoint".to_string(),
                    ctx.apps.checkpoint().expect("checkpoint").to_string(),
                ));
                stop.unsubscribe(&mut ctx.apps).expect("stop");
            }
            "output-adapter-missing" => {
                let mut ctx = Ctx::new();
                let ops = SimpleOps {
                    recorder: Rc::clone(&ctx.recorder),
                    fail_open: false,
                    fail_invoke: false,
                    fail_cleanup: false,
                    retire_in_open: false,
                    live: ctx.fixture.live.clone(),
                    actor: ctx.fixture.actor.clone(),
                };
                let bindings = vec![ModClientInputBinding {
                    scope: ModClientScope::ClientCommand,
                    calls: vec!["enter".to_string()],
                    phase: ModClientInputBindingPhase::Before {
                        outputs: Some(vec!["impulse".to_string()]),
                    },
                }];
                let services = ctx.services().clone();
                let stop = subscribe_mod_client_input(&mut ctx.apps, services, bindings, ops);
                let error = ctx
                    .apps
                    .begin(input_with_fixture(&ctx.fixture), None)
                    .err()
                    .expect("begin error")
                    .message()
                    .to_string();
                obs.push(("error".to_string(), error));
                stop.unsubscribe(&mut ctx.apps).expect("stop");
            }
            "before-outputs" => {
                let mut ctx = Ctx::new();
                let ops = OutputOps {
                    recorder: Rc::clone(&ctx.recorder),
                };
                let bindings = vec![ModClientInputBinding {
                    scope: ModClientScope::ClientCommand,
                    calls: vec!["enter".to_string()],
                    phase: ModClientInputBindingPhase::Before {
                        outputs: Some(vec!["impulse".to_string()]),
                    },
                }];
                let services = ctx.services().clone();
                let stop = subscribe_mod_client_input(&mut ctx.apps, services, bindings, ops);
                let begin = ctx.apps.begin(input_with_fixture(&ctx.fixture), None);
                let Some(app) = begin.expect("begin") else {
                    panic!("OUTER NONE")
                };
                let (impulse, buttons) = match &app.command {
                    UserCommand::Q1Netquake(cmd) => (cmd.impulse, cmd.buttons),
                    other => (f64::NAN, f64::NAN),
                };
                ctx.apps
                    .finish(Some(app.invocation), false)
                    .expect("finish");
                obs.push(("calls".to_string(), ctx.recorder.calls.borrow().join(",")));
                obs.push(("impulse".to_string(), (impulse as i64).to_string()));
                obs.push(("buttons".to_string(), (buttons as i64).to_string()));
                obs.push((
                    "checkpoint".to_string(),
                    ctx.apps.checkpoint().expect("checkpoint").to_string(),
                ));
                stop.unsubscribe(&mut ctx.apps).expect("stop");
            }
            _ => {}
        }
        obs
    }

    #[test]
    fn clientinput_goldens() {
        for case in clientinput_goldens::CLIENTINPUT_CASES {
            let obs = run_case(case);
            let expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            assert_eq!(obs, expected, "clientinput case {}", case.name);
        }
    }
}

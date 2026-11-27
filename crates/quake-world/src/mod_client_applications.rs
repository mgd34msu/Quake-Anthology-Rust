// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod client application journal.
//! Port of `src/world/session/mod-client-applications.ts` (application shape
//! in `src/world/session/mod-clients.ts`).

use quake_contracts::gameplay::ArsenalIntent;
use quake_contracts::identity::{same_actor, ActorId};
use quake_contracts::math::Vec3;
use quake_contracts::mod_callbacks::ModClientInputOutput;
use quake_contracts::protocol::UserCommand;
use quake_contracts::session::ModClientCommand;
use quake_contracts::time::FrameContext;

use crate::mod_client_command::{
    mod_client_command_aim, mod_client_command_impulse, mod_client_command_scalar,
    mod_client_output_changes,
};
use crate::mod_client_input_values::{
    ModClientAngleSpace, ModClientApplication, ModClientIdentity, ModClientScope,
};
/// Canonical `mod-clients.ts` publication and service seams, re-exported
/// here so journal subscribers can name the TS shapes through this module;
/// the journal's [`ApplicationEvent`] remains the callback-carrying view
/// whose `before` output authority is [`ListenerContext::apply_output`].
pub use crate::mod_client_input_values::{
    ModClientApplicationEvent, ModClientApplicationOutcome, ModClientServices,
};

#[derive(Clone, Debug)]
pub struct ApplicationInput {
    pub identity: ModClientIdentity,
    pub command: UserCommand,
    pub absolute_aim: Vec3,
    pub frame: FrameContext,
    pub accepted: Option<ModClientCommand>,
    pub arsenal: Option<Option<ArsenalIntent>>,
    pub controls_impulse: Option<f64>,
    pub parent_invocation: Option<u64>,
    pub scope: ModClientScope,
    pub angle_space: ModClientAngleSpace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplicationOutcome {
    Completed,
    ActorRemoved,
    Failed,
}

#[derive(Clone, Debug)]
pub enum ApplicationEvent {
    Before {
        application: ModClientApplication,
    },
    After {
        application: ModClientApplication,
        outcome: ApplicationOutcome,
    },
}

impl ApplicationEvent {
    pub fn phase(&self) -> &'static str {
        match self {
            ApplicationEvent::Before { .. } => "before",
            ApplicationEvent::After { .. } => "after",
        }
    }
    pub fn application(&self) -> &ModClientApplication {
        match self {
            ApplicationEvent::Before { application } => application,
            ApplicationEvent::After { application, .. } => application,
        }
    }
    pub fn outcome(&self) -> Option<ApplicationOutcome> {
        match self {
            ApplicationEvent::Before { .. } => None,
            ApplicationEvent::After { outcome, .. } => Some(*outcome),
        }
    }
}

impl From<ApplicationOutcome> for ModClientApplicationOutcome {
    fn from(outcome: ApplicationOutcome) -> Self {
        match outcome {
            ApplicationOutcome::Completed => ModClientApplicationOutcome::Completed,
            ApplicationOutcome::ActorRemoved => ModClientApplicationOutcome::ActorRemoved,
            ApplicationOutcome::Failed => ModClientApplicationOutcome::Failed,
        }
    }
}

impl From<ModClientApplicationOutcome> for ApplicationOutcome {
    fn from(outcome: ModClientApplicationOutcome) -> Self {
        match outcome {
            ModClientApplicationOutcome::Completed => ApplicationOutcome::Completed,
            ModClientApplicationOutcome::ActorRemoved => ApplicationOutcome::ActorRemoved,
            ModClientApplicationOutcome::Failed => ApplicationOutcome::Failed,
        }
    }
}

impl From<ApplicationEvent> for ModClientApplicationEvent {
    fn from(event: ApplicationEvent) -> Self {
        match event {
            ApplicationEvent::Before { application } => {
                ModClientApplicationEvent::Before { application }
            }
            ApplicationEvent::After {
                application,
                outcome,
            } => ModClientApplicationEvent::After {
                application,
                outcome: outcome.into(),
            },
        }
    }
}

impl From<ModClientApplicationEvent> for ApplicationEvent {
    fn from(event: ModClientApplicationEvent) -> Self {
        match event {
            ModClientApplicationEvent::Before { application } => {
                ApplicationEvent::Before { application }
            }
            ModClientApplicationEvent::After {
                application,
                outcome,
            } => ApplicationEvent::After {
                application,
                outcome: outcome.into(),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ApplicationError {
    Message(String),
    Aggregate {
        message: String,
        errors: Vec<String>,
    },
}

impl ApplicationError {
    pub fn message(&self) -> &str {
        match self {
            ApplicationError::Message(message) => message,
            ApplicationError::Aggregate { message, .. } => message,
        }
    }
    pub fn error_count(&self) -> usize {
        match self {
            ApplicationError::Message(_) => 1,
            ApplicationError::Aggregate { errors, .. } => errors.len(),
        }
    }
}

impl std::fmt::Display for ApplicationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message())
    }
}

impl std::error::Error for ApplicationError {}

pub struct ListenerContext<'x> {
    live: &'x dyn Fn(&ModClientIdentity) -> bool,
    pending: &'x mut Vec<PendingApplication>,
    current: Option<u64>,
    listening: Option<(u64, u64)>,
    subscribed: &'x [bool],
}

impl<'x> ListenerContext<'x> {
    pub fn live(&self, identity: &ModClientIdentity) -> bool {
        (self.live)(identity)
    }
    pub fn application(&self, invocation: u64) -> Option<ModClientApplication> {
        self.pending
            .iter()
            .find(|pending| pending.invocation == invocation)
            .map(|pending| pending.snapshot())
    }
    pub fn apply_output(&mut self, output: ModClientInputOutput) -> Result<(), String> {
        let Some((listener, invocation)) = self.listening else {
            return Err("Input output is outside its live before callback".to_string());
        };
        if !self
            .subscribed
            .get(listener as usize)
            .copied()
            .unwrap_or(false)
        {
            return Err("Input output is outside its live before callback".to_string());
        }
        if self.current != Some(invocation) {
            return Err("Input output is outside its live before callback".to_string());
        }
        let Some(record) = self
            .pending
            .iter_mut()
            .find(|pending| pending.invocation == invocation)
        else {
            return Err("Input output is outside its live before callback".to_string());
        };
        if !(self.live)(&record.identity) {
            return Err("Input output is outside its live before callback".to_string());
        }
        record.apply(output)
    }
}

struct PendingApplication {
    identity: ModClientIdentity,
    invocation: u64,
    parent_invocation: Option<u64>,
    scope: ModClientScope,
    command: UserCommand,
    angle_space: ModClientAngleSpace,
    aim: Vec3,
    frame: FrameContext,
    accepted: Option<ModClientCommand>,
    arsenal: Option<ArsenalIntent>,
    impulse: f64,
    encode_aim: Option<Box<dyn Fn(Vec3, &UserCommand) -> UserCommand>>,
    listeners: Vec<u64>,
}

impl PendingApplication {
    fn snapshot(&self) -> ModClientApplication {
        ModClientApplication {
            identity: self.identity.clone(),
            invocation: self.invocation,
            parent_invocation: self.parent_invocation,
            scope: self.scope,
            command: self.command.clone(),
            angle_space: self.angle_space,
            absolute_aim: self.aim,
            frame: self.frame.clone(),
            accepted: self.accepted.clone(),
            arsenal: self.arsenal.clone(),
            controls_impulse: Some(self.impulse),
        }
    }

    fn apply(&mut self, output: ModClientInputOutput) -> Result<(), String> {
        for change in mod_client_output_changes(output) {
            match change {
                ModClientInputOutput::SetAngles { value } => {
                    if ![value.x, value.y, value.z]
                        .iter()
                        .all(|component| component.is_finite())
                    {
                        return Err("Source input aim must be finite".to_string());
                    }
                    let next = match &self.encode_aim {
                        Some(encode) => encode(value, &self.command),
                        None => mod_client_command_aim(&self.command, value, self.aim),
                    };
                    if next.kind() != self.command.kind() {
                        return Err("Input output changed command dialect".to_string());
                    }
                    self.command = next;
                    self.aim = value;
                }
                ModClientInputOutput::SetScalar { input, value } => {
                    self.command = mod_client_command_scalar(&self.command, input, value)?;
                    if input == quake_contracts::mod_callbacks::ModClientScalarInput::Impulse {
                        self.impulse = value;
                        if let Some(arsenal) = self.arsenal.as_mut() {
                            arsenal.impulse = Some(value);
                        }
                    }
                }
                ModClientInputOutput::Consume { .. } => {}
            }
        }
        Ok(())
    }
}

/// One ordered application journal; source owners decide where an operation begins and ends.
pub struct ModClientApplications<'a> {
    live: &'a dyn Fn(&ModClientIdentity) -> bool,
    listeners: Vec<
        Option<
            std::rc::Rc<dyn Fn(&mut ListenerContext<'_>, &ApplicationEvent) -> Result<(), String>>,
        >,
    >,
    subscribed: Vec<bool>,
    pending: Vec<PendingApplication>,
    current: Option<u64>,
    ordinal: u64,
    listening: Option<(u64, u64)>,
}

impl<'a> ModClientApplications<'a> {
    pub fn new(live: &'a dyn Fn(&ModClientIdentity) -> bool) -> Self {
        Self {
            live,
            listeners: Vec::new(),
            subscribed: Vec::new(),
            pending: Vec::new(),
            current: None,
            ordinal: 0,
            listening: None,
        }
    }

    pub fn is_live_identity(&self, identity: &ModClientIdentity) -> bool {
        (self.live)(identity)
    }

    pub fn subscribed_len_dbg(&self) -> usize {
        self.subscribed.len()
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    pub fn active(&self) -> bool {
        self.subscribed.iter().any(|flag| *flag)
    }

    pub fn subscribe(
        &mut self,
        listener: impl Fn(&mut ListenerContext<'_>, &ApplicationEvent) -> Result<(), String> + 'static,
    ) -> u64 {
        match self.listeners.iter().position(Option::is_none) {
            Some(index) => {
                self.listeners[index] = Some(std::rc::Rc::new(listener));
                self.subscribed[index] = true;
                index as u64
            }
            None => {
                self.listeners.push(Some(std::rc::Rc::new(listener)));
                self.subscribed.push(true);
                (self.listeners.len() - 1) as u64
            }
        }
    }

    pub fn unsubscribe(&mut self, listener: u64) -> bool {
        match self.listeners.get_mut(listener as usize) {
            Some(slot) if slot.is_some() => {
                *slot = None;
                self.subscribed[listener as usize] = false;
                true
            }
            _ => false,
        }
    }

    fn find_pending(&self, invocation: u64) -> Option<usize> {
        self.pending
            .iter()
            .position(|pending| pending.invocation == invocation)
    }

    pub fn begin(
        &mut self,
        input: ApplicationInput,
        encode_aim: Option<Box<dyn Fn(Vec3, &UserCommand) -> UserCommand>>,
    ) -> Result<Option<ModClientApplication>, ApplicationError> {
        if !self.active() || !(self.live)(&input.identity) {
            return Ok(None);
        }
        if self.ordinal == u64::MAX {
            return Err(ApplicationError::Message(
                "Client application ordinal exhausted".to_string(),
            ));
        }
        let mut parent: Option<u64> = self.current;
        if let Some(expected) = input.parent_invocation {
            let mut found = self.current == Some(expected);
            if found && parent.is_none() {
                parent = self.current;
            }
            for pending in &self.pending {
                if pending.invocation == expected {
                    found = true;
                    if parent.is_none_or(|parent_invocation| pending.invocation > parent_invocation)
                    {
                        parent = Some(pending.invocation);
                    }
                }
            }
            if !found {
                return Err(ApplicationError::Message(
                    "Input application parent is no longer active".to_string(),
                ));
            }
        }
        let parent_record = parent.and_then(|invocation| {
            self.pending
                .iter()
                .find(|pending| pending.invocation == invocation)
        });
        let arsenal = match input.arsenal {
            Some(arsenal) => arsenal,
            None => match parent_record {
                Some(parent) if same_actor(&parent.identity.actor, &input.identity.actor) => {
                    parent.arsenal.clone()
                }
                _ => input
                    .accepted
                    .as_ref()
                    .and_then(|accepted| accepted.input.arsenal.clone()),
            },
        };
        let impulse = input
            .controls_impulse
            .or_else(|| arsenal.as_ref().and_then(|arsenal| arsenal.impulse))
            .unwrap_or_else(|| mod_client_command_impulse(&input.command));
        self.ordinal += 1;
        let invocation = self.ordinal;
        let record = PendingApplication {
            identity: input.identity.clone(),
            invocation,
            parent_invocation: parent,
            scope: input.scope,
            command: input.command.clone(),
            angle_space: input.angle_space,
            aim: input.absolute_aim,
            frame: input.frame.clone(),
            accepted: input.accepted.clone(),
            arsenal,
            impulse,
            encode_aim,
            listeners: Vec::new(),
        };
        self.pending.push(record);
        let snapshot = self
            .pending
            .last()
            .map(|pending| pending.snapshot())
            .expect("pending record inserted");
        let event = ApplicationEvent::Before {
            application: snapshot.clone(),
        };
        let listeners: Vec<u64> = self
            .listeners
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.is_some())
            .map(|(index, _)| index as u64)
            .collect();
        if let Err(error) = self.publish(&event, &listeners) {
            // Journal `begin` cleanup: finish failed, else aggregate.
            let cleanup = self.finish(Some(invocation), true);
            return Err(match cleanup {
                Ok(()) => error,
                Err(cleanup_error) => ApplicationError::Aggregate {
                    message: "Input callback and cleanup failed".to_string(),
                    errors: vec![
                        error.message().to_string(),
                        cleanup_error.message().to_string(),
                    ],
                },
            });
        }
        // TS returns the application object unconditionally and its command
        // getter reflects output mutations. Prefer the live post-publish view
        // (mutations included); a release during publish may have finished
        // this invocation already, in which case TS still returns the object.
        let live_view = self
            .find_pending(invocation)
            .map(|index| self.pending[index].snapshot());
        Ok(live_view.or(Some(snapshot)))
    }

    pub fn finish(
        &mut self,
        application: Option<u64>,
        failed: bool,
    ) -> Result<(), ApplicationError> {
        let Some(invocation) = application else {
            return Ok(());
        };
        let Some(index) = self.find_pending(invocation) else {
            return Ok(());
        };
        let record = self.pending.remove(index);
        let outcome = if failed {
            ApplicationOutcome::Failed
        } else if (self.live)(&record.identity) {
            ApplicationOutcome::Completed
        } else {
            ApplicationOutcome::ActorRemoved
        };
        let event = ApplicationEvent::After {
            application: record.snapshot(),
            outcome,
        };
        self.publish(&event, &record.listeners)
    }

    pub fn release(&mut self, actor: &ActorId) -> Result<(), ApplicationError> {
        let mut errors: Vec<String> = Vec::new();
        let invocations: Vec<u64> = self
            .pending
            .iter()
            .rev()
            .filter(|pending| same_actor(&pending.identity.actor, actor))
            .map(|pending| pending.invocation)
            .collect();
        for invocation in invocations {
            if let Err(error) = self.finish(Some(invocation), false) {
                errors.push(error.message().to_string());
            }
        }
        match errors.len() {
            0 => Ok(()),
            1 => Err(ApplicationError::Message(errors.pop().expect("counted"))),
            _ => Err(ApplicationError::Aggregate {
                message: "Client input release callbacks failed".to_string(),
                errors,
            }),
        }
    }

    fn publish(
        &mut self,
        event: &ApplicationEvent,
        listeners: &[u64],
    ) -> Result<(), ApplicationError> {
        let previous = self.current;
        self.current = Some(event.application().invocation);
        let invocation = event.application().invocation;
        let mut errors: Vec<String> = Vec::new();
        for &listener in listeners {
            if self
                .listeners
                .get(listener as usize)
                .is_none_or(|slot| slot.is_none())
            {
                continue;
            }
            if event.phase() == "before" {
                let record_live = self
                    .pending
                    .iter()
                    .find(|pending| pending.invocation == invocation)
                    .is_some_and(|pending| (self.live)(&pending.identity));
                if !record_live {
                    break;
                }
                if let Some(record) = self
                    .pending
                    .iter_mut()
                    .find(|pending| pending.invocation == invocation)
                {
                    record.listeners.push(listener);
                }
            }
            self.listening = Some((listener, invocation));
            let slot = self.listeners[listener as usize].clone().expect("occupied");
            let delivered = match event {
                ApplicationEvent::After {
                    application,
                    outcome: ApplicationOutcome::Completed,
                } if !(self.live)(&application.identity) => ApplicationEvent::After {
                    application: application.clone(),
                    outcome: ApplicationOutcome::ActorRemoved,
                },
                other => other.clone(),
            };
            let call = {
                let mut context = ListenerContext {
                    live: self.live,
                    pending: &mut self.pending,
                    current: self.current,
                    listening: self.listening,
                    subscribed: &self.subscribed,
                };
                slot(&mut context, &delivered)
            };
            match call {
                Ok(()) => {}
                Err(error) => {
                    self.listening = None;
                    if event.phase() == "before" {
                        self.current = previous;
                        return Err(ApplicationError::Message(error));
                    }
                    errors.push(error);
                }
            }
        }
        self.listening = None;
        self.current = previous;
        match errors.len() {
            0 => Ok(()),
            1 => Err(ApplicationError::Message(errors.pop().expect("counted"))),
            _ => Err(ApplicationError::Aggregate {
                message: "Client input completion callbacks failed".to_string(),
                errors,
            }),
        }
    }

    pub fn checkpoint(&self) -> Result<u64, String> {
        if !self.pending.is_empty() {
            return Err("Cannot save during client input application".to_string());
        }
        Ok(self.ordinal)
    }

    pub fn restore(&mut self, ordinal: u64) -> Result<(), String> {
        if !self.pending.is_empty() {
            return Err("Invalid client application continuation".to_string());
        }
        self.ordinal = ordinal;
        Ok(())
    }

    pub fn close(&mut self) {
        for slot in &mut self.listeners {
            *slot = None;
        }
        self.pending.clear();
        self.current = None;
    }
}

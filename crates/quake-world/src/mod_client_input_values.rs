// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod client application values.
//! Port of `src/world/session/mod-clients.ts` +
//! `src/world/session/mod-client-input-values.ts`.

use quake_contracts::gameplay::ArsenalIntent;
use quake_contracts::identity::{ActorId, ClientId, ProviderId};
use quake_contracts::math::Vec3;
use quake_contracts::mod_callbacks::{ModCallbackInput, ModRuntimeValue};
use quake_contracts::mod_client_outputs::ModClientOutputChannel;
use quake_contracts::protocol::UserCommand;
use quake_contracts::session::ModClientCommand;
use quake_contracts::time::FrameContext;

use crate::mod_client_command::mod_client_move_scale;
use crate::mod_client_outputs::ModClientOutputLease;

#[derive(Clone, Debug)]
pub struct ModClientIdentity {
    pub client: ClientId,
    pub actor: ActorId,
}

/// Client lifecycle kind for `ModClientEvent` in `src/world/session/mod-clients.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModClientEventKind {
    Admitted,
    Userinfo,
    Disconnecting,
}

/// `ModClientEvent` in `src/world/session/mod-clients.ts`.
#[derive(Clone, Debug)]
pub struct ModClientEvent {
    pub kind: ModClientEventKind,
    pub identity: ModClientIdentity,
}

pub use quake_contracts::mod_callbacks::ModClientScope;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModClientAngleSpace {
    Absolute,
    SourceRelative,
}

#[derive(Clone, Debug)]
pub struct ModClientApplication {
    pub identity: ModClientIdentity,
    pub invocation: u64,
    pub parent_invocation: Option<u64>,
    pub scope: ModClientScope,
    pub command: UserCommand,
    pub angle_space: ModClientAngleSpace,
    pub absolute_aim: Vec3,
    pub frame: FrameContext,
    pub accepted: Option<ModClientCommand>,
    pub arsenal: Option<ArsenalIntent>,
    pub controls_impulse: Option<f64>,
}

/// Terminal outcome of one `ModClientApplication` publication in
/// `src/world/session/mod-clients.ts` (`"completed" | "actor-removed" | "failed"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModClientApplicationOutcome {
    Completed,
    ActorRemoved,
    Failed,
}

/// Ordered application publication in `src/world/session/mod-clients.ts`.
///
/// The TS `before` leg carries an `output` callback; in Rust that authority
/// is the journal's `ListenerContext::apply_output`, so this event stays a
/// data-only snapshot like
/// [`crate::mod_client_applications::ApplicationEvent`].
#[derive(Clone, Debug)]
pub enum ModClientApplicationEvent {
    Before {
        application: ModClientApplication,
    },
    After {
        application: ModClientApplication,
        outcome: ModClientApplicationOutcome,
    },
}

impl ModClientApplicationEvent {
    pub fn phase(&self) -> &'static str {
        match self {
            ModClientApplicationEvent::Before { .. } => "before",
            ModClientApplicationEvent::After { .. } => "after",
        }
    }
    pub fn application(&self) -> &ModClientApplication {
        match self {
            ModClientApplicationEvent::Before { application } => application,
            ModClientApplicationEvent::After { application, .. } => application,
        }
    }
    pub fn outcome(&self) -> Option<ModClientApplicationOutcome> {
        match self {
            ModClientApplicationEvent::Before { .. } => None,
            ModClientApplicationEvent::After { outcome, .. } => Some(*outcome),
        }
    }
}

/// Current authoritative view and stance for one client in
/// `src/world/session/mod-clients.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModClientPlayerView {
    pub view_offset: Vec3,
    pub crouched: bool,
}

/// `ModClientServices` in `src/world/session/mod-clients.ts`.
///
/// Optional TS members (`claimOutputs`, `grounded`, `playerView`) map to
/// defaulted trait methods: claiming fails closed and stance probes report
/// absence with `None`.
pub trait ModClientServices {
    fn maximum(&self) -> usize;
    fn claim_outputs(
        &mut self,
        owner: &ProviderId,
        channels: &[ModClientOutputChannel],
    ) -> Result<Box<dyn ModClientOutputLease>, String> {
        let _ = (owner, channels);
        Err("Client output claim is unavailable".to_string())
    }
    fn clients(&self) -> Vec<ModClientIdentity>;
    fn for_actor(&self, actor: &ActorId) -> Option<ClientId>;
    fn actor(&self, client: &ClientId) -> Option<ActorId>;
    fn userinfo(&self, client: &ClientId) -> String;
    fn set_userinfo(&mut self, client: &ClientId, value: &str);
    fn command(&self, client: &ClientId) -> Option<ModClientCommand>;
    fn grounded(&self, _client: &ClientId) -> Option<bool> {
        None
    }
    fn player_view(&self, _client: &ClientId) -> Option<ModClientPlayerView> {
        None
    }
    fn drop(&mut self, client: &ClientId, reason: &str, content: &str);
    fn subscribe(
        &mut self,
        listener: Box<dyn FnMut(ModClientEvent) + 'static>,
    ) -> Box<dyn FnMut() + 'static>;
    fn subscribe_application(
        &mut self,
        listener: Box<dyn FnMut(ModClientApplicationEvent) + 'static>,
    ) -> Box<dyn FnMut() + 'static>;
}

/// The effective source command may be retained or subdivided without a new packet.
pub fn mod_client_input_values(
    application: &ModClientApplication,
) -> Vec<(ModCallbackInput, ModRuntimeValue)> {
    let command = &application.command;
    let jump = match command {
        UserCommand::Q1Netquake(cmd) => (cmd.buttons as i32 & 2) != 0,
        UserCommand::Q1Quakeworld(cmd) => (cmd.buttons as i32 & 2) != 0,
        UserCommand::Q2Rerelease(cmd) => (cmd.buttons as i32 & 8) != 0,
        _ => {
            let up_move = match command {
                UserCommand::Q2Classic(cmd) => cmd.up_move,
                UserCommand::Q3(cmd) => cmd.up_move,
                _ => 0.0,
            };
            up_move >= 10.0
        }
    };
    let impulse = application
        .controls_impulse
        .or_else(|| {
            application
                .arsenal
                .as_ref()
                .and_then(|arsenal| arsenal.impulse)
        })
        .unwrap_or_else(|| match command {
            UserCommand::Q3(_) | UserCommand::Q2Rerelease(_) => application
                .accepted
                .as_ref()
                .and_then(|accepted| accepted.input.arsenal.as_ref())
                .and_then(|arsenal| arsenal.impulse)
                .unwrap_or(0.0),
            UserCommand::Q1Netquake(cmd) => cmd.impulse,
            UserCommand::Q1Quakeworld(cmd) => cmd.impulse,
            UserCommand::Q2Classic(cmd) => cmd.impulse,
        });
    let time = application.frame.time.to_seconds();
    let elapsed = application.frame.elapsed.to_seconds();
    let side_move = match command {
        UserCommand::Q3(cmd) => cmd.right_move,
        UserCommand::Q1Netquake(cmd) => cmd.side_move,
        UserCommand::Q1Quakeworld(cmd) => cmd.side_move,
        UserCommand::Q2Classic(cmd) => cmd.side_move,
        UserCommand::Q2Rerelease(cmd) => cmd.side_move,
    };
    let (forward_move, up_move) = match command {
        UserCommand::Q1Netquake(cmd) => (cmd.forward_move, cmd.up_move),
        UserCommand::Q1Quakeworld(cmd) => (cmd.forward_move, cmd.up_move),
        UserCommand::Q2Classic(cmd) => (cmd.forward_move, cmd.up_move),
        UserCommand::Q2Rerelease(cmd) => (cmd.forward_move, 0.0),
        UserCommand::Q3(cmd) => (cmd.forward_move, cmd.up_move),
    };
    let up_move_value = match command {
        UserCommand::Q2Rerelease(cmd) => {
            if (cmd.buttons as i32 & 8) != 0 {
                1.0
            } else if (cmd.buttons as i32 & 16) != 0 {
                -1.0
            } else {
                0.0
            }
        }
        _ => up_move / mod_client_move_scale(command),
    };
    let buttons = match command {
        UserCommand::Q1Netquake(cmd) => cmd.buttons,
        UserCommand::Q1Quakeworld(cmd) => cmd.buttons,
        UserCommand::Q2Classic(cmd) => cmd.buttons,
        UserCommand::Q2Rerelease(cmd) => cmd.buttons,
        UserCommand::Q3(cmd) => cmd.buttons,
    };
    let scale = mod_client_move_scale(command);
    vec![
        (
            ModCallbackInput::SelfActor,
            ModRuntimeValue::Actor(Some(application.identity.actor.clone())),
        ),
        (ModCallbackInput::Time, ModRuntimeValue::Float(time)),
        (ModCallbackInput::Elapsed, ModRuntimeValue::Float(elapsed)),
        (
            ModCallbackInput::ViewAngles,
            ModRuntimeValue::Vector(application.absolute_aim),
        ),
        (
            ModCallbackInput::Attack,
            ModRuntimeValue::Float((buttons as i32 & 1) as f64),
        ),
        (
            ModCallbackInput::Jump,
            ModRuntimeValue::Float(if jump { 1.0 } else { 0.0 }),
        ),
        (ModCallbackInput::Impulse, ModRuntimeValue::Float(impulse)),
        (
            ModCallbackInput::ForwardMove,
            ModRuntimeValue::Float(forward_move / scale),
        ),
        (
            ModCallbackInput::SideMove,
            ModRuntimeValue::Float(side_move / scale),
        ),
        (
            ModCallbackInput::UpMove,
            ModRuntimeValue::Float(up_move_value),
        ),
    ]
}

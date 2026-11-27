// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld message presentation.
//! Port of `src/compat/qc/quakeworld-presentation.ts`
//! (`presentQuakeWorldMessage`): decoded QW services enter common
//! presentation without reinterpreting wire opcodes. The actual
//! local-message state and multicast routing stay host-side; this
//! is the per-message dispatch over the host seam.

use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3;

/// QuakeWorld message kind (`QuakeWorldMessage["kind"]`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MessageKind(pub &'static str);

pub const PRINT: MessageKind = MessageKind("print");
pub const KICK: MessageKind = MessageKind("kick");
pub const TEMPORARY_ENTITY: MessageKind = MessageKind("temporary-entity");
pub const INTERMISSION: MessageKind = MessageKind("intermission");
pub const CD_TRACK: MessageKind = MessageKind("cd-track");
pub const SOUND: MessageKind = MessageKind("sound");
pub const STOP_SOUND: MessageKind = MessageKind("stop-sound");
pub const MUZZLE_FLASH: MessageKind = MessageKind("muzzle-flash");
pub const SET_VIEW: MessageKind = MessageKind("set-view");

/// Host seam for QW presentation (`QuakeCLocalMessageHost` +
/// muzzle/emit/message/angles subset).
pub struct QwPresentationHost {
    /// `message(event, target)`: print-style delivery.
    pub message: Box<dyn Fn(&str, Option<&ActorId>)>,
    /// `receive(messages, target)`: local message state.
    pub receive: Box<dyn Fn(&[MessageKind], Option<&ActorId>)>,
    /// `receive` with a view actor (`set-view` leg).
    pub receive_view: Box<dyn Fn(&[MessageKind], Option<&ActorId>, &ActorId)>,
    /// `present` local messages after receive.
    pub present: Box<dyn Fn(&[MessageKind], Option<&ActorId>)>,
    /// `emit` broadcast effects.
    pub emit: Box<dyn Fn(&str, Option<&ActorId>)>,
    /// `muzzle(actor)`: muzzle origin/angles for `muzzle-flash`.
    pub muzzle: Box<dyn Fn(&ActorId) -> Option<(Vec3, Vec3)>>,
    /// `recipients`: broadcast recipient list.
    pub recipients: Vec<ActorId>,
    /// `map`: current map name for intermission.
    pub map: String,
    /// `seconds`: server time in seconds.
    pub seconds: f64,
    /// `actor` slot resolution is call-site owned; `sound_actor`
    /// carries the written owner for sound legs.
    pub sound_actor: Option<ActorId>,
}

/// Presentation outcome (`presentQuakeWorldMessage` return legs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QwPresentation {
    /// Print-style delivery.
    Message,
    /// Dropped (`kick`: view punch clamps to zero).
    Ignored,
    /// Effect emit.
    Effect,
    /// Receive + present.
    ReceivePresent,
    /// Intermission emit + receive.
    Intermission,
    /// Muzzle effect emit.
    Muzzle,
    /// View receive.
    ViewState,
}

/// `presentQuakeWorldMessage` dispatch. `target` is null for
/// broadcast deliveries; `message_actor` is the written owner.
pub fn present_quakeworld_message(
    kind: &MessageKind,
    target: Option<&ActorId>,
    message_actor: Option<&ActorId>,
    host: &QwPresentationHost,
) -> Result<QwPresentation, String> {
    match kind.0 {
        "print" => {
            (host.message)("print", target);
            Ok(QwPresentation::Message)
        }
        // QW cl_parse.c sets -2/-4; view.c subtracts and clamps to
        // zero before V_CalcRefdef: no downstream effect.
        "kick" => Ok(QwPresentation::Ignored),
        "temporary-entity" => {
            (host.emit)("temporary-entity", message_actor);
            Ok(QwPresentation::Effect)
        }
        "intermission" => {
            if let Some(actor) = target {
                (host.emit)("intermission", Some(actor));
            } else {
                for actor in &host.recipients {
                    (host.emit)("intermission", Some(actor));
                }
            }
            (host.receive)(&[INTERMISSION], target);
            Ok(QwPresentation::Intermission)
        }
        "cd-track" => {
            (host.receive)(&[CD_TRACK], target);
            (host.present)(&[CD_TRACK], target);
            Ok(QwPresentation::ReceivePresent)
        }
        "sound" | "stop-sound" => {
            let Some(actor) = message_actor.or(host.sound_actor.as_ref()) else {
                return Err(format!("QW {} had no owned actor when written", kind.0));
            };
            let _ = actor;
            (host.present)(std::slice::from_ref(kind), target);
            Ok(QwPresentation::ReceivePresent)
        }
        "muzzle-flash" => {
            let Some(actor) = message_actor else {
                return Err("QW muzzle flash had no owned actor when written".to_string());
            };
            if (host.muzzle)(actor).is_some() {
                (host.emit)("muzzleflash", message_actor);
            }
            Ok(QwPresentation::Muzzle)
        }
        "set-view" => {
            let Some(actor) = message_actor else {
                return Err("QW set-view had no owned actor when written".to_string());
            };
            (host.receive_view)(&[SET_VIEW], target, actor);
            Ok(QwPresentation::ViewState)
        }
        "nop" | "stat" | "stufftext" | "center-print" | "finale" | "set-angle" | "light-style"
        | "static" | "static-sound" | "damage" | "pause" | "killed-monster" | "found-secret"
        | "sell-screen" => {
            (host.receive)(std::slice::from_ref(kind), target);
            (host.present)(std::slice::from_ref(kind), target);
            Ok(QwPresentation::ReceivePresent)
        }
        other => Err(format!(
            "QW component service {other} requires a destination owner binding"
        )),
    }
}

/// Whether a kind is a known QW service. Unknown kinds fault in
/// `present_quakeworld_message` like the TS `default` leg.
pub fn is_known_kind(kind: &MessageKind) -> bool {
    matches!(
        kind.0,
        "print"
            | "kick"
            | "temporary-entity"
            | "intermission"
            | "cd-track"
            | "sound"
            | "stop-sound"
            | "muzzle-flash"
            | "set-view"
            | "nop"
            | "stat"
            | "stufftext"
            | "center-print"
            | "finale"
            | "set-angle"
            | "light-style"
            | "static"
            | "static-sound"
            | "damage"
            | "pause"
            | "killed-monster"
            | "found-secret"
            | "sell-screen"
    )
}

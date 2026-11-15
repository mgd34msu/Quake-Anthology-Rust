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
            (host.present)(&[kind.clone()], target);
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
        "nop" | "stat" | "stufftext" | "center-print" | "finale" | "set-angle" | "light-style" | "static" | "static-sound"
        | "damage" | "pause" | "killed-monster" | "found-secret" | "sell-screen" => {
            (host.receive)(&[kind.clone()], target);
            (host.present)(&[kind.clone()], target);
            Ok(QwPresentation::ReceivePresent)
        }
        other => Err(format!("QW component service {other} requires a destination owner binding")),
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

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use std::cell::RefCell;
    use std::rc::Rc;

    struct Log {
        messages: RefCell<Vec<String>>,
        received: RefCell<Vec<String>>,
        presented: RefCell<Vec<String>>,
        emitted: RefCell<Vec<String>>,
    }

    fn host() -> (QwPresentationHost, Rc<Log>) {
        let log = Rc::new(Log {
            messages: RefCell::new(Vec::new()),
            received: RefCell::new(Vec::new()),
            presented: RefCell::new(Vec::new()),
            emitted: RefCell::new(Vec::new()),
        });
        let messages = log.clone();
        let received = log.clone();
        let presented = log.clone();
        let emitted = log.clone();
        (
            QwPresentationHost {
                message: Box::new(move |kind, _| messages.messages.borrow_mut().push(kind.to_string())),
                receive: Box::new(move |kinds, _| received.received.borrow_mut().extend(kinds.iter().map(|item| item.0.to_string()))),
                receive_view: Box::new(|_, _, _| {}),
                present: Box::new(move |kinds, _| presented.presented.borrow_mut().extend(kinds.iter().map(|item| item.0.to_string()))),
                emit: Box::new(move |kind, _| emitted.emitted.borrow_mut().push(kind.to_string())),
                muzzle: Box::new(|_| Some((Vec3 { x: 0.0, y: 0.0, z: 0.0 }, Vec3 { x: 1.0, y: 0.0, z: 0.0 }))),
                recipients: Vec::new(),
                map: "start".to_string(),
                seconds: 1.0,
                sound_actor: None,
            },
            log,
        )
    }

    #[test]
    fn print_routes_to_message() {
        let (host, log) = host();
        assert_eq!(present_quakeworld_message(&PRINT, None, None, &host).unwrap(), QwPresentation::Message);
        assert_eq!(log.messages.borrow().as_slice(), ["print"]);
    }

    #[test]
    fn kick_ignored() {
        let (host, log) = host();
        assert_eq!(present_quakeworld_message(&KICK, None, None, &host).unwrap(), QwPresentation::Ignored);
        assert!(log.received.borrow().is_empty());
    }

    #[test]
    fn local_kinds_receive_and_present() {
        let (host, log) = host();
        let stat = MessageKind("stat");
        assert_eq!(present_quakeworld_message(&stat, None, None, &host).unwrap(), QwPresentation::ReceivePresent);
        assert_eq!(log.received.borrow().as_slice(), ["stat"]);
        assert_eq!(log.presented.borrow().as_slice(), ["stat"]);
    }

    #[test]
    fn unknown_kind_faults() {
        let (host, _) = host();
        assert!(present_quakeworld_message(&MessageKind("packet-entities"), None, None, &host).is_err());
    }

    #[test]
    fn sound_requires_owner() {
        let (host, _) = host();
        assert!(present_quakeworld_message(&SOUND, None, None, &host).is_err());
        let owner = create_identity_owner("qw");
        let actor = owner.actor(1, 0);
        assert_eq!(present_quakeworld_message(&SOUND, None, Some(&actor), &host).unwrap(), QwPresentation::ReceivePresent);
    }

    #[test]
    fn muzzle_requires_owner() {
        let (host, _) = host();
        assert!(present_quakeworld_message(&MUZZLE_FLASH, None, None, &host).is_err());
        let owner = create_identity_owner("qw");
        let actor = owner.actor(1, 0);
        assert_eq!(present_quakeworld_message(&MUZZLE_FLASH, None, Some(&actor), &host).unwrap(), QwPresentation::Muzzle);
    }

    #[test]
    fn known_kinds() {
        assert!(is_known_kind(&PRINT));
        assert!(is_known_kind(&MessageKind("sell-screen")));
        assert!(!is_known_kind(&MessageKind("bogus")));
    }
}

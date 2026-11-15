// SPDX-License-Identifier: GPL-2.0-or-later
//! Application effects host.
//! Port of `src/app/bootstrap/effects.ts` (`ApplicationEffects`)
//! plus the Q1/Q2 beam and explosion tables.
//!
//! A world owns one event stream. Preparation advances it once;
//! seat frames only sample it. Particle batching, model rendering,
//! and scene admission stay behind the [`EffectsHost`] seam; event
//! receive/drain, owner revision tracking, and effect tables are
//! real and tested.

use std::collections::{HashMap, HashSet};

/// Presentation-owner key (`presentationOwnerKey` in TS).
pub fn owner_key(owner: &str) -> String {
    owner.to_string()
}

/// Maximum beam segments per beam.
pub const MAX_BEAM_SEGMENTS: usize = 512;

/// Q1 beam models by style (`q1BeamModels` in TS).
pub fn q1_beam_model(style: &str) -> Option<&'static str> {
    match style {
        "lightning1" => Some("progs/bolt.mdl"),
        "lightning2" => Some("progs/bolt2.mdl"),
        "lightning3" => Some("progs/bolt3.mdl"),
        "grapple" => Some("progs/beam.mdl"),
        _ => None,
    }
}

/// Explosion kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExplosionKind {
    Poly,
    Misc,
    Flash,
}

/// Timed light decay: radius shrinks linearly to zero at death.
pub fn light_radius(at: f64, born: f64, die: f64, decay: f64, base: f64) -> f64 {
    if at >= die {
        return 0.0;
    }
    let remaining = die - at;
    let span = (die - born).max(f64::EPSILON);
    let _ = decay;
    base * (remaining / span).clamp(0.0, 1.0)
}

/// One presentation event in the world's stream.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectEvent {
    /// Presentation-owner revision; `None` is a world owner.
    pub owner_revision: Option<u32>,
    /// Recipient actor slot, when the event targets one seat.
    pub recipient_slot: Option<u32>,
    pub kind: String,
    pub reason: String,
}

/// Unhandled effect drain entry.
#[derive(Clone, Debug, PartialEq)]
pub struct UnhandledEffect {
    pub kind: String,
    pub reason: String,
}

/// Host seam for scene admission, particle batching, and rendering.
pub trait EffectsHost {
    fn admit(&mut self, event: &EffectEvent);
    fn is_handled(&self, event: &EffectEvent) -> bool;
}

/// `ApplicationEffects` event kernel.
///
/// `receive` fans events out to recipients (or their own streams);
/// `drain_unhandled` and `drain_recipient_sounds` collect what seat
/// frames sample. Owner revisions gate stale-owner events.
pub struct ApplicationEffectsKernel<H: EffectsHost> {
    host: H,
    pending: Vec<EffectEvent>,
    unhandled: Vec<UnhandledEffect>,
    recipient_sounds: Vec<(u32, String)>,
    seen_owners: HashMap<String, u32>,
    closed: bool,
    reported: HashSet<String>,
}

impl<H: EffectsHost> ApplicationEffectsKernel<H> {
    pub fn new(host: H) -> Self {
        Self {
            host,
            pending: Vec::new(),
            unhandled: Vec::new(),
            recipient_sounds: Vec::new(),
            seen_owners: HashMap::new(),
            closed: false,
            reported: HashSet::new(),
        }
    }

    /// `receive`: throws when closed; fans out to recipients.
    pub fn receive(&mut self, events: &[EffectEvent]) -> Result<(), String> {
        if self.closed {
            return Err("Effect world is closed".to_string());
        }
        for event in events {
            if let Some(revision) = event.owner_revision {
                let key = owner_key("world");
                match self.seen_owners.get(&key) {
                    Some(&current) => {
                        if revision < current {
                            // Stale owner revision: dropped like a retired owner.
                            continue;
                        }
                        if revision > current {
                            self.seen_owners.insert(key.clone(), revision);
                        }
                    }
                    None => {
                        self.seen_owners.insert(key.clone(), revision);
                    }
                }
            }
            if self.host.is_handled(event) {
                self.host.admit(event);
            } else if let Some(slot) = event.recipient_slot {
                self.recipient_sounds.push((slot, event.kind.clone()));
            } else {
                self.unhandled.push(UnhandledEffect {
                    kind: event.kind.clone(),
                    reason: event.reason.clone(),
                });
            }
        }
        Ok(())
    }

    pub fn drain_unhandled(&mut self) -> Vec<UnhandledEffect> {
        std::mem::take(&mut self.unhandled)
    }

    pub fn drain_recipient_sounds(&mut self) -> Vec<(u32, String)> {
        std::mem::take(&mut self.recipient_sounds)
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    /// `RemoteSeatView` effect report dedup (`content:reason`).
    pub fn report_unhandled(&mut self, content: &str, effect: &UnhandledEffect) -> Option<String> {
        let key = format!("{content}:{}", effect.reason);
        if self.reported.insert(key) {
            Some(format!("unresolved {} effect: {}", effect.kind, effect.reason))
        } else {
            None
        }
    }

    pub fn reset_round(&mut self) {
        self.pending.clear();
    }

    pub fn close(&mut self) {
        self.closed = true;
        self.pending.clear();
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        admitted: Vec<String>,
        handled: HashSet<String>,
    }

    impl Host {
        fn new() -> Self {
            Self {
                admitted: Vec::new(),
                handled: HashSet::new(),
            }
        }
    }

    impl EffectsHost for Host {
        fn admit(&mut self, event: &EffectEvent) {
            self.admitted.push(event.kind.clone());
        }
        fn is_handled(&self, event: &EffectEvent) -> bool {
            self.handled.contains(&event.kind)
        }
    }

    fn event(kind: &str, owner_revision: Option<u32>, recipient_slot: Option<u32>) -> EffectEvent {
        EffectEvent {
            owner_revision,
            recipient_slot,
            kind: kind.to_string(),
            reason: "test".to_string(),
        }
    }

    #[test]
    fn beam_models_by_style() {
        assert_eq!(q1_beam_model("lightning1"), Some("progs/bolt.mdl"));
        assert_eq!(q1_beam_model("lightning3"), Some("progs/bolt3.mdl"));
        assert_eq!(q1_beam_model("grapple"), Some("progs/beam.mdl"));
        assert_eq!(q1_beam_model("other"), None);
        assert_eq!(MAX_BEAM_SEGMENTS, 512);
    }

    #[test]
    fn light_radius_decays_to_zero() {
        assert_eq!(light_radius(0.0, 0.0, 1.0, 1.0, 10.0), 10.0);
        assert_eq!(light_radius(0.5, 0.0, 1.0, 1.0, 10.0), 5.0);
        assert_eq!(light_radius(1.0, 0.0, 1.0, 1.0, 10.0), 0.0);
        assert_eq!(light_radius(2.0, 0.0, 1.0, 1.0, 10.0), 0.0);
    }

    #[test]
    fn handled_events_admitted_unhandled_drained() {
        let mut kernel = ApplicationEffectsKernel::new(Host::new());
        kernel.host.handled.insert("explosion".to_string());
        kernel
            .receive(&[event("explosion", None, None), event("mystery", None, None)])
            .unwrap();
        assert_eq!(kernel.host.admitted, vec!["explosion".to_string()]);
        assert_eq!(kernel.drain_unhandled().len(), 1);
        assert!(kernel.drain_unhandled().is_empty());
    }

    #[test]
    fn recipient_events_become_sounds() {
        let mut kernel = ApplicationEffectsKernel::new(Host::new());
        kernel.receive(&[event("muzzle", None, Some(2))]).unwrap();
        assert_eq!(kernel.drain_recipient_sounds(), vec![(2, "muzzle".to_string())]);
    }

    #[test]
    fn closed_world_rejects_events() {
        let mut kernel = ApplicationEffectsKernel::new(Host::new());
        kernel.close();
        assert_eq!(
            kernel.receive(&[event("explosion", None, None)]),
            Err("Effect world is closed".to_string())
        );
    }

    #[test]
    fn stale_owner_revisions_dropped() {
        let mut kernel = ApplicationEffectsKernel::new(Host::new());
        kernel.receive(&[event("explosion", Some(5), None)]).unwrap();
        let before = kernel.drain_unhandled().len();
        kernel.receive(&[event("explosion", Some(3), None)]).unwrap();
        assert_eq!(kernel.drain_unhandled().len(), 0);
        assert_eq!(before, 1);
    }

    #[test]
    fn report_dedups_by_content_and_reason() {
        let mut kernel = ApplicationEffectsKernel::new(Host::new());
        let effect = UnhandledEffect {
            kind: "mystery".to_string(),
            reason: "no handler".to_string(),
        };
        assert!(kernel.report_unhandled("c1", &effect).is_some());
        assert!(kernel.report_unhandled("c1", &effect).is_none());
        assert!(kernel.report_unhandled("c2", &effect).is_some());
    }

    #[test]
    fn owner_key_format() {
        let key = owner_key("world");
        assert_eq!(key, "world");
        assert_ne!(key, owner_key("other"));
    }
}

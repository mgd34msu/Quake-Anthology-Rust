// SPDX-License-Identifier: GPL-2.0-or-later
//! Remote component and seat view host.
//! Port of `src/app/bootstrap/remote-components.ts`
//! (`RemoteComponentView`), `src/app/bootstrap/remote-seat-view.ts`
//! (`RemoteSeatView`), and the wiring kernels of
//! `src/app/bootstrap/q3-client.ts` (`ApplicationQ3Client` client-state
//! and command routing).
//!
//! A remote seat uses the same cgame collection and retained media as
//! a local seat. The remote presentation, UI construction, and QVM
//! guest stay behind the [`RemoteHost`] seam; command queueing,
//! media-event filtering, phase mapping, and error aggregation are
//! real and tested.

/// Q3 client phase (`clientState` in `RemoteSeatView::prepare`):
/// active 8, loading 6, otherwise 5.
pub fn q3_client_phase(network_phase: &str) -> u32 {
    match network_phase {
        "active" => 8,
        "loading" => 6,
        _ => 5,
    }
}

/// Q3 view-angle decode: signed short scaled to degrees.
pub fn q3_view_angle(quantized: i16) -> f64 {
    (quantized as f64) * (360.0 / 65536.0)
}

/// Q3 remote seat without its guest owners is an error.
pub fn q3_guest_required(has_guest: bool) -> Result<(), String> {
    if has_guest {
        Ok(())
    } else {
        Err("Q3 remote seat requires its admitted guest owners".to_string())
    }
}

/// Remote component media host seam.
pub trait RemoteHost {
    /// Drain queued commands through the mod presentations.
    fn dispatch(&mut self, commands: &[String]);
    /// Prepare presentation audio; `music` keeps every event.
    fn prepare_audio(&mut self, events: &[String], music: bool);
    /// Prepare presentation shaders.
    fn prepare_shaders(&mut self);
}

/// Event is a presentation-owner event (kept when `music` is false).
pub fn is_owner_event(kind: &str) -> bool {
    kind == "presentation-owner"
}

/// `RemoteComponentView` command queue and media preparation.
///
/// Commands queue while inputs arrive; `prepare_media` drains them
/// first, then prepares audio (music keeps all events, otherwise
/// only presentation-owner events survive) and shaders.
pub struct RemoteComponentViewKernel<H: RemoteHost> {
    host: H,
    queued: Vec<String>,
    closed: bool,
    /// `clients.pendingCommands` stand-in.
    mod_pending: bool,
}

impl<H: RemoteHost> RemoteComponentViewKernel<H> {
    pub fn new(host: H) -> Self {
        Self {
            host,
            queued: Vec::new(),
            closed: false,
            mod_pending: false,
        }
    }

    pub fn queue_command(&mut self, command: String) -> Result<(), String> {
        if self.closed {
            return Err("Remote component view is retired".to_string());
        }
        self.queued.push(command);
        Ok(())
    }

    pub fn pending_commands(&self) -> bool {
        !self.queued.is_empty() || self.mod_pending
    }

    pub fn prepare_media(&mut self, events: &[String], music: bool) -> Result<(), String> {
        if self.closed {
            return Err("Remote component view is retired".to_string());
        }
        let commands = std::mem::take(&mut self.queued);
        self.host.dispatch(&commands);
        let filtered: Vec<String> = if music {
            events.to_vec()
        } else {
            events.iter().filter(|kind| is_owner_event(kind)).cloned().collect()
        };
        self.host.prepare_audio(&filtered, music);
        self.host.prepare_shaders();
        Ok(())
    }

    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.queued.clear();
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }
}

/// `RemoteSeatView` preparation failure aggregation.
pub fn aggregate_failures(mut errors: Vec<String>, context: &str) -> Result<(), String> {
    if errors.is_empty() {
        Ok(())
    } else if errors.len() == 1 {
        Err(errors.remove(0))
    } else {
        Err(format!("{context}: {}", errors.join("; ")))
    }
}

/// `RemoteSeatView::close` seat detach: clear only when the seat
/// still presents this view.
pub fn should_clear_presentation(seat_view_is_this: bool) -> bool {
    seat_view_is_this
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        dispatched: Vec<Vec<String>>,
        audio: Vec<Vec<String>>,
        shaders: usize,
    }

    impl Host {
        fn new() -> Self {
            Self {
                dispatched: Vec::new(),
                audio: Vec::new(),
                shaders: 0,
            }
        }
    }

    impl RemoteHost for Host {
        fn dispatch(&mut self, commands: &[String]) {
            self.dispatched.push(commands.to_vec());
        }
        fn prepare_audio(&mut self, events: &[String], _music: bool) {
            self.audio.push(events.to_vec());
        }
        fn prepare_shaders(&mut self) {
            self.shaders += 1;
        }
    }

    #[test]
    fn q3_phase_mapping() {
        assert_eq!(q3_client_phase("active"), 8);
        assert_eq!(q3_client_phase("loading"), 6);
        assert_eq!(q3_client_phase("connecting"), 5);
        assert_eq!(q3_client_phase(""), 5);
    }

    #[test]
    fn q3_angle_decode() {
        assert_eq!(q3_view_angle(0), 0.0);
        assert_eq!(q3_view_angle(16384), 90.0);
        assert_eq!(q3_view_angle(-16384), -90.0);
        assert_eq!(q3_view_angle(32767), 32767.0 * 360.0 / 65536.0);
    }

    #[test]
    fn q3_guest_gate() {
        assert!(q3_guest_required(true).is_ok());
        assert_eq!(
            q3_guest_required(false),
            Err("Q3 remote seat requires its admitted guest owners".to_string())
        );
    }

    #[test]
    fn queued_commands_drain_first() {
        let mut view = RemoteComponentViewKernel::new(Host::new());
        view.queue_command("c1".to_string()).unwrap();
        assert!(view.pending_commands());
        view.prepare_media(&["presentation-owner".to_string()], true).unwrap();
        assert_eq!(view.host.dispatched, vec![vec!["c1".to_string()]]);
        assert!(!view.pending_commands());
    }

    #[test]
    fn non_music_media_keeps_owner_events_only() {
        let mut view = RemoteComponentViewKernel::new(Host::new());
        view.prepare_media(
            &["explosion".to_string(), "presentation-owner".to_string(), "muzzle".to_string()],
            false,
        )
        .unwrap();
        assert_eq!(view.host.audio, vec![vec!["presentation-owner".to_string()]]);
        assert_eq!(view.host.shaders, 1);
        // Music keeps every event.
        view.prepare_media(&["explosion".to_string()], true).unwrap();
        assert_eq!(view.host.audio.last().unwrap(), &vec!["explosion".to_string()]);
    }

    #[test]
    fn closed_view_rejects_work() {
        let mut view = RemoteComponentViewKernel::new(Host::new());
        view.close();
        assert!(view.is_closed());
        assert_eq!(
            view.queue_command("c".to_string()),
            Err("Remote component view is retired".to_string())
        );
        assert_eq!(
            view.prepare_media(&[], true),
            Err("Remote component view is retired".to_string())
        );
    }

    #[test]
    fn failure_aggregation() {
        assert!(aggregate_failures(Vec::new(), "ctx").is_ok());
        assert_eq!(
            aggregate_failures(vec!["boom".to_string()], "ctx"),
            Err("boom".to_string())
        );
        assert_eq!(
            aggregate_failures(vec!["a".to_string(), "b".to_string()], "ctx"),
            Err("ctx: a; b".to_string())
        );
    }

    #[test]
    fn seat_detach_only_for_own_view() {
        assert!(should_clear_presentation(true));
        assert!(!should_clear_presentation(false));
    }
}

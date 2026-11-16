// NEEDS-LIB-REGISTRATION: pub mod app_remote_application_live; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Remote application graphical legs.
//! Port of the graphical staging of
//! `src/app/bootstrap/remote-application.ts` (`RemoteApplication`:
//! `openSource` family/address/port derivation, seat and
//! content validation, renderer/transport/browser/configuration
//! staging order, `prepareVideoRestart` guest collection,
//! `finished`/`clientCommandsBlocked` gates, and the `run`
//! graphical loop) over the existing kernels in
//! [`crate::remote_application`] (state shell + unified session),
//! [`crate::bootstrap`] (video-restart decisions), and
//! [`crate::app_host_slice`] (`WindowHost`).
//!
//! Native clients, content mounts, and seat presentations stay
//! host-bound; this module owns the launch facts (family,
//! ports, validation, messages) and the headless graphical
//! loop over the window seam.

use crate::app_host_slice::WindowHost;
use crate::bootstrap::VideoRestartKind;

// ---------------------------------------------------------------------------
// Family / address / port derivation (`openSource` in
// `remote-application.ts`).
// ---------------------------------------------------------------------------

/// Remote game family (`family` in `openSource`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteFamily {
    Q1,
    Q2,
    Q3,
}

impl RemoteFamily {
    /// TS family string (`q1` / `q2` / `q3`).
    pub fn name(self) -> &'static str {
        match self {
            RemoteFamily::Q1 => "q1",
            RemoteFamily::Q2 => "q2",
            RemoteFamily::Q3 => "q3",
        }
    }

    /// Launch family string (`qw` / `q1` / `q3` / `q2`).
    pub fn launch_name(self, qw: bool) -> &'static str {
        if qw {
            "qw"
        } else {
            self.name()
        }
    }
}

/// Family resolution: `family` drives provider matching and
/// ports, `qw` drives the QuakeWorld content and address legs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FamilyResolution {
    pub family: RemoteFamily,
    pub qw: bool,
}

/// Derive the remote family (`openSource` `selected`/`qw`/`q1`/`q3`
/// legs): `selected` is the recorded/GTV resource kind
/// (`q1`/`qw`/`q2`/`q3`; GTV is `q2`, recorded playback keeps
/// its resource kind, unified reads the product family);
/// without it the network kind decides (`qw-client`,
/// `q1-client`, `q3-client`, else Q2). `qw` keeps the Q1
/// family with the QW flag.
pub fn resolve_family(network_kind: &str, selected: Option<&str>) -> FamilyResolution {
    match selected {
        Some("qw") => FamilyResolution { family: RemoteFamily::Q1, qw: true },
        Some("q1") => FamilyResolution { family: RemoteFamily::Q1, qw: false },
        Some("q3") => FamilyResolution { family: RemoteFamily::Q3, qw: false },
        Some("q2") => FamilyResolution { family: RemoteFamily::Q2, qw: false },
        Some(_) => FamilyResolution { family: RemoteFamily::Q2, qw: false },
        None => {
            let qw = network_kind == "qw-client";
            let q1 = network_kind == "q1-client" || qw;
            let q3 = network_kind == "q3-client";
            FamilyResolution {
                family: if q1 {
                    RemoteFamily::Q1
                } else if q3 {
                    RemoteFamily::Q3
                } else {
                    RemoteFamily::Q2
                },
                qw,
            }
        }
    }
}

/// Connect port (`resolveApplicationAddress` default in
/// `openSource`): unified 27960, qw 27500, q1 26000, q3 27960,
/// Q2 KEX 5069, else 27910.
pub fn remote_connect_port(
    resolution: &FamilyResolution,
    unified: bool,
    q2_kex: bool,
) -> u32 {
    if unified {
        27960
    } else if resolution.qw {
        27500
    } else if resolution.family == RemoteFamily::Q1 {
        26000
    } else if resolution.family == RemoteFamily::Q3 {
        27960
    } else if q2_kex {
        5069
    } else {
        27910
    }
}

/// `beforeFrame`/attach address gate (`resolveApplicationAddress`
/// host for remote: `::` on IPv6 listeners).
pub fn remote_bind_host(is_ipv6: bool) -> &'static str {
    if is_ipv6 { "::" } else { "0.0.0.0" }
}

/// Recorded playback needs the retained browser (`openSource`).
pub fn validate_recorded_launch(has_browser: bool) -> Result<(), String> {
    if !has_browser {
        return Err("Recorded playback requires the retained server browser".to_string());
    }
    Ok(())
}

/// Native address gate (`openSource`): a native connect needs a
/// selected family or a client network kind.
pub fn validate_native_address(
    selected_present: bool,
    q1: bool,
    q3: bool,
    network_kind: &str,
) -> Result<(), String> {
    if !selected_present && !q1 && !q3 && network_kind != "q2-client" {
        return Err("RemoteApplication requires a native connect address".to_string());
    }
    Ok(())
}

/// Q2 character gate (`openSource` native passes).
pub fn validate_q2_character(family: RemoteFamily, unified: bool, character_model: &str) -> Result<(), String> {
    if family != RemoteFamily::Q2 || unified {
        return Ok(());
    }
    if !["male", "female", "cyborg"].contains(&character_model) {
        return Err(
            "Remote Q2 character selection requires an installed male, female or cyborg player appearance"
                .to_string(),
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Seat and content validation (`openSource` gates plus the
// `GraphicalApplication` seat wiring in `bootstrap.rs`).
// ---------------------------------------------------------------------------

/// Graphical seat gate (`openSource` seats leg): dedicated
/// launches never open graphic seats; native passes need
/// 1-4 seats with matching movement and character providers.
pub fn validate_graphical_seats(
    dedicated: bool,
    seats: i64,
    movement: &str,
    character: &str,
    family: RemoteFamily,
    unified: bool,
) -> Result<(), String> {
    let valid = !dedicated
        && (1..=4).contains(&seats)
        && (unified || (movement == family.name() && character == family.name()));
    if valid {
        Ok(())
    } else {
        Err(format!(
            "Native {} remote play requires one to four graphical seats with matching movement and character providers",
            family.name()
        ))
    }
}

/// Content gate (`openSource` product leg): the catalog product
/// must match the native protocol (family match, rerelease
/// edition only for Q2, live Q1 locked to the Q1 content id
/// unless the QW remote content matches, Q3 to its remote
/// content).
pub fn validate_remote_content(
    product_family: &str,
    product_edition: &str,
    product_id: &str,
    expected_q1: &str,
    remote_qw_product: Option<&str>,
    remote_q3_product: Option<&str>,
    resolution: &FamilyResolution,
    unified: bool,
    recording: bool,
) -> Result<(), String> {
    if unified {
        return Ok(());
    }
    let family = resolution.family;
    let qw = resolution.qw;
    let q1 = family == RemoteFamily::Q1;
    let q3 = family == RemoteFamily::Q3;
    let q1_ok = product_id == expected_q1
        || (qw && remote_qw_product.is_some_and(|expected| expected == product_id));
    let valid = product_family == family.name()
        && !(product_edition == "rerelease" && family != RemoteFamily::Q2)
        && !(!recording && q1 && !q1_ok)
        && !(q3 && remote_q3_product != Some(product_id));
    if valid {
        Ok(())
    } else {
        Err("Remote application requires content matching the selected native protocol".to_string())
    }
}

/// Expected native product for the mode (`expectedProducts` ids
/// in `openSource` content legs).
pub fn expected_native_product(q1: bool, q3: bool) -> &'static str {
    if q1 {
        "q1-classic-id1"
    } else if q3 {
        "q3-baseq3"
    } else {
        "q2-classic-baseq2"
    }
}

// ---------------------------------------------------------------------------
// Launch kinds and the connecting message (`RemoteLaunch` +
// `openSource` `host.print` in `remote-application.ts`).
// ---------------------------------------------------------------------------

/// Remote launch kind (`RemoteLaunch` in `remote-application.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum RemoteLaunch {
    /// Live connection (transport + address resolved).
    Live {
        unified: bool,
        family: RemoteFamily,
        qw: bool,
    },
    /// Recorded playback.
    Recorded { path: String, kind: String, timedemo: bool },
    /// GTV spectating.
    Gtv { label: String },
}

/// `Missing remote address` gate (`openSource`).
pub fn validate_remote_address(recording: bool, address_present: bool) -> Result<(), String> {
    if !recording && !address_present {
        return Err("Missing remote address".to_string());
    }
    Ok(())
}

/// `Remote transport missing` gate (`openSource`).
pub fn validate_remote_transport(transport_present: bool) -> Result<(), String> {
    if !transport_present {
        return Err("Remote transport missing".to_string());
    }
    Ok(())
}

/// Connecting line (`host.print` at the end of `openSource`).
pub fn connect_message(launch: &RemoteLaunch, address_key: Option<&str>) -> String {
    match launch {
        RemoteLaunch::Live { qw, family, .. } => {
            let game = if *qw {
                "QuakeWorld"
            } else if *family == RemoteFamily::Q1 {
                "Quake"
            } else if *family == RemoteFamily::Q3 {
                "Quake III"
            } else {
                "Quake II"
            };
            format!("Connecting to {game} server {}.", address_key.unwrap_or(""))
        }
        RemoteLaunch::Recorded { path, .. } => format!("Playing {path}."),
        RemoteLaunch::Gtv { label } => format!("Watching GTV {label}."),
    }
}

// ---------------------------------------------------------------------------
// Video-restart leg (`ApplicationVideoRestart` in
// `video-restart.ts` over the `bootstrap.rs` kernels; the owned
// branch of `openSource` only).
// ---------------------------------------------------------------------------

/// One presentation with a QVM client (`prepareVideoRestart`
/// guest leg in `remote-application.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoGuest {
    pub presentation: u64,
    pub qvm: bool,
}

/// Collect video guests (`prepareVideoRestart` in TS): only
/// QVM-client presentations re-attach across a restart; a
/// guest-free session needs no restart.
pub fn video_guests(presentations: &[VideoGuest]) -> Vec<u64> {
    presentations
        .iter()
        .filter(|guest| guest.qvm)
        .map(|guest| guest.presentation)
        .collect()
}

/// Whether a video restart is needed (empty guest list = null).
pub fn video_restart_needed(presentations: &[VideoGuest]) -> bool {
    !video_guests(presentations).is_empty()
}

/// Video-restart owner state (`ApplicationVideoRestart` subset).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemoteVideoRestart {
    pending: bool,
    render_worker: bool,
}

impl RemoteVideoRestart {
    pub fn new(render_worker: bool) -> Self {
        RemoteVideoRestart { pending: false, render_worker }
    }

    pub fn is_pending(&self) -> bool {
        self.pending
    }

    pub fn render_worker(&self) -> bool {
        self.render_worker
    }

    /// Queue a restart (`ApplicationVideoRestart.request`).
    pub fn request(&mut self, kind: VideoRestartKind) {
        let _ = kind;
        self.pending = true;
    }

    /// Drain the restart (`ApplicationVideoRestart.drain`).
    pub fn drain(&mut self) -> bool {
        std::mem::take(&mut self.pending)
    }
}

/// `clientCommandsBlocked` (`capture?.pendingReadback || videoRestart?.pending`).
pub fn client_commands_blocked(pending_readback: bool, video_pending: bool) -> bool {
    pending_readback || video_pending
}

/// `finished` (`stopping || closed || frames >= frameLimit`).
pub fn remote_finished(stopping: bool, closed: bool, frame_limit: Option<u64>, frames: u64) -> bool {
    stopping || closed || frame_limit.is_some_and(|limit| frames >= limit)
}

// ---------------------------------------------------------------------------
// Graphical run loop (`run` in `remote-application.ts` over the
// `WindowHost` seam): open the window, step frames until quit or
// the frame limit, then close. The session step stays
// host-bound; this owns the loop facts.
// ---------------------------------------------------------------------------

/// Run the remote graphical shell to completion (headless bound:
/// frame limit when set, first tick when clear).
pub fn run_remote_graphical<H, F>(host: &mut H, frame_limit: Option<u64>, mut on_frame: F) -> Result<u64, String>
where
    H: WindowHost,
    F: FnMut(u64),
{
    let request = crate::app_host_slice::WindowRequest {
        title: "Quake Anthology".to_string(),
        width: 960,
        height: 600,
        backend: crate::app_host_slice::WindowBackend::Gl,
        hidden: false,
        fullscreen: false,
        display_index: -1,
        gamma: 1.0,
    };
    host.open(&request)?;
    let mut frames: u64 = 0;
    loop {
        if remote_finished(false, false, frame_limit, frames) {
            break;
        }
        let mut quit = false;
        for event in host.poll_events() {
            if event.kind == "quit" {
                quit = true;
            }
        }
        if quit {
            break;
        }
        on_frame(frames);
        host.present()?;
        frames += 1;
        if frame_limit.is_none() {
            break;
        }
    }
    host.close();
    Ok(frames)
}

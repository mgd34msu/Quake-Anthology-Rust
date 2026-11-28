// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 guest network host core.
//! Port of `src/app/bootstrap/simulation/network-q2-guest-core.ts`
//! (`createQ2GuestHostCore` subset): audience, slot, command gates.

use quake_contracts::content::ResolvedResourceReference;
use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3;
use quake_contracts::session::{
    ActorCommand, ContentId, SimulationOutput, SimulationPresentationEvent, WorldTextInput,
};
use quake_network::session::WireSelection;
use quake_persistence::unified_frame_values::{PlayerUi, PlayerView, SimulationPresentation};

/// `Q2GuestAudience`.
#[derive(Clone, Debug, PartialEq)]
pub enum GuestAudience {
    Unicast { slot: usize },
    Multicast { origin: Vec3, scope: String },
}

/// Free slot below `max_clients`.
pub fn free_slot(occupied: &[usize], max_clients: usize) -> Option<usize> {
    let set: std::collections::HashSet<usize> = occupied.iter().copied().collect();
    (0..max_clients).find(|slot| !set.contains(slot))
}

/// Whether a guest message reaches this player.
pub fn audience_includes(
    player_slot: usize,
    audience: &GuestAudience,
    scoping: &dyn Fn(&Vec3, &str) -> bool,
) -> bool {
    match audience {
        GuestAudience::Unicast { slot } => *slot == player_slot,
        GuestAudience::Multicast { origin, scope } => {
            if scope == "all" {
                return true;
            }
            if scope != "phs" && scope != "pvs" {
                return false;
            }
            scoping(origin, scope)
        }
    }
}

/// Guest command gate: non-empty argv is required.
pub fn command_valid(argv_len: usize) -> bool {
    argv_len != 0
}

/// Guest disconnect gate: retired players reject.
pub fn disconnect_valid(retired: bool) -> Result<(), String> {
    if retired {
        Err("Q2 guest network player is retired".to_string())
    } else {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Guest callback boundary. Port of `q2GameCallback` / `Q2GameCallbackError`
// in `src/app/bootstrap/network/types.ts`: every guest host entry point
// funnels through this so a game-side fault surfaces as one wrapped
// error instead of raw text.

/// `Q2GameCallbackError` in `src/app/bootstrap/network/types.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2GameCallbackError {
    pub cause: String,
}

impl std::fmt::Display for Q2GameCallbackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Q2 game callback failed: {}", self.cause)
    }
}

impl std::error::Error for Q2GameCallbackError {}

/// `q2GameCallback` in `src/app/bootstrap/network/types.ts`.
pub fn q2_game_callback<T>(
    callback: impl FnOnce() -> Result<T, String>,
) -> Result<T, Q2GameCallbackError> {
    callback().map_err(|cause| Q2GameCallbackError { cause })
}

/// The full guest host core (`createQ2GuestHostCore`) lives in
/// `crate::q2_guest_host::Q2GuestHostCore`; this module keeps the
/// simulation-independent kernels plus the callback boundary both
/// native editions share.
pub use crate::q2_guest_host::{Q2ApplicationPlayer, Q2GuestHostCore, Q2GuestScene, Q2GuestWorld};

// ---------------------------------------------------------------------------
// Application network surface (`src/app/bootstrap/network/types.ts`).
// `Q2ApplicationPlayer` above is the canonical player row (already
// re-exported from `q2_guest_host` with the same `client` / `actor` /
// `source_entity` shape); `ApplicationNetworkPhase` reuses the live
// client phase whose six variants match the TS union exactly
// (`challenging` / `connecting` / `loading` / `active` / `closed` /
// `rejected`). Only the traits below are new to this module.

/// `ApplicationNetworkPhase` in `src/app/bootstrap/network/types.ts`.
pub use crate::app_q2client_live::Q2ClientLivePhase as ApplicationNetworkPhase;

/// `ApplicationNetworkPlayer` in `src/app/bootstrap/network/types.ts`
/// (`Q2ApplicationPlayer` is its alias there).
pub type ApplicationNetworkPlayer = Q2ApplicationPlayer;

/// `RemotePresentationAccess` in `src/app/bootstrap/network/types.ts`:
/// `Pick<SimulationPresentationAccess, ...>`. Input/render consumers
/// never acquire authority to step a remote server. Read methods mirror
/// the infallible surface of `crate::sim_index::SimulationPresentationAccess`;
/// `player_command` carries the `SharedSimulation` unknown-actor fault
/// as `Err`, matching the TS `requirePlayer` throw.
pub trait RemotePresentationAccess {
    fn world_text(&self) -> Vec<WorldTextInput>;
    fn player_ui(&self, actor: &ActorId) -> PlayerUi;
    fn character_views(&self) -> Vec<quake_content::q3_presentation::Q3CharacterView>;
    fn presentations(&self) -> Vec<SimulationPresentation>;
    fn register_resource(
        &mut self,
        content: &ContentId,
        path: &str,
        resource: &ResolvedResourceReference,
    ) -> Result<(), String>;
    fn player_view(&self, actor: &ActorId) -> PlayerView;
    fn player_command(
        &mut self,
        actor: &ActorId,
        name: &str,
        args: &[String],
    ) -> Result<(), String>;
}

/// `role` field of `ApplicationNetwork` in `types.ts`
/// (`"server" | "client"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplicationNetworkRole {
    Server,
    Client,
}

impl ApplicationNetworkRole {
    /// TS `role` string.
    pub fn name(self) -> &'static str {
        match self {
            ApplicationNetworkRole::Server => "server",
            ApplicationNetworkRole::Client => "client",
        }
    }
}

/// One `serverRecording` / `mvdRecording` / `recording` handle of
/// `ApplicationNetwork` in `types.ts` (`seed` / `attach` legs, backed
/// by `crate::net_transports::{DemoRecordingSeed, DemoRecordingSink}`).
pub trait ApplicationRecording {
    fn seed(&self) -> Result<crate::net_transports::DemoRecordingSeed, String>;
    fn attach(
        &mut self,
        sink: Box<dyn crate::net_transports::DemoRecordingSink + Send>,
    ) -> Result<(), String>;
}

/// `ApplicationNetwork` in `src/app/bootstrap/network/types.ts`. `poll`
/// runs before the application's only authoritative simulation step and
/// `submit` feeds a remote client without applying input to a second
/// server; `publish` runs after that step once source presentation
/// events are drained.
pub trait ApplicationNetwork {
    fn role(&self) -> ApplicationNetworkRole;
    fn phase(&self) -> ApplicationNetworkPhase;
    fn wire(&self) -> WireSelection;
    fn poll(&mut self, now_milliseconds: u64) -> Result<Vec<ActorCommand>, String>;
    fn submit(&mut self, commands: &[ActorCommand], now_milliseconds: u64) -> Result<(), String>;
    fn publish(
        &mut self,
        output: &SimulationOutput,
        events: &[SimulationPresentationEvent],
        now_milliseconds: u64,
    ) -> Result<(), String>;
    fn close(&mut self) -> Result<(), String>;

    /// Optional `heartbeat?` leg; absent networks are no-ops.
    fn heartbeat(&mut self, now_milliseconds: u64) -> Result<(), String> {
        let _ = now_milliseconds;
        Ok(())
    }

    /// Optional `serverRecording` handle.
    fn server_recording(&self) -> Option<&dyn ApplicationRecording> {
        None
    }

    /// Optional `mvdRecording` handle.
    fn mvd_recording(&self) -> Option<&dyn ApplicationRecording> {
        None
    }

    /// Optional `recording` handle.
    fn recording(&self) -> Option<&dyn ApplicationRecording> {
        None
    }
}

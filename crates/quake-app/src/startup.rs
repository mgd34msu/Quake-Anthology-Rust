// SPDX-License-Identifier: GPL-2.0-or-later
//! StartupApplication front-end shell.
//! Port of `src/app/bootstrap/startup.ts`:
//! validation, `StartupAction` intents, the headless `open` / `run`
//! / `close` lifecycle against the [`crate::bootstrap::Application`],
//! and the live legs executed over the existing hosts:
//! window/graphics (`open_graphics` / `step_live` over
//! [`crate::bootstrap::GraphicalApplication`] +
//! [`crate::app_host_slice::WindowHost`]), menu event routing
//! (`route_window_events` after TS `step` input dispatch),
//! lobby (`stage_lobby_launch` / `lobby_join_options` /
//! `poll_lobby` over [`crate::app_hosts_b::LocalLobbySession`]),
//! browser (`browser_connect_options` / `poll_browser` over
//! [`crate::app_server_browser_live::StartupServerBrowser`]),
//! and startup-selection live load completion
//! (`load_selection_live` over [`crate::app_startup_menu_live`]
//! catalog tables + [`discover_selection_catalog`]).

use quake_contracts::content::GameFamily;
use quake_network::services_online::{Lobby, LobbyPhase};

use crate::app_hosts_b::{LobbyTransitions, LocalLobbySession};
use crate::app_options::{
    parse_application_command, ApplicationCommand, ApplicationOptions, MatchRules, NetworkConfig,
};
use crate::app_server_browser_live::{BrowserConnection, BrowserProtocol, BrowserTransport, StartupServerBrowser};
use crate::bootstrap::{Application, StartupPlan};
use crate::simulation_runtime::SimulationOptions;

/// Entry point selected by `parseApplicationCommand`: the startup menu
/// (`StartupApplication`) or a direct world launch (`Application`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupEntry {
    Menu,
    Run,
}

/// Validates a launch plan the same way `StartupApplication` does:
/// rejects impossible flags early, before any world exists.
pub fn validate_plan(plan: &StartupPlan) -> Result<(), String> {
    let options = &plan.options;
    if (options.renderer.as_str() != "gl" && options.renderer.as_str() != "cpu")
        || (plan.renderer != "gl" && plan.renderer != "cpu")
    {
        return Err(format!("unknown renderer: {}", plan.renderer));
    }
    if options.product.is_empty() {
        return Err("Launch requires a product".to_string());
    }
    if options.map.is_empty() {
        return Err("Launch requires a map".to_string());
    }
    if !(1..=4).contains(&options.seats) {
        return Err("Local seats must be between 1 and 4".to_string());
    }
    if options.skill > 3 {
        return Err(format!("Invalid simulation skill: {}", options.skill));
    }
    if !options.gamma.is_finite() || !(0.5..=3.0).contains(&options.gamma) {
        return Err("Display gamma must be between 0.5 and 3".to_string());
    }
    Ok(())
}

/// `StartupAction` from `startup.ts`: launch intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupActionKind {
    Gtv,
    Connect,
    Initial,
    LobbyHost,
    Frontend,
    Play,
    Preset,
    Load,
}

impl StartupActionKind {
    pub fn name(self) -> &'static str {
        match self {
            StartupActionKind::Gtv => "gtv",
            StartupActionKind::Connect => "connect",
            StartupActionKind::Initial => "initial",
            StartupActionKind::LobbyHost => "lobby-host",
            StartupActionKind::Frontend => "frontend",
            StartupActionKind::Play => "play",
            StartupActionKind::Preset => "preset",
            StartupActionKind::Load => "load",
        }
    }

    /// Play-like intents that materialize a world on `run`.
    pub fn launches_world(self) -> bool {
        matches!(
            self,
            StartupActionKind::Initial
                | StartupActionKind::LobbyHost
                | StartupActionKind::Play
                | StartupActionKind::Preset
                | StartupActionKind::Load
        )
    }
}

/// Headless equivalent of `StartupApplication` in `startup.ts`.
pub struct StartupApplication {
    pub plan: StartupPlan,
    entry: StartupEntry,
    frames: u64,
    stopping: bool,
    closed: bool,
    pending: Option<StartupActionKind>,
    status: String,
    lobby_transition: bool,
}

impl StartupApplication {
    pub fn from_args(args: &[String]) -> Result<Self, String> {
        match parse_application_command(args)? {
            ApplicationCommand::Run(options) => Self::open(options, StartupEntry::Run),
            ApplicationCommand::Menu(options) => Self::open(options, StartupEntry::Menu),
            ApplicationCommand::Help => Err("Show help".to_string()),
            ApplicationCommand::Version => Err("Show version".to_string()),
            ApplicationCommand::ListContent { .. } => Err("List content".to_string()),
            ApplicationCommand::WeaponBehavior(_) => {
                Err("Weapon behavior tool requires its own command".to_string())
            }
        }
    }

    /// `StartupApplication.open`: build from typed options.
    pub fn open(options: ApplicationOptions, entry: StartupEntry) -> Result<Self, String> {
        let plan = StartupPlan::from_options(options);
        validate_plan(&plan)?;
        Ok(Self {
            plan,
            entry,
            frames: 0,
            stopping: false,
            closed: false,
            pending: None,
            status: String::new(),
            lobby_transition: false,
        })
    }

    pub fn from_options(options: ApplicationOptions) -> Result<Self, String> {
        Self::open(options, StartupEntry::Menu)
    }

    pub fn entry(&self) -> StartupEntry {
        self.entry
    }

    pub fn options(&self) -> &ApplicationOptions {
        &self.plan.options
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    pub fn is_dedicated(&self) -> bool {
        self.plan.options.dedicated
    }

    pub fn status(&self) -> &str {
        &self.status
    }

    /// Stage a launch intent (`stageLobbyLaunch` / `this.pending = ...`).
    pub fn stage_action(&mut self, action: StartupActionKind) {
        self.pending = Some(action);
    }

    pub fn take_pending(&mut self) -> Option<StartupActionKind> {
        self.pending.take()
    }

    pub fn pending(&self) -> Option<StartupActionKind> {
        self.pending
    }

    /// `stageLobbyLaunch` in `startup.ts`: stages one lobby-launch
    /// action; a second transition while one is in flight fails
    /// with `The client cannot start another lobby transition`,
    /// as does staging after `close` / `requestQuit`.
    pub fn stage_lobby_launch(&mut self, action: StartupActionKind) -> Result<(), String> {
        if self.closed || self.stopping || self.lobby_transition {
            return Err("The client cannot start another lobby transition".to_string());
        }
        self.lobby_transition = true;
        self.pending = Some(action);
        Ok(())
    }

    /// Whether a lobby transition is in flight
    /// (`this.lobbyTransition !== null` in TS).
    pub fn has_lobby_transition(&self) -> bool {
        self.lobby_transition
    }

    /// Retires the lobby transition after its staged launch has
    /// been dispatched by `run` / `run_graphical` / `step_live`
    /// (`publishPendingSource` resolves the transition promise).
    pub fn finish_lobby_transition(&mut self) {
        self.lobby_transition = false;
    }

    /// Browser connect launch (`pending = { kind: "connect",
    /// connection }` in TS `connect` binding): stages the
    /// `Connect` intent for the selected server. The executable
    /// options come from [`browser_connect_options`] over the
    /// plan options (TS `connect` derivation).
    pub fn stage_browser_connect(&mut self, _connection: &BrowserConnection) {
        self.pending = Some(StartupActionKind::Connect);
    }

    /// Executable options for a browser connect (`connect` in
    /// `startup.ts` over the retained plan options).
    pub fn browser_connect_options(
        &self,
        connection: &BrowserConnection,
    ) -> ApplicationOptions {
        browser_connect_options(&self.plan.options, connection)
    }

    /// Executable options for a lobby join (`lobbyJoinOptions` in
    /// `startup.ts` over the retained plan options).
    pub fn lobby_join_options(
        &self,
        lobby: &Lobby,
        account_id: &str,
    ) -> Result<ApplicationOptions, String> {
        lobby_join_options(&self.plan.options, lobby, account_id)
    }

    /// Host `print` equivalent: records status for diagnostics.
    pub fn print(&mut self, text: String) {
        self.status.push_str(&text);
    }

    pub fn request_quit(&mut self) {
        self.stopping = true;
        self.pending.take();
    }

    pub fn is_stopping(&self) -> bool {
        self.stopping
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn close(&mut self) {
        self.closed = true;
        self.pending = None;
        // TS `close` cancels an in-flight lobby transition
        // (`this.lobbyTransition?.cancel(...)`).
        self.lobby_transition = false;
    }

    /// Build simulation options from this launch plan.
    pub fn simulation_options(&self) -> SimulationOptions {
        let options = &self.plan.options;
        SimulationOptions {
            recipe: options.product.clone(),
            map: options.map.clone(),
            mode: options.mode.as_str().to_string(),
            skill: options.skill,
            seed: options.seed,
            max_clients: options.seats.max(1) as usize,
            dedicated: options.dedicated,
        }
    }

    /// `run`: resets the front-end loop. A staged play-like action or a
    /// `run` entry materializes the world and steps to the frame limit
    /// (headless bound: first tick when no limit is set). A bare menu
    /// returns without a world, matching the TS front end with no launch.
    pub fn run(&mut self) -> Result<u64, String> {
        if self.closed || self.stopping {
            return Ok(self.frames);
        }
        let launches = self.entry == StartupEntry::Run
            || self.pending.is_some_and(|action| action.launches_world());
        if !launches {
            return Ok(self.frames);
        }
        let mut application = Application::open(self.plan.options.clone())?;
        let ran = application.run()?;
        self.frames = ran;
        self.pending.take();
        self.finish_lobby_transition();
        Ok(self.frames)
    }

    /// Live graphical leg (`StartupApplication.openGraphics` +
    /// `run` in `startup.ts` over the startup plan): opens the
    /// [`crate::bootstrap::GraphicalApplication`] seat wiring over the
    /// plan's options, materializes the world when a play-like action
    /// is staged (or the entry is `run`), steps it to the frame
    /// limit, then retires the graphical context. A bare menu opens
    /// the graphical shell without a world, matching the TS front end
    /// with no launch. The seat count comes from the plan options;
    /// the renderer size comes from the display overrides.
    ///
    /// The menu/world materialization loop polls the shared window
    /// slice each frame, steps the live world when one is materialized,
    /// and presents. A `quit` event on the window slice stops the loop;
    /// the frame limit bounds the headless run.
    pub fn run_graphical<H: crate::app_host_slice::WindowHost>(
        &mut self,
        host: &mut H,
    ) -> Result<u64, String> {
        if self.closed || self.stopping {
            return Ok(self.frames);
        }
        let launches = self.entry == StartupEntry::Run
            || self.pending.is_some_and(|action| action.launches_world());
        let seat_count = self.plan.options.seats.max(1);
        let (renderer_width, renderer_height) = match (
            self.plan.options.display_overrides.width,
            self.plan.options.display_overrides.height,
        ) {
            (Some(width), Some(height)) => (width as f64, height as f64),
            _ => (960.0, 600.0),
        };
        let mut graphical = crate::bootstrap::GraphicalApplication::open(
            self.plan.options.clone(),
            seat_count,
            renderer_width,
            renderer_height,
            host,
        )?;
        // Materialize the world up front when the launch requires it;
        // a bare menu runs the graphical shell without a world.
        let mut application: Option<Application> = if launches {
            Some(Application::open(self.plan.options.clone())?)
        } else {
            None
        };
        let frame_limit = self.plan.options.frame_limit.unwrap_or(1);
        // Headless window id: the in-memory host assigns no native id, so
        // the loop polls with id 0 and expects the host to deliver `quit`
        // only for the opened window. Foreign ids are filtered by the
        // slice.
        const WINDOW_ID: u32 = 0;
        let mut frames: u64 = 0;
        loop {
            if self.stopping || self.closed {
                break;
            }
            if graphical.window_quit_requested() {
                break;
            }
            if frames >= frame_limit {
                break;
            }
            // Poll one window batch; surface quit to the caller.
            let _events = graphical.poll_window(host, WINDOW_ID)?;
            if graphical.window_quit_requested() {
                break;
            }
            // Step the live world when one is materialized. The headless
            // `Application::step` advances the simulation one tick; the
            // graphical shell presents the result.
            if let Some(app) = application.as_mut() {
                if app.is_closed() || app.is_stopping() {
                    // World finished or quit requested: retire it but keep
                    // the menu shell alive until the frame limit or quit.
                    application = None;
                } else {
                    app.step()?;
                    frames = app.frames();
                    // World-finished check: when the world reaches its own
                    // limit the loop continues as a menu shell until the
                    // outer frame limit; the application is retired after
                    // the first frame when the limit is already reached.
                    if frames >= frame_limit && self.pending.is_none() {
                        break;
                    }
                }
            } else if launches {
                // World was launched but has not finished: never reached
                // here (application is Some until it closes).
            } else {
                // Bare menu: present one menu frame per iteration.
                frames += 1;
                if frames >= frame_limit {
                    break;
                }
            }
            // Present the frame through the graphical context. For a live
            // world the step above already advanced; the present publishes
            // the surface for this tick.
            if application.is_some() {
                // World frame already counted via `Application::frames`;
                // present the window surface for this tick.
                let _ = graphical.present_frame(host)?;
            } else if launches {
                // World already retired but the outer loop still presents
                // until the frame limit or quit.
                frames = frames.max(0);
                let _ = graphical.present_frame(host)?;
                if frames >= frame_limit {
                    break;
                }
                frames += 1;
            } else {
                let _ = graphical.present_frame(host)?;
            }
            if frames >= frame_limit {
                break;
            }
        }
        // Materialization loop complete: retire the graphical context and
        // clear the staged action.
        let ran = frames;
        self.frames = ran;
        self.pending.take();
        self.finish_lobby_transition();
        graphical.close();
        Ok(self.frames)
    }

    /// Window/graphics open leg (`openGraphics` in `startup.ts`):
    /// opens the [`crate::bootstrap::GraphicalApplication`] seat
    /// wiring over the plan options (seat count + display-override
    /// renderer size), returning the retained graphical shell for
    /// the `step_live` frame loop. The menu/lobby/browser hosts
    /// are bound by the caller around the returned shell, mirroring
    /// TS constructing `StartupMenu`, the local lobby, and the
    /// server browser before `openGraphics` returns.
    pub fn open_graphics<H: crate::app_host_slice::WindowHost>(
        &mut self,
        host: &mut H,
    ) -> Result<crate::bootstrap::GraphicalApplication, String> {
        if self.closed || self.stopping {
            return Err("Startup application has retired".to_string());
        }
        let seat_count = self.plan.options.seats.max(1);
        let (renderer_width, renderer_height) = match (
            self.plan.options.display_overrides.width,
            self.plan.options.display_overrides.height,
        ) {
            (Some(width), Some(height)) => (width as f64, height as f64),
            _ => (960.0, 600.0),
        };
        crate::bootstrap::GraphicalApplication::open(
            self.plan.options.clone(),
            seat_count,
            renderer_width,
            renderer_height,
            host,
        )
    }

    /// Browser polling leg (`this.browser?.poll()` in TS `step`):
    /// drains the server-browser transport once per frame. A missing
    /// browser (denied UDP bind at open) polls nothing.
    pub fn poll_browser<T: BrowserTransport>(
        &mut self,
        browser: &mut StartupServerBrowser<T>,
    ) {
        browser.poll();
    }

    /// Lobby polling leg (`this.lobby.poll()` in TS `step`, with
    /// the TS catch): advances the local-lobby session once per
    /// frame; a poll failure is reported on the status channel
    /// (`Local lobby: ...`) without ending the application.
    pub fn poll_lobby<T: LobbyTransitions>(
        &mut self,
        lobby: &mut LocalLobbySession<T>,
    ) -> Result<(), String> {
        if let Err(error) = lobby.poll() {
            self.print(format!("Local lobby: {error}\n"));
        }
        Ok(())
    }

    /// Menu/window input routing (TS `step` input dispatch):
    /// a `quit` event or an SDL window-close (`window` event
    /// code 14, `event.event === 14` in TS) requests startup
    /// quit. Returns `true` when the batch handled a quit.
    pub fn route_window_events(
        &mut self,
        events: &[crate::app_host_slice::WindowEvent],
    ) -> bool {
        let quitting = events.iter().any(|event| {
            event.kind == "quit" || (event.kind == "window" && event.code == 14)
        });
        if quitting {
            self.request_quit();
        }
        quitting
    }

    /// One live startup frame (`StartupApplication.step` in
    /// `startup.ts` over the existing hosts): polls the server
    /// browser and the local lobby, then one graphical tick —
    /// poll the window, route menu/window quit events, step the
    /// live world when materialized, and present. The caller
    /// loops `step_live` to the frame limit, mirroring TS
    /// `run`. `browser` / `lobby` are `None` when those hosts
    /// were not opened (menu-only shell).
    pub fn step_live<H, BT, LT>(
        &mut self,
        graphical: &mut crate::bootstrap::GraphicalApplication,
        application: Option<&mut Application>,
        host: &mut H,
        browser: Option<&mut StartupServerBrowser<BT>>,
        lobby: Option<&mut LocalLobbySession<LT>>,
    ) -> Result<u64, String>
    where
        H: crate::app_host_slice::WindowHost,
        BT: BrowserTransport,
        LT: LobbyTransitions,
    {
        if self.closed || self.stopping {
            return Ok(self.frames);
        }
        if let Some(browser) = browser {
            self.poll_browser(browser);
        }
        if let Some(lobby) = lobby {
            self.poll_lobby(lobby)?;
        }
        const WINDOW_ID: u32 = 0;
        let events = graphical.poll_window(host, WINDOW_ID)?;
        if graphical.window_quit_requested() || self.route_window_events(&events) {
            self.request_quit();
            return Ok(self.frames);
        }
        if let Some(app) = application {
            app.step()?;
            self.frames = app.frames();
        } else {
            self.frames += 1;
        }
        let _ = graphical.present_frame(host)?;
        if self.pending.is_some_and(|action| action.launches_world()) {
            self.pending.take();
            self.finish_lobby_transition();
        }
        Ok(self.frames)
    }

    /// One graphical tick without running the full loop: polls the
    /// window, steps the world when materialized, and presents. Used by
    /// the startup `step` headless leg (`StartupApplication.step` in
    /// `startup.ts`).
    pub fn run_graphical_step<H: crate::app_host_slice::WindowHost>(
        &mut self,
        graphical: &mut crate::bootstrap::GraphicalApplication,
        application: Option<&mut Application>,
        host: &mut H,
    ) -> Result<u64, String> {
        if self.closed || self.stopping {
            return Ok(self.frames);
        }
        const WINDOW_ID: u32 = 0;
        let events = graphical.poll_window(host, WINDOW_ID)?;
        if graphical.window_quit_requested() || self.route_window_events(&events) {
            self.request_quit();
            return Ok(self.frames);
        }
        if let Some(app) = application {
            app.step()?;
            self.frames = app.frames();
        } else {
            self.frames += 1;
        }
        let _ = graphical.present_frame(host)?;
        Ok(self.frames)
    }
}

pub fn plan_from_args_with_dedicated(args: &[String]) -> Result<(StartupPlan, bool), String> {
    match parse_application_command(args)? {
        ApplicationCommand::Run(options) | ApplicationCommand::Menu(options) => {
            let dedicated = options.dedicated;
            let plan = StartupPlan::from_options(options);
            validate_plan(&plan)?;
            Ok((plan, dedicated))
        }
        ApplicationCommand::ListContent { corpus_root } => {
            let mut options = ApplicationOptions::default();
            options.corpus_root = corpus_root.clone();
            let plan = StartupPlan::from_options(options);
            Ok((plan, false))
        }
        ApplicationCommand::Help => Err("Show help".to_string()),
        ApplicationCommand::Version => Err("Show version".to_string()),
        ApplicationCommand::WeaponBehavior(_) => {
            Err("Weapon behavior tool requires its own command".to_string())
        }
    }
}

/// Whether a staged initial launch is a remote client
/// (`initial` network kinds in TS `launch`):
/// `q1-client` / `qw-client` / `q2-client` / `q3-client` /
/// `unified-client` route to `RemoteApplication` instead of the
/// local `Application`.
pub fn is_client_launch(network: &NetworkConfig) -> bool {
    network.is_client()
}

/// Browser connect derivation (`connect` in `startup.ts`):
/// builds the remote `ApplicationOptions` for one selected
/// [`BrowserConnection`]. The family drives product/map/
/// movement/character/model; `qw` maps to the QuakeWorld
/// product; a Q2 KEX wire (`connection.q2_kex`) selects the
/// rerelease base product. Protocol/movement-product/remote-
/// content overrides are cleared, exactly as the TS
/// destructure drops them before spreading `base`.
pub fn browser_connect_options(
    base: &ApplicationOptions,
    connection: &BrowserConnection,
) -> ApplicationOptions {
    let family = match connection.protocol {
        BrowserProtocol::Qw => GameFamily::Q1,
        BrowserProtocol::Q1 => GameFamily::Q1,
        BrowserProtocol::Q2 => GameFamily::Q2,
        BrowserProtocol::Q3 => GameFamily::Q3,
    };
    let (product, map, character_model) = match family {
        GameFamily::Q1 => {
            let product = if connection.protocol == BrowserProtocol::Qw {
                "q1-quakeworld"
            } else {
                "q1-classic-id1"
            };
            (product.to_string(), "maps/e1m1.bsp".to_string(), "player".to_string())
        }
        GameFamily::Q2 => {
            let product = if connection.q2_kex {
                "q2-rerelease-baseq2"
            } else {
                "q2-classic-baseq2"
            };
            (product.to_string(), "maps/base1.bsp".to_string(), "male".to_string())
        }
        GameFamily::Q3 => (
            "q3-baseq3".to_string(),
            "maps/q3dm1.bsp".to_string(),
            "sarge".to_string(),
        ),
    };
    let network = match connection.protocol {
        BrowserProtocol::Qw => NetworkConfig::QwClient {
            remote: connection.remote.clone(),
        },
        BrowserProtocol::Q1 => NetworkConfig::Q1Client {
            remote: connection.remote.clone(),
        },
        BrowserProtocol::Q2 => NetworkConfig::Q2Client {
            remote: connection.remote.clone(),
        },
        BrowserProtocol::Q3 => NetworkConfig::Q3Client {
            remote: connection.remote.clone(),
        },
    };
    ApplicationOptions {
        product,
        map,
        movement: family,
        movement_product: None,
        character: family,
        character_model,
        dedicated: false,
        rules: Some(MatchRules::Standard),
        network,
        q1_protocol: None,
        q2_protocol: None,
        remote_content: None,
        ..base.clone()
    }
}

/// Lobby join derivation (`lobbyJoinOptions` in
/// `startup.ts`): builds the join `ApplicationOptions` for one
/// playing [`Lobby`] from the local account's seat count and
/// the lobby's bound endpoint/wire. A loopback endpoint
/// requires an in-process transport and fails with the TS
/// message; a non-member fails with
/// `The local client is not a member of this lobby`; the
/// replay-only QuakeWorld and recorded-only Q2 wires fail
/// with their TS messages. The Rust lobby carries the wire as
/// a `wire_kind` string (`unified` or a source protocol id)
/// instead of the TS `WireSelection` object.
pub fn lobby_join_options(
    base: &ApplicationOptions,
    lobby: &Lobby,
    account_id: &str,
) -> Result<ApplicationOptions, String> {
    if lobby.phase != LobbyPhase::Playing {
        return Err("Lobby is not playing".to_string());
    }
    let endpoint = lobby
        .endpoint
        .clone()
        .ok_or_else(|| "Lobby has no published endpoint".to_string())?;
    if endpoint.starts_with("loopback") {
        return Err("This lobby endpoint requires an in-process transport".to_string());
    }
    let seats = lobby
        .members
        .iter()
        .find(|member| member.account.id == account_id)
        .map(|member| member.seats)
        .ok_or_else(|| "The local client is not a member of this lobby".to_string())?;
    if seats < 1 {
        return Err("The local client is not a member of this lobby".to_string());
    }
    let wire = lobby
        .wire_kind
        .clone()
        .ok_or_else(|| "Lobby has no published wire".to_string())?;
    let network = match wire.as_str() {
        "unified" => NetworkConfig::UnifiedClient { remote: endpoint },
        "q1-netquake" | "q1-fitzquake" | "q1-rmq" => NetworkConfig::Q1Client { remote: endpoint },
        "q1-quakeworld" => NetworkConfig::QwClient { remote: endpoint },
        "q1-quakeworld-donor-wide" => {
            return Err("This lobby uses a replay-only QuakeWorld wire format".to_string())
        }
        "q2-classic" | "q2-r1q2" | "q2-q2pro" | "q2-rerelease" | "q2-kex"
        | "q2-private-classic" => NetworkConfig::Q2Client { remote: endpoint },
        "q2-kex-demo" => {
            return Err("This lobby advertises a recorded-only Quake II protocol".to_string())
        }
        "q3" => NetworkConfig::Q3Client { remote: endpoint },
        other => return Err(format!("Unknown lobby wire: {other}")),
    };
    Ok(ApplicationOptions {
        seats,
        dedicated: false,
        network,
        ..base.clone()
    })
}

/// Startup-selection live load completion (`createStartupSelection`
/// in `startup-selection.ts` over the installed catalog): discovers
/// the installed products under `corpus_root` (+ optional user root)
/// and completes the per-product choice tables (maps/models/skins)
/// every select row validates against. Fails with
/// `No installed game content remains` when discovery finds no
/// installed product, matching `refreshCatalog`.
pub fn load_selection_live(
    corpus_root: &str,
    user_root: Option<&str>,
) -> Result<
    (
        Vec<DiscoveredProduct>,
        Vec<crate::app_startup_menu_live::CatalogTables>,
    ),
    String,
> {
    let discovered = discover_selection_catalog(corpus_root, user_root)?;
    let expectations = quake_content::catalog_products::EXPECTED_PRODUCTS;
    let mut products = Vec::new();
    for entry in &discovered {
        let Some(expectation) = expectations.iter().find(|e| e.id == entry.id) else {
            continue;
        };
        products.push(crate::app_startup_menu_live::CatalogProduct {
            id: entry.id.clone(),
            family: expectation.family.to_string(),
            edition: expectation.edition.to_string(),
            campaign: expectation.campaign.to_string(),
            title: expectation.title.to_string(),
            installed: entry.installed,
            unavailable: None,
            map_witness: None,
        });
    }
    let installed = products.iter().filter(|product| product.installed).count();
    if let Some(error) = crate::app_startup_menu_live::CatalogProduct::no_installed_content_error(installed) {
        return Err(error);
    }
    let tables = crate::app_startup_menu_live::load_catalog_tables(corpus_root, &products);
    Ok((discovered, tables))
}

// ---------------------------------------------------------------------------
// Startup-selection / menu catalog IO (`discoverInstalledContent` +
// `createStartupSelection` in `content/catalog/index.ts` /
// `startup-selection.ts` over the `quake-content` catalog kernels;
// the frontend draft in `app_ui_frontend` validates against these
// tables).
// ---------------------------------------------------------------------------

/// One discovered catalog product (the installed-products table
/// `StartupSelectionModel` selects from).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredProduct {
    /// Product id (`q1-classic-id1`, ...).
    pub id: String,
    /// Whether archive files were found under the corpus/user roots.
    pub installed: bool,
    /// Archive file names in game priority order.
    pub archives: Vec<String>,
}

/// The installed-products table over the catalog kernels
/// (`discoverInstalledContent` sync core): for each expectation, the
/// archives under `corpus_root/<content_directory>` in game priority
/// order, with the optional user root fronted ahead of the corpus
/// ones. Over [`quake_content::catalog_index::discover_products_sync`]
/// and [`quake_content::catalog_products::EXPECTED_PRODUCTS`].
pub fn discover_selection_catalog(
    corpus_root: &str,
    user_root: Option<&str>,
) -> Result<Vec<DiscoveredProduct>, String> {
    let discovered = quake_content::catalog_index::discover_products_sync(
        corpus_root,
        user_root,
        quake_content::catalog_products::EXPECTED_PRODUCTS,
    )?;
    Ok(discovered
        .into_iter()
        .map(|archives| {
            let installed = !archives.archives.is_empty();
            DiscoveredProduct { id: archives.id, installed, archives: archives.archives }
        })
        .collect())
}

/// Build the installed-products table as an [`quake_content::catalog_products::InstalledCatalog`]
/// (`createStartupSelection` catalog step): products with archives are
/// installed, the rest are not; family/edition/campaign come from the
/// expectation table.
pub fn selection_catalog_as_installed(
    discovered: &[DiscoveredProduct],
) -> quake_content::catalog_products::InstalledCatalog {
    let expectations = quake_content::catalog_products::EXPECTED_PRODUCTS;
    let mut products = Vec::new();
    for entry in discovered {
        let Some(expectation) = expectations.iter().find(|e| e.id == entry.id) else {
            continue;
        };
        products.push(quake_content::catalog_products::CatalogProduct {
            id: entry.id.clone(),
            family: expectation.family.to_string(),
            edition: expectation.edition.to_string(),
            campaign: expectation.campaign.to_string(),
            base_product: expectation.base_product.map(|value| value.to_string()),
            required_programs: expectation.required_programs.iter().map(|value| value.to_string()).collect(),
            native_programs: expectation.native_programs.iter().map(|value| value.to_string()).collect(),
            installed: entry.installed,
        });
    }
    quake_content::catalog_products::InstalledCatalog { products }
}

/// Selection choice table for the installed-products step
/// (`productChoice` in `startup-selection.ts`): installed products are
/// selectable, missing ones carry the unavailable reason naming the
/// content directory.
pub fn product_choice_table(discovered: &[DiscoveredProduct]) -> Vec<(String, String, Option<String>)> {
    let mut choices = Vec::new();
    for entry in discovered {
        if entry.installed {
            choices.push((entry.id.clone(), entry.id.clone(), None));
        } else {
            let expectation = quake_content::catalog_products::EXPECTED_PRODUCTS
                .iter()
                .find(|e| e.id == entry.id);
            let reason = expectation
                .map(|e| format!("Install {}.{} (missing game data)", e.title, e.content_directory))
                .unwrap_or_else(|| "Install game data".to_string());
            choices.push((entry.id.clone(), entry.id.clone(), Some(reason)));
        }
    }
    choices
}

/// Catalog generation validation (`discoverInstalledContent` in
/// `content/catalog/index.ts`): the generation must be a
/// nonnegative safe integer.
pub fn validate_catalog_generation(generation: i64) -> Result<(), String> {
    if generation < 0 {
        return Err("Catalog generation must be a nonnegative integer".to_string());
    }
    Ok(())
}

/// One discovered mod candidate (`discoverMods` in
/// `content/catalog/index.ts`): a sibling subdirectory holding
/// playable content under a base game directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredMod {
    /// Mod package id (directory name).
    pub name: String,
    /// Content directory (`<base>/<name>`).
    pub content_directory: String,
    /// Archive file names in game priority order.
    pub archives: Vec<String>,
    /// Program file names found at the mod root.
    pub program_names: Vec<String>,
    /// `description.txt` text, when present.
    pub description: Option<String>,
}

/// Full startup-selection catalog over `std::fs`
/// (`discoverInstalledContent` + `createStartupSelection` in
/// `content/catalog/index.ts` / `startup-selection.ts`): the
/// base products over [`discover_products_sync`], the mods over
/// [`discover_mods_sync`] for each base game directory, and the
/// addon roots over [`walk_root_sync`] (Nightdive/Steam fallback
/// copies). Over `std::fs`; archive byte inspection stays
/// host-bound (the walk needs filenames only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FullDiscoveredCatalog {
    /// Base products including discovered mods as installed entries.
    pub products: Vec<DiscoveredProduct>,
    /// Discovered mods (corpus + user roots).
    pub mods: Vec<DiscoveredMod>,
    /// Archive files found under the addon roots.
    pub addon_archives: Vec<String>,
}

/// Discover the full catalog over `std::fs`: base products,
/// mods per base directory, and addon-root archives. The
/// generation drives the catalog epoch (validated for
/// nonnegativity); `discover_mods` mirrors the TS `discoverMods`
/// flag.
pub fn discover_selection_catalog_full(
    corpus_root: &str,
    user_root: Option<&str>,
    addon_roots: &[String],
    generation: i64,
    discover_mods: bool,
) -> Result<FullDiscoveredCatalog, String> {
    validate_catalog_generation(generation)?;
    let mut products = discover_selection_catalog(corpus_root, user_root)?;
    let mut mods = Vec::new();
    let mut addon_archives = Vec::new();
    // Mods for each distinct base directory in the expectation table.
    let mut base_directories: Vec<String> = Vec::new();
    for expectation in quake_content::catalog_products::EXPECTED_PRODUCTS {
        let base = expectation.content_directory.rsplit('/').next_back().unwrap_or(expectation.content_directory);
        // The TS walk enumerates `root/<base_directory>`; the base
        // directory is the first path component of the expectation.
        let base_dir = expectation.content_directory.split('/').next().unwrap_or(expectation.content_directory);
        let _ = base;
        if !base_directories.iter().any(|dir| dir == base_dir) {
            base_directories.push(base_dir.to_string());
        }
    }
    if discover_mods {
        for base_dir in &base_directories {
            for root in [corpus_root, user_root.unwrap_or(corpus_root)].iter().copied() {
                let mut found = quake_content::catalog_index::discover_mods_sync(root, base_dir)?;
                for candidate in found.drain(..) {
                    if mods.iter().any(|m: &DiscoveredMod| m.content_directory == candidate.content_directory) {
                        continue;
                    }
                    mods.push(DiscoveredMod {
                        name: candidate.name.clone(),
                        content_directory: candidate.content_directory.clone(),
                        archives: candidate.archives,
                        program_names: candidate.program_names,
                        description: candidate.description,
                    });
                }
            }
        }
    }
    // Addon roots: fallback copies, highest priority first.
    for root in addon_roots {
        let scan = quake_content::catalog_index::walk_root_sync(root)?;
        addon_archives.extend(scan.archives);
    }
    addon_archives.sort();
    // Discovered mods join the installed-products table as
    // installed entries when their archives are non-empty (the
    // expectation table has no static rows for mods).
    let mut known_ids: Vec<String> = products.iter().map(|p| p.id.clone()).collect();
    for found_mod in &mods {
        if found_mod.archives.is_empty() && found_mod.program_names.is_empty() {
            continue;
        }
        // Mod product id: `<base>-mod-<name>` mirrors
        // `remoteContentProductId` derivation for discovered mods.
        let id = format!("{}-mod-{}", found_mod.content_directory.split('/').next().unwrap_or(""), found_mod.name.to_lowercase().replace('-', "_"));
        if known_ids.contains(&id) {
            continue;
        }
        known_ids.push(id.clone());
        products.push(DiscoveredProduct {
            id,
            installed: true,
            archives: found_mod.archives.clone(),
        });
    }
    Ok(FullDiscoveredCatalog {
        products,
        mods,
        addon_archives,
    })
}

/// Build the [`quake_content::catalog_products::InstalledCatalog`]
/// for the full discovery (`createStartupSelection`): base
/// products with archives are installed; discovered mods with
/// archives are installed under their derived ids.
pub fn full_catalog_as_installed(
    full: &FullDiscoveredCatalog,
) -> quake_content::catalog_products::InstalledCatalog {
    let mut installed = selection_catalog_as_installed(&full.products);
    // Mod entries already carry `installed: true`; they have no
    // static expectation rows, so append them with family/edition/
    // campaign derived from the content directory prefix.
    let existing: Vec<String> = installed.products.iter().map(|p| p.id.clone()).collect();
    for entry in &full.products {
        if existing.contains(&entry.id) {
            continue;
        }
        let family = entry
            .id
            .split('-')
            .next()
            .unwrap_or("q1")
            .to_string();
        installed.products.push(quake_content::catalog_products::CatalogProduct {
            id: entry.id.clone(),
            family,
            edition: "classic".to_string(),
            campaign: entry.id.clone(),
            base_product: None,
            required_programs: Vec::new(),
            native_programs: Vec::new(),
            installed: entry.installed,
        });
    }
    installed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn action_names_and_options() {
        assert_eq!(StartupActionKind::Play.name(), "play");
        assert_eq!(StartupActionKind::LobbyHost.name(), "lobby-host");
        assert!(StartupActionKind::Play.launches_world());
        assert!(!StartupActionKind::Frontend.launches_world());
        let app = StartupApplication::from_args(&args(&[
            "--game", "q1-classic-id1", "--map", "start",
        ]))
        .unwrap();
        let options = app.simulation_options();
        assert_eq!(options.recipe, "q1-classic-id1");
        assert_eq!(options.map, "maps/start.bsp");
        assert_eq!(app.entry(), StartupEntry::Run);
        assert!(!app.is_dedicated());
    }

    #[test]
    fn accepts_gl_and_cpu() {
        for renderer in ["gl", "cpu"] {
            let mut options = ApplicationOptions::default();
            options.renderer = crate::app_options::ApplicationRenderer::from_str(renderer).unwrap();
            let plan = StartupPlan::from_options(options);
            assert!(validate_plan(&plan).is_ok());
        }
    }

    #[test]
    fn rejects_unknown_renderer() {
        let mut options = ApplicationOptions::default();
        options.renderer = crate::app_options::ApplicationRenderer::Cpu;
        // Force an invalid renderer string on the legacy field path by
        // constructing a plan with a hand-edited renderer string.
        let mut plan = StartupPlan::from_options(options);
        plan.renderer = "vulkan".to_string();
        assert!(validate_plan(&plan).is_err());
    }

    #[test]
    fn startup_plan_executes_to_first_tick() {
        let mut app = StartupApplication::from_args(&args(&[
            "--game", "q1-classic-id1", "--map", "start", "--frames", "3",
        ]))
        .unwrap();
        assert_eq!(app.run().unwrap(), 3);
        assert_eq!(app.frames(), 3);
        let mut options = ApplicationOptions::default();
        options.product = "q1-classic-id1".to_string();
        options.frame_limit = Some(1);
        let mut app = StartupApplication::from_options(options).unwrap();
        assert_eq!(app.run().unwrap(), 0);
        app.stage_action(StartupActionKind::Play);
        assert_eq!(app.run().unwrap(), 1);
        app.request_quit();
        assert!(app.is_stopping());
        app.close();
        assert!(app.is_closed());
        assert_eq!(app.run().unwrap(), 1);
    }

    #[test]
    fn dedicated_flag_round_trips() {
        let (plan, dedicated) =
            plan_from_args_with_dedicated(&args(&["--game", "q1-classic-id1", "--dedicated"]))
                .unwrap();
        assert!(dedicated);
        assert!(plan.options.dedicated);
        let app = StartupApplication::from_args(&args(&["--dedicated"])).unwrap();
        assert!(app.is_dedicated());
    }
}

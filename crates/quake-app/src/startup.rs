// SPDX-License-Identifier: GPL-2.0-or-later
//! StartupApplication front-end shell.
//! Port of `src/app/bootstrap/startup.ts` (state subset):
//! validation, `StartupAction` intents, and the headless `open` / `run`
//! / `close` lifecycle against the [`crate::bootstrap::Application`].
//! Window/graphics/menu/lobby/browser wiring lives above this layer
//! (SDL platform + UI crates), not in this file.

use crate::app_options::{parse_application_command, ApplicationCommand, ApplicationOptions};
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

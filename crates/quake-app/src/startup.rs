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
        graphical.close();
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
        let _events = graphical.poll_window(host, WINDOW_ID)?;
        if graphical.window_quit_requested() {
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

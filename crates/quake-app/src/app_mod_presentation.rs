// NEEDS-LIB-REGISTRATION: pub mod app_mod_presentation; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod presentation live layer.
//! Ports of `src/app/bootstrap/mod-presentation.ts`
//! (`ApplicationModPresentation`) and
//! `src/app/bootstrap/mod-presentations.ts`
//! (`ApplicationModPresentations`): one original component cgame
//! instance per live source generation and viewing seat, plus the
//! per-seat collection over them. The QVM core, file/script syscall
//! hosts and renderer admission stay host-bound; this module owns
//! identity/ownership gates, frame sequencing, HUD/audio rings, body
//! capture facts, checkpoint shape validation, and the collection
//! create/publish/retain/prepare/command-routing lifecycle over the
//! `native_mod_presentation` checkpoint, `component_bodies`,
//! `app_component_scene` and `scene_publication` seams plus the
//! `scores` ring/identity kernels. The per-frame source context
//! (`context` in TS: backward-time gate, qvm-scene publication
//! selection with one-time baseline capture, and scene clock
//! alignment) is ported over `app_component_scene`.

use std::collections::{HashMap, HashSet};

use quake_content::q3_refdef::RDF_NOWORLDMODEL;
use quake_foundation::{EventCursor, EventRing};

use quake_contracts::render::Rect;

use crate::app_component_scene::{
    select_component_scene, ComponentSceneContext, ComponentSceneSource,
};
use crate::component_bodies::ComponentBody;
use crate::scores;

/// `Number.MAX_SAFE_INTEGER`: TS frame sequences and checkpoint
/// integers are JS numbers gated by `Number.isSafeInteger`.
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

/// `Number.isSafeInteger` for an `f64` checkpoint scalar.
fn is_ts_safe_integer(value: f64) -> bool {
    value.is_finite() && value.trunc() == value && value.abs() <= MAX_SAFE_INTEGER as f64
}

/// One overlay submission (`Q3OverlaySubmission` in TS, facts only; the
/// renderer stays host-bound).
#[derive(Clone, Debug, PartialEq)]
pub enum OverlaySubmission {
    /// Framebuffer command (`set-color` / `stretch-pic`).
    Command { kind: String, color: [f64; 4] },
    /// HUD text for a seat.
    Text { seat_index: u32 },
    /// HUD scene for a seat.
    Scene { seat_index: u32, render_flags: i32 },
}

/// Source identity gate inputs (`ApplicationModPresentationOptions` +
/// prepared source facts).
#[derive(Clone, Debug, PartialEq)]
pub struct ModSourceIdentity {
    pub module_id: String,
    pub module_path: String,
    pub module_digest: String,
    pub module_revision: String,
    pub abi_profile: String,
}

/// Check the live module matches its prepared source (TS constructor).
pub fn check_source_identity(
    module: &ModSourceIdentity,
    expected: &ModSourceIdentity,
) -> Result<(), String> {
    if scores::module_identity_ok(
        module.module_id == expected.module_id,
        module.module_path == expected.module_path,
        module.module_digest == expected.module_digest,
        module.module_revision == expected.module_revision,
        module.abi_profile == expected.abi_profile,
    ) {
        Ok(())
    } else {
        Err("Component presentation source differs from its prepared gameplay module".to_string())
    }
}

/// Construction options for one cgame instance
/// (`ApplicationModPresentationOptions` in TS, facts only).
///
/// Host-bound leaves stay with the host: `assets` / `audio` /
/// `queries` / `output` / `clock` callbacks / `print` /
/// `viewOrigin` / `viewAxis` / `nextFrame` / `scalar` /
/// `systemCinematics` / `commands` / `presentationMedia` are
/// represented here by the presence and scalar facts they gate
/// (`has_*`, `clock_*`, `view_*`, `leaf_count`).
#[derive(Clone, Debug, PartialEq)]
pub struct ApplicationModPresentationOptions {
    /// Viewing seat index (`seat`).
    pub seat_index: u32,
    /// Viewing actor token (`viewer`).
    pub viewer: String,
    /// Viewport (`viewport`).
    pub viewport: Rect,
    /// Whether a display renderer was supplied (`renderer?`).
    pub has_renderer: bool,
    /// Live module identity (`source.source.module`).
    pub source: ModSourceIdentity,
    /// Prepared module identity (`source.prepared.source`).
    pub expected: ModSourceIdentity,
    /// Live source generation (`source.source.generation`).
    pub generation: i64,
    /// Activation owner provider (`source.owner.provider`).
    pub owner_provider: String,
    /// Activation owner generation (`source.owner.generation`).
    pub owner_generation: i64,
    /// Prepared declaration runtime (`prepared.declaration.runtime`).
    pub runtime: String,
    /// Whether the declaration declares HUD (`declaration.hud`).
    pub has_hud: bool,
    /// Whether system cinematics were supplied.
    pub has_system_cinematics: bool,
    /// Whether a cgame command destination was supplied.
    pub has_commands: bool,
    /// Whether a presentation-media callback was supplied.
    pub has_presentation_media: bool,
    /// Whether a `viewAxis` callback was supplied.
    pub has_view_axis: bool,
    /// Current view origin sample (`viewOrigin()` at `context`).
    pub view_origin: [f64; 3],
    /// Current view axis sample (`viewAxis()?` at `context`).
    pub view_axis: Option<[[f64; 3]; 3]>,
    /// Clock now sample (`clock.now()`).
    pub clock_now: f64,
    /// Clock frame sample (`clock.frameNumber()`).
    pub clock_frame: i64,
    /// World leaf count (`assets.world.map.leaves.length`).
    pub leaf_count: usize,
}

impl Default for ApplicationModPresentationOptions {
    fn default() -> Self {
        Self {
            seat_index: 0,
            viewer: String::new(),
            viewport: Rect {
                x: 0.0,
                y: 0.0,
                width: 640.0,
                height: 480.0,
            },
            has_renderer: false,
            source: ModSourceIdentity {
                module_id: String::new(),
                module_path: String::new(),
                module_digest: String::new(),
                module_revision: String::new(),
                abi_profile: String::new(),
            },
            expected: ModSourceIdentity {
                module_id: String::new(),
                module_path: String::new(),
                module_digest: String::new(),
                module_revision: String::new(),
                abi_profile: String::new(),
            },
            generation: 0,
            owner_provider: String::new(),
            owner_generation: 0,
            runtime: String::new(),
            has_hud: false,
            has_system_cinematics: false,
            has_commands: false,
            has_presentation_media: false,
            has_view_axis: false,
            view_origin: [0.0, 0.0, 0.0],
            view_axis: None,
            clock_now: 0.0,
            clock_frame: 0,
            leaf_count: 0,
        }
    }
}

impl ApplicationModPresentationOptions {
    /// Construction identity gate (TS constructor `module` vs
    /// `expected` + `abiProfile` comparison).
    pub fn check_identity(&self) -> Result<(), String> {
        check_source_identity(&self.source, &self.expected)
    }

    /// Whether the runtime is `qvm-scene` (publication selection leg).
    pub fn is_qvm_scene(&self) -> bool {
        self.runtime == "qvm-scene"
    }

    /// Whether the runtime is `qvm-player-events` (backward-time gate).
    pub fn is_player_events(&self) -> bool {
        self.runtime == "qvm-player-events"
    }
}

/// Collection construction options (`ApplicationModPresentationsOptions`
/// in TS: the `Pick` of `assets` / `audio` / `queries` / `print` /
/// `nextFrame` / `clock` / `renderer` plus `input?`,
/// `presentationMedia?`, `queueCommand?`, `systemCinematics?`).
#[derive(Clone, Debug, PartialEq)]
pub struct ApplicationModPresentationsOptions {
    /// World leaf count (`assets.world.map.leaves.length`).
    pub leaf_count: usize,
    /// Whether audio services were supplied (`audio`).
    pub has_audio: bool,
    /// Whether scene queries were supplied (`queries`).
    pub has_queries: bool,
    /// Whether a print sink was supplied (`print`).
    pub has_print: bool,
    /// Whether a next-frame callback was supplied (`nextFrame`).
    pub has_next_frame: bool,
    /// Whether a display renderer was supplied (`renderer?`).
    pub has_renderer: bool,
    /// Clock now sample (`clock.now()`).
    pub clock_now: f64,
    /// Clock frame sample (`clock.frameNumber()`).
    pub clock_frame: i64,
    /// Whether client command services were supplied (`input?`).
    pub has_input: bool,
    /// Whether a presentation-media callback was supplied.
    pub has_presentation_media: bool,
    /// Whether a command queue callback was supplied (`queueCommand?`).
    pub has_queue_command: bool,
    /// Whether system cinematics were supplied.
    pub has_system_cinematics: bool,
}

impl Default for ApplicationModPresentationsOptions {
    fn default() -> Self {
        Self {
            leaf_count: 0,
            has_audio: false,
            has_queries: false,
            has_print: false,
            has_next_frame: false,
            has_renderer: false,
            clock_now: 0.0,
            clock_frame: 0,
            has_input: false,
            has_presentation_media: false,
            has_queue_command: false,
            has_system_cinematics: false,
        }
    }
}

impl ApplicationModPresentationsOptions {
    /// `input()` gate (TS `create`): client command services and a
    /// queue hook must both be present.
    pub fn requires_client_command_services(&self) -> bool {
        self.has_input && self.has_queue_command
    }

    /// Validate the `input()` gate (TS `create`).
    pub fn check_client_command_services(&self) -> Result<(), String> {
        if self.requires_client_command_services() {
            Ok(())
        } else {
            Err("Component cgame requires actual client command services".to_string())
        }
    }
}

/// One viewing seat fact (`ViewingSeat` in TS).
///
/// Camera / effect binding / viewport / split-screen stay with the
/// host; this carries the identity facts the collection gates
/// compare (`seat`, client `slot` / `generation`, `viewer`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModViewingSeat {
    /// Collection key (host identity for the `ViewingSeat` object).
    pub presentation_index: usize,
    /// Seat index (`player.seat.id.index`).
    pub seat_index: u32,
    /// Viewing actor token (`player.actor`).
    pub viewer: String,
    /// Client slot (`player.seat.client.id.slot`).
    pub client_slot: u32,
    /// Client generation (`player.seat.client.id.generation`).
    pub client_generation: u32,
}

/// Component client command target (`ComponentClientCommandTarget`).
///
/// `instance` stands in for the TS `Symbol` identity; `seat_index`
/// / `viewer` are the `SeatId` / `ActorId` facts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComponentClientCommandTarget {
    /// Activation owner provider (`owner.provider`).
    pub owner_provider: String,
    /// Activation owner generation (`owner.generation`).
    pub owner_generation: i64,
    /// Consumer instance (`Symbol(source.prepared.source.id)`).
    pub instance: u64,
    /// Seat index (`seat.index`).
    pub seat_index: u32,
    /// Viewing actor token (`viewer`).
    pub viewer: String,
}

impl ComponentClientCommandTarget {
    /// Build a target.
    pub fn new(
        owner_provider: &str,
        owner_generation: i64,
        instance: u64,
        seat_index: u32,
        viewer: &str,
    ) -> Self {
        Self {
            owner_provider: owner_provider.to_string(),
            owner_generation,
            instance,
            seat_index,
            viewer: viewer.to_string(),
        }
    }

    /// Same consumer (`entry.target === request.consumer`).
    pub fn same_consumer(&self, other: &ComponentClientCommandTarget) -> bool {
        self.instance == other.instance
    }

    /// Whether the activation owner matches (`samePresentationOwner`
    /// legs over `provider` + `generation`).
    pub fn matches_owner(&self, owner_provider: &str, owner_generation: i64) -> bool {
        self.owner_provider == owner_provider && self.owner_generation == owner_generation
    }
}

/// Checkpoint frame facts (`captureCheckpoint` head).
#[derive(Clone, Debug, PartialEq)]
pub struct ModCheckpoint {
    pub version: i64,
    pub frame_sequence: i64,
    pub frame_ordinal: i64,
    pub previous_frame_time: Option<f64>,
    pub milliseconds: f64,
    pub scene_time: Option<f64>,
    pub hud_color: [f64; 4],
    pub commands: Vec<String>,
}

/// Admitted gameplay snapshot publication (`source.scene?.()` in TS):
/// the current scene source plus its optional one-time baseline.
#[derive(Clone, Copy, Debug)]
pub struct ModScenePublication<'a> {
    pub current: &'a ComponentSceneSource,
    pub baseline: Option<&'a ComponentSceneSource>,
}

/// Source context inputs (`source.context(viewer)` facts plus the
/// clock and view callbacks in TS `context`). `snapshot_server_time`
/// is `None` when the source has no context for the viewer.
#[derive(Clone, Debug)]
pub struct ModContextInput<'a> {
    pub source_generation: i64,
    pub viewer_live: bool,
    pub snapshot_server_time: Option<f64>,
    pub direct_scene: Option<ComponentSceneContext>,
    pub publication: Option<ModScenePublication<'a>>,
    pub clock_now: f64,
    pub view_origin: [f64; 3],
    pub view_axis: Option<[[f64; 3]; 3]>,
}

/// Assembled per-frame context (TS `context` result facts).
/// `time_ms` is the qvm-scene `timeMilliseconds`; other runtimes use
/// `server_time` (TS `timeMilliseconds ?? snapshot.serverTime`).
#[derive(Clone, Debug, PartialEq)]
pub struct ModContext {
    pub server_time: f64,
    pub frame_time_ms: f64,
    pub time_ms: Option<f64>,
    pub scene: Option<ComponentSceneContext>,
    pub scene_baseline: Option<ComponentSceneContext>,
    pub view_origin: [f64; 3],
    pub view_axis: Option<[[f64; 3]; 3]>,
}

/// One component cgame instance (`ApplicationModPresentation`).
pub struct ApplicationModPresentation {
    /// Source generation this instance is bound to.
    pub generation: i64,
    /// Viewing seat index.
    pub seat_index: u32,
    /// Viewing actor token.
    pub viewer: String,
    /// Source owner provider.
    pub owner_provider: String,
    /// Activation owner generation (`source.owner.generation`);
    /// bound by the host, compared by `owns`.
    owner_generation: i64,
    /// HUD declarations present.
    pub has_hud: bool,
    closed: bool,
    initializing: bool,
    published: bool,
    commands_published: bool,
    operations: usize,
    frame_sequence: i64,
    frame_offset: i64,
    milliseconds_offset: f64,
    scene_time_offset: Option<f64>,
    previous_frame_time: Option<f64>,
    hud_color: [f64; 4],
    audio_ops: EventRing<String>,
    audio_cursor: EventCursor,
    pending_hud: EventRing<OverlaySubmission>,
    hud_cursor: EventCursor,
    captured_hud: Vec<OverlaySubmission>,
    captured_bodies: Vec<ComponentBody>,
    captured_scene: bool,
    registered_commands: HashSet<String>,
    runtime: String,
    scene_context: Option<ComponentSceneContext>,
    scene_baseline: Option<ComponentSceneContext>,
}

impl ApplicationModPresentation {
    /// Create an instance bound to `generation` (host constructs and
    /// initializes the QVM core).
    pub fn new(
        generation: i64,
        seat_index: u32,
        viewer: String,
        owner_provider: String,
        has_hud: bool,
    ) -> Self {
        let mut audio_ops = EventRing::new(scores::MOD_RING_CAP);
        let audio_cursor = audio_ops.open_cursor(true);
        let mut pending_hud = EventRing::new(scores::MOD_RING_CAP);
        let hud_cursor = pending_hud.open_cursor(true);
        Self {
            generation,
            seat_index,
            viewer,
            owner_provider,
            owner_generation: 0,
            has_hud,
            closed: false,
            initializing: true,
            published: true,
            commands_published: true,
            operations: 0,
            frame_sequence: scores::MOD_FRAME_SEQ_INIT,
            frame_offset: 0,
            milliseconds_offset: 0.0,
            scene_time_offset: None,
            previous_frame_time: None,
            hud_color: [1.0, 1.0, 1.0, 1.0],
            audio_ops,
            audio_cursor,
            pending_hud,
            hud_cursor,
            captured_hud: Vec::new(),
            captured_bodies: Vec::new(),
            captured_scene: false,
            registered_commands: HashSet::new(),
            runtime: String::new(),
            scene_context: None,
            scene_baseline: None,
        }
    }

    /// Bind the prepared declaration runtime (`qvm-scene` /
    /// `qvm-player-events`); the host supplies it at construction
    /// like TS `options.source.prepared.declaration.runtime`.
    pub fn set_runtime(&mut self, runtime: &str) {
        self.runtime = runtime.to_string();
    }

    /// Bind the activation owner generation (`source.owner.generation`
    /// at construction); compared by `owns` via
    /// `samePresentationOwner` (provider + generation).
    pub fn set_owner_generation(&mut self, owner_generation: i64) {
        self.owner_generation = owner_generation;
    }

    /// Construct from [`ApplicationModPresentationOptions`] (TS
    /// constructor): validates the live/prepared identity gate
    /// and seeds generation, seat, viewer, owner and runtime.
    pub fn from_options(options: &ApplicationModPresentationOptions) -> Result<Self, String> {
        options.check_identity()?;
        let mut instance = Self::new(
            options.generation,
            options.seat_index,
            options.viewer.clone(),
            options.owner_provider.clone(),
            options.has_hud,
        );
        instance.set_runtime(&options.runtime);
        instance.set_owner_generation(options.owner_generation);
        Ok(instance)
    }

    /// Selected scene context (`sceneContext` in TS), once a
    /// qvm-scene `context` call has admitted one.
    pub fn scene_context(&self) -> Option<&ComponentSceneContext> {
        self.scene_context.as_ref()
    }

    /// One-time baseline scene (`sceneBaseline` in TS).
    pub fn scene_baseline(&self) -> Option<&ComponentSceneContext> {
        self.scene_baseline.as_ref()
    }

    /// `owns`: same source, same prepared, same owner
    /// (`samePresentationOwner`: provider + generation), same
    /// generation, same viewer, viewer live.
    pub fn owns(
        &self,
        source_generation: i64,
        source_owner_provider: &str,
        source_owner_generation: i64,
        viewer: &str,
        viewer_live: bool,
    ) -> bool {
        !self.closed
            && source_generation == self.generation
            && source_owner_provider == self.owner_provider
            && source_owner_generation == self.owner_generation
            && viewer == self.viewer
            && viewer_live
    }

    /// `assertCurrent`.
    pub fn assert_current(&self, source_generation: i64, viewer_live: bool) -> Result<(), String> {
        if self.closed || source_generation != self.generation || !viewer_live {
            return Err("Component presentation belongs to a retired source or viewer".to_string());
        }
        Ok(())
    }

    /// Whether the instance is closed.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Captured HUD rows (asserts current).
    pub fn hud(
        &self,
        source_generation: i64,
        viewer_live: bool,
    ) -> Result<&[OverlaySubmission], String> {
        self.assert_current(source_generation, viewer_live)?;
        Ok(&self.captured_hud)
    }

    /// Captured bodies (asserts current).
    pub fn bodies(
        &self,
        source_generation: i64,
        viewer_live: bool,
    ) -> Result<&[ComponentBody], String> {
        self.assert_current(source_generation, viewer_live)?;
        Ok(&self.captured_bodies)
    }

    /// Current presentation time (previous frame or server time).
    pub fn time(&self, server_time: f64) -> f64 {
        self.previous_frame_time.unwrap_or(server_time)
    }

    /// Assemble the per-frame source context (TS `context`):
    /// backward-time gate for `qvm-player-events`, and for
    /// `qvm-scene` the publication/baseline selection plus scene
    /// clock alignment (`sceneTimeOffset ??=` and the truncated
    /// max of scene, previous-frame and aligned clock times).
    pub fn context(&mut self, input: ModContextInput<'_>) -> Result<ModContext, String> {
        self.assert_current(input.source_generation, input.viewer_live)?;
        let snapshot_server_time = input.snapshot_server_time.ok_or_else(|| {
            "Component presentation viewer has no original source context".to_string()
        })?;
        let frame_time_ms = match self.previous_frame_time {
            None => 0.0,
            Some(previous) => snapshot_server_time - previous,
        };
        if frame_time_ms < 0.0 && self.runtime == "qvm-player-events" {
            return Err("Component presentation source time moved backward".to_string());
        }
        if self.runtime == "qvm-scene" {
            // TS only queries the publication when the source
            // context carries no direct scene.
            let publication = if input.direct_scene.is_none() {
                input.publication
            } else {
                None
            };
            if input.direct_scene.is_none() && publication.is_none() {
                return Err(
                    "Scene cgame requires an admitted gameplay entity snapshot source".to_string(),
                );
            }
            if let Some(scene) = input.direct_scene {
                self.scene_context = Some(scene);
            } else if let Some(publication) = publication {
                let stale = self.scene_context.as_ref().map(|scene| scene.revision)
                    != Some(publication.current.revision);
                if stale {
                    if self.scene_baseline.is_none() {
                        if let Some(baseline) = publication.baseline {
                            self.scene_baseline =
                                Some(select_component_scene(baseline, &self.viewer)?);
                        }
                    }
                    self.scene_context =
                        Some(select_component_scene(publication.current, &self.viewer)?);
                }
            }
            let scene = self
                .scene_context
                .clone()
                .ok_or_else(|| "Component scene context is unavailable".to_string())?;
            let server_time = scene.server_time as f64;
            let offset = *self
                .scene_time_offset
                .get_or_insert(server_time - input.clock_now);
            let time_ms = server_time
                .max(self.previous_frame_time.unwrap_or(server_time))
                .max(input.clock_now + offset)
                .trunc();
            return Ok(ModContext {
                server_time: snapshot_server_time,
                frame_time_ms: match self.previous_frame_time {
                    None => 0.0,
                    Some(previous) => time_ms - previous,
                },
                time_ms: Some(time_ms),
                scene: Some(scene),
                scene_baseline: self.scene_baseline.clone(),
                view_origin: input.view_origin,
                view_axis: input.view_axis,
            });
        }
        Ok(ModContext {
            server_time: snapshot_server_time,
            frame_time_ms,
            time_ms: None,
            scene: input.direct_scene,
            scene_baseline: None,
            view_origin: input.view_origin,
            view_axis: input.view_axis,
        })
    }

    /// Admit a HUD-visible scene (`output.scene` HUD gate): HUD scenes
    /// must carry `RDF_NOWORLDMODEL`.
    pub fn admit_hud_scene(&mut self, render_flags: i32) -> Result<(), String> {
        if !self.has_hud {
            return Ok(());
        }
        if (render_flags as u32 & RDF_NOWORLDMODEL) == 0 {
            return Err("Component HUD cannot replace the world view".to_string());
        }
        self.pending_hud.admit(OverlaySubmission::Scene {
            seat_index: self.seat_index,
            render_flags,
        });
        Ok(())
    }

    /// Admit a HUD framebuffer command: only `set-color` /
    /// `stretch-pic`; `set-color` updates the HUD color, any other
    /// admitted command is preceded by a `set-color` lead-in with
    /// the current HUD color (TS `output.command`).
    pub fn admit_hud_command(&mut self, kind: &str, color: [f64; 4]) -> Result<(), String> {
        if !self.has_hud {
            return Ok(());
        }
        if kind != "set-color" && kind != "stretch-pic" {
            return Err("Component HUD cannot control the framebuffer".to_string());
        }
        if kind == "set-color" {
            self.hud_color = color;
        } else {
            self.pending_hud.admit(OverlaySubmission::Command {
                kind: "set-color".to_string(),
                color: self.hud_color,
            });
        }
        self.pending_hud.admit(OverlaySubmission::Command {
            kind: kind.to_string(),
            color: self.hud_color,
        });
        Ok(())
    }

    /// Admit HUD text for this seat.
    pub fn admit_hud_text(&mut self, seat_index: u32) -> Result<(), String> {
        if !self.has_hud {
            return Ok(());
        }
        self.pending_hud
            .admit(OverlaySubmission::Text { seat_index });
        Ok(())
    }

    /// Register a cgame command (TS `commands.register`).
    pub fn register_command(&mut self, name: &str) {
        self.registered_commands.insert(name.to_string());
    }

    /// Remove a cgame command (TS `commands.remove`).
    pub fn remove_command(&mut self, name: &str) {
        self.registered_commands.remove(name);
    }

    /// Registered command names (checkpoint field).
    pub fn registered_commands(&self) -> Vec<String> {
        let mut commands: Vec<String> = self.registered_commands.iter().cloned().collect();
        commands.sort();
        commands
    }

    /// Mark initialization complete (host runs `core.initialize`;
    /// TS clears any init-time HUD admits with `pendingHud.reset()`).
    pub fn mark_initialized(&mut self) {
        self.initializing = false;
        self.pending_hud.reset();
        self.flush_audio_len();
    }

    /// Restore frame offsets from a checkpoint (`restoreOwned`
    /// arithmetic): frame ordinal and clock are host-supplied.
    pub fn restore_offsets(
        &mut self,
        checkpoint: &ModCheckpoint,
        clock_frame: i64,
        clock_now: f64,
    ) {
        self.frame_sequence = checkpoint.frame_sequence;
        self.frame_offset = checkpoint.frame_ordinal - clock_frame;
        self.previous_frame_time = checkpoint.previous_frame_time;
        self.milliseconds_offset = checkpoint.milliseconds - clock_now;
        self.scene_time_offset = checkpoint.scene_time.map(|time| time - clock_now);
        self.hud_color = checkpoint.hud_color;
        self.registered_commands = checkpoint.commands.iter().cloned().collect();
        self.commands_published = false;
        self.published = false;
    }

    /// Bind saved command registrations only when published.
    pub fn publish_commands(&mut self, has_destination: bool) -> Result<(), String> {
        if self.initializing {
            return Err("Cannot publish an initializing component".to_string());
        }
        if self.commands_published {
            return Ok(());
        }
        if !has_destination && !self.registered_commands.is_empty() {
            return Err("Restored component commands have no destination registry".to_string());
        }
        self.commands_published = true;
        self.published = true;
        Ok(())
    }

    /// Validate a restore payload (`restoreOwned` `SaveReader`
    /// legs): version literal 1, `frameSequence` a safe integer
    /// ≥ -1, `frameOrdinal` a safe integer ≥ 0, `previousFrameTime`
    /// null or a safe integer ≥ 0, `milliseconds` / `sceneTime`
    /// finite, and no duplicate command registrations.
    pub fn validate_restore(checkpoint: &ModCheckpoint) -> Result<(), String> {
        if checkpoint.version != 1 {
            return Err("Invalid component presentation checkpoint".to_string());
        }
        if checkpoint.frame_sequence < -1 || checkpoint.frame_sequence > MAX_SAFE_INTEGER {
            return Err("expected an integer in range".to_string());
        }
        if checkpoint.frame_ordinal < 0 || checkpoint.frame_ordinal > MAX_SAFE_INTEGER {
            return Err("expected an integer in range".to_string());
        }
        if let Some(previous) = checkpoint.previous_frame_time {
            if previous < 0.0 || !is_ts_safe_integer(previous) {
                return Err("expected an integer in range".to_string());
            }
        }
        if !checkpoint.milliseconds.is_finite() {
            return Err("expected a finite number".to_string());
        }
        if let Some(scene_time) = checkpoint.scene_time {
            if !scene_time.is_finite() {
                return Err("expected a finite number".to_string());
            }
        }
        let unique: HashSet<&str> = checkpoint.commands.iter().map(String::as_str).collect();
        if unique.len() != checkpoint.commands.len() {
            return Err("duplicate component command registration".to_string());
        }
        Ok(())
    }

    /// Capture the checkpoint frame facts (requires an idle completed
    /// frame: initialized, no operations, no pending rings).
    pub fn capture_checkpoint(
        &self,
        clock_frame: i64,
        clock_now: f64,
        core_ready: bool,
    ) -> Result<ModCheckpoint, String> {
        if self.initializing
            || self.operations != 0
            || !core_ready
            || self.audio_ops.pending(&self.audio_cursor) != 0
            || self.pending_hud.pending(&self.hud_cursor) != 0
        {
            return Err("Component checkpoint requires an idle completed frame".to_string());
        }
        Ok(ModCheckpoint {
            version: 1,
            frame_sequence: self.frame_sequence,
            frame_ordinal: clock_frame + self.frame_offset,
            previous_frame_time: self.previous_frame_time,
            milliseconds: clock_now + self.milliseconds_offset,
            scene_time: self.scene_time_offset.map(|offset| clock_now + offset),
            hud_color: self.hud_color,
            commands: self.registered_commands(),
        })
    }

    /// Advance one frame sequence: applies the offset, dedups stale
    /// sequences, and records the capture facts (host drives the QVM
    /// core between validation and effect flush).
    pub fn frame(
        &mut self,
        sequence: i64,
        server_time: f64,
        complete: impl FnOnce(&mut Self),
    ) -> Result<bool, String> {
        if !self.published {
            return Err("Component presentation has not been published".to_string());
        }
        if !(0..=MAX_SAFE_INTEGER).contains(&sequence) {
            return Err("Invalid component presentation frame sequence".to_string());
        }
        let sequence = sequence + self.frame_offset;
        if sequence <= self.frame_sequence && self.captured_scene {
            return Ok(true);
        }
        self.operations += 1;
        complete(self);
        self.operations -= 1;
        // Host captures scene/bodies and drains pending HUD here.
        self.captured_hud = self.pending_hud.take(&mut self.hud_cursor);
        self.pending_hud.retire();
        self.flush_audio_len();
        self.previous_frame_time = Some(server_time);
        self.frame_sequence = sequence;
        self.captured_scene = true;
        Ok(false)
    }

    /// Consume one player event (sequence recorded by the host core).
    pub fn consume(&mut self, caller_live: bool) -> Result<(), String> {
        if !self.published {
            return Err("Component presentation has not been published".to_string());
        }
        self.operations += 1;
        if caller_live {
            self.flush_audio_len();
        } else {
            self.audio_ops.reset();
        }
        self.operations -= 1;
        Ok(())
    }

    /// Step a console command (host drives `core.consoleCommand`).
    pub fn command(&mut self) -> Result<bool, String> {
        if !self.published {
            return Err("Component presentation has not been published".to_string());
        }
        self.operations += 1;
        self.flush_audio_len();
        self.operations -= 1;
        Ok(true)
    }

    /// Close the instance: rings reset, captures cleared (idempotent).
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.audio_ops.reset();
        self.pending_hud.reset();
        self.captured_hud.clear();
        self.captured_bodies.clear();
        self.captured_scene = false;
    }

    fn flush_audio_len(&mut self) {
        let _ = self.audio_ops.take(&mut self.audio_cursor);
        self.audio_ops.retire();
    }
}

/// One collection entry (`Entry` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModEntry {
    pub presentation_index: usize,
    pub source_id: String,
    pub owner_provider: String,
    pub instance: u64,
    pub seat_index: u32,
    pub viewer: String,
    /// Prepared module identity facts (`producer.module` in TS
    /// `commandEntry`, compared by id/path/digest/revision);
    /// bound by the host via `set_entry_module`.
    pub module_id: String,
    /// Prepared module artifact path (`producer.module.artifactPath`).
    pub module_path: String,
    /// Prepared module digest (`producer.module.digest`).
    pub module_digest: String,
    /// Prepared module revision (`producer.module.revision`).
    pub module_revision: String,
}

impl ModEntry {
    /// Command target for this entry (TS `target`).
    pub fn target(&self, owner_generation: i64) -> ComponentClientCommandTarget {
        ComponentClientCommandTarget::new(
            &self.owner_provider,
            owner_generation,
            self.instance,
            self.seat_index,
            &self.viewer,
        )
    }
}

/// One restored source state (`state` in `captureCheckpoint`).
#[derive(Clone, Debug, PartialEq)]
pub enum ModCollectionSourceState {
    /// No consumer yet (`{ kind: "lazy" }`).
    Lazy,
    /// Initialized consumer (`{ kind: "initialized", checkpoint }`).
    Initialized(ModCheckpoint),
}

/// One source row (`sources` entry in `captureCheckpoint`).
#[derive(Clone, Debug, PartialEq)]
pub struct ModCollectionSourceRow {
    /// Prepared source id (`prepared.source.id`).
    pub source_id: String,
    /// Activation owner provider (`owner.provider`).
    pub owner_provider: String,
    /// Activation owner generation (`owner.generation`).
    pub owner_generation: i64,
    /// Consumer state.
    pub state: ModCollectionSourceState,
}

/// One seat row (`seats` entry in `captureCheckpoint`).
#[derive(Clone, Debug, PartialEq)]
pub struct ModCollectionSeatRow {
    /// Seat index (`player.seat.id.index`).
    pub seat_index: u32,
    /// Client slot (`player.seat.client.id.slot`).
    pub client_slot: u32,
    /// Client generation (`player.seat.client.id.generation`).
    pub client_generation: u32,
    /// Viewing actor token (`savedActorId(player.actor)` fact).
    pub viewer: String,
    /// Per-source rows in `source_ids` order.
    pub sources: Vec<ModCollectionSourceRow>,
}

/// Collection checkpoint (`captureCheckpoint` return facts).
#[derive(Clone, Debug, PartialEq)]
pub struct ModCollectionCheckpoint {
    /// Checkpoint version (TS `1`).
    pub version: i64,
    /// Per-seat rows in `seats` order.
    pub seats: Vec<ModCollectionSeatRow>,
}

/// Component client command request (`ComponentClientCommandRequest`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComponentClientCommandRequest {
    pub target: &'static str,
    pub consumer_instance: u64,
    pub mode: &'static str,
    pub name: String,
    pub arguments: Vec<String>,
}

/// One player-event candidate for `prepare` (`SimulationPresentationEvent`
/// + `Q3SourcePlayerEvent` facts): envelope kind, inner event kind,
/// recipient actor (if any), and the event's originating module.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparePlayerEvent {
    /// Envelope kind (`event.kind`: `"q3-source"`).
    pub envelope_kind: String,
    /// Inner kind (`event.event.kind`: `"player-event"`).
    pub event_kind: String,
    /// Recipient actor (`event.recipient`); `None` is broadcast.
    pub recipient: Option<String>,
    /// Event module identity (`event.event.source.module`).
    pub module: ModSourceIdentity,
    /// Event module ABI profile (`event.event.source.abiProfile`).
    pub abi_profile: String,
}

/// `prepare` event routing (`qvm-player-events` leg): only
/// `q3-source` / `player-event` envelopes, broadcast or addressed to
/// `viewer`, whose module matches the prepared source (id/path/
/// digest/revision) and whose ABI profile matches the live source.
pub fn prepare_event_matches(
    event: &PreparePlayerEvent,
    viewer: &str,
    expected: &ModSourceIdentity,
    source_abi_profile: &str,
) -> bool {
    event.envelope_kind == "q3-source"
        && event.event_kind == "player-event"
        && event
            .recipient
            .as_deref()
            .is_none_or(|recipient| recipient == viewer)
        && event.module.module_id == expected.module_id
        && event.module.module_path == expected.module_path
        && event.module.module_digest == expected.module_digest
        && event.module.module_revision == expected.module_revision
        && event.abi_profile == source_abi_profile
}

/// The per-seat collection (`ApplicationModPresentations`).
pub struct ApplicationModPresentations {
    entries: HashMap<usize, HashMap<String, ModEntry>>,
    next_instance: u64,
    closed: bool,
    busy: bool,
    unpublished: bool,
    producer_pending: HashMap<u64, bool>,
}

impl ApplicationModPresentations {
    /// Create an empty collection.
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            next_instance: 1,
            closed: false,
            busy: false,
            unpublished: false,
            producer_pending: HashMap::new(),
        }
    }

    fn assert_open(&self) -> Result<(), String> {
        if self.closed {
            return Err("Component presentation collection is closed".to_string());
        }
        Ok(())
    }

    /// Register one entry for a `(presentation, source)` pair.
    pub fn create_entry(
        &mut self,
        presentation_index: usize,
        source_id: &str,
        owner_provider: &str,
        seat_index: u32,
        viewer: &str,
    ) -> Result<u64, String> {
        self.assert_open()?;
        let instance = self.next_instance;
        self.next_instance += 1;
        self.entries.entry(presentation_index).or_default().insert(
            source_id.to_string(),
            ModEntry {
                presentation_index,
                source_id: source_id.to_string(),
                owner_provider: owner_provider.to_string(),
                instance,
                seat_index,
                viewer: viewer.to_string(),
                module_id: String::new(),
                module_path: String::new(),
                module_digest: String::new(),
                module_revision: String::new(),
            },
        );
        self.producer_pending.insert(instance, false);
        Ok(instance)
    }

    /// Entries for one presentation.
    pub fn entries_for(&self, presentation_index: usize) -> Vec<ModEntry> {
        self.entries
            .get(&presentation_index)
            .map(|entries| entries.values().cloned().collect())
            .unwrap_or_default()
    }

    /// Entries whose consumer owns the source and viewer.
    pub fn owning_entries(
        &self,
        presentation_index: usize,
        source_generation: &HashMap<String, i64>,
        viewer_live: &dyn Fn(&str) -> bool,
    ) -> Vec<ModEntry> {
        self.entries_for(presentation_index)
            .into_iter()
            .filter(|entry| {
                source_generation
                    .get(&entry.source_id)
                    .is_some_and(|generation| *generation >= 0)
                    && viewer_live(&entry.viewer)
            })
            .collect()
    }

    /// Mark producer activity for `pendingCommands`.
    pub fn set_producer_pending(&mut self, instance: u64, pending: bool) {
        self.producer_pending.insert(instance, pending);
    }

    /// `pendingCommands`: any entry producer has queued commands.
    pub fn pending_commands(&self) -> bool {
        self.entries
            .values()
            .flat_map(|entries| entries.values())
            .any(|entry| {
                self.producer_pending
                    .get(&entry.instance)
                    .copied()
                    .unwrap_or(false)
            })
    }

    /// Queue one console/reliable command for a consumer entry.
    pub fn queue_command(
        &self,
        instance: u64,
        mode: &str,
        argv: &[String],
    ) -> Result<ComponentClientCommandRequest, String> {
        self.assert_open()?;
        if !scores::command_mode_valid(mode) {
            return Err(format!("Unknown component command mode: {mode}"));
        }
        if argv.is_empty() {
            return Err("Component command has no name".to_string());
        }
        Ok(ComponentClientCommandRequest {
            target: scores::COMMAND_TARGET,
            consumer_instance: instance,
            mode: if mode == "console" {
                "console"
            } else {
                "reliable"
            },
            name: argv[0].clone(),
            arguments: argv[1..].to_vec(),
        })
    }

    /// Dispatch a queued request: console first, then the source
    /// receiver (host-bound); unknown consumers report `retired`.
    pub fn dispatch_result(&self, request: &ComponentClientCommandRequest) -> &'static str {
        if self
            .entries
            .values()
            .flat_map(|entries| entries.values())
            .any(|entry| entry.instance == request.consumer_instance)
        {
            "handled"
        } else {
            "retired"
        }
    }

    /// `dispatchCommand` outcome legs (`"handled"` / `"retired"`):
    /// a missing or retired consumer reports `retired`; a console
    /// request handled by the cgame reports `handled`; a consumer
    /// retired during the console attempt reports `retired`; a
    /// fallback with no admitted source receiver is an error; the
    /// remaining fallback reports `handled`. The host drives the
    /// consumer command and the receiver and supplies the
    /// ownership facts.
    pub fn dispatch_decision(
        &self,
        request: &ComponentClientCommandRequest,
        owns: bool,
        console_handled: bool,
        owns_after: bool,
        has_receiver: bool,
    ) -> Result<&'static str, String> {
        self.assert_open()?;
        let found = self
            .entries
            .values()
            .flat_map(|entries| entries.values())
            .any(|entry| entry.instance == request.consumer_instance);
        if !found || !owns {
            return Ok("retired");
        }
        if request.mode == "console" && console_handled {
            return Ok("handled");
        }
        if !owns_after {
            return Ok("retired");
        }
        if !has_receiver {
            return Err("Component source has no admitted client command receiver".to_string());
        }
        Ok("handled")
    }

    /// Retire presentations no longer retained.
    pub fn retain_presentations(&mut self, retained: &[usize]) -> Result<(), String> {
        self.assert_open()?;
        let removed: Vec<usize> = self
            .entries
            .keys()
            .cloned()
            .filter(|presentation| !retained.contains(presentation))
            .collect();
        for presentation in removed {
            self.entries.remove(&presentation);
        }
        Ok(())
    }

    /// Checkpoint capture gate (idle, published, no queued commands).
    pub fn checkpoint_gate(&self) -> Result<(), String> {
        self.assert_open()?;
        if self.busy || self.unpublished || self.pending_commands() {
            return Err(
                "Component client checkpoint requires an idle published collection without queued commands"
                    .to_string(),
            );
        }
        Ok(())
    }

    /// Restore gate (unpublished, empty, not busy).
    pub fn restore_gate(&self) -> Result<(), String> {
        self.assert_open()?;
        if self.busy || self.unpublished || !self.entries.is_empty() {
            return Err(
                "Component client restore requires an unpublished empty collection".to_string(),
            );
        }
        Ok(())
    }

    /// Duplicate source identity check (TS `available.size !== sources.length`).
    pub fn duplicate_source_error(source_ids: &[String]) -> Option<String> {
        let unique: HashSet<&str> = source_ids.iter().map(String::as_str).collect();
        if unique.len() != source_ids.len() {
            Some("Duplicate component presentation source identity".to_string())
        } else {
            None
        }
    }

    /// Publish restored entries.
    pub fn publish_restored(&mut self) -> Result<(), String> {
        self.assert_open()?;
        if self.busy {
            return Err("Component client restore is still running".to_string());
        }
        self.unpublished = false;
        Ok(())
    }

    /// Command target for one instance (`commandEntry` lookup by
    /// `producer.instance` after the module-identity check; the
    /// caller supplies the activation owner generation).
    pub fn target_for_instance(
        &self,
        instance: u64,
        owner_generation: i64,
    ) -> Option<ComponentClientCommandTarget> {
        self.entries
            .values()
            .flat_map(|entries| entries.values())
            .find(|entry| entry.instance == instance)
            .map(|entry| entry.target(owner_generation))
    }

    /// Bind the prepared module identity for one entry
    /// (`producer.module` in TS `create`: the prepared source's
    /// artifact module).
    pub fn set_entry_module(
        &mut self,
        presentation_index: usize,
        source_id: &str,
        module: &ModSourceIdentity,
    ) -> Result<(), String> {
        let entry = self
            .entries
            .get_mut(&presentation_index)
            .and_then(|entries| entries.get_mut(source_id))
            .ok_or_else(|| "Component presentation entry is retired".to_string())?;
        entry.module_id = module.module_id.clone();
        entry.module_path = module.module_path.clone();
        entry.module_digest = module.module_digest.clone();
        entry.module_revision = module.module_revision.clone();
        Ok(())
    }

    /// `commandEntry`: resolve the entry for a producer instance,
    /// rejecting a retired producer or one whose module identity
    /// differs from its original client module (`producer.module`
    /// id/path/digest/revision). The `owns` leg stays with the host,
    /// which owns the consumer instance and its live source facts.
    pub fn command_entry(
        &self,
        instance: u64,
        module: &ModSourceIdentity,
    ) -> Result<ModEntry, String> {
        self.assert_open()?;
        let entry = self
            .entries
            .values()
            .flat_map(|entries| entries.values())
            .find(|entry| entry.instance == instance)
            .ok_or_else(|| "Component client command producer is retired".to_string())?;
        if entry.module_id != module.module_id
            || entry.module_path != module.module_path
            || entry.module_digest != module.module_digest
            || entry.module_revision != module.module_revision
        {
            return Err(
                "Component client command producer is retired or differs from its source"
                    .to_string(),
            );
        }
        Ok(entry.clone())
    }

    /// Remove one entry (`remove` in TS: the host unbinds
    /// effects/commands and closes the consumer; here the fact
    /// row and its producer flag are dropped).
    pub fn remove_entry(
        &mut self,
        presentation_index: usize,
        source_id: &str,
    ) -> Result<ModEntry, String> {
        self.assert_open()?;
        let entry = self
            .entries
            .get_mut(&presentation_index)
            .and_then(|entries| entries.remove(source_id))
            .ok_or_else(|| "Component presentation entry is retired".to_string())?;
        self.producer_pending.remove(&entry.instance);
        if let Some(entries) = self.entries.get(&presentation_index) {
            if entries.is_empty() {
                self.entries.remove(&presentation_index);
            }
        }
        Ok(entry)
    }

    /// `prepare` head gate (TS `prepare`): published and not busy.
    pub fn prepare_gate(&self) -> Result<(), String> {
        self.assert_open()?;
        if self.unpublished {
            return Err("Restored component presentations are not published".to_string());
        }
        if self.busy {
            return Err("Component presentation preparation is already running".to_string());
        }
        Ok(())
    }

    /// `prepare` head: enter the busy section (TS `busy = true`).
    pub fn prepare_start(&mut self) -> Result<(), String> {
        self.prepare_gate()?;
        self.busy = true;
        Ok(())
    }

    /// `prepare` tail: leave the busy section (TS `finally`).
    pub fn prepare_finish(&mut self) {
        self.busy = false;
    }

    /// Whether preparation is inside the busy section.
    pub fn is_busy(&self) -> bool {
        self.busy
    }

    /// Collection checkpoint (`captureCheckpoint` in TS).
    ///
    /// Runs the idle/published gate plus the duplicate-source and
    /// retired-seat/consumer checks, then builds the seat/source
    /// rows. Per-consumer checkpoints are host-supplied for
    /// `(presentation_index, source_id)` pairs; missing pairs are
    /// `Lazy`.
    pub fn capture_collection_checkpoint(
        &self,
        seats: &[ModViewingSeat],
        source_ids: &[String],
        owner_generations: &HashMap<String, i64>,
        checkpoints: &HashMap<(usize, String), ModCheckpoint>,
    ) -> Result<ModCollectionCheckpoint, String> {
        self.checkpoint_gate()?;
        if let Some(error) = Self::duplicate_source_error(source_ids) {
            return Err(error);
        }
        let retained: HashSet<usize> = seats.iter().map(|seat| seat.presentation_index).collect();
        for presentation_index in self.entries.keys() {
            if !retained.contains(presentation_index) {
                return Err("Component checkpoint contains a retired seat".to_string());
            }
        }
        for entries in self.entries.values() {
            for entry in entries.values() {
                if !source_ids.iter().any(|id| id == &entry.source_id) {
                    return Err(
                        "Component checkpoint contains a retired source consumer".to_string()
                    );
                }
            }
        }
        let seat_rows = seats
            .iter()
            .map(|seat| {
                let sources = source_ids
                    .iter()
                    .map(|source_id| {
                        let state =
                            match checkpoints.get(&(seat.presentation_index, source_id.clone())) {
                                Some(checkpoint) => {
                                    ModCollectionSourceState::Initialized(checkpoint.clone())
                                }
                                None => ModCollectionSourceState::Lazy,
                            };
                        let owner_provider = self
                            .entries
                            .get(&seat.presentation_index)
                            .and_then(|entries| entries.get(source_id.as_str()))
                            .map(|entry| entry.owner_provider.clone())
                            .unwrap_or_default();
                        ModCollectionSourceRow {
                            source_id: source_id.clone(),
                            owner_provider,
                            owner_generation: owner_generations
                                .get(source_id.as_str())
                                .copied()
                                .unwrap_or(0),
                            state,
                        }
                    })
                    .collect();
                ModCollectionSeatRow {
                    seat_index: seat.seat_index,
                    client_slot: seat.client_slot,
                    client_generation: seat.client_generation,
                    viewer: seat.viewer.clone(),
                    sources,
                }
            })
            .collect();
        Ok(ModCollectionCheckpoint {
            version: 1,
            seats: seat_rows,
        })
    }

    /// Validate a decoded collection checkpoint (`restoreCheckpoint`
    /// in TS, shape legs only): version literal 1, every viewing
    /// seat present once, client identity, and per-seat source
    /// coverage.
    pub fn validate_collection_restore(
        checkpoint: &ModCollectionCheckpoint,
        seats: &[ModViewingSeat],
        source_ids: &[String],
    ) -> Result<(), String> {
        if checkpoint.version != 1 {
            return Err("Invalid component client checkpoint".to_string());
        }
        if checkpoint.seats.len() != seats.len() {
            return Err("required viewing seat state is missing".to_string());
        }
        let mut seen: HashSet<u32> = HashSet::new();
        for row in &checkpoint.seats {
            let seat = seats
                .iter()
                .find(|seat| seat.seat_index == row.seat_index)
                .ok_or_else(|| "duplicate or missing component seat".to_string())?;
            if !seen.insert(row.seat_index) {
                return Err("duplicate or missing component seat".to_string());
            }
            if row.client_slot != seat.client_slot
                || row.client_generation != seat.client_generation
                || row.viewer != seat.viewer
            {
                return Err("component viewing client changed".to_string());
            }
            if row.sources.len() != source_ids.len() {
                return Err("required component client state is missing".to_string());
            }
            let mut owners: HashSet<&str> = HashSet::new();
            for source_row in &row.sources {
                if !source_ids.iter().any(|id| id == &source_row.source_id)
                    || !owners.insert(source_row.owner_provider.as_str())
                {
                    return Err("duplicate or missing component source".to_string());
                }
            }
        }
        Ok(())
    }

    /// Whether the collection is closed.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Close the collection (idempotent).
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.entries.clear();
        self.producer_pending.clear();
    }
}

impl Default for ApplicationModPresentations {
    fn default() -> Self {
        Self::new()
    }
}

/// HUD color identity kernel re-export (TS `(1,1,1,1)` in mod-presentation).
pub fn hud_color_identity(color: [f64; 4]) -> bool {
    scores::hud_color_identity((color[0], color[1], color[2], color[3]))
}

/// Empty effect frame kernel re-export (TS `empty` in mod-presentations).
pub fn effect_frame_empty(adm: usize, ops: usize, lights: usize, q3_lights: usize) -> bool {
    scores::effect_frame_empty(adm, ops, lights, q3_lights)
}

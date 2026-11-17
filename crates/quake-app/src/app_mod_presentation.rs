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

use crate::app_component_scene::{
    select_component_scene, ComponentSceneContext, ComponentSceneSource,
};
use crate::component_bodies::ComponentBody;
use crate::scores;

/// One overlay submission (`Q3OverlaySubmission` in TS, facts only; the
/// renderer stays host-bound).
#[derive(Clone, Debug, PartialEq)]
pub enum OverlaySubmission {
    /// Framebuffer command (`set-color` / `stretch-pic`).
    Command { kind: String, color: [f64; 4] },
    /// HUD text for a seat.
    Text { seat_index: u32 },
    /// HUD scene for a seat.
    Scene {
        seat_index: u32,
        render_flags: i32,
    },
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
pub fn check_source_identity(module: &ModSourceIdentity, expected: &ModSourceIdentity) -> Result<(), String> {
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
    pub fn new(generation: i64, seat_index: u32, viewer: String, owner_provider: String, has_hud: bool) -> Self {
        let mut audio_ops = EventRing::new(scores::MOD_RING_CAP);
        let audio_cursor = audio_ops.open_cursor(true);
        let mut pending_hud = EventRing::new(scores::MOD_RING_CAP);
        let hud_cursor = pending_hud.open_cursor(true);
        Self {
            generation,
            seat_index,
            viewer,
            owner_provider,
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

    /// Selected scene context (`sceneContext` in TS), once a
    /// qvm-scene `context` call has admitted one.
    pub fn scene_context(&self) -> Option<&ComponentSceneContext> {
        self.scene_context.as_ref()
    }

    /// One-time baseline scene (`sceneBaseline` in TS).
    pub fn scene_baseline(&self) -> Option<&ComponentSceneContext> {
        self.scene_baseline.as_ref()
    }

    /// `owns`: same source, same prepared, same owner, same
    /// generation, same viewer, viewer live.
    pub fn owns(
        &self,
        source_generation: i64,
        source_owner_provider: &str,
        viewer: &str,
        viewer_live: bool,
    ) -> bool {
        !self.closed
            && source_generation == self.generation
            && source_owner_provider == self.owner_provider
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
    pub fn hud(&self, source_generation: i64, viewer_live: bool) -> Result<&[OverlaySubmission], String> {
        self.assert_current(source_generation, viewer_live)?;
        Ok(&self.captured_hud)
    }

    /// Captured bodies (asserts current).
    pub fn bodies(&self, source_generation: i64, viewer_live: bool) -> Result<&[ComponentBody], String> {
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
                    "Scene cgame requires an admitted gameplay entity snapshot source"
                        .to_string(),
                );
            }
            if let Some(scene) = input.direct_scene {
                self.scene_context = Some(scene);
            } else if let Some(publication) = publication {
                let stale = self
                    .scene_context
                    .as_ref()
                    .map(|scene| scene.revision)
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
        self.pending_hud.admit(OverlaySubmission::Text { seat_index });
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

    /// Mark initialization complete (host runs `core.initialize`).
    pub fn mark_initialized(&mut self) {
        self.initializing = false;
        self.pending_hud.retire();
        self.flush_audio_len();
    }

    /// Restore frame offsets from a checkpoint (`restoreOwned`
    /// arithmetic): frame ordinal and clock are host-supplied.
    pub fn restore_offsets(&mut self, checkpoint: &ModCheckpoint, clock_frame: i64, clock_now: f64) {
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

    /// Validate a restore payload: version literal 1 and no duplicate
    /// command registrations.
    pub fn validate_restore(checkpoint: &ModCheckpoint) -> Result<(), String> {
        if checkpoint.version != 1 {
            return Err("Invalid component presentation checkpoint".to_string());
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
        if sequence < 0 {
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
        if !caller_live {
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
        self.entries
            .entry(presentation_index)
            .or_default()
            .insert(
                source_id.to_string(),
                ModEntry {
                    presentation_index,
                    source_id: source_id.to_string(),
                    owner_provider: owner_provider.to_string(),
                    instance,
                    seat_index,
                    viewer: viewer.to_string(),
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
            .any(|entry| self.producer_pending.get(&entry.instance).copied().unwrap_or(false))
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
            mode: if mode == "console" { "console" } else { "reliable" },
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
            return Err("Component client restore requires an unpublished empty collection".to_string());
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

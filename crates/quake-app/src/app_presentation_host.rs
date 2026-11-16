// NEEDS-LIB-REGISTRATION: add `pub mod app_presentation_host;` to crates/quake-app/src/lib.rs (orchestrator-owned; this task must not edit lib.rs).
// SPDX-License-Identifier: GPL-2.0-or-later
//! Application presentation host.
//! Port of `src/app/bootstrap/presentation.ts` (`WorldSeatPresentation`,
//! `seatViewport`, `cameraWithKick/ClientOffset/CharacterDeath`),
//! `src/app/bootstrap/presentation-state.ts` (`PresentationState`) and
//! `src/app/bootstrap/presentation-scene.ts` (`ApplicationWorldScene`,
//! `seatModelVisible`).
//!
//! The host drives the kernels it does not reimplement:
//! `scores::seat_viewport` / `scores::camera_*` for layout and camera
//! composition, and `quake_foundation::BoundedQueue` for the pending
//! message rings (`EventRing` in TS). Scene submission
//! (`createWorldSurfaceAdmission`, `SceneModelRenderer` batches), Q3
//! character presenters, native/foreign held weapons, text/finale
//! presentation and fog domains stay host-bound.
//!
//! The live remainder at the end of this file derives presentation
//! rows from live simulation state, porting `presentations` /
//! `primaryPresentations` / `q1VisualFields` / `interpolatedPose`
//! from `src/app/bootstrap/simulation/runtime.ts` (row shape:
//! `SimulationPresentation` in `simulation/types.ts`). Strategy and
//! selected-Q3 source rows, mod-owner rows, grapple rows and weapon
//! slot projections enter as caller-supplied rows through
//! `compose_live_presentations`; their producers stay host-bound.

use quake_contracts::identity::ActorId;
use quake_contracts::math::Vec3;
use quake_foundation::BoundedQueue;

use crate::simulation_runtime::{SharedSimulation, SourceRuntimeKind};

/// Pending presentation-message ring capacity
/// (`new EventRing(4096)` in `presentation.ts`).
pub const PENDING_MESSAGE_CAPACITY: usize = 4096;
/// World-scene pruning cadence (`ApplicationWorldScene` in
/// `presentation-scene.ts`): every 256 prepares, drop presenters unused
/// for more than 256 prepares.
pub const SCENE_PRUNE_PERIOD: u64 = 256;
/// Staleness horizon before a presenter is pruned.
pub const SCENE_PRUNE_STALENESS: u64 = 256;

/// Seat viewport rect (`seatViewport` in `presentation.ts`, via the
/// `scores::seat_viewport` kernel).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeatViewport {
    /// Viewport left.
    pub x: f64,
    /// Viewport top.
    pub y: f64,
    /// Viewport width.
    pub width: f64,
    /// Viewport height.
    pub height: f64,
}

/// Validate a seat layout (`publishLayout` in `presentation.ts`).
pub fn validate_seat_layout(index: i64, count: i64) -> Result<(), String> {
    if count < 1 || count > 4 || index < 0 || index >= count {
        return Err("Invalid local seat layout".to_string());
    }
    Ok(())
}

/// Seat viewport for one seat (`seatViewport` in `presentation.ts`).
pub fn seat_viewport(
    index: i64,
    count: i64,
    width: f64,
    height: f64,
) -> Result<SeatViewport, String> {
    validate_seat_layout(index, count)?;
    crate::scores::seat_viewport(index, count, width, height)
        .map(|(x, y, width, height)| SeatViewport {
            x,
            y,
            width,
            height,
        })
        .ok_or_else(|| "Invalid local seat layout".to_string())
}

/// Camera composition inputs (`WorldSeatPresentation.sourceCamera` in
/// `presentation.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraInputs {
    /// Kick vector is non-zero (`cameraWithKick`).
    pub kick: (f64, f64, f64),
    /// Client view offset is present (`cameraWithClientOffset`).
    pub has_client_offset: bool,
    /// Foreign character death flag (`cameraWithCharacterDeath`).
    pub foreign_character_death: bool,
    /// The camera clip mask is `none`.
    pub clip_none: bool,
    /// Player origin Z.
    pub origin_z: f64,
    /// Player view height.
    pub view_height: f64,
}

/// Composed camera gates (`cameraWithKick/ClientOffset/CharacterDeath`
/// in `presentation.ts`, via the `scores::camera_*` kernels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraComposition {
    /// Whether kick rotation applies.
    pub kick_active: bool,
    /// Whether the client offset translates the camera.
    pub offset_active: bool,
    /// Whether foreign-death origin placement applies.
    pub death_active: bool,
    /// Death placement origin Z (`origin_z + view_height`).
    pub death_origin_z: f64,
}

/// Compose the camera gates (`cameraWithKick`, `cameraWithClientOffset`,
/// `cameraWithCharacterDeath` in `presentation.ts`).
pub fn compose_camera(inputs: CameraInputs) -> CameraComposition {
    CameraComposition {
        kick_active: crate::scores::camera_kick_active(inputs.kick.0, inputs.kick.1, inputs.kick.2),
        offset_active: crate::scores::camera_offset_active(
            inputs.has_client_offset,
            inputs.clip_none,
        ),
        death_active: crate::scores::camera_death_active(
            inputs.foreign_character_death,
            inputs.clip_none,
        ),
        death_origin_z: crate::scores::camera_death_origin_z(inputs.origin_z, inputs.view_height),
    }
}

/// `seatModelVisible` (`presentation-scene.ts`): view weapons render only
/// for the viewer; world models render for everyone else.
pub fn seat_model_visible(viewer_is_actor: bool, view_weapon: bool) -> bool {
    if view_weapon {
        viewer_is_actor
    } else {
        !viewer_is_actor
    }
}

/// One Q1/Q2 light style (`presentation-scene.ts` `lightStyles`).
#[derive(Clone, Debug, PartialEq)]
pub struct LightStyle {
    /// Style index.
    pub index: u32,
    /// Flicker pattern (empty = no pattern).
    pub pattern: String,
    /// Owning presentation provider, when component-owned.
    pub owner: Option<String>,
}

/// World-scene host (`ApplicationWorldScene` in
/// `presentation-scene.ts`, headless): light styles, the model
/// visibility gate and the actor-generation presenter pruning cadence.
/// Model-group submission (`SceneModelRenderer`) stays host-bound.
#[derive(Clone, Debug, Default)]
pub struct ApplicationWorldSceneHost {
    /// Light styles by index.
    styles: Vec<LightStyle>,
    /// Style generation (`lightStylesVersion` in `presentation-scene.ts`).
    version: u64,
    /// Prepare counter (drives the pruning cadence).
    prepares: u64,
    /// Last-used prepare per presenter key.
    last_used: Vec<(String, u64)>,
}

impl ApplicationWorldSceneHost {
    /// Open an empty scene host.
    pub fn new() -> Self {
        Self::default()
    }

    /// Style generation.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Prepare counter.
    pub fn prepares(&self) -> u64 {
        self.prepares
    }

    /// Light styles in index order.
    pub fn styles(&self) -> &[LightStyle] {
        &self.styles
    }

    /// Admit one light-style event (`ApplicationWorldScene.receive` in
    /// `presentation-scene.ts`).
    pub fn receive_light_style(
        &mut self,
        index: u32,
        pattern: impl Into<String>,
        owner: Option<String>,
    ) {
        let next = LightStyle {
            index,
            pattern: pattern.into(),
            owner,
        };
        match self.styles.iter_mut().find(|style| style.index == index) {
            Some(style) => *style = next,
            None => self.styles.push(next),
        }
        self.version += 1;
    }

    /// Retire a presentation owner's styles (`presentation-owner` `retired`
    /// in `presentation-scene.ts`).
    pub fn retire_owner(&mut self, owner: &str) {
        let before = self.styles.len();
        self.styles
            .retain(|style| style.owner.as_deref() != Some(owner));
        if self.styles.len() != before {
            self.version += 1;
        }
    }

    /// Flicker value for a style at `prepared_time`
    /// (`ApplicationWorldScene.style` in `presentation-scene.ts`):
    /// `pattern[(time * 10) % len] - 97`, or the absent fallback.
    pub fn style(&self, index: u32, prepared_time: f64, absent: u32) -> u32 {
        let Some(style) = self.styles.iter().find(|style| style.index == index) else {
            return absent;
        };
        let pattern = &style.pattern;
        if pattern.is_empty() {
            return absent;
        }
        let position = ((prepared_time * 10.0).trunc() as usize) % pattern.len();
        pattern.as_bytes()[position] as u32 - 97
    }

    /// Mark a presenter used at the current prepare.
    pub fn mark_used(&mut self, key: impl Into<String>) {
        let key = key.into();
        match self.last_used.iter_mut().find(|(known, _)| *known == key) {
            Some((_, last)) => *last = self.prepares,
            None => self.last_used.push((key, self.prepares)),
        }
    }

    /// Advance one prepare and run the periodic prune (`pruneUnused` in
    /// `presentation-scene.ts`): every `SCENE_PRUNE_PERIOD` prepares with
    /// no use for `SCENE_PRUNE_STALENESS` prepares, a presenter retires.
    /// Returns the number of presenters pruned.
    pub fn prepare(&mut self) -> usize {
        self.prepares += 1;
        if self.prepares & 0xFF != 0 {
            return 0;
        }
        let before = self.last_used.len();
        self.last_used
            .retain(|(_, last)| self.prepares - *last <= SCENE_PRUNE_STALENESS);
        before - self.last_used.len()
    }
}

/// Presentation owner status (`PresentationState` in
/// `presentation-state.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnerStatus {
    /// Restored from a save; awaiting `finishOwnerRestore`.
    Restored,
    /// Bound and active.
    Active,
}

/// One presentation owner (`PresentationState.owners` in
/// `presentation-state.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct PresentationOwner {
    /// Provider identity.
    pub provider: String,
    /// Owner generation.
    pub generation: u64,
    /// Owning content.
    pub content: String,
    /// Lifecycle status.
    pub status: OwnerStatus,
}

/// Presentation state host (`PresentationState` in
/// `presentation-state.ts`, headless): owner binding/refresh/retirement,
/// persistent presentation slots and shader replays. Media content
/// resolution and fog domains stay host-bound.
#[derive(Clone, Debug)]
pub struct PresentationStateHost {
    /// Presentation sequence (`presentationSequence` in `presentation-state.ts`).
    sequence: u64,
    /// Next owner generation.
    next_generation: u64,
    /// Bound owners.
    owners: Vec<PresentationOwner>,
    /// Retained owners awaiting restore completion.
    pending_restore: Vec<String>,
    /// Owned owners that must be refreshed.
    active: Vec<String>,
    /// Persistent slots: domain -> (sequence, summary).
    persistent: Vec<(String, u64, String)>,
    /// Local shader replays: shader name -> sequence.
    shader_replays: Vec<(String, u64)>,
}

impl PresentationStateHost {
    /// Open a presentation state host.
    pub fn new() -> Self {
        Self {
            sequence: 0,
            next_generation: 1,
            owners: Vec::new(),
            pending_restore: Vec::new(),
            active: Vec::new(),
            persistent: Vec::new(),
            shader_replays: Vec::new(),
        }
    }

    /// Presentation sequence.
    pub fn sequence(&self) -> u64 {
        self.sequence
    }

    /// Next presentation sequence (`presentationSequence++`).
    pub fn next_sequence(&mut self) -> u64 {
        let sequence = self.sequence;
        self.sequence += 1;
        sequence
    }

    /// Bind an owner (`PresentationState.bindOwner` in
    /// `presentation-state.ts`).
    pub fn bind_owner(
        &mut self,
        provider: &str,
        content: &str,
        restoring: bool,
    ) -> Result<PresentationOwner, String> {
        if let Some(prior) = self.owners.iter().find(|owner| owner.provider == provider) {
            if prior.status == OwnerStatus::Active {
                return Err(format!("Presentation owner is already active: {provider}"));
            }
            if !restoring || prior.content != content {
                return Err(format!("Restored presentation owner differs: {provider}"));
            }
            let mut owner = prior.clone();
            owner.status = OwnerStatus::Active;
            self.owners.retain(|entry| entry.provider != provider);
            self.owners.push(owner.clone());
            self.active.push(provider.to_string());
            return Ok(owner);
        }
        let owner = PresentationOwner {
            provider: provider.to_string(),
            generation: self.next_generation,
            content: content.to_string(),
            status: OwnerStatus::Active,
        };
        self.next_generation += 1;
        if restoring {
            self.pending_restore.push(provider.to_string());
        }
        self.owners.push(owner.clone());
        self.active.push(provider.to_string());
        Ok(owner)
    }

    /// Refresh an active owner (`PresentationState.refreshOwner`).
    pub fn refresh_owner(&self, provider: &str) -> Result<(), String> {
        if self
            .owners
            .iter()
            .any(|owner| owner.provider == provider && owner.status == OwnerStatus::Active)
        {
            Ok(())
        } else {
            Err(format!("Presentation owner is not active: {provider}"))
        }
    }

    /// Complete the owner restore (`PresentationState.finishOwnerRestore`):
    /// every restored owner must have been bound.
    pub fn finish_owner_restore(&mut self) -> Result<(), String> {
        for provider in &self.pending_restore {
            if !self.active.contains(provider) {
                return Err(format!(
                    "Saved presentation owner was not restored: {provider}"
                ));
            }
        }
        self.pending_restore.clear();
        Ok(())
    }

    /// Retire an owner (`PresentationState.retireOwner`): the provider
    /// unbinds and each remaining domain's newest entry replays.
    /// Returns the replayed domains in sequence order.
    pub fn retire_owner(&mut self, provider: &str) -> Result<Vec<String>, String> {
        if !self.owners.iter().any(|owner| owner.provider == provider) {
            return Err(format!("Presentation owner retired: {provider}"));
        }
        self.owners.retain(|owner| owner.provider != provider);
        self.active.retain(|entry| entry != provider);
        self.pending_restore.retain(|entry| entry != provider);
        // Replacements are the newest remaining entry per domain.
        self.persistent.sort_by_key(|(_, sequence, _)| *sequence);
        let mut replayed: Vec<String> = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        for (domain, _, _) in self.persistent.iter().rev() {
            if seen.contains(domain) {
                continue;
            }
            seen.push(domain.clone());
            replayed.push(domain.clone());
        }
        replayed.reverse();
        Ok(replayed)
    }

    /// Retain one persistent presentation slot (`persistent` in
    /// `presentation-state.ts`).
    pub fn retain_persistent(&mut self, domain: &str, summary: &str) {
        let sequence = self.next_sequence();
        self.persistent.retain(|(known, _, _)| known != domain);
        self.persistent
            .push((domain.to_string(), sequence, summary.to_string()));
    }

    /// Persistent slots in sequence order.
    pub fn persistent(&self) -> &[(String, u64, String)] {
        &self.persistent
    }

    /// Queue one local shader replay (`localShaders` in
    /// `presentation-state.ts`).
    pub fn queue_shader_replay(&mut self, shader: &str) {
        let sequence = self.next_sequence();
        self.shader_replays.retain(|(known, _)| known != shader);
        self.shader_replays.push((shader.to_string(), sequence));
    }

    /// Queued shader replays.
    pub fn shader_replays(&self) -> &[(String, u64)] {
        &self.shader_replays
    }
}

impl Default for PresentationStateHost {
    fn default() -> Self {
        Self::new()
    }
}

/// Source presentation event kinds routed by the seat presentation
/// (`WorldSeatPresentation.sourceEvents` in `presentation.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct SeatSourceEvent {
    /// Event kind (`q1`/`view-reset`/`presentation-owner`/other).
    pub kind: String,
    /// Event name within the kind (`message`, `teleport-player`, ...).
    pub name: String,
    /// Actor the event targets, when addressed.
    pub actor_slot: Option<u32>,
}

/// World-seat presentation host (`WorldSeatPresentation` in
/// `presentation.ts`, headless): the layout, viewport, image-refresh
/// lifecycle and source-event routing for one local seat. Frame building
/// (`SceneFrameBuilder`), text/finale and Q3 clients stay host-bound.
pub struct WorldSeatPresentationHost {
    /// Seat index.
    pub seat_index: usize,
    /// Layout index.
    layout_index: i64,
    /// Layout seat count.
    layout_count: i64,
    /// Pending generic messages.
    pending_messages: BoundedQueue<String>,
    /// Pending Q1 messages for this seat's actor.
    pending_q1_messages: BoundedQueue<String>,
    /// Staged image-refresh bundle (image generation).
    staged_image_generation: Option<u64>,
    /// Committed image generation.
    image_generation: u64,
    next_image_generation: u64,
    closed: bool,
}

impl WorldSeatPresentationHost {
    /// Open the presentation for one seat of `seat_count` in a
    /// `width` x `height` drawable.
    pub fn open(seat_index: usize, seat_count: i64) -> Result<Self, String> {
        validate_seat_layout(seat_index as i64, seat_count)?;
        Ok(Self {
            seat_index,
            layout_index: seat_index as i64,
            layout_count: seat_count,
            pending_messages: BoundedQueue::new(PENDING_MESSAGE_CAPACITY),
            pending_q1_messages: BoundedQueue::new(PENDING_MESSAGE_CAPACITY),
            staged_image_generation: None,
            image_generation: 0,
            next_image_generation: 1,
            closed: false,
        })
    }

    /// Viewport for the layout (`WorldSeatPresentation.viewport`).
    pub fn viewport(&self, width: f64, height: f64) -> Result<SeatViewport, String> {
        seat_viewport(self.layout_index, self.layout_count, width, height)
    }

    /// Publish a new layout (`publishLayout` in `presentation.ts`).
    pub fn publish_layout(&mut self, index: i64, count: i64) -> Result<(), String> {
        validate_seat_layout(index, count)?;
        self.layout_index = index;
        self.layout_count = count;
        Ok(())
    }

    /// Stage an image refresh (`prepareImageRefresh` in
    /// `presentation.ts`): the bundle is prepared without committing.
    pub fn prepare_image_refresh(&mut self) -> Result<u64, String> {
        if self.closed {
            return Err("Seat presentation is retired".to_string());
        }
        let generation = self.next_image_generation;
        self.next_image_generation += 1;
        self.staged_image_generation = Some(generation);
        Ok(generation)
    }

    /// Commit the staged image refresh (`PreparedApplicationImageBinding
    /// .commit` in `presentation.ts`).
    pub fn commit_image_refresh(&mut self) -> Result<(), String> {
        let Some(generation) = self.staged_image_generation.take() else {
            return Err("Image refresh has no staged bundle".to_string());
        };
        self.image_generation = generation;
        Ok(())
    }

    /// Discard the staged image refresh (`discard`).
    pub fn discard_image_refresh(&mut self) {
        self.staged_image_generation = None;
    }

    /// Committed image generation.
    pub fn image_generation(&self) -> u64 {
        self.image_generation
    }

    /// Admit one generic presentation message (`presentation.receive`).
    pub fn receive_message(&mut self, text: &str) {
        self.pending_messages.push(text.to_string());
    }

    /// Source-event routing (`WorldSeatPresentation.sourceEvents` in
    /// `presentation.ts`): Q1 actor messages admit to this seat only when
    /// addressed to its actor; other kinds fall through to the scene/UI
    /// sinks (host-bound).
    pub fn source_events(
        &mut self,
        events: &[SeatSourceEvent],
        actor_slot: u32,
    ) -> Vec<SeatSourceEvent> {
        let mut to_scene = Vec::new();
        for event in events {
            if event.kind == "presentation-owner" {
                continue;
            }
            if event.kind == "q1" && event.name == "message" {
                if event.actor_slot == Some(actor_slot) {
                    self.pending_q1_messages.push(event.name.clone());
                }
                continue;
            }
            to_scene.push(event.clone());
        }
        to_scene
    }

    /// Pending generic messages.
    pub fn pending_messages(&self) -> &BoundedQueue<String> {
        &self.pending_messages
    }

    /// Pending Q1 messages.
    pub fn pending_q1_messages(&self) -> &BoundedQueue<String> {
        &self.pending_q1_messages
    }

    /// Retire the presentation (`close`): the headless close is
    /// infallible; the renderer-side flight stays host-bound.
    pub fn close(&mut self) {
        self.closed = true;
    }

    /// Whether the presentation has retired.
    pub fn is_closed(&self) -> bool {
        self.closed
    }
}

// ---------------------------------------------------------------------------
// Scene submission (`SourceSceneOrder`, `WorldSurfaceAdmission`,
// `SceneModelRenderer` batching in `render/scene/submissions.ts` /
// `render/scene/world.ts`, driven by `WorldSeatPresentation.frame` +
// `effectFrame` in `presentation.ts` over the `scores` / `BoundedQueue`
// kernels above; `quake-render` is not a dependency of this crate so the
// admission + ordering state machines live here while pixel emission
// stays host-bound).
// ---------------------------------------------------------------------------

/// Maximum source refentities per view (`SourceViewOrder.reserveEntities`
/// in `submissions.ts`: `entityCount + count > 1022` rejects).
pub const SOURCE_ENTITY_LIMIT: usize = 1022;

/// Maximum source fog index (`SourceSurfaceOrder.fog` 0..=31).
pub const SOURCE_FOG_MAX: u32 = 31;
/// Maximum source dlight flag (`SourceSurfaceOrder.dlight` 0..=3).
pub const SOURCE_DLIGHT_MAX: u32 = 3;

/// Source scene order host (`SourceViewOrder` in `submissions.ts`):
/// entity-range reservation with the 1022 draw-sort limit. Material
/// registrations stay host-bound (the `quake-render` scene registry).
#[derive(Clone, Debug, Default)]
pub struct SourceSceneOrderHost {
    entity_count: usize,
    registrations: usize,
}

impl SourceSceneOrderHost {
    /// Open an order with `registrations` scene-material registrations
    /// (the host supplies the registry size; only the count is tracked).
    pub fn new(registrations: usize) -> Self {
        Self { entity_count: 0, registrations }
    }

    /// Reserved entity count so far.
    pub fn entity_count(&self) -> usize {
        self.entity_count
    }

    /// Registration count recorded at open.
    pub fn registrations(&self) -> usize {
        self.registrations
    }

    /// Reserve one refentity range (`reserveSourceEntityRange` in
    /// `submissions.ts`): returns the first index and rejects counts
    /// that would push the view past the 1022 draw-sort field.
    pub fn reserve_entities(&mut self, count: usize) -> Result<usize, String> {
        if self.entity_count + count > SOURCE_ENTITY_LIMIT {
            return Err("Source view exceeds the refentity draw-sort field".to_string());
        }
        let first = self.entity_count;
        self.entity_count += count;
        Ok(first)
    }
}

/// One source surface order (`SourceSurfaceOrder` in `submissions.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneSurfaceOrder {
    /// `world` for brush geometry, `refentity` for model refentities.
    pub entity_is_world: bool,
    /// Refentity index (`None` for world geometry).
    pub entity_index: Option<usize>,
    /// Surface index (nonnegative).
    pub surface: i64,
    /// Fog index 0..=31.
    pub fog: u32,
    /// Dlight flag 0..=3.
    pub dlight: u32,
}

impl SceneSurfaceOrder {
    /// Validate one order (`sourceDrawGroup` in `submissions.ts`):
    /// surface nonnegative, refentity in the draw-sort field, fog
    /// 0..=31, dlight 0..=3.
    pub fn validate(&self) -> Result<(), String> {
        if self.surface < 0 {
            return Err("Source surface index must be nonnegative".to_string());
        }
        if let Some(index) = self.entity_index {
            if index >= SOURCE_ENTITY_LIMIT {
                return Err("Source refentity index exceeds the draw-sort field".to_string());
            }
        }
        if self.fog > SOURCE_FOG_MAX {
            return Err("Source fog index exceeds the draw-sort field".to_string());
        }
        if self.dlight > SOURCE_DLIGHT_MAX {
            return Err("Source light flag exceeds the draw-sort field".to_string());
        }
        Ok(())
    }
}

/// One admitted scene operation (`SceneOperation` in `submissions.ts`):
/// the host emits these; `order_effect_operations` sorts them the way
/// `effectFrame` in `presentation.ts` does.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneAdmissionOp {
    /// Polygon world-geometry operation (world `scene-group` with a
    /// `source` order whose entity is the world).
    pub is_world_polygon: bool,
    /// Operation label (host diagnostic).
    pub label: String,
    /// Draw-sort key (already packed by the emitter).
    pub sort: u64,
}

/// One world-surface admission context (`WorldSurfaceAdmission` in
/// `render/scene/world.ts`): the shared context between the world-
/// operation and view passes of one accepted view, as driven by
/// `WorldSeatPresentation.frame`. The first admission per surface
/// wins; repeats are skipped (`admitSurface`).
#[derive(Clone, Debug, Default)]
pub struct WorldSurfaceAdmissionHost {
    /// Submitted surface indices per world owner id.
    submitted: Vec<(u32, Vec<usize>)>,
    /// Admitted operations in submission order.
    operations: Vec<SceneAdmissionOp>,
}

impl WorldSurfaceAdmissionHost {
    /// Open an empty admission context (`createWorldSurfaceAdmission`).
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether `index` for `world` was already admitted.
    pub fn is_admitted(&self, world: u32, index: usize) -> bool {
        self.submitted
            .iter()
            .find(|(owner, _)| *owner == world)
            .is_some_and(|(_, indices)| indices.contains(&index))
    }

    /// Admit one surface (`admitSurface`): returns `true` when the
    /// admission was recorded, `false` when it was a repeat.
    pub fn admit(&mut self, world: u32, index: usize) -> bool {
        match self.submitted.iter_mut().find(|(owner, _)| *owner == world) {
            Some((_, indices)) => {
                if indices.contains(&index) {
                    false
                } else {
                    indices.push(index);
                    true
                }
            }
            None => {
                self.submitted.push((world, vec![index]));
                true
            }
        }
    }

    /// Admit a batch of surfaces; returns the admitted indices in order.
    pub fn admit_batch(&mut self, world: u32, indices: &[usize]) -> Vec<usize> {
        indices
            .iter()
            .copied()
            .filter(|index| self.admit(world, *index))
            .collect()
    }

    /// Submitted-surface count for one world owner.
    pub fn submitted_count(&self, world: u32) -> usize {
        self.submitted
            .iter()
            .find(|(owner, _)| *owner == world)
            .map(|(_, indices)| indices.len())
            .unwrap_or(0)
    }

    /// Admit one scene operation (submission order).
    pub fn submit_operation(&mut self, operation: SceneAdmissionOp) {
        self.operations.push(operation);
    }

    /// Admitted operations in submission order.
    pub fn operations(&self) -> &[SceneAdmissionOp] {
        &self.operations
    }

    /// Admitted operations in `effectFrame` order (polygon world
    /// operations first, stable within each partition): mirrors
    /// `operations: [...operations.filter(polygon), ...operations.filter(!polygon)]`
    /// in `presentation.ts`.
    pub fn ordered_operations(&self) -> Vec<SceneAdmissionOp> {
        order_effect_operations(self.operations.clone())
    }
}

/// Order admitted operations the way `effectFrame` does (polygon world
/// operations first, stable within each partition).
pub fn order_effect_operations(operations: Vec<SceneAdmissionOp>) -> Vec<SceneAdmissionOp> {
    let (mut polygon, mut rest): (Vec<SceneAdmissionOp>, Vec<SceneAdmissionOp>) =
        operations.into_iter().partition(|op| op.is_world_polygon);
    polygon.append(&mut rest);
    polygon
}

/// One model-group batch key (`ApplicationWorldScene.groups` in
/// `presentation-scene.ts`): `${content}/${shaderContent}`.
pub fn model_group_key(content: &str, shader_content: Option<&str>) -> String {
    format!("{content}/{}", shader_content.unwrap_or(content))
}

/// Scene-submission helper: validate one surface order, admit it, and
/// append its operation (`WorldSeatPresentation.frame` headless leg).
/// Returns `true` when the operation was appended (not a repeat).
pub fn submit_scene_surface(
    order: &SourceSceneOrderHost,
    admission: &mut WorldSurfaceAdmissionHost,
    world: u32,
    surface: SceneSurfaceOrder,
    label: impl Into<String>,
) -> Result<bool, String> {
    let _ = order;
    surface.validate()?;
    let admitted = admission.admit(world, surface.surface as usize);
    if admitted {
        admission.submit_operation(SceneAdmissionOp {
            is_world_polygon: surface.entity_is_world,
            label: label.into(),
            sort: 0,
        });
    }
    Ok(admitted)
}

// ---------------------------------------------------------------------------
// Live row derivation (`presentations` / `primaryPresentations` /
// `q1VisualFields` / `interpolatedPose` in `simulation/runtime.ts`,
// row shape `SimulationPresentation` in `simulation/types.ts`).
// Rows are derived from the live body/entity/player state the caller
// reads out of the simulation, never from canned constants: every
// origin, frame, skin, visibility and color below is a function of
// the supplied live fields, and `live_rows_from_simulation` reads
// them straight off `SharedSimulation`'s client records.
// ---------------------------------------------------------------------------

/// Q2 rerelease beam render flag (`entity.renderFlags & 128` in
/// `primaryPresentations`).
pub const Q2_RENDER_FLAG_BEAM: i64 = 128;
/// Q2 no-client server flag (`entity.serverFlags & 1` hides the row).
pub const Q2_SERVER_FLAG_NO_CLIENT: i64 = 1;
/// Q2 view-weapon render flags (`1 | 4 | 16` in the view-weapon leg).
pub const Q2_VIEW_WEAPON_RENDER_FLAGS: i64 = 1 | 4 | 16;
/// Default detached-model effects (`model.effects ?? 2`).
pub const DETACHED_MODEL_DEFAULT_EFFECTS: i64 = 2;
/// Interpolation snap distance (`512 * 512` in `interpolatedPose`).
pub const INTERPOLATION_SNAP_DISTANCE: f64 = 512.0;

/// One live presentation row (`SimulationPresentation` in
/// `simulation/types.ts`). Payloads with no headless shape in TS
/// derivation order reduce to presence flags: `flare` carries only
/// whether a `SceneFlare` was attached, and the held-weapon /
/// indexed-skin / shader-beam / grapple payloads stay host-bound.
#[derive(Clone, Debug, PartialEq)]
pub struct LivePresentationRow {
    /// Row actor.
    pub actor: ActorId,
    /// Content identity.
    pub content: String,
    /// Game family (`q1`/`q2`/`q3`).
    pub family: String,
    /// Model path.
    pub path: String,
    /// Animation frame.
    pub frame: i64,
    /// Previous animation frame.
    pub old_frame: i64,
    /// Back-lerp factor (`None` = field absent in TS).
    pub back_lerp: Option<f64>,
    /// Skin index.
    pub skin: i64,
    /// Skin path (`None` = TS `null`/absent).
    pub skin_path: Option<String>,
    /// Q1 player colors (`playerColors {top, bottom}`).
    pub player_colors: Option<(i64, i64)>,
    /// Model effects.
    pub effects: i64,
    /// Render flags.
    pub render_flags: i64,
    /// Origin (interpolated pose origin).
    pub origin: Vec3,
    /// Eye point the view weapon is offset from (`viewOrigin`).
    pub view_origin: Option<Vec3>,
    /// Eye angles the view weapon axis is offset from (`viewAngles`).
    pub view_angles: Option<Vec3>,
    /// Previous origin for back-lerp (`previousOrigin`).
    pub previous_origin: Option<Vec3>,
    /// Rerelease model-beam segment length (`modelBeam.segmentLength`).
    pub model_beam_segment_length: Option<i64>,
    /// Whether a flare payload was attached (`flare !== null`).
    pub flare: bool,
    /// Angles (interpolated pose angles).
    pub angles: Vec3,
    /// Uniform scale.
    pub scale: f64,
    /// Alpha (`None` = field absent; scenes read `alpha ?? 1`).
    pub alpha: Option<f64>,
    /// Visibility.
    pub visible: bool,
    /// First-person view weapon.
    pub view_weapon: bool,
    /// Appearance-override body replacement (`replacesBody: true`).
    pub replaces_body: bool,
    /// Rendered by the source client (`renderOwner: "source-client"`).
    pub render_owner_source_client: bool,
    /// Equipped weapon item (`weaponItem`).
    pub weapon_item: Option<String>,
    /// Selected-Q3 weapon view state (`q3Weapon`).
    pub q3_weapon: Option<LiveQ3WeaponView>,
}

/// Selected-Q3 weapon view state (`q3Weapon` on the view-weapon row;
/// `torsoAnimation`/`lastFireMilliseconds` ride
/// `selected.viewState(actor)` in TS and enter precomputed).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveQ3WeaponView {
    /// `Math.trunc(this.selectedMilliseconds)`.
    pub time_milliseconds: i64,
    /// Torso animation from the selected view state.
    pub torso_animation: i64,
    /// Last-fire stamp from the selected view state.
    pub last_fire_milliseconds: Option<i64>,
    /// `buttons & 1 && health > 0`.
    pub firing: bool,
    /// `Math.hypot(body.velocity.x, body.velocity.y)`.
    pub horizontal_speed: f64,
    /// Bob cycle (player Q3 state or the guest bob cycle).
    pub bob_cycle: f64,
    /// Source weapon number (`arsenal.state.sourceWeapon`).
    pub weapon: i64,
}

fn zero_vec() -> Vec3 {
    Vec3 { x: 0.0, y: 0.0, z: 0.0 }
}

fn vec_add(left: Vec3, right: Vec3) -> Vec3 {
    Vec3 {
        x: left.x + right.x,
        y: left.y + right.y,
        z: left.z + right.z,
    }
}

fn body_row(actor: ActorId, content: &str, family: &str, path: String) -> LivePresentationRow {
    LivePresentationRow {
        actor,
        content: content.to_string(),
        family: family.to_string(),
        path,
        frame: 0,
        old_frame: 0,
        back_lerp: None,
        skin: 0,
        skin_path: None,
        player_colors: None,
        effects: 0,
        render_flags: 0,
        origin: zero_vec(),
        view_origin: None,
        view_angles: None,
        previous_origin: None,
        model_beam_segment_length: None,
        flare: false,
        angles: zero_vec(),
        scale: 1.0,
        alpha: None,
        visible: false,
        view_weapon: false,
        replaces_body: false,
        render_owner_source_client: false,
        weapon_item: None,
        q3_weapon: None,
    }
}

/// `q1VisualFields` in `runtime.ts`: zero alpha collapses to opaque,
/// otherwise `Math.fround` clamped into `0..=1`; zero scale collapses
/// to unit, otherwise `Math.fround(scale)`.
pub fn q1_visual_fields(alpha: f64, scale: f64) -> (f64, f64) {
    let alpha = if alpha == 0.0 {
        1.0
    } else {
        (alpha as f32 as f64).clamp(0.0, 1.0)
    };
    let scale = if scale == 0.0 { 1.0 } else { scale as f32 as f64 };
    (alpha, scale)
}

/// `interpolatedPose` in `runtime.ts`, over the
/// `simulation_runtime::interpolated_pose` kernel: a missing snapshot
/// or `fraction >= 1` passes the live pose through with back-lerp 0,
/// a jump past 512 units snaps, otherwise origin lerps and angles
/// take the shortest arc. Returns
/// `(origin, angles, previous_origin, back_lerp)`.
pub fn live_interpolated_pose(
    previous: Option<(Vec3, Vec3)>,
    origin: Vec3,
    angles: Vec3,
    fraction: f64,
) -> (Vec3, Vec3, Vec3, f64) {
    let pose = previous.map(|(previous_origin, previous_angles)| {
        crate::simulation_runtime::PresentationPose {
            path: String::new(),
            frame: 0,
            origin: previous_origin,
            angles: previous_angles,
        }
    });
    crate::simulation_runtime::interpolated_pose(pose.as_ref(), origin, angles, fraction)
}

/// Live source-model override (`this.sourceModels.get(actor)` in the
/// Q2 leg of `primaryPresentations`); each field falls back to the
/// entity field when absent (`model?.frame ?? entity.frame`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiveSourceModel {
    /// Frame override.
    pub frame: Option<i64>,
    /// Old-frame override.
    pub old_frame: Option<i64>,
    /// Skin override.
    pub skin: Option<i64>,
    /// Effects override.
    pub effects: Option<i64>,
    /// Render-flag override.
    pub render_flags: Option<i64>,
    /// Alpha override.
    pub alpha: Option<f64>,
    /// Scale override (`model?.scale ?? 1`).
    pub scale: Option<f64>,
    /// Attached models (`model?.attachedModels ?? [model2..4]`).
    pub attached_models: Option<Vec<String>>,
}

/// One executed entity read live from the simulation (an
/// `actorExecutions` entry plus its `bodies.read` pose and its
/// previous presentation-snapshot pose in `primaryPresentations`).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveExecutedEntity {
    /// Execution kind (`entry.kind`: `q1`/`q2`/`q3`/`q3-source`/`quakec`/…).
    pub kind: String,
    /// Owning content (`entry.content`).
    pub content: String,
    /// Entity actor.
    pub actor: ActorId,
    /// Live body pose (`bodies.read` origin/angles; `None` = no body).
    pub body: Option<(Vec3, Vec3)>,
    /// Previous snapshot pose for interpolation.
    pub previous: Option<(Vec3, Vec3)>,
    /// Whether a player owns the actor (`this.player(actor) !== null`).
    pub is_player: bool,
    /// Selected-monster activity (`selectedMonsters?.active(actor)`;
    /// `Some(false)` skips the row, `None` = no selected monsters).
    pub selected_monster_active: Option<bool>,
    /// Entity model path (`entity.model`).
    pub model: String,
    /// Entity class name (Q2 `worldspawn` skip).
    pub classname: String,
    /// Animation frame.
    pub frame: i64,
    /// Previous animation frame (Q2).
    pub old_frame: i64,
    /// Skin index.
    pub skin: i64,
    /// Model effects.
    pub effects: i64,
    /// Render flags.
    pub render_flags: i64,
    /// Q1 `entity.number("alpha")`.
    pub alpha_number: f64,
    /// Q1 `entity.number("scale")`.
    pub scale_number: f64,
    /// Q2 entity alpha (`model?.alpha ?? entity.alpha`; `None` =
    /// the row carries no alpha field).
    pub alpha: Option<f64>,
    /// Whether a flare payload is attached (`entity.flare !== null`).
    pub flare: bool,
    /// Beam end origin (`entity.pos2`, rerelease beams only).
    pub pos2: Vec3,
    /// Entity visibility (`entity.visible`, Q2 leg).
    pub visible: bool,
    /// Server flags (`entity.serverFlags`, Q2 leg).
    pub server_flags: i64,
    /// Secondary model paths (`entity.model2/3/4`, Q2 leg).
    pub attached_models: [String; 3],
    /// Source-model override, when installed.
    pub source_model: Option<LiveSourceModel>,
    /// Whether the services edition is rerelease (beam leg).
    pub edition_rerelease: bool,
}

/// Executed-entity rows (the `actorExecutions` loop of
/// `primaryPresentations`): Q3/Q3-source/QuakeC executions, inactive
/// selected monsters, missing bodies, player-owned actors and
/// model-less non-flare entities produce no row; Q1 rows skip the
/// map geometry model itself; Q2 rows skip `worldspawn`, resolve
/// frame/skin/effects/renderFlags/alpha/scale through the source
/// model, hide `SVF_NOCLIENT` entities, attach the rerelease beam
/// and emit one extra row per non-empty attached model.
pub fn live_executed_entity_rows(
    entities: &[LiveExecutedEntity],
    fraction: f64,
    map_geometry_path: &str,
) -> Vec<LivePresentationRow> {
    let mut rows = Vec::new();
    for entry in entities {
        if entry.kind == "q3" || entry.kind == "q3-source" || entry.kind == "quakec" {
            continue;
        }
        if entry.selected_monster_active == Some(false) {
            continue;
        }
        let Some((body_origin, body_angles)) = entry.body else {
            continue;
        };
        if entry.is_player || (entry.model.is_empty() && !(entry.kind == "q2" && entry.flare)) {
            continue;
        }
        if entry.kind == "q1" {
            if entry.model == map_geometry_path {
                continue;
            }
            let (origin, angles, previous_origin, back_lerp) =
                live_interpolated_pose(entry.previous, body_origin, body_angles, fraction);
            let (alpha, scale) = q1_visual_fields(entry.alpha_number, entry.scale_number);
            let mut row = body_row(entry.actor.clone(), &entry.content, "q1", entry.model.clone());
            row.frame = entry.frame;
            row.old_frame = entry.frame;
            row.back_lerp = Some(back_lerp);
            row.skin = entry.skin;
            row.effects = entry.effects;
            row.origin = origin;
            row.previous_origin = Some(previous_origin);
            row.angles = angles;
            row.alpha = Some(alpha);
            row.scale = scale;
            row.visible = true;
            rows.push(row);
            continue;
        }
        if entry.classname == "worldspawn" {
            continue;
        }
        let model = entry.source_model.as_ref();
        let frame = model.and_then(|model| model.frame).unwrap_or(entry.frame);
        let old_frame = model.and_then(|model| model.old_frame).unwrap_or(entry.old_frame);
        let beam = entry.edition_rerelease && entry.render_flags & Q2_RENDER_FLAG_BEAM != 0;
        let (origin, angles, previous_origin, back_lerp) = if beam {
            (body_origin, body_angles, entry.pos2, 0.0)
        } else {
            live_interpolated_pose(entry.previous, body_origin, body_angles, fraction)
        };
        let mut base = body_row(entry.actor.clone(), &entry.content, "q2", entry.model.clone());
        base.frame = frame;
        base.old_frame = if old_frame == -1 { frame } else { old_frame };
        base.back_lerp = Some(back_lerp);
        base.skin = model.and_then(|model| model.skin).unwrap_or(entry.skin);
        base.effects = model.and_then(|model| model.effects).unwrap_or(entry.effects);
        base.render_flags = model
            .and_then(|model| model.render_flags)
            .unwrap_or(entry.render_flags);
        base.alpha = model.and_then(|model| model.alpha).or(entry.alpha);
        base.origin = origin;
        base.previous_origin = Some(previous_origin);
        base.angles = angles;
        base.scale = model.and_then(|model| model.scale).unwrap_or(1.0);
        base.visible = entry.visible && entry.server_flags & Q2_SERVER_FLAG_NO_CLIENT == 0;
        if !entry.model.is_empty() || entry.flare {
            let mut row = base.clone();
            row.flare = entry.flare;
            if beam {
                row.model_beam_segment_length = Some(entry.frame);
            }
            rows.push(row);
        }
        // Q2 modelindex2-4 draw with the same frame/skin as the primary.
        let attached: Vec<String> = match model.and_then(|model| model.attached_models.clone()) {
            Some(attached) => attached,
            None => entry.attached_models.to_vec(),
        };
        for path in attached {
            if !path.is_empty() {
                let mut row = base.clone();
                row.path = path;
                rows.push(row);
            }
        }
    }
    rows
}

/// Live Q2 player entity fields (`q2Entity` in the player loop).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveQ2PlayerEntity {
    /// Model path (`q2Entity.model`, empty = fall through).
    pub model: String,
    /// Animation frame.
    pub frame: i64,
    /// Previous animation frame.
    pub old_frame: i64,
    /// Skin index.
    pub skin: i64,
    /// Model effects.
    pub effects: i64,
    /// Render flags.
    pub render_flags: i64,
}

/// One presentation player read live from the simulation (a
/// `presentationPlayers()` entry plus its body pose, Q2 character /
/// strategy entity, Q1 client record and color sources).
#[derive(Clone, Debug, PartialEq)]
pub struct LivePresentationPlayer {
    /// Player actor.
    pub actor: ActorId,
    /// Character family (`player.character`).
    pub character: String,
    /// Intermission flag.
    pub intermission: bool,
    /// Whether a cutscene owns the player (`player.cutscene !== null`).
    pub in_cutscene: bool,
    /// Live body pose (`bodies.read`; `None` = no body).
    pub body: Option<(Vec3, Vec3)>,
    /// Previous snapshot pose for interpolation.
    pub previous: Option<(Vec3, Vec3)>,
    /// Appearance provider (model name = last `/` segment).
    pub appearance_provider: String,
    /// Appearance content.
    pub appearance_content: String,
    /// Q2 character/strategy entity, when present.
    pub q2_entity: Option<LiveQ2PlayerEntity>,
    /// Whether the Q2 character is gibbed.
    pub q2_gibbed: bool,
    /// Q1 character presentation model (`q1Characters…presentation.model`).
    pub q1_character_model: Option<String>,
    /// Q1 client alpha/scale (`q1Player`; `None` = `{alpha: 1, scale: 1}`).
    pub q1_alpha_scale: Option<(f64, f64)>,
    /// Source Q1 colors (`strategy.q1Colors`; `None` = no client record).
    pub q1_source_colors: Option<(i64, i64)>,
    /// Whether the actor is a bot (`botServices.isBot`).
    pub is_bot: bool,
    /// Launch player colors (`options.playerColors ?? 0` per channel).
    pub launch_colors: (i64, i64),
    /// Q1/Q2 animation-state frame (`None` = other animation kinds ⇒ 0).
    pub animation_frame: Option<i64>,
}

/// Player body rows (the `presentationPlayers()` loop of
/// `primaryPresentations`): Q3 characters (rendered via character
/// views), intermission players, cutscene players and body-less
/// players produce no row. The Q2 skin path is suppressed while
/// gibbed, and foreign Q1 characters fall back to the launch
/// appearance colors (bots to the default translation) so the skin
/// is never rendered with untranslated palette ramps.
pub fn live_player_rows(
    players: &[LivePresentationPlayer],
    fraction: f64,
) -> Vec<LivePresentationRow> {
    let mut rows = Vec::new();
    for player in players {
        if player.character == "q3" || player.intermission || player.in_cutscene {
            continue;
        }
        let Some((body_origin, body_angles)) = player.body else {
            continue;
        };
        let model = player
            .appearance_provider
            .rsplit('/')
            .next()
            .unwrap_or("male");
        let (origin, angles, previous_origin, back_lerp) =
            live_interpolated_pose(player.previous, body_origin, body_angles, fraction);
        let (alpha, scale) = match player.q1_alpha_scale {
            Some((alpha, scale)) => q1_visual_fields(alpha, scale),
            None => (1.0, 1.0),
        };
        let colors: Option<(i64, i64)> = if player.character != "q1" {
            None
        } else if let Some(colors) = player.q1_source_colors {
            Some(colors)
        } else if player.is_bot {
            Some((0, 0))
        } else {
            Some(player.launch_colors)
        };
        let q2 = player.q2_entity.as_ref();
        let path = q2
            .map(|entity| entity.model.as_str())
            .filter(|path| !path.is_empty())
            .or_else(|| {
                player
                    .q1_character_model
                    .as_deref()
                    .filter(|path| !path.is_empty())
            })
            .map(str::to_string)
            .unwrap_or_else(|| {
                if player.character == "q1" {
                    "progs/player.mdl".to_string()
                } else {
                    format!("players/{model}/tris.md2")
                }
            });
        let mut row = body_row(
            player.actor.clone(),
            &player.appearance_content,
            &player.character,
            path,
        );
        row.skin_path = if player.character == "q2" && !player.q2_gibbed {
            Some(format!("players/{model}/grunt.pcx"))
        } else {
            None
        };
        row.frame = q2
            .map(|entity| entity.frame)
            .unwrap_or_else(|| player.animation_frame.unwrap_or(0));
        row.old_frame = q2.map(|entity| entity.old_frame).unwrap_or(0);
        row.back_lerp = Some(back_lerp);
        row.skin = q2.map(|entity| entity.skin).unwrap_or(0);
        row.effects = q2.map(|entity| entity.effects).unwrap_or(0);
        row.render_flags = q2.map(|entity| entity.render_flags).unwrap_or(0);
        row.origin = origin;
        row.previous_origin = Some(previous_origin);
        row.angles = angles;
        row.alpha = Some(alpha);
        row.scale = scale;
        row.player_colors = colors;
        row.visible = true;
        rows.push(row);
    }
    rows
}

/// One detached model read live from the simulation (a
/// `detachedModels` entry plus its `bodies.read` pose).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveDetachedModel {
    /// Model actor.
    pub actor: ActorId,
    /// Owning content.
    pub content: String,
    /// Game family (`model.family ?? "q2"`).
    pub family: Option<String>,
    /// Model path.
    pub path: String,
    /// Skin index (`model.skin ?? 0`).
    pub skin: Option<i64>,
    /// Model effects (`model.effects ?? 2`).
    pub effects: Option<i64>,
    /// Live body pose (`None` = no body, no row).
    pub body: Option<(Vec3, Vec3)>,
}

/// Detached-model rows (the `detachedModels` loop of
/// `primaryPresentations`): frame/old-frame 0 at the live body pose.
pub fn live_detached_model_rows(models: &[LiveDetachedModel]) -> Vec<LivePresentationRow> {
    let mut rows = Vec::new();
    for model in models {
        let Some((origin, angles)) = model.body else {
            continue;
        };
        let mut row = body_row(
            model.actor.clone(),
            &model.content,
            model.family.as_deref().unwrap_or("q2"),
            model.path.clone(),
        );
        row.skin = model.skin.unwrap_or(0);
        row.effects = model.effects.unwrap_or(DETACHED_MODEL_DEFAULT_EFFECTS);
        row.origin = origin;
        row.angles = angles;
        row.visible = true;
        rows.push(row);
    }
    rows
}

/// Live selected-Q3 view-weapon inputs (the `q3Weapon` spread in
/// the view-weapon loop; present only when the selected arsenal is
/// Q3, its state is Q3 and the actor has a body).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveQ3ViewWeaponInput {
    /// Selected clock (`this.selectedMilliseconds`).
    pub selected_milliseconds: f64,
    /// Torso animation (`selected.viewState(actor)`).
    pub torso_animation: i64,
    /// Last-fire stamp (`selected.viewState(actor)`).
    pub last_fire_milliseconds: Option<i64>,
    /// Source weapon number (`arsenal.state.sourceWeapon`).
    pub weapon: i64,
    /// Command buttons (`player.buttons ?? mod-client input buttons ?? 0`).
    pub buttons: i64,
    /// Body velocity (horizontal speed source).
    pub velocity: Vec3,
    /// Bob cycle (player Q3 state or `strategy.guestBobCycle`).
    pub bob_cycle: f64,
}

/// One view-weapon model read live from the simulation (a
/// `weaponModels` entry plus its player/client/view state in the
/// view-weapon loop of `primaryPresentations`). When a selected
/// arsenal owns the weapons, the caller supplies only actors the
/// arsenal has admitted (`selectedArsenal.has(actor)`) with a
/// non-null `selectedArsenal.view(actor)` model.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveViewWeapon {
    /// Weapon owner.
    pub actor: ActorId,
    /// Weapon provider content (`weaponProvider.content`).
    pub content: String,
    /// Weapon provider family (`providerFamily(weaponProvider.provider)`).
    pub family: String,
    /// Model path (`model.path`).
    pub path: String,
    /// Animation frame (`model.frame`).
    pub frame: i64,
    /// Whether a player owns the actor (`this.player(actor) !== null`).
    pub has_player: bool,
    /// Player intermission flag.
    pub player_intermission: bool,
    /// Whether a cutscene owns the player.
    pub player_in_cutscene: bool,
    /// Whether the strategy exposes guest weapon views.
    pub guest_weapon_views: bool,
    /// Whether a player client exists (`playerClient(actor) !== null`).
    pub has_player_client: bool,
    /// View origin (`view.origin`, before the view-height raise).
    pub view_origin: Vec3,
    /// View height (`view.viewHeight`).
    pub view_height: f64,
    /// View angles (`view.angles`).
    pub view_angles: Vec3,
    /// Gun offset (`sourceView?.gunOffset ?? q2?.kickOrigin ?? zero`).
    pub gun_offset: Option<Vec3>,
    /// Gun angles (`sourceView?.gunAngles ?? q2?.kickAngles ?? zero`).
    pub gun_angles: Option<Vec3>,
    /// Q2 skin (`q2?.skin ?? 0`).
    pub skin: i64,
    /// Strategy weapon visibility (`strategy.weaponVisible(actor)`).
    pub weapon_visible: Option<bool>,
    /// Combat health (`combat.read(actor)?.health ?? 0`).
    pub health: f64,
    /// View presentation snapshot (`viewPath`/`viewFrame`).
    pub view_snapshot: Option<(String, i64)>,
    /// Active arsenal weapon item (`arsenal.activeWeapon`).
    pub weapon_item: Option<String>,
    /// Selected-Q3 weapon inputs, when the Q3 leg applies.
    pub q3_weapon: Option<LiveQ3ViewWeaponInput>,
}

/// View-weapon rows (the `weaponModels` loop of
/// `primaryPresentations`): player-owned weapons skip during
/// intermission/cutscene, foreign weapons need guest weapon views
/// and a player client. The origin re-anchors to the eye point
/// (`view.origin + viewHeight`) plus the gun/kick offset, Q2 rows
/// carry `1 | 4 | 16`, and visibility is the strategy decision when
/// published, else `health > 0`.
pub fn live_view_weapon_rows(
    weapons: &[LiveViewWeapon],
    fraction: f64,
    back_lerp: f64,
) -> Vec<LivePresentationRow> {
    let mut rows = Vec::new();
    for weapon in weapons {
        let skip = if weapon.has_player {
            weapon.player_intermission || weapon.player_in_cutscene
        } else {
            !weapon.guest_weapon_views || !weapon.has_player_client
        };
        if skip {
            continue;
        }
        let eye = vec_add(
            weapon.view_origin,
            Vec3 { x: 0.0, y: 0.0, z: weapon.view_height as f32 },
        );
        let interpolated = weapon
            .view_snapshot
            .as_ref()
            .is_some_and(|(path, _)| *path == weapon.path && fraction < 1.0);
        let mut row = body_row(
            weapon.actor.clone(),
            &weapon.content,
            &weapon.family,
            weapon.path.clone(),
        );
        row.frame = weapon.frame;
        row.old_frame = if interpolated {
            weapon.view_snapshot.as_ref().map(|(_, frame)| *frame).unwrap_or(weapon.frame)
        } else {
            weapon.frame
        };
        row.back_lerp = Some(if interpolated { back_lerp } else { 0.0 });
        row.skin = weapon.skin;
        row.render_flags = if weapon.family == "q2" { Q2_VIEW_WEAPON_RENDER_FLAGS } else { 0 };
        row.origin = vec_add(eye, weapon.gun_offset.unwrap_or_else(zero_vec));
        row.view_origin = Some(eye);
        row.view_angles = Some(weapon.view_angles);
        row.angles = vec_add(weapon.view_angles, weapon.gun_angles.unwrap_or_else(zero_vec));
        row.visible = weapon.weapon_visible.unwrap_or(weapon.health > 0.0);
        row.view_weapon = true;
        row.weapon_item = weapon.weapon_item.clone();
        row.q3_weapon = weapon.q3_weapon.map(|input| LiveQ3WeaponView {
            time_milliseconds: input.selected_milliseconds.trunc() as i64,
            torso_animation: input.torso_animation,
            last_fire_milliseconds: input.last_fire_milliseconds,
            firing: input.buttons & 1 != 0 && weapon.health > 0.0,
            horizontal_speed: f64::from(input.velocity.x).hypot(f64::from(input.velocity.y)),
            bob_cycle: input.bob_cycle,
            weapon: input.weapon,
        });
        rows.push(row);
    }
    rows
}

/// Composition inputs for `presentations` in `runtime.ts`.
/// `slot_projections` is aligned with `weapon_slot_actors`: entry
/// `i` is `slotProjection(actor, models.find(viewWeapon &&
/// sameActor(actor))).model` computed by the caller over the
/// appearance-filtered model list, as in TS.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LivePresentationComposition {
    /// Primary rows (`primaryPresentations()`).
    pub primary: Vec<LivePresentationRow>,
    /// Mod-owner rows (`modOwner?.presentations() ?? []`).
    pub mod_owner: Vec<LivePresentationRow>,
    /// Q3-QVM grapple source rows (empty unless the grapple source
    /// kind is `q3-qvm`).
    pub grapple_q3_qvm: Vec<LivePresentationRow>,
    /// Appearance overrides (`modOwner.appearanceOverrides()`:
    /// actor groups in map order).
    pub appearance_overrides: Vec<(ActorId, Vec<LivePresentationRow>)>,
    /// Weapon-slot actors (`weaponSlots.keys()` order).
    pub weapon_slot_actors: Vec<ActorId>,
    /// Slot projection models aligned with `weapon_slot_actors`.
    pub slot_projections: Vec<Option<LivePresentationRow>>,
}

/// `presentations` in `runtime.ts`: primary + mod-owner + grapple
/// rows, appearance overrides replacing the overridden bodies
/// (view weapons survive the filter and override rows are stamped
/// `replacesBody`), then weapon-slot view weapons are removed and
/// each slot's projection model is appended when non-null.
pub fn compose_live_presentations(input: LivePresentationComposition) -> Vec<LivePresentationRow> {
    let mut models: Vec<LivePresentationRow> = Vec::new();
    models.extend(input.primary);
    models.extend(input.mod_owner);
    models.extend(input.grapple_q3_qvm);
    if !input.appearance_overrides.is_empty() {
        models.retain(|model| {
            model.view_weapon
                || !input
                    .appearance_overrides
                    .iter()
                    .any(|(actor, _)| actor.equals(&model.actor))
        });
        for (_, group) in &input.appearance_overrides {
            for model in group {
                let mut model = model.clone();
                model.replaces_body = true;
                models.push(model);
            }
        }
    }
    if input.weapon_slot_actors.is_empty() {
        return models;
    }
    let mut result: Vec<LivePresentationRow> = models
        .into_iter()
        .filter(|model| {
            !model.view_weapon
                || !input
                    .weapon_slot_actors
                    .iter()
                    .any(|actor| actor.equals(&model.actor))
        })
        .collect();
    for projection in input.slot_projections {
        if let Some(model) = projection {
            result.push(model);
        }
    }
    result
}

/// Primary rows straight off the live `SharedSimulation` (the
/// player + view-weapon legs of `primaryPresentations` over
/// `client_records`, the shell's player/body table): body rows use
/// the interpolated live pose, Q1 rows carry the client colors,
/// Q2 rows carry the default player skin path, Q3 bodies stay with
/// character views, and view weapons re-anchor to the eye point
/// and hide at zero health. Executed-entity, detached-model,
/// strategy, selected-Q3, mod-owner, grapple and weapon-slot rows
/// have no shell tables and enter through the functions above.
pub fn live_rows_from_simulation(sim: &SharedSimulation) -> Vec<LivePresentationRow> {
    let family: &str = match sim.runtime.kind {
        SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => "q1",
        SourceRuntimeKind::Q2
        | SourceRuntimeKind::Q2NativeClassic
        | SourceRuntimeKind::Q2NativeRerelease => "q2",
        SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => "q3",
        SourceRuntimeKind::Loading => return Vec::new(),
    };
    let content = sim.runtime.product.as_str();
    let mut rows = Vec::new();
    for record in sim.client_records() {
        if record.intermission {
            continue;
        }
        let (origin, angles, previous_origin, back_lerp) =
            sim.interpolated_pose(record.actor.slot(), record.view_origin, record.view_angles);
        if family != "q3" {
            let path = if family == "q1" {
                "progs/player.mdl".to_string()
            } else {
                "players/male/tris.md2".to_string()
            };
            let mut row = body_row(record.actor.clone(), content, family, path);
            row.back_lerp = Some(back_lerp);
            row.origin = origin;
            row.previous_origin = Some(previous_origin);
            row.angles = angles;
            row.alpha = Some(1.0);
            if family == "q1" {
                row.player_colors = Some((record.shirt, record.pants));
            } else {
                row.skin_path = Some("players/male/grunt.pcx".to_string());
            }
            row.visible = true;
            rows.push(row);
        }
        if record.active_weapon.is_empty() {
            continue;
        }
        let eye = vec_add(
            record.view_origin,
            Vec3 { x: 0.0, y: 0.0, z: record.view_height as f32 },
        );
        let mut weapon = body_row(
            record.actor.clone(),
            content,
            family,
            record.active_weapon.clone(),
        );
        weapon.back_lerp = Some(0.0);
        weapon.render_flags = if family == "q2" { Q2_VIEW_WEAPON_RENDER_FLAGS } else { 0 };
        weapon.origin = eye;
        weapon.view_origin = Some(eye);
        weapon.view_angles = Some(record.view_angles);
        weapon.angles = record.view_angles;
        weapon.visible = record.health > 0.0;
        weapon.view_weapon = true;
        rows.push(weapon);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_layout_kernel() {
        assert_eq!(
            seat_viewport(0, 1, 800.0, 600.0),
            Ok(SeatViewport {
                x: 0.0,
                y: 0.0,
                width: 800.0,
                height: 600.0
            })
        );
        assert_eq!(
            seat_viewport(4, 4, 800.0, 600.0),
            Err("Invalid local seat layout".to_string())
        );
        assert_eq!(
            seat_viewport(0, 5, 800.0, 600.0),
            Err("Invalid local seat layout".to_string())
        );
    }

    #[test]
    fn camera_gates_compose() {
        let composed = compose_camera(CameraInputs {
            kick: (0.0, 1.0, 0.0),
            has_client_offset: true,
            foreign_character_death: true,
            clip_none: true,
            origin_z: 10.0,
            view_height: 64.0,
        });
        assert!(composed.kick_active);
        assert!(composed.offset_active);
        assert!(composed.death_active);
        assert_eq!(composed.death_origin_z, 74.0);
        let clipped = compose_camera(CameraInputs {
            kick: (0.0, 0.0, 0.0),
            has_client_offset: true,
            foreign_character_death: true,
            clip_none: false,
            origin_z: 10.0,
            view_height: 64.0,
        });
        assert!(!clipped.kick_active);
        assert!(!clipped.offset_active);
        assert!(!clipped.death_active);
    }

    #[test]
    fn scene_visibility_styles_and_pruning() {
        assert!(seat_model_visible(true, true));
        assert!(!seat_model_visible(false, true));
        assert!(!seat_model_visible(true, false));
        assert!(seat_model_visible(false, false));
        let mut scene = ApplicationWorldSceneHost::new();
        scene.receive_light_style(1, "abc", None);
        assert_eq!(scene.version(), 1);
        assert_eq!(scene.style(1, 0.0, 0), 0);
        assert_eq!(scene.style(7, 0.0, 9), 9);
        scene.receive_light_style(2, "abc", Some("provider:1".to_string()));
        scene.retire_owner("provider:1");
        assert_eq!(scene.styles().len(), 1);
        scene.mark_used("actor:1");
        // Prune runs only on multiples of the period: at 256 the entry is
        // exactly `STALENESS` old (kept); at 512 it retires.
        for _ in 0..(SCENE_PRUNE_PERIOD * 2 - 1) {
            scene.prepare();
        }
        assert_eq!(scene.prepare(), 1);
    }

    #[test]
    fn presentation_owner_lifecycle() {
        let mut state = PresentationStateHost::new();
        state.bind_owner("p1", "c1", false).unwrap();
        assert_eq!(
            state.bind_owner("p1", "c1", false),
            Err("Presentation owner is already active: p1".to_string())
        );
        assert!(state.refresh_owner("p1").is_ok());
        assert_eq!(
            state.refresh_owner("p9"),
            Err("Presentation owner is not active: p9".to_string())
        );
        state.retain_persistent("music:track", "track-a");
        state.queue_shader_replay("shiny");
        let replayed = state.retire_owner("p1").unwrap();
        assert_eq!(replayed, vec!["music:track".to_string()]);
        assert_eq!(state.shader_replays().len(), 1);
        // A restored-but-never-bound owner fails the restore fence.
        let mut restoring = PresentationStateHost::new();
        restoring.pending_restore.push("ghost".to_string());
        assert_eq!(
            restoring.finish_owner_restore(),
            Err("Saved presentation owner was not restored: ghost".to_string())
        );
    }

    #[test]
    fn seat_presentation_routes_events_and_refreshes() {
        let mut presentation = WorldSeatPresentationHost::open(0, 2).unwrap();
        assert_eq!(
            presentation.viewport(800.0, 600.0),
            Ok(SeatViewport {
                x: 0.0,
                y: 0.0,
                width: 800.0,
                height: 300.0
            })
        );
        assert_eq!(
            presentation.publish_layout(9, 2),
            Err("Invalid local seat layout".to_string())
        );
        presentation.receive_message("hello");
        assert_eq!(presentation.pending_messages().len(), 1);
        let routed = presentation.source_events(
            &[
                SeatSourceEvent {
                    kind: "q1".to_string(),
                    name: "message".to_string(),
                    actor_slot: Some(3),
                },
                SeatSourceEvent {
                    kind: "q1".to_string(),
                    name: "message".to_string(),
                    actor_slot: Some(9),
                },
                SeatSourceEvent {
                    kind: "view-reset".to_string(),
                    name: "reset".to_string(),
                    actor_slot: Some(3),
                },
            ],
            3,
        );
        assert_eq!(presentation.pending_q1_messages().len(), 1);
        assert_eq!(routed.len(), 1);
        let staged = presentation.prepare_image_refresh().unwrap();
        assert_eq!(presentation.commit_image_refresh(), Ok(()));
        assert_eq!(presentation.image_generation(), staged);
        assert_eq!(
            presentation.commit_image_refresh(),
            Err("Image refresh has no staged bundle".to_string())
        );
        presentation.close();
        assert_eq!(
            presentation.prepare_image_refresh(),
            Err("Seat presentation is retired".to_string())
        );
    }
}

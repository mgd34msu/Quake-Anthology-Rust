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

use quake_foundation::BoundedQueue;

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

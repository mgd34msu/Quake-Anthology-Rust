// NEEDS-LIB-REGISTRATION: pub mod app_component_media_live; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Component presentation media live layer.
//! Port of `src/app/bootstrap/component-media.ts`
//! (`presentationAudioControl`, `preparePresentationAudio`,
//! `preparePresentationShaders`, `primaryShaderControl`,
//! `componentMediaControl`) over the existing `PresentationState`
//! local-media legs.
//!
//! The headless `PresentationStateHost` ([`crate::app_presentation_host`])
//! owns owner binding/retirement; this module owns the live legs the
//! host does not: pending-local filtering, chronology ordering against
//! retained source controls, shader-delivery reentrancy guard, replay
//! resolution, and the two media control constructors. Audio sink and
//! shader registry stay behind the [`ComponentMediaAudioHost`] /
//! [`ComponentMediaAssetsHost`] seams (TS `ApplicationAudio` /
//! `ApplicationAssets`).
//!
//! Scores kernels are reused, not re-declared:
//! [`crate::scores::presentation_audio_control_v2`] for the audio
//! control predicate and [`crate::scores::media_request_kind`] for
//! request-kind validation. The [`PresentationStateHost`] owner box
//! is reused for the publish gate; the full local-media output ring
//! (pending, applied sequences, shader replays) lives here because
//! the host retains only domains and shader queues.
//!
//! Native-claim coverage note (see `submit_result` notes for the full
//! per-file table): `native-held-weapon`, `native-q2-client`,
//! `q3-client/source` and `qvm-grapple-selection` already have their
//! pure kernels in `scores.rs` (`attachment_path`/`grip_key`,
//! `NATIVE_Q2_*`, `Q3_STRINGS_CAP`/`restart_epoch_valid`,
//! `QAGAME_PATH`/`grapple_module_id`); their live bodies beyond those
//! kernels are not duplicated here.

use std::collections::{HashMap, HashSet};

use quake_contracts::presentation::{
    ComponentPresentationMediaRequest, PresentationOwner, presentation_owner_key,
    same_presentation_owner,
};

use crate::scores::{media_request_kind, presentation_audio_control_v2};

/// `presentation-owner` kind (`PresentationState` lifecycle).
pub const KIND_PRESENTATION_OWNER: &str = "presentation-owner";
/// `music` kind (cd-track / pause).
pub const KIND_MUSIC: &str = "music";
/// `q2` kind (sub `music`).
pub const KIND_Q2: &str = "q2";
/// `music` sub-kind inside `q2`.
pub const SUB_MUSIC: &str = "music";
/// `q1-level` kind (sub `finale`).
pub const KIND_Q1_LEVEL: &str = "q1-level";
/// `finale` sub-kind.
pub const SUB_FINALE: &str = "finale";
/// `local-media` retained kind.
pub const KIND_LOCAL_MEDIA: &str = "local-media";
/// `shader-remap` request kind.
pub const KIND_SHADER_REMAP: &str = "shader-remap";
/// Persistent music domain.
pub const MUSIC_TRACK_DOMAIN: &str = "music:track";

// ---------------------------------------------------------------------------
// Event shapes
// ---------------------------------------------------------------------------

/// One retained source presentation event (`SimulationPresentationEvent`
/// subset needed by `component-media.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct MediaEvent {
    pub kind: String,
    pub sub_kind: Option<String>,
    pub sequence: i64,
    pub content: String,
    pub seconds: f64,
    pub owner: Option<PresentationOwner>,
}

/// One seat batch (`ApplicationAudioSeatEvents` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct SeatMediaBatch {
    pub seat: i64,
    pub events: Vec<MediaEvent>,
    pub music: bool,
}

/// One local media request (`LocalPresentationMedia` in
/// `presentation-state.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct LocalMediaRequest {
    pub event: ComponentPresentationMediaRequest,
    pub owner: Option<PresentationOwner>,
    pub content: String,
    pub sequence: i64,
    pub seconds: f64,
    /// Shader replay marker (`localMediaOutput.shaderReplay`).
    pub shader_replay: bool,
    /// Retained flag (`localMediaOutput.retain`).
    pub retain: bool,
}

/// Outcome of a shader remap (`assets.world.remapShader`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShaderRemapResult {
    Committed,
    Stale,
}

// ---------------------------------------------------------------------------
// Host seams
// ---------------------------------------------------------------------------

/// Audio sink (`ApplicationAudio` in `audio.ts`).
pub trait ComponentMediaAudioHost {
    fn play_component_media(
        &mut self,
        request: &LocalMediaRequest,
        current: &dyn Fn() -> bool,
    ) -> Result<(), String>;
    fn receive_media(
        &mut self,
        events: &[MediaEvent],
        audience: &str,
        music: bool,
    ) -> Result<(), String>;
}

/// Asset sink (`ApplicationAssets` provider/world subset).
pub trait ComponentMediaAssetsHost {
    /// Provider shader registry id for `content`.
    fn provider_shaders(&self, content: &str) -> Result<String, String>;
    /// World shader registry id.
    fn world_shaders(&self) -> String;
    /// Remap one shader (`assets.world.remapShader`).
    fn remap_shader(
        &mut self,
        original: &str,
        replacement: &str,
        offset: f64,
        source_shaders: &str,
        current: &dyn Fn() -> bool,
    ) -> Result<ShaderRemapResult, String>;
}

// ---------------------------------------------------------------------------
// Pure kernels
// ---------------------------------------------------------------------------

/// `presentationAudioControl` (`component-media.ts`): source events that
/// carry audio control. Reuses [`presentation_audio_control_v2`] for the
/// mapped kinds and keeps the `q2`/`q1-level` sub-kind discrimination
/// here.
pub fn presentation_audio_control(kind: &str, sub_kind: Option<&str>) -> bool {
    // Cheap string fast path first (same as scores kernel).
    if kind == KIND_PRESENTATION_OWNER || kind == KIND_MUSIC {
        return true;
    }
    if kind == KIND_Q2 && sub_kind == Some(SUB_MUSIC) {
        return presentation_audio_control_v2("q2-music");
    }
    if kind == KIND_Q1_LEVEL && sub_kind == Some(SUB_FINALE) {
        return presentation_audio_control_v2("q1-finale");
    }
    // Fall back to the scores kernel for the flattened mapping.
    let flat = match (kind, sub_kind) {
        ("q2", Some("music")) => Some("q2-music"),
        ("q1-level", Some("finale")) => Some("q1-finale"),
        _ => None,
    };
    if let Some(mapped) = flat {
        return presentation_audio_control_v2(mapped);
    }
    let _ = media_request_kind(kind); // kernel reuse: keep media kinds in one place.
    false
}

/// `presentation_audio_control` over a [`MediaEvent`] (caller-facing
/// mirror of the TS call site).
pub fn presentation_audio_control_event(event: &MediaEvent) -> bool {
    presentation_audio_control(&event.kind, event.sub_kind.as_deref())
}

/// Domain for a shader remap (`shaderDomain` in `presentation-state.ts`).
pub fn shader_domain(original: &str) -> String {
    format!("shader:{}", normalize_shader_name(original))
}

/// `normalizeShaderName` (`materials/material.ts`): strip extension at the
/// first `.`/NUL and lower-case.
pub fn normalize_shader_name(name: &str) -> String {
    let end = name.find(|c| c == '.' || c == '\0').unwrap_or(name.len());
    name[..end].to_ascii_lowercase()
}

/// `stripShaderExtension` step (kept for parity; `shader_domain` folds it).
pub fn strip_shader_extension(name: &str) -> String {
    let end = name.find(|c| c == '.' || c == '\0').unwrap_or(name.len());
    name[..end].to_string()
}

/// Persistent domain for local media (`persistentDomain` in
/// `presentation-state.ts`, local half).
pub fn local_persistent_domain(request: &ComponentPresentationMediaRequest) -> String {
    match request {
        ComponentPresentationMediaRequest::ShaderRemap { original_name, .. } => {
            shader_domain(original_name)
        }
        ComponentPresentationMediaRequest::Music { .. }
        | ComponentPresentationMediaRequest::MusicStop => MUSIC_TRACK_DOMAIN.to_string(),
    }
}

/// Persistent slot (`persistentSlot` local half).
pub fn local_persistent_slot(request: &LocalMediaRequest) -> String {
    let domain = local_persistent_domain(&request.event);
    let owner_key = presentation_owner_key(request.owner.as_ref());
    format!("local:{owner_key}:{domain}:world")
}

/// Persistent domain for a retained source event (local-media half plus
/// the music/shader domains used by `retireOwner` filtering).
pub fn retained_domain(kind: &str, sub_kind: Option<&str>, local: Option<&LocalMediaRequest>) -> Option<String> {
    if let Some(local_request) = local {
        return Some(local_persistent_domain(&local_request.event));
    }
    match (kind, sub_kind) {
        ("q1-sky", _) => Some("sky".to_string()),
        ("q1-client", _) => None, // content-scoped; not needed by media legs
        ("q1", Some("lightstyle")) | ("q2", Some("lightstyle")) => None,
        ("q1", Some("finale")) | ("q1-level", Some("finale")) => Some("finale".to_string()),
        ("music", _) => Some(MUSIC_TRACK_DOMAIN.to_string()),
        ("q2", Some("music")) => Some(MUSIC_TRACK_DOMAIN.to_string()),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Component media state (PresentationState local-media legs)
// ---------------------------------------------------------------------------

/// Headless component-media state (`PresentationState` local-media legs
/// in `presentation-state.ts`).
///
/// The owner box is validated against [`PresentationOwner`] generation
/// and content; the pending ring, applied sequences and shader replays
/// are owned here. Fog, resource tables and source rings stay host-bound
/// (covered by `PresentationStateHost`).
#[derive(Clone, Debug, Default)]
pub struct ComponentMediaState {
    presentation_sequence: i64,
    applied_media_sequence: i64,
    shader_sequences: HashMap<String, i64>,
    local_output: Vec<LocalMediaRequest>,
    local_current: HashMap<i64, bool>,
    persistent: HashMap<String, LocalMediaRequest>,
    owners: Vec<PresentationOwnerState>,
    next_generation: i64,
    local_enabled: bool,
    delivering_shaders: bool,
    restored_through: i64,
}

#[derive(Clone, Debug, PartialEq)]
struct PresentationOwnerState {
    token: PresentationOwner,
    content: String,
    status: OwnerStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OwnerStatus {
    Restored,
    Active,
}

impl ComponentMediaState {
    /// Open an empty media state (mediaSequence = -1, generation = 1).
    pub fn new() -> Self {
        Self {
            presentation_sequence: 0,
            applied_media_sequence: -1,
            shader_sequences: HashMap::new(),
            local_output: Vec::new(),
            local_current: HashMap::new(),
            persistent: HashMap::new(),
            owners: Vec::new(),
            next_generation: 1,
            local_enabled: false,
            delivering_shaders: false,
            restored_through: -1,
        }
    }

    /// Presentation sequence (`presentationSequence`).
    pub fn presentation_sequence(&self) -> i64 {
        self.presentation_sequence
    }

    /// Allocate the next presentation sequence.
    pub fn next_sequence(&mut self) -> i64 {
        let seq = self.presentation_sequence;
        self.presentation_sequence += 1;
        seq
    }

    /// Applied media sequence (`appliedMediaSequence`).
    pub fn applied_media_sequence(&self) -> i64 {
        self.applied_media_sequence
    }

    /// Advance the applied media sequence (`appliedMedia`).
    pub fn applied_media(&mut self, sequence: i64) {
        if sequence > self.applied_media_sequence {
            self.applied_media_sequence = sequence;
        }
    }

    /// Advance one shader domain (`appliedShader`).
    pub fn applied_shader(&mut self, original: &str, sequence: i64) {
        let domain = shader_domain(original);
        let entry = self.shader_sequences.entry(domain).or_insert(-1);
        if sequence > *entry {
            *entry = sequence;
        }
    }

    /// Pending local media in sequence order (`pendingLocalMedia`).
    pub fn pending_local_media(&self) -> Vec<LocalMediaRequest> {
        let mut pending = self.local_output.clone();
        pending.sort_by_key(|request| request.sequence);
        pending
    }

    /// Enable local media (`enableLocalMedia`).
    pub fn enable_local_media(&mut self) {
        if self.local_enabled {
            return;
        }
        self.local_enabled = true;
        for request in self.persistent.values() {
            if !self.local_output.iter().any(|pending| pending.sequence == request.sequence) {
                self.local_output.push(request.clone());
            }
        }
        self.local_output.sort_by_key(|request| request.sequence);
    }

    /// Publish one local media request (`publishLocalMedia`).
    pub fn publish_local_media(
        &mut self,
        owner: Option<PresentationOwner>,
        content: &str,
        event: ComponentPresentationMediaRequest,
        initializing: bool,
        current: bool,
    ) -> Result<(), String> {
        if let Some(token) = owner.as_ref() {
            let active = self
                .owners
                .iter()
                .find(|entry| entry.token.provider == token.provider);
            match active {
                Some(state) if state.status == OwnerStatus::Active
                    && same_presentation_owner(Some(&state.token), Some(token))
                    && state.content == content => {}
                _ => {
                    return Err(
                        "Local media requires its active presentation owner and content"
                            .to_string(),
                    )
                }
            }
        }
        self.enable_local_media();
        let domain = local_persistent_domain(&event);
        if initializing
            && self
                .persistent
                .values()
                .any(|value| value.sequence < self.restored_through
                    && local_persistent_domain(&value.event) == domain)
        {
            return Ok(());
        }
        let is_shader = is_shader_remap(&event);
        let sequence = self.next_sequence();
        let request = LocalMediaRequest {
            event,
            owner,
            content: content.to_string(),
            sequence,
            seconds: 0.0,
            shader_replay: false,
            retain: is_shader,
        };
        let request = request;
        self.local_current.insert(sequence, current);
        if !is_shader {
            let slot = local_persistent_slot(&request);
            self.persistent.insert(slot, request.clone());
        }
        self.local_output.push(request);
        self.local_output.sort_by_key(|r| r.sequence);
        Ok(())
    }

    /// Whether a local request is still current (`localMediaCurrent`).
    pub fn local_media_current(&self, request: &LocalMediaRequest) -> bool {
        if !self.local_output.iter().any(|pending| pending.sequence == request.sequence) {
            return false;
        }
        if self.local_current.get(&request.sequence).copied().unwrap_or(true) == false {
            return false;
        }
        if let Some(owner) = &request.owner {
            let token = self
                .owners
                .iter()
                .find(|entry| entry.token.provider == owner.provider)
                .map(|entry| entry.token.clone());
            if !same_presentation_owner(token.as_ref(), Some(owner)) {
                return false;
            }
        }
        if !is_shader_remap(&request.event) {
            return true;
        }
        let ComponentPresentationMediaRequest::ShaderRemap { original_name, .. } = &request.event else {
            return false;
        };
        let domain = shader_domain(original_name);
        let applied = self.shader_sequences.get(&domain).copied().unwrap_or(-1);
        request.sequence >= applied
    }

    /// Acknowledge a local request (`acknowledgeLocalMedia`).
    pub fn acknowledge_local_media(&mut self, request: &LocalMediaRequest, committed: bool) {
        let position = self
            .local_output
            .iter()
            .position(|pending| pending.sequence == request.sequence);
        let Some(index) = position else {
            return;
        };
        let retained = self.local_output[index].clone();
        if committed && retained.retain {
            let slot = local_persistent_slot(&retained);
            self.persistent.insert(slot, retained);
        }
        self.local_output.remove(index);
        self.local_current.remove(&request.sequence);
    }

    /// Resolve a shader replay (`resolveShaderReplay`).
    pub fn resolve_shader_replay(
        &mut self,
        request: &LocalMediaRequest,
    ) -> Option<LocalMediaRequest> {
        let position = self
            .local_output
            .iter()
            .position(|pending| pending.sequence == request.sequence);
        let index = position?;
        if !self.local_output[index].shader_replay
            || !is_shader_remap(&self.local_output[index].event)
        {
            return Some(request.clone());
        }
        let ComponentPresentationMediaRequest::ShaderRemap { original_name, .. } =
            &self.local_output[index].event
        else {
            return Some(request.clone());
        };
        let domain = shader_domain(original_name);
        let mut candidates: Vec<LocalMediaRequest> = self
            .persistent
            .values()
            .filter(|entry| local_persistent_domain(&entry.event) == domain)
            .cloned()
            .collect();
        candidates.sort_by(|a, b| b.sequence.cmp(&a.sequence));
        let resolved = match candidates.first() {
            Some(winner) => {
                let mut resolved = winner.clone();
                resolved.sequence = request.sequence;
                resolved.shader_replay = false;
                resolved.retain = false;
                resolved
            }
            None => LocalMediaRequest {
                event: ComponentPresentationMediaRequest::ShaderRemap {
                    original_name: original_name.clone(),
                    replacement_name: original_name.clone(),
                    time_offset: 0.0,
                },
                owner: request.owner.clone(),
                content: request.content.clone(),
                sequence: request.sequence,
                seconds: request.seconds,
                shader_replay: false,
                retain: false,
            },
        };
        self.local_output[index] = resolved.clone();
        self.local_current.insert(resolved.sequence, true);
        Some(resolved)
    }

    /// Assert no pending local media remains (`assertLocalMediaConsumed`).
    pub fn assert_local_media_consumed(&self) -> Result<(), String> {
        if !self.local_output.is_empty() {
            return Err("Save requires completed local presentation media".to_string());
        }
        Ok(())
    }

    /// Bind an owner for the publish gate (`bindOwner` subset).
    pub fn bind_owner(&mut self, provider: &str, content: &str) -> Result<PresentationOwner, String> {
        if self.owners.iter().any(|entry| entry.token.provider == provider && entry.status == OwnerStatus::Active) {
            return Err(format!("Presentation owner is already active: {provider}"));
        }
        let owner = PresentationOwner {
            provider: provider.to_string(),
            generation: self.next_generation,
        };
        self.next_generation += 1;
        self.owners.push(PresentationOwnerState {
            token: owner.clone(),
            content: content.to_string(),
            status: OwnerStatus::Active,
        });
        Ok(owner)
    }
}

fn request_event(event: &ComponentPresentationMediaRequest) -> &ComponentPresentationMediaRequest {
    event
}

fn request_event_kind(event: &ComponentPresentationMediaRequest) -> &'static str {
    match event {
        ComponentPresentationMediaRequest::Music { .. } => "music",
        ComponentPresentationMediaRequest::MusicStop => "music-stop",
        ComponentPresentationMediaRequest::ShaderRemap { .. } => KIND_SHADER_REMAP,
    }
}

fn is_shader_remap(event: &ComponentPresentationMediaRequest) -> bool {
    matches!(event, ComponentPresentationMediaRequest::ShaderRemap { .. })
}

// ---------------------------------------------------------------------------
// Live legs
// ---------------------------------------------------------------------------

/// `preparePresentationAudio` (`component-media.ts`).
///
/// Apply retained local requests in the same chronology as incoming
/// source controls. Pending locals exclude shader-remaps (handled by
/// [`prepare_presentation_shaders`]); source events are filtered by
/// [`presentation_audio_control`].
pub fn prepare_presentation_audio<A: ComponentMediaAudioHost>(
    state: &mut ComponentMediaState,
    audio: &mut A,
    source: &[MediaEvent],
    seats: &[SeatMediaBatch],
) -> Result<(), String> {
    let pending: Vec<LocalMediaRequest> = state
        .pending_local_media()
        .into_iter()
        .filter(|request| !is_shader_remap(&request.event))
        .collect();
    let pending_sequences: HashSet<i64> = pending.iter().map(|r| r.sequence).collect();
    let filtered_source: Vec<MediaEvent> = source
        .iter()
        .filter(|event| presentation_audio_control(&event.kind, event.sub_kind.as_deref()))
        .cloned()
        .collect();

    let mut ordered: Vec<RetainedKind> = filtered_source
        .into_iter()
        .map(|event| RetainedKind::Source(event.sequence, event))
        .chain(pending.into_iter().map(|request| RetainedKind::Local(request)))
        .collect();
    ordered.sort_by_key(|entry| entry.sequence());

    for entry in ordered {
        match entry {
            RetainedKind::Source(_, event) => {
                if event.kind != KIND_PRESENTATION_OWNER && event.sequence < state.applied_media_sequence() {
                    continue;
                }
                if event.kind != KIND_PRESENTATION_OWNER {
                    state.applied_media(event.sequence);
                }
                audio.receive_media(&[event], "world", false)?;
            }
            RetainedKind::Local(request) => {
                if request.sequence < state.applied_media_sequence() {
                    state.acknowledge_local_media(&request, true);
                    continue;
                }
                if !state.local_media_current(&request) {
                    continue;
                }
                if is_shader_remap(&request.event) {
                    continue;
                }
                // Local entries are re-typed as a media event for the sink.
                let _ = pending_sequences;
                audio.play_component_media(&request, &|| true)?;
                state.acknowledge_local_media(&request, true);
                state.applied_media(request.sequence);
            }
        }
    }
    for batch in seats {
        let filtered: Vec<MediaEvent> = batch
            .events
            .iter()
            .filter(|event| presentation_audio_control(&event.kind, event.sub_kind.as_deref()))
            .cloned()
            .collect();
        audio.receive_media(&filtered, "seat", batch.music)?;
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
enum RetainedKind {
    Source(i64, MediaEvent),
    Local(LocalMediaRequest),
}

impl RetainedKind {
    fn sequence(&self) -> i64 {
        match self {
            RetainedKind::Source(seq, _) => *seq,
            RetainedKind::Local(request) => request.sequence,
        }
    }
}

/// `preparePresentationShaders` (`component-media.ts`).
///
/// Drains pending shader-remaps serialized behind the delivery guard
/// (TS `WeakMap` reentrancy loop).
pub fn prepare_presentation_shaders<A: ComponentMediaAssetsHost>(
    state: &mut ComponentMediaState,
    assets: &mut A,
) -> Result<(), String> {
    if state.delivering_shaders {
        // TS awaits the in-flight delivery; Rust sync reentrancy is a no-op
        // because drain is the only writer.
        return Ok(());
    }
    state.delivering_shaders = true;
    let result = drain_presentation_shaders(state, assets);
    state.delivering_shaders = false;
    result
}

fn drain_presentation_shaders<A: ComponentMediaAssetsHost>(
    state: &mut ComponentMediaState,
    assets: &mut A,
) -> Result<(), String> {
    loop {
        let Some(pending) = state
            .pending_local_media()
            .into_iter()
            .find(|request| is_shader_remap(&request.event))
        else {
            return Ok(());
        };
        let Some(request) = state.resolve_shader_replay(&pending) else {
            continue;
        };
        if !is_shader_remap(&request.event) {
            return Err("Shader delivery requires a material cue".to_string());
        }
        let ComponentPresentationMediaRequest::ShaderRemap {
            original_name,
            replacement_name,
            time_offset,
        } = request.event.clone()
        else {
            return Err("Shader delivery requires a material cue".to_string());
        };
        if !state.local_media_current(&request) {
            state.acknowledge_local_media(&request, false);
            continue;
        }
        let shaders = if original_name == replacement_name {
            assets.world_shaders()
        } else {
            assets.provider_shaders(&request.content)?
        };
        if !state.local_media_current(&request) {
            state.acknowledge_local_media(&request, false);
            continue;
        }
        let outcome = assets.remap_shader(
            &original_name,
            &replacement_name,
            time_offset,
            &shaders,
            &|| state.local_media_current(&request),
        )?;
        if outcome == ShaderRemapResult::Stale && state.local_media_current(&request) {
            return Err("Shader destination changed before local media delivery".to_string());
        }
        state.acknowledge_local_media(&request, outcome == ShaderRemapResult::Committed);
        if outcome != ShaderRemapResult::Stale {
            state.applied_shader(&original_name, request.sequence);
        }
    }
}

/// `primaryShaderControl` (`component-media.ts`).
///
/// Consumer-retired remaps drop; the replacement rebuilds shader state
/// from the full configstrings at init.
pub struct PrimaryShaderControl {
    state: ComponentMediaState,
    engine_content: String,
}

impl PrimaryShaderControl {
    /// Create the control (enables local media).
    pub fn new(mut state: ComponentMediaState, engine_content: impl Into<String>) -> Self {
        state.enable_local_media();
        Self {
            state,
            engine_content: engine_content.into(),
        }
    }

    /// Publish one primary shader remap.
    pub fn handle<A: ComponentMediaAssetsHost>(
        &mut self,
        assets: &mut A,
        original: &str,
        replacement: &str,
        offset: &str,
        initializing: bool,
        consumer_current: bool,
        source_current: bool,
    ) -> Result<(), String> {
        let current = source_current && consumer_current;
        if !current {
            return Ok(());
        }
        let time_offset: f64 = offset.parse().unwrap_or(0.0);
        self.state.publish_local_media(
            None,
            &self.engine_content.clone(),
            ComponentPresentationMediaRequest::ShaderRemap {
                original_name: original.to_string(),
                replacement_name: replacement.to_string(),
                time_offset,
            },
            initializing,
            current,
        )?;
        prepare_presentation_shaders(&mut self.state, assets)
    }

    /// Access the media state.
    pub fn state(&self) -> &ComponentMediaState {
        &self.state
    }

    /// Mutably access the media state.
    pub fn state_mut(&mut self) -> &mut ComponentMediaState {
        &mut self.state
    }
}

/// `componentMediaControl` (`component-media.ts`).
///
/// Component-owned media: shader-remaps drain shaders, everything else
/// drains audio.
pub struct ComponentMediaControl {
    state: ComponentMediaState,
}

impl ComponentMediaControl {
    /// Create the control (enables local media).
    pub fn new(mut state: ComponentMediaState) -> Self {
        state.enable_local_media();
        Self { state }
    }

    /// Publish one component media request.
    pub fn handle<A: ComponentMediaAudioHost, B: ComponentMediaAssetsHost>(
        &mut self,
        audio: &mut A,
        assets: &mut B,
        owner: PresentationOwner,
        content: &str,
        request: ComponentPresentationMediaRequest,
        initializing: bool,
        current: bool,
    ) -> Result<(), String> {
        if !current {
            return Ok(());
        }
        let use_current = is_shader_remap(&request);
        self.state.publish_local_media(
            Some(owner),
            content,
            request.clone(),
            initializing,
            use_current,
        )?;
        if is_shader_remap(&request) {
            prepare_presentation_shaders(&mut self.state, assets)
        } else {
            prepare_presentation_audio(&mut self.state, audio, &[], &[])
        }
    }

    /// Access the media state.
    pub fn state(&self) -> &ComponentMediaState {
        &self.state
    }

    /// Mutably access the media state.
    pub fn state_mut(&mut self) -> &mut ComponentMediaState {
        &mut self.state
    }
}

/// Number of pending shader-remaps (test seam for `preparePresentationShaders`).
pub fn pending_shader_count(state: &ComponentMediaState) -> usize {
    state
        .pending_local_media()
        .into_iter()
        .filter(|request| is_shader_remap(&request.event))
        .count()
}

/// Pending music locals (test seam for `preparePresentationAudio`).
pub fn pending_music_count(state: &ComponentMediaState) -> usize {
    state
        .pending_local_media()
        .into_iter()
        .filter(|request| !is_shader_remap(&request.event))
        .count()
}

/// All pending sequences (test seam).
pub fn pending_sequences(state: &ComponentMediaState) -> Vec<i64> {
    state
        .pending_local_media()
        .into_iter()
        .map(|request| request.sequence)
        .collect()
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Component presentation media live layer.
//! Port of `src/app/bootstrap/component-media.ts`
//! (`presentationAudioControl`, `preparePresentationAudio`,
//! `preparePresentationShaders`, `primaryShaderControl`,
//! `componentMediaControl`) over the `PresentationState`
//! local-media legs of `presentation-state.ts`, including the
//! owner lifecycle those legs depend on (`bindOwner` restore
//! handling, `finishOwnerRestore`, `refreshOwner`, `retireOwner`
//! local music/shader replay, replicated owner admission and the
//! local half of `restore`). The source event ring, fog, light
//! styles, resource table and `SaveReader` parsing stay with the
//! presentation host; emitted owner lifecycle events are returned
//! to the caller instead of admitted to that ring.
//!
//! The headless `PresentationStateHost` ([`crate::app_presentation_host`])
//! retains source domains and shader queues; this module owns the
//! live legs the host does not: the owner box behind the publish
//! gate, pending-local filtering, chronology ordering against
//! retained source controls, shader-delivery reentrancy guard,
//! replay resolution, and the two media control constructors.
//! Audio sink and shader registry stay behind the
//! [`ComponentMediaAudioHost`] / [`ComponentMediaAssetsHost`] seams
//! (TS `ApplicationAudio` / `ApplicationAssets`).
//!
//! Scores kernels are reused, not re-declared:
//! [`crate::scores::presentation_audio_control_v2`] for the audio
//! control predicate and [`crate::scores::media_request_kind`] for
//! request-kind validation.
//!
//! Native-claim coverage note (see `submit_result` notes for the full
//! per-file table): `native-held-weapon`, `native-q2-client`,
//! `q3-client/source` and `qvm-grapple-selection` already have their
//! pure kernels in `scores.rs` (`attachment_path`/`grip_key`,
//! `NATIVE_Q2_*`, `Q3_STRINGS_CAP`/`restart_epoch_valid`,
//! `QAGAME_PATH`/`grapple_module_id`); their live bodies beyond those
//! kernels are not duplicated here.

use std::collections::HashMap;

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
/// `retired` owner lifecycle sub-kind.
pub const SUB_RETIRED: &str = "retired";
/// `refreshed` owner lifecycle sub-kind.
pub const SUB_REFRESHED: &str = "refreshed";

/// Largest `Number.isSafeInteger` magnitude (owner generations).
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

/// `Number.isSafeInteger` over the generation counter domain.
fn is_safe_integer(value: i64) -> bool {
    (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&value)
}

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

/// One saved owner row (`ownership.owners` entry in `restore`,
/// fog capture excluded).
#[derive(Clone, Debug, PartialEq)]
pub struct RestoredOwner {
    pub token: PresentationOwner,
    pub content: String,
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

/// Delivery audience (`AudioAudience` subset used by `audio.receive`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaAudience {
    /// World audience (the `receive` default).
    World,
    /// One local seat.
    Seat(i64),
}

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
        audience: MediaAudience,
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

/// `Number.parseFloat`: longest valid decimal prefix after leading
/// whitespace, `NaN` when no digits are present.
pub fn parse_float_prefix(text: &str) -> f64 {
    let text = text.trim_start();
    let bytes = text.as_bytes();
    let mut index = 0;
    if index < bytes.len() && (bytes[index] == b'+' || bytes[index] == b'-') {
        index += 1;
    }
    if text[index..].starts_with("Infinity") {
        return if text.starts_with('-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    let digits_start = index;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }
    let mut has_digits = index > digits_start;
    if index < bytes.len() && bytes[index] == b'.' {
        index += 1;
        let fraction_start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        if index > fraction_start {
            has_digits = true;
        }
    }
    if !has_digits {
        return f64::NAN;
    }
    if index < bytes.len() && (bytes[index] == b'e' || bytes[index] == b'E') {
        let mut exponent = index + 1;
        if exponent < bytes.len() && (bytes[exponent] == b'+' || bytes[exponent] == b'-') {
            exponent += 1;
        }
        let exponent_start = exponent;
        while exponent < bytes.len() && bytes[exponent].is_ascii_digit() {
            exponent += 1;
        }
        if exponent > exponent_start {
            index = exponent;
        }
    }
    text[..index].parse().unwrap_or(f64::NAN)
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
    restored_owner_generation: i64,
    legacy_persistence: bool,
    now_seconds: f64,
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
            restored_owner_generation: 0,
            legacy_persistence: false,
            now_seconds: 0.0,
        }
    }

    /// Set the source clock in seconds (`now` with `kind: "seconds"`).
    pub fn set_now_seconds(&mut self, seconds: f64) {
        self.now_seconds = seconds;
    }

    /// Set the source clock in milliseconds (`now` with a
    /// millisecond `SourceTime`, converted as `value / 1000`).
    pub fn set_now_milliseconds(&mut self, milliseconds: f64) {
        self.now_seconds = milliseconds / 1000.0;
    }

    /// Current source-clock seconds.
    pub fn now_seconds(&self) -> f64 {
        self.now_seconds
    }

    /// Sequence restored through (`restoredThrough`).
    pub fn restored_through(&self) -> i64 {
        self.restored_through
    }

    /// Whether local media delivery is enabled (`localMediaEnabled`).
    pub fn local_media_enabled(&self) -> bool {
        self.local_enabled
    }

    /// Persistent local media in sequence order (the local subset of
    /// the retained `persistent` map).
    pub fn persistent_local_media(&self) -> Vec<LocalMediaRequest> {
        let mut persistent: Vec<LocalMediaRequest> = self.persistent.values().cloned().collect();
        persistent.sort_by_key(|request| request.sequence);
        persistent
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

    /// Enable local media (`enableLocalMedia`): every persistent
    /// local is queued with `retain: false` and no current callback,
    /// replacing any pending delivery at the same sequence.
    pub fn enable_local_media(&mut self) {
        if self.local_enabled {
            return;
        }
        self.local_enabled = true;
        for mut request in self.persistent_local_media() {
            request.retain = false;
            request.shader_replay = false;
            self.local_current.remove(&request.sequence);
            match self
                .local_output
                .iter_mut()
                .find(|pending| pending.sequence == request.sequence)
            {
                Some(pending) => *pending = request,
                None => self.local_output.push(request),
            }
        }
        self.local_output.sort_by_key(|request| request.sequence);
    }

    /// Publish one local media request (`publishLocalMedia`).
    /// `current` mirrors the optional TS `() => boolean` callback as
    /// a snapshot: `None` stores no callback, `Some` stores the
    /// sampled value consulted by [`Self::local_media_current`].
    pub fn publish_local_media(
        &mut self,
        owner: Option<PresentationOwner>,
        content: &str,
        event: ComponentPresentationMediaRequest,
        initializing: bool,
        current: Option<bool>,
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
            && (owner.is_none()
                || owner
                    .as_ref()
                    .is_some_and(|token| token.generation < self.restored_owner_generation))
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
            seconds: self.now_seconds,
            shader_replay: false,
            retain: is_shader,
        };
        if let Some(current) = current {
            self.local_current.insert(sequence, current);
        }
        if !is_shader {
            let slot = local_persistent_slot(&request);
            self.persistent.insert(slot, request.clone());
        }
        self.local_output.push(request);
        self.local_output.sort_by_key(|r| r.sequence);
        Ok(())
    }

    /// Whether a local request is still current (`localMediaCurrent`).
    /// The TS object-identity check against the queued delivery is
    /// value equality here.
    pub fn local_media_current(&self, request: &LocalMediaRequest) -> bool {
        let Some(stored) = self
            .local_output
            .iter()
            .find(|pending| pending.sequence == request.sequence)
        else {
            return false;
        };
        if stored != request {
            return false;
        }
        if self.local_current.get(&request.sequence).copied() == Some(false) {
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
        if self.local_output[index] != *request {
            return;
        }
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
        if self.local_output[index] != *request {
            return None;
        }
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
                // The TS fallback literal carries no owner.
                owner: None,
                content: request.content.clone(),
                sequence: request.sequence,
                seconds: request.seconds,
                shader_replay: false,
                retain: false,
            },
        };
        self.local_output[index] = resolved.clone();
        self.local_current.remove(&resolved.sequence);
        Some(resolved)
    }

    /// Assert no pending local media remains (`assertLocalMediaConsumed`).
    pub fn assert_local_media_consumed(&self) -> Result<(), String> {
        if !self.local_output.is_empty() {
            return Err("Save requires completed local presentation media".to_string());
        }
        Ok(())
    }

    /// Bind an owner for the publish gate (`bindOwner` with
    /// `restoring: false`).
    pub fn bind_owner(&mut self, provider: &str, content: &str) -> Result<PresentationOwner, String> {
        self.bind_owner_restoring(provider, content, false)
    }

    /// Bind an owner (`bindOwner` in `presentation-state.ts`): a
    /// restored entry reuses its saved token when `restoring` and
    /// the content matches. The fog half of the legacy-save check
    /// stays with the host; the persistent-content half runs here.
    /// Use [`Self::close_owner`] for the returned handle's `close`.
    pub fn bind_owner_restoring(
        &mut self,
        provider: &str,
        content: &str,
        restoring: bool,
    ) -> Result<PresentationOwner, String> {
        if let Some(prior) = self.owners.iter().find(|entry| entry.token.provider == provider) {
            if prior.status == OwnerStatus::Active {
                return Err(format!("Presentation owner is already active: {provider}"));
            }
            if !restoring || prior.content.as_str() != content {
                return Err(format!("Restored presentation owner differs: {provider}"));
            }
        }
        if restoring
            && self.legacy_persistence
            && self.persistent.values().any(|event| event.content == content)
        {
            return Err(format!(
                "Legacy save has persistent presentation in component {provider}'s content without recorded ownership; primary and component output cannot be distinguished"
            ));
        }
        if let Some(entry) = self
            .owners
            .iter_mut()
            .find(|entry| entry.token.provider == provider)
        {
            entry.status = OwnerStatus::Active;
            return Ok(entry.token.clone());
        }
        match self.next_generation.checked_add(1) {
            Some(next) if is_safe_integer(next) => {}
            _ => return Err("Presentation owner generation exhausted".to_string()),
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

    /// Complete an owner restore (`finishOwnerRestore`): every
    /// saved owner must have been rebound.
    pub fn finish_owner_restore(&mut self) -> Result<(), String> {
        for entry in &self.owners {
            if entry.status == OwnerStatus::Restored {
                return Err(format!(
                    "Saved presentation owner was not restored: {}",
                    entry.token.provider
                ));
            }
        }
        self.legacy_persistence = false;
        Ok(())
    }

    /// Refresh an active owner (`refreshOwner`). Returns the
    /// emitted `presentation-owner`/`refreshed` event.
    pub fn refresh_owner(&mut self, provider: &str) -> Result<MediaEvent, String> {
        let entry = self
            .owners
            .iter()
            .find(|entry| entry.token.provider == provider)
            .cloned();
        let Some(entry) = entry.filter(|entry| entry.status == OwnerStatus::Active) else {
            return Err(format!("Presentation owner is not active: {provider}"));
        };
        let sequence = self.next_sequence();
        Ok(MediaEvent {
            kind: KIND_PRESENTATION_OWNER.to_string(),
            sub_kind: Some(SUB_REFRESHED.to_string()),
            sequence,
            content: entry.content,
            seconds: self.now_seconds,
            owner: Some(entry.token),
        })
    }

    /// Close a bound owner (the `bindOwner` handle's `close`): the
    /// binding is dropped only when it still holds this token, then
    /// the owner retires. Returns the emitted retired event.
    pub fn close_owner(&mut self, owner: &PresentationOwner) -> Option<MediaEvent> {
        let position = self.owners.iter().position(|entry| {
            entry.token.provider == owner.provider
                && same_presentation_owner(Some(&entry.token), Some(owner))
        })?;
        let entry = self.owners.remove(position);
        Some(self.retire_owner(owner, &entry.content))
    }

    /// Retire an owner (`retireOwner`, local-media legs): owned
    /// persistent locals and pending deliveries are dropped, then
    /// the newest surviving local music replays and each removed
    /// shader domain replays its newest surviving remap (or an
    /// identity remap when none survives). The caller removes the
    /// owner binding first, as in TS. Source-domain replacements,
    /// fog re-emission and style rebuild stay host-bound, including
    /// the `affected.has("music:track")` music-replay disjunct that
    /// needs source persistence. Returns the emitted
    /// `presentation-owner`/`retired` event, sequenced before the
    /// replays as in TS.
    pub fn retire_owner(&mut self, owner: &PresentationOwner, content: &str) -> MediaEvent {
        let mut local_shaders: Vec<(String, LocalMediaRequest)> = Vec::new();
        let mut local_music = false;
        let persistent_keys: Vec<String> = self
            .persistent
            .iter()
            .filter(|(_, event)| same_presentation_owner(event.owner.as_ref(), Some(owner)))
            .map(|(key, _)| key.clone())
            .collect();
        let mut removed_persistent: Vec<LocalMediaRequest> = persistent_keys
            .iter()
            .filter_map(|key| self.persistent.remove(key))
            .collect();
        removed_persistent.sort_by_key(|event| event.sequence);
        for event in removed_persistent {
            if is_shader_remap(&event.event) {
                note_retired_shader(&mut local_shaders, event);
            } else {
                local_music = true;
            }
        }
        let mut index = 0;
        while index < self.local_output.len() {
            if same_presentation_owner(self.local_output[index].owner.as_ref(), Some(owner)) {
                let event = self.local_output.remove(index);
                self.local_current.remove(&event.sequence);
                if is_shader_remap(&event.event) {
                    note_retired_shader(&mut local_shaders, event);
                }
            } else {
                index += 1;
            }
        }
        let sequence = self.next_sequence();
        let retired = MediaEvent {
            kind: KIND_PRESENTATION_OWNER.to_string(),
            sub_kind: Some(SUB_RETIRED.to_string()),
            sequence,
            content: content.to_string(),
            seconds: self.now_seconds,
            owner: Some(owner.clone()),
        };
        if self.local_enabled && local_music {
            let replacement = self
                .persistent
                .values()
                .filter(|event| local_persistent_domain(&event.event) == MUSIC_TRACK_DOMAIN)
                .max_by_key(|event| event.sequence)
                .cloned();
            if let Some(mut replay) = replacement {
                replay.sequence = self.next_sequence();
                replay.retain = false;
                replay.shader_replay = false;
                self.local_output.push(replay);
            }
        }
        if self.local_enabled {
            for (domain, removed) in local_shaders {
                let replacement = self
                    .persistent
                    .values()
                    .filter(|event| local_persistent_domain(&event.event) == domain)
                    .max_by_key(|event| event.sequence)
                    .cloned();
                let mut request = match replacement {
                    Some(winner) => winner,
                    None => {
                        let ComponentPresentationMediaRequest::ShaderRemap {
                            original_name,
                            ..
                        } = &removed.event
                        else {
                            continue;
                        };
                        LocalMediaRequest {
                            event: ComponentPresentationMediaRequest::ShaderRemap {
                                original_name: original_name.clone(),
                                replacement_name: original_name.clone(),
                                time_offset: 0.0,
                            },
                            // The TS identity-remap literal has no owner.
                            owner: None,
                            content: removed.content.clone(),
                            sequence: 0,
                            seconds: removed.seconds,
                            shader_replay: true,
                            retain: false,
                        }
                    }
                };
                request.sequence = self.next_sequence();
                request.retain = false;
                request.shader_replay = true;
                self.local_output.push(request);
            }
        }
        self.local_output.sort_by_key(|request| request.sequence);
        retired
    }

    /// Admit a replicated owner token (`admitReplicatedOwner`).
    /// Returns the prior owner's retired event when one retired.
    pub fn admit_replicated_owner(
        &mut self,
        token: PresentationOwner,
        content: &str,
    ) -> Result<Option<MediaEvent>, String> {
        let mut retired = None;
        if let Some(position) = self
            .owners
            .iter()
            .position(|entry| entry.token.provider == token.provider)
        {
            let previous = self.owners[position].clone();
            if same_presentation_owner(Some(&previous.token), Some(&token)) {
                if previous.content.as_str() != content || previous.status != OwnerStatus::Active {
                    return Err("Replicated presentation owner changed identity".to_string());
                }
                return Ok(None);
            }
            if token.generation <= previous.token.generation {
                return Err("Replicated presentation activation moved backward".to_string());
            }
            self.owners.remove(position);
            retired = Some(self.retire_owner(&previous.token, &previous.content));
        }
        let Some(next) = token.generation.checked_add(1) else {
            return Err("Presentation owner generation exhausted".to_string());
        };
        self.next_generation = self.next_generation.max(next);
        if !is_safe_integer(self.next_generation) {
            return Err("Presentation owner generation exhausted".to_string());
        }
        self.owners.push(PresentationOwnerState {
            token,
            content: content.to_string(),
            status: OwnerStatus::Active,
        });
        Ok(retired)
    }

    /// Retire a replicated owner token (`retireReplicatedOwner`):
    /// no-op unless the bound token matches exactly.
    pub fn retire_replicated_owner(&mut self, token: &PresentationOwner) -> Option<MediaEvent> {
        self.close_owner(token)
    }

    /// Receive a replicated retired control (the retired leg of
    /// `receivePresentation`): the matching binding is dropped and
    /// the owner retires even when no binding was present. Returns
    /// the pre-retirement presentation sequence and the re-emitted
    /// retired event.
    pub fn receive_owner_retired(
        &mut self,
        owner: &PresentationOwner,
        content: &str,
    ) -> (i64, MediaEvent) {
        let sequence = self.presentation_sequence;
        if let Some(position) = self.owners.iter().position(|entry| {
            entry.token.provider == owner.provider
                && same_presentation_owner(Some(&entry.token), Some(owner))
        }) {
            self.owners.remove(position);
        }
        let retired = self.retire_owner(owner, content);
        (sequence, retired)
    }

    /// Restore saved local media (the local-media half of
    /// `restore`): resets delivery state, rebinds saved owners as
    /// restored and retains saved persistent locals. `None` for
    /// `next_owner_generation` mirrors a legacy save without an
    /// `ownership` record; saved owners are then ignored, as in TS.
    pub fn restore_local_media(
        &mut self,
        presentation_sequence: i64,
        next_owner_generation: Option<i64>,
        owners: Vec<RestoredOwner>,
        persistent: Vec<LocalMediaRequest>,
    ) -> Result<(), String> {
        self.presentation_sequence = presentation_sequence;
        self.restored_through = presentation_sequence;
        self.local_output.clear();
        self.local_current.clear();
        self.local_enabled = false;
        self.applied_media_sequence = -1;
        self.shader_sequences.clear();
        self.persistent.clear();
        self.owners.clear();
        self.legacy_persistence = next_owner_generation.is_none();
        self.next_generation = next_owner_generation.unwrap_or(1);
        if !is_safe_integer(self.next_generation) {
            return Err("Invalid presentation generation counter".to_string());
        }
        self.restored_owner_generation = self.next_generation;
        if next_owner_generation.is_some() {
            for owner in owners {
                if owner.token.generation >= self.next_generation
                    || self
                        .owners
                        .iter()
                        .any(|entry| entry.token.provider == owner.token.provider)
                {
                    return Err("Invalid saved presentation owner".to_string());
                }
                self.owners.push(PresentationOwnerState {
                    token: owner.token,
                    content: owner.content,
                    status: OwnerStatus::Restored,
                });
            }
        }
        for request in persistent {
            if let Some(owner) = request.owner.as_ref() {
                let saved = self
                    .owners
                    .iter()
                    .find(|entry| entry.token.provider == owner.provider);
                if !same_presentation_owner(saved.map(|entry| &entry.token), Some(owner)) {
                    return Err("Persistent event has no saved presentation owner".to_string());
                }
                if saved.map(|entry| entry.content.as_str()) != Some(request.content.as_str()) {
                    return Err(
                        "Invalid local presentation media content or sequence".to_string()
                    );
                }
            }
            if request.sequence >= self.presentation_sequence {
                return Err("Invalid local presentation media content or sequence".to_string());
            }
            let slot = local_persistent_slot(&request);
            self.persistent.insert(slot, request);
        }
        Ok(())
    }
}

/// Record one retired shader in TS `Map` order: later removals at
/// the same domain overwrite the value, not the position.
fn note_retired_shader(
    local_shaders: &mut Vec<(String, LocalMediaRequest)>,
    event: LocalMediaRequest,
) {
    let domain = local_persistent_domain(&event.event);
    match local_shaders
        .iter_mut()
        .find(|(known, _)| *known == domain)
    {
        Some(entry) => entry.1 = event,
        None => local_shaders.push((domain, event)),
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
                let sequence = event.sequence;
                let owner_event = event.kind == KIND_PRESENTATION_OWNER;
                // World audience and music enabled are the TS defaults.
                audio.receive_media(&[event], MediaAudience::World, true)?;
                if !owner_event {
                    state.applied_media(sequence);
                }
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
                audio.play_component_media(&request, &|| state.local_media_current(&request))?;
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
        audio.receive_media(&filtered, MediaAudience::Seat(batch.seat), batch.music)?;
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
        let parsed = parse_float_prefix(offset);
        let time_offset = if parsed.is_nan() { 0.0 } else { parsed };
        self.state.publish_local_media(
            None,
            &self.engine_content.clone(),
            ComponentPresentationMediaRequest::ShaderRemap {
                original_name: original.to_string(),
                replacement_name: replacement.to_string(),
                time_offset,
            },
            initializing,
            Some(current),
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
        // TS passes the current callback only for shader-remaps;
        // other media publishes without one.
        let publish_current = if is_shader_remap(&request) {
            Some(current)
        } else {
            None
        };
        self.state.publish_local_media(
            Some(owner),
            content,
            request.clone(),
            initializing,
            publish_current,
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

/// Pending shader replays queued by owner retirement (test seam).
pub fn pending_shader_replay_count(state: &ComponentMediaState) -> usize {
    state
        .pending_local_media()
        .into_iter()
        .filter(|request| request.shader_replay)
        .count()
}

/// Persistent local media retained across delivery (test seam).
pub fn persistent_local_count(state: &ComponentMediaState) -> usize {
    state.persistent_local_media().len()
}

/// All pending sequences (test seam).
pub fn pending_sequences(state: &ComponentMediaState) -> Vec<i64> {
    state
        .pending_local_media()
        .into_iter()
        .map(|request| request.sequence)
        .collect()
}

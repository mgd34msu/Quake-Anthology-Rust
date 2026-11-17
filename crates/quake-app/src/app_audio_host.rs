// SPDX-License-Identifier: GPL-2.0-or-later
//! Application audio host.
//! Port of `src/app/bootstrap/audio.ts` (`ApplicationAudio`,
//! `uniqueByActor`, output/device selection, volume/geometry kernels).
//!
//! The `UnifiedAudio` engine, sound banks, and music player stay
//! behind the [`AudioHost`] seam; output fallback, volume clamping,
//! geometry toggling, actor dedup, and `prepareEnvironment`
//! (geometry arming, environment-resource load decisions, reverb
//! trace mapping, environment-seat installs) are real.

use std::collections::HashMap;

/// Audio output formats (`AudioOutputFormat` in `audio/output.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioOutputFormat {
    /// 16-bit mono.
    Mono16,
    /// 16-bit stereo.
    Stereo16,
}

/// Default effects volume (0.7).
pub const DEFAULT_EFFECTS_VOLUME: f64 = 0.7;

/// `uniqueByActor`: first occurrence wins; actors are bucketed by
/// slot and generation so the scan is linear.
pub fn unique_by_actor<T>(items: &[T], actor_of: impl Fn(&T) -> (u32, u32)) -> Vec<usize> {
    let mut buckets: HashMap<(u32, u32), Vec<(u32, u32)>> = HashMap::new();
    let mut kept: Vec<usize> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let id = actor_of(item);
        match buckets.get(&id) {
            None => {
                buckets.insert(id, vec![id]);
                kept.push(index);
            }
            Some(bucket) => {
                if !bucket.contains(&id) {
                    if let Some(entry) = buckets.get_mut(&id) {
                        entry.push(id);
                    }
                    kept.push(index);
                }
            }
        }
    }
    kept
}

/// Clamp a volume read from cvars to 0..=1 (`effectsVolume`/`musicVolume`).
pub fn clamp_volume(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

/// Geometry acoustics follow `s_geometryAcoustics` (`syncGeometry`).
pub fn geometry_acoustics_enabled(cvar: Option<f64>) -> bool {
    cvar.unwrap_or(0.0) != 0.0
}

/// Output-device open state machine for `ApplicationAudio::new`.
///
/// A missing device name opens the system default; a named device
/// that fails falls back to the default with a printed warning, and
/// a default that fails is fatal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceOpenOutcome {
    pub opened_default: bool,
    pub warning: Option<String>,
}

pub fn open_output_device(device_name: Option<&str>, mut try_open: impl FnMut(Option<&str>) -> Result<(), String>) -> Result<DeviceOpenOutcome, String> {
    match try_open(device_name) {
        Ok(()) => Ok(DeviceOpenOutcome {
            opened_default: device_name.is_none(),
            warning: None,
        }),
        Err(error) => {
            let Some(name) = device_name else {
                return Err(error);
            };
            let warning = format!("Audio output {name} unavailable: {error}. Using system default.\n");
            match try_open(None) {
                Ok(()) => Ok(DeviceOpenOutcome {
                    opened_default: true,
                    warning: Some(warning),
                }),
                Err(fallback) => Err(fallback),
            }
        }
    }
}

/// Host seam for the `UnifiedAudio` engine and music control.
pub trait AudioHost {
    fn open_device(&mut self, device: Option<&str>) -> Result<(), String>;
    fn set_effects_volume(&mut self, volume: f64);
    fn set_music_volume(&mut self, volume: f64);
    fn engine_volume(&self) -> f64;
    /// `engine.setGeometryTransmission(active ? geometry : null)`;
    /// `active` already folds in whether a geometry trace has been
    /// armed by `prepareEnvironment`. Default: no geometry engine.
    fn set_geometry_transmission(&mut self, _active: bool) {}
}

/// `ApplicationAudio` ownership kernel over an [`AudioHost`].
///
/// Volume cvars (`volume`/`bgmvolume`) shadow the local fields while
/// bound; geometry transmission toggles on `s_geometryAcoustics`.
pub struct ApplicationAudioKernel<H: AudioHost> {
    host: H,
    volume: f64,
    music_volume: f64,
    volume_cvars: Option<(Option<f64>, Option<f64>)>,
    geometry_enabled: bool,
    geometry_armed: bool,
    environment_installed: bool,
    closed: bool,
    seed: u32,
}

impl<H: AudioHost> ApplicationAudioKernel<H> {
    pub fn new(host: H, seed: u32, device_name: Option<&str>) -> Result<Self, String> {
        let mut kernel = Self {
            host,
            volume: DEFAULT_EFFECTS_VOLUME,
            music_volume: DEFAULT_EFFECTS_VOLUME,
            volume_cvars: None,
            geometry_enabled: false,
            geometry_armed: false,
            environment_installed: false,
            closed: false,
            seed,
        };
        open_output_device(device_name, |device| kernel.host.open_device(device))?;
        Ok(kernel)
    }

    pub fn seed(&self) -> u32 {
        self.seed
    }

    /// `bindVolumeCvars`: only binds when both cvars exist.
    pub fn bind_volume_cvars(&mut self, volume: Option<f64>, bgmvolume: Option<f64>) {
        if volume.is_none() || bgmvolume.is_none() {
            return;
        }
        self.volume_cvars = Some((volume, bgmvolume));
        let effects = self.effects_volume();
        let music = self.music_volume();
        self.host.set_effects_volume(effects);
        self.host.set_music_volume(music);
    }

    pub fn effects_volume(&self) -> f64 {
        match &self.volume_cvars {
            Some((volume, _)) => clamp_volume(volume.unwrap_or(self.volume)),
            None => self.volume,
        }
    }

    pub fn music_volume(&self) -> f64 {
        match &self.volume_cvars {
            Some((_, bgmvolume)) => clamp_volume(bgmvolume.unwrap_or(self.music_volume)),
            None => self.music_volume,
        }
    }

    pub fn set_effects_volume(&mut self, value: f64) {
        self.volume = value;
        if let Some((volume, _)) = &mut self.volume_cvars {
            *volume = Some(value);
        }
        self.host.set_effects_volume(value);
    }

    pub fn set_music_volume(&mut self, value: f64) {
        self.music_volume = value;
        if let Some((_, bgmvolume)) = &mut self.volume_cvars {
            *bgmvolume = Some(value);
        }
        self.host.set_music_volume(value);
    }

    /// `syncGeometry`: transmission follows the cvar. The engine
    /// is only notified on a change, and receives the geometry
    /// trace only once `prepareEnvironment` has armed one
    /// (`enabled ? this.geometry : null`, geometry starts null).
    /// Returns the cvar flag itself, armed or not.
    pub fn sync_geometry(&mut self, cvar: Option<f64>) -> bool {
        let enabled = geometry_acoustics_enabled(cvar);
        if enabled != self.geometry_enabled {
            self.geometry_enabled = enabled;
            self.host
                .set_geometry_transmission(enabled && self.geometry_armed);
        }
        self.geometry_enabled
    }

    /// Whether `prepareEnvironment` has armed a geometry trace
    /// (`this.geometry !== null` in TS).
    pub fn geometry_armed(&self) -> bool {
        self.geometry_armed
    }

    /// Whether the engine currently receives geometry
    /// transmission: armed and enabled by `s_geometryAcoustics`.
    pub fn transmission_active(&self) -> bool {
        self.geometry_armed && self.geometry_enabled
    }

    /// Whether reverb definitions are installed
    /// (`this.environment !== null` in TS). A skipped
    /// `prepareEnvironment` re-run leaves a prior install in
    /// place, exactly like the TS early returns.
    pub fn environment_installed(&self) -> bool {
        self.environment_installed
    }

    /// Geometry half of `prepareEnvironment`: a missing numeric
    /// timing profile is fatal before anything is armed. Arming
    /// first re-sends transmission under the pre-sync flag, then
    /// `syncGeometry` re-reads the cvar.
    pub fn prepare_geometry(
        &mut self,
        timing_present: bool,
        geometry_cvar: Option<f64>,
    ) -> Result<bool, String> {
        if !timing_present {
            return Err("Audio geometry has no numeric profile".to_string());
        }
        self.geometry_armed = true;
        self.host.set_geometry_transmission(self.geometry_enabled);
        self.sync_geometry(geometry_cvar);
        Ok(self.transmission_active())
    }

    /// Full `prepareEnvironment` over host-supplied resource
    /// loading/parsing. Returns the parsed definitions to store
    /// engine-side, or `None` for every TS early return
    /// (disabled selection, missing optional default file,
    /// unparsable optional file, closed during load).
    pub fn prepare_environment<D>(
        &mut self,
        timing_present: bool,
        geometry_cvar: Option<f64>,
        selection: &EnvironmentSelection,
        audio_content: &str,
        load_text: impl FnMut(&EnvironmentRequest) -> Result<Option<String>, String>,
        parse: impl FnMut(&str, &mut dyn FnMut(&str)) -> Result<D, String>,
        print: &mut dyn FnMut(&str),
    ) -> Result<Option<D>, String> {
        self.prepare_geometry(timing_present, geometry_cvar)?;
        let Some(request) = environment_request(selection, audio_content) else {
            return Ok(None);
        };
        let closed = self.closed;
        let definitions = load_environment_definitions(
            &request,
            || closed,
            load_text,
            parse,
            print,
        )?;
        if definitions.is_some() {
            self.environment_installed = true;
        }
        Ok(definitions)
    }

    pub fn reset_round(&mut self) {
        self.host.set_effects_volume(self.effects_volume());
        self.host.set_music_volume(self.music_volume());
    }

    /// `close`: idempotent; the geometry trace and its enable
    /// flag are dropped (`geometry = null`,
    /// `geometryEnabled = false`). Installed environment
    /// definitions are retained, as in TS.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.geometry_armed = false;
        self.geometry_enabled = false;
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }
}

/// Default reverb-environments resource (`sound/default.environments`).
pub const DEFAULT_ENVIRONMENTS_PATH: &str = "sound/default.environments";

/// Shared audio trace policy contents mask (`contentsMask: 3`).
pub const AUDIO_TRACE_CONTENTS_MASK: i64 = 3;

/// Shared audio trace leaf-contents mode (`leafContents: "merged"`).
pub const AUDIO_TRACE_LEAF_CONTENTS: &str = "merged";

/// Surface flag marking a sky hit (`(flags & 4) !== 0`).
pub const SURFACE_FLAG_SKY: i64 = 4;

/// Presentation environment selection
/// (`recipe.presentation.environment` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnvironmentSelection {
    /// `kind: "disabled"`: geometry still arms, no file loads.
    Disabled,
    /// `kind: "audio-content"`: the optional default file under
    /// the presentation audio content.
    AudioContent,
    /// `kind: "selected"`: an explicit, required resource.
    Selected { content: String, path: String },
}

/// Resolved environment resource request; `selected` resources
/// are required, the audio-content default is optional.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvironmentRequest {
    pub content: String,
    pub path: String,
    pub selected: bool,
}

/// Selection resolution in `prepareEnvironment`: `None` is the
/// disabled early return (after geometry arming).
pub fn environment_request(
    selection: &EnvironmentSelection,
    audio_content: &str,
) -> Option<EnvironmentRequest> {
    match selection {
        EnvironmentSelection::Disabled => None,
        EnvironmentSelection::Selected { content, path } => Some(EnvironmentRequest {
            content: content.clone(),
            path: path.clone(),
            selected: true,
        }),
        EnvironmentSelection::AudioContent => Some(EnvironmentRequest {
            content: audio_content.to_string(),
            path: DEFAULT_ENVIRONMENTS_PATH.to_string(),
            selected: false,
        }),
    }
}

/// Resource half of `prepareEnvironment`. `load_text` reports a
/// missing resource as `Ok(None)` (resolve returned null) and
/// propagates mount/read failures as `Err`; only `parse`
/// failures take the optional-file branch, exactly like the TS
/// `try` placement. `is_closed` is re-read at the TS checkpoints
/// so a close during the load discards the install; a close
/// after a parse failure rethrows even for the optional file.
pub fn load_environment_definitions<D>(
    request: &EnvironmentRequest,
    is_closed: impl Fn() -> bool,
    mut load_text: impl FnMut(&EnvironmentRequest) -> Result<Option<String>, String>,
    mut parse: impl FnMut(&str, &mut dyn FnMut(&str)) -> Result<D, String>,
    print: &mut dyn FnMut(&str),
) -> Result<Option<D>, String> {
    let Some(text) = load_text(request)? else {
        if request.selected {
            return Err(format!(
                "Required environment resource is missing: {}/{}",
                request.content, request.path
            ));
        }
        return Ok(None);
    };
    let definitions = match parse(&text, print) {
        Ok(definitions) => definitions,
        Err(error) => {
            if request.selected || is_closed() {
                return Err(error);
            }
            print(&format!("Sound environments unavailable: {error}\n"));
            return Ok(None);
        }
    };
    if is_closed() {
        return Ok(None);
    }
    Ok(Some(definitions))
}

/// Trace volume for the shared scene query (`point` vs `box`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AudioTraceShape {
    Point,
    Box {
        min: (f64, f64, f64),
        max: (f64, f64, f64),
    },
}

/// Reverb trace volumes collapse to a point only when both
/// bounds are exactly zero.
pub fn audio_trace_shape(mins: (f64, f64, f64), maxs: (f64, f64, f64)) -> AudioTraceShape {
    if mins.0 == 0.0 && mins.1 == 0.0 && mins.2 == 0.0 && maxs.0 == 0.0 && maxs.1 == 0.0 && maxs.2 == 0.0 {
        AudioTraceShape::Point
    } else {
        AudioTraceShape::Box { min: mins, max: maxs }
    }
}

/// One shared-policy scene trace, as issued by both the
/// geometry-transmission closure and the reverb environment
/// trace in `prepareEnvironment` (world target, Q2 policy,
/// contents mask 3, merged leaf contents). Actors use this
/// module's `(slot, generation)` form.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioTraceRequest {
    pub start: (f64, f64, f64),
    pub end: (f64, f64, f64),
    pub shape: AudioTraceShape,
    pub pass_actor: Option<(u32, u32)>,
    pub contents_mask: i64,
    pub leaf_contents: &'static str,
}

pub fn audio_trace_request(
    start: (f64, f64, f64),
    end: (f64, f64, f64),
    shape: AudioTraceShape,
    pass_actor: Option<(u32, u32)>,
) -> AudioTraceRequest {
    AudioTraceRequest {
        start,
        end,
        shape,
        pass_actor,
        contents_mask: AUDIO_TRACE_CONTENTS_MASK,
        leaf_contents: AUDIO_TRACE_LEAF_CONTENTS,
    }
}

/// Geometry-transmission traces are always point traces from
/// the listener origin to the sound position.
pub fn geometry_trace_request(
    listener_origin: (f64, f64, f64),
    position: (f64, f64, f64),
    listener_actor: Option<(u32, u32)>,
) -> AudioTraceRequest {
    audio_trace_request(listener_origin, position, AudioTraceShape::Point, listener_actor)
}

/// Mapped reverb trace result (`AudioTrace` in
/// `audio/environments.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct AudioTraceHit {
    pub fraction: f64,
    pub end: (f64, f64, f64),
    pub material: Option<String>,
    pub sky: bool,
}

/// Scene-trace results must honor the Q2 shared query policy;
/// an absent or empty surface material maps to `None` and
/// absent surface flags count as zero.
pub fn audio_trace_hit(
    is_q2: bool,
    fraction: f64,
    end: (f64, f64, f64),
    surface_material: Option<&str>,
    surface_flags: Option<i64>,
) -> Result<AudioTraceHit, String> {
    if !is_q2 {
        return Err("Audio trace did not honor its shared query policy".to_string());
    }
    Ok(AudioTraceHit {
        fraction,
        end,
        material: match surface_material {
            Some(material) if !material.is_empty() => Some(material.to_string()),
            _ => None,
        },
        sky: (surface_flags.unwrap_or(0) & SURFACE_FLAG_SKY) != 0,
    })
}

/// `sceneFor`: the seat's own scene where one was supplied for
/// the frame, else the prepared fallback scene.
pub fn scene_for_seat<'a, S: PartialEq, T>(
    seat_scenes: &'a [(S, T)],
    seat: &S,
    fallback: &'a T,
) -> &'a T {
    match seat_scenes.iter().find(|(value, _)| value == seat) {
        Some((_, scene)) => scene,
        None => fallback,
    }
}

/// The reverb trace runs against the seat's *current*
/// listener; a seat with none is an error, never a fallback.
pub fn current_listener_index<S: PartialEq>(listener_seats: &[S], seat: &S) -> Result<usize, String> {
    listener_seats
        .iter()
        .position(|value| value == seat)
        .ok_or_else(|| "Reverb seat has no current listener".to_string())
}

/// Frame prune of `environmentSeats`: seats without a current
/// listener drop out (TS splices from the back; order of the
/// survivors is preserved either way).
pub fn prune_environment_seats<S: PartialEq>(seats: &mut Vec<S>, listener_seats: &[S]) {
    seats.retain(|seat| listener_seats.contains(seat));
}

/// Frame install scan: listeners not yet in `installed` are
/// returned for `engine.setEnvironment` and recorded as they
/// are found, so a repeated seat installs once per frame.
/// Callers gate this on definitions being installed
/// (`this.environment !== null` in TS).
pub fn environment_seats_to_install<S: PartialEq + Clone>(
    installed: &mut Vec<S>,
    listener_seats: &[S],
) -> Vec<S> {
    let mut fresh = Vec::new();
    for seat in listener_seats {
        if !installed.contains(seat) {
            installed.push(seat.clone());
            fresh.push(seat.clone());
        }
    }
    fresh
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        opened: Vec<Option<String>>,
        effects: f64,
        music: f64,
        fail_default: bool,
    }

    impl Host {
        fn new() -> Self {
            Self {
                opened: Vec::new(),
                effects: 0.0,
                music: 0.0,
                fail_default: false,
            }
        }
    }

    impl AudioHost for Host {
        fn open_device(&mut self, device: Option<&str>) -> Result<(), String> {
            self.opened.push(device.map(|name| name.to_string()));
            match device {
                Some("broken") => Err("no such device".to_string()),
                None if self.fail_default => Err("default gone".to_string()),
                _ => Ok(()),
            }
        }
        fn set_effects_volume(&mut self, volume: f64) {
            self.effects = volume;
        }
        fn set_music_volume(&mut self, volume: f64) {
            self.music = volume;
        }
        fn engine_volume(&self) -> f64 {
            self.effects
        }
    }

    #[test]
    fn unique_by_actor_keeps_first_occurrence() {
        let items = vec![(1, 1), (1, 1), (2, 0), (1, 1), (2, 1)];
        assert_eq!(unique_by_actor(&items, |item| *item), vec![0, 2, 4]);
        assert_eq!(unique_by_actor::<(u32, u32)>(&[], |item| *item), Vec::<usize>::new());
    }

    #[test]
    fn volume_clamps_to_unit_range() {
        assert_eq!(clamp_volume(-2.0), 0.0);
        assert_eq!(clamp_volume(0.4), 0.4);
        assert_eq!(clamp_volume(9.0), 1.0);
    }

    #[test]
    fn geometry_follows_cvar() {
        assert!(!geometry_acoustics_enabled(None));
        assert!(!geometry_acoustics_enabled(Some(0.0)));
        assert!(geometry_acoustics_enabled(Some(1.0)));
    }

    #[test]
    fn named_device_falls_back_with_warning() {
        let outcome = open_output_device(Some("broken"), |device| match device {
            Some("broken") => Err("no such device".to_string()),
            _ => Ok(()),
        })
        .unwrap();
        assert!(outcome.opened_default);
        assert!(outcome.warning.unwrap().contains("Using system default"));
    }

    #[test]
    fn default_device_failure_is_fatal() {
        assert!(open_output_device(None, |_| Err("gone".to_string())).is_err());
    }

    #[test]
    fn kernel_volumes_follow_cvars_when_bound() {
        let kernel = ApplicationAudioKernel::new(Host::new(), 7, None).unwrap();
        assert_eq!(kernel.seed(), 7);
        assert_eq!(kernel.effects_volume(), DEFAULT_EFFECTS_VOLUME);

        let mut kernel = ApplicationAudioKernel::new(Host::new(), 7, None).unwrap();
        kernel.bind_volume_cvars(Some(0.25), Some(0.75));
        assert_eq!(kernel.effects_volume(), 0.25);
        assert_eq!(kernel.music_volume(), 0.75);
        kernel.set_effects_volume(0.5);
        assert_eq!(kernel.effects_volume(), 0.5);
        // Unbound registries are ignored entirely.
        let mut kernel = ApplicationAudioKernel::new(Host::new(), 7, None).unwrap();
        kernel.bind_volume_cvars(Some(0.25), None);
        assert_eq!(kernel.effects_volume(), DEFAULT_EFFECTS_VOLUME);
    }

    #[test]
    fn kernel_geometry_and_close() {
        let mut kernel = ApplicationAudioKernel::new(Host::new(), 1, None).unwrap();
        assert!(!kernel.sync_geometry(Some(0.0)));
        assert!(kernel.sync_geometry(Some(1.0)));
        assert!(kernel.sync_geometry(Some(1.0)));
        kernel.close();
        assert!(kernel.is_closed());
        kernel.close();
    }
}

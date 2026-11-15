// SPDX-License-Identifier: GPL-2.0-or-later
//! Application audio host.
//! Port of `src/app/bootstrap/audio.ts` (`ApplicationAudio`,
//! `uniqueByActor`, output/device selection, volume/geometry kernels).
//!
//! The `UnifiedAudio` engine, sound banks, and music player stay
//! behind the [`AudioHost`] seam; output fallback, volume clamping,
//! geometry toggling, and actor dedup are real and tested.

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

    /// `syncGeometry`: transmission follows the cvar.
    pub fn sync_geometry(&mut self, cvar: Option<f64>) -> bool {
        let enabled = geometry_acoustics_enabled(cvar);
        if enabled != self.geometry_enabled {
            self.geometry_enabled = enabled;
        }
        self.geometry_enabled
    }

    pub fn reset_round(&mut self) {
        self.host.set_effects_volume(self.effects_volume());
        self.host.set_music_volume(self.music_volume());
    }

    pub fn close(&mut self) {
        self.closed = true;
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }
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

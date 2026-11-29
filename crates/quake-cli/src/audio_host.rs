// SPDX-License-Identifier: GPL-2.0-or-later
//! Live audio output host bridging `quake-audio`'s [`UnifiedAudio`] + [`MusicPlayer`]
//! to `quake-platform`'s [`NativeSdlAudioDevice`] and [`NativeVorbisDecoder`]
//! (with silent buffered fallback for headless runs).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

use quake_audio::engine::{
    AudioAudience, AudioDevice, AudioDeviceError, AudioDeviceFactory, AudioDeviceOptions,
    AudioDeviceState, AudioListener, AudioStreamTarget, BufferedAudioDevice, PlaySound, SoundAsset,
    SoundOrigin, UnifiedAudio, UnifiedAudioOptions,
};
use quake_audio::geometry::{geometry_transmission, AudioGeometryHit};
use quake_audio::music::{
    remap_q2_music_track, BoxStream, MusicPlayer, MusicVolumeMode, PcmStream, Q2SoundtrackProfile,
    SharedStream,
};
use quake_audio::output::{AudioOutputFormat, EncodedPcm, DEFAULT_AUDIO_OUTPUT_FORMAT};
use quake_audio::realtime::{
    geometry_occlusion_lpf, probe_acoustic_environment, spsc_channel, AcousticEnvironment,
    AcousticProbeHit, RealtimeAudioCommand, RealtimeAudioMixer, SharedPcmClip, SpatialVoiceProfile,
    SpscConsumer, SpscProducer,
};
use quake_audio::streams::MemoryPcmStream;
use quake_audio::types::SoundFamily;
use quake_audio::wav::{decode_q3_wav, decode_quake_wav, PcmSound};
use quake_cli::catalog_reader::CatalogSceneAssetReader;
use quake_content::catalog_index::SyncInstalledCatalog;
use quake_contracts::content::GameFamily;
use quake_contracts::identity::{create_identity_owner, ActorId, IdentityOwner, SeatId};
use quake_contracts::math::{Axis, Vec3};
use quake_platform::sdl::{SdlAudioOptions, SdlAudioState};
use quake_platform::sdl_audio_native::NativeSdlAudioDevice;
use quake_platform::vorbis_native::NativeVorbisDecoder;
use quake_render::textures::SceneAssetReader;

/// Adapter implementing `quake-audio`'s [`AudioDevice`] over `NativeSdlAudioDevice`.
pub struct SdlAudioDeviceAdapter {
    inner: NativeSdlAudioDevice,
}

impl AudioDevice for SdlAudioDeviceAdapter {
    fn queued_frames(&self) -> Result<i64, String> {
        self.inner.queued_frames()
    }

    fn playback_frames(&self) -> Result<i64, String> {
        self.inner.playback_frames()
    }

    fn queue(&mut self, pcm: &EncodedPcm) -> Result<(), String> {
        match pcm {
            EncodedPcm::I16(samples) => self.inner.queue_i16(samples),
            EncodedPcm::U8(samples) => self.inner.queue_u8(samples),
        }
    }

    fn clear(&mut self) -> Result<(), String> {
        self.inner.clear()
    }

    fn pause(&mut self) -> Result<(), String> {
        self.inner.pause()
    }

    fn resume(&mut self) -> Result<(), String> {
        self.inner.resume()
    }

    fn state(&self) -> AudioDeviceState {
        match self.inner.state() {
            SdlAudioState::Paused => AudioDeviceState::Paused,
            SdlAudioState::Playing => AudioDeviceState::Playing,
            SdlAudioState::Closed => AudioDeviceState::Closed,
        }
    }

    fn device_name(&self) -> Option<String> {
        self.inner.device_name.clone()
    }

    fn sample_rate(&self) -> i64 {
        self.inner.sample_rate
    }

    fn channels(&self) -> u16 {
        u16::from(self.inner.channels)
    }

    fn sample_bits(&self) -> u16 {
        u16::from(self.inner.sample_bits)
    }

    fn buffer_frames(&self) -> i64 {
        self.inner.buffer_frames
    }

    fn max_queued_frames(&self) -> i64 {
        self.inner.max_queued_frames
    }

    fn removed(&self) -> Result<bool, String> {
        Ok(false)
    }

    fn close(&mut self) -> Result<(), String> {
        self.inner.close()
    }
}

/// Streaming OGG Vorbis [`PcmStream`] backed by [`NativeVorbisDecoder`].
struct NativeVorbisStream {
    decoder: NativeVorbisDecoder,
    pos_frames: usize,
}

impl NativeVorbisStream {
    fn open_bytes(bytes: Vec<u8>) -> Result<Self, String> {
        let decoder = NativeVorbisDecoder::open_bytes(bytes)?;
        Ok(Self {
            decoder,
            pos_frames: 0,
        })
    }
}

impl PcmStream for NativeVorbisStream {
    fn sample_rate(&self) -> u32 {
        self.decoder.sample_rate
    }

    fn channels(&self) -> u16 {
        u16::from(self.decoder.channels)
    }

    fn frame_count(&self) -> usize {
        self.decoder.total_frames.max(0) as usize
    }

    fn position_frames(&self) -> usize {
        self.pos_frames
    }

    fn read(&mut self, max_frames: i64) -> Result<Option<PcmSound>, String> {
        let want = max_frames.clamp(1, 65536) as usize;
        let Some(samples) = self.decoder.read(want)? else {
            return Ok(None);
        };
        let ch = usize::from(self.decoder.channels).max(1);
        let frames = samples.len() / ch;
        self.pos_frames += frames;
        Ok(Some(PcmSound {
            sample_rate: self.decoder.sample_rate,
            channels: u16::from(self.decoder.channels),
            samples,
            frame_count: frames,
            loop_start: None,
        }))
    }

    fn seek(&mut self, frame: i64) -> Result<(), String> {
        self.decoder.seek(frame)?;
        self.pos_frames = frame.max(0) as usize;
        Ok(())
    }

    fn close(&mut self) {
        self.decoder.close();
    }

    fn stream_identity(&self) -> *const () {
        self as *const Self as *const ()
    }
}

/// Factory opening a real SDL2 hardware audio device, or falling back to an
/// in-memory buffered sink when no audio driver is available.
pub struct NativeOrSilentAudioFactory {
    pub allow_hardware: bool,
    pub opened_hardware: bool,
}

impl AudioDeviceFactory for NativeOrSilentAudioFactory {
    fn open(
        &mut self,
        options: AudioDeviceOptions,
        format: AudioOutputFormat,
    ) -> Result<Box<dyn AudioDevice>, AudioDeviceError> {
        if self.allow_hardware {
            let sdl_opts = SdlAudioOptions {
                sample_rate: format.sample_rate,
                channels: format.channels as u8,
                sample_bits: format.sample_bits as u8,
                device_name: options.device_name.clone(),
                buffer_frames: options.buffer_frames.unwrap_or(1024),
            };
            if let Ok(device) = NativeSdlAudioDevice::open(sdl_opts) {
                self.opened_hardware = true;
                return Ok(Box::new(SdlAudioDeviceAdapter { inner: device }));
            }
        }
        self.opened_hardware = false;
        let buffered = BufferedAudioDevice::new(options, format)?;
        Ok(Box::new(buffered))
    }

    fn output_device_names(&self) -> Vec<String> {
        if self.allow_hardware {
            NativeSdlAudioDevice::output_device_names()
        } else {
            Vec::new()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct SoundCacheKey {
    family: u8,
    bank: String,
    path: String,
}

fn family_tag(family: GameFamily) -> u8 {
    match family {
        GameFamily::Q1 => 1,
        GameFamily::Q2 => 2,
        GameFamily::Q3 => 3,
    }
}

/// Unified continuous [`PcmStream`] feeding [`RealtimeAudioMixer`] directly into [`UnifiedAudio`]'s
/// single SDL2 output device so Classic SFX, music, and HRTF/EFX spatial SFX share one output
/// device, sample rate, and lifecycle.
struct RealtimeDspStream {
    mixer: RealtimeAudioMixer,
    rx: SpscConsumer<RealtimeAudioCommand>,
    active: Arc<AtomicBool>,
    buf: Vec<i16>,
    pos_frames: usize,
}

impl RealtimeDspStream {
    fn new(
        sample_rate: u32,
        rx: SpscConsumer<RealtimeAudioCommand>,
        active: Arc<AtomicBool>,
    ) -> Self {
        Self {
            mixer: RealtimeAudioMixer::new(sample_rate),
            rx,
            active,
            buf: Vec::new(),
            pos_frames: 0,
        }
    }
}

impl PcmStream for RealtimeDspStream {
    fn sample_rate(&self) -> u32 {
        self.mixer.sample_rate
    }

    fn channels(&self) -> u16 {
        2
    }

    fn frame_count(&self) -> usize {
        usize::MAX
    }

    fn position_frames(&self) -> usize {
        self.pos_frames
    }

    fn read(&mut self, max_frames: i64) -> Result<Option<PcmSound>, String> {
        self.mixer.drain_commands(&self.rx);
        let want = max_frames.clamp(1, 2048) as usize;
        self.buf.resize(want * 2, 0);
        if self.active.load(Ordering::Relaxed) {
            self.mixer.mix_i16_stereo(want, &mut self.buf);
        } else {
            self.buf.fill(0);
        }
        self.pos_frames = self.pos_frames.wrapping_add(want);
        Ok(Some(PcmSound {
            sample_rate: self.mixer.sample_rate,
            channels: 2,
            samples: self.buf.clone(),
            frame_count: want,
            loop_start: None,
        }))
    }

    fn seek(&mut self, _frame: i64) -> Result<(), String> {
        Ok(())
    }

    fn close(&mut self) {
        self.mixer.clear_voices();
    }

    fn stream_identity(&self) -> *const () {
        self as *const Self as *const ()
    }
}

/// Live audio controller for the graphical CLI session (SFX + OGG/WAV streaming music +
/// unified `f32` spatial HRTF/EFX reverb DSP stream on one SDL2 output device).
pub struct LiveAudioHost {
    engine: UnifiedAudio<'static>,
    identity: IdentityOwner,
    seat: SeatId,
    /// Pre-converted cache storing both classic `PcmSound` and zero-alloc `Arc<[f32]>` [`SharedPcmClip`].
    wav_cache: HashMap<SoundCacheKey, Option<(PcmSound, SharedPcmClip)>>,
    /// Cached UI menu sound asset reader `(product_id, reader, family)` so startup & pause menu
    /// sounds play with zero per-event PAK reopen overhead even when `level == None`.
    ui_reader_cache: Option<(String, CatalogSceneAssetReader, GameFamily)>,
    /// Lock-free SPSC channel feeding the unified `RealtimeDspStream` attached to `self.engine`.
    realtime_tx: SpscProducer<RealtimeAudioCommand>,
    dsp_active: Arc<AtomicBool>,
    pub hrtf_enabled: bool,
    pub reverb_enabled: bool,
    pub geometry_occlusion: bool,
    pub environment: AcousticEnvironment,
    pub last_listener_origin: Vec3,
    last_listener_axis: Axis,
    last_listener_underwater: bool,
    pub volume: f64,
    pub music_volume: f64,
    pub selected_device: Option<String>,
    pub output_format: AudioOutputFormat,
    pub allow_hardware: bool,
    pub hardware_active: bool,
    pub active_music_track: Option<String>,
    /// Allow Classic editions and add-ons to borrow paired Rerelease `.ogg` soundtracks
    /// whenever the active pack has no local music files (defaults to `true`, matching TS
    /// Anthology behavior; can be disabled via `Soundtrack source = Current pack only`).
    pub allow_rerelease_music_fallback: bool,
    last_music_key: Option<String>,
    music_user_paused: bool,
    music_menu_paused: bool,
    active_music_product: Option<String>,
    active_music_path: Option<String>,
    active_music_looping: bool,
    shuffle_bag: Vec<(String, String)>,
    shuffle_rng: u64,
    last_track_token: Option<String>,
}

/// Live preferences passed into [`LiveAudioHost`] for cross-game music playback.
#[derive(Clone, Debug)]
pub struct MusicPlaybackPrefs<'a> {
    /// `"map"` | `"shuffle"` | `"loop"` | `"off"`
    pub playback_mode: &'a str,
    /// `"auto"` (match active game/missionpack) | `"strict"` (active pack only) | product id
    pub soundtrack_source: &'a str,
    /// `"auto"` | `"<product>|<path>"` | `"music/..."`
    pub selected_track: &'a str,
    /// `"auto"` | `"anthology"` | `"0"` | `"<product>|<path>"`
    pub menu_track: &'a str,
    /// Pause background music whenever the game is paused in the Esc menu.
    pub pause_on_menu: bool,
}

/// Discovered soundtrack source option for the Music settings menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoundtrackBank {
    pub id: String,
    pub label: String,
    pub track_count: usize,
}

/// Discovered playable track entry (`id = "<product>|<path>"`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MusicTrackOption {
    pub id: String,
    pub label: String,
}

fn product_family(product: &str) -> GameFamily {
    if product.starts_with("q2-") {
        GameFamily::Q2
    } else if product.starts_with("q3-") {
        GameFamily::Q3
    } else {
        GameFamily::Q1
    }
}

/// Human-friendly soundtrack name for a catalog product ID.
pub fn soundtrack_display_name(product: &str) -> String {
    match product {
        "q1-classic-id1" | "q1-rerelease-id1" => "Quake".to_string(),
        "q1-classic-hipnotic" | "q1-rerelease-hipnotic" => "Quake: Scourge of Armagon".to_string(),
        "q1-classic-rogue" | "q1-rerelease-rogue" => "Quake: Dissolution of Eternity".to_string(),
        "q1-rerelease-dopa" => "Quake: Dimension of the Past".to_string(),
        "q1-rerelease-mg1" => "Quake: Dimension of the Past".to_string(),
        "q1-rerelease-mg3" => "Quake: Dimension of the Machine".to_string(),
        "q2-classic-baseq2" | "q2-rerelease-baseq2" => "Quake II".to_string(),
        "q2-classic-xatrix" | "q2-rerelease-xatrix" => "Quake II: The Reckoning".to_string(),
        "q2-classic-rogue" | "q2-rerelease-rogue" => "Quake II: Ground Zero".to_string(),
        "q2-rerelease-mg2" => "Quake II: Call of the Machine".to_string(),
        "q2-rerelease-n64" => "Quake II 64".to_string(),
        "q3-baseq3" => "Quake III Arena".to_string(),
        "q3-missionpack" => "Quake III: Team Arena".to_string(),
        other => other.to_string(),
    }
}

fn is_playable_music_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    (lower.ends_with(".ogg") || lower.ends_with(".wav")) && lower.starts_with("music/")
}

fn clean_track_filename(path: &str) -> String {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.to_string()
}

fn is_installed_product(cat: &SyncInstalledCatalog, product_id: &str) -> bool {
    cat.products.iter().any(|p| {
        p.expectation_id == product_id
            && matches!(
                p.availability,
                quake_content::catalog_index::SyncAvailability::Installed
            )
    })
}

fn list_product_music_files(cat: &SyncInstalledCatalog, product_id: &str) -> Vec<String> {
    let Ok(reader) = CatalogSceneAssetReader::from_catalog(cat, product_id) else {
        return Vec::new();
    };
    let mut files: Vec<String> = reader
        .list("music/")
        .into_iter()
        .filter(|p| is_playable_music_path(p))
        .collect();
    files.sort();
    files.dedup();
    files
}

/// Discover all installed soundtrack banks that actually have playable music files.
pub fn discover_soundtrack_banks(catalog: Option<&SyncInstalledCatalog>) -> Vec<SoundtrackBank> {
    let Some(cat) = catalog else {
        return Vec::new();
    };
    const CANONICAL_ORDER: &[&str] = &[
        "q1-rerelease-id1",
        "q1-classic-id1",
        "q1-rerelease-hipnotic",
        "q1-classic-hipnotic",
        "q1-rerelease-rogue",
        "q1-classic-rogue",
        "q1-rerelease-mg3",
        "q2-rerelease-baseq2",
        "q2-classic-baseq2",
        "q3-baseq3",
        "q3-missionpack",
    ];
    let mut banks: Vec<SoundtrackBank> = Vec::new();
    let mut seen_labels: Vec<String> = Vec::new();
    for &prod_id in CANONICAL_ORDER {
        if !is_installed_product(cat, prod_id) {
            continue;
        }
        let label = soundtrack_display_name(prod_id);
        if seen_labels.iter().any(|l| l == &label) {
            continue;
        }
        let tracks = list_product_music_files(cat, prod_id);
        if !tracks.is_empty() {
            seen_labels.push(label.clone());
            banks.push(SoundtrackBank {
                id: prod_id.to_string(),
                label,
                track_count: tracks.len(),
            });
        }
    }
    // Also surface any installed custom add-on that ships its own `music/` tracks!
    for prod in &cat.products {
        if !matches!(
            prod.availability,
            quake_content::catalog_index::SyncAvailability::Installed
        ) {
            continue;
        }
        if !prod.expectation_id.contains("addon") {
            continue;
        }
        let Ok(reader) = CatalogSceneAssetReader::from_catalog(cat, &prod.expectation_id) else {
            continue;
        };
        // Only include add-ons with their own loose/archive music files (check first chain entry).
        let tracks: Vec<String> = reader
            .list("music/")
            .into_iter()
            .filter(|p| is_playable_music_path(p))
            .collect();
        if !tracks.is_empty() && !banks.iter().any(|b| b.id == prod.expectation_id) {
            banks.push(SoundtrackBank {
                id: prod.expectation_id.clone(),
                label: prod.expectation_id.clone(),
                track_count: tracks.len(),
            });
        }
    }
    banks
}

/// Ordered product chain to search for music given the active game/missionpack and soundtrack source.
fn resolve_soundtrack_chain(
    active_product: &str,
    soundtrack_source: &str,
    allow_fallback: bool,
) -> Vec<String> {
    let src = soundtrack_source.trim();
    if !src.is_empty() && src != "auto" && src != "strict" {
        return vec![src.to_string()];
    }
    let strict = src == "strict" || !allow_fallback;
    let mut chain: Vec<String> = Vec::new();
    let push_unique = |list: &mut Vec<String>, id: &str| {
        if !id.is_empty() && !list.iter().any(|existing| existing == id) {
            list.push(id.to_string());
        }
    };
    push_unique(&mut chain, active_product);
    if !strict {
        for alt in alternate_music_products(active_product) {
            push_unique(&mut chain, alt);
        }
    }
    chain
}

/// Discover playable tracks for the currently selected soundtrack source and active game.
pub fn discover_tracks_for_source(
    catalog: Option<&SyncInstalledCatalog>,
    active_product: &str,
    soundtrack_source: &str,
) -> Vec<MusicTrackOption> {
    let Some(cat) = catalog else {
        return Vec::new();
    };
    let chain = resolve_soundtrack_chain(active_product, soundtrack_source, true);
    let mut out: Vec<MusicTrackOption> = Vec::new();
    let mut seen_paths: Vec<String> = Vec::new();
    for prod_id in chain {
        if !is_installed_product(cat, &prod_id) {
            continue;
        }
        let bank_name = soundtrack_display_name(&prod_id);
        let tracks = list_product_music_files(cat, &prod_id);
        if tracks.is_empty() {
            continue;
        }
        for path in tracks {
            let lower = path.to_ascii_lowercase();
            if seen_paths.iter().any(|s| s == &lower) {
                continue;
            }
            seen_paths.push(lower);
            out.push(MusicTrackOption {
                id: format!("{prod_id}|{path}"),
                label: format!("{} - {}", bank_name, clean_track_filename(&path)),
            });
        }
        // Once the highest-priority soundtrack bank with tracks is found for `"auto"`,
        // don't mix unrelated fallback banks into the primary track picker.
        if !out.is_empty() {
            break;
        }
    }
    out
}

fn family_to_sound_family(family: GameFamily) -> SoundFamily {
    match family {
        GameFamily::Q1 => SoundFamily::Q1,
        GameFamily::Q2 => SoundFamily::Q2,
        GameFamily::Q3 => SoundFamily::Q3,
    }
}

fn decode_family_wav(bytes: &[u8], family: GameFamily, source: &str) -> Result<PcmSound, String> {
    let decoded = match family {
        GameFamily::Q3 => decode_q3_wav(bytes, source),
        GameFamily::Q1 | GameFamily::Q2 => decode_quake_wav(bytes, source),
    }
    .map_err(|e| e.to_string())?;
    Ok(decoded.pcm)
}

fn open_music_stream_from_bytes(
    bytes: Vec<u8>,
    path: &str,
    family: GameFamily,
) -> Result<BoxStream, String> {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".ogg") || bytes.starts_with(b"OggS") {
        let stream = NativeVorbisStream::open_bytes(bytes)?;
        return Ok(Box::new(stream));
    }
    let pcm = decode_family_wav(&bytes, family, path)?;
    Ok(Box::new(MemoryPcmStream::new(pcm)))
}

/// Xatrix / Rogue remastered soundtrack remap (`remapQ2MusicTrack` in `quake-audio`).
fn remap_q2_track(track: i64, remastered: bool, campaign: &str) -> i64 {
    let profile = if remastered {
        Q2SoundtrackProfile::Remastered {
            campaign: campaign.to_string(),
        }
    } else {
        Q2SoundtrackProfile::Disc
    };
    remap_q2_music_track(track, &profile).unwrap_or(track)
}

fn alternate_music_products(product: &str) -> &'static [&'static str] {
    match product {
        "q1-classic-id1" => &["q1-rerelease-id1"],
        "q1-rerelease-id1" => &["q1-classic-id1"],
        "q1-classic-hipnotic" => &["q1-rerelease-hipnotic", "q1-rerelease-id1"],
        "q1-rerelease-hipnotic" => &["q1-classic-hipnotic", "q1-rerelease-id1"],
        "q1-classic-rogue" => &["q1-rerelease-rogue", "q1-rerelease-id1"],
        "q1-rerelease-rogue" => &["q1-classic-rogue", "q1-rerelease-id1"],
        "q1-rerelease-dopa" | "q1-rerelease-mg1" | "q1-rerelease-ctf" | "q1-rerelease-mg3" => {
            &["q1-rerelease-id1"]
        }
        "qw" => &["q1-rerelease-id1"],
        p if p.starts_with("q1-") => &["q1-rerelease-id1"],
        p if p.starts_with("q2-") => &["q2-rerelease-baseq2"],
        "q3-missionpack" => &["q3-baseq3"],
        p if p.starts_with("q3-") => &["q3-baseq3"],
        _ => &["q1-rerelease-id1", "q2-rerelease-baseq2", "q3-baseq3"],
    }
}

fn stable_hash(text: &str) -> usize {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h as usize
}

impl LiveAudioHost {
    fn attach_realtime_dsp_bus(
        engine: &mut UnifiedAudio<'static>,
        dsp_active: &Arc<AtomicBool>,
    ) -> SpscProducer<RealtimeAudioCommand> {
        let (realtime_tx, realtime_rx) = spsc_channel::<RealtimeAudioCommand>(256);
        let stream =
            RealtimeDspStream::new(engine.sample_rate, realtime_rx, Arc::clone(dsp_active));
        let mut player = MusicPlayer::new(
            i64::from(engine.sample_rate),
            SoundFamily::Q1,
            MusicVolumeMode::Immediate,
        );
        let _ = player.set_volume(1.0);
        player.start(Box::new(stream), None);
        let target = AudioStreamTarget {
            id: "realtime-dsp".to_string(),
            audience: AudioAudience::World,
            gain: 1.0,
        };
        let _ = engine.attach_music(target, player);
        realtime_tx
    }

    fn sync_realtime_dsp_state(&mut self) {
        let _ = self
            .realtime_tx
            .try_push(RealtimeAudioCommand::SetSpatialMode {
                hrtf_enabled: self.hrtf_enabled,
                reverb_enabled: self.reverb_enabled,
            });
        let _ = self
            .realtime_tx
            .try_push(RealtimeAudioCommand::SetEnvironment(self.environment));
        let _ = self
            .realtime_tx
            .try_push(RealtimeAudioCommand::SetMasterVolume(self.volume as f32));
        let _ = self
            .realtime_tx
            .try_push(RealtimeAudioCommand::SetListener {
                origin: self.last_listener_origin,
                axis: self.last_listener_axis.clone(),
                underwater: self.last_listener_underwater,
            });
    }

    /// Open audio output (real SDL2 hardware when interactive, silent when hidden/headless).
    pub fn open(interactive: bool) -> Self {
        let start = Instant::now();
        let rng_state = Rc::new(AtomicU64::new(0x9e37_79b9_7f4a_7c15));
        let options = UnifiedAudioOptions {
            sample_rate: Some(DEFAULT_AUDIO_OUTPUT_FORMAT.sample_rate as u32),
            output_format: Some(DEFAULT_AUDIO_OUTPUT_FORMAT),
            milliseconds: Rc::new(move || start.elapsed().as_millis() as f64),
            random: Rc::new(move || {
                let prev = rng_state.load(Ordering::Relaxed);
                let next = prev
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                rng_state.store(next, Ordering::Relaxed);
                ((next >> 33) & 0x7fff_ffff) as i64
            }),
            max_actors: Some(2048),
            on_sound: None,
        };
        let mut engine = UnifiedAudio::new(options).expect("default audio options valid");
        let mut factory = NativeOrSilentAudioFactory {
            allow_hardware: interactive,
            opened_hardware: false,
        };
        let _ = engine.open_device(
            AudioDeviceOptions {
                device_name: None,
                buffer_frames: Some(1024),
            },
            &mut factory,
        );
        let identity = create_identity_owner("cli-audio");
        let seat = identity.seat(0);
        let default_axis = Axis {
            forward: Vec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            left: Vec3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            up: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
        };
        let _ = engine.set_effects_volume(0.7);
        let _ = engine.set_listeners(&[AudioListener {
            seat: seat.clone(),
            actor: None,
            origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            axis: default_axis.clone(),
            gain: 1.0,
            underwater: false,
        }]);
        let dsp_active = Arc::new(AtomicBool::new(false));
        let realtime_tx = Self::attach_realtime_dsp_bus(&mut engine, &dsp_active);
        let mut host = Self {
            engine,
            identity,
            seat,
            wav_cache: HashMap::new(),
            ui_reader_cache: None,
            realtime_tx,
            dsp_active,
            hrtf_enabled: false,
            reverb_enabled: false,
            geometry_occlusion: false,
            environment: AcousticEnvironment::ClassicDry,
            last_listener_origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            last_listener_axis: default_axis,
            last_listener_underwater: false,
            volume: 0.7,
            music_volume: 0.25,
            selected_device: None,
            output_format: DEFAULT_AUDIO_OUTPUT_FORMAT,
            allow_hardware: interactive,
            hardware_active: factory.opened_hardware,
            active_music_track: None,
            allow_rerelease_music_fallback: true,
            last_music_key: None,
            music_user_paused: false,
            music_menu_paused: false,
            active_music_product: None,
            active_music_path: None,
            active_music_looping: true,
            shuffle_bag: Vec::new(),
            shuffle_rng: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0x517c_c1b7_2722_0a95)
                | 1,
            last_track_token: None,
        };
        host.sync_realtime_dsp_state();
        host
    }

    /// Configure enhanced spatial audio (HRTF binaural + BSP room EFX reverb, Item 22).
    pub fn set_spatial_options(
        &mut self,
        hrtf_enabled: bool,
        reverb_enabled: bool,
        geometry_occlusion: bool,
        env: AcousticEnvironment,
    ) {
        self.hrtf_enabled = hrtf_enabled;
        self.reverb_enabled = reverb_enabled;
        self.geometry_occlusion = geometry_occlusion;
        self.environment = env;
        self.dsp_active
            .store(hrtf_enabled || reverb_enabled, Ordering::Relaxed);
        let _ = self
            .realtime_tx
            .try_push(RealtimeAudioCommand::SetSpatialMode {
                hrtf_enabled,
                reverb_enabled,
            });
        let _ = self
            .realtime_tx
            .try_push(RealtimeAudioCommand::SetEnvironment(env));
        let _ = self
            .realtime_tx
            .try_push(RealtimeAudioCommand::SetMasterVolume(self.volume as f32));
    }

    /// Compute BSP wall-occlusion gain (`0.08..=1.0`) between listener and sound origin.
    pub fn compute_occlusion<F>(&self, sound_origin: Vec3, trace: F) -> f64
    where
        F: Fn(Vec3, Vec3) -> AudioGeometryHit,
    {
        if !self.geometry_occlusion {
            return 1.0;
        }
        geometry_transmission(self.last_listener_origin, sound_origin, trace).clamp(0.08, 1.0)
    }

    /// Compute frequency-dependent low-pass occlusion factor (`0.0` clear .. `1.0` muffled behind wall).
    pub fn compute_occlusion_lpf<F>(&self, sound_origin: Vec3, trace: F) -> f32
    where
        F: Fn(Vec3, Vec3) -> AudioGeometryHit,
    {
        if !self.geometry_occlusion {
            return 0.0;
        }
        geometry_occlusion_lpf(self.last_listener_origin, sound_origin, trace)
    }

    /// Probe surrounding BSP room geometry via 8 rays to dynamically smoothly lerp EFX reverb preset!
    pub fn probe_room_environment<F>(&mut self, trace: F)
    where
        F: Fn(Vec3, Vec3) -> AcousticProbeHit,
    {
        if !self.reverb_enabled {
            return;
        }
        let detected = probe_acoustic_environment(self.last_listener_origin, trace);
        if detected != self.environment {
            self.environment = detected;
            let _ = self
                .realtime_tx
                .try_push(RealtimeAudioCommand::SetEnvironment(detected));
        }
    }

    /// Stable [`ActorId`] for an entity slot (1..=2000) so enemy and mover sounds track and replace cleanly.
    pub fn actor_id(&self, slot: usize) -> ActorId {
        self.identity.actor(slot.clamp(1, 2000) as u32, 1)
    }

    /// Update a moving entity's 3D audio position in BOTH classic and real-time HRTF/EFX mixers!
    pub fn update_actor(&mut self, slot: usize, origin: Vec3) {
        let actor = self.actor_id(slot);
        let _ = self.engine.update_actor(&actor, origin);
        if self.hrtf_enabled || self.reverb_enabled {
            let _ = self
                .realtime_tx
                .try_push(RealtimeAudioCommand::UpdateActorPosition {
                    actor_slot: slot,
                    origin,
                });
        }
    }

    /// Update Q1 BSP leaf ambient sounds (`ambience/water1.wav`, `ambience/wind2.wav`) in BOTH
    /// Classic (`UnifiedAudio::update_ambient`, `WinQuake/snd_dma.c`) and HRTF/EFX DSP modes.
    pub fn update_q1_leaf_ambient(
        &mut self,
        reader: &CatalogSceneAssetReader,
        leaf_levels_u8: [u8; 4],
        faded_levels: [f32; 4],
        dt: f64,
    ) {
        if self.hrtf_enabled || self.reverb_enabled {
            let _ = self
                .realtime_tx
                .try_push(RealtimeAudioCommand::SetLeafAmbientLevels(faded_levels));
            return;
        }
        let water = self
            .resolve_cached_sound(reader, GameFamily::Q1, "ambience/water1.wav", None)
            .map(|(pcm, _)| SoundAsset {
                name: "ambience/water1.wav".to_string(),
                pcm,
            });
        let wind = self
            .resolve_cached_sound(reader, GameFamily::Q1, "ambience/wind2.wav", None)
            .map(|(pcm, _)| SoundAsset {
                name: "ambience/wind2.wav".to_string(),
                pcm,
            });
        if let (Some(w0), Some(w1)) = (water, wind) {
            let _ = self.engine.update_ambient(
                &self.seat,
                &[w0, w1],
                &[f64::from(leaf_levels_u8[0]), f64::from(leaf_levels_u8[1])],
                dt.max(0.0),
                0.3,
                100.0,
            );
        }
    }

    /// Synchronize persistent looped map emitters (`ambient_*`, torches, looped `target_speaker`s)
    /// as true spatialized `ATTN_STATIC` static/looping voices — never re-triggered on a timer!
    pub fn sync_looped_speakers(
        &mut self,
        reader: &CatalogSceneAssetReader,
        family: GameFamily,
        speakers: &[crate::gameplay::TargetSpeaker],
        active_mask: &mut Vec<bool>,
    ) {
        if active_mask.len() != speakers.len() {
            active_mask.resize(speakers.len(), false);
        }
        for (idx, sp) in speakers.iter().enumerate() {
            if !sp.looped {
                continue;
            }
            if sp.active && !active_mask[idx] {
                if let Some((mut pcm, mut clip)) =
                    self.resolve_cached_sound(reader, family, &sp.noise, None)
                {
                    if pcm.loop_start.is_none() {
                        pcm.loop_start = Some(0);
                    }
                    if clip.loop_start.is_none() {
                        clip.loop_start = Some(0);
                    }
                    let pos = Vec3 {
                        x: sp.origin[0],
                        y: sp.origin[1],
                        z: sp.origin[2],
                    };
                    if self.hrtf_enabled || self.reverb_enabled {
                        let profile =
                            SpatialVoiceProfile::for_family(family_to_sound_family(family));
                        let _ =
                            self.realtime_tx
                                .try_push(RealtimeAudioCommand::PlayProfiledVoice {
                                    clip,
                                    actor_slot: Some(1200 + (idx % 700)),
                                    channel: 7,
                                    origin: Some(pos),
                                    volume: sp.volume.clamp(0.0, 1.0),
                                    attenuation: sp.attenuation.max(0.0),
                                    occlusion_lpf: 0.0,
                                    looping: true,
                                    profile,
                                });
                    } else {
                        let _ = self.engine.add_static_sound(
                            &self.seat,
                            &SoundAsset {
                                name: sp.noise.clone(),
                                pcm,
                            },
                            pos,
                            f64::from(sp.volume.clamp(0.0, 1.0)) * 255.0,
                            f64::from(sp.attenuation.max(0.0)) * 64.0,
                            (idx as i64) + 1,
                        );
                    }
                }
                active_mask[idx] = true;
            } else if !sp.active && active_mask[idx] {
                let _ = self
                    .engine
                    .remove_static_sound(&self.seat, (idx as i64) + 1);
                let _ = self
                    .realtime_tx
                    .try_push(RealtimeAudioCommand::StopActorChannel {
                        actor_slot: 1200 + (idx % 700),
                        channel: 7,
                    });
                active_mask[idx] = false;
            }
        }
    }

    /// List available hardware audio output device names.
    pub fn output_device_names(&self) -> Vec<String> {
        if self.allow_hardware {
            NativeSdlAudioDevice::output_device_names()
        } else {
            Vec::new()
        }
    }

    /// Reopen the unified audio output device with a new device name and/or format,
    /// synchronizing both Classic SFX/music and the realtime HRTF/EFX DSP bus onto one device.
    pub fn reopen_output(
        &mut self,
        device_name: Option<String>,
        format: AudioOutputFormat,
    ) -> Result<(), String> {
        let mut factory = NativeOrSilentAudioFactory {
            allow_hardware: self.allow_hardware,
            opened_hardware: false,
        };
        self.engine
            .select_output(device_name.as_deref(), Some(format), false, &mut factory)?;
        self.selected_device = device_name;
        self.output_format = format;
        self.hardware_active = factory.opened_hardware;
        let _ = self.engine.set_effects_volume(self.volume);
        let _ = self.engine.set_music_volume("world", self.music_volume);
        self.realtime_tx = Self::attach_realtime_dsp_bus(&mut self.engine, &self.dsp_active);
        self.sync_realtime_dsp_state();
        Ok(())
    }

    /// Stop all active world SFX, static emitters, leaf ambients, and entity loops immediately
    /// (e.g. when pausing into the Esc menu, ending a game, or transitioning levels) while keeping
    /// the output device and music/UI lanes open.
    pub fn stop_world_sounds(&mut self) {
        self.engine.stop_all_effects();
        let _ = self.realtime_tx.try_push(RealtimeAudioCommand::ClearVoices);
    }

    /// Stop a local (listener-owned) sound channel immediately across both Classic and DSP mixers.
    pub fn stop_local_channel(&mut self, family: GameFamily, channel: i64) {
        self.engine
            .stop_local_channel(&self.seat, family_to_sound_family(family), channel);
        let _ = self
            .realtime_tx
            .try_push(RealtimeAudioCommand::StopActorChannel {
                actor_slot: 0,
                channel: channel as i32,
            });
    }

    /// Clear cached decoded WAV assets and active world voices (e.g., after switching products/levels).
    pub fn clear_cache(&mut self) {
        self.stop_world_sounds();
        self.wav_cache.clear();
        self.ui_reader_cache = None;
    }

    /// Set master effects volume (`0.0..=1.0`) across both Classic and realtime DSP mixers.
    pub fn set_volume(&mut self, volume: f64) {
        let clamped = volume.clamp(0.0, 1.0);
        self.volume = clamped;
        let _ = self.engine.set_effects_volume(clamped);
        let _ = self
            .realtime_tx
            .try_push(RealtimeAudioCommand::SetMasterVolume(clamped as f32));
    }

    /// Set live music volume (`0.0..=1.0`).
    pub fn set_music_volume(&mut self, volume: f64) {
        let clamped = volume.clamp(0.0, 1.0);
        self.music_volume = clamped;
        let _ = self.engine.set_music_volume("world", clamped);
    }

    /// Stop active music cleanly.
    pub fn stop_music(&mut self) {
        self.engine.stop_music("world");
        self.active_music_track = None;
        self.active_music_product = None;
        self.active_music_path = None;
        self.last_music_key = None;
    }

    fn apply_music_pause_state(&mut self) {
        let paused = self.music_user_paused || self.music_menu_paused;
        self.engine.set_music_paused("world", paused);
    }

    /// Sync automatic pause-when-menu-open state without overriding explicit user pause.
    pub fn sync_music_pause(&mut self, game_paused: bool, pause_on_menu: bool) {
        let want_menu_pause = game_paused && pause_on_menu;
        if self.music_menu_paused != want_menu_pause {
            self.music_menu_paused = want_menu_pause;
            self.apply_music_pause_state();
        }
    }

    /// Toggle user-requested Play / Pause for background music. Returns new paused state.
    pub fn toggle_music_pause(&mut self) -> bool {
        self.music_user_paused = !self.music_user_paused;
        self.apply_music_pause_state();
        self.music_user_paused
    }

    /// Whether music is currently paused by the user.
    pub fn is_music_user_paused(&self) -> bool {
        self.music_user_paused
    }

    /// Human-readable "Now playing" string for the Music menu and console.
    pub fn now_playing_label(&self) -> String {
        let (Some(prod), Some(path)) = (
            self.active_music_product.as_deref(),
            self.active_music_path.as_deref(),
        ) else {
            return "Stopped".to_string();
        };
        let bank = soundtrack_display_name(prod);
        let file = clean_track_filename(path);
        if self.music_user_paused {
            format!("{bank} - {file} (Paused)")
        } else {
            format!("{bank} - {file}")
        }
    }

    fn next_shuffle_u64(&mut self) -> u64 {
        let mut x = self.shuffle_rng;
        if x == 0 {
            x = 0x9e37_79b9_7f4a_7c15;
        }
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.shuffle_rng = x;
        x
    }

    #[allow(clippy::too_many_arguments)]
    fn attach_music_stream(
        &mut self,
        stream: BoxStream,
        loop_stream: Option<BoxStream>,
        loop_self: bool,
        family: GameFamily,
        prod_id: &str,
        path: &str,
        key: &str,
    ) -> bool {
        let mut player = MusicPlayer::new(
            i64::from(self.engine.sample_rate),
            family_to_sound_family(family),
            MusicVolumeMode::Immediate,
        );
        let _ = player.set_volume(self.music_volume);
        let has_loop = loop_self || loop_stream.is_some();
        if let Some(lp) = loop_stream {
            player.start(stream, Some(lp));
        } else if loop_self {
            let shared = SharedStream(Rc::new(RefCell::new(stream)));
            let intro: BoxStream = Box::new(shared.clone());
            let lp: BoxStream = Box::new(shared);
            player.start(intro, Some(lp));
        } else {
            player.start(stream, None);
        }
        player.paused = self.music_user_paused || self.music_menu_paused;
        let target = AudioStreamTarget {
            id: "world".to_string(),
            audience: AudioAudience::World,
            gain: 1.0,
        };
        if self.engine.attach_music(target, player).is_ok() {
            let label = format!("{prod_id}:{path}");
            self.active_music_track = Some(label);
            self.active_music_product = Some(prod_id.to_string());
            self.active_music_path = Some(path.to_string());
            self.active_music_looping = has_loop;
            self.last_track_token = Some(format!("{prod_id}|{path}"));
            self.last_music_key = Some(key.to_string());
            true
        } else {
            false
        }
    }

    fn play_explicit_file(
        &mut self,
        cat: &SyncInstalledCatalog,
        prod_id: &str,
        path: &str,
        loop_self: bool,
        key: &str,
    ) -> bool {
        let Ok(reader) = CatalogSceneAssetReader::from_catalog(cat, prod_id) else {
            return false;
        };
        let fam = product_family(prod_id);
        let Ok(Some(asset)) = reader.read(path) else {
            return false;
        };
        if asset.bytes.is_empty() {
            return false;
        }
        let Ok(stream) = open_music_stream_from_bytes(asset.bytes, path, fam) else {
            return false;
        };
        self.attach_music_stream(stream, None, loop_self, fam, prod_id, path, key)
    }

    fn collect_playlist_tracks(
        &self,
        cat: &SyncInstalledCatalog,
        active_product: &str,
        soundtrack_source: &str,
    ) -> Vec<(String, String)> {
        let chain = resolve_soundtrack_chain(
            active_product,
            soundtrack_source,
            self.allow_rerelease_music_fallback,
        );
        let mut tracks = Vec::new();
        for prod_id in chain {
            if !is_installed_product(cat, &prod_id) {
                continue;
            }
            let files = list_product_music_files(cat, &prod_id);
            if !files.is_empty() {
                for f in files {
                    tracks.push((prod_id.clone(), f));
                }
                break;
            }
        }
        tracks
    }

    fn refill_shuffle_bag(&mut self, available: &[(String, String)]) {
        self.shuffle_bag = available.to_vec();
        let n = self.shuffle_bag.len();
        if n <= 1 {
            return;
        }
        for i in (1..n).rev() {
            let j = (self.next_shuffle_u64() as usize) % (i + 1);
            self.shuffle_bag.swap(i, j);
        }
        // Avoid repeating the just-played track immediately across bag boundaries.
        if let Some(last) = &self.last_track_token {
            if let Some((prod, path)) = self.shuffle_bag.last() {
                if format!("{prod}|{path}") == *last {
                    self.shuffle_bag.swap(0, n - 1);
                }
            }
        }
    }

    fn play_next_shuffled_track(
        &mut self,
        cat: &SyncInstalledCatalog,
        available: &[(String, String)],
        key: &str,
    ) -> bool {
        if available.is_empty() {
            return false;
        }
        if self.shuffle_bag.is_empty()
            || !self
                .shuffle_bag
                .iter()
                .all(|t| available.iter().any(|a| a == t))
        {
            self.refill_shuffle_bag(available);
        }
        while let Some((prod_id, path)) = self.shuffle_bag.pop() {
            if self.play_explicit_file(cat, &prod_id, &path, false, key) {
                return true;
            }
        }
        false
    }

    /// Skip immediately to the next track in the active soundtrack (shuffled or sequential).
    pub fn next_track(
        &mut self,
        catalog: Option<&SyncInstalledCatalog>,
        active_product: &str,
        prefs: &MusicPlaybackPrefs<'_>,
    ) -> bool {
        let Some(cat) = catalog else {
            return false;
        };
        let available = self.collect_playlist_tracks(cat, active_product, prefs.soundtrack_source);
        if available.is_empty() {
            return false;
        }
        let is_shuffle = prefs.playback_mode == "shuffle";
        let key = format!(
            "manual-skip:{active_product}:{}:{}",
            prefs.soundtrack_source, prefs.playback_mode
        );
        self.music_user_paused = false;
        if is_shuffle {
            return self.play_next_shuffled_track(cat, &available, &key);
        }
        let current_idx = self.last_track_token.as_deref().and_then(|tok| {
            available
                .iter()
                .position(|(p, f)| format!("{p}|{f}") == tok)
        });
        let start_idx = current_idx.map(|i| (i + 1) % available.len()).unwrap_or(0);
        for offset in 0..available.len() {
            let (prod_id, path) = &available[(start_idx + offset) % available.len()];
            if self.play_explicit_file(cat, prod_id, path, true, &key) {
                return true;
            }
        }
        false
    }

    /// Start or maintain startup/menu music honoring soundtrack source and menu track prefs.
    pub fn start_menu_music_with_prefs(
        &mut self,
        catalog: Option<&SyncInstalledCatalog>,
        active_product: &str,
        prefs: &MusicPlaybackPrefs<'_>,
    ) {
        let trimmed = prefs.menu_track.trim();
        let src_pref = prefs.soundtrack_source.trim();
        let key = format!(
            "menu:{active_product}:{src_pref}:{trimmed}:{}",
            self.allow_rerelease_music_fallback
        );
        if self.last_music_key.as_deref() == Some(key.as_str()) {
            return;
        }
        if trimmed == "0" || trimmed.eq_ignore_ascii_case("off") {
            self.stop_music();
            self.last_music_key = Some(key);
            return;
        }
        let Some(cat) = catalog else {
            return;
        };

        // Explicit `"<product>|<path>"` track selection from the Music menu picker.
        if let Some((prod_id, path)) = trimmed.split_once('|') {
            if self.play_explicit_file(cat, prod_id, path, true, &key) {
                return;
            }
        }

        let strict = src_pref == "strict" || !self.allow_rerelease_music_fallback;
        let mut sources: Vec<(String, GameFamily, Vec<String>)> = Vec::new();
        let push_source =
            |list: &mut Vec<(String, GameFamily, Vec<String>)>, prod: &str, names: Vec<String>| {
                if !prod.is_empty() && is_installed_product(cat, prod) {
                    list.push((prod.to_string(), product_family(prod), names));
                }
            };

        if trimmed.eq_ignore_ascii_case("anthology") {
            push_source(
                &mut sources,
                "q2-rerelease-baseq2",
                vec!["music/track77".to_string(), "music/track02".to_string()],
            );
        }

        // If user pinned an explicit soundtrack source, prefer it first on menus too.
        let effective_prod = if !src_pref.is_empty() && src_pref != "auto" && src_pref != "strict" {
            src_pref
        } else {
            active_product
        };

        let chain = resolve_soundtrack_chain(effective_prod, src_pref, !strict);
        for prod_id in chain {
            let fam = product_family(&prod_id);
            let names = match fam {
                GameFamily::Q1 => vec!["music/track02".to_string(), "music/02".to_string()],
                GameFamily::Q2 => {
                    if prod_id.contains("rerelease") {
                        vec![
                            "music/track77".to_string(),
                            "music/track02".to_string(),
                            "music/02".to_string(),
                        ]
                    } else {
                        vec!["music/02".to_string(), "music/track02".to_string()]
                    }
                }
                GameFamily::Q3 => vec!["music/fla22k_02".to_string(), "music/sonic5".to_string()],
            };
            push_source(&mut sources, &prod_id, names);
        }

        // Anthology fallback when active product has no music of its own and not in strict mode.
        if !strict {
            push_source(
                &mut sources,
                "q2-rerelease-baseq2",
                vec!["music/track77".to_string(), "music/track02".to_string()],
            );
            push_source(
                &mut sources,
                "q1-rerelease-id1",
                vec!["music/track02".to_string()],
            );
            push_source(
                &mut sources,
                "q3-baseq3",
                vec!["music/fla22k_02".to_string(), "music/sonic5".to_string()],
            );
        }

        let is_auto = trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case("auto")
            || trimmed.eq_ignore_ascii_case("anthology");
        let explicit_num = trimmed
            .parse::<u32>()
            .ok()
            .filter(|&n| (1..=255).contains(&n));

        for (prod_id, fam, auto_names) in sources {
            let Ok(reader) = CatalogSceneAssetReader::from_catalog(cat, &prod_id) else {
                continue;
            };
            let names: Vec<String> = if is_auto {
                auto_names
            } else if let Some(n) = explicit_num {
                vec![format!("music/{n:02}"), format!("music/track{n:02}")]
            } else if trimmed.starts_with("music/") {
                vec![trimmed.to_string()]
            } else {
                vec![format!("music/{trimmed}")]
            };
            for name in names {
                let candidates: Vec<String> = if name.to_ascii_lowercase().ends_with(".ogg")
                    || name.to_ascii_lowercase().ends_with(".wav")
                {
                    vec![name]
                } else {
                    vec![format!("{name}.ogg"), format!("{name}.wav")]
                };
                for path in candidates {
                    if let Ok(Some(asset)) = reader.read(&path) {
                        if !asset.bytes.is_empty() {
                            if let Ok(stream) =
                                open_music_stream_from_bytes(asset.bytes, &path, fam)
                            {
                                if self.attach_music_stream(
                                    stream, None, true, fam, &prod_id, &path, &key,
                                ) {
                                    return;
                                }
                            }
                        }
                    }
                }
            }
        }
        self.stop_music();
        self.last_music_key = Some(key);
    }

    /// Start or maintain in-game level soundtrack honoring playback mode, soundtrack source,
    /// track override, and authentic per-game/missionpack worldspawn cues.
    #[allow(clippy::too_many_arguments)]
    pub fn start_level_music_with_prefs(
        &mut self,
        catalog: Option<&SyncInstalledCatalog>,
        map_product: &str,
        map_name: &str,
        family: GameFamily,
        worldspawn_sounds: Option<&str>,
        worldspawn_music: Option<&str>,
        prefs: &MusicPlaybackPrefs<'_>,
    ) {
        let mode = prefs.playback_mode.trim();
        let src_pref = prefs.soundtrack_source.trim();
        let sel_track = prefs.selected_track.trim();

        if mode.eq_ignore_ascii_case("off") {
            let key = "level:off".to_string();
            if self.last_music_key.as_deref() != Some(key.as_str()) {
                self.stop_music();
                self.last_music_key = Some(key);
            }
            return;
        }

        let Some(cat) = catalog else {
            return;
        };

        // 1. Explicit track selected by the user in the Music menu -> play & loop it everywhere.
        if !sel_track.is_empty() && !sel_track.eq_ignore_ascii_case("auto") {
            let key = format!("level:selected:{sel_track}");
            if self.last_music_key.as_deref() == Some(key.as_str()) {
                return;
            }
            if let Some((prod_id, path)) = sel_track.split_once('|') {
                if self.play_explicit_file(cat, prod_id, path, true, &key) {
                    return;
                }
            }
        }

        // 2. Keep current track looping across map transitions if mode == "loop" and already playing.
        if mode.eq_ignore_ascii_case("loop") && self.engine.music_playing("world") {
            if !self.active_music_looping {
                // Upgrade a single-pass shuffled track into a seamless loop of the same track.
                if let (Some(prod), Some(path)) = (
                    self.active_music_product.clone(),
                    self.active_music_path.clone(),
                ) {
                    let key = format!("level:loop:{prod}|{path}");
                    let _ = self.play_explicit_file(cat, &prod, &path, true, &key);
                }
            }
            return;
        }

        // 3. Cross-game Shuffle mode: play single-pass tracks from the resolved soundtrack bag and
        //    automatically advance to the next track when the current track finishes!
        if mode.eq_ignore_ascii_case("shuffle") {
            let key = format!("level:shuffle:{map_product}:{src_pref}");
            let same_context = self.last_music_key.as_deref() == Some(key.as_str())
                || self
                    .last_music_key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("manual-skip:"));
            let finished = !self.engine.music_playing("world")
                || self.engine.music_completed_plays("world") > 0;
            if same_context && !finished && !self.active_music_looping {
                return;
            }
            let available = self.collect_playlist_tracks(cat, map_product, src_pref);
            if self.play_next_shuffled_track(cat, &available, &key) {
                return;
            }
            self.stop_music();
            self.last_music_key = Some(key);
            return;
        }

        // 4. Match map / soundtrack source mode (`"map"` or initial track for `"loop"`).
        let is_rerelease = map_product.contains("rerelease");
        let cue = match family {
            GameFamily::Q3 => worldspawn_music.unwrap_or("").trim().to_string(),
            GameFamily::Q2 if is_rerelease => {
                let m = worldspawn_music.unwrap_or("").trim();
                if !m.is_empty() {
                    m.to_string()
                } else {
                    worldspawn_sounds.unwrap_or("").trim().to_string()
                }
            }
            _ => worldspawn_sounds.unwrap_or("").trim().to_string(),
        };
        let key = format!("level:{map_product}:{map_name}:{cue}:{src_pref}:{mode}");
        if self.last_music_key.as_deref() == Some(key.as_str()) {
            return;
        }
        // Respect explicit silence (`sounds "0"`) ONLY when matching the active game (`auto`/`strict`).
        let override_source = !src_pref.is_empty() && src_pref != "auto" && src_pref != "strict";
        if cue == "0" && !override_source {
            self.stop_music();
            self.last_music_key = Some(key);
            return;
        }

        // If user pinned a different soundtrack source (e.g., Q2 soundtrack in Q1 or Q1 in Q3),
        // deterministically pick a matching track from that soundtrack for this map!
        if override_source {
            let available = self.collect_playlist_tracks(cat, map_product, src_pref);
            if !available.is_empty() {
                let idx = if let Ok(n) = cue.parse::<usize>() {
                    n.saturating_sub(2) % available.len()
                } else {
                    stable_hash(if map_name.is_empty() { &cue } else { map_name }) % available.len()
                };
                let (prod_id, path) = &available[idx];
                if self.play_explicit_file(cat, prod_id, path, true, &key) {
                    return;
                }
            }
        }

        let campaign = quake_content::catalog_products::EXPECTED_PRODUCTS
            .iter()
            .find(|p| p.id == map_product)
            .map(|p| p.campaign)
            .unwrap_or("");

        let prod_chain =
            resolve_soundtrack_chain(map_product, src_pref, self.allow_rerelease_music_fallback);

        // Q3 `music` field can be `"intro loop"` (two space-separated paths) or a single path.
        let parts: Vec<&str> = cue.split_whitespace().collect();
        if parts.len() == 1 {
            if let Ok(track_num) = parts[0].parse::<i64>() {
                if (1..=255).contains(&track_num) {
                    for prod_id in &prod_chain {
                        let Ok(reader) = CatalogSceneAssetReader::from_catalog(cat, prod_id) else {
                            continue;
                        };
                        let remastered = family == GameFamily::Q2 && prod_id.contains("rerelease");
                        let mapped = if family == GameFamily::Q2 {
                            remap_q2_track(track_num, remastered, campaign)
                        } else {
                            track_num
                        };
                        let candidates = [
                            format!("music/{mapped:02}.ogg"),
                            format!("music/track{mapped:02}.ogg"),
                            format!("music/{mapped:02}.wav"),
                            format!("music/track{mapped:02}.wav"),
                        ];
                        for path in &candidates {
                            if let Ok(Some(asset)) = reader.read(path) {
                                if !asset.bytes.is_empty() {
                                    if let Ok(stream) =
                                        open_music_stream_from_bytes(asset.bytes, path, family)
                                    {
                                        if self.attach_music_stream(
                                            stream, None, true, family, prod_id, path, &key,
                                        ) {
                                            return;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // File-based cue (Q3 `music/sonic5.wav` or Q2 rerelease `music/track07.ogg` or `intro loop`).
        let open_cue_file = |reader: &CatalogSceneAssetReader,
                             raw: &str|
         -> Option<(BoxStream, String)> {
            let norm = raw.replace('\\', "/");
            let base = norm.trim_start_matches('/');
            let prefixed = if base.starts_with("music/") {
                base.to_string()
            } else {
                format!("music/{base}")
            };
            let candidates = if prefixed.to_ascii_lowercase().ends_with(".ogg")
                || prefixed.to_ascii_lowercase().ends_with(".wav")
            {
                vec![prefixed]
            } else {
                vec![format!("{prefixed}.ogg"), format!("{prefixed}.wav")]
            };
            for p in candidates {
                if let Ok(Some(asset)) = reader.read(&p) {
                    if !asset.bytes.is_empty() {
                        if let Ok(stream) = open_music_stream_from_bytes(asset.bytes, &p, family) {
                            return Some((stream, p));
                        }
                    }
                }
            }
            None
        };

        if !parts.is_empty() {
            for prod_id in &prod_chain {
                let Ok(reader) = CatalogSceneAssetReader::from_catalog(cat, prod_id) else {
                    continue;
                };
                if let Some((intro_stream, intro_path)) = open_cue_file(&reader, parts[0]) {
                    let loop_stream = parts
                        .get(1)
                        .and_then(|lp| open_cue_file(&reader, lp))
                        .map(|(s, _)| s);
                    if self.attach_music_stream(
                        intro_stream,
                        loop_stream,
                        true,
                        family,
                        prod_id,
                        &intro_path,
                        &key,
                    ) {
                        return;
                    }
                }
            }
        }

        // Fallback for maps/add-ons whose worldspawn omitted a track number or referenced a
        // track index outside the available soundtrack: pick a deterministic track from the bank
        // unless strict mode is enabled.
        let strict = src_pref == "strict" || !self.allow_rerelease_music_fallback;
        if !strict {
            let available = self.collect_playlist_tracks(cat, map_product, src_pref);
            if !available.is_empty() {
                let idx = stable_hash(if map_name.is_empty() {
                    map_product
                } else {
                    map_name
                }) % available.len();
                let (prod_id, path) = &available[idx];
                if self.play_explicit_file(cat, prod_id, path, true, &key) {
                    return;
                }
            }
        }

        self.stop_music();
        self.last_music_key = Some(key);
    }

    /// Update 3D listener pose **before** playing this frame's sounds (prevents stale origin drops
    /// and enables underwater low-pass filtering when submerged).
    pub fn set_listener(&mut self, origin: Vec3, axis: Axis, underwater: bool) {
        self.last_listener_origin = origin;
        self.last_listener_axis = axis.clone();
        self.last_listener_underwater = underwater;
        let _ = self
            .realtime_tx
            .try_push(RealtimeAudioCommand::SetListener {
                origin,
                axis: axis.clone(),
                underwater,
            });
        let _ = self.engine.set_listeners(&[AudioListener {
            seat: self.seat.clone(),
            actor: None,
            origin,
            axis,
            gain: 1.0,
            underwater,
        }]);
    }

    /// Play a UI menu sound (`"open" | "close" | "move" | "change" | "reject"`) even when no level
    /// is loaded (`level == None` on the Startup Menu), caching the resolved product reader.
    pub fn play_ui_sound(
        &mut self,
        catalog: Option<&SyncInstalledCatalog>,
        preferred_product: &str,
        event: &str,
    ) {
        let Some(cat) = catalog else {
            return;
        };
        let target_prod = if !preferred_product.is_empty()
            && cat.products.iter().any(|p| {
                p.expectation_id == preferred_product
                    && matches!(
                        p.availability,
                        quake_content::catalog_index::SyncAvailability::Installed
                    )
            }) {
            preferred_product
        } else {
            const FALLBACKS: &[&str] = &[
                "q1-classic-id1",
                "q1-rerelease-id1",
                "q2-classic-baseq2",
                "q2-rerelease-baseq2",
                "q3-baseq3",
            ];
            FALLBACKS
                .iter()
                .copied()
                .find(|&id| {
                    cat.products.iter().any(|p| {
                        p.expectation_id == id
                            && matches!(
                                p.availability,
                                quake_content::catalog_index::SyncAvailability::Installed
                            )
                    })
                })
                .or_else(|| {
                    cat.products
                        .iter()
                        .find(|p| {
                            matches!(
                                p.availability,
                                quake_content::catalog_index::SyncAvailability::Installed
                            )
                        })
                        .map(|p| p.expectation_id.as_str())
                })
                .unwrap_or("")
        };
        if target_prod.is_empty() {
            return;
        }
        let needs_open = self
            .ui_reader_cache
            .as_ref()
            .is_none_or(|(cached_id, _, _)| cached_id != target_prod);
        if needs_open {
            let fam = if target_prod.starts_with("q2-") {
                GameFamily::Q2
            } else if target_prod.starts_with("q3-") {
                GameFamily::Q3
            } else {
                GameFamily::Q1
            };
            if let Ok(reader) = CatalogSceneAssetReader::from_catalog(cat, target_prod) {
                self.ui_reader_cache = Some((target_prod.to_string(), reader, fam));
            }
        }
        if let Some((_, reader, fam)) = self.ui_reader_cache.clone() {
            let path = Self::ui_sound_path(fam, event);
            self.play_ex(
                &reader,
                fam,
                path,
                SoundOrigin::Local,
                None,
                None,
                0,
                1.0,
                0.0,
                0.0,
                false,
                None,
            );
        }
    }

    /// Start a seamless local loop (e.g. submerged underwater ambient or idle weapon hum) on a
    /// dedicated replaceable channel (`6` or `7`); stop via [`Self::stop_local_channel`].
    pub fn start_local_loop(
        &mut self,
        reader: &CatalogSceneAssetReader,
        family: GameFamily,
        resource: &str,
        channel: i64,
        volume: f64,
    ) {
        self.stop_local_channel(family, channel);
        let origin_pos = self.last_listener_origin;
        self.play_ex(
            reader,
            family,
            resource,
            SoundOrigin::Local,
            None,
            Some((0, origin_pos)),
            channel,
            volume,
            0.0,
            0.0,
            true,
            None,
        );
    }

    /// Play a local sound on an explicit Quake channel (e.g., `CHAN_WEAPON = 1`, `CHAN_VOICE = 2`).
    /// Resources prefixed with `"ui:"` resolve through [`Self::ui_sound_path`].
    pub fn play_local_channel(
        &mut self,
        reader: &CatalogSceneAssetReader,
        family: GameFamily,
        resource: &str,
        channel: i64,
        volume: f64,
        character_model: Option<&str>,
    ) {
        let resolved = resource
            .strip_prefix("ui:")
            .map(|event| Self::ui_sound_path(family, event))
            .unwrap_or(resource);
        self.play_ex(
            reader,
            family,
            resolved,
            SoundOrigin::Local,
            None,
            None,
            channel,
            volume,
            0.0,
            0.0,
            false,
            character_model,
        );
    }

    /// Play a world-positioned sound resource from the product catalog (default `attenuation = 1.0`, `channel = 0`).
    pub fn play_at(
        &mut self,
        reader: &CatalogSceneAssetReader,
        family: GameFamily,
        resource: &str,
        position: Vec3,
        volume: f64,
    ) {
        self.play_at_with_attenuation(reader, family, resource, position, volume, 1.0, 0);
    }

    /// Play a world-positioned sound resource with explicit Quake attenuation (`0=ATTN_NONE`,
    /// `1=ATTN_NORM`, `2=ATTN_IDLE`, `3=ATTN_STATIC`) and channel.
    #[allow(clippy::too_many_arguments)]
    pub fn play_at_with_attenuation(
        &mut self,
        reader: &CatalogSceneAssetReader,
        family: GameFamily,
        resource: &str,
        position: Vec3,
        volume: f64,
        attenuation: f64,
        channel: i64,
    ) {
        self.play_ex(
            reader,
            family,
            resource,
            SoundOrigin::Fixed { position },
            None,
            None,
            channel,
            volume,
            attenuation,
            0.0,
            false,
            None,
        );
    }

    /// Play a sound attached to an entity slot with explicit low-pass wall occlusion (`0.0..=1.0`).
    #[allow(clippy::too_many_arguments)]
    pub fn play_entity_occluded(
        &mut self,
        reader: &CatalogSceneAssetReader,
        family: GameFamily,
        resource: &str,
        actor_slot: usize,
        position: Vec3,
        channel: i64,
        volume: f64,
        attenuation: f64,
        occlusion_lpf: f32,
    ) {
        let actor = self.actor_id(actor_slot);
        let _ = self.engine.update_actor(&actor, position);
        self.play_ex(
            reader,
            family,
            resource,
            SoundOrigin::Actor {
                actor: actor.clone(),
            },
            Some(actor),
            Some((actor_slot, position)),
            channel,
            volume,
            attenuation,
            occlusion_lpf,
            false,
            None,
        );
    }

    /// Resolve the canonical UI menu sound path per `WinQuake/menu.c`, `quake-2/client/menu.c`,
    /// and `quake-iii-arena/code/q3_ui/ui_qmenu.c:1733-1736`.
    pub fn ui_sound_path(family: GameFamily, event: &str) -> &'static str {
        match (family, event) {
            (GameFamily::Q1, "move") => "misc/menu1.wav",
            (GameFamily::Q1, "enter" | "open" | "confirm") => "misc/menu2.wav",
            (GameFamily::Q1, "change" | "back" | "close" | "reject" | "buzz") => "misc/menu3.wav",
            (GameFamily::Q2, "open") => "misc/menu1.wav",
            (GameFamily::Q2, "move" | "enter" | "change" | "confirm" | "reject" | "buzz") => {
                "misc/menu2.wav"
            }
            (GameFamily::Q2, "back" | "close") => "misc/menu3.wav",
            (GameFamily::Q3, "enter" | "open" | "change" | "confirm") => "sound/misc/menu1.wav",
            (GameFamily::Q3, "move") => "sound/misc/menu2.wav",
            (GameFamily::Q3, "back" | "close") => "sound/misc/menu3.wav",
            (GameFamily::Q3, "reject" | "buzz") => "sound/misc/menu4.wav",
            (GameFamily::Q3, _) => "sound/misc/menu2.wav",
            _ => "misc/menu1.wav",
        }
    }

    fn resolve_cached_sound(
        &mut self,
        reader: &CatalogSceneAssetReader,
        family: GameFamily,
        resource: &str,
        character_model: Option<&str>,
    ) -> Option<(PcmSound, SharedPcmClip)> {
        let raw = resource.trim().replace('\\', "/");
        if raw.is_empty() {
            return None;
        }
        // Resolve `#` root-relative paths and `*` sexed/character voice sounds (`bank.ts`).
        let mut candidates: Vec<String> = Vec::new();
        if let Some(rest) = raw.strip_prefix('#') {
            candidates.push(rest.trim_start_matches('/').to_string());
        } else if let Some(voice) = raw.strip_prefix('*') {
            let model = character_model.unwrap_or(match family {
                GameFamily::Q2 => "male",
                GameFamily::Q3 => "sarge",
                GameFamily::Q1 => "player",
            });
            match family {
                GameFamily::Q2 => {
                    candidates.push(format!("players/{model}/{voice}"));
                    candidates.push(format!("sound/player/{model}/{voice}"));
                    candidates.push(format!("sound/player/male/{voice}"));
                }
                GameFamily::Q3 => {
                    candidates.push(format!("sound/player/{model}/{voice}"));
                    candidates.push(format!("sound/player/sarge/{voice}"));
                    candidates.push(format!("sound/player/james/{voice}"));
                }
                GameFamily::Q1 => {
                    candidates.push(format!("sound/player/{voice}"));
                }
            }
        } else if raw.starts_with("sound/") {
            candidates.push(raw.clone());
        } else {
            candidates.push(format!("sound/{raw}"));
            candidates.push(raw.clone());
        }

        let cache_key = SoundCacheKey {
            family: family_tag(family),
            bank: reader.product_id().to_string(),
            path: format!("{raw}@{}", character_model.unwrap_or("")),
        };
        if let Some(cached) = self.wav_cache.get(&cache_key) {
            return cached.clone();
        }
        let mut decoded = None;
        for path in &candidates {
            if let Ok(Some(asset)) = reader.read(path) {
                match decode_family_wav(&asset.bytes, family, path) {
                    Ok(pcm) => {
                        // `AudioMixer` enforces mono SFX (`S_LoadSound`); reject stereo cleanly.
                        if pcm.channels == 1 && pcm.frame_count > 0 {
                            let clip = SharedPcmClip::from_pcm_sound(&pcm);
                            decoded = Some((pcm, clip));
                            break;
                        }
                    }
                    Err(err) => {
                        eprintln!("Audio decode failed for {path}: {err}");
                    }
                }
            }
        }
        self.wav_cache.insert(cache_key, decoded.clone());
        decoded
    }

    #[allow(clippy::too_many_arguments)]
    fn play_ex(
        &mut self,
        reader: &CatalogSceneAssetReader,
        family: GameFamily,
        resource: &str,
        origin: SoundOrigin,
        actor: Option<ActorId>,
        actor_slot_pos: Option<(usize, Vec3)>,
        channel: i64,
        volume: f64,
        attenuation: f64,
        occlusion_lpf: f32,
        force_loop: bool,
        character_model: Option<&str>,
    ) {
        let raw = resource.trim().replace('\\', "/");
        if raw.is_empty() {
            return;
        }
        if let Some((mut pcm, mut clip)) =
            self.resolve_cached_sound(reader, family, &raw, character_model)
        {
            if force_loop {
                if pcm.loop_start.is_none() {
                    pcm.loop_start = Some(0);
                }
                if clip.loop_start.is_none() {
                    clip.loop_start = Some(0);
                }
            } else if actor.is_none() || channel == 0 {
                // Detached (`entity = -1`) or `CHAN_AUTO (0)` one-shots cannot be replaced on an
                // entity channel, so strip embedded WAV `cue` markers to prevent orphan infinite loops!
                pcm.loop_start = None;
                clip.loop_start = None;
            }
            if self.hrtf_enabled || self.reverb_enabled {
                let (actor_slot, pos) = match (&origin, actor_slot_pos) {
                    (SoundOrigin::Local, Some((slot, _))) => (Some(slot), None),
                    (_, Some((slot, p))) => (Some(slot), Some(p)),
                    (SoundOrigin::Fixed { position }, None) => (None, Some(*position)),
                    _ => (None, None),
                };
                let profile = SpatialVoiceProfile::for_family(family_to_sound_family(family));
                let _ = self
                    .realtime_tx
                    .try_push(RealtimeAudioCommand::PlayProfiledVoice {
                        clip,
                        actor_slot,
                        channel: channel as i32,
                        origin: pos,
                        volume: volume.clamp(0.0, 1.0) as f32,
                        attenuation: attenuation.max(0.0) as f32,
                        occlusion_lpf: occlusion_lpf.clamp(0.0, 1.0),
                        looping: force_loop,
                        profile,
                    });
                return;
            }
            let request = PlaySound {
                owner: None,
                sound: SoundAsset { name: raw, pcm },
                family: family_to_sound_family(family),
                actor,
                origin,
                audience: AudioAudience::World,
                channel,
                volume: volume.clamp(0.0, 1.0),
                attenuation: attenuation.max(0.0),
                delay_seconds: None,
                server_milliseconds: None,
            };
            let _ = self.engine.play(&request);
        }
    }

    /// Mix `frames` stereo frames directly without requiring a hardware audio device (for deterministic tests).
    #[cfg(test)]
    pub fn mix_headless_frames(&mut self, frames: i64) -> Result<Vec<i16>, String> {
        self.engine.update_music();
        self.engine.mix_output(frames)
    }

    /// Update listener pose, step music volume smoothing, and pump mixed PCM into SDL2
    /// (the real-time `f32` HRTF/EFX thread consumes `realtime_tx` asynchronously without locks).
    pub fn pump(&mut self, origin: Vec3, axis: Axis, underwater: bool, work_ms: f64) {
        self.set_listener(origin, axis, underwater);
        self.engine.update_music();
        let _ = self.engine.pump(None, work_ms.max(0.0));
    }

    /// Close the unified audio output device and all attached streams cleanly.
    pub fn close(&mut self) {
        self.dsp_active.store(false, Ordering::Relaxed);
        self.engine.stop_music("realtime-dsp");
        self.stop_music();
        self.engine.close();
    }
}

impl Drop for LiveAudioHost {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn q3_ui_menu_sound_paths_match_ui_qmenu_c() {
        assert_eq!(
            LiveAudioHost::ui_sound_path(GameFamily::Q3, "enter"),
            "sound/misc/menu1.wav"
        );
        assert_eq!(
            LiveAudioHost::ui_sound_path(GameFamily::Q3, "move"),
            "sound/misc/menu2.wav"
        );
        assert_eq!(
            LiveAudioHost::ui_sound_path(GameFamily::Q3, "back"),
            "sound/misc/menu3.wav"
        );
        assert_eq!(
            LiveAudioHost::ui_sound_path(GameFamily::Q3, "reject"),
            "sound/misc/menu4.wav"
        );
    }

    #[test]
    fn menu_music_respects_anthology_default_and_strict_classic_opt_out() {
        let mut host = LiveAudioHost::open(false);
        assert!(!host.geometry_occlusion);
        assert!(host.allow_rerelease_music_fallback);
        let off_prefs = MusicPlaybackPrefs {
            playback_mode: "map",
            soundtrack_source: "auto",
            selected_track: "auto",
            menu_track: "0",
            pause_on_menu: false,
        };
        host.start_menu_music_with_prefs(None, "q1-classic-id1", &off_prefs);
        assert!(host.active_music_track.is_none());

        host.allow_rerelease_music_fallback = false;
        let strict_prefs = MusicPlaybackPrefs {
            playback_mode: "map",
            soundtrack_source: "strict",
            selected_track: "auto",
            menu_track: "auto",
            pause_on_menu: false,
        };
        host.start_menu_music_with_prefs(None, "q1-classic-id1", &strict_prefs);
        assert!(host.active_music_track.is_none());
        host.start_menu_music_with_prefs(None, "q2-classic-baseq2", &strict_prefs);
        assert!(host.active_music_track.is_none());
        assert!(!host.is_music_user_paused());
        assert!(host.toggle_music_pause());
        assert!(host.is_music_user_paused());
        assert!(!host.toggle_music_pause());
        host.set_volume(0.5);
        assert!((host.volume - 0.5).abs() < 1e-6);
        host.clear_cache();
        host.close();
    }

    #[test]
    fn remap_q2_track_uses_official_xatrix_and_rogue_tables() {
        assert_eq!(remap_q2_track(2, true, "xatrix"), 9);
        assert_eq!(remap_q2_track(3, true, "xatrix"), 13);
        assert_eq!(remap_q2_track(4, true, "xatrix"), 14);
        assert_eq!(remap_q2_track(2, true, "rogue"), 12);
        assert_eq!(remap_q2_track(11, true, "rogue"), 21);
        assert_eq!(remap_q2_track(2, false, "xatrix"), 2);
    }

    #[test]
    fn real_steam_ogg_track_decodes_and_mixes_nonzero_pcm() {
        let path = std::path::Path::new(
            "/home/buzzkill/.local/share/Steam/steamapps/common/Quake/rerelease/id1/music/track02.ogg",
        );
        if !path.is_file() {
            return;
        }
        let bytes = std::fs::read(path).expect("read track02.ogg");
        let stream = open_music_stream_from_bytes(bytes, "music/track02.ogg", GameFamily::Q1)
            .expect("NativeVorbisStream should decode track02.ogg");
        let mut host = LiveAudioHost::open(false);
        host.set_music_volume(0.5);
        assert!(host.attach_music_stream(
            stream,
            None,
            true,
            GameFamily::Q1,
            "q1-rerelease-id1",
            "music/track02.ogg",
            "test:track02",
        ));
        assert_eq!(host.now_playing_label(), "Quake - track02.ogg");
        // Mix several chunks past any leading silence and verify non-zero audio output.
        let mut peak: i32 = 0;
        for _ in 0..8 {
            let pcm = host.mix_headless_frames(4096).expect("mix music frames");
            for &s in &pcm {
                peak = peak.max(i32::from(s).abs());
            }
            if peak > 0 {
                break;
            }
        }
        assert!(peak > 0, "decoded OGG music must produce non-zero PCM");
        host.close();
    }

    /// Build a minimal valid 16-bit mono RIFF/WAVE buffer with an optional `smpl` loop start frame.
    fn make_test_wav_bytes(sample_rate: u32, samples: &[i16], loop_start: Option<u32>) -> Vec<u8> {
        let data_bytes = (samples.len() * 2) as u32;
        let smpl_bytes: u32 = if loop_start.is_some() { 8 + 60 } else { 0 };
        let riff_len = 4 + (8 + 16) + (8 + data_bytes) + smpl_bytes;
        let mut out = Vec::with_capacity((riff_len + 8) as usize);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&riff_len.to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM
        out.extend_from_slice(&1u16.to_le_bytes()); // mono
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_bytes.to_le_bytes());
        for &s in samples {
            out.extend_from_slice(&s.to_le_bytes());
        }
        if let Some(ls) = loop_start {
            out.extend_from_slice(b"smpl");
            out.extend_from_slice(&60u32.to_le_bytes());
            for _ in 0..7 {
                out.extend_from_slice(&0u32.to_le_bytes());
            }
            out.extend_from_slice(&1u32.to_le_bytes()); // 1 sample loop
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes()); // cue id
            out.extend_from_slice(&0u32.to_le_bytes()); // type
            out.extend_from_slice(&ls.to_le_bytes()); // start
            out.extend_from_slice(&(samples.len() as u32).to_le_bytes()); // end
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
        }
        out
    }

    #[test]
    fn static_speakers_attenuate_with_distance_never_stack_and_silence_on_menu_pause() {
        let mut host = LiveAudioHost::open(false);
        let default_axis = Axis {
            forward: Vec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            left: Vec3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            up: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
        };
        host.set_listener(
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            default_axis,
            false,
        );

        let wav = make_test_wav_bytes(11025, &[12_000i16; 256], Some(0));
        let tmp_dir = std::env::temp_dir().join(format!(
            "quake_audio_host_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(tmp_dir.join("sound/ambience")).unwrap();
        std::fs::create_dir_all(tmp_dir.join("sound/misc")).unwrap();
        std::fs::write(tmp_dir.join("sound/ambience/fire1.wav"), &wav).unwrap();
        std::fs::write(
            tmp_dir.join("sound/misc/menu1.wav"),
            make_test_wav_bytes(11025, &[10_000i16; 128], None),
        )
        .unwrap();
        let cat = SyncInstalledCatalog {
            corpus_root: tmp_dir.to_string_lossy().into_owned(),
            generation: 0,
            root_archives: Vec::new(),
            products: vec![quake_content::catalog_index::SyncCatalogProduct {
                id: "q1-classic-id1".to_string(),
                expectation_id: "q1-classic-id1".to_string(),
                family: "q1".to_string(),
                edition: "classic".to_string(),
                campaign: "id1".to_string(),
                content_directory: "id1".to_string(),
                base_product: None,
                availability: quake_content::catalog_index::SyncAvailability::Installed,
                loose_root: Some(tmp_dir.to_string_lossy().into_owned()),
                user_root: None,
                addon_root: None,
                archives: Vec::new(),
                user_archives: Vec::new(),
                addon_archives: Vec::new(),
                maps: Vec::new(),
                diagnostics: Vec::new(),
            }],
        };
        let reader = CatalogSceneAssetReader::from_catalog(&cat, "q1-classic-id1").unwrap();

        // 1) 25 distant `ATTN_STATIC (3.0)` torches at 800u (> 333u cutoff) MUST produce exact 0 output!
        let distant_speakers: Vec<crate::gameplay::TargetSpeaker> = (0..25)
            .map(|i| crate::gameplay::TargetSpeaker {
                targetname: None,
                origin: [800.0 + (i as f32) * 16.0, 0.0, 0.0],
                noise: "ambience/fire1.wav".to_string(),
                looped: true,
                active: true,
                volume: 0.5,
                attenuation: 3.0,
            })
            .collect();
        let mut mask = Vec::new();
        host.sync_looped_speakers(&reader, GameFamily::Q1, &distant_speakers, &mut mask);
        let distant_pcm = host.mix_headless_frames(512).expect("mix distant");
        let max_distant = distant_pcm
            .iter()
            .map(|s| s.unsigned_abs())
            .max()
            .unwrap_or(0);
        assert_eq!(
            max_distant, 0,
            "distant ATTN_STATIC speakers beyond 333u must be completely silent"
        );

        // 2) Nearby torch at (0, 100, 0) (to the listener's left) attenuates & pans left, and
        //    calling `sync_looped_speakers` 20 times NEVER stacks duplicate voices!
        host.stop_world_sounds();
        mask.clear();
        let nearby = vec![crate::gameplay::TargetSpeaker {
            targetname: None,
            origin: [0.0, 100.0, 0.0],
            noise: "ambience/fire1.wav".to_string(),
            looped: true,
            active: true,
            volume: 0.5,
            attenuation: 3.0,
        }];
        for _ in 0..20 {
            host.sync_looped_speakers(&reader, GameFamily::Q1, &nearby, &mut mask);
        }
        let near_pcm = host.mix_headless_frames(512).expect("mix nearby");
        let left_peak = near_pcm
            .iter()
            .step_by(2)
            .map(|s| s.unsigned_abs())
            .max()
            .unwrap_or(0);
        let right_peak = near_pcm
            .iter()
            .skip(1)
            .step_by(2)
            .map(|s| s.unsigned_abs())
            .max()
            .unwrap_or(0);
        assert!(
            left_peak > 500 && left_peak < 12_000,
            "unexpected left_peak={left_peak}"
        );
        assert!(
            left_peak > right_peak,
            "emitter at +Y (listener left) must pan louder in left ear ({left_peak} vs {right_peak})"
        );

        // 3) Entering the Esc menu (`stop_world_sounds`) immediately silences world ambients,
        //    while menu selection sounds (`ui:move`) still play crisply!
        host.stop_world_sounds();
        let paused_pcm = host.mix_headless_frames(512).expect("mix paused");
        assert_eq!(
            paused_pcm
                .iter()
                .map(|s| s.unsigned_abs())
                .max()
                .unwrap_or(0),
            0,
            "world sounds must not persist into the paused menu"
        );

        host.play_ui_sound(Some(&cat), "", "move");
        let menu_pcm = host.mix_headless_frames(256).expect("mix menu move");
        assert!(
            menu_pcm.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0) > 1000,
            "startup menu selection sound must produce audible PCM output even when level == None"
        );

        // 4) Detached `CHAN_AUTO` one-shot using a WAV with a `smpl` loop marker must NOT loop forever!
        host.stop_world_sounds();
        host.play_at(
            &reader,
            GameFamily::Q1,
            "ambience/fire1.wav",
            Vec3 {
                x: 32.0,
                y: 0.0,
                z: 0.0,
            },
            0.8,
        );
        let _ = host.mix_headless_frames(2048).expect("consume one-shot");
        let after_oneshot = host.mix_headless_frames(512).expect("after one-shot ended");
        assert_eq!(
            after_oneshot
                .iter()
                .map(|s| s.unsigned_abs())
                .max()
                .unwrap_or(0),
            0,
            "CHAN_AUTO one-shot must end cleanly even if WAV contains a loop marker"
        );

        host.close();
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}

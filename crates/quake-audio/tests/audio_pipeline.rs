// SPDX-License-Identifier: GPL-2.0-or-later
//! Integration tests for WAV decoding, UnifiedAudio mixing, and native Vorbis dlopen host.

use std::rc::Rc;

use quake_audio::engine::{
    AudioAudience, AudioDeviceOptions, AudioListener, BufferedAudioDeviceFactory, PlaySound,
    SoundAsset, SoundOrigin, UnifiedAudio, UnifiedAudioOptions,
};
use quake_audio::output::DEFAULT_AUDIO_OUTPUT_FORMAT;
use quake_audio::types::SoundFamily;
use quake_audio::vorbis::{DlopenVorbisHost, VorbisHost};
use quake_audio::wav::decode_wav;
use quake_contracts::identity::create_identity_owner;
use quake_contracts::math::{Axis, Vec3};

fn build_test_wav(sample_rate: u32, samples: &[i16]) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36 + data_bytes;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

#[test]
fn wav_decode_and_unified_audio_mix_produces_nonzero_pcm() {
    let mut tone = Vec::with_capacity(2205);
    for i in 0..2205 {
        let phase = 2.0 * std::f64::consts::PI * 440.0 * (i as f64 / 22050.0);
        tone.push((phase.sin() * 16000.0) as i16);
    }
    let wav_bytes = build_test_wav(22050, &tone);
    let decoded = decode_wav(&wav_bytes).expect("decode_wav");
    assert_eq!(decoded.sample_rate(), 22050);
    assert_eq!(decoded.channels(), 1);
    assert_eq!(decoded.frame_count(), 2205);

    let mut engine = UnifiedAudio::new(UnifiedAudioOptions {
        sample_rate: Some(44100),
        output_format: Some(DEFAULT_AUDIO_OUTPUT_FORMAT),
        milliseconds: Rc::new(|| 0.0),
        random: Rc::new(|| 1),
        max_actors: Some(64),
        on_sound: None,
    })
    .expect("audio engine");

    let mut factory = BufferedAudioDeviceFactory::default();
    engine
        .open_device(
            AudioDeviceOptions {
                device_name: None,
                buffer_frames: Some(512),
            },
            &mut factory,
        )
        .expect("open buffered device");

    let id = create_identity_owner("audio-test");
    engine
        .set_listeners(&[AudioListener {
            seat: id.seat(0),
            actor: None,
            origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            axis: Axis {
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
            },
            gain: 1.0,
            underwater: false,
        }])
        .expect("set_listeners");
    engine.set_effects_volume(1.0).expect("volume");

    let played = engine
        .play(&PlaySound {
            owner: None,
            sound: SoundAsset {
                name: "test/tone.wav".to_string(),
                pcm: decoded.pcm,
            },
            family: SoundFamily::Q1,
            actor: None,
            origin: SoundOrigin::Local,
            audience: AudioAudience::World,
            channel: 0,
            volume: 1.0,
            attenuation: 1.0,
            delay_seconds: None,
            server_milliseconds: None,
        })
        .expect("play");
    assert_eq!(played, 1);

    let mixed = engine.mix_output(512).expect("mix_output");
    assert_eq!(mixed.len(), 1024); // 512 stereo frames
    let peak = mixed.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
    assert!(peak > 1000, "expected audible mixed PCM, got peak={peak}");
    engine.close();
}

#[test]
fn dlopen_vorbis_host_rejects_missing_file_cleanly() {
    if let Ok(mut host) = DlopenVorbisHost::load() {
        let err = host.open("/nonexistent/quake_anthology_test.ogg");
        assert!(err.is_err(), "missing file must return VorbisError");
    }
}

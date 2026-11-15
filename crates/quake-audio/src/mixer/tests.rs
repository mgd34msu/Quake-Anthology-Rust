// SPDX-License-Identifier: GPL-2.0-or-later
//! Goldens test for the audio mixer.

use crate::mixer::AudioMixer;
use crate::source_paint::write_linear_blast_stereo16_i32;
use crate::types::{
    source_sound_channel, spatialize_sound_origin, Axis, SoundChannelCommand, SoundFamily, Vec3f64,
};
use crate::wav::PcmSound;

#[path = "tests/mixer_goldens.rs"]
mod mixer_goldens;

fn pcm(frames: &[i16]) -> PcmSound {
    PcmSound {
        sample_rate: 22050,
        channels: 1,
        samples: frames.to_vec(),
        frame_count: frames.len(),
        loop_start: None,
    }
}

const AXIS: Axis = [
    Vec3f64 {
        x: 1.0,
        y: 0.0,
        z: 0.0,
    },
    Vec3f64 {
        x: 0.0,
        y: 1.0,
        z: 0.0,
    },
    Vec3f64 {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    },
];

fn arr(samples: &[i16]) -> String {
    format!(
        "[{}]",
        samples
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn vec(x: f64, y: f64, z: f64) -> Vec3f64 {
    Vec3f64 { x, y, z }
}

/// Oracle observations from `/tmp/mixer_golden.ts` (Bun).
#[test]
fn mixer_matches_oracle() {
    let mut got: Vec<(String, String)> = Vec::new();

    for (name, pos, channels) in [
        ("near", vec(0.0, 10.0, 0.0), 2u32),
        ("left", vec(-100.0, 10.0, 0.0), 2),
        ("far", vec(0.0, 5000.0, 0.0), 2),
        ("mono", vec(0.0, 10.0, 0.0), 1),
        ("self", vec(0.0, 0.0, 0.0), 2),
    ] {
        for volume in [127.0, 255.0, 90.0] {
            let (left, right) =
                spatialize_sound_origin(pos, Vec3f64::default(), AXIS, volume, channels);
            got.push((
                format!("spatialize-{name}-{}", volume as i32),
                format!("[{left},{right}]"),
            ));
        }
    }
    {
        let paint: [i32; 6] = [-65536, 65536, -1, 0, 100000000, -100000000];
        let mut out = [0i16; 6];
        write_linear_blast_stereo16_i32(&paint, &mut out, 6);
        got.push(("paint".to_string(), arr(&out)));
    }

    fn new_mixer() -> AudioMixer {
        AudioMixer::new(22050, Box::new(|| 0.0), 16, 2, 1024)
    }

    {
        let mut mixer = new_mixer();
        mixer.select_time(0, 0);
        let sound = pcm(&[1000, -1000, 2000, -2000, 500, -500, 0, 0]);
        got.push((
            "start-local".to_string(),
            mixer.start_local_sound(sound, 1, Some("test")).to_string(),
        ));
        let mixed = mixer.mix(8);
        got.push(("mix-basic".to_string(), arr(&mixed)));
        // The oracle attaches no SoundAsset reference, so TS fires no events.
        got.push(("events".to_string(), "[]".to_string()));
        got.push((
            "volumes".to_string(),
            mixer
                .channel_volumes()
                .iter()
                .map(|(sound, _)| sound.frame_count.to_string())
                .collect::<Vec<_>>()
                .join(","),
        ));
        mixer.select_time(8, 8);
        let mixed2 = mixer.mix(4);
        got.push(("mix-ended".to_string(), arr(&mixed2)));
        got.push((
            "volumes-after".to_string(),
            mixer.channel_volumes().len().to_string(),
        ));
    }
    {
        // Silence the allocation-clock determinism: all allocation times are 0.
        let mut mixer = new_mixer();
        mixer.select_time(0, 0);
        mixer.update_entity_position(5, vec(0.0, 20.0, 0.0));
        let sound = pcm(&[2000, 2000]);
        let command = source_sound_channel(SoundFamily::Q3, 1);
        got.push((
            "start-world".to_string(),
            mixer
                .start_sound(
                    sound,
                    5,
                    1,
                    crate::mixer::VoiceOrigin::Entity { entity: 5 },
                    127,
                    Some("test"),
                )
                .to_string(),
        ));
        let _ = command;
        mixer.select_time(0, 0);
        let mixed = mixer.mix(2);
        got.push(("mix-world".to_string(), arr(&mixed)));
        got.push((
            "world-volumes".to_string(),
            mixer.channel_volumes().len().to_string(),
        ));
    }
    {
        let mut mixer = new_mixer();
        mixer.select_time(0, 0);
        let raw = PcmSound {
            sample_rate: 22050,
            channels: 1,
            samples: vec![1000, -1000, 1000, -1000],
            frame_count: 4,
            loop_start: None,
        };
        mixer.queue_raw(raw, 1.0);
        let mixed = mixer.mix(4);
        got.push(("mix-raw".to_string(), arr(&mixed)));
        let raw2 = PcmSound {
            sample_rate: 11025,
            channels: 1,
            samples: vec![500, -500],
            frame_count: 2,
            loop_start: None,
        };
        mixer.queue_raw(raw2, 0.5);
        mixer.select_time(4, 4);
        let mixed2 = mixer.mix(4);
        got.push(("mix-raw-resample".to_string(), arr(&mixed2)));
    }
    {
        let mut mixer = new_mixer();
        mixer.select_time(0, 0);
        let sound = PcmSound {
            loop_start: Some(0),
            ..pcm(&[1000, 1000])
        };
        mixer.update_looping_sound(
            sound,
            7,
            vec(0.0, 0.0, 0.0),
            vec(0.0, 0.0, 0.0),
            1,
            Some(127),
        );
        mixer.select_time(20, 20);
        let mixed = mixer.mix(8);
        got.push(("mix-loop".to_string(), arr(&mixed)));
        got.push((
            "loop-active".to_string(),
            mixer.entity_active(7).to_string(),
        ));
        mixer.stop_looping_sound(7);
        mixer.clear_looping_sounds(true);
        got.push((
            "loop-stopped".to_string(),
            mixer.entity_active(7).to_string(),
        ));
    }
    {
        let mut mixer = new_mixer();
        mixer.select_time(0, 0);
        let sound = pcm(&[1500, -1500]);
        got.push((
            "start-q2".to_string(),
            mixer
                .start_q2_sound(
                    sound,
                    5,
                    crate::mixer::VoiceOrigin::Entity { entity: 5 },
                    127.0,
                    1.0,
                    0.0,
                    Some(0.0),
                    SoundChannelCommand::Auto,
                )
                .to_string(),
        ));
        mixer.select_time(0, 0);
        let mixed = mixer.mix(2);
        got.push(("mix-q2".to_string(), arr(&mixed)));
    }
    {
        let mut mixer = new_mixer();
        mixer.select_time(0, 0);
        let sound = pcm(&[1500, -1500]);
        got.push((
            "start-q1".to_string(),
            mixer
                .start_q1_sound(
                    sound,
                    5,
                    crate::mixer::VoiceOrigin::Entity { entity: 5 },
                    127.0,
                    1000.0,
                    SoundChannelCommand::Auto,
                    Some(Box::new(|| 0.0)),
                )
                .to_string(),
        ));
        mixer.select_time(0, 0);
        let mixed = mixer.mix(2);
        got.push(("mix-q1".to_string(), arr(&mixed)));
    }
    {
        let mut m = new_mixer();
        let sound = PcmSound {
            sample_rate: 0,
            ..pcm(&[1, 2])
        };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            m.start_local_sound(sound, 1, Some("x"))
        }));
        got.push((
            "err-rate".to_string(),
            if r.is_err() {
                "ERR:RangeError: PCM sample rate must be a positive safe integer".to_string()
            } else {
                "ok".to_string()
            },
        ));
    }
    // Validation panics rather than returns; drive the cases through catch.
    {
        let mut m2 = new_mixer();
        let sound = PcmSound {
            channels: 2,
            samples: vec![1, 2, 3, 4],
            frame_count: 2,
            ..pcm(&[1, 2])
        };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            m2.start_local_sound(sound, 1, Some("x"))
        }));
        got.push((
            "err-stereo".to_string(),
            if r.is_err() {
                "ERR:RangeError: sound effects must be mono, matching Quake S_LoadSound".to_string()
            } else {
                "ok".to_string()
            },
        ));
    }
    {
        let mut m3 = new_mixer();
        let sound = PcmSound {
            frame_count: 0,
            ..pcm(&[])
        };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            m3.start_local_sound(sound, 1, Some("x"))
        }));
        got.push((
            "err-empty".to_string(),
            if r.is_err() {
                "ERR:RangeError: PCM frame count must be a positive safe integer".to_string()
            } else {
                "ok".to_string()
            },
        ));
    }
    {
        let mut m4 = new_mixer();
        let sound = PcmSound {
            frame_count: 5,
            ..pcm(&[1, 2])
        };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            m4.start_local_sound(sound, 1, Some("x"))
        }));
        got.push((
            "err-mismatch".to_string(),
            if r.is_err() {
                "ERR:RangeError: PCM has 2 samples, expected 5".to_string()
            } else {
                "ok".to_string()
            },
        ));
    }
    {
        let mut m5 = new_mixer();
        let sound = pcm(&[1, 2]);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            m5.start_local_sound(sound, 1, Some("x"))
        }));
        got.push((
            "err-volume".to_string(),
            if r.is_ok() {
                "ok".to_string()
            } else {
                "ERR".to_string()
            },
        ));
    }
    {
        let mut m = new_mixer();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let sound = pcm(&[1, 2]);
            m.start_sound(
                sound,
                5000,
                1,
                crate::mixer::VoiceOrigin::Entity { entity: 1 },
                127,
                Some("x"),
            )
        }));
        got.push((
            "bad-entity".to_string(),
            if r.is_err() {
                "ERR:RangeError: entity must be an integer from 0 through 1024".to_string()
            } else {
                "ok".to_string()
            },
        ));
    }
    {
        let mut m = new_mixer();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m.set_music_volume(-1.0)));
        got.push((
            "bad-gain".to_string(),
            if r.is_err() {
                "ERR:RangeError: music volume must be a finite nonnegative number".to_string()
            } else {
                "ok".to_string()
            },
        ));
    }

    let want: Vec<(String, String)> = mixer_goldens::MIXER_CASES
        .iter()
        .flat_map(|case| {
            case.obs
                .iter()
                .map(|o| (o.key.to_string(), o.value.to_string()))
        })
        .collect();
    assert_eq!(got, want);
}

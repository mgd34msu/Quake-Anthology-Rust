// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle tests for the unified audio engine port.

use super::*;
use crate::streams::{StreamPcm, StreamSamples};
use crate::types::SoundFamily;
use crate::wav::PcmSound;
use quake_contracts::identity::create_identity_owner;
use quake_contracts::math::{Axis, Vec3};
use std::rc::Rc;
#[path = "tests/engine_goldens.rs"]
mod engine_goldens;

fn v3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

fn axis() -> Axis {
    Axis {
        forward: v3(1.0, 0.0, 0.0),
        left: v3(0.0, 1.0, 0.0),
        up: v3(0.0, 0.0, 1.0),
    }
}

fn pcm(samples: &[i16], loop_start: Option<usize>) -> PcmSound {
    PcmSound {
        sample_rate: 44100,
        channels: 1,
        samples: samples.to_vec(),
        frame_count: samples.len(),
        loop_start,
    }
}

fn snd(samples: &[i16], loop_start: Option<usize>) -> SoundAsset {
    SoundAsset {
        name: "a".to_string(),
        pcm: pcm(samples, loop_start),
    }
}

fn pcm_str(samples: &[i16]) -> String {
    samples[..24.min(samples.len())]
        .iter()
        .map(|s| s.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

fn err<T>(result: Result<T, String>) -> String {
    match result {
        Ok(_) => "ok".to_string(),
        Err(error) => {
            // Map Rust error text to the TS `RangeError:`/`Error:` prefixed form.
            let kind = if error.starts_with("Audio output requires")
                || error == "Invalid audio output rate"
                || error == "Sound volume must be 0..1"
                || error == "Invalid listener gain"
                || error == "Invalid effects gain"
                || error == "Mix request exceeds two seconds"
            {
                "RangeError"
            } else {
                "Error"
            };
            format!("{kind}:{error}")
        }
    }
}

struct Harness {
    owner: quake_contracts::identity::IdentityOwner,
}

fn mk(
    sample_rate: Option<u32>,
    format: Option<AudioOutputFormat>,
) -> Result<UnifiedAudio<'static>, String> {
    UnifiedAudio::new(UnifiedAudioOptions {
        sample_rate,
        output_format: format,
        milliseconds: Rc::new(|| 1000.0),
        random: Rc::new(|| 0),
        max_actors: None,
        on_sound: None,
    })
}

fn listener(seat: SeatId, actor: Option<ActorId>, gain: f64, underwater: bool) -> AudioListener {
    AudioListener {
        seat,
        actor,
        origin: v3(10.0, 20.0, 30.0),
        axis: axis(),
        gain,
        underwater,
    }
}

fn play(
    engine: &mut UnifiedAudio<'_>,
    actor: Option<ActorId>,
    origin: SoundOrigin,
    audience: AudioAudience,
    sound: SoundAsset,
    family: SoundFamily,
    channel: i64,
    volume: f64,
    attenuation: f64,
) -> Result<i64, String> {
    engine.play(&PlaySound {
        owner: None,
        sound,
        family,
        actor,
        origin,
        audience,
        channel,
        volume,
        attenuation,
        delay_seconds: None,
        server_milliseconds: None,
    })
}

#[test]
fn engine_oracle() {
    let harness = Harness {
        owner: create_identity_owner("sess"),
    };
    let seat1 = harness.owner.seat(1);
    let seat2 = harness.owner.seat(2);
    let actor1 = harness.owner.actor(5, 1);
    let actor2 = harness.owner.actor(5, 2);
    let base_snd = || snd(&[1000, 2000, 3000, 4000], None);
    let world = AudioAudience::World;
    let mut observed: Vec<(String, String)> = Vec::new();
    let mut push = |name: &str, value: String| {
        observed.push((name.to_string(), value));
    };

    // 1. construction validation
    push("rate-low", err(mk(Some(100), None)));
    push(
        "rate-low-explicit",
        err(mk(
            Some(100),
            Some(AudioOutputFormat {
                sample_rate: 44100,
                channels: 2,
                sample_bits: 16,
            }),
        )),
    );
    push(
        "format-bad",
        err(mk(
            Some(44100),
            Some(AudioOutputFormat {
                sample_rate: 100,
                channels: 2,
                sample_bits: 16,
            }),
        )),
    );
    push("rate-high", err(mk(Some(300000), None)));
    push("rate-good", err(mk(Some(22050), None)));

    // 2. no seats
    let mut e1 = mk(None, None).unwrap();
    push(
        "no-seat-play",
        match play(
            &mut e1,
            None,
            SoundOrigin::Local,
            world.clone(),
            base_snd(),
            SoundFamily::Q1,
            0,
            1.0,
            100.0,
        ) {
            Ok(count) => count.to_string(),
            Err(e) => e,
        },
    );
    push("no-seat-mix", pcm_str(&e1.mix(8).unwrap()));
    push(
        "clock",
        format!(
            "[{},{{\"outputSample\":{},\"sampleRate\":{},\"paused\":{}}}]",
            e1.sample_clock(),
            e1.voice_clock().output_sample,
            e1.voice_clock().sample_rate,
            e1.voice_clock().paused
        ),
    );
    push(
        "state",
        format!(
            "[\"{}\",{},null,{},null]",
            e1.output_state(),
            e1.queued_frames(),
            e1.pending_output().len()
        ),
    );

    // 3. one seat, plays of each family
    let mut e2 = mk(None, None).unwrap();
    e2.set_listeners(&[listener(seat1.clone(), None, 1.0, false)])
        .unwrap();
    push(
        "q1-play",
        match play(
            &mut e2,
            None,
            SoundOrigin::Local,
            world.clone(),
            base_snd(),
            SoundFamily::Q1,
            1,
            1.0,
            100.0,
        ) {
            Ok(count) => count.to_string(),
            Err(e) => e,
        },
    );
    push("q1-mix", pcm_str(&e2.mix(16).unwrap()));
    push(
        "clock2",
        format!(
            "[{},{{\"outputSample\":{},\"sampleRate\":{},\"paused\":{}}}]",
            e2.sample_clock(),
            e2.voice_clock().output_sample,
            e2.voice_clock().sample_rate,
            e2.voice_clock().paused
        ),
    );
    push(
        "q2-play",
        match play(
            &mut e2,
            None,
            SoundOrigin::Fixed {
                position: v3(50.0, 50.0, 50.0),
            },
            world.clone(),
            base_snd(),
            SoundFamily::Q2,
            2,
            0.5,
            3.0,
        ) {
            Ok(count) => count.to_string(),
            Err(e) => e,
        },
    );
    push("q2-mix", pcm_str(&e2.mix(16).unwrap()));
    let mut q3_req = PlaySound {
        owner: Some("prov".to_string()),
        sound: base_snd(),
        family: SoundFamily::Q3,
        actor: Some(actor1.clone()),
        origin: SoundOrigin::Actor {
            actor: actor1.clone(),
        },
        audience: world.clone(),
        channel: 1,
        volume: 1.0,
        attenuation: 200.0,
        delay_seconds: None,
        server_milliseconds: None,
    };
    push(
        "q3-play",
        match e2.play(&q3_req) {
            Ok(count) => count.to_string(),
            Err(e) => e,
        },
    );
    e2.update_actor(&actor1, v3(40.0, 40.0, 40.0)).unwrap();
    push("q3-mix", pcm_str(&e2.mix(16).unwrap()));

    // 4. volume validation (Rust play takes &PlaySound; rebuild request)
    let vol_req = |volume: f64| PlaySound {
        owner: None,
        sound: base_snd(),
        family: SoundFamily::Q1,
        actor: None,
        origin: SoundOrigin::Local,
        audience: world.clone(),
        channel: 1,
        volume,
        attenuation: 100.0,
        delay_seconds: None,
        server_milliseconds: None,
    };
    push("vol-high", err(e2.play(&vol_req(1.5))));
    push("vol-neg", err(e2.play(&vol_req(-0.1))));
    push("vol-nan", err(e2.play(&vol_req(f64::NAN))));

    // 5. listener validation
    push(
        "gain-neg",
        err(e2.set_listeners(&[listener(seat1.clone(), None, -1.0, false)])),
    );
    push(
        "gain-nan",
        err(e2.set_listeners(&[listener(seat1.clone(), None, f64::NAN, false)])),
    );
    push(
        "dup-seat",
        err(e2.set_listeners(&[
            listener(seat1.clone(), None, 1.0, false),
            listener(seat1.clone(), None, 1.0, false),
        ])),
    );
    push("effects-neg", err(e2.set_effects_volume(-1.0)));
    e2.set_effects_volume(0.5).unwrap();
    push(
        "aud-seat-mismatch",
        match play(
            &mut e2,
            None,
            SoundOrigin::Local,
            AudioAudience::Seat(seat2.clone()),
            base_snd(),
            SoundFamily::Q1,
            1,
            1.0,
            100.0,
        ) {
            Ok(count) => count.to_string(),
            Err(e) => e,
        },
    );
    push(
        "aud-seat-match",
        match play(
            &mut e2,
            None,
            SoundOrigin::Local,
            AudioAudience::Seat(seat1.clone()),
            base_snd(),
            SoundFamily::Q1,
            1,
            1.0,
            100.0,
        ) {
            Ok(count) => count.to_string(),
            Err(e) => e,
        },
    );
    push("aud-mix", pcm_str(&e2.mix(16).unwrap()));

    // 6. loops
    let mut e3 = mk(None, None).unwrap();
    e3.set_listeners(&[listener(seat1.clone(), Some(actor1.clone()), 1.0, false)])
        .unwrap();
    let loop_snd = || snd(&[500, 500, 500, 500], Some(0));
    e3.update_actor(&actor1, v3(10.0, 20.0, 30.0)).unwrap();
    let loop_req = |frame_number: i64| LoopSound {
        owner: Some("prov".to_string()),
        family: SoundFamily::Q3,
        actor: actor1.clone(),
        origin: SoundOrigin::Actor {
            actor: actor1.clone(),
        },
        audience: world.clone(),
        sound: loop_snd(),
        volume: 1.0,
        attenuation: 100.0,
        velocity: v3(0.0, 0.0, 0.0),
        frame_number,
        lifetime: LoopLifetime::Frame,
    };
    e3.r#loop(&loop_req(1)).unwrap();
    e3.end_loop_frame().unwrap();
    push("loop-mix", pcm_str(&e3.mix(16).unwrap()));
    e3.begin_loop_frame();
    e3.r#loop(&loop_req(2)).unwrap();
    e3.end_loop_frame().unwrap();
    push("loop2-mix", pcm_str(&e3.mix(16).unwrap()));
    e3.stop_loop(&actor1, &world, &None).unwrap();
    push("stop-mix", pcm_str(&e3.mix(16).unwrap()));
    push(
        "loop-nopos",
        err(e3.r#loop(&LoopSound {
            owner: None,
            family: SoundFamily::Q3,
            actor: actor2.clone(),
            origin: SoundOrigin::Actor {
                actor: actor2.clone(),
            },
            audience: world.clone(),
            sound: loop_snd(),
            volume: 1.0,
            attenuation: 100.0,
            velocity: v3(0.0, 0.0, 0.0),
            frame_number: 1,
            lifetime: LoopLifetime::Frame,
        })),
    );

    // 7. streams
    let mut e4 = mk(None, None).unwrap();
    e4.set_listeners(&[listener(seat1.clone(), None, 1.0, false)])
        .unwrap();
    let chunk = |samples: &[i16], source_sample: i64, reset: bool| StreamPcm {
        samples: StreamSamples::I16(samples.to_vec()),
        channels: 2,
        sample_rate: 44100,
        source_sample,
        reset_stream: reset,
    };
    e4.queue_stream(
        AudioStreamTarget {
            id: "voice".to_string(),
            audience: world.clone(),
            gain: 0.5,
        },
        &chunk(&[1000, 1000, 1000, 1000, 1000, 1000, 1000, 1000], 0, true),
    )
    .unwrap();
    push("stream-mix", pcm_str(&e4.mix(8).unwrap()));
    e4.pause_stream("voice", true);
    push("stream-paused-mix", pcm_str(&e4.mix(8).unwrap()));
    e4.pause_stream("voice", false);
    e4.queue_stream(
        AudioStreamTarget {
            id: "voice".to_string(),
            audience: world.clone(),
            gain: 0.5,
        },
        &chunk(&[2000, 2000, 2000, 2000], 4, false),
    )
    .unwrap();
    push("stream2-mix", pcm_str(&e4.mix(8).unwrap()));
    push(
        "checkpoint",
        if e4.capture_stream_checkpoint("voice").unwrap().is_some() {
            "has"
        } else {
            "none"
        }
        .to_string(),
    );

    // 8. paused engine + mix range
    e4.pause(true).unwrap();
    push("paused-mix", pcm_str(&e4.mix(8).unwrap()));
    push(
        "paused-clock",
        format!(
            "[{},{{\"outputSample\":{},\"sampleRate\":{},\"paused\":{}}}]",
            e4.sample_clock(),
            e4.voice_clock().output_sample,
            e4.voice_clock().sample_rate,
            e4.voice_clock().paused
        ),
    );
    e4.pause(false).unwrap();
    push("mix-big", err(e4.mix(44100 * 3)));
    push("mix-neg", err(e4.mix(-1)));
    push("mix-ok", pcm_str(&e4.mix(4).unwrap()));

    // 9. underwater + statics + ambient
    let mut e5 = mk(None, None).unwrap();
    e5.set_listeners(&[listener(seat1.clone(), None, 1.0, true)])
        .unwrap();
    push(
        "uw-play",
        match play(
            &mut e5,
            None,
            SoundOrigin::Local,
            world.clone(),
            base_snd(),
            SoundFamily::Q1,
            1,
            1.0,
            100.0,
        ) {
            Ok(count) => count.to_string(),
            Err(e) => e,
        },
    );
    push("uw-mix", pcm_str(&e5.mix(16).unwrap()));
    let static_snd = snd(&[800, 800, 800, 800, 800, 800, 800, 800], Some(0));
    push(
        "static",
        match e5.add_static_sound(&seat1, &static_snd, v3(10.0, 20.0, 30.0), 1.0, 100.0, 7) {
            Ok(accepted) => accepted.to_string(),
            Err(e) => e,
        },
    );
    push("static-mix", pcm_str(&e5.mix(16).unwrap()));
    e5.remove_static_sound(&seat1, 7).unwrap();
    push("static-off", pcm_str(&e5.mix(16).unwrap()));
    e5.update_ambient(&seat1, &[static_snd], &[10.0], 0.1, 0.3, 100.0)
        .unwrap();
    push("amb-mix", pcm_str(&e5.mix(16).unwrap()));

    // 10. retire + reuse
    let mut e6 = mk(None, None).unwrap();
    e6.set_listeners(&[listener(seat1.clone(), None, 1.0, false)])
        .unwrap();
    e6.update_actor(&actor1, v3(10.0, 20.0, 30.0)).unwrap();
    play(
        &mut e6,
        Some(actor1.clone()),
        SoundOrigin::Actor {
            actor: actor1.clone(),
        },
        world.clone(),
        base_snd(),
        SoundFamily::Q1,
        1,
        1.0,
        100.0,
    )
    .unwrap();
    e6.retire_absent_actors(&[]).unwrap();
    push(
        "retire-play",
        match play(
            &mut e6,
            Some(actor2.clone()),
            SoundOrigin::Fixed {
                position: v3(10.0, 20.0, 30.0),
            },
            world.clone(),
            base_snd(),
            SoundFamily::Q1,
            1,
            1.0,
            100.0,
        ) {
            Ok(count) => count.to_string(),
            Err(e) => e,
        },
    );
    push("retire-mix", pcm_str(&e6.mix(16).unwrap()));

    // 11. voice events
    let mut e7 = mk(None, None).unwrap();
    let events: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&events);
    e7.observe_voices(Box::new(move |event| match event {
        AudioVoiceEvent::Start {
            voice_id,
            output_sample,
            ..
        } => {
            seen.borrow_mut()
                .push(format!("start:{voice_id}:{output_sample}:true"));
        }
        AudioVoiceEvent::Stop {
            seat,
            voice_id,
            output_sample,
            reason,
        } => {
            let _ = seat;
            seen.borrow_mut()
                .push(format!("stop:{voice_id}:{output_sample}:{reason:?}"));
        }
    }))
    .unwrap();
    e7.set_listeners(&[listener(seat1.clone(), None, 1.0, false)])
        .unwrap();
    play(
        &mut e7,
        None,
        SoundOrigin::Local,
        world.clone(),
        base_snd(),
        SoundFamily::Q1,
        1,
        1.0,
        100.0,
    )
    .unwrap();
    push("events", events.borrow().join(";"));

    // 12. closed engine
    let mut e8 = mk(None, None).unwrap();
    e8.close();
    push(
        "closed-play",
        err(play(
            &mut e8,
            None,
            SoundOrigin::Local,
            world.clone(),
            base_snd(),
            SoundFamily::Q1,
            1,
            1.0,
            100.0,
        )),
    );
    push("closed-mix", err(e8.mix(4)));
    push("closed-state", e8.output_state().to_string());

    assert_eq!(observed.len(), engine_goldens::OBS.len());
    for (actual, expected) in observed.iter().zip(engine_goldens::OBS.iter()) {
        assert_eq!(actual.0, expected.0);
        assert_eq!(actual.1, expected.1, "observation {}", expected.0);
    }
}

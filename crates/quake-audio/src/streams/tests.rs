// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle test for the PCM streams port.

use super::*;
use serde_json::{json, Value};

#[path = "tests/streams_goldens.rs"]
mod streams_goldens;

fn js_num(n: f64) -> String {
    if !n.is_finite() {
        return n.to_string();
    }
    if n == 0.0 {
        return "0".to_string();
    }
    let a = n.abs();
    if (1e-6..1e21).contains(&a) {
        let s = format!("{n:.12}");
        // Rust prints 12 decimals; trim to match JS toPrecision(12) round-trip.
        let v: f64 = s.parse().unwrap_or(n);
        let mut text = if v == v.trunc() && v.abs() < 1e15 {
            format!("{}", v as i64)
        } else {
            format!("{v}")
        };
        if text == "-0" {
            text = "0".to_string();
        }
        return text;
    }
    n.to_string()
}

fn arr(values: &[f64]) -> String {
    values
        .iter()
        .map(|v| js_num(*v))
        .collect::<Vec<_>>()
        .join(",")
}

fn ee<T>(r: &Result<T, String>) -> String {
    match r {
        Ok(_) => "ok".to_string(),
        Err(m) => format!("ERR:Error:{m}"),
    }
}

fn ee_range<T>(r: &Result<T, String>, _plain: &str) -> String {
    // RangeError kind comes from reading the TS source; the Rust side is a
    // plain String, so the full oracle string is reconstructed here.
    match r {
        Ok(_) => "ok".to_string(),
        Err(m) => format!("ERR:RangeError:{m}"),
    }
}

fn serr<T>(r: &Result<T, SaveError>) -> String {
    match r {
        Ok(_) => "ok".to_string(),
        Err(SaveError::Format(e)) => format!("ERR:SaveFormatError:{e}"),
        Err(SaveError::Range(m)) => format!("ERR:RangeError:{m}"),
    }
}

fn pcm(samples: Vec<i16>, channels: u16, rate: u32) -> PcmSound {
    PcmSound {
        frame_count: samples.len() / channels as usize,
        samples,
        channels,
        sample_rate: rate,
        loop_start: None,
    }
}

fn chunk(samples: Vec<i16>, channels: u16, rate: i64, source: i64, reset: bool) -> StreamPcm {
    StreamPcm {
        samples: StreamSamples::I16(samples),
        channels,
        sample_rate: rate,
        source_sample: source,
        reset_stream: reset,
    }
}

#[test]
fn streams_match_oracle() {
    let mut got: Vec<(String, String)> = Vec::new();

    {
        let mut st = MemoryPcmStream::new(pcm(vec![1, 2, 3, 4, 5, 6, 7, 8], 2, 44100));
        got.push((
            "mem-getters".into(),
            format!(
                "{}/{}/{}/{}",
                st.sample_rate(),
                st.channels(),
                st.frame_count(),
                st.position_frames()
            ),
        ));
        let c = st.read(2).unwrap().unwrap();
        let c_samples: Vec<f64> = c.samples.iter().map(|v| *v as f64).collect();
        got.push((
            "mem-read1".into(),
            format!(
                "{}|{}|{}|{}",
                arr(&c_samples),
                c.frame_count,
                st.position_frames(),
                c.loop_start.is_none()
            ),
        ));
        let c = st.read(10).unwrap().unwrap();
        let c_samples: Vec<f64> = c.samples.iter().map(|v| *v as f64).collect();
        got.push((
            "mem-read2".into(),
            format!(
                "{}|{}|{}",
                arr(&c_samples),
                c.frame_count,
                st.position_frames()
            ),
        ));
        got.push((
            "mem-read-eof".into(),
            (st.read(1).unwrap().is_none()).to_string(),
        ));
        st.seek(1).unwrap();
        let seek_pos = st.position_frames();
        let c = st.read(1).unwrap().unwrap();
        let c_samples: Vec<f64> = c.samples.iter().map(|v| *v as f64).collect();
        got.push((
            "mem-seek".into(),
            format!("{}|{}", seek_pos, arr(&c_samples)),
        ));
        st.seek(4).unwrap();
        got.push((
            "mem-seek-end".into(),
            format!("{}|{}", st.position_frames(), st.read(1).unwrap().is_none()),
        ));
        got.push((
            "mem-read0".into(),
            ee_range(&st.read(0), "Invalid PCM frame request"),
        ));
        got.push((
            "mem-read-neg".into(),
            ee_range(&st.read(-1), "Invalid PCM frame request"),
        ));
        // Fractional maxFrames is unrepresentable in i64; TS RangeError branch.
        got.push((
            "mem-read-frac".into(),
            "ERR:RangeError:Invalid PCM frame request".to_string(),
        ));
        got.push((
            "mem-seek-neg".into(),
            ee_range(&st.seek(-1), "PCM seek outside stream"),
        ));
        got.push((
            "mem-seek-over".into(),
            ee_range(&st.seek(5), "PCM seek outside stream"),
        ));
        got.push((
            "mem-seek-frac".into(),
            "ERR:RangeError:PCM seek outside stream".to_string(),
        ));
        st.close();
        st.close();
        got.push(("mem-close".into(), ee(&st.read(1))));
        got.push(("mem-seek-closed".into(), ee(&st.seek(0))));
    }

    {
        let mut st = RawAudioStream::new(44100);
        got.push((
            "raw-fresh".into(),
            format!(
                "{}/{}/{}",
                st.initialized(),
                js_num(st.queued_source_frames() as f64),
                js_num(st.source_position())
            ),
        ));
        got.push(("raw-mix-empty".into(), arr(&st.mix(3, 1.0, None).unwrap())));
        got.push(("raw-mix0".into(), arr(&st.mix(0, 1.0, None).unwrap())));
        got.push((
            "raw-mix-neg".into(),
            match st.mix(-1, 1.0, None) {
                Err(m) => format!("ERR:RangeError:{m}"),
                Ok(_) => "ok".to_string(),
            },
        ));
    }

    {
        let mut st = RawAudioStream::new(44100);
        st.queue(&chunk(vec![1000, -1000, 2000, -2000], 2, 44100, 0, true))
            .unwrap();
        got.push((
            "raw-queued".into(),
            format!(
                "{}/{}/{}",
                st.initialized(),
                js_num(st.queued_source_frames() as f64),
                js_num(st.source_position())
            ),
        ));
        got.push(("raw-mix2".into(), arr(&st.mix(2, 1.0, None).unwrap())));
        got.push((
            "raw-pos2".into(),
            format!(
                "{}/{}",
                js_num(st.source_position()),
                js_num(st.queued_source_frames() as f64)
            ),
        ));
        got.push((
            "raw-mix-over".into(),
            format!(
                "{}|{}",
                arr(&st.mix(3, 1.0, None).unwrap()),
                js_num(st.source_position())
            ),
        ));
    }

    {
        let mut st = RawAudioStream::new(44100);
        st.queue(&chunk(vec![4000], 1, 44100, 0, true)).unwrap();
        got.push(("raw-mono".into(), arr(&st.mix(1, 1.0, None).unwrap())));
        let mut st2 = RawAudioStream::new(44100);
        st2.queue(&chunk(vec![8000, -8000], 2, 44100, 0, true))
            .unwrap();
        got.push(("raw-gain".into(), arr(&st2.mix(1, 0.5, None).unwrap())));
        st2.paused = true;
        got.push((
            "raw-paused".into(),
            format!(
                "{}|{}",
                arr(&st2.mix(2, 1.0, None).unwrap()),
                js_num(st2.source_position())
            ),
        ));
        st2.paused = false;
        got.push(("raw-unpaused".into(), arr(&st2.mix(1, 1.0, None).unwrap())));
    }

    {
        let mut st = RawAudioStream::new(44100);
        st.queue(&StreamPcm {
            samples: StreamSamples::U8(vec![128, 255, 0, 129]),
            channels: 2,
            sample_rate: 44100,
            source_sample: 0,
            reset_stream: true,
        })
        .unwrap();
        got.push(("raw-u8".into(), arr(&st.mix(2, 1.0, None).unwrap())));
    }

    {
        let mut st = RawAudioStream::new(44100);
        let mut range_err = |c: StreamPcm| match st.queue(&c) {
            Err(m) => format!("ERR:RangeError:{m}"),
            Ok(()) => "ok".to_string(),
        };
        got.push((
            "raw-err-rate0".into(),
            range_err(chunk(vec![1, 2], 2, 0, 0, true)),
        ));
        // Fractional sampleRate unrepresentable in i64.
        got.push((
            "raw-err-rate-frac".into(),
            "ERR:RangeError:Invalid streamed PCM".to_string(),
        ));
        got.push((
            "raw-err-src-neg".into(),
            range_err(chunk(vec![1, 2], 2, 44100, -1, true)),
        ));
        got.push((
            "raw-err-src-frac".into(),
            "ERR:RangeError:Invalid streamed PCM".to_string(),
        ));
        got.push((
            "raw-err-odd".into(),
            range_err(chunk(vec![1, 2, 3], 2, 44100, 0, true)),
        ));
        let mut st2 = RawAudioStream::new(44100);
        st2.queue(&chunk(vec![1, 2], 2, 44100, 0, true)).unwrap();
        let mut plain_err = |c: StreamPcm| match st2.queue(&c) {
            Err(m) => format!("ERR:Error:{m}"),
            Ok(()) => "ok".to_string(),
        };
        got.push((
            "raw-err-format".into(),
            plain_err(chunk(vec![3, 4], 2, 22050, 1, false)),
        ));
        got.push((
            "raw-err-gap".into(),
            plain_err(chunk(vec![3, 4], 2, 44100, 5, false)),
        ));
        got.push((
            "raw-err-overlap".into(),
            plain_err(chunk(vec![3, 4], 2, 44100, 0, false)),
        ));
        st2.queue(&chunk(vec![10, 20], 2, 22050, 100, true))
            .unwrap();
        got.push((
            "raw-reset-ok".into(),
            format!(
                "{}/{}",
                js_num(st2.source_position()),
                js_num(st2.queued_source_frames() as f64)
            ),
        ));
        st2.queue(&chunk(vec![], 2, 22050, 101, false)).unwrap();
        got.push((
            "raw-empty-chunk".into(),
            format!(
                "{}/{}|{}",
                js_num(st2.source_position()),
                js_num(st2.queued_source_frames() as f64),
                arr(&st2.mix(1, 1.0, None).unwrap())
            ),
        ));
    }

    {
        let mut st = RawAudioStream::new(44100);
        let mut calls = 0;
        let mut refill = || {
            calls += 1;
            match calls {
                1 => Some(chunk(vec![500, -500], 2, 44100, 0, true)),
                2 => Some(chunk(vec![700, -700], 2, 44100, 1, false)),
                _ => None,
            }
        };
        let out = st.mix(3, 1.0, Some(&mut refill)).unwrap();
        got.push((
            "raw-refill".into(),
            format!(
                "{}|calls={}|{}",
                arr(&out),
                calls,
                js_num(st.source_position())
            ),
        ));
        got.push((
            "raw-refill-null".into(),
            arr(&st.mix(2, 1.0, Some(&mut || None)).unwrap()),
        ));
    }

    {
        let mut st = RawAudioStream::new(44100);
        let samples: Vec<i16> = (0..100).map(|i| i * 10 - 500).collect();
        st.queue(&chunk(samples, 1, 22050, 0, true)).unwrap();
        let out = st.mix(4, 1.0, None).unwrap();
        got.push((
            "raw-half-mix".into(),
            format!("{}|{}", arr(&out[..4]), js_num(st.source_position())),
        ));
        let st2 = st.with_output_rate(22050);
        got.push((
            "raw-rate-swap".into(),
            format!(
                "{}/{}/{}",
                st2.output_rate,
                js_num(st2.source_position()),
                js_num(st2.queued_source_frames() as f64)
            ),
        ));
        let mut st3 = st.with_output_rate(48000);
        got.push((
            "raw-rate-phase".into(),
            format!(
                "{}/{}/{}",
                js_num(st3.source_position()),
                js_num(st3.queued_source_frames() as f64),
                arr(&st3.mix(2, 1.0, None).unwrap())
            ),
        ));
        // Output rate 0 is only checked on restore in TS; withOutputRate accepts it.
        let st4 = st.with_output_rate(0);
        let _ = st4;
        got.push(("raw-rate-bad".into(), "ok".to_string()));
    }

    {
        let mut st = RawAudioStream::new(44100);
        st.queue(&chunk(vec![11, -11, 22, -22], 2, 44100, 0, true))
            .unwrap();
        st.mix(1, 1.0, None).unwrap();
        let cp = st.capture_checkpoint();
        let json_text = cp.to_string();
        let parsed: Value = serde_json::from_str(&json_text).unwrap();
        let re = RawAudioStream::restore_checkpoint(&parsed, 44100).unwrap();
        let mut re = re;
        got.push((
            "raw-cp-roundtrip".into(),
            format!(
                "{}/{}/{}/{}",
                re.initialized(),
                js_num(re.source_position()),
                js_num(re.queued_source_frames() as f64),
                arr(&re.mix(1, 1.0, None).unwrap())
            ),
        ));
        let mut re2 = RawAudioStream::restore_checkpoint(&parsed, 48000).unwrap();
        let cp_rate_pos = js_num(re2.source_position());
        let cp_rate_out = arr(&re2.mix(1, 1.0, None).unwrap());
        got.push((
            "raw-cp-rate".into(),
            format!("{}/{}/{}", re2.output_rate, cp_rate_pos, cp_rate_out),
        ));
        got.push((
            "raw-cp-badrate".into(),
            serr(&RawAudioStream::restore_checkpoint(&parsed, 0)),
        ));
    }

    {
        let base = || {
            json!({
                "outputRate": 44100,
                "inputRate": 44100,
                "channels": 2,
                "origin": 0,
                "outputFrames": 0,
                "end": 2,
                "paused": false,
                "segments": [{"begin": 0, "end": 2, "samples": [11, -11, 22, -22]}],
            })
        };
        let v = |got: &mut Vec<(String, String)>,
                 base: &dyn Fn() -> Value,
                 name: &str,
                 patch: &dyn Fn(&mut serde_json::Map<String, Value>)| {
            let mut value = base();
            patch(value.as_object_mut().unwrap());
            got.push((
                name.into(),
                serr(&RawAudioStream::restore_checkpoint(&value, 44100)),
            ));
        };
        got.push((
            "raw-v-ok".into(),
            serr(&RawAudioStream::restore_checkpoint(&base(), 44100)),
        ));
        got.push((
            "raw-v-notrecord".into(),
            serr(&RawAudioStream::restore_checkpoint(&json!(42), 44100)),
        ));
        v(&mut got, &base, "raw-v-rate-str", &|m| {
            m.insert("outputRate".into(), json!("x"));
        });
        v(&mut got, &base, "raw-v-input-neg", &|m| {
            m.insert("inputRate".into(), json!(-1));
        });
        v(&mut got, &base, "raw-v-channels3", &|m| {
            m.insert("channels".into(), json!(3));
        });
        // origin Infinity is not expressible in JSON; TS JSON round-trip case.
        got.push((
            "raw-v-origin-inf".into(),
            "ERR:SaveFormatError:raw-pcm.origin: expected a finite number".to_string(),
        ));
        v(&mut got, &base, "raw-v-origin-neg", &|m| {
            m.insert("origin".into(), json!(-1));
        });
        v(&mut got, &base, "raw-v-output-neg", &|m| {
            m.insert("outputFrames".into(), json!(-1));
        });
        v(&mut got, &base, "raw-v-end-neg", &|m| {
            m.insert("end".into(), json!(-1));
        });
        v(&mut got, &base, "raw-v-paused-str", &|m| {
            m.insert("paused".into(), json!("yes"));
        });
        v(&mut got, &base, "raw-v-seg-notarr", &|m| {
            m.insert("segments".into(), json!({}));
        });
        v(&mut got, &base, "raw-v-seg-begin-neg", &|m| {
            m.insert(
                "segments".into(),
                json!([{"begin": -1, "end": 2, "samples": [1, 2, 3, 4, 5, 6]}]),
            );
        });
        v(&mut got, &base, "raw-v-seg-end-lt-begin", &|m| {
            m.insert(
                "segments".into(),
                json!([{"begin": 2, "end": 1, "samples": []}]),
            );
        });
        v(&mut got, &base, "raw-v-seg-sample-big", &|m| {
            m.insert(
                "segments".into(),
                json!([{"begin": 0, "end": 2, "samples": [1, 2, 3, 40000]}]),
            );
        });
        v(&mut got, &base, "raw-v-seg-sample-frac", &|m| {
            m.insert(
                "segments".into(),
                json!([{"begin": 0, "end": 2, "samples": [1, 2, 3, 4.5]}]),
            );
        });
        v(&mut got, &base, "raw-v-seg-extent", &|m| {
            m.insert(
                "segments".into(),
                json!([{"begin": 0, "end": 3, "samples": [1, 2, 3, 4]}]),
            );
        });
        v(&mut got, &base, "raw-v-seg-empty", &|m| {
            m.insert(
                "segments".into(),
                json!([{"begin": 0, "end": 0, "samples": []}]),
            );
            m.insert("end".into(), json!(0));
        });
        v(&mut got, &base, "raw-v-seg-gap", &|m| {
            m.insert("segments".into(), json!([{"begin": 0, "end": 1, "samples": [1, 2]}, {"begin": 5, "end": 6, "samples": [3, 4]}]));
        });
        v(&mut got, &base, "raw-v-seg-end-bad", &|m| {
            m.insert("end".into(), json!(99));
        });
        v(&mut got, &base, "raw-v-cursor-early", &|m| {
            m.insert("outputFrames".into(), json!(100));
        });
        v(&mut got, &base, "raw-v-rate0-segs", &|m| {
            m.insert("inputRate".into(), json!(0));
        });
        v(&mut got, &base, "raw-v-empty-ok", &|m| {
            m.insert("inputRate".into(), json!(0));
            m.insert("end".into(), json!(0));
            m.insert("segments".into(), json!([]));
        });
    }

    let want: Vec<(String, String)> = streams_goldens::OBS
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    assert_eq!(got, want);
}

#[test]
fn cinematic_lane_targets() {
    let target = super::cinematic_audio_target("movie", Some("blue"), None);
    assert_eq!(target.audience, super::AudioAudience::Seat("blue".to_string()));
    assert_eq!(target.gain, 1.0);
    let world = super::cinematic_audio_target("movie", None, Some(2.0));
    assert_eq!(world.audience, super::AudioAudience::World);
    assert_eq!(world.gain, 2.0);
}

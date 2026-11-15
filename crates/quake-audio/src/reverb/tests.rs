// SPDX-License-Identifier: GPL-2.0-or-later
//! Goldens test for the stereo reverb + underwater filter.

use crate::reverb::{EfxReverbParams, StereoReverb, UnderwaterFilter};

#[path = "tests/reverb_goldens.rs"]
mod reverb_goldens;

fn js_num(value: f64) -> String {
    if value != 0.0 && (value.abs() < 1e-6 || value.abs() >= 1e21) {
        format!("{value:e}")
    } else {
        format!("{value}")
    }
}

fn list(samples: &[f64]) -> String {
    format!(
        "[{}]",
        samples
            .iter()
            .map(|v| js_num(*v))
            .collect::<Vec<_>>()
            .join(",")
    )
}

#[allow(clippy::field_reassign_with_default)]
fn plain() -> EfxReverbParams {
    EfxReverbParams {
        density: 1.0,
        diffusion: 1.0,
        gain: 1.0,
        gain_hf: 1.0,
        gain_lf: 1.0,
        decay_time: 1.5,
        decay_hf_ratio: 0.5,
        decay_lf_ratio: 1.0,
        decay_hf_limit: false,
        reflections_gain: 0.25,
        reflections_delay: 0.007,
        late_reverb_gain: 1.25,
        late_reverb_delay: 0.011,
        echo_time: 0.25,
        echo_depth: 0.0,
        modulation_time: 0.25,
        modulation_depth: 0.0,
        air_absorption_gain_hf: 0.9943,
        lf_reference: 250.0,
        room_rolloff_factor: 0.0,
        hf_reference: 5000.0,
    }
}

fn hot() -> EfxReverbParams {
    EfxReverbParams {
        decay_time: 0.5,
        decay_hf_ratio: 0.1,
        decay_hf_limit: true,
        late_reverb_delay: 0.03,
        hf_reference: 8000.0,
        late_reverb_gain: 2.0,
        gain: 2.0,
        ..plain()
    }
}

/// Oracle observations from `/tmp/reverb_golden.ts` (Bun; exact doubles).
#[test]
fn reverb_matches_oracle() {
    let mut got: Vec<(String, String)> = Vec::new();

    for rate in [8000u32, 44100, 192000] {
        let mut reverb = StereoReverb::new(rate);
        let mut samples = vec![1.0, -1.0, 0.5, -0.5, 0.25, -0.25, 0.0, 0.0];
        reverb.process(&mut samples, &plain());
        got.push((format!("stereo-{rate}"), list(&samples)));
        got.push((format!("stereo-rate-{rate}"), rate.to_string()));

        let mut tail = [0.0; 64].to_vec();
        tail[0] = 0.5;
        tail[1] = -0.5;
        reverb.process(&mut tail, &plain());
        let mut long = [0.0; 20000].to_vec();
        long[0] = 1.0;
        long[1] = -1.0;
        reverb.process(&mut long, &plain());
        let sum: f64 = long.iter().sum();
        got.push((
            format!("stereo-tail-{rate}"),
            format!(
                "[{},{},{},{}]={}",
                js_num(long[1100]),
                js_num(long[5000]),
                js_num(long[11000]),
                js_num(long[19999]),
                js_num(sum)
            ),
        ));

        reverb.reset();
        let mut clean = vec![1.0, 1.0, 1.0, 1.0];
        reverb.process(&mut clean, &plain());
        got.push((format!("stereo-reset-{rate}"), list(&clean)));
    }
    {
        let mut reverb = StereoReverb::new(48000);
        let mut samples = vec![0.9, -0.9, 0.1, 0.2, -0.3, 0.4];
        reverb.process(&mut samples, &hot());
        got.push(("stereo-hot".to_string(), list(&samples)));
    }
    for (rate, key) in [
        (4000u32, "stereo-bad-rate"),
        (200000, "stereo-bad-rate-high"),
    ] {
        let result = std::panic::catch_unwind(|| StereoReverb::new(rate));
        got.push((
            key.to_string(),
            if result.is_err() {
                "ERR:RangeError: Invalid reverb sample rate".to_string()
            } else {
                "ok".to_string()
            },
        ));
    }
    {
        let mut reverb = StereoReverb::new(44100);
        let params = plain();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            reverb.process(&mut [0.0; 3], &params)
        }));
        got.push((
            "stereo-odd".to_string(),
            if result.is_err() {
                "ERR:RangeError: Reverb requires stereo frames".to_string()
            } else {
                "ok".to_string()
            },
        ));
    }

    {
        let mut filter = UnderwaterFilter {
            sample_rate: 44100,
            ..UnderwaterFilter::default()
        };
        let mut samples = vec![1.0, 0.5, -0.5, 0.25, -0.25, 0.0];
        filter.process(&mut samples, 0.25);
        got.push(("under-default".to_string(), list(&samples)));
        let mut samples2 = vec![1.0, 0.5, -0.5, 0.25];
        filter.process(&mut samples2, 0.5);
        got.push(("under-0.5".to_string(), list(&samples2)));
        filter.reset();
        let mut samples3 = vec![1.0, 0.5];
        filter.process(&mut samples3, 1.0);
        got.push(("under-reset".to_string(), list(&samples3)));
        let mut filter2 = UnderwaterFilter {
            sample_rate: 8000,
            ..UnderwaterFilter::default()
        };
        let mut samples4 = vec![1.0, -1.0, 0.9, -0.9];
        filter2.process(&mut samples4, 0.25);
        got.push(("under-8000".to_string(), list(&samples4)));
    }

    let want: Vec<(String, String)> = reverb_goldens::REVERB_CASES
        .iter()
        .flat_map(|case| {
            case.obs
                .iter()
                .map(|o| (o.key.to_string(), o.value.to_string()))
        })
        .collect();
    assert_eq!(got, want);
}

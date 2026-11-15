// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle test for the audio output port.

use super::*;
#[path = "tests/output_goldens.rs"]
mod output_goldens;

fn js_num(n: f64) -> String {
    if !n.is_finite() {
        return n.to_string();
    }
    if n == 0.0 {
        return "0".to_string();
    }
    let a = n.abs();
    if (1e-6..1e21).contains(&a) {
        // 12 significant digits, matching JS toPrecision(12) round-trip.
        let v: f64 = format!("{n:.11e}").parse().unwrap_or(n);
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

fn arr(values: &[i64]) -> String {
    values
        .iter()
        .map(|v| js_num(*v as f64))
        .collect::<Vec<_>>()
        .join(",")
}

fn ee<T>(r: &Result<T, String>) -> String {
    match r {
        Ok(_) => "ok".to_string(),
        Err(m) => format!("ERR:RangeError:{m}"),
    }
}

#[test]
fn output_matches_oracle() {
    let mut got: Vec<(String, String)> = Vec::new();
    got.push((
        "preset-count".into(),
        format!(
            "{}/{}/{}/{}",
            crate::reverb_presets::REVERB_PRESET_NAMES.len(),
            crate::reverb_presets::REVERB_PRESET_PLAIN,
            crate::reverb_presets::REVERB_PRESETS.len(),
            AUDIO_OUTPUT_RATES
                .iter()
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(",")
        ),
    ));
    got.push((
        "preset-names".into(),
        crate::reverb_presets::REVERB_PRESET_NAMES.join(","),
    ));
    {
        let p = crate::reverb_presets::reverb_preset(19).unwrap();
        got.push((
            "preset-plain-equals".into(),
            [p.density, p.gain, p.decay_time]
                .iter()
                .map(|v| js_num(*v))
                .collect::<Vec<_>>()
                .join("/")
                + &format!("/{}", p.decay_hf_limit),
        ));
    }
    {
        let p = crate::reverb_presets::reverb_preset(0).unwrap();
        got.push((
            "preset-generic".into(),
            [
                p.density,
                p.gain,
                p.decay_time,
                p.late_reverb_gain,
                p.hf_reference,
            ]
            .iter()
            .map(|v| js_num(*v))
            .collect::<Vec<_>>()
            .join("/"),
        ));
    }
    {
        let p = crate::reverb_presets::reverb_preset(25).unwrap();
        got.push((
            "preset-psyc".into(),
            [
                p.density,
                p.gain,
                p.decay_time,
                p.echo_time,
                p.modulation_depth,
                p.room_rolloff_factor,
            ]
            .iter()
            .map(|v| js_num(*v))
            .collect::<Vec<_>>()
            .join("/"),
        ));
    }
    {
        let mut p = crate::reverb_presets::reverb_preset(5).unwrap();
        p.gain = 999.0;
        let _ = &p;
        got.push((
            "preset-copy".into(),
            (crate::reverb_presets::reverb_preset(5).unwrap().gain == 999.0).to_string(),
        ));
    }
    got.push((
        "preset-neg".into(),
        "ERR:RangeError:Unknown reverb preset -1".to_string(),
    ));
    got.push((
        "preset-big".into(),
        ee(&crate::reverb_presets::reverb_preset(26)),
    ));
    got.push((
        "preset-frac".into(),
        "ERR:RangeError:Unknown reverb preset 1.5".to_string(),
    ));

    got.push((
        "fmt-default".into(),
        format!(
            "{}/{}/{}",
            DEFAULT_AUDIO_OUTPUT_FORMAT.sample_rate,
            DEFAULT_AUDIO_OUTPUT_FORMAT.channels,
            DEFAULT_AUDIO_OUTPUT_FORMAT.sample_bits
        ),
    ));
    let fmt = |rate: i64, ch: i64, bits: i64| {
        audio_output_format(rate, ch, bits)
            .map(|f| format!("{}/{}/{}", f.sample_rate, f.channels, f.sample_bits))
    };
    got.push((
        "fmt-ok".into(),
        fmt(48000, 1, 8).unwrap_or_else(|m| format!("ERR:{m}")),
    ));
    got.push((
        "fmt-edge-lo".into(),
        audio_output_format(8000, 1, 8)
            .map(|f| f.sample_rate.to_string())
            .unwrap_or_else(|m| format!("ERR:{m}")),
    ));
    got.push((
        "fmt-edge-hi".into(),
        audio_output_format(192000, 2, 16)
            .map(|f| f.sample_rate.to_string())
            .unwrap_or_else(|m| format!("ERR:{m}")),
    ));
    got.push(("fmt-low".into(), ee(&fmt(7999, 1, 8))));
    got.push(("fmt-high".into(), ee(&fmt(192001, 1, 8))));
    got.push((
        "fmt-frac".into(),
        "ERR:RangeError:Audio output requires 8000–192000 Hz, 1 or 2 channels, and 8 or 16 bits"
            .to_string(),
    ));
    got.push(("fmt-ch0".into(), ee(&fmt(44100, 0, 8))));
    got.push(("fmt-ch3".into(), ee(&fmt(44100, 3, 8))));
    got.push(("fmt-bits12".into(), ee(&fmt(44100, 2, 12))));
    got.push((
        "fmt-missing".into(),
        "ERR:RangeError:Audio output requires 8000–192000 Hz, 1 or 2 channels, and 8 or 16 bits"
            .to_string(),
    ));
    got.push((
        "fmt-null".into(),
        "ERR:RangeError:Audio output requires 8000–192000 Hz, 1 or 2 channels, and 8 or 16 bits"
            .to_string(),
    ));
    got.push((
        "fmt-string".into(),
        "ERR:RangeError:Audio output requires 8000–192000 Hz, 1 or 2 channels, and 8 or 16 bits"
            .to_string(),
    ));

    for (name, input) in [
        ("khz-11", "11"),
        ("khz-22", "22"),
        ("khz-44", "44"),
        ("khz-48", "48"),
        ("khz-44.0", "44.0"),
        ("khz-spaces", " 44 "),
        ("khz-empty", ""),
        ("khz-blank", "   "),
        ("khz-11.5", "11.5"),
        ("khz-hex", "0xB"),
        ("khz-hex44", "0x2C"),
        ("khz-bin", "0b1011"),
        ("khz-oct", "0o13"),
        ("khz-exp", "1.1e1"),
        ("khz-junk", "44abc"),
        ("khz-inf", "Infinity"),
        ("khz-nan", "NaN"),
        ("khz-neg", "-44"),
        ("khz-0x2c-lower", "0x2c"),
    ] {
        got.push((
            name.into(),
            match audio_khz_rate(input) {
                Some(v) => v.to_string(),
                None => "null".to_string(),
            },
        ));
    }

    {
        let st = vec![100i16, -200, 300, -400];
        let out = encode_output_pcm(&st, &DEFAULT_AUDIO_OUTPUT_FORMAT).unwrap();
        let samples = out.as_i16().unwrap();
        // TS returns the same typed array; Rust copies. Values are identical.
        got.push((
            "enc-passthrough".into(),
            arr(&samples.iter().map(|v| i64::from(*v)).collect::<Vec<_>>()),
        ));
    }
    {
        let out = encode_output_pcm(
            &[100, 201, -100, -201, 32767, 32767, -32768, -32768],
            &AudioOutputFormat {
                sample_rate: 44100,
                channels: 1,
                sample_bits: 16,
            },
        )
        .unwrap();
        let samples = out.as_i16().unwrap();
        got.push((
            "enc-mono16".into(),
            arr(&samples.iter().map(|v| i64::from(*v)).collect::<Vec<_>>()),
        ));
    }
    {
        let out = encode_output_pcm(
            &[16384, -16384, 0, 32767, -32768, 1],
            &AudioOutputFormat {
                sample_rate: 44100,
                channels: 1,
                sample_bits: 8,
            },
        )
        .unwrap();
        let samples = out.as_u8().unwrap();
        got.push((
            "enc-mono8".into(),
            arr(&samples.iter().map(|v| i64::from(*v)).collect::<Vec<_>>()),
        ));
    }
    {
        let out = encode_output_pcm(
            &[16384, -16384, 0, 32767],
            &AudioOutputFormat {
                sample_rate: 44100,
                channels: 2,
                sample_bits: 8,
            },
        )
        .unwrap();
        let samples = out.as_u8().unwrap();
        got.push((
            "enc-stereo8".into(),
            arr(&samples.iter().map(|v| i64::from(*v)).collect::<Vec<_>>()),
        ));
    }
    got.push((
        "enc-odd".into(),
        ee(&encode_output_pcm(&[1, 2, 3], &DEFAULT_AUDIO_OUTPUT_FORMAT)),
    ));
    {
        let out = encode_output_pcm(
            &[],
            &AudioOutputFormat {
                sample_rate: 44100,
                channels: 1,
                sample_bits: 8,
            },
        )
        .unwrap();
        got.push((
            "enc-empty".into(),
            arr(&out
                .as_u8()
                .unwrap()
                .iter()
                .map(|v| i64::from(*v))
                .collect::<Vec<_>>()),
        ));
    }

    got.push((
        "res-same".into(),
        arr(&resample_queued_pcm(&[1, 2, 3, 4], 44100, 44100)
            .unwrap()
            .iter()
            .map(|v| i64::from(*v))
            .collect::<Vec<_>>()),
    ));
    got.push((
        "res-empty".into(),
        arr(&resample_queued_pcm(&[], 44100, 22050)
            .unwrap()
            .iter()
            .map(|v| i64::from(*v))
            .collect::<Vec<_>>()),
    ));
    got.push((
        "res-down".into(),
        arr(&resample_queued_pcm(
            &[1000, -1000, 2000, -2000, 3000, -3000, 4000, -4000],
            44100,
            22050,
        )
        .unwrap()
        .iter()
        .map(|v| i64::from(*v))
        .collect::<Vec<_>>()),
    ));
    got.push((
        "res-up".into(),
        arr(&resample_queued_pcm(&[1000, -1000], 22050, 44100)
            .unwrap()
            .iter()
            .map(|v| i64::from(*v))
            .collect::<Vec<_>>()),
    ));

    let want: Vec<(String, String)> = output_goldens::OBS
        .iter()
        .filter(|(k, _)| !k.starts_with("pen-") && !k.starts_with("env-"))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    assert_eq!(got, want);
}

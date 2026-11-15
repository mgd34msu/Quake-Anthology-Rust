// SPDX-License-Identifier: GPL-2.0-or-later
//! Goldens test for the WAV decoders.

use crate::wav::{decode_q3_wav, decode_quake_wav, decode_wav, read_wav_info};

#[path = "tests/wav_goldens.rs"]
mod wav_goldens;

fn build(chunks: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut size = 4u32;
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    let mut body = Vec::new();
    for (id, chunk_body) in chunks {
        body.extend_from_slice(id.as_bytes());
        body.extend_from_slice(&(chunk_body.len() as u32).to_le_bytes());
        body.extend_from_slice(chunk_body);
        if chunk_body.len() % 2 == 1 {
            body.push(0);
        }
        size += 8 + chunk_body.len() as u32 + (chunk_body.len() as u32 % 2);
    }
    out.extend_from_slice(&body);
    out[4..8].copy_from_slice(&size.to_le_bytes());
    out
}

fn fmt_body(channels: u16, bits: u16, sample_rate: u32) -> Vec<u8> {
    let bytes_per_sample = match bits {
        8 => 1,
        16 => 2,
        24 => 3,
        _ => 2,
    };
    let mut body = vec![0u8; 16];
    body[0..2].copy_from_slice(&1u16.to_le_bytes());
    body[2..4].copy_from_slice(&channels.to_le_bytes());
    body[4..8].copy_from_slice(&sample_rate.to_le_bytes());
    body[8..12].copy_from_slice(&(sample_rate * channels as u32 * bytes_per_sample).to_le_bytes());
    body[12..14].copy_from_slice(&(channels * bytes_per_sample as u16).to_le_bytes());
    body[14..16].copy_from_slice(&bits.to_le_bytes());
    body
}

fn pcm16(channels: u16, frames: &[i16]) -> Vec<u8> {
    let mut data = Vec::new();
    for sample in frames {
        data.extend_from_slice(&sample.to_le_bytes());
    }
    build(&[("fmt ", fmt_body(channels, 16, 44100)), ("data", data)])
}

fn err_string(error: &quake_foundation::reader::BinaryError) -> String {
    format!("ERR:BinaryError: {error}")
}

fn samples(samples: &[i16]) -> String {
    format!(
        "[{}]",
        samples
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
            .join(",")
    )
}

/// Oracle observations from `/tmp/wav_golden.ts` (Bun).
#[test]
fn wav_matches_oracle() {
    let mut got: Vec<(String, String)> = Vec::new();

    let pcm = pcm16(1, &[100, -200, 300]);
    match decode_wav(&pcm) {
        Ok(d) => got.push((
            "decode-pcm16".to_string(),
            format!(
                "{{\"rate\":{},\"channels\":{},\"frames\":{},\"loop\":{},\"bps\":{},\"samples\":{}}}",
                d.sample_rate(),
                d.channels(),
                d.frame_count(),
                d.loop_start().map_or("null".to_string(), |v| v.to_string()),
                d.source_bytes_per_sample,
                samples(d.samples()),
            ),
        )),
        Err(e) => got.push(("decode-pcm16".to_string(), err_string(&e))),
    }
    match decode_q3_wav(&pcm, "<buffer>") {
        Ok(d) => got.push((
            "decode-pcm16-q3".to_string(),
            format!(
                "{{\"rate\":{},\"channels\":{},\"frames\":{},\"loop\":{},\"samples\":{}}}",
                d.sample_rate(),
                d.channels(),
                d.frame_count(),
                d.loop_start().map_or("null".to_string(), |v| v.to_string()),
                samples(d.samples()),
            ),
        )),
        Err(e) => got.push(("decode-pcm16-q3".to_string(), err_string(&e))),
    }
    match decode_quake_wav(&pcm, "<buffer>") {
        Ok(d) => got.push((
            "decode-pcm16-quake".to_string(),
            format!(
                "{{\"rate\":{},\"frames\":{},\"loop\":{}}}",
                d.sample_rate(),
                d.frame_count(),
                d.loop_start().map_or("null".to_string(), |v| v.to_string()),
            ),
        )),
        Err(e) => got.push(("decode-pcm16-quake".to_string(), err_string(&e))),
    }
    {
        let stereo = pcm16(2, &[100, -100, 200, -200]);
        match decode_wav(&stereo) {
            Ok(d) => got.push((
                "decode-stereo".to_string(),
                format!(
                    "{{\"channels\":{},\"frames\":{},\"samples\":{}}}",
                    d.channels(),
                    d.frame_count(),
                    samples(d.samples()),
                ),
            )),
            Err(e) => got.push(("decode-stereo".to_string(), err_string(&e))),
        }
    }
    {
        let data = vec![128u8, 255, 0, 129];
        let bytes = build(&[("fmt ", fmt_body(1, 8, 44100)), ("data", data)]);
        match decode_wav(&bytes) {
            Ok(d) => got.push((
                "decode-8bit".to_string(),
                format!(
                    "{{\"frames\":{},\"samples\":{}}}",
                    d.frame_count(),
                    samples(d.samples())
                ),
            )),
            Err(e) => got.push(("decode-8bit".to_string(), err_string(&e))),
        }
    }
    {
        let data = vec![0u8, 0x7f, 0xff, 1, 0x80, 0x7f, 0xff, 0xff, 0xff];
        let bytes = build(&[("fmt ", fmt_body(1, 24, 44100)), ("data", data)]);
        match decode_wav(&bytes) {
            Ok(d) => got.push((
                "decode-24bit".to_string(),
                format!(
                    "{{\"frames\":{},\"samples\":{}}}",
                    d.frame_count(),
                    samples(d.samples())
                ),
            )),
            Err(e) => got.push(("decode-24bit".to_string(), err_string(&e))),
        }
    }
    {
        let mut cue = vec![0u8; 32];
        cue[0..4].copy_from_slice(&1u32.to_le_bytes());
        cue[24..28].copy_from_slice(&42u32.to_le_bytes());
        let data = vec![0u8; 6];
        let bytes = build(&[
            ("fmt ", fmt_body(1, 16, 44100)),
            ("cue ", cue),
            ("data", data),
        ]);
        match decode_wav(&bytes) {
            Ok(d) => got.push((
                "decode-cue".to_string(),
                format!(
                    "{{\"loop\":{},\"frames\":{}}}",
                    d.loop_start().map_or("null".to_string(), |v| v.to_string()),
                    d.frame_count(),
                ),
            )),
            Err(e) => got.push(("decode-cue".to_string(), err_string(&e))),
        }
    }
    {
        let mut smpl = vec![0u8; 64];
        smpl[28..32].copy_from_slice(&1u32.to_le_bytes());
        smpl[40..44].copy_from_slice(&7u32.to_le_bytes());
        smpl[44..48].copy_from_slice(&12u32.to_le_bytes());
        smpl[48..52].copy_from_slice(&100u32.to_le_bytes());
        let data = vec![0u8; 60];
        let bytes = build(&[
            ("fmt ", fmt_body(1, 16, 44100)),
            ("smpl", smpl),
            ("data", data),
        ]);
        match decode_wav(&bytes) {
            Ok(d) => got.push((
                "decode-smpl".to_string(),
                format!(
                    "{{\"loop\":{},\"frames\":{}}}",
                    d.loop_start().map_or("null".to_string(), |v| v.to_string()),
                    d.frame_count(),
                ),
            )),
            Err(e) => got.push(("decode-smpl".to_string(), err_string(&e))),
        }
    }
    {
        match decode_wav(&[0u8; 12]) {
            Ok(d) => got.push(("err-no-riff".to_string(), format!("{:?}", d))),
            Err(e) => got.push(("err-no-riff".to_string(), err_string(&e))),
        }
        match decode_wav(&[82u8, 73]) {
            Ok(d) => got.push(("err-short".to_string(), format!("{:?}", d))),
            Err(e) => got.push(("err-short".to_string(), err_string(&e))),
        }
        let bad_encoding = |encoding: u16,
                            channels: u16,
                            bits: u16,
                            sample_rate: u32,
                            byte_rate: u32,
                            block_align: u16| {
            let mut body = vec![0u8; 16];
            body[0..2].copy_from_slice(&encoding.to_le_bytes());
            body[2..4].copy_from_slice(&channels.to_le_bytes());
            body[4..8].copy_from_slice(&sample_rate.to_le_bytes());
            body[8..12].copy_from_slice(&byte_rate.to_le_bytes());
            body[12..14].copy_from_slice(&block_align.to_le_bytes());
            body[14..16].copy_from_slice(&bits.to_le_bytes());
            build(&[("fmt ", body), ("data", vec![0u8, 0])])
        };
        match decode_wav(&bad_encoding(6, 1, 16, 44100, 88200, 2)) {
            Ok(d) => got.push(("err-encoding".to_string(), format!("{:?}", d))),
            Err(e) => got.push(("err-encoding".to_string(), err_string(&e))),
        }
        match decode_wav(&bad_encoding(1, 3, 16, 44100, 44100 * 6, 6)) {
            Ok(d) => got.push(("err-channels".to_string(), format!("{:?}", d))),
            Err(e) => got.push(("err-channels".to_string(), err_string(&e))),
        }
        match decode_wav(&bad_encoding(1, 1, 32, 44100, 88200, 2)) {
            Ok(d) => got.push(("err-width".to_string(), format!("{:?}", d))),
            Err(e) => got.push(("err-width".to_string(), err_string(&e))),
        }
        match decode_wav(&bad_encoding(1, 1, 16, 44100, 88200, 4)) {
            Ok(d) => got.push(("err-align".to_string(), format!("{:?}", d))),
            Err(e) => got.push(("err-align".to_string(), err_string(&e))),
        }
        match decode_wav(&bad_encoding(1, 1, 16, 44100, 12345, 2)) {
            Ok(d) => got.push(("err-rate".to_string(), format!("{:?}", d))),
            Err(e) => got.push(("err-rate".to_string(), err_string(&e))),
        }
        match decode_wav(&build(&[("data", vec![0u8, 0])])) {
            Ok(d) => got.push(("err-no-fmt".to_string(), format!("{:?}", d))),
            Err(e) => got.push(("err-no-fmt".to_string(), err_string(&e))),
        }
        match decode_wav(&build(&[("fmt ", fmt_body(1, 16, 44100))])) {
            Ok(d) => got.push(("err-no-data".to_string(), format!("{:?}", d))),
            Err(e) => got.push(("err-no-data".to_string(), err_string(&e))),
        }
        let mut cue = vec![0u8; 32];
        cue[0..4].copy_from_slice(&1u32.to_le_bytes());
        cue[24..28].copy_from_slice(&2u32.to_le_bytes());
        let bytes = build(&[
            ("fmt ", fmt_body(1, 16, 44100)),
            ("cue ", cue),
            ("data", vec![0u8; 6]),
        ]);
        match decode_q3_wav(&bytes, "<buffer>") {
            Ok(d) => got.push((
                "decode-q3-no-cue".to_string(),
                format!(
                    "{{\"loop\":{},\"frames\":{}}}",
                    d.loop_start().map_or("null".to_string(), |v| v.to_string()),
                    d.frame_count(),
                ),
            )),
            Err(e) => got.push(("decode-q3-no-cue".to_string(), err_string(&e))),
        }
    }
    {
        let mut logs: Vec<String> = Vec::new();
        let info = read_wav_info(&pcm, pcm.len(), "test", &mut |text| logs.push(text)).unwrap();
        got.push(("info-rate".to_string(), info.sample_rate.to_string()));
        got.push(("info-channels".to_string(), info.channels.to_string()));
        got.push((
            "info-bytes".to_string(),
            info.source_bytes_per_sample.to_string(),
        ));
        got.push(("info-frames".to_string(), info.frame_count.to_string()));
        got.push((
            "info-sample0".to_string(),
            info.sample(0).unwrap().to_string(),
        ));
        got.push((
            "info-sample2".to_string(),
            info.sample(2).unwrap().to_string(),
        ));
        let decoded = info.decode().unwrap();
        let decoded_samples = samples(&decoded.samples);
        got.push((
            "info-decode".to_string(),
            format!(
                "{}:{}:{}",
                decoded.sample_rate,
                decoded.frame_count,
                &decoded_samples[1..decoded_samples.len() - 1]
            ),
        ));
        got.push((
            "info-logs".to_string(),
            format!(
                "[{}]",
                logs.iter()
                    .map(|s| format!("{s:?}"))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        ));
        let mut logs2: Vec<String> = Vec::new();
        match read_wav_info(&[0u8, 0, 0, 0], 4, "test", &mut |text| logs2.push(text)) {
            Ok(missing) => got.push((
                "info-missing".to_string(),
                format!(
                    "{}:{}:[{}]",
                    missing.sample_rate,
                    missing.channels,
                    logs2
                        .iter()
                        .map(|s| format!("{s:?}"))
                        .collect::<Vec<_>>()
                        .join(",")
                ),
            )),
            Err(e) => got.push(("info-missing".to_string(), err_string(&e))),
        }
        let stereo = pcm16(2, &[1, 2, 3, 4]);
        let mut logs3: Vec<String> = Vec::new();
        let stereo_info =
            read_wav_info(&stereo, stereo.len(), "test", &mut |text| logs3.push(text)).unwrap();
        match stereo_info.decode() {
            Ok(_) => got.push(("info-stereo-decode".to_string(), "ok".to_string())),
            Err(e) => got.push((
                "info-stereo-decode".to_string(),
                format!("BinaryError: {e}"),
            )),
        }
    }

    let want: Vec<(String, String)> = wav_goldens::WAV_CASES
        .iter()
        .flat_map(|case| {
            case.obs
                .iter()
                .map(|o| (o.key.to_string(), o.value.to_string()))
        })
        .collect();
    assert_eq!(got, want);
}

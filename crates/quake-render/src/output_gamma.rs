// SPDX-License-Identifier: GPL-2.0-or-later
//! Display output gamma (`render/output-gamma.ts`).
//! Copyright (C) 1996-2005 Id Software, Inc. GPL-2.0-or-later.

/// `outputGammaTable` in `render/output-gamma.ts` (Q3 convention: values
/// above one brighten output). Error kind: RangeError.
pub fn output_gamma_table(gamma: f64) -> Result<Option<Vec<u8>>, String> {
    if !gamma.is_finite() || gamma < 0.5 || gamma > 3.0 {
        return Err("Output gamma must be between 0.5 and 3".to_string());
    }
    if gamma == 1.0 {
        return Ok(None);
    }
    quake_formats::palette::build_gamma_table(quake_formats::palette::GammaProfile::Q3 {
        gamma,
        intensity: 1.0,
        overbright_bits: 0,
        only_gamma: true,
    })
    .map(Some)
    .map_err(|error| format!("{error:?}"))
}

/// Apply an opt-in full-screen sinusoidal underwater pixel warp post-process
/// (safe-area screen warp matching `gl_output_gamma::FRAGMENT_SHADER`) from `src` RGBA8
/// pixels into `dst` RGBA8 pixels.
///
/// - Opt-in: when `strength <= 0.0` (or non-finite), copies `src` into `dst`
///   verbatim so non-underwater rendering remains 100% pixel-identical.
/// - Safe: clamps coordinates to `[0, width - 1] x [0, height - 1]` and
///   remaps UVs inside the safe area so screen edges never tear, go OOB, or
///   produce `NaN`.
pub fn apply_underwater_warp_rgba(
    src: &[u8],
    dst: &mut [u8],
    width: usize,
    height: usize,
    time_seconds: f64,
    strength: f32,
) {
    let byte_len = width.saturating_mul(height).saturating_mul(4);
    if width == 0 || height == 0 || src.len() < byte_len || dst.len() < byte_len {
        return;
    }
    if !strength.is_finite() || strength <= 0.0 {
        dst[..byte_len].copy_from_slice(&src[..byte_len]);
        return;
    }
    let w_f = width as f32;
    let h_f = height as f32;
    let aspect = w_f / h_f;
    let clamped_strength = strength.clamp(0.0, 8.0);
    let warp_x = (clamped_strength / 256.0).min(0.2);
    let warp_y = (warp_x * aspect).min(0.2);
    let t = if time_seconds.is_finite() {
        time_seconds as f32
    } else {
        0.0
    };
    let freq = std::f32::consts::PI * 8.0;
    let inv_w = 1.0 / w_f;
    let inv_h = 1.0 / h_f;
    let max_x = (width - 1) as f32;
    let max_y = (height - 1) as f32;
    let span_x = 1.0 - 2.0 * warp_x;
    let span_y = 1.0 - 2.0 * warp_y;
    let inv_aspect = 1.0 / aspect;

    // Precompute per-row and per-column sinusoids so the inner loop does zero trig.
    let mut sin_row = vec![0.0f32; height];
    for (y, slot) in sin_row.iter_mut().enumerate() {
        let v = (y as f32 + 0.5) * inv_h;
        let sv = warp_y + v * span_y;
        *slot = warp_x * (sv * inv_aspect * freq + t).sin();
    }
    let mut sin_col = vec![0.0f32; width];
    let mut su_col = vec![0.0f32; width];
    for x in 0..width {
        let u = (x as f32 + 0.5) * inv_w;
        let su = warp_x + u * span_x;
        su_col[x] = su;
        sin_col[x] = warp_y * (su * freq + t).sin();
    }

    for (y, &dx_row) in sin_row.iter().enumerate() {
        let v = (y as f32 + 0.5) * inv_h;
        let sv = warp_y + v * span_y;
        let dst_row = y * width * 4;
        for x in 0..width {
            let wu = (su_col[x] + dx_row).clamp(0.0, 1.0);
            let wv = (sv + sin_col[x]).clamp(0.0, 1.0);
            let fx = (wu * max_x).clamp(0.0, max_x);
            let fy = (wv * max_y).clamp(0.0, max_y);
            let x0 = fx.floor() as usize;
            let y0 = fy.floor() as usize;
            let x1 = (x0 + 1).min(width - 1);
            let y1 = (y0 + 1).min(height - 1);
            let tx = fx - x0 as f32;
            let ty = fy - y0 as f32;
            let o00 = (y0 * width + x0) * 4;
            let o10 = (y0 * width + x1) * 4;
            let o01 = (y1 * width + x0) * 4;
            let o11 = (y1 * width + x1) * 4;
            let out = dst_row + x * 4;
            let w00 = (1.0 - tx) * (1.0 - ty);
            let w10 = tx * (1.0 - ty);
            let w01 = (1.0 - tx) * ty;
            let w11 = tx * ty;
            for c in 0..4 {
                let val = src[o00 + c] as f32 * w00
                    + src[o10 + c] as f32 * w10
                    + src[o01 + c] as f32 * w01
                    + src[o11 + c] as f32 * w11;
                dst[out + c] = val.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

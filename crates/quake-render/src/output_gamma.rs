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

#[cfg(test)]
mod tests;

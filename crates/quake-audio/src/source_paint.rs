// SPDX-License-Identifier: GPL-2.0-or-later
//! Paint buffer write-out. Port of `src/audio/source-paint.ts`.

fn value(paint: &[f64], index: usize) -> f64 {
    paint[index]
}

fn clipped(value: i64) -> i16 {
    (value >> 8).clamp(-32768, 32767) as i16
}

/// `S_WriteLinearBlastStereo16, with the source interleaved integer paint buffer.`
pub fn write_linear_blast_stereo16_f64(paint: &[f64], output: &mut [i16], count: usize) {
    assert!(count.is_multiple_of(2));
    for index in (0..count).step_by(2) {
        assert!(index + 1 < output.len());
        output[index] = (value(paint, index) / 256.0)
            .floor()
            .clamp(-32768.0, 32767.0) as i16;
        output[index + 1] = (value(paint, index + 1) / 256.0)
            .floor()
            .clamp(-32768.0, 32767.0) as i16;
    }
}

/// Integer paint buffer form (used by the raw PCM path).
pub fn write_linear_blast_stereo16_i32(paint: &[i32], output: &mut [i16], count: usize) {
    assert!(count.is_multiple_of(2));
    for index in (0..count).step_by(2) {
        assert!(index + 1 < output.len());
        output[index] = clipped(paint[index] as i64);
        output[index + 1] = clipped(paint[index + 1] as i64);
    }
}

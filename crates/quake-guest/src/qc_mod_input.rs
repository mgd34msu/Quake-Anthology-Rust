// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC mod input scaling.
//! Port of the scaling kernels in
//! `src/compat/qc/mod-input.ts` (`QcModInput.open`/`output`):
//! scaled input writes, nonzero-gated updates, and output
//! un-scaling.

/// Input update mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputUpdate {
    Always,
    Nonzero,
}

/// Prepared field write.
#[derive(Clone, Debug, PartialEq)]
pub enum FieldWrite {
    Skipped,
    Value(f64),
}

/// `extend input`
/// value preparation: `always` or nonzero values write.
pub fn prepare_field_write(value: f64, update: InputUpdate, scale: Option<f64>) -> FieldWrite {
    if update == InputUpdate::Always || value != 0.0 {
        let scalar = value * scale.unwrap_or(1.0);
        if !scalar.is_finite() || !((scalar as f32) as f64).is_finite() {
            return FieldWrite::Skipped;
        }
        FieldWrite::Value(scalar as f32 as f64)
    } else {
        FieldWrite::Skipped
    }
}

/// Output un-scaling: `after / scale`.
pub fn output_value(after: f64, scale: Option<f64>) -> f64 {
    after / scale.unwrap_or(1.0)
}

/// Whether an output changed.
pub fn output_changed(before: f64, after: f64) -> bool {
    before != after
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaling() {
        assert_eq!(
            prepare_field_write(2.0, InputUpdate::Always, Some(3.0)),
            FieldWrite::Value(6.0)
        );
        assert_eq!(
            prepare_field_write(0.0, InputUpdate::Nonzero, None),
            FieldWrite::Skipped
        );
        assert_eq!(
            prepare_field_write(1.0, InputUpdate::Nonzero, None),
            FieldWrite::Value(1.0)
        );
        assert_eq!(output_value(6.0, Some(3.0)), 2.0);
        assert!(output_changed(1.0, 2.0));
        assert!(!output_changed(1.0, 1.0));
    }
}

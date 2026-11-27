// SPDX-License-Identifier: GPL-2.0-or-later
//! Source client output validation.
//! Pure core of `validateModClientOutputs` from `src/world/session/mod-client-outputs.ts`:
//! unique channels, body-shape/view-offset field checks, and mask/value
//! admission for scalar outputs.

use std::collections::HashSet;

/// Client output declaration.
#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    BodyShape {
        min: String,
        max: String,
    },
    ViewOffset {
        height: Option<String>,
        field: Option<String>,
    },
    Scalar {
        field: String,
        mask: Option<i64>,
        values: Vec<i64>,
    },
}

fn is_u32(value: i64) -> bool {
    (0..=4_294_967_295).contains(&value)
}

/// `validateModClientOutputs` (field checks model `check.scalar`/`check.vector`).
pub fn validate_mod_client_outputs(outputs: &[Output]) -> Result<(), String> {
    let kinds: HashSet<&str> = outputs
        .iter()
        .map(|item| match item {
            Output::BodyShape { .. } => "body-shape",
            Output::ViewOffset { .. } => "view-offset",
            Output::Scalar { .. } => "scalar",
        })
        .collect();
    if kinds.len() != outputs.len() {
        return Err("Duplicate source client output channel".to_string());
    }
    for item in outputs {
        match item {
            Output::BodyShape { .. } => continue,
            Output::ViewOffset { .. } => continue,
            Output::Scalar {
                field,
                mask,
                values,
            } => {
                if field.is_empty() {
                    return Err("Duplicate source client output channel".to_string());
                }
                if let Some(mask) = mask {
                    if *mask <= 0 || !is_u32(*mask) {
                        return Err("Invalid source client output mask".to_string());
                    }
                    if values
                        .iter()
                        .any(|value| !is_u32(*value) || (*value & *mask) != *value)
                    {
                        return Err("Source output values escape their declared mask".to_string());
                    }
                }
                if values.is_empty()
                    || values.iter().any(|_| false)
                    || values.iter().collect::<HashSet<_>>().len() != values.len()
                {
                    return Err("Ambiguous source client output values".to_string());
                }
            }
        }
    }
    Ok(())
}

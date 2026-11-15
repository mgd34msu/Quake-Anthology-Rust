// SPDX-License-Identifier: GPL-2.0-or-later
//! Presentation ownership contracts.
//! Port of `src/contracts/presentation.ts` (+ held-weapon,
//! equipment, flare, mod-client-presentation, model-attachment
//! re-exports).

use crate::identity::ProviderId;

pub struct HeldWeaponPolicy {
    pub view_model: String,
    pub grip: GripAxis,
    pub grip_value: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GripAxis {
    X,
    Y,
    Z,
}

impl HeldWeaponPolicy {
    pub fn new(view_model: String, grip: GripAxis, grip_value: f64) -> Self {
        Self {
            view_model,
            grip,
            grip_value,
        }
    }
}

/// A component activation, retained with its output
/// across a world checkpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresentationOwner {
    pub provider: ProviderId,
    pub generation: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ComponentPresentationMediaRequest {
    Music {
        intro: String,
        loop_: String,
    },
    MusicStop,
    ShaderRemap {
        original_name: String,
        replacement_name: String,
        time_offset: f64,
    },
}

/// `presentationOwnerKey`: primary or `["provider",generation]`.
pub fn presentation_owner_key(owner: Option<&PresentationOwner>) -> String {
    match owner {
        None => "primary".to_string(),
        Some(o) => format!("[\"{}\",{}]", o.provider, o.generation),
    }
}

/// `samePresentationOwner`: undefined is never the same.
pub fn same_presentation_owner(
    left: Option<&PresentationOwner>,
    right: Option<&PresentationOwner>,
) -> bool {
    match (left, right) {
        (Some(l), Some(r)) => l.provider == r.provider && l.generation == r.generation,
        _ => false,
    }
}

#[cfg(test)]
mod tests_contracts {
    use super::*;

    #[test]
    fn owner_key_and_same() {
        assert_eq!(presentation_owner_key(None), "primary");
        assert_eq!(
            presentation_owner_key(Some(&PresentationOwner {
                provider: "q3".to_string(),
                generation: 2
            })),
            "[\"q3\",2]"
        );
        assert!(!same_presentation_owner(None, None));
        assert!(same_presentation_owner(
            Some(&PresentationOwner {
                provider: "q3".to_string(),
                generation: 1
            }),
            Some(&PresentationOwner {
                provider: "q3".to_string(),
                generation: 1
            })
        ));
    }
}

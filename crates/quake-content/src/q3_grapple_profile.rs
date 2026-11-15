// SPDX-License-Identifier: GPL-2.0-or-later
//! Threewave grapple profile.
//! Port of `src/content/q3/equipment/threewave-grapple-profile.ts`:
//! the Threewave 1.7 qagame digest and private grapple layout.

/// `THREEWAVE_GRAPPLE_DIGEST` in
/// `src/content/q3/equipment/threewave-grapple-profile.ts`.
pub const THREEWAVE_GRAPPLE_DIGEST: &str =
    "sha256:9751bad99a2d138f96a9b0436d2ea2d965b86214175dc33e4cea95e059419337";

/// Grapple field offsets (`inuse..freeAfterEvent` in
/// `threewaveGrappleProfile`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GrappleFields {
    pub inuse: i32,
    pub client: i32,
    pub parent: i32,
    pub target: i32,
    pub mover: Option<i32>,
    pub health: i32,
    pub takedamage: i32,
    pub hook: i32,
    pub event_time: i32,
    pub free_after_event: i32,
}

/// Grapple globals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GrappleGlobals {
    pub time: i32,
    pub frame: i32,
    pub movement: i32,
    pub forward: i32,
    pub ground_plane: i32,
}

/// `threewaveGrappleProfile`: gated on the Threewave 1.7 digest.
pub fn threewave_grapple_profile(digest: &str) -> Option<(GrappleFields, GrappleGlobals)> {
    if digest != THREEWAVE_GRAPPLE_DIGEST {
        return None;
    }
    Some((
        GrappleFields {
            inuse: 520,
            client: 516,
            parent: 600,
            target: 768,
            mover: None,
            health: 732,
            takedamage: 736,
            hook: 816,
            event_time: 552,
            free_after_event: 556,
        },
        GrappleGlobals {
            time: 1077712,
            frame: 1077708,
            movement: 1091860,
            forward: 1091720,
            ground_plane: 1091768,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grapple_profile() {
        assert_eq!(THREEWAVE_GRAPPLE_DIGEST.len(), 71);
        assert!(threewave_grapple_profile("other").is_none());
        let (fields, globals) = threewave_grapple_profile(THREEWAVE_GRAPPLE_DIGEST).unwrap();
        assert_eq!(fields.client, 516);
        assert_eq!(fields.mover, None);
        assert_eq!(globals.movement, 1091860);
        assert_eq!(globals.ground_plane, 1091768);
    }
}

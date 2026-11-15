// SPDX-License-Identifier: GPL-2.0-or-later
//! LRCTF grapple profile.
//! Port of `src/content/q3/equipment/lrctf-grapple-profile.ts`:
//! the LRCTF 1.2 digest and private grapple layout.

/// `LRCTF_GRAPPLE_DIGEST` in
/// `src/content/q3/equipment/lrctf-grapple-profile.ts`.
pub const LRCTF_GRAPPLE_DIGEST: &str =
    "sha256:b9e396cf5ed2b913548cd92e2b0886ad5992653c8903fa3f9ed0b1f4167ca43e";

/// LRCTF grapple field offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LrctfGrappleFields {
    pub inuse: i32,
    pub client: i32,
    pub parent: i32,
    pub target: i32,
    pub mover: i32,
    pub health: i32,
    pub takedamage: i32,
    pub event_time: i32,
    pub free_after_event: i32,
    pub hook: i32,
}

/// LRCTF grapple globals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LrctfGrappleGlobals {
    pub time: i32,
    pub frame: i32,
    pub movement: i32,
    pub forward: i32,
    pub ground_plane: i32,
}

/// `lrctfGrappleProfile`: gated on the LRCTF 1.2 digest.
pub fn lrctf_grapple_profile(digest: &str) -> Option<(LrctfGrappleFields, LrctfGrappleGlobals)> {
    if digest != LRCTF_GRAPPLE_DIGEST {
        return None;
    }
    Some((
        LrctfGrappleFields {
            inuse: 520,
            client: 516,
            parent: 600,
            target: 784,
            mover: 836,
            health: 748,
            takedamage: 752,
            event_time: 552,
            free_after_event: 556,
            hook: 840,
        },
        LrctfGrappleGlobals {
            time: 998864,
            frame: 998860,
            movement: 1008980,
            forward: 1008836,
            ground_plane: 1008884,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrctf_profile() {
        assert_eq!(LRCTF_GRAPPLE_DIGEST.len(), 71);
        assert!(lrctf_grapple_profile("other").is_none());
        let (fields, globals) = lrctf_grapple_profile(LRCTF_GRAPPLE_DIGEST).unwrap();
        assert_eq!(fields.mover, 836);
        assert_eq!(fields.hook, 840);
        assert_eq!(globals.movement, 1008980);
    }
}

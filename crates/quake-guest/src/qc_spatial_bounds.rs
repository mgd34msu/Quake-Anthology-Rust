// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC spatial link bounds.
//! Port of `src/compat/qc/world-host.ts`
//! (`qcLinkBounds`): `SV_LinkEdict` expands items horizontally
//! and other edicts on all axes.

/// `SV_LinkEdict` item expansion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkBounds {
    pub min: [f64; 3],
    pub max: [f64; 3],
    pub item: bool,
}

/// `qcLinkBounds` in `src/compat/qc/world-host.ts`.
/// Items (flags bit 256) expand 15 horizontally and 0
/// vertically; other edicts expand 1 on all axes.
pub fn qc_link_bounds(flags: f64, mins: [f64; 3], maxs: [f64; 3]) -> LinkBounds {
    let item = (flags.trunc() as i64 & 256) != 0;
    let xy = if item { 15.0 } else { 1.0 };
    let z = if item { 0.0 } else { 1.0 };
    LinkBounds {
        min: [mins[0] - xy, mins[1] - xy, mins[2] - z],
        max: [maxs[0] + xy, maxs[1] + xy, maxs[2] + z],
        item,
    }
}

/// Spatial builtin names.
pub const SPATIAL_BUILTINS: &[&str] = &[
    "setorigin",
    "setsize",
    "setmodel",
    "pointcontents",
    "pointcontents_cmd",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_bounds() {
        let item = qc_link_bounds(256.0, [0.0, 0.0, 0.0], [16.0, 16.0, 32.0]);
        assert!(item.item);
        assert_eq!(item.min, [-15.0, -15.0, 0.0]);
        assert_eq!(item.max, [31.0, 31.0, 32.0]);
        let other = qc_link_bounds(0.0, [0.0, 0.0, 0.0], [16.0, 16.0, 32.0]);
        assert_eq!(other.min, [-1.0, -1.0, -1.0]);
        assert_eq!(other.max, [17.0, 17.0, 33.0]);
        assert!(!other.item);
        assert_eq!(SPATIAL_BUILTINS.len(), 5);
    }
}

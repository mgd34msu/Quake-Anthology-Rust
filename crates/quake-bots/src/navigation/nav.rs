// SPDX-License-Identifier: GPL-2.0-or-later
//! Kex NAV2/NAV3 navigation asset parser (binary).
//! Port of `bots/navigation/nav.ts`.
//!
//! NAV2 layout: the reference port (retail-derived v12-v18).
//! NAV3 layout: q2repro/src/server/nav.c, inc/server/nav.h; the
//! reference port. Copyright (C) 2003-2006 Andrey Nazarov.

use quake_contracts::math::{bounds, vec3, Bounds, Vec3};
use quake_foundation::reader::{BinaryError, BinaryReader};

/// NAV2 (retail) or NAV3 (q2repro) asset generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KexKind {
    Nav2,
    Nav3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KexNode {
    pub flags: u16,
    pub first_link: u16,
    pub link_count: u16,
    pub radius: u16,
    pub origin: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KexLink {
    pub target: u16,
    pub travel_type: u16,
    pub flags: u16,
    pub stored_flags: u16,
    pub traversal: Option<u16>,
}

/// One traversal hint record; `ladder_plane` only exists on NAV3
/// version >= 4.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TraversalHint {
    pub funnel: Vec3,
    pub start: Vec3,
    pub end: Vec3,
    pub ladder_plane: Option<Vec3>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KexEntity {
    pub link: u16,
    /// Model index; only present on NAV3 version >= 2.
    pub model: Option<i32>,
    pub bounds: Bounds,
    /// NAV2 tail words (0, 1, or 2 depending on version).
    pub tail: Vec<i32>,
}

/// Parsed Kex NAV2/NAV3 navigation asset.
#[derive(Clone, Debug, PartialEq)]
pub struct KexNavigationAsset {
    pub kind: KexKind,
    pub source: String,
    pub version: i32,
    pub heuristic: f32,
    pub nodes: Vec<KexNode>,
    pub links: Vec<KexLink>,
    pub traversals: Vec<TraversalHint>,
    pub entities: Vec<KexEntity>,
}

fn vector(r: &mut BinaryReader) -> Result<Vec3, BinaryError> {
    Ok(vec3(r.finite_f32()?, r.finite_f32()?, r.finite_f32()?))
}

fn count(r: &mut BinaryReader, stride: usize) -> Result<usize, BinaryError> {
    let offset = r.offset();
    let value = r.i32()?;
    let length = r.length() as f64;
    if value < 0 || (value as f64) > length / stride as f64 {
        return Err(BinaryError::new(
            r.source(),
            offset,
            "invalid navigation record count",
        ));
    }
    Ok(value as usize)
}

/// Parses a NAV2/NAV3 blob; `source` is echoed into error messages.
pub fn parse_kex_navigation(bytes: &[u8], source: &str) -> Result<KexNavigationAsset, BinaryError> {
    let mut r = BinaryReader::with_source(bytes, source);
    let magic = r.fixed_string(4)?;
    if magic != "NAV2" && magic != "NAV3" {
        return Err(BinaryError::new(source, 0, "expected NAV2 or NAV3"));
    }
    let kind = if magic == "NAV2" {
        KexKind::Nav2
    } else {
        KexKind::Nav3
    };
    let version = r.i32()?;
    let supported = match kind {
        KexKind::Nav2 => (12..=18).contains(&version),
        KexKind::Nav3 => (1..=6).contains(&version),
    };
    if !supported {
        return Err(BinaryError::new(
            source,
            4,
            format!("unsupported {} version {}", magic, version),
        ));
    }
    let node_count = count(&mut r, 20)?;
    let link_count = count(&mut r, 6)?;
    let traversal_count = count(&mut r, 36)?;
    let heuristic = if kind == KexKind::Nav3 || version >= 16 {
        r.finite_f32()?
    } else {
        1.0
    };
    if heuristic <= 0.0 {
        return Err(BinaryError::new(
            source,
            r.offset() - 4,
            "navigation cost multiplier must be positive",
        ));
    }
    let mut headers: Vec<(u16, u16, u16, u16)> = Vec::with_capacity(node_count);
    for _ in 0..node_count {
        let flags = r.u16()?;
        let links = r.u16()?;
        let first_link = r.u16()?;
        let radius = r.u16()?;
        if first_link as usize + links as usize > link_count {
            return Err(BinaryError::new(
                source,
                r.offset() - 8,
                "node link range exceeds table",
            ));
        }
        headers.push((flags, first_link, links, radius));
    }
    let mut nodes = Vec::with_capacity(node_count);
    for (flags, first_link, link_count, radius) in headers {
        nodes.push(KexNode {
            flags,
            first_link,
            link_count,
            radius,
            origin: vector(&mut r)?,
        });
    }
    let mut links = Vec::with_capacity(link_count);
    for _ in 0..link_count {
        let target = r.u16()?;
        let travel_type = r.u8()? as u16;
        let stored_flags = r.u8()? as u16;
        let traversal_raw = r.u16()?;
        if target as usize >= node_count
            || (traversal_raw != 0xffff && traversal_raw as usize >= traversal_count)
        {
            return Err(BinaryError::new(
                source,
                r.offset() - 6,
                "navigation link references missing record",
            ));
        }
        // NAV2 v18 flags have unresolved semantics; retain them
        // without applying NAV3's Disabled bit.
        let flags = if kind == KexKind::Nav3 && version < 3 {
            3
        } else if kind == KexKind::Nav3 && version < 6 {
            stored_flags & !12
        } else {
            stored_flags
        };
        links.push(KexLink {
            target,
            travel_type,
            flags,
            stored_flags,
            traversal: if traversal_raw == 0xffff {
                None
            } else {
                Some(traversal_raw)
            },
        });
    }
    let mut traversals = Vec::with_capacity(traversal_count);
    for _ in 0..traversal_count {
        let funnel = vector(&mut r)?;
        let start = vector(&mut r)?;
        let end = vector(&mut r)?;
        let ladder_plane = if kind == KexKind::Nav3 && version >= 4 {
            Some(vector(&mut r)?)
        } else {
            None
        };
        traversals.push(TraversalHint {
            funnel,
            start,
            end,
            ladder_plane,
        });
    }
    let entity_count = count(&mut r, 26)?;
    let mut entities = Vec::with_capacity(entity_count);
    for _ in 0..entity_count {
        let link = r.u16()?;
        let model = if kind == KexKind::Nav3 {
            if version >= 2 {
                Some(r.i32()?)
            } else {
                Some(0)
            }
        } else {
            None
        };
        let min = vector(&mut r)?;
        let max = vector(&mut r)?;
        let mut tail = Vec::new();
        if kind == KexKind::Nav2 {
            let words = if version <= 12 {
                0
            } else if version <= 14 {
                2
            } else {
                1
            };
            for _ in 0..words {
                tail.push(r.i32()?);
            }
        }
        if link as usize >= link_count {
            return Err(BinaryError::new(
                source,
                r.offset(),
                "entity references missing link",
            ));
        }
        if min.x > max.x || min.y > max.y || min.z > max.z {
            return Err(BinaryError::new(
                source,
                r.offset(),
                "inverted entity bounds",
            ));
        }
        entities.push(KexEntity {
            link,
            model,
            bounds: bounds(min, max),
            tail,
        });
    }
    if r.remaining() != 0 {
        return Err(BinaryError::new(
            source,
            r.offset(),
            "unconsumed navigation bytes",
        ));
    }
    Ok(KexNavigationAsset {
        kind,
        source: source.to_string(),
        version,
        heuristic,
        nodes,
        links,
        traversals,
        entities,
    })
}

#[cfg(test)]
mod tests;

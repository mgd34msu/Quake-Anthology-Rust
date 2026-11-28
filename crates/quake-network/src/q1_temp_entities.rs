// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 temporary entities.
//! Pure core of `readTemporaryEntity` in
//! `src/network/q1/netquake.ts`: beam, point, and
//! explosion-colors records in the NetQuake and QuakeWorld
//! variants.

use crate::coord::MessageReader;
use crate::prfl::read_coord_flags;

/// One temporary entity.
#[derive(Clone, Debug, PartialEq)]
pub enum TemporaryEntity {
    Beam {
        kind: i32,
        entity: i32,
        start: [f64; 3],
        end: [f64; 3],
    },
    Point {
        kind: i32,
        count: i32,
        origin: [f64; 3],
    },
    ExplosionColors {
        kind: i32,
        origin: [f64; 3],
        color_start: i32,
        color_length: i32,
    },
}

fn vector(reader: &mut MessageReader<'_>, protocol_flags: i32) -> [f64; 3] {
    [
        read_coord_flags(reader, protocol_flags),
        read_coord_flags(reader, protocol_flags),
        read_coord_flags(reader, protocol_flags),
    ]
}

/// `readTemporaryEntity` (classic 16-bit coord flags = 0).
pub fn read_temporary_entity(
    reader: &mut MessageReader<'_>,
    quakeworld: bool,
) -> Result<TemporaryEntity, String> {
    read_temporary_entity_flags(reader, quakeworld, 0)
}

/// `readTemporaryEntity` with explicit RMQ/wide `protocol_flags` (`PRFL_*`).
pub fn read_temporary_entity_flags(
    reader: &mut MessageReader<'_>,
    quakeworld: bool,
    protocol_flags: i32,
) -> Result<TemporaryEntity, String> {
    let kind = reader.byte() as i32;
    if kind == 5 || kind == 6 || kind == 9 || (!quakeworld && kind == 13) {
        return Ok(TemporaryEntity::Beam {
            kind,
            entity: reader.short() as u32 as i32 & 65535,
            start: vector(reader, protocol_flags),
            end: vector(reader, protocol_flags),
        });
    }
    if !(0..=13).contains(&kind) {
        return Err(format!("Unknown temporary entity {kind}"));
    }
    let count = if quakeworld && (kind == 2 || kind == 12) {
        reader.byte() as i32
    } else {
        1
    };
    let origin = vector(reader, protocol_flags);
    if !quakeworld && kind == 12 {
        return Ok(TemporaryEntity::ExplosionColors {
            kind,
            origin,
            color_start: reader.byte() as i32,
            color_length: reader.byte() as i32,
        });
    }
    Ok(TemporaryEntity::Point {
        kind,
        count,
        origin,
    })
}

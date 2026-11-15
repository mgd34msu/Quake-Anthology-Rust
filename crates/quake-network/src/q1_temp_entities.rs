// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 temporary entities.
//! Pure core of `readTemporaryEntity` in
//! `src/network/q1/netquake.ts`: beam, point, and
//! explosion-colors records in the NetQuake and QuakeWorld
//! variants.

use crate::coord::MessageReader;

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

fn vector(reader: &mut MessageReader<'_>) -> [f64; 3] {
    [reader.coord() as f64, reader.coord() as f64, reader.coord() as f64]
}

/// `readTemporaryEntity`.
pub fn read_temporary_entity(
    reader: &mut MessageReader<'_>,
    quakeworld: bool,
) -> Result<TemporaryEntity, String> {
    let kind = reader.byte() as i32;
    if kind == 5 || kind == 6 || kind == 9 || (!quakeworld && kind == 13) {
        return Ok(TemporaryEntity::Beam {
            kind,
            entity: reader.short() as u32 as i32 & 65535,
            start: vector(reader),
            end: vector(reader),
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
    let origin = vector(reader);
    if !quakeworld && kind == 12 {
        return Ok(TemporaryEntity::ExplosionColors {
            kind,
            origin,
            color_start: reader.byte() as i32,
            color_length: reader.byte() as i32,
        });
    }
    Ok(TemporaryEntity::Point { kind, count, origin })
}

#[cfg(test)]
mod q1_temp_entities_tests {
    use super::*;

    fn beam_bytes() -> Vec<u8> {
        let mut bytes = vec![5u8];
        bytes.extend_from_slice(&7i16.to_le_bytes());
        for value in [8i16, 16, 24, 32, 40, 48] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn beam() {
        let bytes = beam_bytes();
        let mut reader = MessageReader::new(&bytes);
        match read_temporary_entity(&mut reader, false).unwrap() {
            TemporaryEntity::Beam { kind, entity, start, end } => {
                assert_eq!(kind, 5);
                assert_eq!(entity, 7);
                assert_eq!(start, [1.0, 2.0, 3.0]);
                assert_eq!(end, [4.0, 5.0, 6.0]);
            }
            other => panic!("wrong kind: {other:?}"),
        }
    }

    #[test]
    fn points() {
        // NQ gunshot point.
        let mut bytes = vec![2u8];
        for value in [1i16, 2, 3] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        let mut reader = MessageReader::new(&bytes);
        match read_temporary_entity(&mut reader, false).unwrap() {
            TemporaryEntity::Point { count, .. } => assert_eq!(count, 1),
            other => panic!("wrong kind: {other:?}"),
        }
        // QW gunshot carries a count byte first.
        let mut bytes = vec![2u8, 4u8];
        for value in [1i16, 2, 3] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        let mut reader = MessageReader::new(&bytes);
        match read_temporary_entity(&mut reader, true).unwrap() {
            TemporaryEntity::Point { count, .. } => assert_eq!(count, 4),
            other => panic!("wrong kind: {other:?}"),
        }
        // NQ explosion-colors.
        let mut bytes = vec![12u8];
        for value in [1i16, 2, 3] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&[10, 5]);
        let mut reader = MessageReader::new(&bytes);
        match read_temporary_entity(&mut reader, false).unwrap() {
            TemporaryEntity::ExplosionColors { color_start, color_length, .. } => {
                assert_eq!((color_start, color_length), (10, 5));
            }
            other => panic!("wrong kind: {other:?}"),
        }
        // QW beam type 13 is a point.
        let mut bytes = vec![13u8];
        for value in [1i16, 2, 3] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        let mut reader = MessageReader::new(&bytes);
        assert!(matches!(
            read_temporary_entity(&mut reader, true).unwrap(),
            TemporaryEntity::Point { .. }
        ));
        let mut reader = MessageReader::new(&[99u8]);
        assert!(read_temporary_entity(&mut reader, false).is_err());
    }
}

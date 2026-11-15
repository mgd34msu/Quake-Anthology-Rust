// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld nails decoder.
//! Port of the svc_nails decode arm in
//! `QuakeWorldDecoder.decode` in
//! `src/network/q1/quakeworld.ts` (the bit-unpacking
//! inverse of the phase-1119 writer).

use crate::coord::MessageReader;

/// One nail projectile.
#[derive(Clone, Debug, PartialEq)]
pub struct NailProjectile {
    pub origin: [f64; 3],
    pub pitch: f64,
    pub yaw: f64,
}

/// `decode` svc_nails arm (payload after the opcode byte).
pub fn decode_quake_world_nails(reader: &mut MessageReader<'_>) -> Vec<NailProjectile> {
    let count = reader.byte() as usize;
    let mut projectiles = Vec::new();
    for _ in 0..count {
        let b0 = reader.byte() as i64;
        let b1 = reader.byte() as i64;
        let b2 = reader.byte() as i64;
        let b3 = reader.byte() as i64;
        let b4 = reader.byte() as i64;
        let b5 = reader.byte() as i64;
        projectiles.push(NailProjectile {
            origin: [
                (((b0 | ((b1 & 15) << 8)) << 1) - 4096) as f64,
                ((((b1 >> 4) | (b2 << 4)) << 1) - 4096) as f64,
                (((b3 | ((b4 & 15) << 8)) << 1) - 4096) as f64,
            ],
            pitch: ((360 * (b4 >> 4)) / 16) as f64,
            yaw: ((360 * b5) / 256) as f64,
        });
    }
    projectiles
}

/// `encode` one projectile (inverse of the decode).
pub fn encode_nail(projectile: &NailProjectile) -> [u8; 6] {
    let x = ((projectile.origin[0] + 4096.0) / 2.0).trunc() as i64 & 0xfff;
    let y = ((projectile.origin[1] + 4096.0) / 2.0).trunc() as i64 & 0xfff;
    let z = ((projectile.origin[2] + 4096.0) / 2.0).trunc() as i64 & 0xfff;
    let pitch = ((projectile.pitch * 16.0 / 360.0).trunc() as i64 & 15) as i64;
    let yaw = (projectile.yaw * 256.0 / 360.0).trunc() as i64 & 0xff;
    [
        (x & 0xff) as u8,
        (((x >> 8) & 15) | ((y & 15) << 4)) as u8,
        ((y >> 4) & 0xff) as u8,
        (z & 0xff) as u8,
        (((z >> 8) & 15) | (pitch << 4)) as u8,
        (yaw & 0xff) as u8,
    ]
}

#[cfg(test)]
mod qw_nails_tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let projectiles = vec![
            NailProjectile {
                origin: [100.0, -200.0, 300.0],
                pitch: 45.0,
                yaw: 90.0,
            },
            NailProjectile {
                origin: [0.0, 0.0, 0.0],
                pitch: 22.5,
                yaw: 180.0,
            },
        ];
        let mut bytes = vec![projectiles.len() as u8];
        for projectile in &projectiles {
            bytes.extend_from_slice(&encode_nail(projectile));
        }
        let mut reader = MessageReader::new(&bytes);
        let back = decode_quake_world_nails(&mut reader);
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].origin, [100.0, -200.0, 300.0]);
        assert_eq!((back[0].pitch, back[0].yaw), (45.0, 90.0));
        assert_eq!(back[1].pitch, 22.0);
    }
}

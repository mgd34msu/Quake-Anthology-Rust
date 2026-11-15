// SPDX-License-Identifier: GPL-2.0-or-later
//! MVD emission routing.
//! Port of `encodeMvdEmission` in `network/q2/mvd-encoding.ts`
//! plus the `ANGLE2SHORT` conversion it shares with
//! `network/q2/state.ts`. The delta calls themselves stay with
//! the codec.

/// `mvd_unicast` in `network/q2/codecs/mvd.ts`.
pub const MVD_UNICAST: u8 = 8;
/// `mvd_unicast_r`.
pub const MVD_UNICAST_R: u8 = 9;
/// `mvd_multicast_all`.
pub const MVD_MULTICAST_ALL: u8 = 10;
/// `mvd_multicast_phs`.
pub const MVD_MULTICAST_PHS: u8 = 11;
/// `mvd_multicast_pvs`.
pub const MVD_MULTICAST_PVS: u8 = 12;
/// `mvd_multicast_all_r`.
pub const MVD_MULTICAST_ALL_R: u8 = 13;

/// `ANGLE2SHORT` in `network/q2/state.ts`.
pub fn angle2short(angle: f64) -> i16 {
    ((angle * 65536.0 / 360.0) as i64 & 0xffff) as i16
}

/// `MSG_ValidMvdClientNumber` in `network/q2/codecs/mvd.ts`.
pub fn valid_mvd_client_number(number: i64) -> bool {
    (0..256).contains(&number)
}

/// One MVD recipient (`MvdRecipient`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MvdRecipient {
    All,
    Player { number: i64 },
    Pvs { leaf: i64 },
    Phs { leaf: i64 },
}

/// Routed emission opcode (`encodeMvdEmission` in
/// `network/q2/mvd-encoding.ts`).
pub fn mvd_opcode(recipient: &MvdRecipient, reliable: bool) -> i64 {
    match recipient {
        MvdRecipient::Player { .. } => {
            if reliable {
                MVD_UNICAST_R as i64
            } else {
                MVD_UNICAST as i64
            }
        }
        other => {
            let base = if reliable { MVD_MULTICAST_ALL_R } else { MVD_MULTICAST_ALL };
            match other {
                MvdRecipient::All => i64::from(base),
                MvdRecipient::Phs { .. } => i64::from(base) + 1,
                MvdRecipient::Pvs { .. } => i64::from(base) + 2,
                MvdRecipient::Player { .. } => unreachable!(),
            }
        }
    }
}

/// `encodeMvdEmission` routing half in
/// `network/q2/mvd-encoding.ts`: header bytes (opcode + length +
/// recipient) followed by the payload.
pub fn encode_mvd_emission(
    recipient: &MvdRecipient,
    reliable: bool,
    bytes: &[u8],
) -> Result<Vec<u8>, String> {
    if bytes.is_empty() || bytes.len() >= 2048 {
        return Err("MVD routed payload must contain 1..2047 bytes".to_owned());
    }
    let mut result = Vec::with_capacity(bytes.len() + 5);
    let opcode = mvd_opcode(recipient, reliable);
    let high = bytes.len() >> 8;
    // `MSG_WriteMvdCmd` packs the high byte into the opcode byte
    // (`op | extrabits << SVCMD_BITS`), then the length byte.
    result.push(((opcode as u8) | ((high as u8) << 5)) & 0xff);
    result.push(bytes.len() as u8);
    match recipient {
        MvdRecipient::Player { number } => {
            if !valid_mvd_client_number(*number) {
                return Err("Invalid MVD recipient".to_owned());
            }
            result.push(*number as u8);
        }
        MvdRecipient::All => {}
        MvdRecipient::Pvs { leaf } | MvdRecipient::Phs { leaf } => {
            if !(0..65535).contains(leaf) {
                return Err("Invalid MVD leaf".to_owned());
            }
            result.push((*leaf & 0xff) as u8);
            result.push((*leaf >> 8) as u8);
        }
    }
    result.extend_from_slice(bytes);
    Ok(result)
}

/// `PPS_*` changed-bits (`network/q2/codecs/mvd.ts`).
pub const PPS_VIEWOFFSET: u64 = 1;
/// `PPS_VIEWANGLES`.
pub const PPS_VIEWANGLES: u64 = 2;
/// `PPS_KICKANGLES`.
pub const PPS_KICKANGLES: u64 = 4;
/// `PPS_WEAPONINDEX`.
pub const PPS_WEAPONINDEX: u64 = 8;
/// `PPS_WEAPONFRAME`.
pub const PPS_WEAPONFRAME: u64 = 16;
/// `PPS_GUNOFFSET`.
pub const PPS_GUNOFFSET: u64 = 32;
/// `PPS_GUNANGLES`.
pub const PPS_GUNANGLES: u64 = 64;
/// `PPS_BLEND`.
pub const PPS_BLEND: u64 = 128;
/// `PPS_FOV`.
pub const PPS_FOV: u64 = 256;
/// `PPS_RDFLAGS`.
pub const PPS_RDFLAGS: u64 = 512;
/// `PPS_STATS`.
pub const PPS_STATS: u64 = 1024;
/// `PPS_MOREBITS` (player removal marker).
pub const PPS_MOREBITS: u64 = 2048;

/// Blend delta byte (`playerDelta` blend arm in
/// `network/q2/mvd-encoding.ts`): bits 0..4 rebuilt blend,
/// bits 4..8 rebuilt damage blend.
pub fn blend_delta(blend: &[f64; 4], damage_blend: &[f64; 4], previous_blend: &[f64; 4], previous_damage: &[f64; 4]) -> u8 {
    let mut delta = 0u8;
    for i in 0..4 {
        if blend[i] != previous_blend[i] {
            delta |= 1 << i;
        }
        if damage_blend[i] != previous_damage[i] {
            delta |= 16 << i;
        }
    }
    delta
}

/// Scale a float blend component for the byte wire
/// (`Math.trunc(value * 255)`).
pub fn blend_byte(value: f64) -> u8 {
    (value * 255.0).trunc() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routing() {
        assert_eq!(mvd_opcode(&MvdRecipient::All, false), 10);
        assert_eq!(mvd_opcode(&MvdRecipient::Phs { leaf: 0 }, true), 14);
        assert_eq!(mvd_opcode(&MvdRecipient::Pvs { leaf: 0 }, false), 12);
        assert_eq!(mvd_opcode(&MvdRecipient::Player { number: 0 }, true), 9);
    }

    #[test]
    fn emission() {
        let bytes = encode_mvd_emission(&MvdRecipient::All, false, b"hi").unwrap();
        assert_eq!(bytes[0], MVD_MULTICAST_ALL);
        assert_eq!(bytes[1], 2);
        assert_eq!(&bytes[2..], b"hi");
        assert!(encode_mvd_emission(&MvdRecipient::All, false, &[]).is_err());
        assert!(encode_mvd_emission(&MvdRecipient::Player { number: 999 }, false, b"x").is_err());
    }

    #[test]
    fn helpers() {
        assert_eq!(angle2short(-90.0), -16384);
        assert!(valid_mvd_client_number(200));
        assert!(!valid_mvd_client_number(256));
        let delta = blend_delta(&[0.5, 0.0, 0.0, 0.0], &[0.0, 0.0, 0.0, 0.0], &[0.0, 0.0, 0.0, 0.0], &[0.0, 0.0, 0.0, 0.0]);
        assert_eq!(delta, 1);
        assert_eq!(blend_byte(0.5), 127);
    }
}

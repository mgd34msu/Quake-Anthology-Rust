// SPDX-License-Identifier: GPL-2.0-or-later
//! BSP kind detection. Port of `src/formats/bsp-kind.ts`
//! (`classifyBsp`): the container does not determine the stored codec;
//! the header magic plus version select q1/q2/q3.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BspKind {
    Q1,
    Q2,
    Q3,
}

/// `classifyBsp`. Error strings mirror the TS messages.
pub fn classify_bsp(data: &[u8]) -> Result<BspKind, String> {
    if data.len() < 4 {
        return Err("unsupported BSP identifier 0".to_string());
    }
    let magic = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    match magic {
        // Q1: legacy version word 29 and the 2PSB-family magic words.
        29 | 0x32505342 | 0x42535032 | 0x51363420 => Ok(BspKind::Q1),
        // "IBSP" / "QBSP": version selects q2 (38) or q3 (44/46 on IBSP).
        0x50534249 | 0x50534251 => {
            if data.len() < 8 {
                return Err("unsupported BSP version 0".to_string());
            }
            let version = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
            if version == 38 {
                Ok(BspKind::Q2)
            } else if magic == 0x50534249 && (version == 44 || version == 46) {
                Ok(BspKind::Q3)
            } else {
                Err(format!("unsupported BSP version {version}"))
            }
        }
        _ => Err(format!("unsupported BSP identifier {magic}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(magic: u32, version: u32) -> Vec<u8> {
        let mut data = vec![0u8; 8];
        data[0..4].copy_from_slice(&magic.to_le_bytes());
        data[4..8].copy_from_slice(&version.to_le_bytes());
        data
    }

    #[test]
    fn detects_each_kind() {
        assert_eq!(classify_bsp(&header(29, 0)), Ok(BspKind::Q1));
        assert_eq!(classify_bsp(&header(0x32505342, 0)), Ok(BspKind::Q1));
        assert_eq!(classify_bsp(&header(0x42535032, 0)), Ok(BspKind::Q1));
        assert_eq!(classify_bsp(&header(0x51363420, 0)), Ok(BspKind::Q1));
        assert_eq!(classify_bsp(&header(0x50534249, 38)), Ok(BspKind::Q2));
        assert_eq!(classify_bsp(&header(0x50534251, 38)), Ok(BspKind::Q2));
        assert_eq!(classify_bsp(&header(0x50534249, 44)), Ok(BspKind::Q3));
        assert_eq!(classify_bsp(&header(0x50534249, 46)), Ok(BspKind::Q3));
    }

    #[test]
    fn rejects_unsupported() {
        assert!(classify_bsp(&header(0x50534249, 39)).is_err());
        // QBSP only admits version 38 as q2; 44 is unsupported there.
        assert!(classify_bsp(&header(0x50534251, 44)).is_err());
        assert!(classify_bsp(&header(1234, 0)).is_err());
        assert!(classify_bsp(&[]).is_err());
    }
}

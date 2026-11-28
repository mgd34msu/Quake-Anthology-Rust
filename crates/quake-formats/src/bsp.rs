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

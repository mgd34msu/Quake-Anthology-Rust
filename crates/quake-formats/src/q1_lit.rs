// SPDX-License-Identifier: GPL-2.0-or-later
//! Quake `.lit` lightmap sidecars. Port of the `readQ1Lit` reader in
//! `src/formats/q1-map/index.ts`.

/// `readQ1Lit`: validates the `QLIT` header and returns the RGB samples.
pub fn read_q1_lit(data: &[u8], sample_count: Option<usize>) -> Result<Vec<u8>, String> {
    if data.len() < 8 || &data[0..4] != b"QLIT" {
        return Err("Quake .lit: bad magic at offset 0".to_string());
    }
    let version = u32::from_le_bytes(data[4..8].try_into().unwrap());
    if version != 1 {
        return Err(format!("Quake .lit: unsupported version {} at offset 4", version));
    }
    let samples = &data[8..];
    if samples.len() % 3 != 0
        || (sample_count.is_some() && samples.len() != sample_count.unwrap() * 3)
    {
        return Err("Quake .lit: RGB sample count differs from BSP lighting at offset 8".to_string());
    }
    Ok(samples.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(samples: &[u8]) -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(b"QLIT");
        data.extend_from_slice(&1u32.to_le_bytes());
        data.extend_from_slice(samples);
        data
    }

    #[test]
    fn roundtrip() {
        let samples = [1u8, 2, 3, 4, 5, 6];
        assert_eq!(read_q1_lit(&lit(&samples), None).unwrap(), samples);
        assert_eq!(read_q1_lit(&lit(&samples), Some(2)).unwrap(), samples);
    }

    #[test]
    fn rejects() {
        assert!(read_q1_lit(b"NOPE123456", None).is_err());
        let mut bad = lit(&[1, 2, 3]);
        bad[4] = 2;
        assert!(read_q1_lit(&bad, None).is_err());
        assert!(read_q1_lit(&lit(&[1, 2]), None).is_err());
        assert!(read_q1_lit(&lit(&[1, 2, 3]), Some(2)).is_err());
    }
}

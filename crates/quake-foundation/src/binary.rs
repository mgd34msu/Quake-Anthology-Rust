// SPDX-License-Identifier: GPL-2.0-or-later
//! Little-endian float/integer helpers over byte slices.

pub fn float32_bits(value: f32) -> u32 {
    value.to_bits()
}

pub fn float32_from_bits(bits: u32) -> f32 {
    f32::from_bits(bits)
}

pub fn float64_bits(value: f64) -> u64 {
    value.to_bits()
}

pub fn float64_from_bits(bits: u64) -> f64 {
    f64::from_bits(bits)
}

pub fn load_u16_le(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

pub fn load_u32_le(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

pub fn load_i32_le(bytes: &[u8], offset: usize) -> i32 {
    load_u32_le(bytes, offset) as i32
}

pub fn load_f32_le(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

pub fn load_f64_le(bytes: &[u8], offset: usize) -> f64 {
    f64::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
        bytes[offset + 4],
        bytes[offset + 5],
        bytes[offset + 6],
        bytes[offset + 7],
    ])
}

pub fn store_u16_le(bytes: &mut [u8], offset: usize, value: u16) {
    bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

pub fn store_u32_le(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

pub fn store_f32_le(bytes: &mut [u8], offset: usize, value: f32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

pub fn store_f64_le(bytes: &mut [u8], offset: usize, value: f64) {
    bytes[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn float32_bits_round_trip() {
        // `float32Bits`/`float32FromBits` in `core/binary/index.ts` preserve
        // the exact bit pattern through the store/load pair.
        assert_eq!(float32_from_bits(float32_bits(1.5)), 1.5);
        assert_eq!(float32_bits(f32::INFINITY), 0x7f80_0000);
        assert_eq!(float32_from_bits(0x7f80_0000), f32::INFINITY);
    }

    #[test]
    fn float64_bits_round_trip() {
        // `float64Bits`/`float64FromBits` in `core/binary/index.ts`.
        assert_eq!(float64_from_bits(float64_bits(-0.25)), -0.25);
    }

    #[test]
    fn little_endian_load_store_round_trip() {
        // LE helpers in `core/binary/index.ts` write low bytes first.
        let mut bytes = [0u8; 8];
        store_u16_le(&mut bytes, 0, 0x1234);
        assert_eq!(load_u16_le(&bytes, 0), 0x1234);
        assert_eq!(bytes[0], 0x34);
        assert_eq!(bytes[1], 0x12);
        store_u32_le(&mut bytes, 0, 0xdead_beef);
        assert_eq!(load_u32_le(&bytes, 0), 0xdead_beef);
        assert_eq!(load_i32_le(&bytes, 0), 0xdead_beefu32 as i32);
        store_f32_le(&mut bytes, 0, 2.0);
        assert_eq!(load_f32_le(&bytes, 0), 2.0);
        store_f64_le(&mut bytes, 0, 3.0);
        assert_eq!(load_f64_le(&bytes, 0), 3.0);
    }
}

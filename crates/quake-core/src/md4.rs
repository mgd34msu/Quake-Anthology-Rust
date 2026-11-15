// SPDX-License-Identifier: GPL-2.0-or-later
//! MD4 message digest + block checksum.
//! Port of `src/core/md4.ts` (RSA MD4, as used by id `md4.c`).
//!
//! `block_checksum` folds the digest's four u32 words by XOR.

fn rotate_left(value: u32, shift: u32) -> u32 {
    value.rotate_left(shift)
}

fn f(x: u32, y: u32, z: u32) -> u32 {
    (x & y) | (!x & z)
}

fn g(x: u32, y: u32, z: u32) -> u32 {
    (x & y) | (x & z) | (y & z)
}

fn h(x: u32, y: u32, z: u32) -> u32 {
    x ^ y ^ z
}

type State = [u32; 4];

fn ff(a: u32, b: u32, c: u32, d: u32, x: u32, shift: u32) -> u32 {
    rotate_left(a.wrapping_add(f(b, c, d)).wrapping_add(x), shift)
}

fn gg(a: u32, b: u32, c: u32, d: u32, x: u32, shift: u32) -> u32 {
    rotate_left(
        a.wrapping_add(g(b, c, d))
            .wrapping_add(x)
            .wrapping_add(0x5a82_7999),
        shift,
    )
}

fn hh(a: u32, b: u32, c: u32, d: u32, x: u32, shift: u32) -> u32 {
    rotate_left(
        a.wrapping_add(h(b, c, d))
            .wrapping_add(x)
            .wrapping_add(0x6ed9_eba1),
        shift,
    )
}

fn transform(state: &mut State, block: &[u8], offset: usize) {
    let mut x = [0u32; 16];
    for (i, word) in x.iter_mut().enumerate() {
        let at = offset + i * 4;
        *word = u32::from_le_bytes([block[at], block[at + 1], block[at + 2], block[at + 3]]);
    }
    let (mut a, mut b, mut c, mut d) = (state[0], state[1], state[2], state[3]);
    a = ff(a, b, c, d, x[0], 3);
    d = ff(d, a, b, c, x[1], 7);
    c = ff(c, d, a, b, x[2], 11);
    b = ff(b, c, d, a, x[3], 19);
    a = ff(a, b, c, d, x[4], 3);
    d = ff(d, a, b, c, x[5], 7);
    c = ff(c, d, a, b, x[6], 11);
    b = ff(b, c, d, a, x[7], 19);
    a = ff(a, b, c, d, x[8], 3);
    d = ff(d, a, b, c, x[9], 7);
    c = ff(c, d, a, b, x[10], 11);
    b = ff(b, c, d, a, x[11], 19);
    a = ff(a, b, c, d, x[12], 3);
    d = ff(d, a, b, c, x[13], 7);
    c = ff(c, d, a, b, x[14], 11);
    b = ff(b, c, d, a, x[15], 19);

    a = gg(a, b, c, d, x[0], 3);
    d = gg(d, a, b, c, x[4], 5);
    c = gg(c, d, a, b, x[8], 9);
    b = gg(b, c, d, a, x[12], 13);
    a = gg(a, b, c, d, x[1], 3);
    d = gg(d, a, b, c, x[5], 5);
    c = gg(c, d, a, b, x[9], 9);
    b = gg(b, c, d, a, x[13], 13);
    a = gg(a, b, c, d, x[2], 3);
    d = gg(d, a, b, c, x[6], 5);
    c = gg(c, d, a, b, x[10], 9);
    b = gg(b, c, d, a, x[14], 13);
    a = gg(a, b, c, d, x[3], 3);
    d = gg(d, a, b, c, x[7], 5);
    c = gg(c, d, a, b, x[11], 9);
    b = gg(b, c, d, a, x[15], 13);

    a = hh(a, b, c, d, x[0], 3);
    d = hh(d, a, b, c, x[8], 9);
    c = hh(c, d, a, b, x[4], 11);
    b = hh(b, c, d, a, x[12], 15);
    a = hh(a, b, c, d, x[2], 3);
    d = hh(d, a, b, c, x[10], 9);
    c = hh(c, d, a, b, x[6], 11);
    b = hh(b, c, d, a, x[14], 15);
    a = hh(a, b, c, d, x[1], 3);
    d = hh(d, a, b, c, x[9], 9);
    c = hh(c, d, a, b, x[5], 11);
    b = hh(b, c, d, a, x[13], 15);
    a = hh(a, b, c, d, x[3], 3);
    d = hh(d, a, b, c, x[11], 9);
    c = hh(c, d, a, b, x[7], 11);
    b = hh(b, c, d, a, x[15], 15);

    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
}

pub struct Md4Context {
    state: State,
    count: [u32; 2],
    buffer: [u8; 64],
}

impl Md4Context {
    pub fn new() -> Self {
        Self {
            state: [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476],
            count: [0, 0],
            buffer: [0u8; 64],
        }
    }

    pub fn update(&mut self, data: &[u8]) {
        let mut index = ((self.count[0] >> 3) & 63) as usize;
        let added_bits = (data.len() as u32) << 3;
        self.count[0] = self.count[0].wrapping_add(added_bits);
        self.count[1] = self.count[1]
            .wrapping_add(if self.count[0] < added_bits { 1 } else { 0 })
            .wrapping_add((data.len() as u32) >> 29);
        let part_length = 64 - index;
        let mut offset = 0;
        if data.len() >= part_length {
            self.buffer[index..index + part_length].copy_from_slice(&data[..part_length]);
            let buffered = self.buffer;
            transform(&mut self.state, &buffered, 0);
            offset = part_length;
            while offset + 64 <= data.len() {
                transform(&mut self.state, data, offset);
                offset += 64;
            }
            index = 0;
        }
        self.buffer[index..index + data.len() - offset].copy_from_slice(&data[offset..]);
    }

    pub fn finalize(&mut self) -> [u8; 16] {
        let bits = [self.count[0].to_le_bytes(), self.count[1].to_le_bytes()];
        let index = ((self.count[0] >> 3) & 63) as usize;
        let padding_len = if index < 56 { 56 - index } else { 120 - index };
        let mut padding = [0u8; 64];
        padding[0] = 0x80;
        self.update(&padding[..padding_len]);
        self.update(&bits[0]);
        self.update(&bits[1]);
        let mut digest = [0u8; 16];
        for (i, word) in self.state.iter().enumerate() {
            digest[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
        }
        self.state = [0, 0, 0, 0];
        self.count = [0, 0];
        self.buffer = [0u8; 64];
        digest
    }
}

impl Default for Md4Context {
    fn default() -> Self {
        Self::new()
    }
}

/// MD4 digest (16 bytes).
pub fn md4(data: &[u8]) -> [u8; 16] {
    let mut context = Md4Context::new();
    context.update(data);
    context.finalize()
}

fn fold_digest(digest: &[u8; 16]) -> u32 {
    let mut result = 0u32;
    for i in 0..4 {
        result ^= u32::from_le_bytes([
            digest[i * 4],
            digest[i * 4 + 1],
            digest[i * 4 + 2],
            digest[i * 4 + 3],
        ]);
    }
    result
}

/// `blockChecksum`: XOR-folded MD4 digest.
pub fn block_checksum(data: &[u8]) -> u32 {
    fold_digest(&md4(data))
}

/// `blockChecksumKey`: MD4 of a 4-byte LE key followed by data.
pub fn block_checksum_key(data: &[u8], key: u32) -> u32 {
    let mut context = Md4Context::new();
    context.update(&key.to_le_bytes());
    context.update(data);
    fold_digest(&context.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md4_empty_vector() {
        // MD4 of the empty string.
        let digest = md4(b"");
        let hex = digest
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        assert_eq!(hex, "31d6cfe0d16ae931b73c59d7e0c089c0");
    }

    #[test]
    fn md4_abc_vector() {
        let digest = md4(b"abc");
        let hex = digest
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        assert_eq!(hex, "a448017aaf21d8525fc10ae87aa6729d");
    }

    #[test]
    fn block_checksum_folds() {
        assert_eq!(block_checksum(b"abc"), block_checksum(b"abc"));
        // Keyed form differs from unkeyed.
        assert_ne!(block_checksum(b"abc"), block_checksum_key(b"abc", 1));
        assert_eq!(block_checksum_key(b"abc", 1), block_checksum_key(b"abc", 1));
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Ranking ASCII encoder.
//! Port of `src/network/services/rank-codec.ts`
//! (`rankAsciiEncode`, `rankEncodeGameId`): id Software's
//! `server/sv_rankings.c` ASCII and 64-bit game ID encoder.
//! Copyright (C) 1999-2005 Id Software, Inc. GPL-2.0-or-later.
//! The decoders read client-supplied IDs, which the provider
//! interface never carries as text, and are not ported.

const ASCII_ENCODING: &[u8; 64] =
    b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ[]";

/// `SV_RankAsciiEncode`. Returns text length; also writes the
/// terminating NUL.
pub fn rank_ascii_encode(destination: &mut [u8], source: &[u8]) -> usize {
    let mut length = 0;
    let mut index = 0;
    while index < source.len() {
        let first = source[index] as usize;
        let second = if index + 1 < source.len() {
            source[index + 1] as usize
        } else {
            0
        };
        let third = if index + 2 < source.len() {
            source[index + 2] as usize
        } else {
            0
        };
        let text = [
            first >> 2,
            ((first << 4) | (second >> 4)) & 63,
            ((second << 2) | (third >> 6)) & 63,
            third & 63,
        ];
        let count = if index + 2 < source.len() {
            4
        } else {
            ((source.len() - index) * 4) / 3 + 1
        };
        for value in &text[..count] {
            destination[length] = ASCII_ENCODING[*value];
            length += 1;
        }
        index += 3;
    }
    destination[length] = 0;
    length
}

/// `SV_RankEncodeGameID`. A short destination receives only a
/// leading NUL (and a debug print).
pub fn rank_encode_game_id(game_id: u64, destination: &mut [u8], debug_print: &mut dyn FnMut(&str)) {
    if destination.len() < 12 {
        debug_print("SV_RankEncodeGameID: result buffer too small\n");
        destination[0] = 0;
        return;
    }
    rank_ascii_encode(destination, &game_id.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_three_bytes_to_four() {
        let mut out = [0u8; 16];
        let length = rank_ascii_encode(&mut out, &[0u8, 0, 0]);
        assert_eq!(length, 4);
        assert_eq!(&out[..5], b"0000\0");
    }

    #[test]
    fn encodes_game_id_and_rejects_short_buffer() {
        let mut out = [0xffu8; 16];
        rank_encode_game_id(0x0123_4567_89ab_cdef, &mut out, &mut |_| {});
        assert_ne!(out[0], 0xff);
        let mut short = [0xffu8; 4];
        let mut printed = String::new();
        rank_encode_game_id(1, &mut short, &mut |text| printed.push_str(text));
        assert_eq!(short[0], 0);
        assert!(printed.contains("too small"));
    }
}

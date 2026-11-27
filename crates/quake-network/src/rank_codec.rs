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
pub fn rank_encode_game_id(
    game_id: u64,
    destination: &mut [u8],
    debug_print: &mut dyn FnMut(&str),
) {
    if destination.len() < 12 {
        debug_print("SV_RankEncodeGameID: result buffer too small\n");
        destination[0] = 0;
        return;
    }
    rank_ascii_encode(destination, &game_id.to_le_bytes());
}

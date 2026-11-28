// SPDX-License-Identifier: GPL-2.0-or-later
//! Palette skin flood fill.
//! Port of `src/render/scene/skin.ts` (`floodSkin`).
//!
//! The connected background (color of pixel 0) is replaced by the first
//! black palette index, with 255 reserved as the flood watermark.

pub fn flood_skin(indices: &[u8], width: usize, height: usize, palette: &[u8]) -> Vec<u8> {
    let mut result = indices.to_vec();
    let fill = result.first().copied().unwrap_or(255);
    let mut black = 0u8;
    for index in 0..256 {
        let base = index * 3;
        if palette.get(base) == Some(&0)
            && palette.get(base + 1) == Some(&0)
            && palette.get(base + 2) == Some(&0)
        {
            black = index as u8;
            break;
        }
    }
    if fill == black || fill == 255 {
        return result;
    }
    let mut queue = vec![0usize];
    result[0] = 255;
    let mut head = 0;
    while head < queue.len() {
        let pixel = queue[head];
        head += 1;
        let x = pixel % width;
        let y = pixel / width;
        let mut color = black;
        let neighbors = [
            if x > 0 { Some(pixel - 1) } else { None },
            if x + 1 < width { Some(pixel + 1) } else { None },
            if y > 0 { Some(pixel - width) } else { None },
            if y + 1 < height {
                Some(pixel + width)
            } else {
                None
            },
        ];
        for next in neighbors.iter().flatten() {
            let value = result[*next];
            if value == fill {
                result[*next] = 255;
                queue.push(*next);
            } else if value != 255 {
                color = value;
            }
        }
        result[pixel] = color;
    }
    result
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floods_connected_background() {
        // 4x2 skin: row of color 5, row of color 7. Background (5) floods
        // to black (0); boundary pixels take the far color (7).
        let indices = vec![5, 5, 5, 5, 7, 7, 7, 7];
        let mut palette = vec![0xFFu8; 256 * 3];
        palette[0] = 0;
        palette[1] = 0;
        palette[2] = 0;
        let flooded = flood_skin(&indices, 4, 2, &palette);
        assert_eq!(flooded[0], 7);
        assert_eq!(flooded[4], 7);
    }

    #[test]
    fn passthrough_when_background_is_black_or_255() {
        let indices = vec![255, 1, 2];
        let palette = vec![0u8; 256 * 3];
        assert_eq!(flood_skin(&indices, 3, 1, &palette), indices);
    }
}

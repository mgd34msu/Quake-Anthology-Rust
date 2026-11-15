// SPDX-License-Identifier: GPL-2.0-or-later
//! GIF animation codec (port of `src/formats/images/gif.ts`).
//!
//! The rerelease port composites disposal 2 to transparency. Timing
//! stays with callers.

use crate::tga::image_size_allowed;
use quake_foundation::reader::{BinaryError, BinaryReader};

/// `MAX_ANIMATION_BYTES` in `formats/images/limits.ts`.
pub const MAX_ANIMATION_BYTES: usize = 256 * 1024 * 1024;
/// `MAX_ANIMATION_FRAMES` in `formats/images/limits.ts`.
pub const MAX_ANIMATION_FRAMES: usize = 4096;

/// `GifFrame` in `formats/images/gif.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct GifFrame {
    pub image: GifRgba,
    pub rect: (usize, usize, usize, usize),
    pub indices: Vec<u8>,
    pub palette: Vec<u8>,
    pub transparent_index: Option<u8>,
    pub delay_centiseconds: u16,
    pub disposal: u8,
}

/// RGBA8 level (`ImageLevel` in `contracts/render.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct GifRgba {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// `GifImage` in `formats/images/gif.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct GifImage {
    pub width: usize,
    pub height: usize,
    pub frames: Vec<GifFrame>,
    pub loop_count: Option<u16>,
    pub background_index: u8,
    pub global_palette: Option<Vec<u8>>,
}

fn sub_blocks(reader: &mut BinaryReader) -> Result<Vec<u8>, BinaryError> {
    let mut out = Vec::new();
    let mut count = reader.u8()?;
    while count != 0 {
        out.extend_from_slice(reader.bytes(count as usize)?);
        count = reader.u8()?;
    }
    Ok(out)
}

fn lzw(data: &[u8], minimum: u8, count: usize, source: &str) -> Result<Vec<u8>, BinaryError> {
    if !(2..=8).contains(&minimum) {
        return Err(BinaryError::new(source, 0, "Invalid GIF LZW code size"));
    }
    let clear = 1usize << minimum;
    let end = clear + 1;
    let mut output = vec![0u8; count];
    let mut dictionary: Vec<Vec<u8>> = Vec::new();
    let mut size = minimum as usize + 1;
    let mut next = end + 1;
    let mut bit = 0usize;
    let mut written = 0usize;
    let mut previous: Option<Vec<u8>> = None;
    let mut reset = |dictionary: &mut Vec<Vec<u8>>,
                     size: &mut usize,
                     next: &mut usize,
                     previous: &mut Option<Vec<u8>>| {
        dictionary.clear();
        for index in 0..clear {
            dictionary.push(vec![index as u8]);
        }
        dictionary.push(Vec::new());
        dictionary.push(Vec::new());
        *size = minimum as usize + 1;
        *next = end + 1;
        *previous = None;
    };
    reset(&mut dictionary, &mut size, &mut next, &mut previous);
    while written < count {
        if bit + size > data.len() * 8 {
            return Err(BinaryError::new(source, bit >> 3, "Truncated GIF LZW data"));
        }
        let mut code = 0usize;
        for index in 0..size {
            code |= (((data[bit >> 3] >> (bit & 7)) & 1) as usize) << index;
            bit += 1;
        }
        if code == clear {
            reset(&mut dictionary, &mut size, &mut next, &mut previous);
            continue;
        }
        if code == end {
            break;
        }
        let mut entry = dictionary.get(code).cloned();
        if entry.is_none() && code == next {
            if let Some(previous_entry) = &previous {
                let first = previous_entry.first().copied();
                if let Some(first) = first {
                    entry = Some([previous_entry.as_slice(), &[first]].concat());
                }
            }
        }
        let first = entry.as_ref().and_then(|entry| entry.first().copied());
        if entry.is_none()
            || first.is_none()
            || entry
                .as_ref()
                .is_some_and(|entry| entry.len() > count - written)
        {
            return Err(BinaryError::new(source, bit >> 3, "Invalid GIF LZW code"));
        }
        let entry = entry.unwrap();
        let first = first.unwrap();
        output[written..written + entry.len()].copy_from_slice(&entry);
        written += entry.len();
        if previous.is_some() && next < 4096 {
            let mut extended = previous.as_ref().unwrap().clone();
            extended.push(first);
            if dictionary.len() <= next {
                dictionary.resize_with(next + 1, Vec::new);
            }
            dictionary[next] = extended;
            next += 1;
            if next == (1 << size) && size < 12 {
                size += 1;
            }
        }
        previous = Some(entry);
    }
    if written != count {
        return Err(BinaryError::new(source, bit >> 3, "Incomplete GIF image"));
    }
    Ok(output)
}

/// `decodeGif` in `formats/images/gif.ts`.
pub fn decode_gif(bytes: &[u8], source: &str) -> Result<GifImage, BinaryError> {
    let mut reader = BinaryReader::with_source(bytes, source);
    let signature = reader.fixed_byte_string(6)?;
    if signature != "GIF87a" && signature != "GIF89a" {
        return Err(BinaryError::new(source, 0, "Invalid GIF signature"));
    }
    let width = reader.u16()? as usize;
    let height = reader.u16()? as usize;
    let packed = reader.u8()?;
    let background_index = reader.u8()?;
    reader.skip(1)?;
    if !image_size_allowed(width as i64, height as i64) {
        return Err(BinaryError::new(source, 6, "Invalid GIF dimensions"));
    }
    let global_palette = if (packed & 128) == 0 {
        None
    } else {
        Some(reader.bytes((2 << (packed & 7)) * 3)?.to_vec())
    };
    let mut canvas = vec![0u8; width * height * 4];
    let mut frames: Vec<GifFrame> = Vec::new();
    let mut retained_bytes = 0usize;
    let mut transparent_index: Option<u8> = None;
    let mut delay_centiseconds = 0u16;
    let mut disposal = 0u8;
    let mut loop_count: Option<u16> = None;
    let mut block = reader.u8()?;
    while block != 59 {
        if block == 33 {
            let label = reader.u8()?;
            if label == 249 {
                if reader.u8()? != 4 {
                    return Err(BinaryError::new(
                        source,
                        reader.offset(),
                        "Invalid GIF graphic control extension",
                    ));
                }
                let flags = reader.u8()?;
                delay_centiseconds = reader.u16()?;
                let index = reader.u8()?;
                transparent_index = if (flags & 1) == 0 { None } else { Some(index) };
                disposal = (flags >> 2) & 7;
                if reader.u8()? != 0 {
                    return Err(BinaryError::new(
                        source,
                        reader.offset(),
                        "Invalid GIF extension terminator",
                    ));
                }
            } else if label == 255 {
                let application_length = reader.u8()? as usize;
                let application = reader.fixed_byte_string(application_length)?;
                let payload = sub_blocks(&mut reader)?;
                if (application == "NETSCAPE2.0" || application == "ANIMEXTS1.0")
                    && payload.len() >= 3
                    && payload[0] == 1
                {
                    loop_count = Some(u16::from_le_bytes([payload[1], payload[2]]));
                }
            } else {
                let _ = sub_blocks(&mut reader)?;
            }
        } else {
            if block != 44 {
                return Err(BinaryError::new(
                    source,
                    reader.offset() - 1,
                    format!("Unknown GIF block {block}"),
                ));
            }
            let x = reader.u16()? as usize;
            let y = reader.u16()? as usize;
            let frame_width = reader.u16()? as usize;
            let frame_height = reader.u16()? as usize;
            let flags = reader.u8()?;
            if frame_width == 0
                || frame_height == 0
                || x + frame_width > width
                || y + frame_height > height
            {
                return Err(BinaryError::new(
                    source,
                    reader.offset(),
                    "GIF frame exceeds its logical screen",
                ));
            }
            let palette: Option<Vec<u8>> = if (flags & 128) == 0 {
                global_palette.clone()
            } else {
                Some(reader.bytes((2 << (flags & 7)) * 3)?.to_vec())
            };
            let Some(palette) = palette else {
                return Err(BinaryError::new(
                    source,
                    reader.offset(),
                    "GIF frame has no palette",
                ));
            };
            let minimum = reader.u8()?;
            let decoded = lzw(
                &sub_blocks(&mut reader)?,
                minimum,
                frame_width * frame_height,
                source,
            )?;
            let mut rows: Vec<usize> = Vec::new();
            if (flags & 64) == 0 {
                for row in 0..frame_height {
                    rows.push(row);
                }
            } else {
                for (start, step) in [(0usize, 8usize), (4, 8), (2, 4), (1, 2)] {
                    let mut row = start;
                    while row < frame_height {
                        rows.push(row);
                        row += step;
                    }
                }
            }
            let mut indices = vec![0u8; decoded.len()];
            let previous = if disposal == 3 {
                Some(canvas.clone())
            } else {
                None
            };
            for row in 0..frame_height {
                let destination_y = *rows.get(row).ok_or_else(|| {
                    BinaryError::new(source, reader.offset(), "Incomplete GIF interlace")
                })?;
                for column in 0..frame_width {
                    let index = decoded[row * frame_width + column];
                    if index as usize * 3 + 3 > palette.len() {
                        return Err(BinaryError::new(
                            source,
                            reader.offset(),
                            "GIF palette index out of range",
                        ));
                    }
                    indices[destination_y * frame_width + column] = index;
                    if Some(index) != transparent_index {
                        let at = ((y + destination_y) * width + x + column) * 4;
                        canvas[at] = palette[index as usize * 3];
                        canvas[at + 1] = palette[index as usize * 3 + 1];
                        canvas[at + 2] = palette[index as usize * 3 + 2];
                        canvas[at + 3] = 255;
                    }
                }
            }
            retained_bytes += canvas.len();
            if frames.len() >= MAX_ANIMATION_FRAMES || retained_bytes > MAX_ANIMATION_BYTES {
                return Err(BinaryError::new(
                    source,
                    reader.offset(),
                    "GIF exceeds the frame or decoded size limit",
                ));
            }
            frames.push(GifFrame {
                image: GifRgba {
                    width,
                    height,
                    pixels: canvas.clone(),
                },
                rect: (x, y, frame_width, frame_height),
                indices,
                palette: palette.clone(),
                transparent_index,
                delay_centiseconds,
                disposal,
            });
            if disposal == 2 {
                for row in y..y + frame_height {
                    let start = (row * width + x) * 4;
                    canvas[start..start + frame_width * 4].fill(0);
                }
            } else if let Some(previous) = previous {
                canvas = previous;
            }
            transparent_index = None;
            delay_centiseconds = 0;
            disposal = 0;
        }
        block = reader.u8()?;
    }
    if frames.is_empty() {
        return Err(BinaryError::new(
            source,
            reader.offset(),
            "GIF has no image frames",
        ));
    }
    Ok(GifImage {
        width,
        height,
        frames,
        loop_count,
        background_index,
        global_palette,
    })
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: GPL-2.0-or-later
//! TGA image codecs (port of `src/formats/images/tga.ts` and
//! `src/formats/images/q3-tga.ts`, from the reference port and Q3
//! tr_image.c LoadTGA).

use quake_foundation::reader::{BinaryError, BinaryReader, BinaryWriter};

/// Decoded RGBA bytes a multi-frame image may retain across all its frames.
/// `MAX_ANIMATION_BYTES` in `formats/images/limits.ts`.
pub const MAX_ANIMATION_BYTES: usize = 256 * 1024 * 1024;
/// `MAX_ANIMATION_FRAMES` in `formats/images/limits.ts`.
pub const MAX_ANIMATION_FRAMES: usize = 4096;

/// `imageSizeAllowed` in `formats/images/limits.ts`.
/// Decoded RGBA bytes must stay addressable by a signed 32-bit index.
pub fn image_size_allowed(width: i64, height: i64) -> bool {
    if width <= 0 || height <= 0 {
        return false;
    }
    let width = width as u128;
    let height = height as u128;
    width * height * 4 <= 0x7fff_ffffu128
}

/// `TgaImage` in `formats/images/tga.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct TgaImage {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    pub descriptor: u8,
    pub indexed: Option<IndexedTga>,
}

/// Indexed detail in `formats/images/tga.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct IndexedTga {
    pub indices: Vec<u16>,
    pub first: u16,
    pub palette_rgba: Vec<u8>,
}

/// RGBA image (`ImageData` in `formats/images/q3-tga.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct TgaData {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

struct TgaReader<'a> {
    reader: BinaryReader<'a>,
    indexed: bool,
    gray: bool,
    depth: u8,
    descriptor: u8,
    palette: Vec<[u8; 4]>,
    map_first: u16,
    current_index: u16,
}

impl<'a> TgaReader<'a> {
    fn color(&mut self, bits: u8) -> Result<[u8; 4], BinaryError> {
        if bits == 15 || bits == 16 {
            let word = self.reader.u16()?;
            let r = (word >> 10) & 31;
            let g = (word >> 5) & 31;
            let b = word & 31;
            return Ok([
                ((r << 3) | (r >> 2)) as u8,
                ((g << 3) | (g >> 2)) as u8,
                ((b << 3) | (b >> 2)) as u8,
                if bits == 16 && (self.descriptor & 15) != 0 && (word & 32768) == 0 {
                    0
                } else {
                    255
                },
            ]);
        }
        if bits != 24 && bits != 32 {
            return Err(BinaryError::new(
                self.reader.source(),
                self.reader.offset(),
                format!("Unsupported TGA color depth {bits}"),
            ));
        }
        let b = self.reader.u8()?;
        let g = self.reader.u8()?;
        let r = self.reader.u8()?;
        Ok([r, g, b, if bits == 32 { self.reader.u8()? } else { 255 }])
    }

    fn read(&mut self) -> Result<[u8; 4], BinaryError> {
        if self.indexed {
            let index = if self.depth == 8 {
                self.reader.u8()? as u16
            } else {
                self.reader.u16()?
            };
            let value = self
                .palette
                .get((index as i64 - self.map_first as i64) as usize)
                .copied()
                .ok_or_else(|| {
                    BinaryError::new(
                        self.reader.source(),
                        self.reader.offset(),
                        "TGA palette index out of range",
                    )
                })?;
            self.current_index = index;
            return Ok(value);
        }
        if self.gray {
            let value = self.reader.u8()?;
            return Ok([
                value,
                value,
                value,
                if self.depth == 16 {
                    self.reader.u8()?
                } else {
                    255
                },
            ]);
        }
        self.color(self.depth)
    }
}

/// `decodeTga` in `formats/images/tga.ts`.
pub fn decode_tga(bytes: &[u8], source: &str) -> Result<TgaImage, BinaryError> {
    let mut reader = BinaryReader::with_source(bytes, source);
    let id_length = reader.u8()?;
    let map_type = reader.u8()?;
    let image_type = reader.u8()?;
    let map_first = reader.u16()?;
    let map_length = reader.u16()?;
    let map_depth = reader.u8()?;
    reader.skip(4)?;
    let width = reader.u16()?;
    let height = reader.u16()?;
    let depth = reader.u8()?;
    let descriptor = reader.u8()?;
    let indexed = image_type == 1 || image_type == 9;
    let gray = image_type == 3 || image_type == 11;
    let rle = image_type >= 9;
    let depth_ok = if indexed {
        depth == 8 || depth == 16
    } else if gray {
        depth == 8 || depth == 16
    } else {
        [16, 24, 32].contains(&depth)
    };
    if ![1u8, 2, 3, 9, 10, 11].contains(&image_type)
        || !image_size_allowed(width as i64, height as i64)
        || (descriptor & 192) != 0
        || map_type != if indexed { 1 } else { 0 }
        || !depth_ok
    {
        return Err(BinaryError::new(source, 0, "Unsupported TGA header"));
    }
    reader.skip(id_length as usize)?;
    let mut tga = TgaReader {
        reader,
        indexed,
        gray,
        depth,
        descriptor,
        palette: Vec::new(),
        map_first,
        current_index: 0,
    };
    if indexed {
        for _ in 0..map_length {
            let entry = tga.color(map_depth)?;
            tga.palette.push(entry);
        }
    }
    let width = width as usize;
    let height = height as usize;
    let count = width * height;
    let mut pixels = vec![0u8; count * 4];
    let mut indices: Option<Vec<u16>> = if indexed {
        Some(vec![0u16; count])
    } else {
        None
    };
    let mut pixel = 0usize;
    let mut write = |rgba: [u8; 4], destination: usize, pixels: &mut [u8]| {
        pixels[destination * 4..destination * 4 + 4].copy_from_slice(&rgba);
    };
    while pixel < count {
        let packet = if rle { tga.reader.u8()? } else { 0 };
        let run = if rle { (packet & 127) as usize + 1 } else { 1 };
        if run > count - pixel {
            return Err(BinaryError::new(
                source,
                tga.reader.offset(),
                "TGA packet exceeds pixel count",
            ));
        }
        if (packet & 128) != 0 {
            let rgba = tga.read()?;
            for _ in 0..run {
                let (x, y) = (pixel % width, pixel / width);
                let destination = ((if (descriptor & 32) == 0 {
                    height - 1 - y
                } else {
                    y
                }) * width
                    + if (descriptor & 16) == 0 {
                        x
                    } else {
                        width - 1 - x
                    });
                write(rgba, destination, &mut pixels);
                if let Some(indices) = indices.as_mut() {
                    indices[destination] = tga.current_index;
                }
                pixel += 1;
            }
        } else {
            for _ in 0..run {
                let rgba = tga.read()?;
                let (x, y) = (pixel % width, pixel / width);
                let destination = ((if (descriptor & 32) == 0 {
                    height - 1 - y
                } else {
                    y
                }) * width
                    + if (descriptor & 16) == 0 {
                        x
                    } else {
                        width - 1 - x
                    });
                write(rgba, destination, &mut pixels);
                if let Some(indices) = indices.as_mut() {
                    indices[destination] = tga.current_index;
                }
                pixel += 1;
            }
        }
    }
    let mut palette_rgba = Vec::new();
    for rgba in &tga.palette {
        palette_rgba.extend_from_slice(rgba);
    }
    Ok(TgaImage {
        width,
        height,
        pixels,
        descriptor,
        indexed: indices.map(|indices| IndexedTga {
            indices,
            first: map_first,
            palette_rgba,
        }),
    })
}

/// `encodeTga` in `formats/images/tga.ts`. Error kind: RangeError.
pub fn encode_tga(width: usize, height: usize, pixels: &[u8]) -> Result<Vec<u8>, String> {
    if width == 0
        || width > 65535
        || height == 0
        || height > 65535
        || pixels.len() != width * height * 4
    {
        return Err("Invalid TGA output".to_string());
    }
    let mut writer = BinaryWriter::new(18 + pixels.len());
    writer.u8(0).map_err(|error| error)?;
    writer.u8(0).map_err(|error| error)?;
    writer.u8(2).map_err(|error| error)?;
    writer.bytes(&[0u8; 9]).map_err(|error| error)?;
    writer.u16(width as u16).map_err(|error| error)?;
    writer.u16(height as u16).map_err(|error| error)?;
    writer.u8(32).map_err(|error| error)?;
    writer.u8(40).map_err(|error| error)?;
    let input = BinaryReader::new(pixels);
    let mut cursor = 0usize;
    while cursor + 4 <= input.length() {
        let r = input.data()[cursor];
        let g = input.data()[cursor + 1];
        let b = input.data()[cursor + 2];
        let a = input.data()[cursor + 3];
        writer.u8(b).map_err(|error| error)?;
        writer.u8(g).map_err(|error| error)?;
        writer.u8(r).map_err(|error| error)?;
        writer.u8(a).map_err(|error| error)?;
        cursor += 4;
    }
    Ok(writer.finish().to_vec())
}

fn write_pixel(
    output: &mut [u8],
    source_pixel: usize,
    width: usize,
    height: usize,
    red: u8,
    green: u8,
    blue: u8,
    alpha: u8,
) {
    let source_y = source_pixel / width;
    let source_x = source_pixel - source_y * width;
    let destination = ((height - source_y - 1) * width + source_x) * 4;
    output[destination] = red;
    output[destination + 1] = green;
    output[destination + 2] = blue;
    output[destination + 3] = alpha;
}

fn read_and_write_pixel(
    reader: &mut BinaryReader,
    output: &mut [u8],
    source_pixel: usize,
    width: usize,
    height: usize,
    pixel_depth: u8,
) -> Result<(), BinaryError> {
    if pixel_depth == 8 {
        let intensity = reader.u8()?;
        write_pixel(
            output,
            source_pixel,
            width,
            height,
            intensity,
            intensity,
            intensity,
            255,
        );
        return Ok(());
    }
    let blue = reader.u8()?;
    let green = reader.u8()?;
    let red = reader.u8()?;
    let alpha = if pixel_depth == 32 { reader.u8()? } else { 255 };
    write_pixel(output, source_pixel, width, height, red, green, blue, alpha);
    Ok(())
}

/// `decodeTga` in `formats/images/q3-tga.ts` (Q3 LoadTGA origin quirk).
/// LoadTGA always traverses bottom-up, left-to-right; its origin flip is disabled.
pub fn decode_q3_tga(
    bytes: &[u8],
    source: &str,
    warning: &mut dyn FnMut(String),
) -> Result<TgaData, BinaryError> {
    let mut reader = BinaryReader::with_source(bytes, source);
    if reader.length() < 18 {
        return Err(BinaryError::new(source, 0, "truncated TGA header"));
    }
    let id_length = reader.u8()?;
    let color_map_type = reader.u8()?;
    let image_type = reader.u8()?;
    reader.skip(5)?;
    reader.skip(4)?;
    let width = reader.u16()? as usize;
    let height = reader.u16()? as usize;
    let pixel_depth = reader.u8()?;
    let descriptor = reader.u8()?;
    if image_type != 2 && image_type != 3 && image_type != 10 {
        return Err(BinaryError::new(
            source,
            2,
            format!("unsupported TGA image type {image_type}"),
        ));
    }
    if color_map_type != 0 {
        return Err(BinaryError::new(
            source,
            1,
            "color-mapped TGA images are unsupported",
        ));
    }
    if pixel_depth != 24 && pixel_depth != 32 && !(image_type == 3 && pixel_depth == 8) {
        return Err(BinaryError::new(
            source,
            16,
            format!("unsupported {pixel_depth}-bit depth for TGA image type {image_type}"),
        ));
    }
    if width == 0 || height == 0 {
        return Err(BinaryError::new(
            source,
            12,
            format!("invalid TGA dimensions {width}x{height}"),
        ));
    }
    reader.skip(id_length as usize)?;
    let pixel_count = width * height;
    let output_length = pixel_count * 4;
    let bytes_per_pixel = pixel_depth as usize / 8;
    if image_type == 10 {
        let minimum_bytes = pixel_count.div_ceil(128) * (bytes_per_pixel + 1);
        if reader.remaining() < minimum_bytes {
            return Err(BinaryError::new(
                source,
                reader.offset(),
                "truncated TGA RLE pixel data",
            ));
        }
    } else if reader.remaining() < pixel_count * bytes_per_pixel {
        return Err(BinaryError::new(
            source,
            reader.offset(),
            "truncated TGA pixel data",
        ));
    }
    // LoadTGA computes numPixels*4 in signed int before calling ri.Malloc.
    if output_length > 0x7fff_ffff {
        return Err(BinaryError::new(
            source,
            12,
            format!("decoded TGA size {output_length} overflows the source signed-int allocation"),
        ));
    }
    let mut output = vec![0u8; output_length];
    if image_type != 10 {
        for pixel in 0..pixel_count {
            read_and_write_pixel(&mut reader, &mut output, pixel, width, height, pixel_depth)?;
        }
    } else {
        let mut pixel = 0usize;
        while pixel < pixel_count {
            let packet_header = reader.u8()?;
            let packet_length = (packet_header & 0x7f) as usize + 1;
            // The source leaves both packet loops at the last image pixel. A raw
            // packet's unused tail is not read, even when the packet claims more data.
            let packet_end = (pixel + packet_length).min(pixel_count);
            if (packet_header & 0x80) != 0 {
                let blue = reader.u8()?;
                let green = reader.u8()?;
                let red = reader.u8()?;
                let alpha = if pixel_depth == 32 { reader.u8()? } else { 255 };
                while pixel < packet_end {
                    write_pixel(&mut output, pixel, width, height, red, green, blue, alpha);
                    pixel += 1;
                }
            } else {
                while pixel < packet_end {
                    read_and_write_pixel(
                        &mut reader,
                        &mut output,
                        pixel,
                        width,
                        height,
                        pixel_depth,
                    )?;
                    pixel += 1;
                }
            }
        }
    }
    if (descriptor & 0x20) != 0 {
        warning(format!(
            "WARNING: '{source}' TGA file header declares top-down image, ignoring\n"
        ));
    }
    Ok(TgaData {
        width,
        height,
        pixels: output,
    })
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod limits_tests {
    use super::*;

    #[test]
    fn limits_constants_match_ts() {
        assert_eq!(MAX_ANIMATION_BYTES, 256 * 1024 * 1024);
        assert_eq!(MAX_ANIMATION_FRAMES, 4096);
    }

    #[test]
    fn image_size_allowed_boundaries() {
        assert!(image_size_allowed(1, 1));
        assert!(image_size_allowed(2, 4));
        assert!(!image_size_allowed(0, 4));
        assert!(!image_size_allowed(4, 0));
        assert!(!image_size_allowed(-1, 4));
        assert!(!image_size_allowed(4, -1));
        assert!(!image_size_allowed(0, 0));
        // 16384*16384*4 = 1073741824, under the signed 32-bit byte cap (TS check).
        assert!(image_size_allowed(16384, 16384));
        // Near-cap values that still fit: 23170*23170*4 = 214... fits under cap.
        assert!(image_size_allowed(23170, 23170));
        assert!(image_size_allowed(1024, 1024));
        // Large enough that naive i64 width*height*4 would overflow the cap
        // comparison path (values beyond JS safe-integer range) must not panic.
        assert!(!image_size_allowed(i64::MAX, 1));
        assert!(!image_size_allowed(1, i64::MAX));
        assert!(!image_size_allowed(i64::MAX, i64::MAX));
        assert!(!image_size_allowed(1_000_000, 1_000_000));
    }

    #[test]
    fn q3_tga_top_down_warns_but_decodes() {
        let mut data = vec![0u8; 18 + 3];
        data[2] = 2;
        data[12] = 1;
        data[14] = 1;
        data[16] = 24;
        data[17] = 0x20;
        data[18..21].copy_from_slice(&[10, 20, 30]);
        let mut warnings: Vec<String> = Vec::new();
        let image = decode_q3_tga(&data, "<tga>", &mut |text| warnings.push(text)).unwrap();
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("top-down image"));
        assert_eq!(image.pixels, vec![30, 20, 10, 255]);
    }

    #[test]
    fn q3_tga_rejects_bad_header() {
        assert!(decode_q3_tga(&vec![0u8; 5], "<tga>", &mut |_| {}).is_err());
        let mut data = vec![0u8; 18];
        data[2] = 1;
        assert!(decode_q3_tga(&data, "<tga>", &mut |_| {}).is_err());
        let mut data = vec![0u8; 18];
        data[12] = 1;
        data[14] = 1;
        data[16] = 24;
        data[2] = 2;
        data[1] = 1;
        assert!(decode_q3_tga(&data, "<tga>", &mut |_| {}).is_err());
    }
}

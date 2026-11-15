// SPDX-License-Identifier: GPL-2.0-or-later
//! Theora packet framing + YCbCr conversion (pure core of `src/platform/theora.ts`;
//! the native `libtheoradec` FFI calls stay host-side).
//! All layout constants are LP64 (`linux`/`darwin` x64/arm64 only, per TS).

/// One decoded output plane: bytes, width, height, stride.
#[derive(Clone, Debug, PartialEq)]
pub struct TheoraPlane {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
}

/// th_info metadata used by the constructor validation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TheoraInfo {
    pub frame_width: u32,
    pub frame_height: u32,
    pub width: u32,
    pub height: u32,
    pub crop_x: u32,
    pub crop_y: u32,
    pub numerator: u32,
    pub denominator: u32,
    pub pixel_format: i32,
}

/// Validated constructor metadata + derived frame milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ValidatedTheoraInfo {
    pub width: u32,
    pub height: u32,
    pub crop_x: u32,
    pub crop_y: u32,
    pub pixel_format: i32,
    pub frame_milliseconds: f64,
}

/// The 48-byte native `ogg_packet`: pointer, three C longs, granulepos and
/// packetno, all eight-byte LP64 fields.
pub fn native_packet_bytes(
    data_len: u64,
    data_ptr: u64,
    first: bool,
    last: bool,
    granule: i64,
    index: i64,
) -> [u8; 48] {
    let mut out = [0u8; 48];
    let write = |offset: usize, value: u64, out: &mut [u8; 48]| {
        out[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
    };
    write(0, if data_len == 0 { 0 } else { data_ptr }, &mut out);
    write(8, data_len, &mut out);
    write(16, u64::from(first), &mut out);
    write(24, u64::from(last), &mut out);
    write(32, granule as u64, &mut out);
    write(40, index as u64, &mut out);
    out
}

/// Constructor validation: dimensions, crop, rate, pixel format, frame rate.
pub fn validate_theora_info(info: &TheoraInfo) -> Result<ValidatedTheoraInfo, String> {
    if info.width < 1
        || info.height < 1
        || (info.frame_width as u64) * (info.frame_height as u64) > 0x100_0000
        || info.crop_x + info.width > info.frame_width
        || info.crop_y + info.height > info.frame_height
        || info.numerator == 0
        || info.denominator == 0
        || ![0, 2, 3].contains(&info.pixel_format)
    {
        return Err("Unsupported Theora dimensions, rate or pixel format".to_string());
    }
    let frame_milliseconds = (info.denominator as f64 * 1000.0) / info.numerator as f64;
    if !(1.0..=10000.0).contains(&frame_milliseconds) {
        return Err("Theora frame rate outside supported limits".to_string());
    }
    Ok(ValidatedTheoraInfo {
        width: info.width,
        height: info.height,
        crop_x: info.crop_x,
        crop_y: info.crop_y,
        pixel_format: info.pixel_format,
        frame_milliseconds,
    })
}

fn byte(value: f64) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

/// Per-pixel YCbCr → RGBA conversion over the cropped region.
#[allow(clippy::too_many_arguments)]
pub fn convert_theora_planes(
    y_plane: &TheoraPlane,
    cb: &TheoraPlane,
    cr: &TheoraPlane,
    width: u32,
    height: u32,
    crop_x: u32,
    crop_y: u32,
    pixel_format: i32,
) -> Result<Vec<u8>, String> {
    let shift_x: u32 = if pixel_format == 3 { 0 } else { 1 };
    let shift_y: u32 = if pixel_format == 0 { 1 } else { 0 };
    if crop_x + width > y_plane.width
        || crop_y + height > y_plane.height
        || crop_x.wrapping_add(width).wrapping_sub(1) >> shift_x >= cb.width
        || crop_y.wrapping_add(height).wrapping_sub(1) >> shift_y >= cb.height
        || cb.width != cr.width
        || cb.height != cr.height
    {
        return Err("Theora crop exceeds decoded planes".to_string());
    }
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let source_x = crop_x + x;
            let source_y = crop_y + y;
            let luma = y_plane
                .bytes
                .get((source_y * y_plane.stride + source_x) as usize);
            let blue = cb
                .bytes
                .get(((source_y >> shift_y) * cb.stride + (source_x >> shift_x)) as usize);
            let red = cr
                .bytes
                .get(((source_y >> shift_y) * cr.stride + (source_x >> shift_x)) as usize);
            let (luma, blue, red) = match (luma, blue, red) {
                (Some(a), Some(b), Some(c)) => (a, b, c),
                _ => return Err("Missing Theora color sample".to_string()),
            };
            let yy = 1.1643835616438356 * (f64::from(*luma) - 16.0);
            let u = f64::from(*blue) - 128.0;
            let v = f64::from(*red) - 128.0;
            let offset = ((y * width + x) * 4) as usize;
            rgba[offset] = byte(yy + 1.5960267857142858 * v);
            rgba[offset + 1] = byte(yy - 0.39176229009491365 * u - 0.8129676472377708 * v);
            rgba[offset + 2] = byte(yy + 2.017232142857143 * u);
            rgba[offset + 3] = 255;
        }
    }
    Ok(rgba)
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: GPL-2.0-or-later
//! JPEG encoder (IJG compressor).
//! Port of `encodeJpeg` from `src/formats/images/jpeg-encoder.ts`.
//! The source-destination profile (fixed SaveJPG destination) stays
//! host-bound; the diagnostic-owned profile is fully ported.

use std::collections::HashMap;

use crate::jpeg::JpegImage;

/// `JpegEncodingProfile`.
#[derive(Clone, Debug, PartialEq)]
pub enum JpegEncodingProfile {
    DiagnosticOwned,
    SourceDestination { row_order_bottom_up: bool },
}

const NATURAL_ORDER: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22,
    15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

const LUMINANCE_QUANTIZERS: [u8; 64] = [
    16, 11, 12, 14, 12, 10, 16, 14, 13, 14, 18, 17, 16, 19, 24, 40, 26, 24, 22, 22, 24, 49, 35, 37, 29, 40, 58, 51, 61, 60, 57, 51, 56, 55, 64, 72, 92, 78, 64,
    68, 87, 69, 55, 56, 80, 109, 81, 87, 95, 98, 103, 104, 103, 62, 77, 113, 121, 112, 100, 120, 92, 101, 103, 99,
];

const CHROMINANCE_QUANTIZERS: [u8; 64] = [
    17, 18, 18, 24, 21, 24, 47, 26, 26, 47, 99, 66, 56, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99,
];

struct HuffmanTable {
    counts: [u8; 16],
    values: &'static [u8],
}

const DC_LUMINANCE: HuffmanTable = HuffmanTable {
    counts: [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0],
    values: &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
};

const DC_CHROMINANCE: HuffmanTable = HuffmanTable {
    counts: [0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0],
    values: &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
};

const AC_LUMINANCE: HuffmanTable = HuffmanTable {
    counts: [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 125],
    values: &[
        0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08, 0x23, 0x42,
        0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35,
        0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67,
        0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98,
        0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7,
        0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4,
        0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa,
    ],
};

const AC_CHROMINANCE: HuffmanTable = HuffmanTable {
    counts: [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 119],
    values: &[
        0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71, 0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1,
        0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0, 0x15, 0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26, 0x27, 0x28, 0x29, 0x2a,
        0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66,
        0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96,
        0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5,
        0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf2, 0xf3, 0xf4,
        0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa,
    ],
};

#[derive(Clone, Copy)]
struct HuffmanCode {
    value: u32,
    size: u32,
}

fn derive_codes(table: &HuffmanTable) -> HashMap<u8, HuffmanCode> {
    let mut result = HashMap::new();
    let mut code = 0u32;
    let mut index = 0usize;
    for (length, count) in table.counts.iter().enumerate() {
        for _ in 0..*count {
            result.insert(table.values[index], HuffmanCode { value: code, size: (length + 1) as u32 });
            code += 1;
            index += 1;
        }
        code *= 2;
    }
    result
}

#[derive(Clone)]
struct HuffmanCodes {
    dc: HashMap<u8, HuffmanCode>,
    ac: HashMap<u8, HuffmanCode>,
}

fn luminance_codes() -> HuffmanCodes {
    HuffmanCodes { dc: derive_codes(&DC_LUMINANCE), ac: derive_codes(&AC_LUMINANCE) }
}

fn chrominance_codes() -> HuffmanCodes {
    HuffmanCodes { dc: derive_codes(&DC_CHROMINANCE), ac: derive_codes(&AC_CHROMINANCE) }
}

struct Output {
    bytes: Vec<u8>,
    capacity: Option<usize>,
    pending: u64,
    pending_bits: u32,
}

impl Output {
    fn new() -> Self {
        Self { bytes: Vec::with_capacity(4096), capacity: None, pending: 0, pending_bits: 0 }
    }

    fn byte(&mut self, value: u8) -> Result<(), String> {
        if let Some(capacity) = self.capacity {
            if self.bytes.len() >= capacity {
                return Err("SaveJPG destination capacity exceeded; source buffer exhaustion is unsupported".to_string());
            }
        }
        self.bytes.push(value);
        Ok(())
    }

    fn marker(&mut self, marker: u8, payload: &[u8]) -> Result<(), String> {
        self.byte(0xff)?;
        self.byte(marker)?;
        let length = (payload.len() + 2) as u16;
        self.byte((length >> 8) as u8)?;
        self.byte((length & 0xff) as u8)?;
        for value in payload {
            self.byte(*value)?;
        }
        Ok(())
    }

    fn bits(&mut self, value: u32, size: u32) -> Result<(), String> {
        self.pending = (self.pending << size) | ((value as u64) & ((1u64 << size) - 1));
        self.pending_bits += size;
        while self.pending_bits >= 8 {
            self.pending_bits -= 8;
            let byte = ((self.pending >> self.pending_bits) & 0xff) as u8;
            self.byte(byte)?;
            if byte == 0xff {
                self.byte(0)?;
            }
        }
        self.pending &= (1u64 << self.pending_bits) - 1;
        Ok(())
    }

    fn symbol(&mut self, table: &HashMap<u8, HuffmanCode>, symbol: u8) -> Result<(), String> {
        let code = table
            .get(&symbol)
            .ok_or_else(|| format!("JPEG encoder Huffman symbol {symbol}"))?;
        self.bits(code.value, code.size)
    }

    fn finish(mut self) -> Result<Vec<u8>, String> {
        self.bits(127, 7)?;
        self.byte(0xff)?;
        self.byte(217)?;
        Ok(self.bytes)
    }
}

fn quantizers(base: &[u8; 64], quality: i32) -> Vec<u8> {
    let bounded = quality.clamp(1, 100);
    let scale = if bounded < 50 { 5000 / bounded } else { 200 - bounded * 2 };
    base.iter()
        .map(|value| {
            let scaled = ((*value as i32) * scale + 50) / 100;
            scaled.clamp(1, 255) as u8
        })
        .collect()
}

fn divisors(table: &[u8]) -> Vec<f32> {
    let scales = [1f32, 1.387039845, 1.306562965, 1.175875602, 1.0, 0.785694958, 0.5411961, 0.275899379];
    let mut result = vec![0f32; 64];
    for (zigzag, natural) in NATURAL_ORDER.iter().enumerate() {
        result[*natural] = 1.0
            / ((table[zigzag] as f32) * scales[natural / 8] * scales[natural % 8] * 8.0);
    }
    result
}

fn forward_pass(data: &mut [f32], start: usize, step: usize) {
    let f = |value: f32| value;
    let tmp0 = f(data[start] + data[start + step * 7]);
    let tmp7 = f(data[start] - data[start + step * 7]);
    let tmp1 = f(data[start + step] + data[start + step * 6]);
    let tmp6 = f(data[start + step] - data[start + step * 6]);
    let tmp2 = f(data[start + step * 2] + data[start + step * 5]);
    let tmp5 = f(data[start + step * 2] - data[start + step * 5]);
    let tmp3 = f(data[start + step * 3] + data[start + step * 4]);
    let tmp4 = f(data[start + step * 3] - data[start + step * 4]);
    let even10 = f(tmp0 + tmp3);
    let even13 = f(tmp0 - tmp3);
    let even11 = f(tmp1 + tmp2);
    let even12 = f(tmp1 - tmp2);
    data[start] = even10 + even11;
    data[start + step * 4] = even10 - even11;
    let z1 = f(f(even12 + even13) * f(0.707106781));
    data[start + step * 2] = even13 + z1;
    data[start + step * 6] = even13 - z1;
    let odd10 = f(tmp4 + tmp5);
    let odd11 = f(tmp5 + tmp6);
    let odd12 = f(tmp6 + tmp7);
    let z5 = f(f(odd10 - odd12) * f(0.382683433));
    let z2 = f(f(f(0.5411961) * odd10) + z5);
    let z4 = f(f(f(1.306562965) * odd12) + z5);
    let z3 = f(odd11 * f(0.707106781));
    let z11 = f(tmp7 + z3);
    let z13 = f(tmp7 - z3);
    data[start + step * 5] = z13 + z2;
    data[start + step * 3] = z13 - z2;
    data[start + step] = z11 + z4;
    data[start + step * 7] = z11 - z4;
}

struct Component {
    sampling: usize,
    width: usize,
    height: usize,
    stride: usize,
    samples: Vec<u8>,
    divisors: Vec<f32>,
    codes: HuffmanCodes,
    dc: i32,
}

fn make_component(width: usize, height: usize, sampling: usize, table: &[u8]) -> Component {
    let stride = ((width + 7) / 8) * 8;
    Component {
        sampling,
        width,
        height,
        stride,
        samples: vec![0u8; stride * sampling * 8],
        divisors: divisors(table),
        codes: if sampling == 2 { luminance_codes() } else { chrominance_codes() },
        dc: 0,
    }
}

fn color(
    image: &JpegImage,
    row_bottom_up: bool,
    x: usize,
    y: usize,
    channel: usize,
) -> i32 {
    let row = if row_bottom_up { image.height - 1 - y } else { y };
    let offset = (row * image.width + x) * 4;
    let r = image.pixels[offset] as i32;
    let g = image.pixels[offset + 1] as i32;
    let b = image.pixels[offset + 2] as i32;
    match channel {
        0 => (19595 * r + 38470 * g + 7471 * b + 32768) >> 16,
        1 => (-11059 * r - 21709 * g + 32768 * b + 8421375) >> 16,
        _ => (32768 * r - 27439 * g - 5329 * b + 8421375) >> 16,
    }
}

fn fill_strip(
    image: &JpegImage,
    row_bottom_up: bool,
    component: &mut Component,
    channel: usize,
    mcu_row: usize,
) {
    for row in 0..component.sampling * 8 {
        let y = (mcu_row * component.sampling * 8 + row).min(component.height - 1);
        for column in 0..component.stride {
            let x = column.min(component.width - 1);
            let value = if channel == 0 {
                color(image, row_bottom_up, x, y, 0)
            } else {
                let x0 = (column * 2).min(image.width - 1);
                let x1 = (x0 + 1).min(image.width - 1);
                let y0 = y * 2;
                let y1 = (y0 + 1).min(image.height - 1);
                let sum = color(image, row_bottom_up, x0, y0, channel)
                    + color(image, row_bottom_up, x1, y0, channel)
                    + color(image, row_bottom_up, x0, y1, channel)
                    + color(image, row_bottom_up, x1, y1, channel);
                (sum + 1 + (column % 2) as i32) >> 2
            };
            component.samples[row * component.stride + column] = value as u8;
        }
    }
}

fn transform(component: &Component, column: usize, row: usize, block: &mut [i16; 64], workspace: &mut [f32; 64]) {
    for y in 0..8 {
        for x in 0..8 {
            workspace[y * 8 + x] =
                (component.samples[(row * 8 + y) * component.stride + column * 8 + x] as f32) - 128.0;
        }
    }
    for row in 0..8 {
        forward_pass(workspace, row * 8, 1);
    }
    for column in 0..8 {
        forward_pass(workspace, column, 8);
    }
    for index in 0..64 {
        let scaled = (workspace[index] * component.divisors[index]).fround();
        block[index] = (scaled + 16384.5).fround().trunc() as i16 - 16384;
    }
}

trait Fround {
    fn fround(self) -> f32;
}

impl Fround for f32 {
    fn fround(self) -> f32 {
        self
    }
}

fn category(value: i32) -> u32 {
    if value == 0 {
        0
    } else {
        (value.unsigned_abs() as f64).log2().floor() as u32 + 1
    }
}

fn write_block(output: &mut Output, component: &mut Component, block: &[i16; 64]) -> Result<(), String> {
    let dc = block[0] as i32;
    let difference = dc - component.dc;
    let size = category(difference);
    output.symbol(&component.codes.dc, size as u8)?;
    if size > 0 {
        output.bits((if difference < 0 { difference - 1 } else { difference }) as u32, size)?;
    }
    component.dc = dc;
    let mut zeroes = 0usize;
    for index in 1..64 {
        let value = block[NATURAL_ORDER[index]] as i32;
        if value == 0 {
            zeroes += 1;
        } else {
            while zeroes > 15 {
                output.symbol(&component.codes.ac, 240)?;
                zeroes -= 16;
            }
            let size = category(value);
            output.symbol(&component.codes.ac, (zeroes * 16 + size as usize) as u8)?;
            output.bits((if value < 0 { value - 1 } else { value }) as u32, size)?;
            zeroes = 0;
        }
    }
    if zeroes > 0 {
        output.symbol(&component.codes.ac, 0)?;
    }
    Ok(())
}

/// `encodeJpeg` in `src/formats/images/jpeg-encoder.ts`.
pub fn encode_jpeg(image: &JpegImage, quality: i32, profile: &JpegEncodingProfile) -> Result<Vec<u8>, String> {
    if image.width < 1 || image.height < 1 || image.width > 65500 || image.height > 65500 {
        return Err("JPEG encoder dimensions must be integers in 1..65500".to_string());
    }
    if image.pixels.len() != image.width * image.height * 4 {
        return Err("JPEG encoder requires tightly packed RGBA pixels".to_string());
    }
    let row_bottom_up = matches!(profile, JpegEncodingProfile::SourceDestination { row_order_bottom_up: true });
    let y_quantizers = quantizers(&LUMINANCE_QUANTIZERS, quality);
    let c_quantizers = quantizers(&CHROMINANCE_QUANTIZERS, quality);
    let mut output = Output::new();
    output.byte(0xff)?;
    output.byte(216)?;
    output.marker(224, &[74, 70, 73, 70, 0, 1, 1, 0, 0, 1, 0, 1, 0, 0])?;
    let mut y_payload = vec![0];
    y_payload.extend_from_slice(&y_quantizers);
    output.marker(219, &y_payload)?;
    let mut c_payload = vec![1];
    c_payload.extend_from_slice(&c_quantizers);
    output.marker(219, &c_payload)?;
    output.marker(
        192,
        &[
            8,
            (image.height >> 8) as u8,
            (image.height & 0xff) as u8,
            (image.width >> 8) as u8,
            (image.width & 0xff) as u8,
            3,
            1,
            34,
            0,
            2,
            17,
            1,
            3,
            17,
            1,
        ],
    )?;
    for (selector, table) in [(0u8, &DC_LUMINANCE), (16, &AC_LUMINANCE), (1, &DC_CHROMINANCE), (17, &AC_CHROMINANCE)] {
        let mut payload = vec![selector];
        payload.extend_from_slice(&table.counts);
        payload.extend_from_slice(table.values);
        output.marker(196, &payload)?;
    }
    output.marker(218, &[3, 1, 0, 2, 17, 3, 17, 0, 63, 0])?;
    let chroma_width = (image.width + 1) / 2;
    let chroma_height = (image.height + 1) / 2;
    let mut components = [
        make_component(image.width, image.height, 2, &y_quantizers),
        make_component(chroma_width, chroma_height, 1, &c_quantizers),
        make_component(chroma_width, chroma_height, 1, &c_quantizers),
    ];
    let mut block = [0i16; 64];
    let mut workspace = [0f32; 64];
    for mcu_row in 0..(image.height + 15) / 16 {
        for (channel, component) in components.iter_mut().enumerate() {
            fill_strip(image, row_bottom_up, component, channel, mcu_row);
        }
        for mcu_column in 0..(image.width + 15) / 16 {
            for component in components.iter_mut() {
                let sampling = component.sampling;
                for row in 0..sampling {
                    for column in 0..sampling {
                        let block_column = mcu_column * sampling + column;
                        let block_row = mcu_row * sampling + row;
                        if block_column >= (component.width + 7) / 8 || block_row >= (component.height + 7) / 8 {
                            block = [0i16; 64];
                            block[0] = component.dc as i16;
                        } else {
                            transform(component, block_column, row, &mut block, &mut workspace);
                        }
                        write_block(&mut output, component, &block)?;
                    }
                }
            }
        }
    }
    output.finish()
}

#[cfg(test)]
mod jpeg_encoder_tests {
    use super::*;

    fn image(width: usize, height: usize, shade: u8) -> JpegImage {
        let mut pixels = Vec::with_capacity(width * height * 4);
        for _ in 0..width * height {
            pixels.extend_from_slice(&[shade, shade, shade, 255]);
        }
        JpegImage { width, height, pixels }
    }

    #[test]
    fn encodes_solid_grey() {
        let encoded = encode_jpeg(&image(8, 8, 128), 95, &JpegEncodingProfile::DiagnosticOwned).unwrap();
        assert_eq!(&encoded[0..2], &[0xff, 0xd8]);
        assert_eq!(&encoded[encoded.len() - 2..], &[0xff, 0xd9]);
        assert!(encoded.len() > 100);
    }

    #[test]
    fn rejects_bad_dimensions() {
        assert!(encode_jpeg(&image(0, 8, 0), 95, &JpegEncodingProfile::DiagnosticOwned).is_err());
        let mut bad = image(8, 8, 0);
        bad.pixels.pop();
        assert!(encode_jpeg(&bad, 95, &JpegEncodingProfile::DiagnosticOwned).is_err());
    }

    #[test]
    fn decodes_back_with_system_decoder() {
        let encoded = encode_jpeg(&image(16, 16, 200), 50, &JpegEncodingProfile::DiagnosticOwned).unwrap();
        let decoded = crate::jpeg::decode_jpeg(&encoded, "roundtrip.jpg", |_| {}).unwrap();
        assert_eq!(decoded.width, 16);
        assert_eq!(decoded.height, 16);
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! JPEG decoder (port of `src/formats/images/jpeg.ts`, translation of IJG
//! jdmarker.c, jdhuff.c, jdphuff.c, jdcoefct.c, jdinput.c, jdmainct.c,
//! jdapimin.c, jddctmgr.c, jidctflt.c, jdsample.c and jdcolor.c, from
//! Quake III LoadJPG).
//!
//! Supports 8-bit sequential and progressive Huffman JPEG, including
//! source-defined progressive scan recovery.

use quake_foundation::reader::BinaryError;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// `JpegImage` in `formats/images/jpeg.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct JpegImage {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// `JpegSourceError` in `formats/images/jpeg.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct JpegSourceError {
    pub source: String,
    pub offset: usize,
    pub message: String,
}

/// JPEG decode error: IJG error_exit (Source) or data error (Binary).
#[derive(Clone, Debug, PartialEq)]
pub enum JpegError {
    Source(JpegSourceError),
    Binary(BinaryError),
}

impl JpegError {
    fn text(&self) -> (String, usize, String) {
        match self {
            JpegError::Source(error) => (
                "JpegSourceError".to_string(),
                error.offset,
                error.message.clone(),
            ),
            JpegError::Binary(error) => (
                "BinaryError".to_string(),
                error.offset,
                error.message.clone(),
            ),
        }
    }
}

const NATURAL_ORDER: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

fn at<'a>(values: &'a [usize], index: usize) -> usize {
    values[index]
}

struct Warnings {
    count: usize,
    print: Rc<RefCell<Box<dyn FnMut(String) + 'static>>>,
}

impl Warnings {
    fn new(print: Rc<RefCell<Box<dyn FnMut(String) + 'static>>>) -> Warnings {
        Warnings { count: 0, print }
    }

    fn emit(&mut self, message: String) {
        // jerror.c emit_message, with the renderer's default trace_level = 0.
        if self.count == 0 {
            (self.print.borrow_mut())(format!("{message}\n"));
        }
        self.count += 1;
    }
}

struct Input {
    bytes: Vec<u8>,
    source: String,
    warnings: Warnings,
    offset: usize,
    unread_marker: u8,
    discarded_bytes: usize,
    fabricated_bytes: usize,
    scans: usize,
}

impl Input {
    fn new(bytes: &[u8], source: &str, warnings: Warnings) -> Input {
        Input {
            bytes: bytes.to_vec(),
            source: source.to_string(),
            warnings,
            offset: 0,
            unread_marker: 0,
            discarded_bytes: 0,
            fabricated_bytes: 0,
            scans: 0,
        }
    }

    fn fail(&self, message: &str) -> JpegError {
        JpegError::Binary(BinaryError::new(
            &self.source,
            self.offset,
            format!("JPEG: {message}"),
        ))
    }

    fn source_fail(&self, message: &str) -> JpegError {
        JpegError::Source(JpegSourceError {
            source: self.source.clone(),
            offset: self.offset,
            message: format!("JPEG: {message}"),
        })
    }

    fn byte(&mut self) -> Result<u8, JpegError> {
        let value = *self
            .bytes
            .get(self.offset)
            .ok_or_else(|| self.fail("truncated input"))?;
        self.offset += 1;
        Ok(value)
    }

    fn word(&mut self) -> Result<u16, JpegError> {
        Ok((self.byte()? as u16) * 256 + self.byte()? as u16)
    }

    fn next_marker(&mut self) -> Result<(), JpegError> {
        loop {
            let mut marker = self.byte()?;
            while marker != 255 {
                self.discarded_bytes += 1;
                marker = self.byte()?;
            }
            loop {
                marker = self.byte()?;
                if marker != 255 {
                    break;
                }
            }
            if marker == 0 {
                self.discarded_bytes += 2;
                continue;
            }
            if self.discarded_bytes != 0 {
                self.warnings.emit(format!(
                    "Corrupt JPEG data: {} extraneous bytes before marker 0x{:02x}",
                    self.discarded_bytes, marker
                ));
                self.discarded_bytes = 0;
            }
            self.unread_marker = marker;
            return Ok(());
        }
    }

    fn marker(&mut self) -> Result<u8, JpegError> {
        if self.unread_marker == 0 {
            self.next_marker()?;
        }
        let marker = self.unread_marker;
        self.unread_marker = 0;
        Ok(marker)
    }

    fn restart(&mut self, desired: usize) -> Result<(), JpegError> {
        if self.unread_marker == 0 {
            self.next_marker()?;
        }
        if self.unread_marker as usize == 208 + desired {
            self.unread_marker = 0;
            return Ok(());
        }
        self.warnings.emit(format!(
            "Corrupt JPEG data: found marker 0x{:02x} instead of RST{}",
            self.unread_marker, desired
        ));
        loop {
            let marker = self.unread_marker;
            if (marker as usize) < 192
                || marker as usize == 208 + ((desired - 1) & 7)
                || marker as usize == 208 + ((desired - 2) & 7)
            {
                self.next_marker()?;
            } else if (marker as usize) < 208
                || marker > 215
                || marker as usize == 208 + ((desired + 1) & 7)
                || marker as usize == 208 + ((desired + 2) & 7)
            {
                return Ok(());
            } else {
                self.unread_marker = 0;
                return Ok(());
            }
        }
    }

    fn skip(&mut self, size: i64) -> Result<(), JpegError> {
        if size <= 0 {
            return Ok(());
        }
        if size as usize > self.bytes.len() - self.offset {
            self.offset = self.bytes.len();
            return Err(self.fail("truncated input"));
        }
        self.offset += size as usize;
        Ok(())
    }
}

/// Derived Huffman decoding table (symbol lookup + 8-bit lookahead).
struct DerivedHuffman {
    table: HashMap<u32, u8>,
    lookahead: [u16; 256],
}

fn lookahead_for(table: &HashMap<u32, u8>) -> [u16; 256] {
    let mut result = [0u16; 256];
    for look in 0..256usize {
        for length in 1..=8usize {
            let value = table.get(&((1u32 << length) + ((look as u32) >> (8 - length))));
            if let Some(value) = value {
                result[look] = ((length as u16) << 8) | *value as u16;
                break;
            }
        }
    }
    result
}

struct Entropy<'a> {
    input: &'a mut Input,
    value: u32,
    remaining: usize,
    printed_end: bool,
}

impl<'a> Entropy<'a> {
    fn new(input: &'a mut Input) -> Entropy<'a> {
        Entropy {
            input,
            value: 0,
            remaining: 0,
            printed_end: false,
        }
    }

    fn fill(&mut self, required: usize) -> Result<(), JpegError> {
        while self.remaining < 25 {
            let mut next = 0u8;
            if self.input.unread_marker != 0 {
                if self.remaining >= required {
                    break;
                }
                // Past the end of entropy data the decoder synthesizes zero bits without consuming input; bound that.
                self.input.fabricated_bytes += 1;
                if self.input.fabricated_bytes > 65536.max(self.input.bytes.len() * 16) {
                    return Err(self
                        .input
                        .fail("entropy data ends far short of the declared image"));
                }
                if !self.printed_end {
                    self.input
                        .warnings
                        .emit("Corrupt JPEG data: premature end of data segment".to_string());
                    self.printed_end = true;
                }
            } else {
                next = self.input.byte()?;
                if next == 255 {
                    let mut following = self.input.byte()?;
                    while following == 255 {
                        following = self.input.byte()?;
                    }
                    if following != 0 {
                        self.input.unread_marker = following;
                        continue;
                    }
                }
            }
            self.value = (self.value << 8) | next as u32;
            self.remaining += 8;
        }
        Ok(())
    }

    fn bits(&mut self, count: usize) -> Result<u32, JpegError> {
        if self.remaining < count {
            self.fill(count)?;
        }
        self.remaining -= count;
        Ok((self.value >> self.remaining) & ((1u32 << count) - 1))
    }

    fn signed(&mut self, count: usize) -> Result<i32, JpegError> {
        if count > 15 {
            return Err(self
                .input
                .fail("DC category exceeds source sign-extension table"));
        }
        let value = self.bits(count)? as i64;
        Ok(if count > 0 && value < (1i64 << (count - 1)) {
            (value + 1 - (1i64 << count)) as i32
        } else {
            value as i32
        })
    }

    fn align(&mut self) {
        // IJG discards unused bits at scan and restart boundaries.
        self.remaining = 0;
    }

    fn restart(&mut self, desired: usize) -> Result<(), JpegError> {
        self.input.discarded_bytes += self.remaining / 8;
        self.align();
        self.input.restart(desired)?;
        self.printed_end = false;
        Ok(())
    }

    fn symbol(&mut self, table: &DerivedHuffman) -> Result<u8, JpegError> {
        if self.remaining < 8 {
            self.fill(0)?;
        }
        let mut minimum = 1usize;
        if self.remaining >= 8 {
            let hit = table.lookahead[((self.value >> (self.remaining - 8)) & 255) as usize];
            if hit != 0 {
                self.remaining -= (hit >> 8) as usize;
                return Ok((hit & 255) as u8);
            }
            minimum = 9;
        }
        let mut code = (1u32 << minimum) + self.bits(minimum)?;
        let mut length = minimum;
        while length <= 16 {
            if let Some(symbol) = table.table.get(&code) {
                return Ok(*symbol);
            }
            code = code * 2 + self.bits(1)?;
            length += 1;
        }
        // jpeg_huff_decode consumes the seventeenth bit before recovery.
        self.input
            .warnings
            .emit("Corrupt JPEG data: bad Huffman code".to_string());
        Ok(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColorSpace {
    Grayscale,
    Rgb,
    Ycbcr,
    Cmyk,
    Ycck,
    Unknown,
}

pub struct ScanComponent {
    pub component: usize,
    pub prediction_dc: i32,
    pub dc: Rc<DerivedHuffman>,
    pub ac: Rc<DerivedHuffman>,
    pub multipliers: Vec<f32>,
}

pub struct Component {
    pub id: u8,
    pub h: usize,
    pub v: usize,
    pub quantizer: usize,
    pub width: usize,
    pub height: usize,
    pub stride: usize,
    pub pixels: Vec<u8>,
    pub output_samples: Option<Vec<u8>>,
    pub progression: Option<Progression>,
}

pub struct Progression {
    pub coefficients: Vec<i16>,
    pub bits: Vec<i8>,
    pub table: Option<(Vec<u16>, Vec<f32>)>,
}

pub struct Frame {
    pub progressive: bool,
    pub width: usize,
    pub height: usize,
    pub max_h: usize,
    pub max_v: usize,
    pub columns: usize,
    pub rows: usize,
    pub components: Vec<Component>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FrameHeader {
    pub progressive: bool,
    pub arithmetic: bool,
    pub precision: u8,
    pub width: usize,
    pub height: usize,
    pub components: Vec<(u8, usize, usize, usize)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScanHeader {
    pub members: Vec<(u8, u8)>,
    pub start: u8,
    pub end: u8,
    pub approximation: u8,
}

#[derive(Default)]
pub struct HuffmanTable {
    pub counts: Vec<u8>,
    pub values: Vec<u8>,
    pub derived: Option<Rc<DerivedHuffman>>,
}

impl PartialEq for HuffmanTable {
    fn eq(&self, other: &Self) -> bool {
        self.counts == other.counts && self.values == other.values
    }
}

fn read_frame(
    input: &mut Input,
    progressive: bool,
    arithmetic: bool,
    duplicate: bool,
) -> Result<FrameHeader, JpegError> {
    let length = input.word()? as usize;
    let precision = input.byte()?;
    let height = input.word()? as usize;
    let width = input.word()? as usize;
    let count = input.byte()? as usize;
    if duplicate {
        return Err(input.source_fail("Invalid JPEG file structure: two SOF markers"));
    }
    if width == 0 || height == 0 || count == 0 {
        return Err(input.source_fail("Empty JPEG image (DNL not supported)"));
    }
    if length != 8 + count * 3 {
        return Err(input.source_fail("Bogus marker length"));
    }
    let mut descriptors = Vec::new();
    for _ in 0..count {
        let id = input.byte()?;
        let sampling = input.byte()?;
        let quantizer = input.byte()?;
        descriptors.push((
            id,
            (sampling >> 4) as usize,
            (sampling & 15) as usize,
            quantizer as usize,
        ));
    }
    Ok(FrameHeader {
        progressive,
        arithmetic,
        precision,
        width,
        height,
        components: descriptors,
    })
}

/// jdinput.c initial_setup runs only after the first complete SOS header.
fn prepare_frame(input: &Input, header: &FrameHeader, buffered: bool) -> Result<Frame, JpegError> {
    let width = header.width;
    let height = header.height;
    if width > 65500 || height > 65500 {
        return Err(input.source_fail("Maximum supported image dimension is 65500 pixels"));
    }
    if header.precision != 8 {
        return Err(input.source_fail(&format!(
            "Unsupported JPEG data precision {}",
            header.precision
        )));
    }
    if header.components.len() > 10 {
        return Err(input.source_fail(&format!(
            "Too many color components: {}, max 10",
            header.components.len()
        )));
    }
    let (mut max_h, mut max_v) = (1usize, 1usize);
    for (_, h, v, _) in &header.components {
        if !(1..=4).contains(h) || !(1..=4).contains(v) {
            return Err(input.source_fail("Bogus sampling factors"));
        }
        max_h = max_h.max(*h);
        max_v = max_v.max(*v);
    }
    let columns = width.div_ceil(8 * max_h);
    let rows = height.div_ceil(8 * max_v);
    let mut components: Vec<Component> = Vec::new();
    for (id, h, v, quantizer) in &header.components {
        let stride = columns * h * 8;
        components.push(Component {
            id: *id,
            h: *h,
            v: *v,
            quantizer: *quantizer,
            width: (width * h).div_ceil(max_h),
            height: (height * v).div_ceil(max_v),
            stride,
            pixels: vec![0u8; if buffered { stride * rows * v * 8 } else { 0 }],
            output_samples: if buffered {
                None
            } else {
                Some(vec![0u8; width * height])
            },
            progression: if buffered {
                Some(Progression {
                    coefficients: vec![0i16; stride * rows * v * 8],
                    bits: vec![-1i8; 64],
                    table: None,
                })
            } else {
                None
            },
        });
    }
    Ok(Frame {
        progressive: header.progressive,
        width,
        height,
        max_h,
        max_v,
        columns,
        rows,
        components,
    })
}

fn read_scan_header(input: &mut Input, component_ids: &[u8]) -> Result<ScanHeader, JpegError> {
    let length = input.word()? as usize;
    let count = input.byte()? as usize;
    if count < 1 || count > 4 || length != 6 + count * 2 {
        return Err(input.source_fail("Bogus marker length"));
    }
    let mut members: Vec<(u8, u8)> = Vec::new();
    for _ in 0..count {
        let id = input.byte()?;
        let selector = input.byte()?;
        if !component_ids.contains(&id) {
            return Err(input.source_fail(&format!("Invalid component ID {id} in SOS")));
        }
        for member in members.iter_mut() {
            if member.0 == id {
                member.1 = selector;
            }
        }
        members.push((id, selector));
    }
    let start = input.byte()?;
    let end = input.byte()?;
    let approximation = input.byte()?;
    Ok(ScanHeader {
        members,
        start,
        end,
        approximation,
    })
}

fn read_quantizers(
    input: &mut Input,
    tables: &mut HashMap<usize, Vec<u16>>,
) -> Result<(), JpegError> {
    let mut remaining = input.word()? as i64 - 2;
    while remaining > 0 {
        let selector = input.byte()?;
        let precision = selector >> 4;
        let id = (selector & 15) as usize;
        if id > 3 {
            return Err(input.source_fail(&format!("Bogus DQT index {id}")));
        }
        let mut table = vec![0u16; 64];
        for index in 0..64 {
            let value = if precision == 0 {
                input.byte()? as u16
            } else {
                input.word()?
            };
            table[at(&NATURAL_ORDER, index)] = value;
        }
        tables.insert(id, table);
        remaining -= i64::from(if precision == 0 { 65 } else { 129 });
    }
    Ok(())
}

fn read_huffman(
    input: &mut Input,
    tables: &mut HashMap<u8, HuffmanTable>,
) -> Result<(), JpegError> {
    let mut remaining = input.word()? as i64 - 2;
    while remaining > 0 {
        let selector = input.byte()?;
        let mut counts = Vec::new();
        let mut total = 0usize;
        for _ in 1..=16 {
            let count = input.byte()?;
            counts.push(count);
            total += count as usize;
        }
        remaining -= 17;
        if total > 256 || (total as i64) > remaining {
            return Err(input.source_fail("Bogus DHT counts"));
        }
        let mut values = Vec::new();
        for _ in 0..total {
            values.push(input.byte()?);
        }
        remaining -= total as i64;
        let table_index = if selector & 16 != 0 {
            selector - 16
        } else {
            selector
        };
        if table_index >= 4 {
            return Err(input.source_fail(&format!("Bogus DHT index {table_index}")));
        }
        tables.insert(
            selector,
            HuffmanTable {
                counts,
                values,
                derived: None,
            },
        );
    }
    Ok(())
}

/// jdhuff.c derives tables at scan startup, not while reading DHT markers.
fn derive_huffman(
    input: &Input,
    tables: &mut HashMap<u8, HuffmanTable>,
    selector: u8,
) -> Result<Rc<DerivedHuffman>, JpegError> {
    let raw = tables.get_mut(&selector).ok_or_else(|| {
        input.source_fail(&format!(
            "Huffman table 0x{:02x} was not defined",
            selector & 15
        ))
    })?;
    if let Some(derived) = &raw.derived {
        return Ok(derived.clone());
    }
    let table = {
        let mut map = HashMap::new();
        let mut code = 0u32;
        let mut value_index = 0usize;
        for length in 1..=16u32 {
            let count = raw.counts[(length - 1) as usize] as u32;
            // Short overfull codes write beyond IJG's 256-entry lookahead arrays.
            if length <= 8 && code + count > 2u32.pow(length) && count != 0 {
                return Err(
                    input.fail("oversubscribed Huffman table exceeds source lookahead allocation")
                );
            }
            for _ in 0..count {
                let value = raw.values[value_index];
                value_index += 1;
                if code < 2u32.pow(length) {
                    map.insert(2u32.pow(length) + code, value);
                }
                code += 1;
            }
            code *= 2;
        }
        map
    };
    let lookahead = lookahead_for(&table);
    let derived = Rc::new(DerivedHuffman { table, lookahead });
    let raw = tables.get_mut(&selector).unwrap();
    raw.derived = Some(derived.clone());
    Ok(derived)
}

/// jdmarker.c get_dac validates these tables even for a Huffman frame.
fn read_arithmetic_tables(input: &mut Input) -> Result<(), JpegError> {
    let mut remaining = input.word()? as i64 - 2;
    while remaining > 0 {
        let index = input.byte()?;
        let value = input.byte()?;
        remaining -= 2;
        if index >= 32 {
            return Err(input.source_fail(&format!("Bogus DAC index {index}")));
        }
        if index < 16 && (value & 15) > (value >> 4) {
            return Err(input.source_fail(&format!("Bogus DAC value 0x{value:x}")));
        }
    }
    Ok(())
}

/// jdmarker.c reads fixed APP prefixes before skipping any declared tail.
fn read_jfif(input: &mut Input) -> Result<bool, JpegError> {
    let mut remaining = input.word()? as i64 - 2;
    let mut recognized = false;
    if remaining >= 14 {
        let mut prefix = Vec::new();
        for _ in 0..14 {
            prefix.push(input.byte()?);
        }
        remaining -= 14;
        recognized = &prefix[..5] == b"JFIF\0";
        if recognized {
            let major = prefix[5];
            if major != 1 {
                input.warnings.emit(format!(
                    "Warning: unknown JFIF revision number {}.{:02}",
                    major, prefix[6]
                ));
            }
        }
    }
    input.skip(remaining)?;
    Ok(recognized)
}

fn read_adobe(input: &mut Input) -> Result<Option<u8>, JpegError> {
    let mut remaining = input.word()? as i64 - 2;
    let mut transform = None;
    if remaining >= 12 {
        let mut prefix = Vec::new();
        for _ in 0..12 {
            prefix.push(input.byte()?);
        }
        remaining -= 12;
        if &prefix[..5] == b"Adobe" {
            transform = Some(prefix[11]);
        }
    }
    input.skip(remaining)?;
    Ok(transform)
}

fn descale2(value: i64, bits: u32) -> i64 {
    (value + (1i64 << (bits - 1))).div_euclid(1 << bits)
}

/// jddctmgr.c start_pass: double-precision AA&N scaling, stored as FAST_FLOAT.
fn float_multipliers(quantizer: &[u16]) -> Vec<f32> {
    const SCALES: [f64; 8] = [
        1.0,
        1.387039845,
        1.306562965,
        1.175875602,
        1.0,
        0.785694958,
        0.5411961,
        0.275899379,
    ];
    quantizer
        .iter()
        .enumerate()
        .map(|(index, value)| (*value as f64 * SCALES[index / 8] * SCALES[index % 8]) as f32)
        .collect()
}

/// jidctflt.c jpeg_idct_float: FAST_FLOAT is float in the pinned jconfig.h.
/// Round arithmetic as well as assignments, without fused multiply-add.
fn inverse_pass(
    values: &[f32],
    start: usize,
    step: usize,
    output: &mut [f32],
    output_start: usize,
    output_step: usize,
) {
    let a0 = values[start];
    let a1 = values[start + step];
    let a2 = values[start + step * 2];
    let a3 = values[start + step * 3];
    let a4 = values[start + step * 4];
    let a5 = values[start + step * 5];
    let a6 = values[start + step * 6];
    let a7 = values[start + step * 7];
    let even10 = a0 + a4;
    let even11 = a0 - a4;
    let even13 = a2 + a6;
    #[allow(clippy::approx_constant)] // IJG fixed-point table value; do not replace with SQRT_2.
    let even12 = (a2 - a6) * 1.414213562f32 - even13;
    let tmp0 = even10 + even13;
    let tmp3 = even10 - even13;
    let tmp1 = even11 + even12;
    let tmp2 = even11 - even12;
    let z13 = a5 + a3;
    let z10 = a5 - a3;
    let z11 = a1 + a7;
    let z12 = a1 - a7;
    let tmp7 = z11 + z13;
    #[allow(clippy::approx_constant)] // IJG fixed-point table value; do not replace with SQRT_2.
    let odd11 = (z11 - z13) * 1.414213562f32;
    let z5 = (z10 + z12) * 1.847759065f32;
    let odd10 = 1.0823922f32 * z12 - z5;
    let odd12 = -2.61312593f32 * z10 + z5;
    let tmp6 = odd12 - tmp7;
    let tmp5 = odd11 - tmp6;
    let tmp4 = odd10 + tmp5;
    output[output_start] = tmp0 + tmp7;
    output[output_start + output_step * 7] = tmp0 - tmp7;
    output[output_start + output_step] = tmp1 + tmp6;
    output[output_start + output_step * 6] = tmp1 - tmp6;
    output[output_start + output_step * 2] = tmp2 + tmp5;
    output[output_start + output_step * 5] = tmp2 - tmp5;
    output[output_start + output_step * 4] = tmp3 + tmp4;
    output[output_start + output_step * 3] = tmp3 - tmp4;
}

/// jdmaster.c prepare_range_limit_table and jidctflt.c's INT32-before-DESCALE.
fn idct_sample(value: f32) -> u8 {
    let index = descale2(value.trunc() as i64, 3) as i32 & 1023;
    if index < 128 {
        (index + 128) as u8
    } else if index < 512 {
        255
    } else if index < 896 {
        0
    } else {
        (index - 896) as u8
    }
}

fn decode_block(
    entropy: &mut Entropy,
    scan: &mut ScanComponent,
    component: &mut Component,
    column: usize,
    row: usize,
    block: &mut [f32],
) -> Result<(), JpegError> {
    let offset = (row * (component.stride / 8) + column) * 64;
    if let Some(state) = &component.progression {
        for (index, value) in state.coefficients[offset..offset + 64].iter().enumerate() {
            block[index] = *value as f32;
        }
    } else {
        block.fill(0.0);
    }
    let dc_size = entropy.symbol(&scan.dc)? as usize;
    scan.prediction_dc = scan.prediction_dc.wrapping_add(entropy.signed(dc_size)?);
    block[0] = scan.prediction_dc as f32;
    let mut index = 1usize;
    while index < 64 {
        let symbol = entropy.symbol(&scan.ac)?;
        let run = (symbol >> 4) as usize;
        let size = (symbol & 15) as usize;
        if size == 0 {
            if run != 15 {
                break;
            }
            index += 16;
        } else {
            index += run;
            // jpeg_natural_order has sixteen sentinel entries pointing at 63.
            let natural = NATURAL_ORDER[index.min(63)];
            index += 1;
            block[natural] = entropy.signed(size)? as f32;
        }
    }
    if let Some(state) = &mut component.progression {
        state.coefficients[offset..offset + 64].copy_from_slice(
            &block
                .iter()
                .map(|value| value.trunc() as i16)
                .collect::<Vec<_>>(),
        );
    } else {
        for index in 0..64 {
            block[index] *= scan.multipliers[index];
        }
    }
    Ok(())
}

fn inverse_block(block: &mut [f32], workspace: &mut [f32]) {
    for x in 0..8 {
        let mut dc_only = true;
        for y in 1..8 {
            dc_only &= block[y * 8 + x] == 0.0;
        }
        if dc_only {
            for y in 0..8 {
                workspace[y * 8 + x] = block[x];
            }
        } else {
            inverse_pass(block, x, 8, workspace, x, 8);
        }
    }
    for y in 0..8 {
        inverse_pass(workspace, y * 8, 1, block, y * 8, 1);
    }
}

fn write_block(
    input: &Input,
    component: &mut Component,
    column: usize,
    row: usize,
    block: &mut [f32],
    workspace: &mut [f32],
) -> Result<(), JpegError> {
    inverse_block(block, workspace);
    for y in 0..8 {
        let destination = (row * 8 + y) * component.stride + column * 8;
        if destination + 8 > component.pixels.len() {
            return Err(input.fail("block outside component plane"));
        }
        for x in 0..8 {
            component.pixels[destination + x] = idct_sample(block[y * 8 + x]);
        }
    }
    Ok(())
}

struct StripPlane {
    pixels: Vec<u8>,
    initialized: Vec<u8>,
    pointers: Vec<usize>,
    starts: [usize; 2],
}

/// jdmainct.c's physical strip and two pointer lists. Keep initialization
/// separate from bytes: native alloc_sarray does not zero its sample storage.
struct OnePassRows {
    context: bool,
    planes: Vec<StripPlane>,
    which: usize,
    output_row: usize,
}

impl OnePassRows {
    fn new(frame: &Frame) -> OnePassRows {
        let context = frame.components.iter().any(|component| {
            frame.max_h == component.h * 2 && frame.max_v == component.v * 2 && component.width > 2
        });
        let planes = frame
            .components
            .iter()
            .map(|component| {
                let v = component.v;
                let stride = component.width.div_ceil(8) * 8;
                let rows = v * (if context { 10 } else { 8 });
                let starts: [usize; 2] = if context { [v, v * 13] } else { [0, 0] };
                let mut pointers = vec![0usize; if context { v * 24 } else { rows }];
                for &start in &starts {
                    for row in 0..rows {
                        pointers[start + row] = row * stride;
                    }
                }
                if context {
                    for row in 0..v * 2 {
                        pointers[starts[1] + v * 6 + row] = (v * 8 + row) * stride;
                        pointers[starts[1] + v * 8 + row] = (v * 6 + row) * stride;
                    }
                    for row in 0..v {
                        pointers[starts[0] - v + row] = 0;
                    }
                }
                StripPlane {
                    pixels: vec![0u8; stride * rows],
                    initialized: vec![0u8; stride * rows],
                    pointers,
                    starts,
                }
            })
            .collect();
        OnePassRows {
            context,
            planes,
            which: 0,
            output_row: 0,
        }
    }

    fn row_pointer(&self, plane: usize, row: i64, which: usize) -> Option<usize> {
        let plane = self.planes.get(plane)?;
        let index = plane.starts[which] as i64 + row;
        if index < 0 || index >= plane.pointers.len() as i64 {
            return None;
        }
        Some(plane.pointers[index as usize])
    }

    fn write(
        &mut self,
        input: &Input,
        index: usize,
        column: usize,
        row: usize,
        block: &mut [f32],
        workspace: &mut [f32],
    ) -> Result<(), JpegError> {
        // alloc_funny_pointers allocates both top-level component lists together;
        // an extra list0 scan member can therefore address a list1 component.
        let physical_index = self.which * self.planes.len() + index;
        if self.context && physical_index >= self.planes.len() * 2 {
            return Err(input.fail("component pointer outside source xbuffer allocation"));
        }
        let plane_index = if self.context {
            physical_index % self.planes.len()
        } else {
            index
        };
        let which = if self.context && physical_index >= self.planes.len() {
            1
        } else {
            0
        };
        if self.plane_checked(plane_index).is_none() {
            return Err(input.fail("scan output uses an uninitialized source component pointer"));
        }
        inverse_block(block, workspace);
        for y in 0..8 {
            let pointer = self
                .row_pointer(plane_index, (row * 8 + y) as i64, which)
                .ok_or_else(|| input.fail("row pointer outside source pointer allocation"))?;
            let destination = pointer + column * 8;
            if destination + 8 > self.planes[plane_index].pixels.len() {
                return Err(input.fail("IDCT write outside source sample allocation"));
            }
            let plane = &mut self.planes[plane_index];
            for x in 0..8 {
                plane.pixels[destination + x] = idct_sample(block[y * 8 + x]);
                plane.initialized[destination + x] = 1;
            }
        }
        Ok(())
    }

    fn plane_checked(&self, index: usize) -> Option<&StripPlane> {
        self.planes.get(index)
    }

    fn read(&self, input: &Input, plane: usize, row: i64, column: usize) -> Result<u8, JpegError> {
        let offset = self
            .row_pointer(plane, row, self.which)
            .ok_or_else(|| input.fail("row pointer outside source pointer allocation"))?
            + column;
        let plane = self.plane_checked(plane).unwrap();
        if offset >= plane.pixels.len() {
            return Err(input.fail("upsampling read outside source sample allocation"));
        }
        if plane.initialized[offset] != 1 {
            return Err(input.fail("upsampling reads an uninitialized source sample"));
        }
        Ok(plane.pixels[offset])
    }

    fn emit_group(
        &mut self,
        input: &Input,
        frame: &mut Frame,
        group: usize,
        color_space: ColorSpace,
    ) -> Result<(), JpegError> {
        if self.output_row >= frame.height {
            return Ok(());
        }
        let max_v = frame.max_v;
        let width = frame.width;
        let height = frame.height;
        for index in 0..frame.components.len() {
            let component_width = frame.components[index].width;
            let component_v = frame.components[index].v;
            let h = frame.max_h / frame.components[index].h;
            let v = frame.max_v / frame.components[index].v;
            if h == 1 && v == 1 {
                continue;
            }
            // Non-fullsize methods upsample every row before output cropping.
            for y in 0..max_v {
                let row = group * component_v + y / v;
                for x in 0..width {
                    let column = x / h;
                    let center = self.read(input, index, row as i64, column)?;
                    let mut value = center;
                    if h == 2 && component_width > 2 && (v == 1 || v == 2) {
                        let neighbor = (column as i64 + if x % 2 == 0 { -1 } else { 1 })
                            .clamp(0, component_width as i64 - 1)
                            as usize;
                        let horizontal = self.read(input, index, row as i64, neighbor)?;
                        if v == 1 {
                            value = ((center as u32 * 3
                                + horizontal as u32
                                + if x % 2 == 0 { 1 } else { 2 })
                                >> 2) as u8;
                        } else {
                            let adjacent = row as i64 + if y % 2 == 0 { -1 } else { 1 };
                            let vertical = self.read(input, index, adjacent, column)?;
                            let diagonal = self.read(input, index, adjacent, neighbor)?;
                            value = ((center as u32 * 9
                                + horizontal as u32 * 3
                                + vertical as u32 * 3
                                + diagonal as u32
                                + if x % 2 == 0 { 8 } else { 7 })
                                >> 4) as u8;
                        }
                    }
                    if self.output_row + y < height {
                        let out = (self.output_row + y) * width + x;
                        frame.components[index].output_samples.as_mut().unwrap()[out] = value;
                    }
                }
            }
        }
        // fullsize_upsample only aliases pointers. Its actual reads happen in
        // jdcolor, after every non-fullsize upsampler has completed the group.
        let plane_count = frame.components.len();
        let output_row = self.output_row;
        for y in 0..max_v.min(height.saturating_sub(output_row)) {
            if color_space == ColorSpace::Ycbcr || color_space == ColorSpace::Ycck {
                for x in 0..width {
                    for index in 0..plane_count {
                        self.read_fullsize(input, frame, index, group, width, output_row, x, y)?;
                    }
                }
            } else {
                for index in 0..plane_count {
                    for x in 0..width {
                        self.read_fullsize(input, frame, index, group, width, output_row, x, y)?;
                    }
                }
            }
        }
        self.output_row += max_v;
        Ok(())
    }

    fn read_fullsize(
        &self,
        input: &Input,
        frame: &mut Frame,
        index: usize,
        group: usize,
        width: usize,
        output_row: usize,
        x: usize,
        y: usize,
    ) -> Result<(), JpegError> {
        let component_v = frame.components[index].v;
        let component_h = frame.components[index].h;
        if component_h != frame.max_h || component_v != frame.max_v {
            return Ok(());
        }
        if frame.components[index].output_samples.is_none() {
            return Err(input.fail("JPEG one-pass component lacks output samples"));
        }
        let value = self.read(input, index, (group * component_v + y) as i64, x)?;
        frame.components[index].output_samples.as_mut().unwrap()[(output_row + y) * width + x] =
            value;
        Ok(())
    }

    fn finish_row(
        &mut self,
        input: &Input,
        frame: &mut Frame,
        i_mcu: usize,
        color_space: ColorSpace,
    ) -> Result<(), JpegError> {
        if !self.context {
            for group in 0..8 {
                self.emit_group(input, frame, group, color_space)?;
            }
            return Ok(());
        }
        // The next strip is decoded before the previous postponed group. Bottom
        // pointer changes must happen after that postponed group is consumed.
        if i_mcu > 0 {
            self.emit_group(input, frame, 9, color_space)?;
        }
        let mut available = 7usize;
        if i_mcu == frame.rows - 1 {
            for index in 0..frame.components.len() {
                let component_v = frame.components[index].v;
                let component_height = frame.components[index].height;
                let remainder = component_height % (component_v * 8);
                let rows_left = if remainder == 0 {
                    component_v * 8
                } else {
                    remainder
                };
                if index == 0 {
                    available = rows_left.div_ceil(component_v);
                }
                let which = self.which;
                let last = self
                    .row_pointer(index, (rows_left - 1) as i64, which)
                    .unwrap_or(0);
                let starts = self.planes[index].starts;
                let plane = &mut self.planes[index];
                for row in 0..component_v * 2 {
                    plane.pointers[starts[which] + rows_left + row] = last;
                }
            }
        }
        for group in 0..available {
            self.emit_group(input, frame, group, color_space)?;
        }
        if i_mcu == 0 {
            for index in 0..frame.components.len() {
                let v = frame.components[index].v;
                let starts = self.planes[index].starts;
                let plane = &mut self.planes[index];
                for &start in &starts {
                    for row in 0..v {
                        let high = plane.pointers[start + v * 9 + row];
                        let low = plane.pointers[start + row];
                        plane.pointers[start - v + row] = high;
                        plane.pointers[start + v * 10 + row] = low;
                    }
                }
            }
        }
        self.which = if self.which == 0 { 1 } else { 0 };
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
fn read_scan(
    input: &mut Input,
    scan_header: &ScanHeader,
    frame: &mut Frame,
    quantizers: &HashMap<usize, Vec<u16>>,
    huffman: &mut HashMap<u8, HuffmanTable>,
    restart_interval: usize,
    buffered: bool,
    color_space: ColorSpace,
) -> Result<(), JpegError> {
    let count = scan_header.members.len();
    let start = scan_header.start;
    let end = scan_header.end;
    let approximation = scan_header.approximation;
    let mut members: Vec<(usize, u8)> = Vec::new();
    for (id, selector) in &scan_header.members {
        let index = frame
            .components
            .iter()
            .position(|component| component.id == *id)
            .ok_or_else(|| input.source_fail(&format!("Invalid component ID {id} in SOS")))?;
        members.push((index, *selector));
    }
    // jdinput.c per_scan_setup limits interleaved MCU membership, not the frame.
    if count > 1
        && members
            .iter()
            .map(|(index, _)| frame.components[*index].h * frame.components[*index].v)
            .sum::<usize>()
            > 10
    {
        return Err(input.source_fail("Sampling factors too large for interleaved scan"));
    }
    let mut prepared: Vec<(usize, u8, Vec<f32>)> = Vec::new();
    for (index, selector) in members {
        let multipliers = if let Some(state) = &frame.components[index].progression {
            if let Some((quantizer, multipliers)) = &state.table {
                let _ = quantizer;
                multipliers.clone()
            } else {
                let quantizer = quantizers
                    .get(&frame.components[index].quantizer)
                    .ok_or_else(|| {
                        input.source_fail(&format!(
                            "Quantization table 0x{:02x} was not defined",
                            frame.components[index].quantizer
                        ))
                    })?;
                let multipliers = float_multipliers(quantizer);
                frame.components[index].progression.as_mut().unwrap().table =
                    Some((quantizer.clone(), multipliers.clone()));
                multipliers
            }
        } else {
            let quantizer = quantizers
                .get(&frame.components[index].quantizer)
                .ok_or_else(|| {
                    input.source_fail(&format!(
                        "Quantization table 0x{:02x} was not defined",
                        frame.components[index].quantizer
                    ))
                })?;
            float_multipliers(quantizer)
        };
        prepared.push((index, selector, multipliers));
    }
    if start != 0 || end != 63 || approximation != 0 {
        input
            .warnings
            .emit("Invalid SOS parameters for sequential JPEG".to_string());
    }
    let mut scans: Vec<ScanComponent> = Vec::new();
    for (index, selector, multipliers) in prepared {
        for table_selector in [selector >> 4, 16 + (selector & 15)] {
            if !huffman.contains_key(&table_selector) {
                return Err(input.source_fail(&format!(
                    "Huffman table 0x{:02x} was not defined",
                    table_selector & 15
                )));
            }
        }
        let dc = derive_huffman(input, huffman, selector >> 4)?;
        let ac = derive_huffman(input, huffman, 16 + (selector & 15))?;
        scans.push(ScanComponent {
            component: index,
            prediction_dc: 0,
            dc,
            ac,
            multipliers,
        });
    }
    let single = if count == 1 {
        scans.first().map(|scan| scan.component)
    } else {
        None
    };
    let columns = if let Some(component_index) = single {
        frame.components[component_index].width.div_ceil(8)
    } else {
        frame.columns
    };
    let rows = if let Some(component_index) = single {
        frame.components[component_index].height.div_ceil(8)
    } else {
        frame.rows
    };
    let single_v = if let Some(component_index) = single {
        frame.components[component_index].v
    } else {
        1
    };
    let mut entropy = Entropy::new(input);
    let mut blocks: Vec<Vec<f32>> = (0..10).map(|_| vec![0.0f32; 64]).collect();
    let mut workspace = vec![0.0f32; 64];
    let mut strip = if buffered {
        None
    } else {
        Some(OnePassRows::new(frame))
    };
    let mut restart = 0usize;
    struct Pending {
        scan: usize,
        column: usize,
        row: usize,
        block: usize,
    }
    let mut pending: Vec<Pending> = Vec::new();
    for mcu in 0..columns * rows {
        if restart_interval != 0 && mcu > 0 && mcu % restart_interval == 0 {
            entropy.restart(restart)?;
            restart = (restart + 1) & 7;
            for scan in &mut scans {
                scan.prediction_dc = 0;
            }
        }
        let column = mcu % columns;
        let row = mcu / columns;
        pending.clear();
        let mut block_index = 0usize;
        for scan_cursor in 0..scans.len() {
            let component_index = scans[scan_cursor].component;
            let (h, v) = {
                let component = &frame.components[component_index];
                (
                    if single.is_none() { component.h } else { 1 },
                    if single.is_none() { component.v } else { 1 },
                )
            };
            for y in 0..v {
                for x in 0..h {
                    let block_column = column * h + x;
                    let block_row = row * v + y;
                    let block_slot = block_index;
                    block_index += 1;
                    // Entropy borrows input; scans own the tables, so the split holds.
                    let component = &mut frame.components[component_index];
                    let scan = &mut scans[scan_cursor];
                    let entropy = &mut entropy;
                    decode_block(
                        entropy,
                        scan,
                        component,
                        block_column,
                        block_row,
                        &mut blocks[block_slot],
                    )?;
                    if strip.is_some()
                        && block_column * 8 < frame.components[component_index].width
                        && block_row * 8 < frame.components[component_index].height
                    {
                        pending.push(Pending {
                            scan: scan_cursor,
                            column: block_column,
                            row: if single.is_none() { y } else { row % single_v },
                            block: block_slot,
                        });
                    }
                }
            }
        }
        // jdhuff completes all MCU entropy before jdcoefct performs any IDCT.
        if let Some(strip) = &mut strip {
            let mut pending_blocks: Vec<(usize, usize, usize, Vec<f32>)> = Vec::new();
            for item in pending.drain(..) {
                pending_blocks.push((item.scan, item.column, item.row, blocks[item.block].clone()));
            }
            for (scan_index, column, row, mut block) in pending_blocks {
                strip.write(
                    &*entropy.input,
                    scan_index,
                    column,
                    row,
                    &mut block,
                    &mut workspace,
                )?;
            }
            if column == columns - 1
                && (single.is_none() || row % single_v == single_v - 1 || row == rows - 1)
            {
                strip.finish_row(
                    &*entropy.input,
                    frame,
                    if single.is_none() {
                        row
                    } else {
                        row / single_v
                    },
                    color_space,
                )?;
            }
        }
    }
    entropy.align();
    Ok(())
}

/// jdphuff.c decode_mcu_AC_first. EOB runs count blocks, including the block
/// containing the symbol; restart boundaries reset both this count and DCs.
fn progressive_ac_first(
    entropy: &mut Entropy,
    table: &DerivedHuffman,
    coefficients: &mut [i16],
    offset: usize,
    start: usize,
    end: usize,
    low: usize,
    eob: &mut usize,
) -> Result<(), JpegError> {
    if *eob > 0 {
        *eob -= 1;
        return Ok(());
    }
    let mut index = start;
    while index <= end {
        let symbol = entropy.symbol(table)?;
        let run = (symbol >> 4) as usize;
        let size = (symbol & 15) as usize;
        if size == 0 {
            if run < 15 {
                *eob = ((1 << run) + entropy.bits(run)? - 1) as usize;
                return Ok(());
            }
            index += 16;
        } else {
            index += run;
            coefficients[offset + NATURAL_ORDER[index.min(63)]] =
                (entropy.signed(size)? << low) as i16;
            index += 1;
        }
    }
    Ok(())
}

fn refine_coefficient(
    entropy: &mut Entropy,
    coefficients: &mut [i16],
    index: usize,
    bit: i32,
) -> Result<(), JpegError> {
    let value = coefficients[index] as i32;
    if entropy.bits(1)? != 0 && (value & bit) == 0 {
        coefficients[index] = (value + if value >= 0 { bit } else { -bit }) as i16;
    }
    Ok(())
}

/// jdphuff.c decode_mcu_AC_refine: zero runs skip only zero coefficients.
/// Existing nonzero coefficients consume correction bits even during EOB runs.
fn progressive_ac_refine(
    entropy: &mut Entropy,
    table: &DerivedHuffman,
    coefficients: &mut [i16],
    offset: usize,
    start: usize,
    end: usize,
    low: usize,
    eob: &mut usize,
) -> Result<(), JpegError> {
    let bit = 1i32 << low;
    let mut index = start;
    if *eob == 0 {
        while index <= end {
            let symbol = entropy.symbol(table)?;
            let mut run = (symbol >> 4) as usize;
            let size = (symbol & 15) as usize;
            let mut value = 0i32;
            if size != 0 {
                if size != 1 {
                    entropy
                        .input
                        .warnings
                        .emit("Corrupt JPEG data: bad Huffman code".to_string());
                }
                value = if entropy.bits(1)? == 0 { -bit } else { bit };
            } else if run < 15 {
                *eob = ((1 << run) + entropy.bits(run)?) as usize;
                break;
            }
            while index <= end {
                let position = offset + NATURAL_ORDER[index];
                if coefficients[position] != 0 {
                    refine_coefficient(entropy, coefficients, position, bit)?;
                } else {
                    if run == 0 {
                        break;
                    }
                    run -= 1;
                }
                index += 1;
            }
            if value != 0 {
                coefficients[offset + NATURAL_ORDER[index.min(63)]] = value as i16;
            }
            index += 1;
        }
    }
    if *eob > 0 {
        while index <= end {
            let position = offset + NATURAL_ORDER[index];
            if coefficients[position] != 0 {
                refine_coefficient(entropy, coefficients, position, bit)?;
            }
            index += 1;
        }
        *eob -= 1;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn read_progressive_scan(
    input: &mut Input,
    scan_header: &ScanHeader,
    frame: &mut Frame,
    quantizers: &HashMap<usize, Vec<u16>>,
    huffman: &mut HashMap<u8, HuffmanTable>,
    restart_interval: usize,
) -> Result<(), JpegError> {
    let count = scan_header.members.len();
    let start = scan_header.start as usize;
    let end = scan_header.end as usize;
    let approximation = scan_header.approximation;
    let mut members: Vec<(usize, u8)> = Vec::new();
    for (id, selector) in &scan_header.members {
        let index = frame
            .components
            .iter()
            .position(|component| component.id == *id)
            .ok_or_else(|| input.source_fail(&format!("Invalid component ID {id} in SOS")))?;
        if frame.components[index].progression.is_none() {
            return Err(input.fail("progressive scan without coefficient storage"));
        }
        members.push((index, *selector));
    }
    let high = (approximation >> 4) as usize;
    let low = (approximation & 15) as usize;
    if count > 1
        && members
            .iter()
            .map(|(index, _)| frame.components[*index].h * frame.components[*index].v)
            .sum::<usize>()
            > 10
    {
        return Err(input.source_fail("Sampling factors too large for interleaved scan"));
    }
    for (index, _) in &members {
        if frame.components[*index]
            .progression
            .as_ref()
            .unwrap()
            .table
            .is_some()
        {
            continue;
        }
        let quantizer = quantizers
            .get(&frame.components[*index].quantizer)
            .ok_or_else(|| {
                input.source_fail(&format!(
                    "Quantization table 0x{:02x} was not defined",
                    frame.components[*index].quantizer
                ))
            })?;
        let multipliers = float_multipliers(quantizer);
        frame.components[*index].progression.as_mut().unwrap().table =
            Some((quantizer.clone(), multipliers));
    }
    if (start == 0 && end != 0 || start != 0 && (start > end || end > 63 || count != 1))
        || (high != 0 && low != high - 1)
        || low > 13
    {
        return Err(input.source_fail(&format!(
            "Invalid progressive parameters Ss={start} Se={end} Ah={high} Al={low}"
        )));
    }
    let tables: Vec<Option<Rc<DerivedHuffman>>> = if start == 0 && high != 0 {
        vec![None; members.len()]
    } else {
        members
            .iter()
            .map(|(_, selector)| {
                Ok::<Option<Rc<DerivedHuffman>>, JpegError>(Some(derive_huffman(
                    input,
                    huffman,
                    if start == 0 {
                        selector >> 4
                    } else {
                        16 + (selector & 15)
                    },
                )?))
            })
            .collect::<Result<Vec<_>, _>>()?
    };
    let mut entropy = Entropy::new(input);
    let eob = &mut 0usize;
    read_progressive_inner(
        &mut entropy,
        scan_header,
        frame,
        tables,
        restart_interval,
        start,
        end,
        high,
        low,
        eob,
    )
}

#[allow(clippy::too_many_arguments)]
fn read_progressive_inner(
    entropy: &mut Entropy,
    scan_header: &ScanHeader,
    frame: &mut Frame,
    tables: Vec<Option<Rc<DerivedHuffman>>>,
    restart_interval: usize,
    start: usize,
    end: usize,
    high: usize,
    low: usize,
    eob: &mut usize,
) -> Result<(), JpegError> {
    let count = scan_header.members.len();
    let mut members: Vec<(usize, u8)> = Vec::new();
    for (id, selector) in &scan_header.members {
        let index = frame
            .components
            .iter()
            .position(|component| component.id == *id)
            .unwrap();
        members.push((index, *selector));
    }
    for (index, _) in &members {
        let state = frame.components[*index].progression.as_ref().unwrap();
        if start > 0 && state.bits[0] < 0 {
            entropy.input.warnings.emit(format!(
                "Inconsistent progression sequence for component {index} coefficient 0"
            ));
        }
        for coefficient in start..=end {
            let previous = state.bits[coefficient];
            if high != if previous < 0 { 0 } else { previous as usize } {
                entropy.input.warnings.emit(format!("Inconsistent progression sequence for component {index} coefficient {coefficient}"));
            }
        }
    }
    for (index, _) in &members {
        for coefficient in start..=end {
            frame.components[*index].progression.as_mut().unwrap().bits[coefficient] = low as i8;
        }
    }
    struct ScanState {
        component: usize,
        prediction_dc: i32,
        table: Option<Rc<DerivedHuffman>>,
    }
    let _ = &tables;
    let mut scans: Vec<ScanState> = Vec::new();
    for ((index, _), table) in members.iter().zip(tables.into_iter()) {
        scans.push(ScanState {
            component: *index,
            prediction_dc: 0,
            table,
        });
    }
    let single_component = if count == 1 {
        Some(scans[0].component)
    } else {
        None
    };
    let columns = if let Some(component_index) = single_component {
        frame.components[component_index].width.div_ceil(8)
    } else {
        frame.columns
    };
    let rows = if let Some(component_index) = single_component {
        frame.components[component_index].height.div_ceil(8)
    } else {
        frame.rows
    };
    let mut restart = 0usize;
    for mcu in 0..columns * rows {
        if restart_interval != 0 && mcu > 0 && mcu % restart_interval == 0 {
            entropy.restart(restart)?;
            restart = (restart + 1) & 7;
            *eob = 0;
            for scan in &mut scans {
                scan.prediction_dc = 0;
            }
        }
        let column = mcu % columns;
        let row = mcu / columns;
        for scan in &mut scans {
            let component = &frame.components[scan.component];
            let h = if single_component.is_none() {
                component.h
            } else {
                1
            };
            let v = if single_component.is_none() {
                component.v
            } else {
                1
            };
            let stride_blocks = component.stride / 8;
            for y in 0..v {
                for x in 0..h {
                    let offset = ((row * v + y) * stride_blocks + column * h + x) * 64;
                    if start == 0 && high != 0 {
                        // DC refinement: flip an existing DC prediction bit.
                        if entropy.bits(1)? != 0 {
                            let state = frame.components[scan.component]
                                .progression
                                .as_mut()
                                .unwrap();
                            state.coefficients[offset] |= 1 << low;
                        }
                    } else if start == 0 {
                        let table = scan.table.as_ref().unwrap();
                        let dc_size = entropy.symbol(table)? as usize;
                        scan.prediction_dc =
                            scan.prediction_dc.wrapping_add(entropy.signed(dc_size)?);
                        let state = frame.components[scan.component]
                            .progression
                            .as_mut()
                            .unwrap();
                        state.coefficients[offset] = (scan.prediction_dc << low) as i16;
                    } else if high == 0 {
                        let table = scan.table.as_ref().unwrap().clone();
                        let state = frame.components[scan.component]
                            .progression
                            .as_mut()
                            .unwrap();
                        progressive_ac_first(
                            entropy,
                            &table,
                            &mut state.coefficients,
                            offset,
                            start,
                            end,
                            low,
                            eob,
                        )?;
                    } else {
                        let table = scan.table.as_ref().unwrap().clone();
                        let state = frame.components[scan.component]
                            .progression
                            .as_mut()
                            .unwrap();
                        progressive_ac_refine(
                            entropy,
                            &table,
                            &mut state.coefficients,
                            offset,
                            start,
                            end,
                            low,
                            eob,
                        )?;
                    }
                }
            }
        }
    }
    entropy.align();
    Ok(())
}

/// jdcoefct.c decompress_smooth_data, applied only to still-zero low-frequency
/// AC values whose bits remain unknown. Neighbors repeat at image edges.
fn smooth_progressive_block(
    component: &Component,
    state: &Progression,
    quantizer: &[u16],
    column: usize,
    row: usize,
    coefficients: &mut [i16],
) {
    let columns = component.width.div_ceil(8);
    let rows = component.height.div_ceil(8);
    let stride_blocks = component.stride / 8;
    let dc = |x: usize, y: usize, state: &Progression| -> i64 {
        state.coefficients[(y.min(rows - 1) * stride_blocks + x.min(columns - 1)) * 64] as i64
    };
    let q00 = quantizer[0] as i64;
    let center = dc(column, row, state);
    let above = dc(column, row.saturating_sub(1), state);
    let below = dc(column, (row + 1).min(rows - 1), state);
    let left = dc(column.saturating_sub(1), row, state);
    let right = dc((column + 1).min(columns - 1), row, state);
    let numerators = [
        36 * q00 * (left - right),
        36 * q00 * (above - below),
        9 * q00 * (above + below - 2 * center),
        5 * q00
            * (dc(column.saturating_sub(1), row.saturating_sub(1), state)
                - dc((column + 1).min(columns - 1), row.saturating_sub(1), state)
                - dc(column.saturating_sub(1), (row + 1).min(rows - 1), state)
                + dc(
                    (column + 1).min(columns - 1),
                    (row + 1).min(rows - 1),
                    state,
                )),
        9 * q00 * (left + right - 2 * center),
    ];
    for index in 1..=5u32 {
        let low = state.bits[index as usize];
        let natural = NATURAL_ORDER[index as usize];
        if low == 0 || coefficients[natural] != 0 {
            continue;
        }
        let quant = quantizer[natural] as i64;
        let numerator = numerators[(index - 1) as usize];
        let mut prediction = (quant * 128 + numerator.abs()) / (quant * 256);
        if low > 0 {
            prediction = prediction.min((1i64 << low) - 1);
        }
        coefficients[natural] = if numerator < 0 {
            -prediction
        } else {
            prediction
        } as i16;
    }
}

fn finish_buffered(input: &mut Input, frame: &mut Frame) -> Result<(), JpegError> {
    let smoothing_safe = frame.progressive
        && frame.components.iter().all(|component| {
            let Some(state) = &component.progression else {
                return false;
            };
            if state.table.is_none() || state.bits[0] < 0 {
                return false;
            }
            let quantizer = &state.table.as_ref().unwrap().0;
            NATURAL_ORDER[..6]
                .iter()
                .all(|index| quantizer[*index] != 0)
        });
    // Clone the rows pass data out; frames are mutated in place afterwards.
    let mut blocks: Vec<(
        usize,
        usize,
        usize,
        Vec<i16>,
        Option<(Vec<u16>, Vec<f32>)>,
        bool,
        Vec<i8>,
    )> = Vec::new();
    for (component_index, component) in frame.components.iter().enumerate() {
        let state = component.progression.as_ref().unwrap();
        let columns = component.width.div_ceil(8);
        let rows = component.height.div_ceil(8);
        let stride_blocks = component.stride / 8;
        for row in 0..rows {
            for column in 0..columns {
                let offset = (row * stride_blocks + column) * 64;
                blocks.push((
                    component_index,
                    column,
                    row,
                    state.coefficients[offset..offset + 64].to_vec(),
                    state.table.clone(),
                    smoothing_safe && state.bits[1..6].iter().any(|low| *low != 0),
                    state.bits.clone(),
                ));
            }
        }
    }
    for (component_index, column, row, mut coefficients, table, smoothing, _bits) in blocks {
        if smoothing {
            if let Some((quantizer, _)) = &table {
                let component = &frame.components[component_index];
                let state = component.progression.as_ref().unwrap();
                let mut smoothed = coefficients.clone();
                smooth_progressive_block(component, state, quantizer, column, row, &mut smoothed);
                coefficients = smoothed;
            }
        }
        // jddctmgr.c leaves multiplier tables zero until the component's first
        // scan latches a quantizer. An omitted component produces neutral samples.
        let multipliers = table
            .as_ref()
            .map(|(_, multipliers)| multipliers.clone())
            .unwrap_or_else(|| vec![0.0f32; 64]);
        let mut block: Vec<f32> = coefficients
            .iter()
            .enumerate()
            .map(|(index, value)| *value as f32 * multipliers[index])
            .collect();
        let mut workspace = vec![0.0f32; 64];
        write_block(
            input,
            &mut frame.components[component_index],
            column,
            row,
            &mut block,
            &mut workspace,
        )?;
    }
    Ok(())
}

fn sample(frame: &Frame, component_index: usize, x: usize, y: usize) -> u8 {
    let component = &frame.components[component_index];
    if let Some(output) = &component.output_samples {
        return output[y * frame.width + x];
    }
    let h = frame.max_h / component.h;
    let v = frame.max_v / component.v;
    let cx = x / h;
    let cy = y / v;
    let center = component.pixels[cy * component.stride + cx] as u32;
    if h != 2 || component.width <= 2 || (v != 1 && v != 2) {
        return center as u8;
    }
    let neighbor_x =
        (cx as i64 + if x % 2 == 0 { -1 } else { 1 }).clamp(0, component.width as i64 - 1) as usize;
    let horizontal = component.pixels[cy * component.stride + neighbor_x] as u32;
    if v == 1 {
        return ((center * 3 + horizontal + if x % 2 == 0 { 1 } else { 2 }) >> 2) as u8;
    }
    let neighbor_y = (cy as i64 + if y % 2 == 0 { -1 } else { 1 })
        .clamp(0, component.height as i64 - 1) as usize;
    let vertical = component.pixels[neighbor_y * component.stride + cx] as u32;
    let diagonal = component.pixels[neighbor_y * component.stride + neighbor_x] as u32;
    ((center * 9 + horizontal * 3 + vertical * 3 + diagonal + if x % 2 == 0 { 8 } else { 7 }) >> 4)
        as u8
}

/// jdapimin.c default_decompress_parms. Unknown Adobe transforms use the
/// component-count-specific YCC fallback; JFIF takes priority for three components.
fn select_color_space(
    frame: &Frame,
    adobe_transform: Option<u8>,
    jfif: bool,
    warnings: &mut Warnings,
) -> ColorSpace {
    if frame.components.len() == 1 {
        return ColorSpace::Grayscale;
    }
    if frame.components.len() != 3 && frame.components.len() != 4 {
        return ColorSpace::Unknown;
    }
    if frame.components.len() == 4 {
        if let Some(transform) = adobe_transform {
            if transform != 0 && transform != 2 {
                warnings.emit(format!("Unknown Adobe color transform code {transform}"));
            }
        }
        return if adobe_transform.is_none() || adobe_transform == Some(0) {
            ColorSpace::Cmyk
        } else {
            ColorSpace::Ycck
        };
    }
    if jfif {
        return ColorSpace::Ycbcr;
    }
    if let Some(transform) = adobe_transform {
        if transform != 0 && transform != 1 {
            warnings.emit(format!("Unknown Adobe color transform code {transform}"));
        }
        return if transform == 0 {
            ColorSpace::Rgb
        } else {
            ColorSpace::Ycbcr
        };
    }
    let components = &frame.components;
    if components[0].id == 82 && components[1].id == 71 && components[2].id == 66 {
        ColorSpace::Rgb
    } else {
        ColorSpace::Ycbcr
    }
}

fn clamp(value: i64) -> u8 {
    value.clamp(0, 255) as u8
}

fn render(input: &Input, frame: &Frame, color_space: ColorSpace) -> Result<JpegImage, JpegError> {
    if frame.components.len() == 2 {
        return Err(
            input.fail("two-component LoadJPG alpha writes exceed the source output allocation")
        );
    }
    let first = 0usize;
    let second = if frame.components.len() > 1 {
        Some(1usize)
    } else {
        None
    };
    let third = if frame.components.len() > 2 {
        Some(2usize)
    } else {
        None
    };
    let mut pixels = vec![0u8; frame.width * frame.height * 4];
    if color_space == ColorSpace::Unknown {
        // null_convert emits N interleaved channels. LoadJPG overwrites alpha
        // in, and the renderer reads, only the first width * height * 4 bytes.
        for index in 0..pixels.len() {
            let pixel = index / frame.components.len();
            let component = index % frame.components.len();
            pixels[index] = if index % 4 == 3 {
                255
            } else {
                sample(frame, component, pixel % frame.width, pixel / frame.width)
            };
        }
        return Ok(JpegImage {
            width: frame.width,
            height: frame.height,
            pixels,
        });
    }
    for y in 0..frame.height {
        for x in 0..frame.width {
            let offset = (y * frame.width + x) * 4;
            let a = sample(frame, first, x, y) as i64;
            if second.is_none() || third.is_none() {
                pixels[offset] = a as u8;
                pixels[offset + 1] = a as u8;
                pixels[offset + 2] = a as u8;
            } else {
                let b = sample(frame, second.unwrap(), x, y) as i64;
                let c = sample(frame, third.unwrap(), x, y) as i64;
                if color_space == ColorSpace::Rgb || color_space == ColorSpace::Cmyk {
                    pixels[offset] = a as u8;
                    pixels[offset + 1] = b as u8;
                    pixels[offset + 2] = c as u8;
                } else {
                    let red = a + descale2(91881 * (c - 128), 16);
                    let green = a + descale2(-22554 * (b - 128) - 46802 * (c - 128), 16);
                    let blue = a + descale2(116130 * (b - 128), 16);
                    pixels[offset] = clamp(if color_space == ColorSpace::Ycck {
                        255 - red
                    } else {
                        red
                    });
                    pixels[offset + 1] = clamp(if color_space == ColorSpace::Ycck {
                        255 - green
                    } else {
                        green
                    });
                    pixels[offset + 2] = clamp(if color_space == ColorSpace::Ycck {
                        255 - blue
                    } else {
                        blue
                    });
                }
            }
            // LoadJPG overwrites the fourth output byte, including CMYK's decoded K.
            pixels[offset + 3] = 255;
        }
    }
    Ok(JpegImage {
        width: frame.width,
        height: frame.height,
        pixels,
    })
}

enum DecodeState {
    Header(FrameHeader),
    Ready {
        frame: Frame,
        color_space: ColorSpace,
        multiple_scans: bool,
    },
}

/// Decode top-to-bottom opaque renderer pixels; CMYK/YCCK retain Quake's CMY channels.
pub fn decode_jpeg(
    bytes: &[u8],
    source: &str,
    print: impl FnMut(String) + 'static,
) -> Result<JpegImage, JpegError> {
    let mut input = Input::new(
        bytes,
        source,
        Warnings::new(Rc::new(RefCell::new(
            Box::new(print) as Box<dyn FnMut(String) + 'static>
        ))),
    );
    let first = input.byte()?;
    let second = input.byte()?;
    if first != 255 || second != 216 {
        return Err(input.source_fail(&format!(
            "Not a JPEG file: starts with 0x{first:02x} 0x{second:02x}"
        )));
    }
    let mut quantizers: HashMap<usize, Vec<u16>> = HashMap::new();
    let mut huffman: HashMap<u8, HuffmanTable> = HashMap::new();
    let mut state: Option<DecodeState> = None;
    let mut restart_interval = 0usize;
    let mut adobe_transform: Option<u8> = None;
    let mut jfif = false;
    loop {
        let marker = input.marker()?;
        if marker == 217 {
            let Some(state_inner) = state else {
                return Err(input.source_fail("JPEG datastream contains no image"));
            };
            match state_inner {
                DecodeState::Header(_) => {
                    return Err(input.source_fail("Invalid JPEG file structure: missing SOS marker"))
                }
                DecodeState::Ready {
                    mut frame,
                    color_space,
                    multiple_scans,
                } => {
                    if multiple_scans {
                        finish_buffered(&mut input, &mut frame)?;
                    }
                    return render(&input, &frame, color_space);
                }
            }
        }
        if marker == 216 {
            return Err(input.source_fail("Invalid JPEG file structure: two SOI markers"));
        }
        if marker == 1 || (208..=215).contains(&marker) {
            continue;
        }
        if [195, 197, 198, 199, 200, 203, 205, 206, 207].contains(&marker) {
            return Err(input.source_fail(&format!(
                "Unsupported JPEG process: SOF type 0x{marker:02x}"
            )));
        }
        if marker == 218 && state.is_none() {
            return Err(input.source_fail("Invalid JPEG file structure: SOS before SOF"));
        }
        if ![192, 193, 194, 196, 201, 202, 204, 218, 219, 220, 221, 254].contains(&marker)
            && !(224..=239).contains(&marker)
        {
            return Err(input.source_fail(&format!("Unsupported marker type 0x{marker:02x}")));
        }
        match marker {
            219 => read_quantizers(&mut input, &mut quantizers)?,
            196 => read_huffman(&mut input, &mut huffman)?,
            204 => read_arithmetic_tables(&mut input)?,
            192 | 193 | 194 | 201 | 202 => {
                let header = read_frame(
                    &mut input,
                    marker == 194 || marker == 202,
                    marker == 201 || marker == 202,
                    state.is_some(),
                )?;
                state = Some(DecodeState::Header(header));
            }
            221 => {
                if input.word()? != 4 {
                    return Err(input.source_fail("Bogus marker length"));
                }
                restart_interval = input.word()? as usize;
            }
            218 => {
                let scan_header = {
                    let ids: Vec<u8> = match &state {
                        Some(DecodeState::Header(header)) => {
                            header.components.iter().map(|(id, _, _, _)| *id).collect()
                        }
                        Some(DecodeState::Ready { frame, .. }) => frame
                            .components
                            .iter()
                            .map(|component| component.id)
                            .collect(),
                        None => Vec::new(),
                    };
                    input.scans += 1;
                    if input.scans > 256 {
                        return Err(input.source_fail("Too many scans"));
                    }
                    read_scan_header(&mut input, &ids)?
                };
                if let Some(DecodeState::Ready {
                    multiple_scans: false,
                    ..
                }) = state
                {
                    return Err(input.source_fail("Didn't expect more than one scan"));
                }
                if let Some(DecodeState::Header(header)) = state.take() {
                    let multiple_scans =
                        header.progressive || scan_header.members.len() < header.components.len();
                    let frame = prepare_frame(&input, &header, multiple_scans)?;
                    let color_space =
                        select_color_space(&frame, adobe_transform, jfif, &mut input.warnings);
                    for component in &frame.components {
                        if frame.max_h % component.h != 0 || frame.max_v % component.v != 0 {
                            return Err(
                                input.source_fail("Fractional sampling not implemented yet")
                            );
                        }
                    }
                    if header.arithmetic {
                        return Err(input.source_fail(
                            "Sorry, there are legal restrictions on arithmetic coding",
                        ));
                    }
                    state = Some(DecodeState::Ready {
                        frame,
                        color_space,
                        multiple_scans,
                    });
                }
                let Some(DecodeState::Ready {
                    frame,
                    color_space,
                    multiple_scans,
                }) = state.as_mut()
                else {
                    return Err(
                        input.fail("scan output uses an uninitialized source component pointer")
                    );
                };
                if frame.progressive {
                    read_progressive_scan(
                        &mut input,
                        &scan_header,
                        frame,
                        &quantizers,
                        &mut huffman,
                        restart_interval,
                    )?;
                } else {
                    let buffered = *multiple_scans;
                    let space = *color_space;
                    read_scan(
                        &mut input,
                        &scan_header,
                        frame,
                        &quantizers,
                        &mut huffman,
                        restart_interval,
                        buffered,
                        space,
                    )?;
                }
            }
            224 => {
                if read_jfif(&mut input)? {
                    jfif = true;
                }
            }
            238 => {
                if let Some(transform) = read_adobe(&mut input)? {
                    adobe_transform = Some(transform);
                }
            }
            _ => {
                // skip_variable handles COM, other APP markers and DNL (which never
                // replaces SOF dimensions). Negative skip lengths consume nothing.
                let length = input.word()? as i64 - 2;
                input.skip(length)?;
            }
        }
    }
}

#[cfg(test)]
mod tests;

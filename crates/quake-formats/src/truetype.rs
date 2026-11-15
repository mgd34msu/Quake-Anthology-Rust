// SPDX-License-Identifier: GPL-2.0-or-later
//! TrueType/sfnt front tables.
//! Port of the metrics + cmap halves of `src/text/truetype.ts`
//! (`readSfntDirectory`, cmap format 4/12, head/hhea/maxp/hmtx).
//! Outline parsing (glyf/CFF) and rasterization stay staged.

use std::collections::BTreeMap;

/// `TableRecord` in `src/text/truetype.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableRecord {
    pub offset: usize,
    pub length: usize,
}

fn read_u16(buf: &[u8], offset: usize) -> u16 {
    buf.get(offset..offset + 2).map_or(0, |bytes| u16::from_be_bytes(bytes.try_into().unwrap()))
}

fn read_i16(buf: &[u8], offset: usize) -> i16 {
    buf.get(offset..offset + 2).map_or(0, |bytes| i16::from_be_bytes(bytes.try_into().unwrap()))
}

fn read_u32(buf: &[u8], offset: usize) -> u32 {
    buf.get(offset..offset + 4).map_or(0, |bytes| u32::from_be_bytes(bytes.try_into().unwrap()))
}

fn read_tag(buf: &[u8], offset: usize) -> String {
    String::from_utf8_lossy(&buf[offset..offset + 4]).into_owned()
}

/// `readSfntDirectory`.
pub fn read_sfnt_directory(buf: &[u8]) -> Option<BTreeMap<String, TableRecord>> {
    if buf.len() < 12 {
        return None;
    }
    let version_num = read_u32(buf, 0);
    let tag = read_tag(buf, 0);
    if version_num != 0x0001_0000 && tag != "OTTO" && tag != "true" && version_num != 0x7472_7565 {
        return None;
    }
    let num_tables = read_u16(buf, 4) as usize;
    let mut tables = BTreeMap::new();
    let mut off = 12;
    for _ in 0..num_tables {
        if off + 16 > buf.len() {
            return None;
        }
        let record_tag = read_tag(buf, off);
        let t_off = read_u32(buf, off + 8) as usize;
        let t_len = read_u32(buf, off + 12) as usize;
        if t_off.checked_add(t_len).map_or(true, |end| end > buf.len()) {
            return None;
        }
        tables.insert(record_tag, TableRecord { offset: t_off, length: t_len });
        off += 16;
    }
    Some(tables)
}

/// `cmapFormat4Lookup`.
pub fn cmap_format4_lookup(buf: &[u8], subtable_offset: usize, codepoint: u32) -> u32 {
    if codepoint > 0xffff {
        return 0;
    }
    let seg_count_x2 = read_u16(buf, subtable_offset + 6) as usize;
    let seg_count = seg_count_x2 / 2;
    let end_codes_off = subtable_offset + 14;
    let start_codes_off = end_codes_off + seg_count_x2 + 2;
    let id_delta_off = start_codes_off + seg_count_x2;
    let id_range_off = id_delta_off + seg_count_x2;
    for i in 0..seg_count {
        let end_code = read_u16(buf, end_codes_off + i * 2) as u32;
        if codepoint > end_code {
            continue;
        }
        let start_code = read_u16(buf, start_codes_off + i * 2) as u32;
        if codepoint < start_code {
            return 0;
        }
        let id_delta = read_i16(buf, id_delta_off + i * 2) as i64;
        let id_range_offset = read_u16(buf, id_range_off + i * 2) as usize;
        if id_range_offset == 0 {
            return ((codepoint as i64 + id_delta) & 0xffff) as u32;
        }
        let glyph_index_addr = id_range_off + i * 2 + id_range_offset + ((codepoint - start_code) as usize) * 2;
        let glyph = read_u16(buf, glyph_index_addr) as u32;
        if glyph == 0 {
            return 0;
        }
        return (glyph as i64 + id_delta) as u32 & 0xffff;
    }
    0
}

/// `cmapFormat12Lookup`.
pub fn cmap_format12_lookup(buf: &[u8], subtable_offset: usize, codepoint: u32) -> u32 {
    let num_groups = read_u32(buf, subtable_offset + 12) as usize;
    let groups_off = subtable_offset + 16;
    let mut lo = 0usize;
    let mut hi = num_groups as i64 - 1;
    while (lo as i64) <= hi {
        let mid = ((lo as i64 + hi) >> 1) as usize;
        let base = groups_off + mid * 12;
        let start_char = read_u32(buf, base);
        let end_char = read_u32(buf, base + 4);
        if codepoint < start_char {
            hi = mid as i64 - 1;
        } else if codepoint > end_char {
            lo = mid + 1;
        } else {
            let start_glyph = read_u32(buf, base + 8);
            return start_glyph + (codepoint - start_char);
        }
    }
    0
}

/// Selected cmap subtable (`selectCmapSubtable`): `(offset, format)`.
pub fn select_cmap_subtable(buf: &[u8], cmap_offset: usize) -> Option<(usize, u16)> {
    let num_tables = read_u16(buf, cmap_offset + 2) as usize;
    let mut best: Option<(usize, u16, i64)> = None;
    for i in 0..num_tables {
        let record = cmap_offset + 4 + i * 8;
        let platform_id = read_u16(buf, record);
        let encoding_id = read_u16(buf, record + 2);
        let sub_offset = cmap_offset + read_u32(buf, record + 4) as usize;
        let format = read_u16(buf, sub_offset);
        let score = if format == 12 && ((platform_id == 3 && encoding_id == 10) || (platform_id == 0 && (encoding_id == 4 || encoding_id == 6))) {
            100
        } else if format == 12 {
            90
        } else if format == 4 && ((platform_id == 3 && encoding_id == 1) || platform_id == 0) {
            80
        } else if format == 4 {
            70
        } else {
            -1
        };
        if score > best.map_or(-1, |(_, _, best_score)| best_score) {
            best = Some((sub_offset, format, score));
        }
    }
    best.map(|(offset, format, _)| (offset, format))
}

/// `cmapLookup` with the selected subtable.
pub fn cmap_lookup(buf: &[u8], subtable: (usize, u16), codepoint: u32) -> u32 {
    match subtable.1 {
        12 => cmap_format12_lookup(buf, subtable.0, codepoint),
        4 => cmap_format4_lookup(buf, subtable.0, codepoint),
        _ => 0,
    }
}

/// Front-table metrics (`head`/`hhea`/`maxp`/`hmtx`).
#[derive(Clone, Debug, PartialEq)]
pub struct SfntMetrics {
    pub units_per_em: u16,
    pub ascent: i16,
    pub descent: i16,
    pub line_gap: i16,
    pub num_glyphs: u16,
    pub advance_widths: Vec<u16>,
}

/// `parseFont` metrics + advance widths (`head`/`hhea`/`maxp`/`hmtx`).
pub fn parse_metrics(buf: &[u8]) -> Result<SfntMetrics, String> {
    let tables = read_sfnt_directory(buf).ok_or("not a recognized sfnt file (bad signature)")?;
    let head = tables.get("head").ok_or("missing a required table (head/hhea/maxp/hmtx/cmap)")?;
    let hhea = tables.get("hhea").ok_or("missing a required table (head/hhea/maxp/hmtx/cmap)")?;
    let maxp = tables.get("maxp").ok_or("missing a required table (head/hhea/maxp/hmtx/cmap)")?;
    let hmtx = tables.get("hmtx").ok_or("missing a required table (head/hhea/maxp/hmtx/cmap)")?;
    if head.length < 54 {
        return Err("head table too short".to_string());
    }
    if hhea.length < 36 {
        return Err("hhea table too short".to_string());
    }
    if maxp.length < 6 {
        return Err("maxp table too short".to_string());
    }
    let units_per_em = read_u16(buf, head.offset + 18);
    if units_per_em == 0 {
        return Err("invalid unitsPerEm".to_string());
    }
    let num_glyphs = read_u16(buf, maxp.offset + 4);
    let number_of_h_metrics = read_u16(buf, hhea.offset + 34) as usize;
    if number_of_h_metrics < 1
        || number_of_h_metrics > num_glyphs as usize
        || hmtx.length < number_of_h_metrics * 4 + (num_glyphs as usize - number_of_h_metrics) * 2
    {
        return Err("invalid horizontal metrics".to_string());
    }
    let mut advance_widths = vec![0u16; num_glyphs as usize];
    let mut h_off = hmtx.offset;
    let mut last_advance = 0u16;
    for glyph in 0..num_glyphs as usize {
        if glyph < number_of_h_metrics {
            last_advance = read_u16(buf, h_off);
            h_off += 4;
        }
        advance_widths[glyph] = last_advance;
    }
    Ok(SfntMetrics {
        units_per_em,
        ascent: read_i16(buf, hhea.offset + 4),
        descent: read_i16(buf, hhea.offset + 6),
        line_gap: read_i16(buf, hhea.offset + 8),
        num_glyphs,
        advance_widths,
    })
}

/// `RawPoint` in `src/text/truetype.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawPoint {
    pub x: f64,
    pub y: f64,
    pub on_curve: bool,
}

/// `FlattenedContourT`: array of points.
pub type FlattenedContour = Vec<RawPoint>;

/// `readLoca`.
pub fn read_loca(buf: &[u8], offset: usize, num_glyphs: usize, index_to_loc_format: i16) -> Vec<u32> {
    let mut out = vec![0u32; num_glyphs + 1];
    for i in 0..=num_glyphs {
        out[i] = if index_to_loc_format == 0 {
            read_u16(buf, offset + i * 2) as u32 * 2
        } else {
            read_u32(buf, offset + i * 4)
        };
    }
    out
}

/// `parseSimpleGlyph`: raw points per contour.
pub fn parse_simple_glyph(buf: &[u8], off: usize, num_contours: usize) -> Vec<Vec<RawPoint>> {
    let mut p = off;
    let mut end_pts = Vec::new();
    for _ in 0..num_contours {
        end_pts.push(read_u16(buf, p) as usize);
        p += 2;
    }
    let num_points = if num_contours > 0 { end_pts[num_contours - 1] + 1 } else { 0 };
    let instruction_length = read_u16(buf, p) as usize;
    p += 2 + instruction_length;
    let mut flags: Vec<u8> = Vec::new();
    while flags.len() < num_points {
        let f = buf.get(p).copied().unwrap_or(0);
        p += 1;
        flags.push(f);
        if f & 0x08 != 0 {
            let mut repeat = buf.get(p).copied().unwrap_or(0);
            p += 1;
            while repeat > 0 && flags.len() < num_points {
                flags.push(f);
                repeat -= 1;
            }
        }
    }
    let mut xs = Vec::new();
    let mut x = 0i64;
    for i in 0..num_points {
        let f = flags[i];
        if f & 0x02 != 0 {
            let dx = buf.get(p).copied().unwrap_or(0) as i64;
            p += 1;
            x += if f & 0x10 != 0 { dx } else { -dx };
        } else if f & 0x10 == 0 {
            x += read_i16(buf, p) as i64;
            p += 2;
        }
        xs.push(x);
    }
    let mut ys = Vec::new();
    let mut y = 0i64;
    for i in 0..num_points {
        let f = flags[i];
        if f & 0x04 != 0 {
            let dy = buf.get(p).copied().unwrap_or(0) as i64;
            p += 1;
            y += if f & 0x20 != 0 { dy } else { -dy };
        } else if f & 0x20 == 0 {
            y += read_i16(buf, p) as i64;
            p += 2;
        }
        ys.push(y);
    }
    let mut contours = Vec::new();
    let mut start = 0usize;
    for &end in &end_pts {
        let mut points = Vec::new();
        for i in start..=end {
            points.push(RawPoint {
                x: xs[i] as f64,
                y: ys[i] as f64,
                on_curve: flags[i] & 0x01 != 0,
            });
        }
        contours.push(points);
        start = end + 1;
    }
    contours
}

const ARG_1_AND_2_ARE_WORDS: u16 = 0x0001;
const ARGS_ARE_XY_VALUES: u16 = 0x0002;
const WE_HAVE_A_SCALE: u16 = 0x0008;
const MORE_COMPONENTS: u16 = 0x0020;
const WE_HAVE_AN_X_AND_Y_SCALE: u16 = 0x0040;
const WE_HAVE_A_TWO_BY_TWO: u16 = 0x0080;

/// `parseCompositeGlyph`: resolve sub-glyphs via `resolve(gid, depth)`.
pub fn parse_composite_glyph(
    buf: &[u8],
    off: usize,
    resolve: &dyn Fn(usize, usize) -> Vec<Vec<RawPoint>>,
    depth: usize,
) -> Vec<Vec<RawPoint>> {
    let mut p = off;
    let mut contours = Vec::new();
    loop {
        let flags = read_u16(buf, p);
        p += 2;
        let glyph_index = read_u16(buf, p) as usize;
        p += 2;
        let (mut dx, mut dy) = (0f64, 0f64);
        if flags & ARG_1_AND_2_ARE_WORDS != 0 {
            let a1 = read_i16(buf, p) as f64;
            let a2 = read_i16(buf, p + 2) as f64;
            p += 4;
            if flags & ARGS_ARE_XY_VALUES != 0 {
                dx = a1;
                dy = a2;
            }
        } else {
            let a1 = buf.get(p).map_or(0i8, |b| *b as i8) as f64;
            let a2 = buf.get(p + 1).map_or(0i8, |b| *b as i8) as f64;
            p += 2;
            if flags & ARGS_ARE_XY_VALUES != 0 {
                dx = a1;
                dy = a2;
            }
        }
        let (mut a, mut b, mut c, mut d) = (1f64, 0f64, 0f64, 1f64);
        if flags & WE_HAVE_A_SCALE != 0 {
            a = read_i16(buf, p) as f64 / 16384.0;
            d = a;
            p += 2;
        } else if flags & WE_HAVE_AN_X_AND_Y_SCALE != 0 {
            a = read_i16(buf, p) as f64 / 16384.0;
            d = read_i16(buf, p + 2) as f64 / 16384.0;
            p += 4;
        } else if flags & WE_HAVE_A_TWO_BY_TWO != 0 {
            a = read_i16(buf, p) as f64 / 16384.0;
            b = read_i16(buf, p + 2) as f64 / 16384.0;
            c = read_i16(buf, p + 4) as f64 / 16384.0;
            d = read_i16(buf, p + 6) as f64 / 16384.0;
            p += 8;
        }
        if depth < 8 {
            for contour in resolve(glyph_index, depth + 1) {
                contours.push(
                    contour
                        .iter()
                        .map(|point| RawPoint {
                            x: a * point.x + c * point.y + dx,
                            y: b * point.x + d * point.y + dy,
                            on_curve: point.on_curve,
                        })
                        .collect(),
                );
            }
        }
        if flags & MORE_COMPONENTS == 0 {
            break;
        }
    }
    contours
}

/// `flattenQuadSegment`: 8-segment quadratic flattening.
pub fn flatten_quad_segment(p0: RawPoint, control: RawPoint, p1: RawPoint, out: &mut Vec<RawPoint>) {
    let segments = 8;
    for step in 1..=segments {
        let t = step as f64 / segments as f64;
        let mt = 1.0 - t;
        out.push(RawPoint {
            x: mt * mt * p0.x + 2.0 * mt * t * control.x + t * t * p1.x,
            y: mt * mt * p0.y + 2.0 * mt * t * control.y + t * t * p1.y,
            on_curve: true,
        });
    }
}

/// `flattenQuadraticContour`.
pub fn flatten_quadratic_contour(raw_points: &[RawPoint]) -> FlattenedContour {
    let n = raw_points.len();
    if n < 2 {
        return Vec::new();
    }
    let mut expanded: Vec<RawPoint> = Vec::new();
    for i in 0..n {
        let current = raw_points[i];
        let next = raw_points[(i + 1) % n];
        expanded.push(current);
        if !current.on_curve && !next.on_curve {
            expanded.push(RawPoint {
                x: (current.x + next.x) / 2.0,
                y: (current.y + next.y) / 2.0,
                on_curve: true,
            });
        }
    }
    let Some(start_idx) = expanded.iter().position(|point| point.on_curve) else {
        return Vec::new();
    };
    let mut ring = expanded[start_idx..].to_vec();
    ring.extend_from_slice(&expanded[..start_idx]);
    let m = ring.len();
    let mut out = vec![ring[0]];
    let mut current = ring[0];
    let mut i = 1;
    while i < m {
        let point = ring[i];
        if point.on_curve {
            out.push(point);
            current = point;
            i += 1;
        } else {
            let end = ring[(i + 1) % m];
            flatten_quad_segment(current, point, end, &mut out);
            current = end;
            i += 2;
        }
    }
    out
}

fn byte_at(buf: &[u8], offset: usize) -> u8 {
    buf.get(offset).copied().unwrap_or(0)
}

/// `readCffIndex`.
pub fn read_cff_index(buf: &[u8], pos: usize) -> Result<(Vec<Vec<u8>>, usize), String> {
    let count = read_u16(buf, pos) as usize;
    let mut pos = pos + 2;
    if count == 0 {
        return Ok((Vec::new(), pos));
    }
    let off_size = byte_at(buf, pos) as usize;
    if !(1..=4).contains(&off_size) {
        return Err(format!("Invalid CFF INDEX offset size {off_size}"));
    }
    pos += 1;
    let mut offsets = Vec::new();
    for _ in 0..=count {
        let mut value = 0usize;
        for _ in 0..off_size {
            value = value * 256 + byte_at(buf, pos) as usize;
            pos += 1;
        }
        offsets.push(value);
    }
    let data_start = pos - 1;
    if offsets[0] != 1 {
        return Err("CFF INDEX offsets must start at one".to_string());
    }
    let mut items = Vec::new();
    for i in 0..count {
        let start = data_start + offsets[i];
        let end = data_start + offsets[i + 1];
        if end < start || end > buf.len() {
            return Err("CFF INDEX item exceeds table bounds".to_string());
        }
        items.push(buf[start..end].to_vec());
    }
    Ok((items, data_start + offsets[count]))
}

/// `readInt16BE` / `readInt32BE` / `subrBias`.
fn read_int16_be(buf: &[u8], pos: usize) -> i64 {
    read_i16(buf, pos) as i64
}

fn read_int32_be(buf: &[u8], pos: usize) -> i64 {
    ((byte_at(buf, pos) as u32) << 24
        | (byte_at(buf, pos + 1) as u32) << 16
        | (byte_at(buf, pos + 2) as u32) << 8
        | byte_at(buf, pos + 3) as u32) as i32 as i64
}

fn subr_bias(count: usize) -> i64 {
    if count < 1240 {
        107
    } else if count < 33900 {
        1131
    } else {
        32768
    }
}

/// `parseCffDict`.
pub fn parse_cff_dict(b: &[u8]) -> std::collections::BTreeMap<i64, Vec<i64>> {
    let mut dict = std::collections::BTreeMap::new();
    let mut operands: Vec<i64> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let b0 = b[i];
        if b0 <= 21 {
            let op = if b0 == 12 {
                let op = 1200 + byte_at(b, i + 1) as i64;
                i += 2;
                op
            } else {
                i += 1;
                b0 as i64
            };
            dict.insert(op, operands);
            operands = Vec::new();
        } else if b0 == 28 {
            operands.push(read_int16_be(b, i + 1));
            i += 3;
        } else if b0 == 29 {
            operands.push(read_int32_be(b, i + 1));
            i += 5;
        } else if b0 == 30 {
            i += 1;
            let mut done = false;
            while !done && i < b.len() {
                let byte = b[i];
                i += 1;
                if byte >> 4 == 0xf || byte & 0xf == 0xf {
                    done = true;
                }
            }
            operands.push(0);
        } else if (32..=246).contains(&b0) {
            operands.push(b0 as i64 - 139);
            i += 1;
        } else if (247..=250).contains(&b0) {
            operands.push((b0 as i64 - 247) * 256 + byte_at(b, i + 1) as i64 + 108);
            i += 2;
        } else if (251..=254).contains(&b0) {
            operands.push(-(b0 as i64 - 251) * 256 - byte_at(b, i + 1) as i64 - 108);
            i += 2;
        } else {
            i += 1;
        }
    }
    dict
}

type CffDict = std::collections::BTreeMap<i64, Vec<i64>>;

fn private_entry_of(dict: &CffDict) -> Option<(usize, usize)> {
    let entry = dict.get(&18)?;
    if entry.len() != 2 {
        return None;
    }
    Some((entry[0] as usize, entry[1] as usize))
}

fn parse_private_and_local_subrs(
    buf: &[u8],
    size_offset: Option<(usize, usize)>,
) -> (Vec<Vec<u8>>, i64) {
    let Some((size, offset)) = size_offset else {
        return (Vec::new(), subr_bias(0));
    };
    let end = (offset + size).min(buf.len());
    let priv_dict = parse_cff_dict(&buf[offset..end]);
    let Some(relative) = priv_dict.get(&19) else {
        return (Vec::new(), subr_bias(0));
    };
    if relative.is_empty() {
        return (Vec::new(), subr_bias(0));
    }
    match read_cff_index(buf, offset + relative[0] as usize) {
        Ok((items, _)) => {
            let bias = subr_bias(items.len());
            (items, bias)
        }
        Err(_) => (Vec::new(), subr_bias(0)),
    }
}

fn parse_fd_select(buf: &[u8], offset: usize, num_glyphs: usize) -> Vec<u8> {
    let mut result = vec![0u8; num_glyphs];
    let format = byte_at(buf, offset);
    if format == 0 {
        for i in 0..num_glyphs {
            result[i] = byte_at(buf, offset + 1 + i);
        }
    } else if format == 3 {
        let n_ranges = read_u16(buf, offset + 1) as usize;
        let mut p = offset + 3;
        let mut prev_first = read_u16(buf, p) as usize;
        let mut prev_fd = byte_at(buf, p + 2);
        p += 3;
        for _ in 1..n_ranges {
            let first = read_u16(buf, p) as usize;
            let fd = byte_at(buf, p + 2);
            for glyph in prev_first..first.min(num_glyphs) {
                result[glyph] = prev_fd;
            }
            prev_first = first;
            prev_fd = fd;
            p += 3;
        }
        let sentinel = read_u16(buf, p) as usize;
        for glyph in prev_first..sentinel.min(num_glyphs) {
            result[glyph] = prev_fd;
        }
    }
    result
}

/// `CffFont` in `src/text/truetype.ts`.
#[derive(Clone, Debug)]
pub struct CffFont {
    pub char_strings: Vec<Vec<u8>>,
    pub global_subrs: Vec<Vec<u8>>,
    pub global_bias: i64,
    pub is_cid: bool,
    pub default_local_subrs: Vec<Vec<u8>>,
    pub default_local_bias: i64,
    pub fd_local_subrs: Vec<Vec<Vec<u8>>>,
    pub fd_local_bias: Vec<i64>,
    pub fd_select: Option<Vec<u8>>,
}

/// `parseCFF`.
pub fn parse_cff(buf: &[u8]) -> Result<CffFont, String> {
    if buf.len() < 4 {
        return Err("malformed CFF table".to_string());
    }
    let hdr_size = byte_at(buf, 2) as usize;
    let mut pos = hdr_size;
    let (_, end) = read_cff_index(buf, pos)?;
    pos = end;
    let (top_dict_items, end) = read_cff_index(buf, pos)?;
    pos = end;
    let (_, end) = read_cff_index(buf, pos)?;
    pos = end;
    let (global_subrs, _) = read_cff_index(buf, pos)?;
    if top_dict_items.is_empty() {
        return Err("malformed CFF table".to_string());
    }
    let top_dict = parse_cff_dict(&top_dict_items[0]);
    let Some(char_strings_offset) = top_dict.get(&17) else {
        return Err("malformed CFF table".to_string());
    };
    if char_strings_offset.is_empty() {
        return Err("malformed CFF table".to_string());
    }
    let (char_strings, _) = read_cff_index(buf, char_strings_offset[0] as usize)?;
    let is_cid = top_dict.contains_key(&1230);
    let global_bias = subr_bias(global_subrs.len());
    let (default_local_subrs, default_local_bias) =
        parse_private_and_local_subrs(buf, private_entry_of(&top_dict));
    let mut fd_local_subrs = Vec::new();
    let mut fd_local_bias = Vec::new();
    let mut fd_select = None;
    if is_cid {
        if let Some(fd_array_offset) = top_dict.get(&1236) {
            if !fd_array_offset.is_empty() {
                let (fd_array, _) = read_cff_index(buf, fd_array_offset[0] as usize)?;
                for fd_bytes in &fd_array {
                    let fd_dict = parse_cff_dict(fd_bytes);
                    let (subrs, bias) = parse_private_and_local_subrs(buf, private_entry_of(&fd_dict));
                    fd_local_subrs.push(subrs);
                    fd_local_bias.push(bias);
                }
            }
        }
        if let Some(fd_select_offset) = top_dict.get(&1237) {
            if !fd_select_offset.is_empty() {
                fd_select = Some(parse_fd_select(buf, fd_select_offset[0] as usize, char_strings.len()));
            }
        }
    }
    Ok(CffFont {
        char_strings,
        global_subrs,
        global_bias,
        is_cid,
        default_local_subrs,
        default_local_bias,
        fd_local_subrs,
        fd_local_bias,
        fd_select,
    })
}

/// Type2 outline interpreter context (`Type2Context`).
pub struct Type2Context {
    pub x: f64,
    pub y: f64,
    pub contours: Vec<FlattenedContour>,
    pub current: Option<FlattenedContour>,
    pub stack: Vec<f64>,
    pub n_stems: usize,
    pub width_parsed: bool,
    pub budget: i64,
}

impl Type2Context {
    fn new() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            contours: Vec::new(),
            current: None,
            stack: Vec::new(),
            n_stems: 0,
            width_parsed: false,
            budget: 1_000_000,
        }
    }

    fn move_to(&mut self, dx: f64, dy: f64) {
        if let Some(current) = &self.current {
            if !current.is_empty() {
                let finished = self.current.take().unwrap();
                self.contours.push(finished);
            }
        }
        self.x += dx;
        self.y += dy;
        self.current = Some(vec![RawPoint { x: self.x, y: self.y, on_curve: true }]);
    }

    fn line_to(&mut self, dx: f64, dy: f64) {
        self.x += dx;
        self.y += dy;
        if self.current.is_none() {
            self.current = Some(vec![RawPoint { x: self.x, y: self.y, on_curve: true }]);
        } else {
            self.current.as_mut().unwrap().push(RawPoint { x: self.x, y: self.y, on_curve: true });
        }
    }

    fn emit_curve_abs(&mut self, c1x: f64, c1y: f64, c2x: f64, c2y: f64, ex: f64, ey: f64) {
        if self.current.is_none() {
            self.current = Some(vec![RawPoint { x: self.x, y: self.y, on_curve: true }]);
        }
        let (p0x, p0y) = (self.x, self.y);
        let segments = 8;
        for step in 1..=segments {
            let t = step as f64 / segments as f64;
            let mt = 1.0 - t;
            self.current.as_mut().unwrap().push(RawPoint {
                x: mt * mt * mt * p0x + 3.0 * mt * mt * t * c1x + 3.0 * mt * t * t * c2x + t * t * t * ex,
                y: mt * mt * mt * p0y + 3.0 * mt * mt * t * c1y + 3.0 * mt * t * t * c2y + t * t * t * ey,
                on_curve: true,
            });
        }
        self.x = ex;
        self.y = ey;
    }

    fn curve_to(&mut self, dx1: f64, dy1: f64, dx2: f64, dy2: f64, dx3: f64, dy3: f64) {
        let c1x = self.x + dx1;
        let c1y = self.y + dy1;
        let c2x = c1x + dx2;
        let c2y = c1y + dy2;
        self.emit_curve_abs(c1x, c1y, c2x, c2y, c2x + dx3, c2y + dy3);
    }

    fn maybe_take_width(&mut self, has_extra: bool) {
        if self.width_parsed {
            return;
        }
        self.width_parsed = true;
        if has_extra {
            self.stack.remove(0);
        }
    }
}

fn stack_at(stack: &[f64], index: usize) -> f64 {
    stack.get(index).copied().unwrap_or(0.0)
}

fn exec_hflex(ctx: &mut Type2Context, s: &[f64]) {
    let (dx1, dx2, dy2, dx3, dx4, dx5, dx6) = (
        stack_at(s, 0), stack_at(s, 1), stack_at(s, 2), stack_at(s, 3),
        stack_at(s, 4), stack_at(s, 5), stack_at(s, 6),
    );
    let (x0, y0) = (ctx.x, ctx.y);
    let c1x = x0 + dx1;
    let c2x = c1x + dx2;
    let c2y = y0 + dy2;
    let p1x = c2x + dx3;
    ctx.emit_curve_abs(c1x, y0, c2x, c2y, p1x, c2y);
    let c3x = p1x + dx4;
    let c4x = c3x + dx5;
    ctx.emit_curve_abs(c3x, c2y, c4x, c2y, c4x + dx6, y0);
}

fn exec_flex(ctx: &mut Type2Context, s: &[f64]) {
    let (dx1, dy1, dx2, dy2, dx3, dy3, dx4, dy4, dx5, dy5, dx6, dy6) = (
        stack_at(s, 0), stack_at(s, 1), stack_at(s, 2), stack_at(s, 3),
        stack_at(s, 4), stack_at(s, 5), stack_at(s, 6), stack_at(s, 7),
        stack_at(s, 8), stack_at(s, 9), stack_at(s, 10), stack_at(s, 11),
    );
    ctx.curve_to(dx1, dy1, dx2, dy2, dx3, dy3);
    ctx.curve_to(dx4, dy4, dx5, dy5, dx6, dy6);
}

fn exec_hflex1(ctx: &mut Type2Context, s: &[f64]) {
    let (dx1, dy1, dx2, dy2, dx3, dx4, dx5, dy5, dx6) = (
        stack_at(s, 0), stack_at(s, 1), stack_at(s, 2), stack_at(s, 3),
        stack_at(s, 4), stack_at(s, 5), stack_at(s, 6), stack_at(s, 7), stack_at(s, 8),
    );
    let (x0, y0) = (ctx.x, ctx.y);
    let c1x = x0 + dx1;
    let c1y = y0 + dy1;
    let c2x = c1x + dx2;
    let c2y = c1y + dy2;
    let p1x = c2x + dx3;
    ctx.emit_curve_abs(c1x, c1y, c2x, c2y, p1x, c2y);
    let c3x = p1x + dx4;
    let c4x = c3x + dx5;
    let c4y = c2y + dy5;
    ctx.emit_curve_abs(c3x, c2y, c4x, c4y, c4x + dx6, y0);
}

fn exec_flex1(ctx: &mut Type2Context, s: &[f64]) {
    let (dx1, dy1, dx2, dy2, dx3, dy3, dx4, dy4, dx5, dy5, d6) = (
        stack_at(s, 0), stack_at(s, 1), stack_at(s, 2), stack_at(s, 3),
        stack_at(s, 4), stack_at(s, 5), stack_at(s, 6), stack_at(s, 7),
        stack_at(s, 8), stack_at(s, 9), stack_at(s, 10),
    );
    let (x0, y0) = (ctx.x, ctx.y);
    let c1x = x0 + dx1;
    let c1y = y0 + dy1;
    let c2x = c1x + dx2;
    let c2y = c1y + dy2;
    let p1x = c2x + dx3;
    let p1y = c2y + dy3;
    ctx.emit_curve_abs(c1x, c1y, c2x, c2y, p1x, p1y);
    let c3x = p1x + dx4;
    let c3y = p1y + dy4;
    let c4x = c3x + dx5;
    let c4y = c3y + dy5;
    let sum_dx = dx1 + dx2 + dx3 + dx4 + dx5;
    let sum_dy = dy1 + dy2 + dy3 + dy4 + dy5;
    if sum_dx.abs() > sum_dy.abs() {
        ctx.emit_curve_abs(c3x, c3y, c4x, c4y, c4x + d6, y0);
    } else {
        ctx.emit_curve_abs(c3x, c3y, c4x, c4y, x0, c4y + d6);
    }
}

fn exec_escape_op(op: u8, ctx: &mut Type2Context) {
    match op {
        34 => exec_hflex(ctx, &ctx.stack.clone()),
        35 => exec_flex(ctx, &ctx.stack.clone()),
        36 => exec_hflex1(ctx, &ctx.stack.clone()),
        37 => exec_flex1(ctx, &ctx.stack.clone()),
        _ => {}
    }
    ctx.stack.clear();
}

/// `execCharstring`.
pub fn exec_charstring(
    code: &[u8],
    ctx: &mut Type2Context,
    global_subrs: &[Vec<u8>],
    global_bias: i64,
    local_subrs: &[Vec<u8>],
    local_bias: i64,
    depth: usize,
) -> Result<(), String> {
    if depth > 10 {
        return Ok(());
    }
    let mut i = 0;
    while i < code.len() {
        ctx.budget -= 1;
        if ctx.budget < 0 {
            return Err("CFF charstring exceeds its operation budget".to_string());
        }
        let b0 = code[i];
        if b0 >= 32 || b0 == 28 {
            let value = if b0 == 28 {
                let value = read_int16_be(code, i + 1) as f64;
                i += 3;
                value
            } else if b0 <= 246 {
                i += 1;
                b0 as f64 - 139.0
            } else if b0 <= 250 {
                let value = (b0 as f64 - 247.0) * 256.0 + byte_at(code, i + 1) as f64 + 108.0;
                i += 2;
                value
            } else if b0 <= 254 {
                let value = -(b0 as f64 - 251.0) * 256.0 - byte_at(code, i + 1) as f64 - 108.0;
                i += 2;
                value
            } else {
                let value = read_int32_be(code, i + 1) as f64 / 65536.0;
                i += 5;
                value
            };
            if ctx.stack.len() >= 513 {
                return Err("CFF charstring stack overflow".to_string());
            }
            ctx.stack.push(value);
            continue;
        }
        i += 1;
        match b0 {
            1 | 3 | 18 | 23 => {
                let len = ctx.stack.len();
                ctx.maybe_take_width(len % 2 == 1);
                ctx.n_stems += len / 2;
                ctx.stack.clear();
            }
            19 | 20 => {
                let len = ctx.stack.len();
                ctx.maybe_take_width(len % 2 == 1);
                ctx.n_stems += len / 2;
                ctx.stack.clear();
                i += (ctx.n_stems + 7) >> 3;
            }
            21 => {
                let len = ctx.stack.len();
                ctx.maybe_take_width(len > 2);
                let (dx, dy) = (stack_at(&ctx.stack, 0), stack_at(&ctx.stack, 1));
                ctx.move_to(dx, dy);
                ctx.stack.clear();
            }
            22 => {
                let len = ctx.stack.len();
                ctx.maybe_take_width(len > 1);
                let dx = stack_at(&ctx.stack, 0);
                ctx.move_to(dx, 0.0);
                ctx.stack.clear();
            }
            4 => {
                let len = ctx.stack.len();
                ctx.maybe_take_width(len > 1);
                let dy = stack_at(&ctx.stack, 0);
                ctx.move_to(0.0, dy);
                ctx.stack.clear();
            }
            5 => {
                let mut k = 0;
                while k + 1 < ctx.stack.len() {
                    let (dx, dy) = (stack_at(&ctx.stack, k), stack_at(&ctx.stack, k + 1));
                    ctx.line_to(dx, dy);
                    k += 2;
                }
                ctx.stack.clear();
            }
            6 => {
                let mut horiz = true;
                for k in 0..ctx.stack.len() {
                    if horiz {
                        let dx = stack_at(&ctx.stack, k);
                        ctx.line_to(dx, 0.0);
                    } else {
                        let dy = stack_at(&ctx.stack, k);
                        ctx.line_to(0.0, dy);
                    }
                    horiz = !horiz;
                }
                ctx.stack.clear();
            }
            7 => {
                let mut horiz = false;
                for k in 0..ctx.stack.len() {
                    if horiz {
                        let dx = stack_at(&ctx.stack, k);
                        ctx.line_to(dx, 0.0);
                    } else {
                        let dy = stack_at(&ctx.stack, k);
                        ctx.line_to(0.0, dy);
                    }
                    horiz = !horiz;
                }
                ctx.stack.clear();
            }
            8 => {
                let mut k = 0;
                while k + 5 < ctx.stack.len() {
                    let (dx1, dy1, dx2, dy2, dx3, dy3) = (
                        stack_at(&ctx.stack, k), stack_at(&ctx.stack, k + 1),
                        stack_at(&ctx.stack, k + 2), stack_at(&ctx.stack, k + 3),
                        stack_at(&ctx.stack, k + 4), stack_at(&ctx.stack, k + 5),
                    );
                    ctx.curve_to(dx1, dy1, dx2, dy2, dx3, dy3);
                    k += 6;
                }
                ctx.stack.clear();
            }
            24 => {
                let mut k = 0;
                while k + 5 < ctx.stack.len() - 2 {
                    let (dx1, dy1, dx2, dy2, dx3, dy3) = (
                        stack_at(&ctx.stack, k), stack_at(&ctx.stack, k + 1),
                        stack_at(&ctx.stack, k + 2), stack_at(&ctx.stack, k + 3),
                        stack_at(&ctx.stack, k + 4), stack_at(&ctx.stack, k + 5),
                    );
                    ctx.curve_to(dx1, dy1, dx2, dy2, dx3, dy3);
                    k += 6;
                }
                let (dx, dy) = (stack_at(&ctx.stack, k), stack_at(&ctx.stack, k + 1));
                ctx.line_to(dx, dy);
                ctx.stack.clear();
            }
            25 => {
                let mut k = 0;
                while k + 1 < ctx.stack.len() - 6 {
                    let (dx, dy) = (stack_at(&ctx.stack, k), stack_at(&ctx.stack, k + 1));
                    ctx.line_to(dx, dy);
                    k += 2;
                }
                let (dx1, dy1, dx2, dy2, dx3, dy3) = (
                    stack_at(&ctx.stack, k), stack_at(&ctx.stack, k + 1),
                    stack_at(&ctx.stack, k + 2), stack_at(&ctx.stack, k + 3),
                    stack_at(&ctx.stack, k + 4), stack_at(&ctx.stack, k + 5),
                );
                ctx.curve_to(dx1, dy1, dx2, dy2, dx3, dy3);
                ctx.stack.clear();
            }
            26 => {
                let mut k = 0;
                let mut dx1 = 0.0;
                if ctx.stack.len() % 4 == 1 {
                    dx1 = stack_at(&ctx.stack, 0);
                    k = 1;
                }
                while k + 3 < ctx.stack.len() {
                    let c1x = ctx.x + dx1;
                    let c1y = ctx.y + stack_at(&ctx.stack, k);
                    let c2x = c1x + stack_at(&ctx.stack, k + 1);
                    let c2y = c1y + stack_at(&ctx.stack, k + 2);
                    ctx.emit_curve_abs(c1x, c1y, c2x, c2y, c2x, c2y + stack_at(&ctx.stack, k + 3));
                    dx1 = 0.0;
                    k += 4;
                }
                ctx.stack.clear();
            }
            27 => {
                let mut k = 0;
                let mut dy1 = 0.0;
                if ctx.stack.len() % 4 == 1 {
                    dy1 = stack_at(&ctx.stack, 0);
                    k = 1;
                }
                while k + 3 < ctx.stack.len() {
                    let c1x = ctx.x + stack_at(&ctx.stack, k);
                    let c1y = ctx.y + dy1;
                    let c2x = c1x + stack_at(&ctx.stack, k + 1);
                    let c2y = c1y + stack_at(&ctx.stack, k + 2);
                    ctx.emit_curve_abs(c1x, c1y, c2x, c2y, c2x + stack_at(&ctx.stack, k + 3), c2y);
                    dy1 = 0.0;
                    k += 4;
                }
                ctx.stack.clear();
            }
            30 | 31 => {
                let mut horiz = b0 == 31;
                let mut k = 0;
                while k + 3 < ctx.stack.len() {
                    let has_extra = k + 5 == ctx.stack.len();
                    if horiz {
                        let c1x = ctx.x + stack_at(&ctx.stack, k);
                        let c1y = ctx.y;
                        let c2x = c1x + stack_at(&ctx.stack, k + 1);
                        let c2y = c1y + stack_at(&ctx.stack, k + 2);
                        let ey = c2y + stack_at(&ctx.stack, k + 3);
                        let ex = if has_extra { c2x + stack_at(&ctx.stack, k + 4) } else { c2x };
                        ctx.emit_curve_abs(c1x, c1y, c2x, c2y, ex, ey);
                    } else {
                        let c1x = ctx.x;
                        let c1y = ctx.y + stack_at(&ctx.stack, k);
                        let c2x = c1x + stack_at(&ctx.stack, k + 1);
                        let c2y = c1y + stack_at(&ctx.stack, k + 2);
                        let ex = c2x + stack_at(&ctx.stack, k + 3);
                        let ey = if has_extra { c2y + stack_at(&ctx.stack, k + 4) } else { c2y };
                        ctx.emit_curve_abs(c1x, c1y, c2x, c2y, ex, ey);
                    }
                    horiz = !horiz;
                    k += 4;
                }
                ctx.stack.clear();
            }
            10 => {
                let Some(operand) = ctx.stack.pop() else {
                    return Err("CFF callsubr has no operand".to_string());
                };
                let index = (operand as i64 + local_bias) as usize;
                let Some(sub) = local_subrs.get(index) else {
                    return Err("CFF local subroutine".to_string());
                };
                let sub = sub.clone();
                exec_charstring(&sub, ctx, global_subrs, global_bias, local_subrs, local_bias, depth + 1)?;
            }
            29 => {
                let Some(operand) = ctx.stack.pop() else {
                    return Err("CFF callgsubr has no operand".to_string());
                };
                let index = (operand as i64 + global_bias) as usize;
                let Some(sub) = global_subrs.get(index) else {
                    return Err("CFF global subroutine".to_string());
                };
                let sub = sub.clone();
                exec_charstring(&sub, ctx, global_subrs, global_bias, local_subrs, local_bias, depth + 1)?;
            }
            11 => return Ok(()),
            14 => {
                let len = ctx.stack.len();
                ctx.maybe_take_width(len == 1 || len == 5);
                return Ok(());
            }
            12 => {
                let b1 = byte_at(code, i);
                i += 1;
                exec_escape_op(b1, ctx);
            }
            _ => ctx.stack.clear(),
        }
    }
    Ok(())
}

/// `getCffContours`.
pub fn get_cff_contours(cff: &CffFont, gid: usize) -> Result<Vec<FlattenedContour>, String> {
    let Some(code) = cff.char_strings.get(gid) else {
        return Ok(Vec::new());
    };
    let (mut local_subrs, mut local_bias) = (cff.default_local_subrs.clone(), cff.default_local_bias);
    if cff.is_cid {
        if let Some(fd_select) = &cff.fd_select {
            let fd = *fd_select.get(gid).unwrap_or(&0) as usize;
            if let Some(subrs) = cff.fd_local_subrs.get(fd) {
                local_subrs = subrs.clone();
            }
            if let Some(bias) = cff.fd_local_bias.get(fd) {
                local_bias = *bias;
            }
        }
    }
    let mut ctx = Type2Context::new();
    exec_charstring(
        code.clone().as_slice(),
        &mut ctx,
        &cff.global_subrs,
        cff.global_bias,
        &local_subrs,
        local_bias,
        0,
    )?;
    if let Some(current) = ctx.current.take() {
        if !current.is_empty() {
            ctx.contours.push(current);
        }
    }
    Ok(ctx.contours)
}

/// `parseKernFormat0`.
pub fn parse_kern_format0(buf: &[u8], offset: usize, length: usize) -> Option<std::collections::BTreeMap<u32, i16>> {
    if length < 4 {
        return None;
    }
    if read_u16(buf, offset) != 0 {
        return None;
    }
    let n_tables = read_u16(buf, offset + 2) as usize;
    let mut pos = offset + 4;
    let mut pairs = std::collections::BTreeMap::new();
    for _ in 0..n_tables {
        if pos + 6 > offset + length {
            break;
        }
        let sub_version = read_u16(buf, pos);
        let sub_length = read_u16(buf, pos + 2) as usize;
        let coverage = read_u16(buf, pos + 4);
        if sub_version == 0 && coverage >> 8 == 0 {
            let n_pairs = read_u16(buf, pos + 6) as usize;
            let mut p = pos + 14;
            for _ in 0..n_pairs {
                let left = read_u16(buf, p) as u32;
                let right = read_u16(buf, p + 2) as u32;
                let value = read_i16(buf, p + 4);
                pairs.insert(left * 65536 + right, value);
                p += 6;
            }
        }
        pos += sub_length.max(6);
    }
    if pairs.is_empty() { None } else { Some(pairs) }
}

/// `ColorLayerT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorLayer {
    pub gid: u32,
    pub palette_index: u16,
}

/// `ColrTable`.
#[derive(Clone, Debug, Default)]
pub struct ColrTable {
    pub base: std::collections::BTreeMap<u32, (usize, usize)>,
    pub layers: Vec<ColorLayer>,
}

/// `parseCOLR`.
pub fn parse_colr(buf: &[u8], offset: usize, length: usize) -> Option<ColrTable> {
    if length < 14 {
        return None;
    }
    if read_u16(buf, offset) != 0 {
        return None;
    }
    let num_base = read_u16(buf, offset + 2) as usize;
    let base_off = read_u32(buf, offset + 4) as usize;
    let layer_off = read_u32(buf, offset + 8) as usize;
    let num_layers = read_u16(buf, offset + 12) as usize;
    let mut base = std::collections::BTreeMap::new();
    let mut bp = offset + base_off;
    for _ in 0..num_base {
        let gid = read_u16(buf, bp) as u32;
        base.insert(gid, (read_u16(buf, bp + 2) as usize, read_u16(buf, bp + 4) as usize));
        bp += 6;
    }
    let mut layers = Vec::new();
    let mut lp = offset + layer_off;
    for _ in 0..num_layers {
        layers.push(ColorLayer {
            gid: read_u16(buf, lp) as u32,
            palette_index: read_u16(buf, lp + 2),
        });
        lp += 4;
    }
    Some(ColrTable { base, layers })
}

/// `CpalTable`.
#[derive(Clone, Debug, Default)]
pub struct CpalTable {
    pub num_palette_entries: usize,
    pub num_palettes: usize,
    pub color_record_indices: Vec<usize>,
    pub color_records: Vec<(u8, u8, u8, u8)>,
}

/// `parseCPAL`.
pub fn parse_cpal(buf: &[u8], offset: usize, length: usize) -> Option<CpalTable> {
    if length < 12 {
        return None;
    }
    let num_palette_entries = read_u16(buf, offset + 2) as usize;
    let num_palettes = read_u16(buf, offset + 4) as usize;
    let num_color_records = read_u16(buf, offset + 6) as usize;
    let color_array_offset = read_u32(buf, offset + 8) as usize;
    let mut color_record_indices = Vec::new();
    for i in 0..num_palettes {
        color_record_indices.push(read_u16(buf, offset + 12 + i * 2) as usize);
    }
    let record_base = offset + color_array_offset;
    let mut color_records = Vec::new();
    for i in 0..num_color_records {
        let p = record_base + i * 4;
        color_records.push((
            byte_at(buf, p + 2),
            byte_at(buf, p + 1),
            byte_at(buf, p),
            byte_at(buf, p + 3),
        ));
    }
    Some(CpalTable {
        num_palette_entries,
        num_palettes,
        color_record_indices,
        color_records,
    })
}

/// `ParsedFontT` surface.
pub trait ParsedFont {
    fn units_per_em(&self) -> u16;
    fn num_glyphs(&self) -> usize;
    fn ascent(&self) -> i16;
    fn cmap_lookup(&self, codepoint: u32) -> u32;
    fn advance_width(&self, gid: usize) -> u16;
    fn contours(&self, gid: usize) -> Vec<FlattenedContour>;
    fn kerning(&self, left_gid: u32, right_gid: u32) -> i16;
    fn color_layers(&self, gid: usize) -> Option<Vec<ColorLayer>>;
    fn palette_color(&self, palette_index: u16, palette_id: i64) -> Option<(u8, u8, u8, u8)>;
}

struct FillEdge {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    dir: f64,
}

fn accumulate_span(coverage: &mut [f64], row: usize, width: usize, xa: f64, xb: f64, weight: f64) {
    let (mut a, mut b) = (xa, xb);
    if b <= a {
        return;
    }
    if a < 0.0 {
        a = 0.0;
    }
    if b > width as f64 {
        b = width as f64;
    }
    if b <= a {
        return;
    }
    let row_base = row * width;
    let first_px = a.floor() as usize;
    let last_px = (b - 1e-9).floor() as usize;
    if first_px == last_px {
        coverage[row_base + first_px] += (b - a) * weight;
        return;
    }
    coverage[row_base + first_px] += (first_px as f64 + 1.0 - a) * weight;
    for px in first_px + 1..last_px {
        coverage[row_base + px] += weight;
    }
    coverage[row_base + last_px] += (b - last_px as f64) * weight;
}

/// `rasterizeContours`.
pub fn rasterize_contours(contours_px: &[FlattenedContour], width: usize, height: usize) -> Vec<u8> {
    rasterize_contours_with_supersample(contours_px, width, height, 4)
}

/// `rasterizeContours` with an explicit supersampling factor.
pub fn rasterize_contours_with_supersample(
    contours_px: &[FlattenedContour],
    width: usize,
    height: usize,
    supersample_y: usize,
) -> Vec<u8> {
    let mut coverage = vec![0f64; width * height];
    let mut edges: Vec<FillEdge> = Vec::new();
    for contour in contours_px {
        let n = contour.len();
        if n < 2 {
            continue;
        }
        for i in 0..n {
            let p0 = contour[i];
            let p1 = contour[(i + 1) % n];
            if p0.y == p1.y {
                continue;
            }
            if p0.y < p1.y {
                edges.push(FillEdge { x0: p0.x, y0: p0.y, x1: p1.x, y1: p1.y, dir: 1.0 });
            } else {
                edges.push(FillEdge { x0: p1.x, y0: p1.y, x1: p0.x, y1: p0.y, dir: -1.0 });
            }
        }
    }
    let inv_ss = 1.0 / supersample_y as f64;
    for row in 0..height {
        for step in 0..supersample_y {
            let sy = row as f64 + (step as f64 + 0.5) * inv_ss;
            let mut xs: Vec<(f64, f64)> = Vec::new();
            for edge in &edges {
                if sy >= edge.y0 && sy < edge.y1 {
                    let t = (sy - edge.y0) / (edge.y1 - edge.y0);
                    xs.push((edge.x0 + t * (edge.x1 - edge.x0), edge.dir));
                }
            }
            if xs.len() < 2 {
                continue;
            }
            xs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            let mut winding = 0.0;
            for k in 0..xs.len() - 1 {
                winding += xs[k].1;
                if winding != 0.0 {
                    accumulate_span(&mut coverage, row, width, xs[k].0, xs[k + 1].0, inv_ss);
                }
            }
        }
    }
    coverage
        .iter()
        .map(|value| {
            if *value <= 0.0 {
                0
            } else if *value >= 1.0 {
                255
            } else {
                (value * 255.0).round() as u8
            }
        })
        .collect()
}

/// `RasterizedGlyphT`.
#[derive(Clone, Debug, PartialEq)]
pub struct RasterizedGlyph {
    pub width: u32,
    pub height: u32,
    pub coverage: Vec<u8>,
}

/// `rasterizeGlyph`.
pub fn rasterize_glyph(font: &dyn ParsedFont, gid: usize, px: f64) -> RasterizedGlyph {
    let scale = px / font.units_per_em() as f64;
    let width = ((font.advance_width(gid) as f64 * scale).round() as usize).max(1);
    let contours = font.contours(gid);
    let mut y_min = 0f64;
    for contour in &contours {
        for point in contour {
            if point.y < y_min {
                y_min = point.y;
            }
        }
    }
    let bottom = y_min.min(0.0);
    let height = (((font.ascent() as f64 - bottom) * scale).round() as usize).max(1);
    if contours.is_empty() {
        return RasterizedGlyph { width: width as u32, height: height as u32, coverage: vec![0u8; width * height] };
    }
    let px_contours: Vec<FlattenedContour> = contours
        .iter()
        .map(|contour| {
            contour
                .iter()
                .map(|point| RawPoint {
                    x: point.x * scale,
                    y: (font.ascent() as f64 - point.y) * scale,
                    on_curve: true,
                })
                .collect()
        })
        .collect();
    let coverage = rasterize_contours(&px_contours, width, height);
    RasterizedGlyph { width: width as u32, height: height as u32, coverage }
}

/// `RasterizedColorGlyphT`.
#[derive(Clone, Debug, PartialEq)]
pub struct RasterizedColorGlyph {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

const COLR_FOREGROUND_SENTINEL: u16 = 0xffff;

fn composite_over(pixels: &mut [u8], index: usize, src_coverage: u8, color: (u8, u8, u8, u8)) {
    let src_a = (src_coverage as f64 / 255.0) * (color.3 as f64 / 255.0);
    if src_a <= 0.0 {
        return;
    }
    let o = index * 4;
    let dst_a = pixels[o + 3] as f64 / 255.0;
    let out_a = src_a + dst_a * (1.0 - src_a);
    if out_a <= 0.0 {
        return;
    }
    let dst_factor = dst_a * (1.0 - src_a);
    pixels[o] = ((color.0 as f64 * src_a + pixels[o] as f64 * dst_factor) / out_a).round() as u8;
    pixels[o + 1] = ((color.1 as f64 * src_a + pixels[o + 1] as f64 * dst_factor) / out_a).round() as u8;
    pixels[o + 2] = ((color.2 as f64 * src_a + pixels[o + 2] as f64 * dst_factor) / out_a).round() as u8;
    pixels[o + 3] = (out_a * 255.0).round() as u8;
}

/// `rasterizeColorGlyph`.
pub fn rasterize_color_glyph(
    font: &dyn ParsedFont,
    base_gid: usize,
    px: f64,
    palette_id: i64,
    foreground_color: (u8, u8, u8, u8),
) -> Option<RasterizedColorGlyph> {
    let layers = font.color_layers(base_gid)?;
    let scale = px / font.units_per_em() as f64;
    let width = ((font.advance_width(base_gid) as f64 * scale).round() as usize).max(1);
    let mut resolved: Vec<(Vec<FlattenedContour>, (u8, u8, u8, u8))> = Vec::new();
    let mut y_min = 0f64;
    for layer in &layers {
        let color = if layer.palette_index == COLR_FOREGROUND_SENTINEL {
            foreground_color
        } else {
            font.palette_color(layer.palette_index, palette_id)?
        };
        let contours = font.contours(layer.gid as usize);
        for contour in &contours {
            for point in contour {
                if point.y < y_min {
                    y_min = point.y;
                }
            }
        }
        resolved.push((contours, color));
    }
    let bottom = y_min.min(0.0);
    let height = (((font.ascent() as f64 - bottom) * scale).round() as usize).max(1);
    let mut pixels = vec![0u8; width * height * 4];
    for (contours, color) in &resolved {
        if contours.is_empty() {
            continue;
        }
        let px_contours: Vec<FlattenedContour> = contours
            .iter()
            .map(|contour| {
                contour
                    .iter()
                    .map(|point| RawPoint {
                        x: point.x * scale,
                        y: (font.ascent() as f64 - point.y) * scale,
                        on_curve: true,
                    })
                    .collect()
            })
            .collect();
        let raster = rasterize_contours(&px_contours, width, height);
        for (i, value) in raster.iter().enumerate() {
            if *value == 0 {
                continue;
            }
            composite_over(&mut pixels, i, *value, *color);
        }
    }
    Some(RasterizedColorGlyph { width: width as u32, height: height as u32, pixels })
}

/// `AtlasRectT`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AtlasRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub color: bool,
}

/// `FontAtlasT`.
#[derive(Clone, Debug, Default)]
pub struct FontAtlas {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub glyphs: std::collections::BTreeMap<u32, AtlasRect>,
    pub line_height: u32,
}

enum AtlasCell {
    Color { codepoint: u32, width: u32, height: u32, rgba: Vec<u8> },
    Coverage { codepoint: u32, width: u32, height: u32, coverage: Vec<u8> },
}

impl AtlasCell {
    fn codepoint(&self) -> u32 {
        match self {
            AtlasCell::Color { codepoint, .. } | AtlasCell::Coverage { codepoint, .. } => *codepoint,
        }
    }
    fn width(&self) -> u32 {
        match self {
            AtlasCell::Color { width, .. } | AtlasCell::Coverage { width, .. } => *width,
        }
    }
    fn height(&self) -> u32 {
        match self {
            AtlasCell::Color { height, .. } | AtlasCell::Coverage { height, .. } => *height,
        }
    }
}

/// `buildFontAtlas`.
pub fn build_font_atlas(
    font: &dyn ParsedFont,
    codepoints: &[u32],
    px: f64,
    max_width: u32,
) -> Result<FontAtlas, String> {
    if !px.is_finite() || px <= 0.0 || max_width < 1 {
        return Err("Font atlas pixel size and width must be positive".to_string());
    }
    let mut cells: Vec<AtlasCell> = Vec::new();
    let mut line_height = 0u32;
    for &codepoint in codepoints {
        let gid = font.cmap_lookup(codepoint) as usize;
        if gid == 0 {
            continue;
        }
        if font.color_layers(gid).is_some() {
            if let Some(raster) = rasterize_color_glyph(font, gid, px, 0, (255, 255, 255, 255)) {
                line_height = line_height.max(raster.height);
                cells.push(AtlasCell::Color {
                    codepoint,
                    width: raster.width,
                    height: raster.height,
                    rgba: raster.pixels,
                });
                continue;
            }
        }
        let raster = rasterize_glyph(font, gid, px);
        line_height = line_height.max(raster.height);
        cells.push(AtlasCell::Coverage {
            codepoint,
            width: raster.width,
            height: raster.height,
            coverage: raster.coverage,
        });
    }
    cells.sort_by_key(|cell| std::cmp::Reverse(cell.height()));
    let gap = 1u32;
    let mut atlas_width = max_width;
    for cell in &cells {
        atlas_width = atlas_width.max(cell.width() + gap * 2);
    }
    let mut placements: std::collections::BTreeMap<u32, (u32, u32)> = std::collections::BTreeMap::new();
    let (mut cursor_x, mut cursor_y, mut shelf_height) = (gap, gap, 0u32);
    for cell in &cells {
        if cursor_x + cell.width() + gap > atlas_width {
            cursor_x = gap;
            cursor_y += shelf_height + gap;
            shelf_height = 0;
        }
        placements.insert(cell.codepoint(), (cursor_x, cursor_y));
        cursor_x += cell.width() + gap;
        shelf_height = shelf_height.max(cell.height());
    }
    let atlas_height = cursor_y + shelf_height + gap;
    let mut pixels = vec![0u8; (atlas_width * atlas_height * 4) as usize];
    let mut glyphs = std::collections::BTreeMap::new();
    for cell in &cells {
        let Some(&(pos_x, pos_y)) = placements.get(&cell.codepoint()) else {
            continue;
        };
        match cell {
            AtlasCell::Color { width, height, rgba, .. } => {
                for y in 0..*height {
                    for x in 0..*width {
                        let src = ((y * width + x) * 4) as usize;
                        let dst = (((pos_y + y) * atlas_width + (pos_x + x)) * 4) as usize;
                        pixels[dst..dst + 4].copy_from_slice(&rgba[src..src + 4]);
                    }
                }
                glyphs.insert(cell.codepoint(), AtlasRect { x: pos_x, y: pos_y, w: *width, h: *height, color: true });
            }
            AtlasCell::Coverage { width, height, coverage, .. } => {
                for y in 0..*height {
                    for x in 0..*width {
                        let alpha = coverage[(y * width + x) as usize];
                        let dst = (((pos_y + y) * atlas_width + (pos_x + x)) * 4) as usize;
                        pixels[dst..dst + 4].copy_from_slice(&[255, 255, 255, alpha]);
                    }
                }
                glyphs.insert(cell.codepoint(), AtlasRect { x: pos_x, y: pos_y, w: *width, h: *height, color: false });
            }
        }
    }
    Ok(FontAtlas { width: atlas_width, height: atlas_height, pixels, glyphs, line_height })
}

/// Parsed sfnt font (`ParsedFontT`): front tables plus lazily
/// decoded glyf/CFF outlines.
pub struct SfntFont {
    metrics: SfntMetrics,
    cmap_buf: Vec<u8>,
    cmap_offset: usize,
    cmap_format: u16,
    outline: OutlineSource,
    kern_pairs: Option<std::collections::BTreeMap<u32, i16>>,
    colr: Option<ColrTable>,
    cpal: Option<CpalTable>,
}

enum OutlineSource {
    Glyf {
        buf: Vec<u8>,
        glyf_offset: usize,
        loca: Vec<u32>,
        cache: std::cell::RefCell<std::collections::BTreeMap<usize, Vec<Vec<RawPoint>>>>,
        flat_cache: std::cell::RefCell<std::collections::BTreeMap<usize, Vec<FlattenedContour>>>,
    },
    Cff {
        font: CffFont,
    },
}

impl ParsedFont for SfntFont {
    fn units_per_em(&self) -> u16 {
        self.metrics.units_per_em
    }

    fn num_glyphs(&self) -> usize {
        self.metrics.num_glyphs as usize
    }

    fn ascent(&self) -> i16 {
        self.metrics.ascent
    }

    fn cmap_lookup(&self, codepoint: u32) -> u32 {
        cmap_lookup(&self.cmap_buf, (self.cmap_offset, self.cmap_format), codepoint)
    }

    fn advance_width(&self, gid: usize) -> u16 {
        self.metrics.advance_widths.get(gid).copied().unwrap_or(0)
    }

    fn contours(&self, gid: usize) -> Vec<FlattenedContour> {
        match &self.outline {
            OutlineSource::Glyf { flat_cache, .. } => {
                if let Some(cached) = flat_cache.borrow().get(&gid) {
                    return cached.clone();
                }
                let raw = self.glyf_raw(gid, 0);
                let flat: Vec<FlattenedContour> = raw.iter().map(|contour| flatten_quadratic_contour(contour)).collect();
                flat_cache.borrow_mut().insert(gid, flat.clone());
                flat
            }
            OutlineSource::Cff { font } => get_cff_contours(font, gid).unwrap_or_default(),
        }
    }

    fn kerning(&self, left_gid: u32, right_gid: u32) -> i16 {
        self.kern_pairs
            .as_ref()
            .and_then(|pairs| pairs.get(&(left_gid * 65536 + right_gid)))
            .copied()
            .unwrap_or(0)
    }

    fn color_layers(&self, gid: usize) -> Option<Vec<ColorLayer>> {
        let colr = self.colr.as_ref()?;
        let (first, count) = *colr.base.get(&(gid as u32))?;
        let mut out = Vec::new();
        for index in first..first + count {
            if let Some(layer) = colr.layers.get(index) {
                out.push(*layer);
            }
        }
        Some(out)
    }

    fn palette_color(&self, palette_index: u16, palette_id: i64) -> Option<(u8, u8, u8, u8)> {
        let cpal = self.cpal.as_ref()?;
        if palette_id < 0 || palette_id as usize >= cpal.num_palettes {
            return None;
        }
        if palette_index as usize >= cpal.num_palette_entries {
            return None;
        }
        let first = *cpal.color_record_indices.get(palette_id as usize)?;
        cpal.color_records.get(first + palette_index as usize).copied()
    }
}

impl SfntFont {
    fn glyf_raw(&self, gid: usize, depth: usize) -> Vec<Vec<RawPoint>> {
        let OutlineSource::Glyf { buf, glyf_offset, loca, cache, .. } = &self.outline else {
            return Vec::new();
        };
        if depth == 0 {
            if let Some(cached) = cache.borrow().get(&gid) {
                return cached.clone();
            }
        }
        if gid >= self.metrics.num_glyphs as usize || depth > 8 {
            return Vec::new();
        }
        let start = loca[gid] as usize;
        let end = loca[gid + 1] as usize;
        if end < start {
            return Vec::new();
        }
        let glyph_start = glyf_offset + start;
        let glyph_end = glyf_offset + end;
        if glyph_end > buf.len() {
            return Vec::new();
        }
        if end == start {
            return Vec::new();
        }
        let num_contours = read_i16(buf, glyph_start);
        let result = if num_contours >= 0 {
            parse_simple_glyph(buf, glyph_start + 10, num_contours as usize)
        } else {
            let resolve = |component: usize, component_depth: usize| self.glyf_raw(component, component_depth);
            parse_composite_glyph(buf, glyph_start + 10, &resolve, depth)
        };
        if depth == 0 {
            cache.borrow_mut().insert(gid, result.clone());
        }
        result
    }
}

/// `parseFont` (`ParsedFontT` assembly; `parseFontData`).
pub fn parse_font(buf: &[u8]) -> Result<SfntFont, String> {
    let metrics = parse_metrics(buf)?;
    let tables = read_sfnt_directory(buf).ok_or("not a recognized sfnt file (bad signature)")?;
    let cmap_table = tables.get("cmap").ok_or("missing a required table (head/hhea/maxp/hmtx/cmap)")?;
    let (cmap_offset, cmap_format) = select_cmap_subtable(buf, cmap_table.offset)
        .ok_or("no supported cmap subtable (need format 4 or 12)")?;
    let head = tables["head"];
    let index_to_loc_format = read_i16(buf, head.offset + 50);
    let outline = match (tables.get("glyf"), tables.get("loca")) {
        (Some(glyf), Some(loca)) => {
            let num_glyphs = metrics.num_glyphs as usize;
            let loca_len = if index_to_loc_format == 0 {
                (num_glyphs + 1) * 2
            } else {
                (num_glyphs + 1) * 4
            };
            if index_to_loc_format != 0 && index_to_loc_format != 1 {
                return Err("invalid loca table".to_string());
            }
            if loca.length < loca_len {
                return Err("invalid loca table".to_string());
            }
            OutlineSource::Glyf {
                buf: buf.to_vec(),
                glyf_offset: glyf.offset,
                loca: read_loca(buf, loca.offset, num_glyphs, index_to_loc_format),
                cache: std::cell::RefCell::new(std::collections::BTreeMap::new()),
                flat_cache: std::cell::RefCell::new(std::collections::BTreeMap::new()),
            }
        }
        _ => match tables.get("CFF ") {
            Some(cff_table) => {
                let cff_buf = &buf[cff_table.offset..cff_table.offset + cff_table.length];
                OutlineSource::Cff { font: parse_cff(cff_buf)? }
            }
            None => return Err("no outline table found (need glyf+loca or CFF )".to_string()),
        },
    };
    let kern_pairs = tables
        .get("kern")
        .and_then(|table| parse_kern_format0(buf, table.offset, table.length));
    let colr = tables.get("COLR").and_then(|table| parse_colr(buf, table.offset, table.length));
    let cpal = tables.get("CPAL").and_then(|table| parse_cpal(buf, table.offset, table.length));
    Ok(SfntFont {
        metrics,
        cmap_buf: buf.to_vec(),
        cmap_offset,
        cmap_format,
        outline,
        kern_pairs,
        colr,
        cpal,
    })
}

/// `latin1Codepoints`.
pub fn latin1_codepoints() -> Vec<u32> {
    let mut out = Vec::new();
    for code in 0x20..=0x7e {
        out.push(code);
    }
    for code in 0xa0..=0xff {
        out.push(code);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16_len(value: &str) -> usize {
        value.encode_utf16().count()
    }

    #[test]
    fn latin1_coverage() {
        let codes = latin1_codepoints();
        assert_eq!(codes.len(), 95 + 96);
        assert_eq!(codes[0], 0x20);
        assert_eq!(codes[94], 0x7e);
        assert_eq!(codes[95], 0xa0);
        assert_eq!(codes[190], 0xff);
    }

    #[test]
    fn directory_rejects_short_or_unknown() {
        assert_eq!(read_sfnt_directory(&[0u8; 8]), None);
        assert_eq!(read_sfnt_directory(&[0u8; 12]), None);
    }

    fn minimal_sfnt() -> Vec<u8> {
        // head(54) + hhea(36) + maxp(6) + hmtx(small) + cmap(fmt 4).
        let mut head = vec![0u8; 54];
        head[18..20].copy_from_slice(&1000u16.to_be_bytes());
        head[50..52].copy_from_slice(&0i16.to_be_bytes());
        let mut hhea = vec![0u8; 36];
        hhea[4..6].copy_from_slice(&800i16.to_be_bytes());
        hhea[6..8].copy_from_slice(&(-200i16).to_be_bytes());
        hhea[8..10].copy_from_slice(&100i16.to_be_bytes());
        hhea[34..36].copy_from_slice(&1u16.to_be_bytes());
        let mut maxp = vec![0u8; 6];
        maxp[4..6].copy_from_slice(&2u16.to_be_bytes());
        // hmtx: 1 hmetric (500, lsb 0) + 1 lsb.
        let mut hmtx = vec![0u8; 10];
        hmtx[0..2].copy_from_slice(&500u16.to_be_bytes());
        hmtx[4..6].copy_from_slice(&0u16.to_be_bytes());
        // cmap: version + 1 record + format 4 subtable (1 segment).
        let mut cmap = Vec::new();
        cmap.extend_from_slice(&0u16.to_be_bytes());
        cmap.extend_from_slice(&1u16.to_be_bytes());
        cmap.extend_from_slice(&3u16.to_be_bytes());
        cmap.extend_from_slice(&1u16.to_be_bytes());
        cmap.extend_from_slice(&12u32.to_be_bytes());
        let seg_count = 1u16;
        let sub_len = 14 + 8 * seg_count + 2;
        cmap.extend_from_slice(&4u16.to_be_bytes());
        cmap.extend_from_slice(&(sub_len as u16).to_be_bytes());
        cmap.extend_from_slice(&0u16.to_be_bytes());
        cmap.extend_from_slice(&(2 * seg_count).to_be_bytes());
        cmap.extend_from_slice(&(8 * seg_count).to_be_bytes());
        cmap.extend_from_slice(&0u16.to_be_bytes());
        cmap.extend_from_slice(&0u16.to_be_bytes());
        cmap.extend_from_slice(&0x7f_u16.to_be_bytes()); // endCode
        cmap.extend_from_slice(&0u16.to_be_bytes()); // reservedPad
        cmap.extend_from_slice(&0x20_u16.to_be_bytes()); // startCode
        cmap.extend_from_slice(&1i16.to_be_bytes()); // idDelta
        cmap.extend_from_slice(&0u16.to_be_bytes()); // idRangeOffset
        let mut buf = Vec::new();
        let tables: [(&str, Vec<u8>); 5] = [
            ("head", head),
            ("hhea", hhea),
            ("maxp", maxp),
            ("hmtx", hmtx),
            ("cmap", cmap),
        ];
        buf.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        buf.extend_from_slice(&(tables.len() as u16).to_be_bytes());
        buf.extend_from_slice(&0u16.to_be_bytes());
        buf.extend_from_slice(&0u16.to_be_bytes());
        buf.extend_from_slice(&0u16.to_be_bytes());
        let mut offset = 12 + tables.len() * 16;
        let mut table_blobs = Vec::new();
        let mut records = Vec::new();
        for (name, blob) in &tables {
            let mut record = vec![0u8; 16];
            record[..4].copy_from_slice(name.as_bytes());
            record[8..12].copy_from_slice(&(offset as u32).to_be_bytes());
            record[12..16].copy_from_slice(&(blob.len() as u32).to_be_bytes());
            records.push(record);
            table_blobs.push(blob.clone());
            offset += blob.len();
        }
        for record in records {
            buf.extend_from_slice(&record);
        }
        for blob in table_blobs {
            buf.extend_from_slice(&blob);
        }
        buf
    }

    #[test]
    fn simple_glyph_parse_and_flatten() {
        // Glyph: 1 contour, 3 on-curve points at (0,0) (100,0) (100,100).
        // flags: on-curve + same-x... simplest: 16-bit deltas, nonzero.
        let mut buf = vec![0u8; 64];
        // numContours = 1 (set by caller offset: header 10 bytes already
        // counted before off), endPts[0] = 2, instrLen = 0.
        let off = 10;
        buf[off..off + 2].copy_from_slice(&2u16.to_be_bytes());
        buf[off + 2..off + 4].copy_from_slice(&0u16.to_be_bytes());
        // flags at off+4: 3 bytes, all on-curve, no repeat.
        buf[off + 4] = 0x01;
        buf[off + 5] = 0x01;
        buf[off + 6] = 0x01;
        // x deltas: 0, 100, 0
        buf[off + 7..off + 9].copy_from_slice(&0i16.to_be_bytes());
        buf[off + 9..off + 11].copy_from_slice(&100i16.to_be_bytes());
        buf[off + 11..off + 13].copy_from_slice(&0i16.to_be_bytes());
        // y deltas: 0, 0, 100
        buf[off + 13..off + 15].copy_from_slice(&0i16.to_be_bytes());
        buf[off + 15..off + 17].copy_from_slice(&0i16.to_be_bytes());
        buf[off + 17..off + 19].copy_from_slice(&100i16.to_be_bytes());
        let contours = parse_simple_glyph(&buf, off, 1);
        assert_eq!(contours.len(), 1);
        assert_eq!(contours[0].len(), 3);
        assert_eq!(contours[0][1].x, 100.0);
        let flat = flatten_quadratic_contour(&contours[0]);
        assert_eq!(flat.len(), 3);
        // Off-curve pair expansion + quadratic flattening.
        let raw = vec![
            RawPoint { x: 0.0, y: 0.0, on_curve: false },
            RawPoint { x: 10.0, y: 0.0, on_curve: false },
            RawPoint { x: 10.0, y: 10.0, on_curve: true },
            RawPoint { x: 0.0, y: 10.0, on_curve: true },
        ];
        let flat = flatten_quadratic_contour(&raw);
        // Expanded ring: 5 -> rotated on-curve at idx 2(midpoint added between 0,1).
        assert!(flat.len() >= 5);
        assert_eq!(flat[0].on_curve, true);
    }

    #[test]
    fn composite_glyph_transform() {
        // One component, words args, xy offset (10, 20), uniform scale 1.5.
        let mut buf = vec![0u8; 32];
        let off = 0;
        let flags = ARG_1_AND_2_ARE_WORDS | ARGS_ARE_XY_VALUES | WE_HAVE_A_SCALE;
        buf[off..off + 2].copy_from_slice(&flags.to_be_bytes());
        buf[off + 2..off + 4].copy_from_slice(&7u16.to_be_bytes());
        buf[off + 4..off + 6].copy_from_slice(&10i16.to_be_bytes());
        buf[off + 6..off + 8].copy_from_slice(&20i16.to_be_bytes());
        buf[off + 8..off + 10].copy_from_slice(&(0x6000i16).to_be_bytes());
        let resolve = |gid: usize, depth: usize| {
            assert_eq!(gid, 7);
            assert_eq!(depth, 1);
            vec![vec![RawPoint { x: 1.0, y: 2.0, on_curve: true }]]
        };
        let contours = parse_composite_glyph(&buf, off, &resolve, 0);
        assert_eq!(contours.len(), 1);
        assert_eq!(contours[0][0].x, 11.5);
        assert_eq!(contours[0][0].y, 23.0);
    }

    fn cff_index(items: &[&[u8]]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&(items.len() as u16).to_be_bytes());
        if items.is_empty() {
            return out;
        }
        let max_end = items.iter().map(|item| item.len()).max().unwrap_or(0);
        let off_size = if max_end < 256 {
            1
        } else if max_end < 65536 {
            2
        } else if max_end < 1 << 24 {
            3
        } else {
            4
        };
        out.push(off_size as u8);
        let mut offset = 1usize;
        for item in items {
            let bytes = (offset as u32).to_be_bytes();
            out.extend_from_slice(&bytes[4 - off_size..]);
            offset += item.len();
        }
        let bytes = (offset as u32).to_be_bytes();
        out.extend_from_slice(&bytes[4 - off_size..]);
        for item in items {
            out.extend_from_slice(item);
        }
        out
    }

    fn minimal_cff(charstring: &[u8]) -> Vec<u8> {
        // Layout: header(4) + name INDEX(2) + top INDEX + String INDEX(2)
        // + global subrs INDEX(2) + CharStrings INDEX.
        // Top INDEX = count(2) + offSize(1) + 2 offsets(2) + dict.
        // dict = offset u16 + op 17 (3 bytes).
        let charstrings_index = cff_index(&[charstring]);
        // Top INDEX = count(2) + offSize(1) + 2 offsets(2) + dict; dict =
        // int16 number (28 + i16) + op 17 = 4 bytes.
        let top_len = 2 + 1 + 2 + 4;
        let charstring_offset = 4 + 2 + top_len + 2 + 2;
        let dict = vec![
            28,
            (charstring_offset >> 8) as u8,
            (charstring_offset & 0xff) as u8,
            17,
        ];
        let top = cff_index(&[dict.as_slice()]);
        let mut out = vec![1u8, 0, 4, 0];
        out.extend_from_slice(&cff_index(&[])); // name
        out.extend_from_slice(&top); // top dict
        out.extend_from_slice(&cff_index(&[])); // strings
        out.extend_from_slice(&cff_index(&[])); // global subrs
        out.extend_from_slice(&charstrings_index);
        out
    }

    #[test]
    fn cff_index_round_trip() {
        let encoded = cff_index(&[b"ab".as_slice(), b"cde".as_slice()]);
        let (items, end) = read_cff_index(&encoded, 0).unwrap();
        assert_eq!(items, vec![b"ab".to_vec(), b"cde".to_vec()]);
        assert_eq!(end, encoded.len());
        assert!(read_cff_index(&[0u8, 1, 7], 0).is_err());
    }

    #[test]
    fn cff_charstring_outlines() {
        // Charstring: 10 0 21 (rmoveto 10,0), 20 0 5 (rlinto 20,0), 14 (endchar).
        // Number encoding: value v in 32..=246 encodes v+139.
        let mut code = Vec::new();
        code.push(10 + 139);
        code.push(0 + 139);
        code.push(21);
        code.push(20 + 139);
        code.push(0 + 139);
        code.push(5);
        code.push(14);
        let cff = minimal_cff(&code);
        let font = parse_cff(&cff).unwrap();
        assert_eq!(font.char_strings.len(), 1);
        assert_eq!(font.global_bias, 107);
        let contours = get_cff_contours(&font, 0).unwrap();
        assert_eq!(contours.len(), 1);
        assert_eq!(contours[0].len(), 2);
        assert_eq!(contours[0][1].x, 30.0);
        assert_eq!(contours[0][1].y, 0.0);
    }

    struct StubFont;

    impl ParsedFont for StubFont {
        fn units_per_em(&self) -> u16 { 1000 }
        fn num_glyphs(&self) -> usize { 2 }
        fn ascent(&self) -> i16 { 800 }
        fn cmap_lookup(&self, codepoint: u32) -> u32 {
            if codepoint == 0x20 { 1 } else { 0 }
        }
        fn advance_width(&self, _gid: usize) -> u16 { 500 }
        fn contours(&self, _gid: usize) -> Vec<FlattenedContour> {
            vec![vec![
                RawPoint { x: 0.0, y: 0.0, on_curve: true },
                RawPoint { x: 500.0, y: 0.0, on_curve: true },
                RawPoint { x: 500.0, y: 200.0, on_curve: true },
                RawPoint { x: 0.0, y: 200.0, on_curve: true },
            ]]
        }
        fn kerning(&self, _l: u32, _r: u32) -> i16 { 0 }
        fn color_layers(&self, _gid: usize) -> Option<Vec<ColorLayer>> { None }
        fn palette_color(&self, _i: u16, _p: i64) -> Option<(u8, u8, u8, u8)> { None }
    }

    #[test]
    fn rasterize_rect_glyph() {
        let font = StubFont;
        let raster = rasterize_glyph(&font, 1, 10.0);
        assert_eq!(raster.width, 5);
        assert_eq!(raster.height, 8);
        // Rect occupies px rows 6..8 (ascent 800, rect top 200).
        assert_eq!(raster.coverage[0], 0);
        assert_eq!(raster.coverage[6 * 5 + 0], 255);
        assert_eq!(raster.coverage[7 * 5 + 2], 255);
    }

    #[test]
    fn atlas_layout() {
        let font = StubFont;
        let atlas = build_font_atlas(&font, &[0x20], 10.0, 512).unwrap();
        assert!(atlas.width >= 512);
        assert_eq!(atlas.glyphs.len(), 1);
        let rect = atlas.glyphs[&0x20];
        assert_eq!(rect.w, 5);
        assert_eq!(rect.h, 8);
        assert_eq!(atlas.line_height, 8);
        assert!(build_font_atlas(&font, &[0x20], 0.0, 512).is_err());
    }

    fn sfnt_with_glyf() -> Vec<u8> {
        // 7 tables: head(54) hhea(36) maxp(6) hmtx(10) cmap(36) glyf(29)
        // loca(12: short format, 3 entries... numGlyphs=2 -> 3 entries).
        let mut buf = Vec::new();
        let mut blobs: Vec<(&str, Vec<u8>)> = Vec::new();
        let base = minimal_sfnt();
        let tables = read_sfnt_directory(&base).unwrap();
        for name in ["head", "hhea", "maxp", "hmtx", "cmap"] {
            let record = tables[name];
            blobs.push((name, base[record.offset..record.offset + record.length].to_vec()));
        }
        let mut glyf = vec![0u8; 30];
        glyf[0..2].copy_from_slice(&1i16.to_be_bytes()); // numContours
        glyf[10..12].copy_from_slice(&2u16.to_be_bytes()); // endPts[0]
        glyf[12..14].copy_from_slice(&0u16.to_be_bytes()); // instructionLength
        glyf[14] = 0x01;
        glyf[15] = 0x01;
        glyf[16] = 0x01;
        glyf[17..19].copy_from_slice(&0i16.to_be_bytes());
        glyf[19..21].copy_from_slice(&100i16.to_be_bytes());
        glyf[21..23].copy_from_slice(&0i16.to_be_bytes());
        glyf[23..25].copy_from_slice(&0i16.to_be_bytes());
        glyf[25..27].copy_from_slice(&0i16.to_be_bytes());
        glyf[27..29].copy_from_slice(&100i16.to_be_bytes());
        // loca short format (half-offsets): glyph0 empty, glyph1 [0,30).
        let mut loca = vec![0u8; 6];
        loca[4..6].copy_from_slice(&(15u16).to_be_bytes());
        blobs.push(("glyf", glyf));
        blobs.push(("loca", loca));
        buf.extend_from_slice(&0x0001_0000u32.to_be_bytes());
        buf.extend_from_slice(&(blobs.len() as u16).to_be_bytes());
        buf.extend_from_slice(&0u16.to_be_bytes());
        buf.extend_from_slice(&0u16.to_be_bytes());
        buf.extend_from_slice(&0u16.to_be_bytes());
        let mut offset = 12 + blobs.len() * 16;
        let mut records = Vec::new();
        for (name, blob) in &blobs {
            let mut record = vec![0u8; 16];
            record[..4].copy_from_slice(name.as_bytes());
            record[8..12].copy_from_slice(&(offset as u32).to_be_bytes());
            record[12..16].copy_from_slice(&(blob.len() as u32).to_be_bytes());
            records.push(record);
            offset += blob.len();
        }
        for record in records {
            buf.extend_from_slice(&record);
        }
        for (_, blob) in &blobs {
            buf.extend_from_slice(blob);
        }
        buf
    }

    #[test]
    fn parse_font_with_glyf_outline() {
        let buf = sfnt_with_glyf();
        let font = parse_font(&buf).unwrap();
        assert_eq!(font.units_per_em(), 1000);
        assert_eq!(font.num_glyphs(), 2);
        assert_eq!(font.advance_width(1), 500);
        assert_eq!(font.cmap_lookup(0x20), 0x21);
        let contours = font.contours(1);
        assert_eq!(contours.len(), 1);
        assert_eq!(contours[0].len(), 3);
        assert_eq!(font.kerning(1, 1), 0);
        let atlas = build_font_atlas(&font, &[0x20], 10.0, 512).unwrap();
        assert_eq!(atlas.glyphs.len(), 1);
    }

    #[test]
    fn parse_font_rejects_bad_inputs() {
        assert!(parse_font(&[]).is_err());
        assert!(parse_font(&minimal_sfnt()).is_err()); // no outline table
    }

    #[test]
    fn metrics_and_cmap_lookup() {
        let buf = minimal_sfnt();
        let metrics = parse_metrics(&buf).unwrap();
        assert_eq!(metrics.units_per_em, 1000);
        assert_eq!(metrics.num_glyphs, 2);
        assert_eq!(metrics.advance_widths, vec![500, 500]);
        let tables = read_sfnt_directory(&buf).unwrap();
        let cmap = tables["cmap"];
        let subtable = select_cmap_subtable(&buf, cmap.offset).unwrap();
        assert_eq!(subtable.1, 4);
        assert_eq!(cmap_lookup(&buf, subtable, 0x20), 0x21);
        assert_eq!(cmap_lookup(&buf, subtable, 0x7f), 0x80);
        assert_eq!(cmap_lookup(&buf, subtable, 0x80), 0);
        assert_eq!(utf16_len("é"), 1);
    }
}
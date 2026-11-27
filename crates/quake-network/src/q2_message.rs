// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 fixed-capacity message buffer (`SizeBuf`, `SZ_*`, `MSG_*`).
//! Port of `src/network/q2/message.ts` except `MSG_WriteDeltaEntity`,
//! which already lives in `q2_vanilla` and `MSG_WriteDeltaUsercmd`'s
//! writer counterpart in `qw_delta` (QW-ordered CM bits differ, so
//! the Q2 usercmd codec is ported here on the Q2 `UsercmdT` shape).
//!
//! Divergences: the `observer` tracking hook stays host-side (TS
//! default is null); errors surface as `ComError` values instead of
//! thrown exceptions.

use crate::kex_usercmd::angle2short;
use crate::q1_constants::{
    q_rint, PRFL_24BITCOORD, PRFL_FLOATANGLE, PRFL_FLOATCOORD, PRFL_INT32COORD, PRFL_SHORTANGLE,
};
use crate::q2_anorms::{BYTE_DIRS, NUM_VERTEX_NORMALS};
use crate::q2_constants::{ComError, ERR_DROP, ERR_FATAL};

/// `PacketError` (`src/network/q1/message.ts`): truncated/invalid message
/// failure whose `Error.message` is `"{message} at byte {offset}"` and whose
/// `Error.name` is `"PacketError"`, carrying a readonly `offset`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PacketError {
    pub message: String,
    pub offset: usize,
}

impl PacketError {
    /// `Error.name` in TS (`"PacketError"`).
    pub const NAME: &'static str = "PacketError";

    pub fn new(message: String, offset: usize) -> Self {
        Self { message, offset }
    }
}

impl std::fmt::Display for PacketError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} at byte {}", self.message, self.offset)
    }
}

impl std::error::Error for PacketError {}

/// `readElement` in `src/network/q2/state.ts`: bounds-checked indexed
/// field access.
pub fn read_element<T>(array: &[T], index: usize) -> Result<T, String>
where
    T: Copy,
{
    array
        .get(index)
        .copied()
        .ok_or_else(|| format!("Q2 field index outside storage: {index}"))
}

/// `DotProduct` in `src/network/q2/state.ts`.
pub fn dot_product(a: &[f32], b: &[f32]) -> Result<f32, String> {
    Ok(read_element(a, 0)? * read_element(b, 0)?
        + read_element(a, 1)? * read_element(b, 1)?
        + read_element(a, 2)? * read_element(b, 2)?)
}

/// `VectorCopy` in `src/network/q2/state.ts`.
pub fn vector_copy(a: &[f32], b: &mut [f32]) {
    b[..3].copy_from_slice(&a[..3]);
}

/// `DotProduct` in `src/network/q2/state.ts` (already present as `dot_product`; exact-name alias).
pub fn dot_product_q2(a: &[f32], b: &[f32]) -> Result<f32, String> {
    dot_product(a, b)
}

/// `VectorCopy` in `src/network/q2/state.ts` (already present as `vector_copy`; exact-name alias).
pub fn vector_copy_q2(a: &[f32], b: &mut [f32]) {
    vector_copy(a, b)
}

/// `vec3` in `src/network/q2/state.ts`.
pub fn vec3(x: f32, y: f32, z: f32) -> [f32; 3] {
    [x, y, z]
}

/// `UsercmdT` (`state.ts`): angles are 16-bit shorts, the rest plain ints.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Q2Usercmd {
    pub server_frame: i32,
    pub msec: i32,
    pub buttons: i32,
    pub angles: [i16; 3],
    pub forwardmove: i32,
    pub sidemove: i32,
    pub upmove: i32,
    pub impulse: i32,
    pub lightlevel: i32,
}

/// `SizeBuf` (`message.ts`): fixed-capacity buffer with overflow
/// guards and a read cursor.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2SzBuf {
    pub allowoverflow: bool,
    pub overflowed: bool,
    pub data: Vec<u8>,
    pub maxsize: usize,
    pub cursize: usize,
    pub readcount: usize,
}

/// `SZ_Init`: bind a fixed backing store (no observer hook here).
pub fn sz_init(buf: &mut Q2SzBuf, data: Vec<u8>, length: usize) {
    buf.allowoverflow = false;
    buf.overflowed = false;
    buf.cursize = 0;
    buf.readcount = 0;
    buf.data = data;
    buf.maxsize = length;
}

/// `SZ_Clear`.
pub fn sz_clear(buf: &mut Q2SzBuf) {
    buf.cursize = 0;
    buf.overflowed = false;
}

/// `SZ_GetSpace`: allocate `length` bytes, honoring allowoverflow
/// reset semantics.
pub fn sz_get_space(buf: &mut Q2SzBuf, length: usize) -> Result<usize, ComError> {
    if buf.cursize + length > buf.maxsize {
        if !buf.allowoverflow {
            return Err(ComError::new(
                ERR_FATAL,
                "SZ_GetSpace: overflow without allowoverflow set".to_string(),
            ));
        }
        if length > buf.maxsize {
            return Err(ComError::new(
                ERR_FATAL,
                format!("SZ_GetSpace: {length} is > full buffer size"),
            ));
        }
        sz_clear(buf);
        buf.overflowed = true;
    }
    let offset = buf.cursize;
    buf.cursize += length;
    Ok(offset)
}

/// `SZ_Write`.
pub fn sz_write(buf: &mut Q2SzBuf, data: &[u8]) -> Result<(), ComError> {
    let offset = sz_get_space(buf, data.len())?;
    buf.data[offset..offset + data.len()].copy_from_slice(data);
    Ok(())
}

/// Low 16 bits of `value` (JS `& 0xff` / `>> 8` byte extraction).
fn low_byte(value: i32, shift: u32) -> u8 {
    ((value as u32 >> shift) & 0xff) as u8
}

/// `SZ_Print`: append NUL-terminated text, merging with a trailing NUL.
pub fn sz_print(buf: &mut Q2SzBuf, text: &str) -> Result<(), ComError> {
    let bytes = string_to_bytes_nul_terminated(text);
    if buf.cursize > 0 {
        if buf.data[buf.cursize - 1] != 0 {
            let offset = sz_get_space(buf, bytes.len())?;
            buf.data[offset..offset + bytes.len()].copy_from_slice(&bytes);
        } else {
            let offset = sz_get_space(buf, bytes.len() - 1)? - 1;
            buf.data[offset..offset + bytes.len()].copy_from_slice(&bytes);
        }
    } else {
        let offset = sz_get_space(buf, bytes.len())?;
        buf.data[offset..offset + bytes.len()].copy_from_slice(&bytes);
    }
    Ok(())
}

/// `stringToBytes`: per UTF-16 code unit, low byte (`charCodeAt & 0xff`).
pub fn string_to_bytes(s: &str) -> Vec<u8> {
    s.encode_utf16().map(|unit| (unit & 0xff) as u8).collect()
}

fn string_to_bytes_nul_terminated(s: &str) -> Vec<u8> {
    let mut out = string_to_bytes(s);
    out.push(0);
    out
}

/// `MSG_WriteChar` / `MSG_WriteByte`.
pub fn msg_write_byte(buf: &mut Q2SzBuf, c: i32) -> Result<(), ComError> {
    let offset = sz_get_space(buf, 1)?;
    buf.data[offset] = low_byte(c, 0);
    Ok(())
}

/// `MSG_WriteShort`.
pub fn msg_write_short(buf: &mut Q2SzBuf, c: i32) -> Result<(), ComError> {
    let offset = sz_get_space(buf, 2)?;
    buf.data[offset] = low_byte(c, 0);
    buf.data[offset + 1] = low_byte(c, 8);
    Ok(())
}

/// `MSG_WriteLong`.
pub fn msg_write_long(buf: &mut Q2SzBuf, c: i32) -> Result<(), ComError> {
    let offset = sz_get_space(buf, 4)?;
    buf.data[offset] = low_byte(c, 0);
    buf.data[offset + 1] = low_byte(c, 8);
    buf.data[offset + 2] = low_byte(c, 16);
    buf.data[offset + 3] = low_byte(c, 24);
    Ok(())
}

/// `MSG_WriteFloat`.
pub fn msg_write_float(buf: &mut Q2SzBuf, f: f32) -> Result<(), ComError> {
    let offset = sz_get_space(buf, 4)?;
    buf.data[offset..offset + 4].copy_from_slice(&f.to_le_bytes());
    Ok(())
}

/// `MSG_WriteLong64`.
pub fn msg_write_long64(buf: &mut Q2SzBuf, c: i64) -> Result<(), ComError> {
    let offset = sz_get_space(buf, 8)?;
    buf.data[offset..offset + 8].copy_from_slice(&c.to_le_bytes());
    Ok(())
}

/// `MSG_WriteString`: null writes a single NUL.
pub fn msg_write_string(buf: &mut Q2SzBuf, s: Option<&str>) -> Result<(), ComError> {
    match s {
        None => sz_write(buf, &[0]),
        Some(s) => sz_write(buf, &string_to_bytes_nul_terminated(s)),
    }
}

/// `MSG_WriteCoord`: short of `trunc(f * 8)`.
pub fn msg_write_coord(buf: &mut Q2SzBuf, f: f32) -> Result<(), ComError> {
    msg_write_short(buf, (f * 8.0).trunc() as i32)
}

/// `MSG_WritePos`.
pub fn msg_write_pos(buf: &mut Q2SzBuf, pos: [f32; 3]) -> Result<(), ComError> {
    for component in pos {
        msg_write_coord(buf, component)?;
    }
    Ok(())
}

/// `MSG_WriteAngle`: `trunc(trunc(f) * 256 / 360) & 255`.
pub fn msg_write_angle(buf: &mut Q2SzBuf, f: f32) -> Result<(), ComError> {
    msg_write_byte(buf, ((f.trunc() * 256.0) / 360.0).trunc() as i32)
}

/// `MSG_WriteAngle16` (`ANGLE2SHORT`).
pub fn msg_write_angle16(buf: &mut Q2SzBuf, f: f32) -> Result<(), ComError> {
    msg_write_short(buf, angle2short(f) as i32)
}

/// `MSG_WriteCoordFlags` in `src/network/q1/message.ts`: float, int32
/// (`Q_rint` of `f * 16`), 24-bit (short plus byte of `trunc(f * 255) % 255`),
/// or short (`Q_rint` of `f * 8`).
pub fn msg_write_coord_flags(buf: &mut Q2SzBuf, f: f32, flags: i32) -> Result<(), ComError> {
    if flags & PRFL_FLOATCOORD != 0 {
        msg_write_float(buf, f)
    } else if flags & PRFL_INT32COORD != 0 {
        msg_write_long(buf, q_rint(f64::from(f) * 16.0) as i32)
    } else if flags & PRFL_24BITCOORD != 0 {
        msg_write_short(buf, f.trunc() as i32)?;
        msg_write_byte(buf, (f * 255.0).trunc() as i32 % 255)
    } else {
        msg_write_short(buf, q_rint(f64::from(f) * 8.0) as i32)
    }
}

/// `MSG_WriteAngleFlags` in `src/network/q1/message.ts`: float, short
/// (`Q_rint` of `f * 65536 / 360`), or byte (`Q_rint` of `f * 256 / 360`).
pub fn msg_write_angle_flags(buf: &mut Q2SzBuf, f: f32, flags: i32) -> Result<(), ComError> {
    if flags & PRFL_FLOATANGLE != 0 {
        msg_write_float(buf, f)
    } else if flags & PRFL_SHORTANGLE != 0 {
        msg_write_short(buf, q_rint(f64::from(f) * 65536.0 / 360.0) as i32)
    } else {
        msg_write_byte(buf, q_rint(f64::from(f) * 256.0 / 360.0) as i32)
    }
}

/// `CM_*` bits (`constants.ts`).
pub const CM_ANGLE1: u8 = 1 << 0;
pub const CM_ANGLE2: u8 = 1 << 1;
pub const CM_ANGLE3: u8 = 1 << 2;
pub const CM_FORWARD: u8 = 1 << 3;
pub const CM_SIDE: u8 = 1 << 4;
pub const CM_UP: u8 = 1 << 5;
pub const CM_BUTTONS: u8 = 1 << 6;
pub const CM_IMPULSE: u8 = 1 << 7;

/// `MSG_WriteDeltaUsercmd` on the Q2 `UsercmdT` shape.
pub fn msg_write_delta_usercmd(
    buf: &mut Q2SzBuf,
    from: &Q2Usercmd,
    cmd: &Q2Usercmd,
) -> Result<(), ComError> {
    let mut bits: u8 = 0;
    if cmd.angles[0] != from.angles[0] {
        bits |= CM_ANGLE1;
    }
    if cmd.angles[1] != from.angles[1] {
        bits |= CM_ANGLE2;
    }
    if cmd.angles[2] != from.angles[2] {
        bits |= CM_ANGLE3;
    }
    if cmd.forwardmove != from.forwardmove {
        bits |= CM_FORWARD;
    }
    if cmd.sidemove != from.sidemove {
        bits |= CM_SIDE;
    }
    if cmd.upmove != from.upmove {
        bits |= CM_UP;
    }
    if cmd.buttons != from.buttons {
        bits |= CM_BUTTONS;
    }
    if cmd.impulse != from.impulse {
        bits |= CM_IMPULSE;
    }
    msg_write_byte(buf, bits as i32)?;
    if bits & CM_ANGLE1 != 0 {
        msg_write_short(buf, cmd.angles[0] as i32)?;
    }
    if bits & CM_ANGLE2 != 0 {
        msg_write_short(buf, cmd.angles[1] as i32)?;
    }
    if bits & CM_ANGLE3 != 0 {
        msg_write_short(buf, cmd.angles[2] as i32)?;
    }
    if bits & CM_FORWARD != 0 {
        msg_write_short(buf, cmd.forwardmove)?;
    }
    if bits & CM_SIDE != 0 {
        msg_write_short(buf, cmd.sidemove)?;
    }
    if bits & CM_UP != 0 {
        msg_write_short(buf, cmd.upmove)?;
    }
    if bits & CM_BUTTONS != 0 {
        msg_write_byte(buf, cmd.buttons)?;
    }
    if bits & CM_IMPULSE != 0 {
        msg_write_byte(buf, cmd.impulse)?;
    }
    msg_write_byte(buf, cmd.msec)?;
    msg_write_byte(buf, cmd.lightlevel)
}

/// `MSG_WriteDir`: nearest `bytedirs` entry, index 0 when directionless
/// (`bestd` starts at 0.0, so a zero vector picks entry 0).
pub fn msg_write_dir(buf: &mut Q2SzBuf, dir: Option<[f32; 3]>) -> Result<(), ComError> {
    let Some(dir) = dir else {
        return msg_write_byte(buf, 0);
    };
    let mut bestd = 0.0f64;
    let mut best = 0usize;
    for (i, candidate) in BYTE_DIRS.iter().enumerate() {
        let dot = candidate[0] * f64::from(dir[0])
            + candidate[1] * f64::from(dir[1])
            + candidate[2] * f64::from(dir[2]);
        if dot > bestd {
            bestd = dot;
            best = i;
        }
    }
    msg_write_byte(buf, best as i32)
}

/// `MSG_BeginReading`.
pub fn msg_begin_reading(buf: &mut Q2SzBuf) {
    buf.readcount = 0;
}

/// `MSG_ReadChar` (sign-extended byte, -1 on underrun).
pub fn msg_read_char(buf: &mut Q2SzBuf) -> i32 {
    let c = if buf.readcount + 1 > buf.cursize {
        -1
    } else {
        i32::from(buf.data[buf.readcount] as i8)
    };
    buf.readcount += 1;
    c
}

/// `MSG_ReadByte` (unsigned byte, -1 on underrun).
pub fn msg_read_byte(buf: &mut Q2SzBuf) -> i32 {
    let c = if buf.readcount + 1 > buf.cursize {
        -1
    } else {
        i32::from(buf.data[buf.readcount])
    };
    buf.readcount += 1;
    c
}

/// `MSG_ReadShort` (sign-extended, -1 on underrun).
pub fn msg_read_short(buf: &mut Q2SzBuf) -> i32 {
    let c = if buf.readcount + 2 > buf.cursize {
        -1
    } else {
        let b0 = i32::from(buf.data[buf.readcount]);
        let b1 = i32::from(buf.data[buf.readcount + 1]);
        ((b0 | (b1 << 8)) << 16) >> 16
    };
    buf.readcount += 2;
    c
}

/// `MSG_ReadWord` (unsigned, -1 on underrun).
pub fn msg_read_word(buf: &mut Q2SzBuf) -> i32 {
    let c = if buf.readcount + 2 > buf.cursize {
        -1
    } else {
        let b0 = i32::from(buf.data[buf.readcount]);
        let b1 = i32::from(buf.data[buf.readcount + 1]);
        b0 | (b1 << 8)
    };
    buf.readcount += 2;
    c
}

/// `MSG_ReadLong` (signed 32-bit, -1 on underrun).
pub fn msg_read_long(buf: &mut Q2SzBuf) -> i32 {
    let c = if buf.readcount + 4 > buf.cursize {
        -1
    } else {
        let b0 = i32::from(buf.data[buf.readcount]);
        let b1 = i32::from(buf.data[buf.readcount + 1]);
        let b2 = i32::from(buf.data[buf.readcount + 2]);
        let b3 = i32::from(buf.data[buf.readcount + 3]);
        b0 | (b1 << 8) | (b2 << 16) | (b3 << 24)
    };
    buf.readcount += 4;
    c
}

/// `MSG_ReadFloat` (-1.0 on underrun).
pub fn msg_read_float(buf: &mut Q2SzBuf) -> f32 {
    let f = if buf.readcount + 4 > buf.cursize {
        -1.0
    } else {
        let mut bytes = [0u8; 4];
        bytes.copy_from_slice(&buf.data[buf.readcount..buf.readcount + 4]);
        f32::from_le_bytes(bytes)
    };
    buf.readcount += 4;
    f
}

/// `MSG_ReadLong64` (-1 on underrun).
pub fn msg_read_long64(buf: &mut Q2SzBuf) -> i64 {
    let c = if buf.readcount + 8 > buf.cursize {
        -1
    } else {
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(&buf.data[buf.readcount..buf.readcount + 8]);
        i64::from_le_bytes(bytes)
    };
    buf.readcount += 8;
    c
}

/// `MSG_ReadString` (NUL-terminated, at most 2047 chars).
pub fn msg_read_string(buf: &mut Q2SzBuf) -> String {
    let mut bytes = Vec::new();
    let mut l = 0usize;
    loop {
        let c = msg_read_char(buf);
        if c == -1 || c == 0 {
            break;
        }
        bytes.push((c & 0xff) as u8);
        l += 1;
        if l >= 2047 {
            break;
        }
    }
    bytes.iter().map(|b| *b as char).collect()
}

/// `MSG_ReadStringLine` (stops at NUL or newline, at most 2047 chars).
pub fn msg_read_string_line(buf: &mut Q2SzBuf) -> String {
    let mut bytes = Vec::new();
    let mut l = 0usize;
    loop {
        let c = msg_read_char(buf);
        if c == -1 || c == 0 || c == 10 {
            break;
        }
        bytes.push((c & 0xff) as u8);
        l += 1;
        if l >= 2047 {
            break;
        }
    }
    bytes.iter().map(|b| *b as char).collect()
}

/// `MSG_ReadCoord`.
pub fn msg_read_coord(buf: &mut Q2SzBuf) -> f32 {
    msg_read_short(buf) as f32 * (1.0 / 8.0)
}

/// `MSG_ReadPos`.
pub fn msg_read_pos(buf: &mut Q2SzBuf) -> [f32; 3] {
    [
        msg_read_coord(buf),
        msg_read_coord(buf),
        msg_read_coord(buf),
    ]
}

/// `MSG_ReadAngle`.
pub fn msg_read_angle(buf: &mut Q2SzBuf) -> f32 {
    msg_read_char(buf) as f32 * (360.0 / 256.0)
}

/// `MSG_ReadAngle16` (`SHORT2ANGLE`).
pub fn msg_read_angle16(buf: &mut Q2SzBuf) -> f32 {
    msg_read_short(buf) as f32 * (360.0 / 65536.0)
}

/// `CoordFlags` in `src/network/q1/message.ts`: float, int32 (`Long / 16`),
/// 24-bit (`Short + Byte / 255`), or short coord.
pub fn msg_read_coord_flags(buf: &mut Q2SzBuf, flags: i32) -> f32 {
    if flags & PRFL_FLOATCOORD != 0 {
        msg_read_float(buf)
    } else if flags & PRFL_INT32COORD != 0 {
        msg_read_long(buf) as f32 / 16.0
    } else if flags & PRFL_24BITCOORD != 0 {
        msg_read_short(buf) as f32 + msg_read_byte(buf) as f32 / 255.0
    } else {
        msg_read_coord(buf)
    }
}

/// `AngleFlags` in `src/network/q1/message.ts`: float, short
/// (`Short * 360 / 65536`), or byte angle.
pub fn msg_read_angle_flags(buf: &mut Q2SzBuf, flags: i32) -> f32 {
    if flags & PRFL_FLOATANGLE != 0 {
        msg_read_float(buf)
    } else if flags & PRFL_SHORTANGLE != 0 {
        msg_read_short(buf) as f32 * (360.0 / 65536.0)
    } else {
        msg_read_angle(buf)
    }
}

/// `MSG_ReadDeltaUsercmd`.
pub fn msg_read_delta_usercmd(buf: &mut Q2SzBuf, from: &Q2Usercmd) -> Q2Usercmd {
    let mut move_cmd = from.clone();
    let bits = msg_read_byte(buf) as u8;
    if bits & CM_ANGLE1 != 0 {
        move_cmd.angles[0] = msg_read_short(buf) as i16;
    }
    if bits & CM_ANGLE2 != 0 {
        move_cmd.angles[1] = msg_read_short(buf) as i16;
    }
    if bits & CM_ANGLE3 != 0 {
        move_cmd.angles[2] = msg_read_short(buf) as i16;
    }
    if bits & CM_FORWARD != 0 {
        move_cmd.forwardmove = msg_read_short(buf);
    }
    if bits & CM_SIDE != 0 {
        move_cmd.sidemove = msg_read_short(buf);
    }
    if bits & CM_UP != 0 {
        move_cmd.upmove = msg_read_short(buf);
    }
    if bits & CM_BUTTONS != 0 {
        move_cmd.buttons = msg_read_byte(buf);
    }
    if bits & CM_IMPULSE != 0 {
        move_cmd.impulse = msg_read_byte(buf);
    }
    move_cmd.msec = msg_read_byte(buf);
    move_cmd.lightlevel = msg_read_byte(buf);
    move_cmd
}

/// `MSG_ReadData`: raw bytes via `MSG_ReadByte & 0xff` (underrun → 255).
pub fn msg_read_data(buf: &mut Q2SzBuf, len: usize) -> Vec<u8> {
    (0..len)
        .map(|_| (msg_read_byte(buf) & 0xff) as u8)
        .collect()
}

/// `MSG_ReadDir` (`ComError(ERR_DROP)` when out of range).
pub fn msg_read_dir(buf: &mut Q2SzBuf) -> Result<[f32; 3], ComError> {
    let b = msg_read_byte(buf);
    if b < 0 || b as usize >= NUM_VERTEX_NORMALS {
        return Err(ComError::new(
            ERR_DROP,
            "MSF_ReadDir: out of range".to_string(),
        ));
    }
    let dir = BYTE_DIRS[b as usize];
    Ok([dir[0] as f32, dir[1] as f32, dir[2] as f32])
}

/// `createMessage`: zeroed fixed buffer (`usize` capacity is inherently
/// a non-negative safe integer in Rust).
pub fn create_message(capacity: usize) -> Q2SzBuf {
    let mut buf = Q2SzBuf {
        allowoverflow: false,
        overflowed: false,
        data: Vec::new(),
        maxsize: 0,
        cursize: 0,
        readcount: 0,
    };
    sz_init(&mut buf, vec![0u8; capacity], capacity);
    buf
}

/// `loadMessage`: wrap existing bytes for reading.
pub fn load_message(bytes: Vec<u8>) -> Q2SzBuf {
    let len = bytes.len();
    let mut buf = Q2SzBuf {
        allowoverflow: false,
        overflowed: false,
        data: Vec::new(),
        maxsize: 0,
        cursize: 0,
        readcount: 0,
    };
    sz_init(&mut buf, bytes, len);
    buf.cursize = len;
    buf
}

/// `messageBytes`.
pub fn message_bytes(buf: &Q2SzBuf) -> Vec<u8> {
    buf.data[..buf.cursize].to_vec()
}

/// `checkMessageRead`.
pub fn check_message_read(buf: &Q2SzBuf) -> Result<(), ComError> {
    if buf.readcount > buf.cursize {
        return Err(ComError::new(
            ERR_DROP,
            "Truncated Quake II message".to_string(),
        ));
    }
    Ok(())
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified superset snapshot and replay stream codec for mixed-era
//! (Q1 / QW / Q2 / Q3) world state.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Magic bytes identifying a unified replay stream (`"QUNI"`).
pub const REPLAY_MAGIC: [u8; 4] = *b"QUNI";

/// Current wire format version for the unified replay stream.
pub const REPLAY_VERSION: u16 = 1;

/// Frame kind tag for a full snapshot payload.
pub const FRAME_KIND_FULL: u8 = 1;

/// Frame kind tag for a delta snapshot payload.
pub const FRAME_KIND_DELTA: u8 = 2;

/// Maximum accepted payload size for a single replay frame (16 MiB).
pub const MAX_REPLAY_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// Maximum entity count allowed in one snapshot or delta section.
pub const MAX_SNAPSHOT_ENTITIES: usize = 65536;

/// Delta field bitmask flags for [`UnifiedEntity`].
pub const DELTA_ERA: u16 = 1 << 0;
pub const DELTA_ORIGIN_X: u16 = 1 << 1;
pub const DELTA_ORIGIN_Y: u16 = 1 << 2;
pub const DELTA_ORIGIN_Z: u16 = 1 << 3;
pub const DELTA_ANGLES_X: u16 = 1 << 4;
pub const DELTA_ANGLES_Y: u16 = 1 << 5;
pub const DELTA_ANGLES_Z: u16 = 1 << 6;
pub const DELTA_MODEL_INDEX: u16 = 1 << 7;
pub const DELTA_FRAME: u16 = 1 << 8;
pub const DELTA_SKIN: u16 = 1 << 9;
pub const DELTA_EFFECTS: u16 = 1 << 10;
pub const DELTA_RENDERFX: u16 = 1 << 11;
pub const DELTA_SOLID: u16 = 1 << 12;
pub const DELTA_SOUND: u16 = 1 << 13;
pub const DELTA_EVENT: u16 = 1 << 14;
pub const DELTA_NEW_ENTITY: u16 = 1 << 15;

const FULL_ENTITY_WIRE_BYTES: usize = 4 + 1 + 12 + 12 + 4 * 8;
const REPLAY_HEADER_BYTES: usize = 6;
const REPLAY_FRAME_HEADER_BYTES: usize = 1 + 8 + 4;

/// Errors returned by the unified snapshot and replay stream codec.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnifiedCodecError {
    UnexpectedEof { expected: usize, available: usize },
    InvalidMagic([u8; 4]),
    UnsupportedVersion(u16),
    InvalidEraTag(u8),
    InvalidFrameKind(u8),
    DuplicateEntityNumber(u32),
    EntityCountOverflow(usize),
    TrailingBytes(usize),
    BaselineSequenceMismatch { expected: u32, actual: u32 },
    UnknownDeltaEntity(u32),
    MissingEraForNewEntity(u32),
    MissingDeltaBaseline { base_sequence: u32 },
    FrameTooLarge(usize),
    TimestampMismatch { frame_ms: u64, payload_ms: u64 },
}

impl fmt::Display for UnifiedCodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedEof {
                expected,
                available,
            } => write!(
                f,
                "unexpected end of input: needed {expected} bytes, only {available} available"
            ),
            Self::InvalidMagic(magic) => write!(f, "invalid replay stream magic: {magic:?}"),
            Self::UnsupportedVersion(version) => {
                write!(f, "unsupported replay stream version: {version}")
            }
            Self::InvalidEraTag(tag) => write!(f, "invalid entity era tag: {tag}"),
            Self::InvalidFrameKind(kind) => write!(f, "invalid replay frame kind: {kind}"),
            Self::DuplicateEntityNumber(number) => {
                write!(f, "duplicate entity number in snapshot: {number}")
            }
            Self::EntityCountOverflow(count) => {
                write!(
                    f,
                    "entity count {count} exceeds limit {MAX_SNAPSHOT_ENTITIES}"
                )
            }
            Self::TrailingBytes(count) => {
                write!(
                    f,
                    "unexpected {count} trailing bytes after snapshot payload"
                )
            }
            Self::BaselineSequenceMismatch { expected, actual } => write!(
                f,
                "delta baseline sequence mismatch: expected {expected}, got {actual}"
            ),
            Self::UnknownDeltaEntity(number) => {
                write!(
                    f,
                    "delta references entity {number} not present in baseline"
                )
            }
            Self::MissingEraForNewEntity(number) => {
                write!(f, "new entity {number} in delta is missing DELTA_ERA flag")
            }
            Self::MissingDeltaBaseline { base_sequence } => {
                write!(
                    f,
                    "replay delta references unknown baseline sequence {base_sequence}"
                )
            }
            Self::FrameTooLarge(size) => {
                write!(
                    f,
                    "replay frame payload size {size} exceeds limit {MAX_REPLAY_FRAME_BYTES}"
                )
            }
            Self::TimestampMismatch {
                frame_ms,
                payload_ms,
            } => write!(
                f,
                "replay frame timestamp {frame_ms} disagrees with snapshot timestamp {payload_ms}"
            ),
        }
    }
}

impl std::error::Error for UnifiedCodecError {}

/// Per-era origin tag identifying which Quake protocol produced an entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum EntityEra {
    Q1 = 1,
    Qw = 2,
    Q2 = 3,
    Q3 = 4,
}

impl EntityEra {
    /// Wire byte representation of the era tag.
    pub fn to_wire(self) -> u8 {
        self as u8
    }

    /// Parses a wire byte into an [`EntityEra`].
    pub fn from_wire(tag: u8) -> Result<Self, UnifiedCodecError> {
        match tag {
            1 => Ok(Self::Q1),
            2 => Ok(Self::Qw),
            3 => Ok(Self::Q2),
            4 => Ok(Self::Q3),
            other => Err(UnifiedCodecError::InvalidEraTag(other)),
        }
    }
}

/// Superset entity state spanning Q1, QW, Q2, and Q3 wire fields.
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedEntity {
    pub number: u32,
    pub era: EntityEra,
    pub origin: [f32; 3],
    pub angles: [f32; 3],
    pub model_index: u32,
    pub frame: u32,
    pub skin: u32,
    pub effects: u32,
    pub renderfx: u32,
    pub solid: u32,
    pub sound: u32,
    pub event: u32,
}

impl UnifiedEntity {
    /// Creates a zero-initialized entity with the given number and era tag.
    pub fn zero(number: u32, era: EntityEra) -> Self {
        Self {
            number,
            era,
            origin: [0.0; 3],
            angles: [0.0; 3],
            model_index: 0,
            frame: 0,
            skin: 0,
            effects: 0,
            renderfx: 0,
            solid: 0,
            sound: 0,
            event: 0,
        }
    }
}

/// Complete mixed-era world snapshot at a given sequence and timestamp.
#[derive(Clone, Debug, PartialEq)]
pub struct UnifiedSnapshot {
    pub sequence: u32,
    pub timestamp_ms: u64,
    pub entities: Vec<UnifiedEntity>,
}

/// Decoded delta header metadata (usable without a baseline to inspect base sequence).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeltaHeader {
    pub base_sequence: u32,
    pub sequence: u32,
    pub timestamp_ms: u64,
}

/// Replay stream frame type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayFrameKind {
    Full,
    Delta,
}

/// One framed record read from a unified replay stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayFrame {
    pub kind: ReplayFrameKind,
    pub timestamp_ms: u64,
    pub payload: Vec<u8>,
}

struct Cursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.offset)
    }

    fn read_exact<const N: usize>(&mut self) -> Result<[u8; N], UnifiedCodecError> {
        let available = self.remaining();
        if available < N {
            return Err(UnifiedCodecError::UnexpectedEof {
                expected: N,
                available,
            });
        }
        let mut out = [0u8; N];
        out.copy_from_slice(&self.bytes[self.offset..self.offset + N]);
        self.offset += N;
        Ok(out)
    }

    fn read_u8(&mut self) -> Result<u8, UnifiedCodecError> {
        Ok(self.read_exact::<1>()?[0])
    }

    fn read_u16(&mut self) -> Result<u16, UnifiedCodecError> {
        Ok(u16::from_le_bytes(self.read_exact::<2>()?))
    }

    fn read_u32(&mut self) -> Result<u32, UnifiedCodecError> {
        Ok(u32::from_le_bytes(self.read_exact::<4>()?))
    }

    fn read_u64(&mut self) -> Result<u64, UnifiedCodecError> {
        Ok(u64::from_le_bytes(self.read_exact::<8>()?))
    }

    fn read_f32(&mut self) -> Result<f32, UnifiedCodecError> {
        Ok(f32::from_le_bytes(self.read_exact::<4>()?))
    }

    fn finish(self) -> Result<(), UnifiedCodecError> {
        let trailing = self.remaining();
        if trailing != 0 {
            return Err(UnifiedCodecError::TrailingBytes(trailing));
        }
        Ok(())
    }
}

fn index_entities(
    entities: &[UnifiedEntity],
) -> Result<BTreeMap<u32, &UnifiedEntity>, UnifiedCodecError> {
    if entities.len() > MAX_SNAPSHOT_ENTITIES {
        return Err(UnifiedCodecError::EntityCountOverflow(entities.len()));
    }
    let mut map = BTreeMap::new();
    for entity in entities {
        if map.insert(entity.number, entity).is_some() {
            return Err(UnifiedCodecError::DuplicateEntityNumber(entity.number));
        }
    }
    Ok(map)
}

fn write_full_entity(out: &mut Vec<u8>, entity: &UnifiedEntity) {
    out.extend_from_slice(&entity.number.to_le_bytes());
    out.push(entity.era.to_wire());
    for coord in entity.origin {
        out.extend_from_slice(&coord.to_le_bytes());
    }
    for angle in entity.angles {
        out.extend_from_slice(&angle.to_le_bytes());
    }
    out.extend_from_slice(&entity.model_index.to_le_bytes());
    out.extend_from_slice(&entity.frame.to_le_bytes());
    out.extend_from_slice(&entity.skin.to_le_bytes());
    out.extend_from_slice(&entity.effects.to_le_bytes());
    out.extend_from_slice(&entity.renderfx.to_le_bytes());
    out.extend_from_slice(&entity.solid.to_le_bytes());
    out.extend_from_slice(&entity.sound.to_le_bytes());
    out.extend_from_slice(&entity.event.to_le_bytes());
}

fn read_full_entity(cursor: &mut Cursor<'_>) -> Result<UnifiedEntity, UnifiedCodecError> {
    let number = cursor.read_u32()?;
    let era = EntityEra::from_wire(cursor.read_u8()?)?;
    let origin = [cursor.read_f32()?, cursor.read_f32()?, cursor.read_f32()?];
    let angles = [cursor.read_f32()?, cursor.read_f32()?, cursor.read_f32()?];
    let model_index = cursor.read_u32()?;
    let frame = cursor.read_u32()?;
    let skin = cursor.read_u32()?;
    let effects = cursor.read_u32()?;
    let renderfx = cursor.read_u32()?;
    let solid = cursor.read_u32()?;
    let sound = cursor.read_u32()?;
    let event = cursor.read_u32()?;
    Ok(UnifiedEntity {
        number,
        era,
        origin,
        angles,
        model_index,
        frame,
        skin,
        effects,
        renderfx,
        solid,
        sound,
        event,
    })
}

/// Computes the field-difference bitmask between `base` and `target`.
pub fn compute_entity_delta_mask(base: &UnifiedEntity, target: &UnifiedEntity) -> u16 {
    let mut mask = 0u16;
    if base.era != target.era {
        mask |= DELTA_ERA;
    }
    if base.origin[0].to_bits() != target.origin[0].to_bits() {
        mask |= DELTA_ORIGIN_X;
    }
    if base.origin[1].to_bits() != target.origin[1].to_bits() {
        mask |= DELTA_ORIGIN_Y;
    }
    if base.origin[2].to_bits() != target.origin[2].to_bits() {
        mask |= DELTA_ORIGIN_Z;
    }
    if base.angles[0].to_bits() != target.angles[0].to_bits() {
        mask |= DELTA_ANGLES_X;
    }
    if base.angles[1].to_bits() != target.angles[1].to_bits() {
        mask |= DELTA_ANGLES_Y;
    }
    if base.angles[2].to_bits() != target.angles[2].to_bits() {
        mask |= DELTA_ANGLES_Z;
    }
    if base.model_index != target.model_index {
        mask |= DELTA_MODEL_INDEX;
    }
    if base.frame != target.frame {
        mask |= DELTA_FRAME;
    }
    if base.skin != target.skin {
        mask |= DELTA_SKIN;
    }
    if base.effects != target.effects {
        mask |= DELTA_EFFECTS;
    }
    if base.renderfx != target.renderfx {
        mask |= DELTA_RENDERFX;
    }
    if base.solid != target.solid {
        mask |= DELTA_SOLID;
    }
    if base.sound != target.sound {
        mask |= DELTA_SOUND;
    }
    if base.event != target.event {
        mask |= DELTA_EVENT;
    }
    mask
}

fn write_masked_fields(out: &mut Vec<u8>, entity: &UnifiedEntity, mask: u16) {
    if mask & DELTA_ERA != 0 {
        out.push(entity.era.to_wire());
    }
    if mask & DELTA_ORIGIN_X != 0 {
        out.extend_from_slice(&entity.origin[0].to_le_bytes());
    }
    if mask & DELTA_ORIGIN_Y != 0 {
        out.extend_from_slice(&entity.origin[1].to_le_bytes());
    }
    if mask & DELTA_ORIGIN_Z != 0 {
        out.extend_from_slice(&entity.origin[2].to_le_bytes());
    }
    if mask & DELTA_ANGLES_X != 0 {
        out.extend_from_slice(&entity.angles[0].to_le_bytes());
    }
    if mask & DELTA_ANGLES_Y != 0 {
        out.extend_from_slice(&entity.angles[1].to_le_bytes());
    }
    if mask & DELTA_ANGLES_Z != 0 {
        out.extend_from_slice(&entity.angles[2].to_le_bytes());
    }
    if mask & DELTA_MODEL_INDEX != 0 {
        out.extend_from_slice(&entity.model_index.to_le_bytes());
    }
    if mask & DELTA_FRAME != 0 {
        out.extend_from_slice(&entity.frame.to_le_bytes());
    }
    if mask & DELTA_SKIN != 0 {
        out.extend_from_slice(&entity.skin.to_le_bytes());
    }
    if mask & DELTA_EFFECTS != 0 {
        out.extend_from_slice(&entity.effects.to_le_bytes());
    }
    if mask & DELTA_RENDERFX != 0 {
        out.extend_from_slice(&entity.renderfx.to_le_bytes());
    }
    if mask & DELTA_SOLID != 0 {
        out.extend_from_slice(&entity.solid.to_le_bytes());
    }
    if mask & DELTA_SOUND != 0 {
        out.extend_from_slice(&entity.sound.to_le_bytes());
    }
    if mask & DELTA_EVENT != 0 {
        out.extend_from_slice(&entity.event.to_le_bytes());
    }
}

fn read_masked_fields(
    cursor: &mut Cursor<'_>,
    entity: &mut UnifiedEntity,
    mask: u16,
) -> Result<(), UnifiedCodecError> {
    if mask & DELTA_ERA != 0 {
        entity.era = EntityEra::from_wire(cursor.read_u8()?)?;
    }
    if mask & DELTA_ORIGIN_X != 0 {
        entity.origin[0] = cursor.read_f32()?;
    }
    if mask & DELTA_ORIGIN_Y != 0 {
        entity.origin[1] = cursor.read_f32()?;
    }
    if mask & DELTA_ORIGIN_Z != 0 {
        entity.origin[2] = cursor.read_f32()?;
    }
    if mask & DELTA_ANGLES_X != 0 {
        entity.angles[0] = cursor.read_f32()?;
    }
    if mask & DELTA_ANGLES_Y != 0 {
        entity.angles[1] = cursor.read_f32()?;
    }
    if mask & DELTA_ANGLES_Z != 0 {
        entity.angles[2] = cursor.read_f32()?;
    }
    if mask & DELTA_MODEL_INDEX != 0 {
        entity.model_index = cursor.read_u32()?;
    }
    if mask & DELTA_FRAME != 0 {
        entity.frame = cursor.read_u32()?;
    }
    if mask & DELTA_SKIN != 0 {
        entity.skin = cursor.read_u32()?;
    }
    if mask & DELTA_EFFECTS != 0 {
        entity.effects = cursor.read_u32()?;
    }
    if mask & DELTA_RENDERFX != 0 {
        entity.renderfx = cursor.read_u32()?;
    }
    if mask & DELTA_SOLID != 0 {
        entity.solid = cursor.read_u32()?;
    }
    if mask & DELTA_SOUND != 0 {
        entity.sound = cursor.read_u32()?;
    }
    if mask & DELTA_EVENT != 0 {
        entity.event = cursor.read_u32()?;
    }
    Ok(())
}

/// Encodes a complete [`UnifiedSnapshot`] in canonical entity-number order.
pub fn encode_full_snapshot(snapshot: &UnifiedSnapshot) -> Result<Vec<u8>, UnifiedCodecError> {
    let ordered = index_entities(&snapshot.entities)?;
    let count = ordered.len();
    let mut out = Vec::with_capacity(16 + count * FULL_ENTITY_WIRE_BYTES);
    out.extend_from_slice(&snapshot.sequence.to_le_bytes());
    out.extend_from_slice(&snapshot.timestamp_ms.to_le_bytes());
    out.extend_from_slice(&(count as u32).to_le_bytes());
    for entity in ordered.values() {
        write_full_entity(&mut out, entity);
    }
    Ok(out)
}

/// Decodes a complete [`UnifiedSnapshot`] produced by [`encode_full_snapshot`].
pub fn decode_full_snapshot(bytes: &[u8]) -> Result<UnifiedSnapshot, UnifiedCodecError> {
    let mut cursor = Cursor::new(bytes);
    let sequence = cursor.read_u32()?;
    let timestamp_ms = cursor.read_u64()?;
    let count = cursor.read_u32()? as usize;
    if count > MAX_SNAPSHOT_ENTITIES {
        return Err(UnifiedCodecError::EntityCountOverflow(count));
    }
    let min_bytes = count.saturating_mul(FULL_ENTITY_WIRE_BYTES);
    if cursor.remaining() < min_bytes {
        return Err(UnifiedCodecError::UnexpectedEof {
            expected: min_bytes,
            available: cursor.remaining(),
        });
    }
    let mut seen = BTreeSet::new();
    let mut entities = Vec::with_capacity(count);
    for _ in 0..count {
        let entity = read_full_entity(&mut cursor)?;
        if !seen.insert(entity.number) {
            return Err(UnifiedCodecError::DuplicateEntityNumber(entity.number));
        }
        entities.push(entity);
    }
    cursor.finish()?;
    Ok(UnifiedSnapshot {
        sequence,
        timestamp_ms,
        entities,
    })
}

/// Reads the header fields (`base_sequence`, `sequence`, `timestamp_ms`) of a delta payload.
pub fn peek_delta_header(bytes: &[u8]) -> Result<DeltaHeader, UnifiedCodecError> {
    let mut cursor = Cursor::new(bytes);
    let base_sequence = cursor.read_u32()?;
    let sequence = cursor.read_u32()?;
    let timestamp_ms = cursor.read_u64()?;
    Ok(DeltaHeader {
        base_sequence,
        sequence,
        timestamp_ms,
    })
}

/// Encodes `current` as a bitmasked delta (changed fields + removals) against `baseline`.
pub fn encode_delta_snapshot(
    baseline: &UnifiedSnapshot,
    current: &UnifiedSnapshot,
) -> Result<Vec<u8>, UnifiedCodecError> {
    let base_map = index_entities(&baseline.entities)?;
    let curr_map = index_entities(&current.entities)?;

    let mut removed: Vec<u32> = Vec::new();
    for &number in base_map.keys() {
        if !curr_map.contains_key(&number) {
            removed.push(number);
        }
    }

    let mut changed: Vec<(&UnifiedEntity, u16)> = Vec::new();
    for (&number, &target) in &curr_map {
        match base_map.get(&number) {
            Some(&base) => {
                let mask = compute_entity_delta_mask(base, target);
                if mask != 0 {
                    changed.push((target, mask));
                }
            }
            None => {
                let zero = UnifiedEntity::zero(number, target.era);
                let mask = compute_entity_delta_mask(&zero, target) | DELTA_NEW_ENTITY | DELTA_ERA;
                changed.push((target, mask));
            }
        }
    }

    let mut out = Vec::with_capacity(24 + removed.len() * 4 + changed.len() * 16);
    out.extend_from_slice(&baseline.sequence.to_le_bytes());
    out.extend_from_slice(&current.sequence.to_le_bytes());
    out.extend_from_slice(&current.timestamp_ms.to_le_bytes());
    out.extend_from_slice(&(removed.len() as u32).to_le_bytes());
    for number in removed {
        out.extend_from_slice(&number.to_le_bytes());
    }
    out.extend_from_slice(&(changed.len() as u32).to_le_bytes());
    for (entity, mask) in changed {
        out.extend_from_slice(&entity.number.to_le_bytes());
        out.extend_from_slice(&mask.to_le_bytes());
        write_masked_fields(&mut out, entity, mask);
    }
    Ok(out)
}

/// Applies an encoded delta payload against `baseline`, returning the reconstructed snapshot.
pub fn decode_delta_snapshot(
    baseline: &UnifiedSnapshot,
    bytes: &[u8],
) -> Result<UnifiedSnapshot, UnifiedCodecError> {
    let mut cursor = Cursor::new(bytes);
    let base_sequence = cursor.read_u32()?;
    if base_sequence != baseline.sequence {
        return Err(UnifiedCodecError::BaselineSequenceMismatch {
            expected: baseline.sequence,
            actual: base_sequence,
        });
    }
    let sequence = cursor.read_u32()?;
    let timestamp_ms = cursor.read_u64()?;

    let mut entities: BTreeMap<u32, UnifiedEntity> = BTreeMap::new();
    for entity in &baseline.entities {
        if entities.insert(entity.number, entity.clone()).is_some() {
            return Err(UnifiedCodecError::DuplicateEntityNumber(entity.number));
        }
    }

    let removed_count = cursor.read_u32()? as usize;
    if removed_count > MAX_SNAPSHOT_ENTITIES {
        return Err(UnifiedCodecError::EntityCountOverflow(removed_count));
    }
    let min_removed_bytes = removed_count.saturating_mul(4);
    if cursor.remaining() < min_removed_bytes {
        return Err(UnifiedCodecError::UnexpectedEof {
            expected: min_removed_bytes,
            available: cursor.remaining(),
        });
    }
    for _ in 0..removed_count {
        let number = cursor.read_u32()?;
        entities.remove(&number);
    }

    let changed_count = cursor.read_u32()? as usize;
    if changed_count > MAX_SNAPSHOT_ENTITIES {
        return Err(UnifiedCodecError::EntityCountOverflow(changed_count));
    }
    let mut seen_changed = BTreeSet::new();
    for _ in 0..changed_count {
        let number = cursor.read_u32()?;
        if !seen_changed.insert(number) {
            return Err(UnifiedCodecError::DuplicateEntityNumber(number));
        }
        let mask = cursor.read_u16()?;
        let mut entity = if mask & DELTA_NEW_ENTITY != 0 {
            if mask & DELTA_ERA == 0 {
                return Err(UnifiedCodecError::MissingEraForNewEntity(number));
            }
            UnifiedEntity::zero(number, EntityEra::Q1)
        } else {
            entities
                .get(&number)
                .cloned()
                .ok_or(UnifiedCodecError::UnknownDeltaEntity(number))?
        };
        read_masked_fields(&mut cursor, &mut entity, mask)?;
        entities.insert(number, entity);
    }

    if entities.len() > MAX_SNAPSHOT_ENTITIES {
        return Err(UnifiedCodecError::EntityCountOverflow(entities.len()));
    }
    cursor.finish()?;
    Ok(UnifiedSnapshot {
        sequence,
        timestamp_ms,
        entities: entities.into_values().collect(),
    })
}

/// Framed writer for unified mixed-era replay streams.
#[derive(Clone, Debug)]
pub struct ReplayStreamWriter {
    buffer: Vec<u8>,
}

impl Default for ReplayStreamWriter {
    fn default() -> Self {
        Self::new()
    }
}

impl ReplayStreamWriter {
    /// Starts a new replay stream with the `QUNI` magic + version header.
    pub fn new() -> Self {
        let mut buffer = Vec::with_capacity(REPLAY_HEADER_BYTES + 256);
        buffer.extend_from_slice(&REPLAY_MAGIC);
        buffer.extend_from_slice(&REPLAY_VERSION.to_le_bytes());
        Self { buffer }
    }

    /// Appends a framed full snapshot record.
    pub fn write_full(&mut self, snapshot: &UnifiedSnapshot) -> Result<(), UnifiedCodecError> {
        let payload = encode_full_snapshot(snapshot)?;
        self.write_frame(FRAME_KIND_FULL, snapshot.timestamp_ms, &payload)
    }

    /// Appends a framed delta snapshot record against `baseline`.
    pub fn write_delta(
        &mut self,
        baseline: &UnifiedSnapshot,
        current: &UnifiedSnapshot,
    ) -> Result<(), UnifiedCodecError> {
        let payload = encode_delta_snapshot(baseline, current)?;
        self.write_frame(FRAME_KIND_DELTA, current.timestamp_ms, &payload)
    }

    fn write_frame(
        &mut self,
        kind: u8,
        timestamp_ms: u64,
        payload: &[u8],
    ) -> Result<(), UnifiedCodecError> {
        if payload.len() > MAX_REPLAY_FRAME_BYTES {
            return Err(UnifiedCodecError::FrameTooLarge(payload.len()));
        }
        self.buffer.push(kind);
        self.buffer.extend_from_slice(&timestamp_ms.to_le_bytes());
        self.buffer
            .extend_from_slice(&(payload.len() as u32).to_le_bytes());
        self.buffer.extend_from_slice(payload);
        Ok(())
    }

    /// Borrows the encoded replay bytes so far.
    pub fn as_bytes(&self) -> &[u8] {
        &self.buffer
    }

    /// Consumes the writer and returns the complete replay stream bytes.
    pub fn into_bytes(self) -> Vec<u8> {
        self.buffer
    }
}

/// Streaming iterator over framed records in a unified replay stream.
#[derive(Clone, Debug)]
pub struct ReplayStreamReader<'a> {
    bytes: &'a [u8],
    offset: usize,
    version: u16,
    halted: bool,
}

impl<'a> ReplayStreamReader<'a> {
    /// Parses and validates the replay stream header (`magic` + `version`).
    pub fn new(bytes: &'a [u8]) -> Result<Self, UnifiedCodecError> {
        let mut cursor = Cursor::new(bytes);
        let magic = cursor.read_exact::<4>()?;
        if magic != REPLAY_MAGIC {
            return Err(UnifiedCodecError::InvalidMagic(magic));
        }
        let version = cursor.read_u16()?;
        if version != REPLAY_VERSION {
            return Err(UnifiedCodecError::UnsupportedVersion(version));
        }
        Ok(Self {
            bytes,
            offset: REPLAY_HEADER_BYTES,
            version,
            halted: false,
        })
    }

    /// Stream format version read from the header.
    pub fn version(&self) -> u16 {
        self.version
    }

    /// Current byte offset within the underlying stream.
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// Wraps this frame reader into an iterator that reconstructs full [`UnifiedSnapshot`]s.
    pub fn into_snapshots(self) -> ReplaySnapshotIter<'a> {
        ReplaySnapshotIter {
            reader: self,
            history: BTreeMap::new(),
        }
    }
}

impl Iterator for ReplayStreamReader<'_> {
    type Item = Result<ReplayFrame, UnifiedCodecError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.halted || self.offset >= self.bytes.len() {
            return None;
        }
        let available = self.bytes.len() - self.offset;
        if available < REPLAY_FRAME_HEADER_BYTES {
            self.halted = true;
            return Some(Err(UnifiedCodecError::UnexpectedEof {
                expected: REPLAY_FRAME_HEADER_BYTES,
                available,
            }));
        }

        let mut cursor = Cursor::new(&self.bytes[self.offset..]);
        let kind_byte = match cursor.read_u8() {
            Ok(v) => v,
            Err(e) => {
                self.halted = true;
                return Some(Err(e));
            }
        };
        let kind = match kind_byte {
            FRAME_KIND_FULL => ReplayFrameKind::Full,
            FRAME_KIND_DELTA => ReplayFrameKind::Delta,
            other => {
                self.halted = true;
                return Some(Err(UnifiedCodecError::InvalidFrameKind(other)));
            }
        };
        let timestamp_ms = match cursor.read_u64() {
            Ok(v) => v,
            Err(e) => {
                self.halted = true;
                return Some(Err(e));
            }
        };
        let payload_len = match cursor.read_u32() {
            Ok(v) => v as usize,
            Err(e) => {
                self.halted = true;
                return Some(Err(e));
            }
        };
        if payload_len > MAX_REPLAY_FRAME_BYTES {
            self.halted = true;
            return Some(Err(UnifiedCodecError::FrameTooLarge(payload_len)));
        }
        let remaining_after_header = cursor.remaining();
        if remaining_after_header < payload_len {
            self.halted = true;
            return Some(Err(UnifiedCodecError::UnexpectedEof {
                expected: payload_len,
                available: remaining_after_header,
            }));
        }

        let payload_start = self.offset + REPLAY_FRAME_HEADER_BYTES;
        let payload_end = payload_start + payload_len;
        let payload = self.bytes[payload_start..payload_end].to_vec();
        self.offset = payload_end;

        Some(Ok(ReplayFrame {
            kind,
            timestamp_ms,
            payload,
        }))
    }
}

/// Iterator that decodes full and delta frames in a replay stream into [`UnifiedSnapshot`]s.
pub struct ReplaySnapshotIter<'a> {
    reader: ReplayStreamReader<'a>,
    history: BTreeMap<u32, UnifiedSnapshot>,
}

impl Iterator for ReplaySnapshotIter<'_> {
    type Item = Result<UnifiedSnapshot, UnifiedCodecError>;

    fn next(&mut self) -> Option<Self::Item> {
        let frame = match self.reader.next()? {
            Ok(frame) => frame,
            Err(err) => return Some(Err(err)),
        };
        let decoded = match frame.kind {
            ReplayFrameKind::Full => decode_full_snapshot(&frame.payload),
            ReplayFrameKind::Delta => {
                let header = match peek_delta_header(&frame.payload) {
                    Ok(h) => h,
                    Err(err) => return Some(Err(err)),
                };
                match self.history.get(&header.base_sequence) {
                    Some(baseline) => decode_delta_snapshot(baseline, &frame.payload),
                    None => Err(UnifiedCodecError::MissingDeltaBaseline {
                        base_sequence: header.base_sequence,
                    }),
                }
            }
        };
        match decoded {
            Ok(snapshot) => {
                if snapshot.timestamp_ms != frame.timestamp_ms {
                    return Some(Err(UnifiedCodecError::TimestampMismatch {
                        frame_ms: frame.timestamp_ms,
                        payload_ms: snapshot.timestamp_ms,
                    }));
                }
                self.history.insert(snapshot.sequence, snapshot.clone());
                Some(Ok(snapshot))
            }
            Err(err) => Some(Err(err)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entity(number: u32, era: EntityEra) -> UnifiedEntity {
        UnifiedEntity {
            number,
            era,
            origin: [128.5 * number as f32, -64.25, 32.0],
            angles: [15.0, 90.0 * (number % 4) as f32, -3.5],
            model_index: 10 + number,
            frame: number * 2,
            skin: number % 5,
            effects: 0x0001_0000 | number,
            renderfx: 0x0000_0040,
            solid: 0x0004_0208,
            sound: 7 + (number % 3),
            event: number % 16,
        }
    }

    #[test]
    fn roundtrip_full_snapshot_mixed_eras() {
        let snapshot = UnifiedSnapshot {
            sequence: 42,
            timestamp_ms: 123_456,
            entities: vec![
                sample_entity(1, EntityEra::Q1),
                sample_entity(2, EntityEra::Qw),
                sample_entity(7, EntityEra::Q2),
                sample_entity(19, EntityEra::Q3),
            ],
        };

        let wire = encode_full_snapshot(&snapshot).expect("encode full snapshot");
        let decoded = decode_full_snapshot(&wire).expect("decode full snapshot");
        assert_eq!(decoded, snapshot);
    }

    #[test]
    fn roundtrip_delta_changed_fields_and_new_entity() {
        let base = UnifiedSnapshot {
            sequence: 10,
            timestamp_ms: 1000,
            entities: vec![
                sample_entity(1, EntityEra::Q1),
                sample_entity(2, EntityEra::Q2),
            ],
        };

        let mut moved = sample_entity(1, EntityEra::Q1);
        moved.origin[0] = 512.0;
        moved.frame = 99;
        moved.event = 11;

        let mut era_shifted = sample_entity(2, EntityEra::Q3);
        era_shifted.renderfx = 0x1234;
        era_shifted.sound = 42;

        let spawned = sample_entity(5, EntityEra::Qw);

        let next = UnifiedSnapshot {
            sequence: 11,
            timestamp_ms: 1050,
            entities: vec![moved, era_shifted, spawned],
        };

        let delta_wire = encode_delta_snapshot(&base, &next).expect("encode delta");
        let full_wire = encode_full_snapshot(&next).expect("encode full");
        assert!(
            delta_wire.len() < full_wire.len(),
            "delta ({}) should be smaller than full ({})",
            delta_wire.len(),
            full_wire.len()
        );

        let header = peek_delta_header(&delta_wire).expect("peek delta header");
        assert_eq!(header.base_sequence, 10);
        assert_eq!(header.sequence, 11);
        assert_eq!(header.timestamp_ms, 1050);

        let decoded = decode_delta_snapshot(&base, &delta_wire).expect("decode delta");
        assert_eq!(decoded, next);
    }

    #[test]
    fn roundtrip_delta_entity_removal_and_unchanged() {
        let base = UnifiedSnapshot {
            sequence: 20,
            timestamp_ms: 2000,
            entities: vec![
                sample_entity(1, EntityEra::Q1),
                sample_entity(2, EntityEra::Qw),
                sample_entity(3, EntityEra::Q2),
                sample_entity(4, EntityEra::Q3),
            ],
        };

        let next = UnifiedSnapshot {
            sequence: 21,
            timestamp_ms: 2033,
            entities: vec![
                sample_entity(1, EntityEra::Q1),
                sample_entity(4, EntityEra::Q3),
            ],
        };

        let delta = encode_delta_snapshot(&base, &next).expect("encode removal delta");
        let decoded = decode_delta_snapshot(&base, &delta).expect("decode removal delta");
        assert_eq!(decoded, next);

        let empty_next = UnifiedSnapshot {
            sequence: 22,
            timestamp_ms: 2066,
            entities: Vec::new(),
        };
        let remove_all = encode_delta_snapshot(&next, &empty_next).expect("encode remove all");
        let decoded_empty = decode_delta_snapshot(&next, &remove_all).expect("decode remove all");
        assert_eq!(decoded_empty, empty_next);
    }

    #[test]
    fn roundtrip_replay_stream_mixed_full_and_delta() {
        let s0 = UnifiedSnapshot {
            sequence: 1,
            timestamp_ms: 100,
            entities: vec![
                sample_entity(1, EntityEra::Q1),
                sample_entity(2, EntityEra::Qw),
            ],
        };
        let mut e1 = sample_entity(1, EntityEra::Q1);
        e1.origin = [10.0, 20.0, 30.0];
        let s1 = UnifiedSnapshot {
            sequence: 2,
            timestamp_ms: 150,
            entities: vec![e1.clone(), sample_entity(3, EntityEra::Q2)],
        };
        let s2 = UnifiedSnapshot {
            sequence: 3,
            timestamp_ms: 200,
            entities: vec![
                e1,
                sample_entity(3, EntityEra::Q2),
                sample_entity(9, EntityEra::Q3),
            ],
        };

        let mut writer = ReplayStreamWriter::new();
        writer.write_full(&s0).expect("write s0");
        writer.write_delta(&s0, &s1).expect("write delta s0->s1");
        writer.write_delta(&s1, &s2).expect("write delta s1->s2");
        writer.write_full(&s2).expect("write keyframe s2");
        let stream = writer.into_bytes();

        assert_eq!(&stream[..4], &REPLAY_MAGIC);
        assert_eq!(u16::from_le_bytes([stream[4], stream[5]]), REPLAY_VERSION);

        let reader = ReplayStreamReader::new(&stream).expect("open stream");
        assert_eq!(reader.version(), REPLAY_VERSION);
        let frames: Vec<ReplayFrame> = reader
            .collect::<Result<Vec<_>, _>>()
            .expect("read all frames");
        assert_eq!(frames.len(), 4);
        assert_eq!(frames[0].kind, ReplayFrameKind::Full);
        assert_eq!(frames[1].kind, ReplayFrameKind::Delta);
        assert_eq!(frames[2].kind, ReplayFrameKind::Delta);
        assert_eq!(frames[3].kind, ReplayFrameKind::Full);
        assert_eq!(frames[1].timestamp_ms, 150);

        let decoded: Vec<UnifiedSnapshot> = ReplayStreamReader::new(&stream)
            .expect("reopen stream")
            .into_snapshots()
            .collect::<Result<Vec<_>, _>>()
            .expect("decode all snapshots");
        assert_eq!(decoded, vec![s0, s1, s2.clone(), s2]);
    }

    #[test]
    fn truncation_and_corruption_errors() {
        let s0 = UnifiedSnapshot {
            sequence: 1,
            timestamp_ms: 500,
            entities: vec![
                sample_entity(1, EntityEra::Q1),
                sample_entity(2, EntityEra::Q3),
            ],
        };
        let mut s1 = s0.clone();
        s1.sequence = 2;
        s1.timestamp_ms = 550;
        s1.entities[0].origin[2] = 999.0;

        // Full snapshot truncation at every byte boundary must error cleanly.
        let full_wire = encode_full_snapshot(&s0).expect("encode full");
        for cut in 0..full_wire.len() {
            let err = decode_full_snapshot(&full_wire[..cut]).expect_err("truncated full");
            assert!(matches!(err, UnifiedCodecError::UnexpectedEof { .. }));
        }
        let mut full_trailing = full_wire.clone();
        full_trailing.push(0xaa);
        assert_eq!(
            decode_full_snapshot(&full_trailing),
            Err(UnifiedCodecError::TrailingBytes(1))
        );

        // Delta truncation at every byte boundary must error cleanly.
        let delta_wire = encode_delta_snapshot(&s0, &s1).expect("encode delta");
        for cut in 0..delta_wire.len() {
            let err = decode_delta_snapshot(&s0, &delta_wire[..cut]).expect_err("truncated delta");
            assert!(matches!(
                err,
                UnifiedCodecError::UnexpectedEof { .. }
                    | UnifiedCodecError::BaselineSequenceMismatch { .. }
            ));
        }

        // Baseline sequence mismatch.
        let mut wrong_base = s0.clone();
        wrong_base.sequence = 99;
        assert_eq!(
            decode_delta_snapshot(&wrong_base, &delta_wire),
            Err(UnifiedCodecError::BaselineSequenceMismatch {
                expected: 99,
                actual: 1,
            })
        );

        // Stream header errors.
        assert!(matches!(
            ReplayStreamReader::new(b"QU"),
            Err(UnifiedCodecError::UnexpectedEof { .. })
        ));
        assert_eq!(
            ReplayStreamReader::new(b"BAD!\x01\x00").unwrap_err(),
            UnifiedCodecError::InvalidMagic(*b"BAD!")
        );
        assert_eq!(
            ReplayStreamReader::new(b"QUNI\x02\x00").unwrap_err(),
            UnifiedCodecError::UnsupportedVersion(2)
        );

        // Stream frame header and payload truncation.
        let mut writer = ReplayStreamWriter::new();
        writer.write_full(&s0).expect("write s0");
        writer.write_delta(&s0, &s1).expect("write s1");
        let stream = writer.into_bytes();

        let trunc_header = &stream[..REPLAY_HEADER_BYTES + 5];
        let mut iter = ReplayStreamReader::new(trunc_header).expect("valid header");
        assert!(matches!(
            iter.next(),
            Some(Err(UnifiedCodecError::UnexpectedEof { .. }))
        ));
        assert!(iter.next().is_none());

        let trunc_payload = &stream[..stream.len() - 3];
        let mut iter2 = ReplayStreamReader::new(trunc_payload).expect("valid header");
        assert!(matches!(iter2.next(), Some(Ok(_))));
        assert!(matches!(
            iter2.next(),
            Some(Err(UnifiedCodecError::UnexpectedEof { .. }))
        ));
        assert!(iter2.next().is_none());

        // Invalid era tag and duplicate entity rejection.
        let mut bad_era = full_wire;
        bad_era[16 + 4] = 99;
        assert_eq!(
            decode_full_snapshot(&bad_era),
            Err(UnifiedCodecError::InvalidEraTag(99))
        );

        let dup = UnifiedSnapshot {
            sequence: 1,
            timestamp_ms: 0,
            entities: vec![
                sample_entity(7, EntityEra::Q1),
                sample_entity(7, EntityEra::Q2),
            ],
        };
        assert_eq!(
            encode_full_snapshot(&dup),
            Err(UnifiedCodecError::DuplicateEntityNumber(7))
        );
    }
}

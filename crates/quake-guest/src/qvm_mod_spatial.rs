// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod spatial syscalls.
//! Port of `src/compat/qvm/mod-spatial.ts` (`qvmSpatialSyscall`):
//! entities-in-box, entity contact, trace, and point-contents traps
//! routed to destination spatial services. The host arrives as a
//! trait seam; results are written through [`GameMemory`] words and
//! the [`QvmTraceRecord`] layout.

use crate::qvm_game_data_view::GameDataView;
use crate::qvm_trace_record::{write_qvm_trace, QvmTraceRecord, SourceTracePlane, QVM_TRACE_BYTES};
use quake_contracts::math::Vec3;

/// Game-import codes used by the spatial traps.
pub const G_TRACE: i32 = 24;
pub const G_POINT_CONTENTS: i32 = 25;
pub const G_ENTITIES_IN_BOX: i32 = 32;
pub const G_ENTITY_CONTACT: i32 = 33;
pub const G_TRACECAPSULE: i32 = 43;
pub const G_ENTITY_CONTACTCAPSULE: i32 = 44;

/// Axis-aligned query box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpatialBox {
    pub min: Vec3,
    pub max: Vec3,
}

/// Host trace result facts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TraceFacts {
    pub fraction: f32,
    pub end: Vec3,
    pub all_solid: bool,
    pub start_solid: bool,
    pub contents: i32,
    pub surface_flags: i32,
    pub hit_actor: Option<u64>,
    pub plane: SourceTracePlane,
}

/// Destination spatial services.
pub trait SpatialHost {
    /// Actors whose bounds intersect the box.
    fn area_entities(&self, bounds: &SpatialBox) -> Vec<u64>;
    /// Trace with a box/capsule sweep; `None` when the destination
    /// lacks scene services.
    fn trace(
        &self,
        start: Vec3,
        end: Vec3,
        bounds: &SpatialBox,
        capsule: bool,
        mask: i32,
    ) -> Option<TraceFacts>;
    /// World contents at a point.
    fn point_contents(&self, point: Vec3) -> Option<i32>;
}

/// Entity slot projection for one actor.
pub type SlotOf = dyn Fn(u64) -> Option<usize>;
/// Slot-to-pointer word for contact traps.
pub type PointerOf = dyn Fn(usize) -> Result<i32, String>;

fn word(_data: &GameDataView, index: usize, words: &[i32]) -> Result<i32, String> {
    words
        .get(index)
        .copied()
        .ok_or_else(|| "QVM spatial trap is missing an argument".to_string())
}

fn vector(data: &GameDataView, address: i32) -> Result<Vec3, String> {
    if address == 0 {
        return Ok(Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        });
    }
    data.memory().read_vec3(address as usize)
}

/// `G_ENTITIES_IN_BOX`: write entity slots, return the count.
pub fn entities_in_box(
    data: &mut GameDataView,
    host: &dyn SpatialHost,
    words: &[i32],
    slot_of: &SlotOf,
) -> Result<i32, String> {
    let min = vector(data, word(data, 1, words)?)?;
    let max = vector(data, word(data, 2, words)?)?;
    let output = word(data, 3, words)?;
    let maximum = word(data, 4, words)?;
    let found = host.area_entities(&SpatialBox { min, max });
    let actors = if maximum < 0 {
        found
    } else {
        found.into_iter().take(maximum as usize).collect::<Vec<_>>()
    };
    if !actors.is_empty() {
        for (index, actor) in actors.iter().enumerate() {
            let slot = slot_of(*actor)
                .ok_or_else(|| "QVM area query named an unprojected actor".to_string())?;
            data.memory_mut()
                .write_i32(output as usize + index * 4, slot as i32)?;
        }
    }
    Ok(actors.len() as i32)
}

/// `G_ENTITY_CONTACT` / `G_ENTITY_CONTACTCAPSULE`.
pub fn entity_contact(
    data: &mut GameDataView,
    host: &dyn SpatialHost,
    words: &[i32],
    capsule: bool,
) -> Result<i32, String> {
    let bounds = SpatialBox {
        min: vector(data, word(data, 1, words)?)?,
        max: vector(data, word(data, 2, words)?)?,
    };
    let _ = word(data, 3, words)?;
    let result = host.trace(
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        &bounds,
        capsule,
        -1,
    );
    let result = result
        .ok_or_else(|| "QVM entity contact requires destination scene services".to_string())?;
    Ok((result.start_solid || result.all_solid) as i32)
}

/// `G_TRACE` / `G_TRACECAPSULE`: write the trace record, return 0.
pub fn trace_syscall(
    data: &mut GameDataView,
    host: &dyn SpatialHost,
    words: &[i32],
    capsule: bool,
    slot_of: &SlotOf,
) -> Result<i32, String> {
    let output = word(data, 1, words)?;
    let start = vector(data, word(data, 2, words)?)?;
    let bounds = SpatialBox {
        min: vector(data, word(data, 3, words)?)?,
        max: vector(data, word(data, 4, words)?)?,
    };
    let end = vector(data, word(data, 5, words)?)?;
    let mask = word(data, 7, words)?;
    let result = host
        .trace(start, end, &bounds, capsule, mask)
        .ok_or_else(|| "QVM trace requires destination scene services".to_string())?;
    let entity_num = match result.hit_actor {
        Some(actor) => {
            slot_of(actor).ok_or_else(|| "QVM trace named an unprojected actor".to_string())? as i32
        }
        None => {
            if result.fraction == 1.0 {
                1023
            } else {
                1022
            }
        }
    };
    let record = QvmTraceRecord {
        all_solid: result.all_solid,
        start_solid: result.start_solid,
        fraction: result.fraction,
        end: result.end,
        plane: result.plane,
        surface_flags: result.surface_flags,
        contents: result.contents,
        entity_num,
    };
    let mut destination = vec![0u8; QVM_TRACE_BYTES];
    write_qvm_trace(&mut destination, &record)?;
    data.memory_mut()
        .write_bytes(output as usize, &destination)?;
    Ok(0)
}

/// `G_POINT_CONTENTS`.
pub fn point_contents(
    data: &GameDataView,
    host: &dyn SpatialHost,
    words: &[i32],
) -> Result<i32, String> {
    let point = vector(data, word(data, 1, words)?)?;
    host.point_contents(point)
        .ok_or_else(|| "QVM point contents requires destination scene services".to_string())
}

/// Dispatch by import code; `None` when the trap is not spatial.
pub fn spatial_syscall(
    data: &mut GameDataView,
    host: &dyn SpatialHost,
    code: i32,
    words: &[i32],
    slot_of: &SlotOf,
) -> Result<Option<i32>, String> {
    match code {
        G_ENTITIES_IN_BOX => entities_in_box(data, host, words, slot_of).map(Some),
        G_ENTITY_CONTACT => entity_contact(data, host, words, false).map(Some),
        G_ENTITY_CONTACTCAPSULE => entity_contact(data, host, words, true).map(Some),
        G_TRACE => trace_syscall(data, host, words, false, slot_of).map(Some),
        G_TRACECAPSULE => trace_syscall(data, host, words, true, slot_of).map(Some),
        G_POINT_CONTENTS => point_contents(data, host, words).map(Some),
        _ => Ok(None),
    }
}

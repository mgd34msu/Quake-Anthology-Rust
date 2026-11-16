// SPDX-License-Identifier: GPL-2.0-or-later
//! QC borrowed actors.
//! Port of `src/compat/qc/borrowed-actors.ts` (full table).

use std::collections::HashMap;

use quake_contracts::math::{Bounds, Vec3};

/// `vectors` in `borrowed-actors.ts`.
pub const VECTORS: [&str; 8] = [
    "origin", "angles", "velocity", "mins", "maxs", "absmin", "absmax", "size",
];

/// `privateFields` in `borrowed-actors.ts`.
pub const PRIVATE_FIELDS: [&str; 2] = ["chain", "invincible_sound"];

/// `ProjectionField` in `borrowed-actors.ts`: the eight canonical
/// vectors, the two row-local private fields, and the health /
/// takedamage / classname / solid projections.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProjectionField {
    Origin,
    Angles,
    Velocity,
    Mins,
    Maxs,
    AbsMin,
    AbsMax,
    Size,
    Chain,
    InvincibleSound,
    Health,
    Takedamage,
    Classname,
    Solid,
}

impl ProjectionField {
    /// Source field name (`ProjectionField` in TS).
    pub fn name(self) -> &'static str {
        match self {
            ProjectionField::Origin => "origin",
            ProjectionField::Angles => "angles",
            ProjectionField::Velocity => "velocity",
            ProjectionField::Mins => "mins",
            ProjectionField::Maxs => "maxs",
            ProjectionField::AbsMin => "absmin",
            ProjectionField::AbsMax => "absmax",
            ProjectionField::Size => "size",
            ProjectionField::Chain => "chain",
            ProjectionField::InvincibleSound => "invincible_sound",
            ProjectionField::Health => "health",
            ProjectionField::Takedamage => "takedamage",
            ProjectionField::Classname => "classname",
            ProjectionField::Solid => "solid",
        }
    }

    /// Width in words (vectors span three words, scalars one).
    pub fn width(self) -> usize {
        if matches!(
            self,
            ProjectionField::Origin
                | ProjectionField::Angles
                | ProjectionField::Velocity
                | ProjectionField::Mins
                | ProjectionField::Maxs
                | ProjectionField::AbsMin
                | ProjectionField::AbsMax
                | ProjectionField::Size
        ) {
            3
        } else {
            1
        }
    }

    /// Whether the field is one of the eight canonical vectors.
    pub fn is_vector(self) -> bool {
        matches!(
            self,
            ProjectionField::Origin
                | ProjectionField::Angles
                | ProjectionField::Velocity
                | ProjectionField::Mins
                | ProjectionField::Maxs
                | ProjectionField::AbsMin
                | ProjectionField::AbsMax
                | ProjectionField::Size
        )
    }

    /// Whether the field is row-local QC state (`chain`,
    /// `invincible_sound`), writable on a borrowed row.
    pub fn is_private(self) -> bool {
        matches!(
            self,
            ProjectionField::Chain | ProjectionField::InvincibleSound
        )
    }
}

/// Projection fields in TS `fieldOffsets` order.
pub const PROJECTION_FIELDS: [ProjectionField; 14] = [
    ProjectionField::Origin,
    ProjectionField::Angles,
    ProjectionField::Velocity,
    ProjectionField::Mins,
    ProjectionField::Maxs,
    ProjectionField::AbsMin,
    ProjectionField::AbsMax,
    ProjectionField::Size,
    ProjectionField::Chain,
    ProjectionField::InvincibleSound,
    ProjectionField::Health,
    ProjectionField::Takedamage,
    ProjectionField::Classname,
    ProjectionField::Solid,
];

/// Borrowed actor row. `actor_id` is the canonical owned actor the
/// QC row borrows; `slot` is the `SourceActorSlots` row it occupies;
/// `classname` caches the last projected engine string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BorrowedActor {
    pub actor_id: u32,
    pub slot: usize,
    pub classname: Option<String>,
}

/// `QcBorrowedActors` slot table plus the lazily built projection
/// offsets (`fieldOffsets` in TS).
#[derive(Clone, Debug, Default)]
pub struct QcBorrowedActors {
    by_slot: HashMap<usize, BorrowedActor>,
    by_actor: HashMap<u32, usize>,
    offsets: Option<HashMap<ProjectionField, usize>>,
    fields_by_word: HashMap<usize, ProjectionField>,
}

/// Build the `fieldOffsets` tables from machine field offsets.
/// `name_offsets` supplies the `vm.fieldOffset(name)` word for each
/// projection field; vectors expand to three words, scalars to one,
/// exactly as in TS `fieldOffsets`.
pub fn build_field_offsets(
    name_offsets: &[(ProjectionField, usize)],
) -> (HashMap<ProjectionField, usize>, HashMap<usize, ProjectionField>) {
    let mut offsets = HashMap::new();
    let mut fields_by_word = HashMap::new();
    for &(field, offset) in name_offsets {
        offsets.insert(field, offset);
        for word in offset..offset + field.width() {
            fields_by_word.insert(word, field);
        }
    }
    (offsets, fields_by_word)
}

/// `offset` helper inside TS `refresh`: a missing qualified field
/// fails closed with `"Missing qualified borrowed field"`.
pub fn qualified_offset(
    offsets: &HashMap<ProjectionField, usize>,
    field: ProjectionField,
) -> Result<usize, String> {
    offsets
        .get(&field)
        .copied()
        .ok_or_else(|| "Missing qualified borrowed field".to_string())
}

/// Host seam for `reference` slot allocation: `SourceActorSlots`
/// storage, lifetime, and capacity plus the `now` tick. `is_free`
/// reports a free row; `reusable` reports `lifetime.reusableAfter`.
pub struct SlotAllocation<'a> {
    pub first_dynamic_slot: usize,
    pub count: usize,
    pub capacity: usize,
    pub is_free: &'a dyn Fn(usize) -> bool,
    pub reusable: &'a dyn Fn(usize) -> bool,
    pub occupied_by_source: &'a dyn Fn(usize) -> bool,
}

/// `reference` free-slot search: the first reusable free row at or
/// after `first_dynamic_slot`, else `count`. Fails closed with the
/// TS `"No free QC row for a borrowed actor"` when past capacity.
pub fn choose_slot(allocation: &SlotAllocation<'_>) -> Result<usize, String> {
    let mut selected = allocation.count;
    let mut slot = allocation.first_dynamic_slot;
    while slot < allocation.count {
        if (allocation.is_free)(slot) && (allocation.reusable)(slot) {
            selected = slot;
            break;
        }
        slot += 1;
    }
    if selected >= allocation.capacity {
        return Err("No free QC row for a borrowed actor".to_string());
    }
    if (allocation.occupied_by_source)(selected) {
        return Err("Borrowed QC row collides with a current source actor".to_string());
    }
    Ok(selected)
}

/// `reference` source-actor guard (TS `sourceOf(actor)?.provider`).
pub fn check_source_row(is_source: bool) -> Result<(), String> {
    if is_source {
        return Err("Source actors must use their original QC row".to_string());
    }
    Ok(())
}

/// `refresh` vector projection for one field: the canonical body
/// vector for `origin` / `angles` / `velocity` / `mins` / `maxs` /
/// `absmin` / `absmax` / `size`, with linked absolute bounds when
/// present. Returns `None` for non-vector fields.
pub fn refresh_vector(
    field: ProjectionField,
    origin: Vec3,
    angles: Vec3,
    velocity: Vec3,
    min: Vec3,
    max: Vec3,
    linked: Option<(Vec3, Vec3)>,
) -> Option<Vec3> {
    match field {
        ProjectionField::Origin => Some(origin),
        ProjectionField::Angles => Some(angles),
        ProjectionField::Velocity => Some(velocity),
        ProjectionField::Mins => Some(min),
        ProjectionField::Maxs => Some(max),
        ProjectionField::AbsMin => Some(match linked {
            Some((min, _)) => min,
            None => Vec3 {
                x: origin.x + min.x,
                y: origin.y + min.y,
                z: origin.z + min.z,
            },
        }),
        ProjectionField::AbsMax => Some(match linked {
            Some((_, max)) => max,
            None => Vec3 {
                x: origin.x + max.x,
                y: origin.y + max.y,
                z: origin.z + max.z,
            },
        }),
        ProjectionField::Size => Some(Vec3 {
            x: max.x - min.x,
            y: max.y - min.y,
            z: max.z - min.z,
        }),
        _ => None,
    }
}

/// Binary32 gate inside TS `refresh` for geometry and health:
/// `Number.isFinite(Math.fround(value))`.
fn binary32_finite(value: f32) -> bool {
    value.is_finite()
}

/// `refresh` geometry gate: every component must be finite binary32.
pub fn check_geometry(value: Vec3) -> Result<(), String> {
    if !(binary32_finite(value.x) && binary32_finite(value.y) && binary32_finite(value.z)) {
        return Err("Borrowed actor geometry exceeds QC binary32 range".to_string());
    }
    Ok(())
}

/// `refresh` health gate.
pub fn check_health(health: f32) -> Result<(), String> {
    if !binary32_finite(health) {
        return Err("Borrowed actor health exceeds QC binary32 range".to_string());
    }
    Ok(())
}

/// Default `refresh` request: every canonical vector plus the
/// health / takedamage / classname / solid projections.
pub fn default_refresh_request() -> Vec<ProjectionField> {
    vec![
        ProjectionField::Origin,
        ProjectionField::Angles,
        ProjectionField::Velocity,
        ProjectionField::Mins,
        ProjectionField::Maxs,
        ProjectionField::AbsMin,
        ProjectionField::AbsMax,
        ProjectionField::Size,
        ProjectionField::Health,
        ProjectionField::Takedamage,
        ProjectionField::Classname,
        ProjectionField::Solid,
    ]
}

/// `access` write gate: projected fields are canonical, so only
/// `velocity` and the row-local private fields may be written on a
/// borrowed row; every other projected word fails closed with the
/// TS mutation text.
pub fn check_access_write(
    fields_by_word: &HashMap<usize, ProjectionField>,
    word: usize,
    words: usize,
) -> Result<(), String> {
    for current in word..word + words {
        if let Some(field) = fields_by_word.get(&current) {
            if *field != ProjectionField::Velocity && !field.is_private() {
                return Err(format!(
                    "Original QC cannot mutate borrowed field {} outside its source owner",
                    field.name()
                ));
            }
        }
    }
    Ok(())
}

/// `access` read gate: the distinct projection fields spanning the
/// requested words, in first-seen order.
pub fn requested_fields(
    fields_by_word: &HashMap<usize, ProjectionField>,
    word: usize,
    words: usize,
) -> Vec<ProjectionField> {
    let mut requested = Vec::new();
    for current in word..word + words {
        if let Some(field) = fields_by_word.get(&current) {
            if !requested.contains(field) {
                requested.push(*field);
            }
        }
    }
    requested
}

/// `observeStore` velocity merge: a QC write of a borrowed row's
/// velocity lands on the canonical body. `word` is the store word,
/// `after` the written bytes (`getFloat32` words).
pub fn observe_store_velocity(
    word: usize,
    after: &[u8],
    velocity_offset: Option<usize>,
    body_velocity: Vec3,
) -> Vec3 {
    let first = velocity_offset.unwrap_or(word);
    let index = word.saturating_sub(first);
    let mut velocity = body_velocity;
    let mut slot = 0usize;
    while slot * 4 + 4 <= after.len() {
        let value = f32::from_le_bytes([
            after[slot * 4],
            after[slot * 4 + 1],
            after[slot * 4 + 2],
            after[slot * 4 + 3],
        ]);
        match index + slot {
            0 => velocity.x = value,
            1 => velocity.y = value,
            2 => velocity.z = value,
            _ => {}
        }
        slot += 1;
    }
    velocity
}

/// `observeStore` gate: only the `velocity` field forwards to the body.
pub fn forwards_velocity(
    fields_by_word: &HashMap<usize, ProjectionField>,
    word: usize,
) -> bool {
    fields_by_word.get(&word) == Some(&ProjectionField::Velocity)
}

/// Engine-string key for the projected classname (`refresh`).
pub fn classname_key(slot: usize) -> String {
    format!("borrowed-classname:{slot}")
}

/// Engine allocation size for the projected classname
/// (`Math.max(128, classname.length + 1)`).
pub fn classname_allocation(classname: &str) -> usize {
    128.max(classname.len() + 1)
}

/// Canonical body bounds check: `mins` / `maxs` from `Bounds`.
pub fn body_bounds(bounds: &Bounds) -> (Vec3, Vec3) {
    (bounds.min, bounds.max)
}

impl QcBorrowedActors {
    pub fn new() -> Self {
        Self::default()
    }

    /// Borrow a slot for an actor.
    pub fn borrow(&mut self, actor_id: u32, slot: usize, classname: Option<String>) -> Result<(), String> {
        if self.by_slot.contains_key(&slot) {
            return Err("QC actor slot is already borrowed".to_string());
        }
        self.by_slot.insert(
            slot,
            BorrowedActor { actor_id, slot, classname },
        );
        self.by_actor.insert(actor_id, slot);
        Ok(())
    }

    /// `actor(slot)`: the canonical actor behind a borrowed row.
    pub fn actor(&self, slot: usize) -> Option<u32> {
        self.by_slot.get(&slot).map(|row| row.actor_id)
    }

    /// Release an actor and its slot (`onRelease`).
    pub fn release(&mut self, actor_id: u32) {
        if let Some(slot) = self.by_actor.remove(&actor_id) {
            self.by_slot.remove(&slot);
        }
    }

    pub fn borrowed(&self, slot: usize) -> Option<&BorrowedActor> {
        self.by_slot.get(&slot)
    }

    pub fn borrowed_for(&self, actor_id: u32) -> Option<&BorrowedActor> {
        self.by_actor
            .get(&actor_id)
            .and_then(|slot| self.by_slot.get(slot))
    }

    /// Install the lazily built `fieldOffsets` tables.
    pub fn install_offsets(&mut self, name_offsets: &[(ProjectionField, usize)]) {
        let (offsets, fields_by_word) = build_field_offsets(name_offsets);
        self.offsets = Some(offsets);
        self.fields_by_word = fields_by_word;
    }

    pub fn offsets(&self) -> Option<&HashMap<ProjectionField, usize>> {
        self.offsets.as_ref()
    }

    pub fn fields_by_word(&self) -> &HashMap<usize, ProjectionField> {
        &self.fields_by_word
    }

    /// `access` write leg against the installed offsets.
    pub fn check_write(&self, word: usize, words: usize) -> Result<(), String> {
        check_access_write(&self.fields_by_word, word, words)
    }

    /// `access` read leg against the installed offsets.
    pub fn read_request(&self, word: usize, words: usize) -> Vec<ProjectionField> {
        requested_fields(&self.fields_by_word, word, words)
    }

    /// `observeStore` velocity leg.
    pub fn observe_velocity(
        &self,
        word: usize,
        after: &[u8],
        body_velocity: Vec3,
    ) -> Option<Vec3> {
        if !forwards_velocity(&self.fields_by_word, word) {
            return None;
        }
        let velocity_offset = self
            .offsets
            .as_ref()
            .and_then(|offsets| offsets.get(&ProjectionField::Velocity).copied());
        Some(observe_store_velocity(word, after, velocity_offset, body_velocity))
    }

    /// `checkpoint`: `(actor, slot)` rows in actor order.
    pub fn checkpoint(&self) -> Vec<(u32, usize)> {
        let mut rows: Vec<(u32, usize)> = self
            .by_actor
            .iter()
            .map(|(actor, slot)| (*actor, *slot))
            .collect();
        rows.sort_unstable();
        rows
    }

    /// `restore` validation: each saved row must resolve, fit the
    /// storage count, avoid live source rows and free storage rows,
    /// and be unique in both maps. Fails closed with
    /// `"invalid borrowed QC actor mapping"`.
    pub fn restore(
        &mut self,
        entries: &[(u32, usize)],
        storage_count: usize,
        is_source_row: &dyn Fn(u32) -> bool,
        slot_is_source: &dyn Fn(usize) -> bool,
        slot_is_free: &dyn Fn(usize) -> bool,
    ) -> Result<(), String> {
        self.by_actor.clear();
        self.by_slot.clear();
        for &(actor_id, slot) in entries {
            if slot >= storage_count
                || slot_is_source(slot)
                || slot_is_free(slot)
                || self.by_actor.contains_key(&actor_id)
                || self.by_slot.contains_key(&slot)
                || is_source_row(actor_id)
            {
                return Err("invalid borrowed QC actor mapping".to_string());
            }
            self.by_actor.insert(actor_id, slot);
            self.by_slot.insert(
                slot,
                BorrowedActor { actor_id, slot, classname: None },
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn borrow_release() {
        let mut actors = QcBorrowedActors::new();
        assert!(actors.borrow(1, 7, Some("monster_ogre".to_string())).is_ok());
        assert!(actors.borrow(2, 7, None).is_err());
        assert!(actors.borrowed(7).is_some());
        actors.release(1);
        assert!(actors.borrowed(7).is_none());
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 local-entity kernels. Pure core of
//! `src/content/q3/presentation/local-entities.ts` (cg_localents.c):
//! pool limits, entity flags, and remaining-life math.

pub const MAX_LOCAL_ENTITIES: usize = 512;
pub const PUFF_DONT_SCALE: i32 = 1;
pub const TUMBLE: i32 = 2;
pub const SOUND1: i32 = 4;
pub const SOUND2: i32 = 8;
pub const ENTITYNUM_WORLD: i32 = 1022;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Remaining life fraction: (endTime - time) * lifeRate.
pub fn remaining(end_time: i32, time: i32, life_rate: f64) -> f64 {
    f(f(end_time.wrapping_sub(time) as f64) * life_rate)
}

/// Expired when the end time passed.
pub fn expired(end_time: i32, time: i32) -> bool {
    time > end_time
}

/// Pool slot backlink: previous index of slot i in an initialized ring.
pub fn ring_next(index: usize, count: usize) -> i32 {
    if index + 1 == count {
        -1
    } else {
        (index + 1) as i32
    }
}

// --- Live layer: LocalEntityPool + LocalEntitySystem ---
// Port of `LocalEntityPool` / `LocalEntitySystem` in
// `src/content/q3/presentation/local-entities.ts`: the 512-slot ring
// with free-list recycling and oldest-first frame processing.

use std::collections::HashMap;

/// Local-entity kind discriminant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum LocalKind {
    MoveScaleFade = 0,
    FallScaleFade = 1,
    ScaleFade = 2,
    ScorePlum = 3,
    SpriteExplosion = 4,
    Fragment = 5,
    Kamikaze = 6,
    InvulImpact = 7,
    InvulJuiced = 8,
    FadeRgb = 9,
    Explosion = 10,
    Mark = 11,
    ShowRefEntity = 12,
}

impl LocalKind {
    pub fn name(self) -> &'static str {
        match self {
            LocalKind::MoveScaleFade => "move-scale-fade",
            LocalKind::FallScaleFade => "fall-scale-fade",
            LocalKind::ScaleFade => "scale-fade",
            LocalKind::ScorePlum => "score-plum",
            LocalKind::SpriteExplosion => "sprite-explosion",
            LocalKind::Fragment => "fragment",
            LocalKind::Kamikaze => "kamikaze",
            LocalKind::InvulImpact => "invul-impact",
            LocalKind::InvulJuiced => "invul-juiced",
            LocalKind::FadeRgb => "fade-rgb",
            LocalKind::Explosion => "explosion",
            LocalKind::Mark => "mark",
            LocalKind::ShowRefEntity => "show-ref-entity",
        }
    }

    pub fn is_sprite(self) -> bool {
        matches!(
            self,
            LocalKind::MoveScaleFade
                | LocalKind::FallScaleFade
                | LocalKind::ScaleFade
                | LocalKind::ScorePlum
                | LocalKind::SpriteExplosion
        )
    }

    pub fn is_model(self) -> bool {
        matches!(
            self,
            LocalKind::Fragment
                | LocalKind::Kamikaze
                | LocalKind::InvulImpact
                | LocalKind::InvulJuiced
        )
    }

    pub fn is_missionpack_only(self) -> bool {
        matches!(
            self,
            LocalKind::Kamikaze | LocalKind::InvulImpact | LocalKind::InvulJuiced | LocalKind::ShowRefEntity
        )
    }
}

/// One pool slot.
#[derive(Clone, Debug)]
pub struct LocalSlot {
    pub prev: i32,
    pub next: i32,
    pub active: bool,
    pub kind: Option<LocalKind>,
    pub start: i32,
    pub end: i32,
    pub life_rate: f64,
}

impl Default for LocalSlot {
    fn default() -> Self {
        Self {
            prev: -1,
            next: -1,
            active: false,
            kind: None,
            start: 0,
            end: 0,
            life_rate: 0.0,
        }
    }
}

/// `LocalEntityPool` live state.
#[derive(Debug)]
pub struct LocalEntityPool {
    pub missionpack: bool,
    slots: Vec<LocalSlot>,
    head: i32,
    tail: i32,
    free_head: i32,
    count: i32,
    ids: HashMap<u64, i32>,
    next_id: u64,
}

impl LocalEntityPool {
    pub fn new(missionpack: bool) -> Self {
        let mut pool = Self {
            missionpack,
            slots: vec![LocalSlot::default(); MAX_LOCAL_ENTITIES],
            head: -1,
            tail: -1,
            free_head: 0,
            count: 0,
            ids: HashMap::new(),
            next_id: 1,
        };
        pool.initialize();
        pool
    }

    pub fn initialize(&mut self) {
        self.head = -1;
        self.tail = -1;
        self.free_head = 0;
        self.count = 0;
        self.ids.clear();
        for (index, slot) in self.slots.iter_mut().enumerate() {
            slot.prev = -1;
            slot.next = if index + 1 == MAX_LOCAL_ENTITIES {
                -1
            } else {
                (index + 1) as i32
            };
            slot.active = false;
            slot.kind = None;
        }
    }

    pub fn active_count(&self) -> i32 {
        self.count
    }

    /// `allocate` — kind/product/ref validation then free-list pop.
    /// `ref_is_sprite` / `ref_is_model` / `is_portal` mirror the
    /// `RefEntity` kind checks.
    pub fn allocate(
        &mut self,
        kind: LocalKind,
        ref_is_sprite: bool,
        ref_is_model: bool,
        is_portal: bool,
    ) -> Result<u64, String> {
        if !self.missionpack && kind.is_missionpack_only() {
            return Err(format!("{} requires missionpack local entities", kind.name()));
        }
        if kind.is_sprite() && !ref_is_sprite {
            return Err(format!("{} requires a sprite", kind.name()));
        }
        if kind.is_model() && !ref_is_model {
            return Err(format!("{} requires a model", kind.name()));
        }
        if matches!(kind, LocalKind::FadeRgb | LocalKind::Explosion) && is_portal {
            return Err(format!("{} requires a shaded entity", kind.name()));
        }
        if self.free_head == -1 {
            let tail = self.tail;
            self.free_slot(tail)?;
        }
        let index = self.free_head;
        let next_free = self.slots[index as usize].next;
        self.free_head = next_free;
        self.slots[index as usize].active = true;
        self.slots[index as usize].kind = Some(kind);
        self.slots[index as usize].prev = -1;
        self.slots[index as usize].next = self.head;
        if self.head != -1 {
            self.slots[self.head as usize].prev = index;
        } else {
            self.tail = index;
        }
        self.head = index;
        self.count += 1;
        let id = self.next_id;
        self.next_id += 1;
        self.ids.insert(id, index);
        Ok(id)
    }

    pub fn set_timing(&mut self, id: u64, start: i32, end: i32) {
        if let Some(&index) = self.ids.get(&id) {
            self.slots[index as usize].start = start;
            self.slots[index as usize].end = end;
            let span = end.wrapping_sub(start);
            self.slots[index as usize].life_rate = if span == 0 { 0.0 } else { f(1.0 / f(span as f64)) };
        }
    }

    pub fn is_active(&self, id: u64) -> bool {
        match self.ids.get(&id) {
            Some(&index) => {
                let slot = &self.slots[index as usize];
                slot.active && slot.kind.is_some()
            }
            None => false,
        }
    }

    /// `free`.
    pub fn free(&mut self, id: u64) -> Result<(), String> {
        let index = self.ids.remove(&id).ok_or("CG_FreeLocalEntity: not active".to_string())?;
        if !self.slots[index as usize].active {
            return Err("CG_FreeLocalEntity: not active".to_string());
        }
        self.free_slot(index)
    }

    fn free_slot(&mut self, index: i32) -> Result<(), String> {
        let slot = self.slots[index as usize].clone();
        if !slot.active {
            return Err("CG_FreeLocalEntity: not active".to_string());
        }
        if slot.prev == -1 {
            self.head = slot.next;
        } else {
            self.slots[slot.prev as usize].next = slot.next;
        }
        if slot.next == -1 {
            self.tail = slot.prev;
        } else {
            self.slots[slot.next as usize].prev = slot.prev;
        }
        self.slots[index as usize].active = false;
        self.slots[index as usize].next = self.free_head;
        self.free_head = index;
        self.count -= 1;
        Ok(())
    }

    /// Oldest-first slot ids still active (tail → head).
    pub fn oldest_first(&self) -> Vec<i32> {
        let mut out = Vec::new();
        let mut index = self.tail;
        while index != -1 {
            out.push(index);
            index = self.slots[index as usize].prev;
        }
        out
    }

    /// Remaining-life fraction for a slot.
    pub fn remaining(&self, index: i32, time: i32) -> f64 {
        let slot = &self.slots[index as usize];
        remaining(slot.end, time, slot.life_rate)
    }

    /// Whether a slot has expired.
    pub fn slot_expired(&self, index: i32, time: i32) -> bool {
        let slot = &self.slots[index as usize];
        expired(slot.end, time)
    }
}

/// `LocalEntitySystem` frame step — expires old records.
pub struct LocalEntitySystem {
    pub pool: LocalEntityPool,
}

impl LocalEntitySystem {
    pub fn new(missionpack: bool) -> Self {
        Self {
            pool: LocalEntityPool::new(missionpack),
        }
    }

    /// Step: free every expired slot oldest-first, returning freed ids.
    pub fn step(&mut self, time: i32) -> Vec<u64> {
        let mut freed = Vec::new();
        let mut index = self.pool.tail;
        while index != -1 {
            let next = self.pool.slots[index as usize].prev;
            if self.pool.slot_expired(index, time) {
                // Unlink directly (ids map cleaned below).
                self.pool.ids.retain(|_, slot| *slot != index);
                let prev = self.pool.slots[index as usize].prev;
                let next_slot = self.pool.slots[index as usize].next;
                if prev == -1 {
                    self.pool.head = next_slot;
                } else {
                    self.pool.slots[prev as usize].next = next_slot;
                }
                if next_slot == -1 {
                    self.pool.tail = prev;
                } else {
                    self.pool.slots[next_slot as usize].prev = prev;
                }
                self.pool.slots[index as usize].active = false;
                self.pool.slots[index as usize].next = self.pool.free_head;
                self.pool.free_head = index;
                self.pool.count -= 1;
                freed.push(index as u64);
            }
            index = next;
        }
        freed
    }
}

#[cfg(test)]
mod q3_local_entities_tests {
    use super::*;

    #[test]
    fn constants() {
        assert_eq!(MAX_LOCAL_ENTITIES, 512);
        assert_eq!(PUFF_DONT_SCALE, 1);
        assert_eq!(TUMBLE, 2);
        assert_eq!(SOUND1, 4);
        assert_eq!(SOUND2, 8);
        assert_eq!(ENTITYNUM_WORLD, 1022);
    }

    #[test]
    fn life() {
        assert_eq!(remaining(2000, 1000, 0.001), 1.0);
        assert_eq!(remaining(1500, 1000, 0.002), 1.0);
        assert!(!expired(2000, 1000));
        assert!(expired(1000, 1001));
        assert_eq!(ring_next(0, 512), 1);
        assert_eq!(ring_next(511, 512), -1);
        assert_eq!(ring_next(5, 10), 6);
    }
}

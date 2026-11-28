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

/// Expired at or after the end time (`frame.time >= endTime` in
/// `addEntities`, `local-entities.ts`).
pub fn expired(end_time: i32, time: i32) -> bool {
    time >= end_time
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

use quake_contracts::math::{Axis, Vec3, Vec4};
use quake_core::math::{add3, angles_to_axis, cross3, dot3, length3, normalize3, scale3, sub3};

use crate::q3_players::{ImpactMarkRequest, SmokePuffPlan};
use crate::q3_ref_entity::{
    create_model_entity, RefEntity, SceneModel, SceneShader, RF_LIGHTING_ORIGIN,
};
use crate::q3_scene::DynamicLight;
use crate::{evaluate_trajectory, evaluate_trajectory_delta, Trajectory, TrajectoryType};

/// `byte` in `local-entities.ts`: `qvmFloatToInt(value) & 255`.
pub fn byte(value: f64) -> f32 {
    ((f(value) as i32) & 255) as f32
}

/// `rgba` in `local-entities.ts`: byte-scaled color channels.
pub fn rgba(color: Vec4, scale: f64) -> Vec4 {
    Vec4 {
        x: byte((color.x as f64) * scale),
        y: byte((color.y as f64) * scale),
        z: byte((color.z as f64) * scale),
        w: byte((color.w as f64) * scale),
    }
}

/// Zero-filled `Trajectory` (`zeroTrajectory` in `local-entities.ts`).
pub fn zero_trajectory() -> Trajectory {
    Trajectory {
        tr_type: TrajectoryType::Stationary,
        time: 0,
        duration: 0,
        base: Vec3::default(),
        delta: Vec3::default(),
    }
}

/// `scaledAxis` in `local-entities.ts`.
pub fn scaled_axis(axis: Axis, scale: f32) -> Axis {
    Axis {
        forward: scale3(axis.forward, scale),
        left: scale3(axis.left, scale),
        up: scale3(axis.up, scale),
    }
}

/// `leMarkType` in `local-entities.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkType {
    None,
    Burn,
    Blood,
}

/// `leBounceSoundType` in `local-entities.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BounceSoundType {
    None,
    Blood,
    Brass,
}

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
            LocalKind::Kamikaze
                | LocalKind::InvulImpact
                | LocalKind::InvulJuiced
                | LocalKind::ShowRefEntity
        )
    }
}

/// One pool slot: the `LocalEntityFields` record plus the owned
/// `refEntity` the frame step mutates and submits.
#[derive(Clone, Debug)]
pub struct LocalSlot {
    pub prev: i32,
    pub next: i32,
    pub active: bool,
    pub kind: Option<LocalKind>,
    pub start: i32,
    pub end: i32,
    pub fade_in: i32,
    pub life_rate: f64,
    pub le_flags: i32,
    pub pos: Trajectory,
    pub angles: Trajectory,
    pub bounce_factor: f64,
    pub color: Vec4,
    pub radius: f64,
    pub light: f64,
    pub light_color: Vec3,
    pub mark_type: MarkType,
    pub bounce_sound_type: BounceSoundType,
    pub ref_entity: Option<RefEntity>,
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
            fade_in: 0,
            life_rate: 0.0,
            le_flags: 0,
            pos: zero_trajectory(),
            angles: zero_trajectory(),
            bounce_factor: 0.0,
            color: Vec4::default(),
            radius: 0.0,
            light: 0.0,
            light_color: Vec3::default(),
            mark_type: MarkType::None,
            bounce_sound_type: BounceSoundType::None,
            ref_entity: None,
        }
    }
}

/// `LocalEntityMedia` in `local-entities.ts`. TS `null` shader handles
/// are `None`; TS `PcmSound | null` sound handles are sound-bank
/// indices with `0` for null (see
/// `q3_presentation_audio::sound_handle`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LocalEntityMedia {
    pub blood_trail_shader: Option<SceneShader>,
    pub blood_mark_shader: Option<SceneShader>,
    pub burn_mark_shader: Option<SceneShader>,
    pub number_shaders: [Option<SceneShader>; 11],
    pub gib_bounce_sounds: [i32; 3],
}

/// `MissionLocalEntityMedia` in `local-entities.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct MissionLocalEntityMedia {
    pub base: LocalEntityMedia,
    pub kamikaze_shock_wave: SceneModel,
    pub kamikaze_explode_sound: i32,
    pub kamikaze_implode_sound: i32,
}

impl Default for MissionLocalEntityMedia {
    fn default() -> Self {
        Self {
            base: LocalEntityMedia::default(),
            kamikaze_shock_wave: SceneModel::Default,
            kamikaze_explode_sound: 0,
            kamikaze_implode_sound: 0,
        }
    }
}

/// `LocalEntityFrame` in `local-entities.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LocalEntityFrame {
    pub time: i32,
    pub frame_time: i32,
    pub view_origin: Vec3,
}

/// Origin of a `startSound` call (`fixed` position or view-local).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LocalSoundOrigin {
    Local,
    Fixed(Vec3),
}

/// Minimal `PredictionRuntime.trace` result for fragment collision:
/// `fraction === 1` means no hit. `plane_normal` mirrors
/// `contact.kind === "plane"`; `all_solid` mirrors
/// `solidity === "all-solid"` (the zero-plane fade distance).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocalTrace {
    pub fraction: f64,
    pub end: Vec3,
    pub plane_normal: Option<Vec3>,
    pub all_solid: bool,
}

/// `LocalEntitySceneSink` in `local-entities.ts`: the renderer sink
/// (`addRefEntity` / `addLight`). Values are borrowed synchronously at
/// each reached statement; here each submission is a value copy.
pub trait LocalEntitySceneSink {
    fn add_ref_entity(&mut self, entity: RefEntity);
    fn add_light(&mut self, light: DynamicLight);
}

/// Diagnostic collecting sink (`collectEntities` in `local-entities.ts`).
#[derive(Clone, Debug, Default)]
pub struct CollectSink {
    pub entities: Vec<RefEntity>,
    pub lights: Vec<DynamicLight>,
}

impl LocalEntitySceneSink for CollectSink {
    fn add_ref_entity(&mut self, entity: RefEntity) {
        self.entities
            .push(crate::q3_ref_entity::copy_ref_entity(&entity));
    }

    fn add_light(&mut self, light: DynamicLight) {
        self.lights.push(DynamicLight {
            origin: light.origin,
            radius: light.radius,
            color: light.color,
        });
    }
}

/// `LocalEntityHost` in `local-entities.ts` (`LocalEntityServices`
/// plus the product/media union). Prediction, collision, audio,
/// random, marks and the effect-system calls stay host-bound;
/// `smokePuff` / `gibPlayer` run in the host's effect system (delayed
/// per-effect entry mutations stay host-side, as in
/// [`SmokePuffPlan`]). The fragment blood trail submits one
/// [`SmokePuffPlan`] per 150 ms step.
pub trait LocalEntityHost {
    fn host_product(&self) -> &str;
    fn host_media(&self) -> &LocalEntityMedia;
    fn host_mission_media(&self) -> Option<&MissionLocalEntityMedia>;
    fn host_client_num(&self) -> i32;
    fn trace(&mut self, start: Vec3, end: Vec3) -> LocalTrace;
    fn point_contents(&self, point: Vec3) -> i32;
    fn start_sound(
        &mut self,
        sound: i32,
        entity: i32,
        channel: i32,
        origin: LocalSoundOrigin,
        volume: i32,
    );
    fn rand(&mut self) -> i32;
    fn random(&mut self) -> f64;
    fn impact_mark(&mut self, request: &ImpactMarkRequest);
    fn smoke_puff(&mut self, plan: &SmokePuffPlan);
    fn gib_player(&mut self, origin: Vec3);
}

/// `LocalEntitySystem` constructor product check in `local-entities.ts`.
pub fn check_local_entity_product(missionpack: bool, host_product: &str) -> Result<(), String> {
    let expected = if missionpack { "missionpack" } else { "baseq3" };
    if host_product != expected {
        return Err("Local entity media product differs from its pool".to_string());
    }
    Ok(())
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
            slot.start = 0;
            slot.end = 0;
            slot.fade_in = 0;
            slot.life_rate = 0.0;
            slot.le_flags = 0;
            slot.pos = zero_trajectory();
            slot.angles = zero_trajectory();
            slot.bounce_factor = 0.0;
            slot.color = Vec4::default();
            slot.radius = 0.0;
            slot.light = 0.0;
            slot.light_color = Vec3::default();
            slot.mark_type = MarkType::None;
            slot.bounce_sound_type = BounceSoundType::None;
            slot.ref_entity = None;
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
            return Err(format!(
                "{} requires missionpack local entities",
                kind.name()
            ));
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
        self.insert(kind)
    }

    /// `allocate` with the owned `refEntity` (`allocate_with` stores it
    /// for the frame step to mutate and submit).
    pub fn allocate_with(&mut self, kind: LocalKind, ref_entity: RefEntity) -> Result<u64, String> {
        if !self.missionpack && kind.is_missionpack_only() {
            return Err(format!(
                "{} requires missionpack local entities",
                kind.name()
            ));
        }
        if kind.is_sprite() && !matches!(ref_entity, RefEntity::Sprite(_)) {
            return Err(format!("{} requires a sprite", kind.name()));
        }
        if kind.is_model() && !matches!(ref_entity, RefEntity::Model(_)) {
            return Err(format!("{} requires a model", kind.name()));
        }
        if matches!(kind, LocalKind::FadeRgb | LocalKind::Explosion)
            && matches!(ref_entity, RefEntity::Portal(_))
        {
            return Err(format!("{} requires a shaded entity", kind.name()));
        }
        let id = self.insert(kind)?;
        let index = self.ids[&id];
        self.slots[index as usize].ref_entity = Some(ref_entity);
        Ok(id)
    }

    fn insert(&mut self, kind: LocalKind) -> Result<u64, String> {
        if self.free_head == -1 {
            let tail = self.tail;
            self.free_slot(tail)?;
        }
        let index = self.free_head;
        let next_free = self.slots[index as usize].next;
        self.free_head = next_free;
        // Fresh `zeroFields()` record per allocate in `local-entities.ts`;
        // a recycled slot must not inherit the freed entity's fields.
        self.slots[index as usize] = LocalSlot::default();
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

    pub fn slot_of(&self, id: u64) -> Option<&LocalSlot> {
        let index = self.ids.get(&id)?;
        Some(&self.slots[*index as usize])
    }

    pub fn slot_mut_of(&mut self, id: u64) -> Option<&mut LocalSlot> {
        let index = *self.ids.get(&id)?;
        Some(&mut self.slots[index as usize])
    }

    pub fn set_le_flags(&mut self, id: u64, flags: i32) {
        if let Some(slot) = self.slot_mut_of(id) {
            slot.le_flags = flags;
        }
    }

    pub fn set_fade_in(&mut self, id: u64, fade_in: i32) {
        if let Some(slot) = self.slot_mut_of(id) {
            slot.fade_in = fade_in;
        }
    }

    pub fn set_pos(&mut self, id: u64, pos: Trajectory) {
        if let Some(slot) = self.slot_mut_of(id) {
            slot.pos = pos;
        }
    }

    pub fn set_angles(&mut self, id: u64, angles: Trajectory) {
        if let Some(slot) = self.slot_mut_of(id) {
            slot.angles = angles;
        }
    }

    pub fn set_bounce_factor(&mut self, id: u64, bounce_factor: f64) {
        if let Some(slot) = self.slot_mut_of(id) {
            slot.bounce_factor = bounce_factor;
        }
    }

    pub fn set_color(&mut self, id: u64, color: Vec4) {
        if let Some(slot) = self.slot_mut_of(id) {
            slot.color = color;
        }
    }

    pub fn set_radius(&mut self, id: u64, radius: f64) {
        if let Some(slot) = self.slot_mut_of(id) {
            slot.radius = radius;
        }
    }

    pub fn set_light(&mut self, id: u64, light: f64, color: Vec3) {
        if let Some(slot) = self.slot_mut_of(id) {
            slot.light = light;
            slot.light_color = color;
        }
    }

    pub fn set_mark_type(&mut self, id: u64, mark_type: MarkType) {
        if let Some(slot) = self.slot_mut_of(id) {
            slot.mark_type = mark_type;
        }
    }

    pub fn set_bounce_sound_type(&mut self, id: u64, sound_type: BounceSoundType) {
        if let Some(slot) = self.slot_mut_of(id) {
            slot.bounce_sound_type = sound_type;
        }
    }

    pub fn store_ref_entity(&mut self, id: u64, ref_entity: RefEntity) {
        if let Some(slot) = self.slot_mut_of(id) {
            slot.ref_entity = Some(ref_entity);
        }
    }

    fn free_index(&mut self, index: i32) -> Result<(), String> {
        self.ids.retain(|_, slot| *slot != index);
        self.free_slot(index)
    }

    pub fn set_timing(&mut self, id: u64, start: i32, end: i32) {
        if let Some(&index) = self.ids.get(&id) {
            self.slots[index as usize].start = start;
            self.slots[index as usize].end = end;
            let span = end.wrapping_sub(start);
            self.slots[index as usize].life_rate = if span == 0 {
                0.0
            } else {
                f(1.0 / f(span as f64))
            };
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
        let index = self
            .ids
            .remove(&id)
            .ok_or("CG_FreeLocalEntity: not active".to_string())?;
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

    /// Owned diagnostic snapshots (`collectEntities` in `local-entities.ts`).
    pub fn collect_entities<H: LocalEntityHost>(
        &mut self,
        host: &mut H,
        frame: &LocalEntityFrame,
    ) -> Result<(Vec<RefEntity>, Vec<DynamicLight>), String> {
        let mut sink = CollectSink::default();
        self.add_entities(host, frame, &mut sink)?;
        Ok((sink.entities, sink.lights))
    }

    /// Host-loop dispatch (`addEntities` in `local-entities.ts`).
    /// Renderer calls borrow each submission synchronously; here each
    /// submission is a value copy. Records expire at
    /// `frame.time >= endTime` before per-kind dispatch, oldest-first.
    pub fn add_entities<H: LocalEntityHost, S: LocalEntitySceneSink>(
        &mut self,
        host: &mut H,
        frame: &LocalEntityFrame,
        scene: &mut S,
    ) -> Result<(), String> {
        check_local_entity_product(self.pool.missionpack, host.host_product())?;
        let mut index = self.pool.tail;
        while index != -1 {
            let next = self.pool.slots[index as usize].prev;
            if !self.pool.slots[index as usize].active {
                index = next;
                continue;
            }
            if frame.time >= self.pool.slots[index as usize].end {
                self.pool.free_index(index)?;
                index = next;
                continue;
            }
            let kind = self.pool.slots[index as usize]
                .kind
                .ok_or_else(|| "Local entity slot has no record".to_string())?;
            match kind {
                LocalKind::Mark => {}
                LocalKind::Fragment => self.fragment(host, scene, index, frame)?,
                LocalKind::MoveScaleFade | LocalKind::FallScaleFade | LocalKind::ScaleFade => {
                    self.scale_fade(scene, index, frame)?;
                }
                LocalKind::FadeRgb => self.fade_rgb(scene, index, frame)?,
                LocalKind::Explosion => {
                    let entity = self.read_ref(index)?;
                    scene.add_ref_entity(entity);
                    self.explosion_light(scene, index, frame.time);
                }
                LocalKind::SpriteExplosion => self.sprite_explosion(scene, index, frame)?,
                LocalKind::ScorePlum => self.score_plum(host, scene, index, frame)?,
                LocalKind::Kamikaze => self.kamikaze(host, scene, index, frame)?,
                LocalKind::InvulImpact | LocalKind::ShowRefEntity => {
                    let entity = self.read_ref(index)?;
                    scene.add_ref_entity(entity);
                }
                LocalKind::InvulJuiced => self.invul_juiced(host, scene, index, frame)?,
            }
            index = next;
        }
        Ok(())
    }

    fn read_ref(&self, index: i32) -> Result<RefEntity, String> {
        self.pool.slots[index as usize]
            .ref_entity
            .clone()
            .ok_or_else(|| "Local entity slot has no record".to_string())
    }

    fn write_ref(&mut self, index: i32, entity: RefEntity) {
        self.pool.slots[index as usize].ref_entity = Some(entity);
    }

    fn scale_fade<S: LocalEntitySceneSink>(
        &mut self,
        scene: &mut S,
        index: i32,
        frame: &LocalEntityFrame,
    ) -> Result<(), String> {
        let slot = &self.pool.slots[index as usize];
        let kind = slot
            .kind
            .ok_or_else(|| "Local entity slot has no record".to_string())?;
        let start_time = slot.start;
        let fade_in = slot.fade_in;
        let flags = slot.le_flags;
        let entity_radius = slot.radius;
        let color = slot.color;
        let pos = slot.pos;
        let entity = self.read_ref(index)?;
        let mut sprite = match entity {
            RefEntity::Sprite(sprite) => sprite,
            _ => return Err("scale-fade requires a sprite".to_string()),
        };
        let mut c = self.pool.remaining(index, frame.time);
        if kind == LocalKind::MoveScaleFade && fade_in > start_time && frame.time < fade_in {
            c = f(1.0
                - f(f((fade_in.wrapping_sub(frame.time)) as f64)
                    / f((fade_in.wrapping_sub(start_time)) as f64)));
        }
        sprite.shaded.shader_rgba.w = byte(f(f(255.0 * c) * (color.w as f64)));
        if !(kind == LocalKind::MoveScaleFade && (flags & PUFF_DONT_SCALE) != 0) {
            sprite.radius = f(f(entity_radius * f(1.0 - c))
                + if kind == LocalKind::FallScaleFade {
                    16.0
                } else {
                    8.0
                });
        }
        if kind == LocalKind::MoveScaleFade {
            sprite.origin = evaluate_trajectory(&pos, frame.time);
        } else if kind == LocalKind::FallScaleFade {
            let base = pos.base;
            sprite.origin = Vec3 {
                x: sprite.origin.x,
                y: sprite.origin.y,
                z: (f((base.z as f64) - f(f(1.0 - c) * (pos.delta.z as f64)))) as f32,
            };
        }
        // `entity.radius` (the record radius), not the scaled sprite radius.
        if (length3(sub3(sprite.origin, frame.view_origin)) as f64) < entity_radius {
            self.pool.free_index(index)?;
            return Ok(());
        }
        let submission = RefEntity::Sprite(sprite);
        self.write_ref(index, submission.clone());
        scene.add_ref_entity(submission);
        Ok(())
    }

    fn explosion_light<S: LocalEntitySceneSink>(&self, scene: &mut S, index: i32, time: i32) {
        let slot = &self.pool.slots[index as usize];
        let light = slot.light;
        if light == 0.0 {
            return;
        }
        let start = slot.start;
        let end = slot.end;
        let light_color = slot.light_color;
        let entity = match &slot.ref_entity {
            Some(entity) => entity.clone(),
            None => return,
        };
        let origin = match entity {
            RefEntity::Model(record) => record.origin,
            RefEntity::Sprite(record) => record.origin,
            RefEntity::Beam(record) => record.origin,
            RefEntity::RailCore(record) => record.origin,
            RefEntity::RailRings(record) => record.origin,
            RefEntity::Lightning(record) => record.origin,
            RefEntity::Portal(record) => record.origin,
            RefEntity::Poly(_) => Vec3::default(),
        };
        let mut frac =
            f(f((time.wrapping_sub(start)) as f64) / f((end.wrapping_sub(start)) as f64));
        frac = if frac < 0.5 {
            1.0
        } else {
            f(1.0 - f(f(frac - 0.5) * 2.0))
        };
        scene.add_light(DynamicLight {
            origin: [origin.x as f64, origin.y as f64, origin.z as f64],
            radius: f(light * frac),
            color: [
                light_color.x as f64,
                light_color.y as f64,
                light_color.z as f64,
            ],
        });
    }

    fn sprite_explosion<S: LocalEntitySceneSink>(
        &mut self,
        scene: &mut S,
        index: i32,
        frame: &LocalEntityFrame,
    ) -> Result<(), String> {
        let slot = &self.pool.slots[index as usize];
        let start = slot.start;
        let end = slot.end;
        let entity = self.read_ref(index)?;
        let mut sprite = match entity {
            RefEntity::Sprite(sprite) => sprite,
            _ => return Err("sprite-explosion requires a sprite".to_string()),
        };
        let c = (1.0f64).min(f(
            f((end.wrapping_sub(frame.time)) as f64) / f((end.wrapping_sub(start)) as f64)
        ));
        sprite.shaded.shader_rgba = Vec4 {
            x: 255.0,
            y: 255.0,
            z: 255.0,
            w: byte(f(f(255.0 * c) * f(0.33))),
        };
        sprite.radius = f(f(42.0 * f(1.0 - c)) + 30.0);
        scene.add_ref_entity(RefEntity::Sprite(sprite));
        self.explosion_light(scene, index, frame.time);
        Ok(())
    }

    fn fade_rgb<S: LocalEntitySceneSink>(
        &mut self,
        scene: &mut S,
        index: i32,
        frame: &LocalEntityFrame,
    ) -> Result<(), String> {
        let color = self.pool.slots[index as usize].color;
        let rem = self.pool.remaining(index, frame.time);
        let mut entity = self.read_ref(index)?;
        let scaled = rgba(color, rem * 255.0);
        match &mut entity {
            RefEntity::Model(record) => record.shaded.shader_rgba = scaled,
            RefEntity::Sprite(record) => record.shaded.shader_rgba = scaled,
            RefEntity::Beam(record) => record.shaded.shader_rgba = scaled,
            RefEntity::RailCore(record) => record.shaded.shader_rgba = scaled,
            RefEntity::RailRings(record) => record.shaded.shader_rgba = scaled,
            RefEntity::Lightning(record) => record.shaded.shader_rgba = scaled,
            RefEntity::Portal(_) | RefEntity::Poly(_) => {}
        }
        let submission = entity.clone();
        self.write_ref(index, entity);
        scene.add_ref_entity(submission);
        Ok(())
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

    fn fragment<H: LocalEntityHost, S: LocalEntitySceneSink>(
        &mut self,
        host: &mut H,
        scene: &mut S,
        index: i32,
        frame: &LocalEntityFrame,
    ) -> Result<(), String> {
        let (pos, end, flags, angles, bounce) = {
            let slot = &self.pool.slots[index as usize];
            (
                slot.pos,
                slot.end,
                slot.le_flags,
                slot.angles,
                slot.bounce_sound_type,
            )
        };
        let entity = self.read_ref(index)?;
        let mut model = match entity {
            RefEntity::Model(model) => model,
            _ => return Err("fragment requires a model".to_string()),
        };
        if pos.tr_type == TrajectoryType::Stationary {
            let t = end.wrapping_sub(frame.time);
            if t < 1000 {
                model.lighting_origin = model.origin;
                model.shaded.render_flags |= RF_LIGHTING_ORIGIN;
                let origin = model.origin;
                model.origin = Vec3 {
                    x: origin.x,
                    y: origin.y,
                    z: (f((origin.z as f64) - f(16.0 * f(1.0 - f((t as f64) / 1000.0))))) as f32,
                };
                // `re.origin = origin` after the submission in
                // `local-entities.ts`: only the submitted copy carries
                // the lowered origin; the stored record stays at the
                // base `lighting_origin`.
                let submission = RefEntity::Model(model.clone());
                model.origin = origin;
                self.write_ref(index, RefEntity::Model(model));
                scene.add_ref_entity(submission);
            } else {
                let submission = RefEntity::Model(model);
                self.write_ref(index, submission.clone());
                scene.add_ref_entity(submission);
            }
            return Ok(());
        }
        let new_origin = evaluate_trajectory(&pos, frame.time);
        let start = model.origin;
        let trace = host.trace(start, new_origin);
        if trace.fraction == 1.0 {
            model.origin = new_origin;
            if (flags & TUMBLE) != 0 {
                model.axis = angles_to_axis(evaluate_trajectory(&angles, frame.time));
            }
            let submission = RefEntity::Model(model);
            self.write_ref(index, submission.clone());
            scene.add_ref_entity(submission);
            if bounce == BounceSoundType::Blood {
                self.blood_trail(host, index, frame)?;
            }
            return Ok(());
        }
        if (host.point_contents(trace.end) & i32::MIN) != 0 {
            self.pool.free_index(index)?;
            return Ok(());
        }
        // CM allsolid leaves the zero-initialized source plane untouched.
        let normal = match trace.plane_normal {
            Some(normal) => normal,
            None => {
                if !trace.all_solid {
                    return Err("Fragment impact has no trace plane".to_string());
                }
                Vec3::default()
            }
        };
        self.bounce_mark(host, index, trace.end, normal);
        self.bounce_sound(host, index, trace.end);
        self.reflect_velocity(index, &trace, normal, frame);
        let submission = RefEntity::Model(model);
        self.write_ref(index, submission.clone());
        scene.add_ref_entity(submission);
        Ok(())
    }

    fn reflect_velocity(
        &mut self,
        index: i32,
        trace: &LocalTrace,
        normal: Vec3,
        frame: &LocalEntityFrame,
    ) {
        let slot = &mut self.pool.slots[index as usize];
        let hit_time = f(f((frame.time.wrapping_sub(frame.frame_time)) as f64)
            + f((frame.frame_time as f64) * trace.fraction)) as i32;
        let velocity = evaluate_trajectory_delta(&slot.pos, hit_time);
        let dot = dot3(velocity, normal);
        let delta = scale3(
            add3(velocity, scale3(normal, (f(-2.0 * (dot as f64))) as f32)),
            slot.bounce_factor as f32,
        );
        let stationary = trace.all_solid
            || (normal.z > 0.0
                && (delta.z < 40.0
                    || delta.z < (f((-(frame.frame_time as f64)) * (delta.z as f64))) as f32));
        slot.pos = Trajectory {
            tr_type: if stationary {
                TrajectoryType::Stationary
            } else {
                slot.pos.tr_type
            },
            time: frame.time,
            duration: slot.pos.duration,
            base: trace.end,
            delta,
        };
    }

    fn bounce_mark<H: LocalEntityHost>(
        &mut self,
        host: &mut H,
        index: i32,
        origin: Vec3,
        normal: Vec3,
    ) {
        let mark = self.pool.slots[index as usize].mark_type;
        if mark != MarkType::None {
            let blood = mark == MarkType::Blood;
            let radius =
                ((if blood { 16 } else { 8 }) + (host.rand() & if blood { 31 } else { 15 })) as f64;
            let shader = if blood {
                host.host_media().blood_mark_shader.clone()
            } else {
                host.host_media().burn_mark_shader.clone()
            };
            let orientation = f(host.random() * 360.0);
            host.impact_mark(&ImpactMarkRequest {
                shader,
                origin,
                direction: normal,
                orientation,
                color: Vec4 {
                    x: 1.0,
                    y: 1.0,
                    z: 1.0,
                    w: 1.0,
                },
                alpha_fade: true,
                radius,
                temporary: false,
            });
        }
        self.pool.slots[index as usize].mark_type = MarkType::None;
    }

    fn bounce_sound<H: LocalEntityHost>(&mut self, host: &mut H, index: i32, origin: Vec3) {
        let bounce = self.pool.slots[index as usize].bounce_sound_type;
        if bounce == BounceSoundType::Blood && (host.rand() & 1) == 1 {
            let value = host.rand() & 3;
            let sounds = host.host_media().gib_bounce_sounds;
            let sound = match value {
                0 => sounds[0],
                1 => sounds[1],
                _ => sounds[2],
            };
            host.start_sound(
                sound,
                ENTITYNUM_WORLD,
                0,
                LocalSoundOrigin::Fixed(origin),
                127,
            );
        }
        self.pool.slots[index as usize].bounce_sound_type = BounceSoundType::None;
    }

    fn blood_trail<H: LocalEntityHost>(
        &mut self,
        host: &mut H,
        index: i32,
        frame: &LocalEntityFrame,
    ) -> Result<(), String> {
        let step: i32 = 150;
        let start = step
            .wrapping_mul((frame.time.wrapping_sub(frame.frame_time).wrapping_add(step)) / step);
        let end = step.wrapping_mul(frame.time / step);
        let shader = host.host_media().blood_trail_shader.clone();
        let mut time = start;
        loop {
            if time > end {
                break;
            }
            // A recycled slot would change readCurrent() here; pool
            // recycling during the step stays host-side (the host owns
            // the effect system that allocates).
            let pos = self.pool.slots[index as usize].pos;
            let origin = evaluate_trajectory(&pos, time);
            host.smoke_puff(&SmokePuffPlan {
                origin,
                velocity: Vec3::default(),
                radius: 20.0,
                color: Vec4 {
                    x: 1.0,
                    y: 1.0,
                    z: 1.0,
                    w: 1.0,
                },
                duration_ms: 2000,
                start_ms: time,
                fade_in_ms: 0,
                flags: 0,
                shader: shader.clone(),
            });
            time = time.wrapping_add(step);
        }
        Ok(())
    }

    fn score_plum<H: LocalEntityHost, S: LocalEntitySceneSink>(
        &mut self,
        host: &mut H,
        scene: &mut S,
        index: i32,
        frame: &LocalEntityFrame,
    ) -> Result<(), String> {
        let (radius0, pos) = {
            let slot = &self.pool.slots[index as usize];
            (slot.radius, slot.pos)
        };
        let entity = self.read_ref(index)?;
        let mut sprite = match entity {
            RefEntity::Sprite(sprite) => sprite,
            _ => return Err("score-plum requires a sprite".to_string()),
        };
        let c = self.pool.remaining(index, frame.time);
        let mut score = radius0 as i32;
        let mut color = if score < 0 {
            Vec4 {
                x: 255.0,
                y: 17.0,
                z: 17.0,
                w: 255.0,
            }
        } else if score >= 50 {
            Vec4 {
                x: 255.0,
                y: 0.0,
                z: 255.0,
                w: 255.0,
            }
        } else if score >= 20 {
            Vec4 {
                x: 0.0,
                y: 0.0,
                z: 255.0,
                w: 255.0,
            }
        } else if score >= 10 {
            Vec4 {
                x: 255.0,
                y: 255.0,
                z: 0.0,
                w: 255.0,
            }
        } else if score >= 2 {
            Vec4 {
                x: 0.0,
                y: 255.0,
                z: 0.0,
                w: 255.0,
            }
        } else {
            Vec4 {
                x: 255.0,
                y: 255.0,
                z: 255.0,
                w: 255.0,
            }
        };
        if c < 0.25 {
            color.w = byte(f(f(255.0 * 4.0) * c));
        }
        sprite.shaded.shader_rgba = color;
        sprite.radius = 4.0;
        let base = pos.base;
        let mut origin = Vec3 {
            x: base.x,
            y: base.y,
            z: (f((base.z as f64) + f(110.0 - f(c * 100.0)))) as f32,
        };
        let direction = normalize3(cross3(
            sub3(frame.view_origin, origin),
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
        ));
        let phase = f(f(c * 2.0) * f(std::f64::consts::PI));
        origin = add3(
            origin,
            scale3(direction, (f(-10.0 + f(20.0 * f(phase.sin())))) as f32),
        );
        if (length3(sub3(origin, frame.view_origin)) as f64) < 20.0 {
            self.pool.free_index(index)?;
            return Ok(());
        }
        let negative = score < 0;
        if negative {
            score = -score;
        }
        let mut digits = Vec::new();
        loop {
            digits.push(score % 10);
            score /= 10;
            if score == 0 {
                break;
            }
        }
        if negative {
            digits.push(10);
        }
        for slot in 0..digits.len() {
            sprite.origin = add3(
                origin,
                scale3(
                    direction,
                    (f(f(f((digits.len() as f64) / 2.0) - (slot as f64)) * 8.0)) as f32,
                ),
            );
            let digit = digits[digits.len() - 1 - slot];
            if !(0..=10).contains(&digit) {
                self.write_ref(index, RefEntity::Sprite(sprite));
                return Err("Missing score digit shader".to_string());
            }
            sprite.shaded.custom_shader = host.host_media().number_shaders[digit as usize].clone();
            scene.add_ref_entity(RefEntity::Sprite(sprite.clone()));
        }
        self.write_ref(index, RefEntity::Sprite(sprite));
        Ok(())
    }

    fn kamikaze<H: LocalEntityHost, S: LocalEntitySceneSink>(
        &mut self,
        host: &mut H,
        scene: &mut S,
        index: i32,
        frame: &LocalEntityFrame,
    ) -> Result<(), String> {
        if host.host_product() != "missionpack" {
            return Err("Kamikaze requires missionpack media".to_string());
        }
        let mission = host
            .host_mission_media()
            .ok_or_else(|| "Kamikaze requires missionpack media".to_string())?
            .clone();
        let (start, mut flags, color, angles) = {
            let slot = &self.pool.slots[index as usize];
            (slot.start, slot.le_flags, slot.color, slot.angles)
        };
        let entity = self.read_ref(index)?;
        let mut model = match entity {
            RefEntity::Model(model) => model,
            _ => return Err("kamikaze requires a model".to_string()),
        };
        let t = frame.time.wrapping_sub(start);
        let base_axis = angles_to_axis(Vec3::default());
        if t > 0 && t < 2000 {
            if (flags & SOUND1) == 0 {
                host.start_sound(
                    mission.kamikaze_explode_sound,
                    host.host_client_num(),
                    0,
                    LocalSoundOrigin::Local,
                    127,
                );
                flags |= SOUND1;
            }
            self.shockwave(
                scene,
                &mission,
                model.shaded.shader_time,
                model.origin,
                base_axis.clone(),
                t,
                0,
                2000,
                1500,
                1320,
            )?;
        }
        if t > 250 && t < 2250 {
            model.shaded.shader_rgba = rgba(color, self.pool.remaining(index, frame.time) * 255.0);
            let c = if t < 2000 {
                f(f((t - 250) as f64) / 1750.0)
            } else {
                if (flags & SOUND2) == 0 {
                    host.start_sound(
                        mission.kamikaze_implode_sound,
                        host.host_client_num(),
                        0,
                        LocalSoundOrigin::Local,
                        127,
                    );
                    flags |= SOUND2;
                }
                f(f((2250 - t) as f64) / 250.0)
            };
            model.axis = scaled_axis(base_axis, (f(f(c * 720.0) / 72.0)) as f32);
            model.non_normalized_axes = true;
            let submission = RefEntity::Model(model.clone());
            self.write_ref(index, submission.clone());
            scene.add_ref_entity(submission);
            scene.add_light(DynamicLight {
                origin: [
                    model.origin.x as f64,
                    model.origin.y as f64,
                    model.origin.z as f64,
                ],
                radius: f(c * 1000.0),
                color: [1.0, 1.0, c],
            });
        }
        if t > 2000 && t < 3000 {
            let angles_base = angles.base;
            if angles_base == Vec3::default() {
                let base = Vec3 {
                    x: (f(host.random() * 360.0)) as f32,
                    y: (f(host.random() * 360.0)) as f32,
                    z: (f(host.random() * 360.0)) as f32,
                };
                let mut updated = angles;
                updated.base = base;
                self.pool.slots[index as usize].angles = updated;
                self.shockwave(
                    scene,
                    &mission,
                    model.shaded.shader_time,
                    model.origin,
                    angles_to_axis(base),
                    t,
                    2000,
                    3000,
                    2500,
                    704,
                )?;
            } else {
                self.shockwave(
                    scene,
                    &mission,
                    model.shaded.shader_time,
                    model.origin,
                    angles_to_axis(angles_base),
                    t,
                    2000,
                    3000,
                    2500,
                    704,
                )?;
            }
        }
        self.pool.slots[index as usize].le_flags = flags;
        self.write_ref(index, RefEntity::Model(model));
        Ok(())
    }

    fn shockwave<S: LocalEntitySceneSink>(
        &self,
        scene: &mut S,
        mission: &MissionLocalEntityMedia,
        shader_time: f64,
        origin: Vec3,
        axis: Axis,
        time: i32,
        start: i32,
        end: i32,
        fade: i32,
        radius: i32,
    ) -> Result<(), String> {
        if !self.pool.missionpack {
            return Err("Shockwave requires missionpack media".to_string());
        }
        let mut shock = create_model_entity(mission.kamikaze_shock_wave.clone());
        shock.shaded.shader_time = shader_time;
        shock.origin = origin;
        let c = f(f((time - start) as f64) / f((end - start) as f64));
        shock.axis = scaled_axis(axis, (f(f(c * (radius as f64)) / 88.0)) as f32);
        shock.non_normalized_axes = true;
        let alpha = if time > fade {
            f(f((time - fade) as f64) / f((end - fade) as f64))
        } else {
            0.0
        };
        let channel = byte(255.0 - f(alpha * 255.0));
        shock.shaded.shader_rgba = Vec4 {
            x: channel,
            y: channel,
            z: channel,
            w: channel,
        };
        scene.add_ref_entity(RefEntity::Model(shock));
        Ok(())
    }

    fn invul_juiced<H: LocalEntityHost, S: LocalEntitySceneSink>(
        &mut self,
        host: &mut H,
        scene: &mut S,
        index: i32,
        frame: &LocalEntityFrame,
    ) -> Result<(), String> {
        let start = self.pool.slots[index as usize].start;
        let entity = self.read_ref(index)?;
        let mut model = match entity {
            RefEntity::Model(model) => model,
            _ => return Err("invulnerability-juiced requires a model".to_string()),
        };
        let t = frame.time.wrapping_sub(start);
        if t > 3000 {
            let xy = f(1.0 + f(f(f(0.3) * f((t - 3000) as f64)) / 2000.0));
            let z = f(f(0.7) + f(f(f(0.3) * f((2000 - (t - 3000)) as f64)) / 2000.0));
            let forward = model.axis.forward;
            let left = model.axis.left;
            let up = model.axis.up;
            model.axis.forward = Vec3 {
                x: xy as f32,
                y: forward.y,
                z: forward.z,
            };
            model.axis.left = Vec3 {
                x: left.x,
                y: xy as f32,
                z: left.z,
            };
            model.axis.up = Vec3 {
                x: up.x,
                y: up.y,
                z: z as f32,
            };
        }
        if t > 5000 {
            self.pool.slots[index as usize].end = 0;
            let origin = model.origin;
            self.write_ref(index, RefEntity::Model(model));
            host.gib_player(origin);
        } else {
            let submission = RefEntity::Model(model);
            self.write_ref(index, submission.clone());
            scene.add_ref_entity(submission);
        }
        Ok(())
    }
}

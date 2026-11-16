// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 entity-shared interface set. Port of
//! `src/content/q3/base/shared/entity-shared.ts` (`ServerEntityFlags`,
//! `EntityCollisionModel`, `EntityBodyBinding`, `EntityShared`,
//! `SharedEntityState`, `SharedEntity`). `BodyState`/`LinkedBody` come
//! from `src/contracts/world.ts` ([`quake_contracts::world`]); the
//! `SharedEntityState` field body is `EntityStateFields` from
//! `src/network/q3/state/entity.ts`, re-exported by
//! `src/content/q3/base/shared/entity-state.ts`.

use quake_contracts::math::Vec3;
use quake_contracts::world::{BodyState, LinkedBody};

pub const NOCLIENT: i32 = 1;
pub const CLIENTMASK: i32 = 2;
pub const BOT: i32 = 8;
pub const BROADCAST: i32 = 32;
pub const PORTAL: i32 = 64;
pub const USE_CURRENT_ORIGIN: i32 = 128;
pub const SINGLECLIENT: i32 = 256;
pub const NOSERVERINFO: i32 = 512;
pub const NOTSINGLECLIENT: i32 = 2048;

/// `ServerEntityFlags` in `entity-shared.ts`: server entity flag bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum ServerEntityFlags {
    NoClient = 1,
    ClientMask = 2,
    Bot = 8,
    Broadcast = 32,
    Portal = 64,
    UseCurrentOrigin = 128,
    SingleClient = 256,
    NoServerInfo = 512,
    NotSingleClient = 2048,
}

/// Collision model (`EntityCollisionModel` in `entity-shared.ts`):
/// `{ kind: "inline", index } | { kind: "box" | "capsule" }`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EntityCollisionModel {
    Inline(i32),
    Box,
    Capsule,
}

impl Default for EntityCollisionModel {
    fn default() -> Self {
        EntityCollisionModel::Box
    }
}

/// `EntityBodyBinding` in `entity-shared.ts`: per-entity view of the
/// shared body authority. `read` always yields the current state;
/// `linked` yields the record captured by the last source-defined
/// link, or `None` while unlinked.
pub trait EntityBodyBinding {
    fn read(&self) -> BodyState;
    fn write(&mut self, value: BodyState);
    fn linked(&self) -> Option<LinkedBody>;
}

/// Owned in-memory [`EntityBodyBinding`]: the backing store for an
/// [`EntityShared`] detached from a world body table. Link state is
/// driven through [`OwnedEntityBodyBinding::set_linked_body`], the
/// seam a body table's link/unlink transitions write through.
#[derive(Clone, Debug, PartialEq)]
pub struct OwnedEntityBodyBinding {
    state: BodyState,
    linked_body: Option<LinkedBody>,
}

impl OwnedEntityBodyBinding {
    pub fn new(state: BodyState) -> Self {
        Self {
            state,
            linked_body: None,
        }
    }

    /// Install or clear the linked record (`link`/`unlink` in the
    /// owning body table).
    pub fn set_linked_body(&mut self, linked: Option<LinkedBody>) {
        self.linked_body = linked;
    }
}

impl Default for OwnedEntityBodyBinding {
    fn default() -> Self {
        Self::new(BodyState {
            origin: Vec3::default(),
            angles: Vec3::default(),
            velocity: Vec3::default(),
            bounds: quake_contracts::math::Bounds::default(),
            ground: None,
        })
    }
}

impl EntityBodyBinding for OwnedEntityBodyBinding {
    fn read(&self) -> BodyState {
        self.state.clone()
    }

    fn write(&mut self, value: BodyState) {
        self.state = value;
    }

    fn linked(&self) -> Option<LinkedBody> {
        self.linked_body.clone()
    }
}

/// `EntityShared` private save slice (`capturePrivateState` return):
/// the captured previous link plus the absolute-bounds overrides.
#[derive(Clone, Debug, PartialEq)]
pub struct EntityPrivateState {
    pub previous_link: Option<LinkedBody>,
    pub abs_min_override: Option<Vec3>,
    pub abs_max_override: Option<Vec3>,
}

/// `EntityShared` in `entity-shared.ts` (source `entityShared_t`
/// metadata). `svFlags`/`singleClient`/`contents`/`ownerNum`/`model`
/// are plain fields; `mins`/`maxs`/`currentOrigin`/`currentAngles`
/// forward to the body binding, and `linked`/`linkcount`/`absmin`/
/// `absmax` resolve through the live link, the captured previous
/// link, and the bounds overrides.
#[derive(Clone, Debug)]
pub struct EntityShared<B: EntityBodyBinding = OwnedEntityBodyBinding> {
    pub sv_flags: i32,
    pub single_client: i32,
    pub model: EntityCollisionModel,
    pub contents: i32,
    pub owner_num: i32,
    body: B,
    previous_link: Option<LinkedBody>,
    current_origin_view: Option<Vec3>,
    abs_min_override: Option<Vec3>,
    abs_max_override: Option<Vec3>,
}

impl<B: EntityBodyBinding> EntityShared<B> {
    pub fn new(body: B) -> Self {
        Self {
            sv_flags: 0,
            single_client: 0,
            model: EntityCollisionModel::Box,
            contents: 0,
            owner_num: 0,
            body,
            previous_link: None,
            current_origin_view: None,
            abs_min_override: None,
            abs_max_override: None,
        }
    }

    pub fn body(&self) -> &B {
        &self.body
    }

    pub fn body_mut(&mut self) -> &mut B {
        &mut self.body
    }

    /// `linked` getter: a live link record exists.
    pub fn linked(&self) -> bool {
        self.body.linked().is_some()
    }

    /// `captureLink()`: remember the current link if any, so its
    /// count and absolute bounds survive a later unlink.
    pub fn capture_link(&mut self) {
        if let Some(linked) = self.body.linked() {
            self.previous_link = Some(linked);
        }
    }

    /// `linkcount` getter: live count, else previous, else 0.
    pub fn link_count(&self) -> i64 {
        if let Some(linked) = self.body.linked() {
            return linked.link_count;
        }
        if let Some(previous) = &self.previous_link {
            return previous.link_count;
        }
        0
    }

    /// `mins` getter: `body.bounds.min`.
    pub fn mins(&self) -> Vec3 {
        self.body.read().bounds.min
    }

    /// `mins` setter: rewrites `bounds.min`, preserving the rest of
    /// the body state.
    pub fn set_mins(&mut self, value: Vec3) {
        let mut state = self.body.read();
        state.bounds.min = value;
        self.body.write(state);
    }

    /// `maxs` getter: `body.bounds.max`.
    pub fn maxs(&self) -> Vec3 {
        self.body.read().bounds.max
    }

    /// `maxs` setter: rewrites `bounds.max`, preserving the rest of
    /// the body state.
    pub fn set_maxs(&mut self, value: Vec3) {
        let mut state = self.body.read();
        state.bounds.max = value;
        self.body.write(state);
    }

    /// `currentOrigin` getter with the temporary-view override.
    pub fn current_origin(&self) -> Vec3 {
        self.current_origin_view.unwrap_or(self.body.read().origin)
    }

    /// `currentOrigin` setter: writes the body origin and, inside a
    /// temporary view, the viewed origin with it.
    pub fn set_current_origin(&mut self, value: Vec3) {
        let mut state = self.body.read();
        state.origin = value;
        self.body.write(state);
        if let Some(view) = &mut self.current_origin_view {
            *view = value;
        }
    }

    /// `withCurrentOrigin` scoped override. ClientThink links a
    /// snapped source origin while the body origin retains movement
    /// precision; the previous view (if any) is restored on exit, so
    /// calls nest.
    pub fn with_current_origin<R>(
        &mut self,
        origin: Vec3,
        call: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let previous = self.current_origin_view.replace(origin);
        let result = call(self);
        self.current_origin_view = previous;
        result
    }

    /// `currentAngles` getter.
    pub fn current_angles(&self) -> Vec3 {
        self.body.read().angles
    }

    /// `currentAngles` setter.
    pub fn set_current_angles(&mut self, value: Vec3) {
        let mut state = self.body.read();
        state.angles = value;
        self.body.write(state);
    }

    /// `capturePrivateState()`: snapshot the previous link and the
    /// bounds overrides for save. Saving inside a temporary origin
    /// view is an error.
    pub fn capture_private_state(&self) -> Result<EntityPrivateState, String> {
        if self.current_origin_view.is_some() {
            return Err("Cannot save inside a Q3 temporary origin view".to_string());
        }
        Ok(EntityPrivateState {
            previous_link: self.previous_link.clone(),
            abs_min_override: self.abs_min_override,
            abs_max_override: self.abs_max_override,
        })
    }

    /// `restorePrivateState(state)`: reinstate a captured private
    /// slice. Restoring inside a temporary origin view is an error.
    pub fn restore_private_state(
        &mut self,
        state: EntityPrivateState,
    ) -> Result<(), String> {
        if self.current_origin_view.is_some() {
            return Err("Cannot restore inside a Q3 temporary origin view".to_string());
        }
        self.previous_link = state.previous_link;
        self.abs_min_override = state.abs_min_override;
        self.abs_max_override = state.abs_max_override;
        Ok(())
    }

    /// `clearBoundsOverrides()`: drop both absolute-bounds overrides.
    pub fn clear_bounds_overrides(&mut self) {
        self.abs_min_override = None;
        self.abs_max_override = None;
    }

    /// `absmin` setter: pins the absolute minimum until cleared.
    pub fn set_absmin(&mut self, value: Vec3) {
        self.abs_min_override = Some(value);
    }

    /// `absmax` setter: pins the absolute maximum until cleared.
    pub fn set_absmax(&mut self, value: Vec3) {
        self.abs_max_override = Some(value);
    }

    /// `absmin` getter: override, else live link bounds, else
    /// previous link bounds, else zero.
    pub fn absmin(&self) -> Vec3 {
        if let Some(value) = self.abs_min_override {
            return value;
        }
        if let Some(linked) = self.body.linked() {
            return linked.absolute_bounds.min;
        }
        if let Some(previous) = &self.previous_link {
            return previous.absolute_bounds.min;
        }
        Vec3::default()
    }

    /// `absmax` getter: override, else live link bounds, else
    /// previous link bounds, else zero.
    pub fn absmax(&self) -> Vec3 {
        if let Some(value) = self.abs_max_override {
            return value;
        }
        if let Some(linked) = self.body.linked() {
            return linked.absolute_bounds.max;
        }
        if let Some(previous) = &self.previous_link {
            return previous.absolute_bounds.max;
        }
        Vec3::default()
    }
}

/// `Trajectory<T>` in `src/network/q3/state/trajectory.ts`: wire
/// storage preserves numeric mod tags, so `type` stays a raw `i32`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EntityTrajectory {
    pub type_: i32,
    pub time: i32,
    pub duration: i32,
    pub base: Vec3,
    pub delta: Vec3,
}

impl EntityTrajectory {
    /// `zeroTrajectory(type)` in `network/q3/state/entity.ts`.
    pub fn zero(type_: i32) -> Self {
        Self {
            type_,
            time: 0,
            duration: 0,
            base: Vec3::default(),
            delta: Vec3::default(),
        }
    }
}

/// `EntityStateFields` in `network/q3/state/entity.ts`: the owned
/// `entityState_t` field set (`EntityStateRecord` minus its copy
/// methods). Immutable vector and trajectory records are replaced
/// wholesale on updates, as in TS.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EntityStateFields {
    pub number: i32,
    pub e_type: i32,
    pub e_flags: i32,
    pub pos: EntityTrajectory,
    pub apos: EntityTrajectory,
    pub time: i32,
    pub time2: i32,
    pub origin: Vec3,
    pub origin2: Vec3,
    pub angles: Vec3,
    pub angles2: Vec3,
    pub other_entity_num: i32,
    pub other_entity_num2: i32,
    pub ground_entity_num: i32,
    pub constant_light: i32,
    pub loop_sound: i32,
    pub modelindex: i32,
    pub modelindex2: i32,
    pub client_num: i32,
    pub frame: i32,
    pub solid: i32,
    pub event: i32,
    pub event_parm: i32,
    pub powerups: i32,
    pub weapon: i32,
    pub legs_anim: i32,
    pub torso_anim: i32,
    pub generic1: i32,
}

impl EntityStateFields {
    /// `EntityStateRecord` creation: memset-zero with both
    /// trajectories zeroed at `zero_type` (`EntityState` uses 0).
    pub fn zero(zero_type: i32) -> Self {
        Self {
            pos: EntityTrajectory::zero(zero_type),
            apos: EntityTrajectory::zero(zero_type),
            ..Self::default()
        }
    }

    /// `EntityStateRecord.copy`: detached field-by-field copy.
    pub fn copy(&self) -> Self {
        let mut result = Self::zero(self.pos.type_);
        result.copy_from(self);
        result
    }

    /// `EntityStateRecord.copyFrom`: field-by-field copy in place.
    pub fn copy_from(&mut self, source: &EntityStateFields) {
        copy_entity_state_fields(self, source);
    }
}

/// `copyEntityStateFields` in `network/q3/state/entity.ts`.
pub fn copy_entity_state_fields(
    target: &mut EntityStateFields,
    source: &EntityStateFields,
) {
    target.number = source.number;
    target.e_type = source.e_type;
    target.e_flags = source.e_flags;
    target.pos = source.pos;
    target.apos = source.apos;
    target.time = source.time;
    target.time2 = source.time2;
    target.origin = source.origin;
    target.origin2 = source.origin2;
    target.angles = source.angles;
    target.angles2 = source.angles2;
    target.other_entity_num = source.other_entity_num;
    target.other_entity_num2 = source.other_entity_num2;
    target.ground_entity_num = source.ground_entity_num;
    target.constant_light = source.constant_light;
    target.loop_sound = source.loop_sound;
    target.modelindex = source.modelindex;
    target.modelindex2 = source.modelindex2;
    target.client_num = source.client_num;
    target.frame = source.frame;
    target.solid = source.solid;
    target.event = source.event;
    target.event_parm = source.event_parm;
    target.powerups = source.powerups;
    target.weapon = source.weapon;
    target.legs_anim = source.legs_anim;
    target.torso_anim = source.torso_anim;
    target.generic1 = source.generic1;
}

/// `SharedEntityState` in `entity-shared.ts`:
/// `Omit<Readonly<EntityStateFields>, "number" | "solid" |
/// "modelindex"> & Pick<EntityStateFields, "number" | "solid" |
/// "modelindex">`. Every field reads through; only `number`,
/// `solid`, and `modelindex` may be written directly. Bulk state
/// transitions go through [`SharedEntityState::copy_from`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SharedEntityState {
    fields: EntityStateFields,
}

impl SharedEntityState {
    /// Zeroed state with both trajectories at `zero_type`, as
    /// `EntityState` creation (`super(0)` for the default).
    pub fn zero(zero_type: i32) -> Self {
        Self {
            fields: EntityStateFields::zero(zero_type),
        }
    }

    /// Read-only view of the full field set.
    pub fn fields(&self) -> &EntityStateFields {
        &self.fields
    }

    /// Unwrap into the owned field set.
    pub fn into_fields(self) -> EntityStateFields {
        self.fields
    }

    /// Detached field-by-field copy (`EntityStateRecord.copy`).
    pub fn copy(&self) -> Self {
        Self {
            fields: self.fields.copy(),
        }
    }

    /// Field-by-field copy in place (`copyFrom`).
    pub fn copy_from(&mut self, source: &SharedEntityState) {
        self.fields.copy_from(&source.fields);
    }

    /// Field-by-field copy from a bare field set.
    pub fn copy_from_fields(&mut self, source: &EntityStateFields) {
        self.fields.copy_from(source);
    }

    pub fn number(&self) -> i32 {
        self.fields.number
    }

    pub fn set_number(&mut self, value: i32) {
        self.fields.number = value;
    }

    pub fn solid(&self) -> i32 {
        self.fields.solid
    }

    pub fn set_solid(&mut self, value: i32) {
        self.fields.solid = value;
    }

    pub fn modelindex(&self) -> i32 {
        self.fields.modelindex
    }

    pub fn set_modelindex(&mut self, value: i32) {
        self.fields.modelindex = value;
    }

    pub fn e_type(&self) -> i32 {
        self.fields.e_type
    }

    pub fn e_flags(&self) -> i32 {
        self.fields.e_flags
    }

    pub fn pos(&self) -> EntityTrajectory {
        self.fields.pos
    }

    pub fn apos(&self) -> EntityTrajectory {
        self.fields.apos
    }

    pub fn time(&self) -> i32 {
        self.fields.time
    }

    pub fn time2(&self) -> i32 {
        self.fields.time2
    }

    pub fn origin(&self) -> Vec3 {
        self.fields.origin
    }

    pub fn origin2(&self) -> Vec3 {
        self.fields.origin2
    }

    pub fn angles(&self) -> Vec3 {
        self.fields.angles
    }

    pub fn angles2(&self) -> Vec3 {
        self.fields.angles2
    }

    pub fn other_entity_num(&self) -> i32 {
        self.fields.other_entity_num
    }

    pub fn other_entity_num2(&self) -> i32 {
        self.fields.other_entity_num2
    }

    pub fn ground_entity_num(&self) -> i32 {
        self.fields.ground_entity_num
    }

    pub fn constant_light(&self) -> i32 {
        self.fields.constant_light
    }

    pub fn loop_sound(&self) -> i32 {
        self.fields.loop_sound
    }

    pub fn modelindex2(&self) -> i32 {
        self.fields.modelindex2
    }

    pub fn client_num(&self) -> i32 {
        self.fields.client_num
    }

    pub fn frame(&self) -> i32 {
        self.fields.frame
    }

    pub fn event(&self) -> i32 {
        self.fields.event
    }

    pub fn event_parm(&self) -> i32 {
        self.fields.event_parm
    }

    pub fn powerups(&self) -> i32 {
        self.fields.powerups
    }

    pub fn weapon(&self) -> i32 {
        self.fields.weapon
    }

    pub fn legs_anim(&self) -> i32 {
        self.fields.legs_anim
    }

    pub fn torso_anim(&self) -> i32 {
        self.fields.torso_anim
    }

    pub fn generic1(&self) -> i32 {
        self.fields.generic1
    }
}

impl From<EntityStateFields> for SharedEntityState {
    fn from(fields: EntityStateFields) -> Self {
        Self { fields }
    }
}

/// `SharedEntity` in `entity-shared.ts`: the network state (`s`)
/// paired with the shared server metadata (`r`).
#[derive(Clone, Debug)]
pub struct SharedEntity<B: EntityBodyBinding = OwnedEntityBodyBinding> {
    pub s: SharedEntityState,
    pub r: EntityShared<B>,
}

impl<B: EntityBodyBinding> SharedEntity<B> {
    pub fn new(s: SharedEntityState, r: EntityShared<B>) -> Self {
        Self { s, r }
    }
}

#[cfg(test)]
mod q3_entity_shared_tests {
    use super::*;

    #[test]
    fn flags() {
        assert_eq!(NOCLIENT, 1);
        assert_eq!(CLIENTMASK, 2);
        assert_eq!(BOT, 8);
        assert_eq!(BROADCAST, 32);
        assert_eq!(PORTAL, 64);
        assert_eq!(USE_CURRENT_ORIGIN, 128);
        assert_eq!(SINGLECLIENT, 256);
        assert_eq!(NOSERVERINFO, 512);
        assert_eq!(NOTSINGLECLIENT, 2048);
        // Bits are all distinct powers of two.
        let bits = [
            NOCLIENT,
            CLIENTMASK,
            BOT,
            BROADCAST,
            PORTAL,
            USE_CURRENT_ORIGIN,
            SINGLECLIENT,
            NOSERVERINFO,
            NOTSINGLECLIENT,
        ];
        for (index, bit) in bits.iter().enumerate() {
            for other in bits.iter().skip(index + 1) {
                assert_ne!(bit & other, *bit);
            }
        }
    }
}

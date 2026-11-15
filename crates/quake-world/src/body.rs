// SPDX-License-Identifier: GPL-2.0-or-later
//! Shared body table. Port of `src/world/actors/body.ts`.

use std::collections::HashMap;

use quake_contracts::identity::{ActorId, OwnedActor};
use quake_contracts::math::{Bounds, Vec3};

#[derive(Clone, Debug, PartialEq)]
pub struct BodyState {
    pub origin: Vec3,
    pub angles: Vec3,
    pub velocity: Vec3,
    pub bounds: Bounds,
    pub ground: Option<ActorId>,
}

/// `copyBody` in `src/world/actors/body.ts`.

/// `translatedBodyBounds` in `world/actors/body.ts`: an untranslated box
/// policy (BSP rotation padding is supplied by the provider).
pub fn translated_body_bounds(state: &BodyState) -> Bounds {
    Bounds {
        min: quake_contracts::math::vec3(
            state.origin.x + state.bounds.min.x,
            state.origin.y + state.bounds.min.y,
            state.origin.z + state.bounds.min.z,
        ),
        max: quake_contracts::math::vec3(
            state.origin.x + state.bounds.max.x,
            state.origin.y + state.bounds.max.y,
            state.origin.z + state.bounds.max.z,
        ),
    }
}

pub fn copy_body(state: &BodyState) -> BodyState {
    state.clone()
}

/// `copyBounds` in `src/world/actors/body.ts`.
pub fn copy_bounds(bounds: &Bounds) -> Bounds {
    bounds.clone()
}

/// `copyVector` in `src/world/actors/body.ts`.
pub fn copy_vector(vector: &Vec3) -> Vec3 {
    *vector
}

#[derive(Clone, Debug, PartialEq)]
pub enum FollowKind {
    Translation { offset: Vec3 },
    Center,
    BoundsMin { offset: Vec3 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct BodyAttachment {
    pub anchor: ActorId,
    pub follow: FollowKind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LinkedBody {
    pub actor: ActorId,
    pub state: BodyState,
    pub absolute_bounds: Bounds,
    pub link_count: u32,
}

pub struct BodyTable {
    bodies: HashMap<ActorId, BodyState>,
    attachments: HashMap<ActorId, BodyAttachment>,
    linked: HashMap<ActorId, LinkedBody>,
    link_counts: HashMap<ActorId, u32>,
}

impl BodyTable {
    pub fn new() -> Self {
        Self {
            bodies: HashMap::new(),
            attachments: HashMap::new(),
            linked: HashMap::new(),
            link_counts: HashMap::new(),
        }
    }

    pub fn read(&self, actor: &ActorId) -> Option<BodyState> {
        self.bodies.get(actor).cloned()
    }

    pub fn write(&mut self, actor: &OwnedActor, state: BodyState) {
        self.bodies.insert(actor.id().clone(), state);
    }

    pub fn attach(&mut self, actor: &OwnedActor, attachment: BodyAttachment) {
        self.attachments.insert(actor.id().clone(), attachment);
    }

    pub fn detach(&mut self, actor: &OwnedActor) {
        self.attachments.remove(actor.id());
    }

    pub fn attachment(&self, actor: &ActorId) -> Option<BodyAttachment> {
        self.attachments.get(actor).cloned()
    }

    /// Changing a body does not imply a spatial relink; call `link`.
    pub fn link(&mut self, actor: &OwnedActor, origin: Option<Vec3>) {
        let id = actor.id().clone();
        let Some(state) = self.bodies.get(&id).cloned() else {
            return;
        };
        let count = self
            .link_counts
            .entry(id.clone())
            .and_modify(|c| *c += 1)
            .or_insert(1);
        let abs = match origin {
            Some(o) => Bounds {
                min: Vec3 {
                    x: o.x + state.bounds.min.x,
                    y: o.y + state.bounds.min.y,
                    z: o.z + state.bounds.min.z,
                },
                max: Vec3 {
                    x: o.x + state.bounds.max.x,
                    y: o.y + state.bounds.max.y,
                    z: o.z + state.bounds.max.z,
                },
            },
            None => Bounds {
                min: Vec3 {
                    x: state.origin.x + state.bounds.min.x,
                    y: state.origin.y + state.bounds.min.y,
                    z: state.origin.z + state.bounds.min.z,
                },
                max: Vec3 {
                    x: state.origin.x + state.bounds.max.x,
                    y: state.origin.y + state.bounds.max.y,
                    z: state.origin.z + state.bounds.max.z,
                },
            },
        };
        self.linked.insert(
            id.clone(),
            LinkedBody {
                actor: id,
                state,
                absolute_bounds: abs,
                link_count: *count,
            },
        );
    }

    pub fn linked(&self, actor: &ActorId) -> Option<LinkedBody> {
        self.linked.get(actor).cloned()
    }

    pub fn unlink(&mut self, actor: &OwnedActor) {
        self.linked.remove(actor.id());
    }

    pub fn remove(&mut self, actor: &ActorId) {
        self.bodies.remove(actor);
        self.attachments.remove(actor);
        self.linked.remove(actor);
        self.link_counts.remove(actor);
    }
}

impl Default for BodyTable {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::{vec3, Bounds};

    #[test]
    fn link_captures_bounds() {
        let owner = create_identity_owner("test");
        let actor = owner.owned_actor(owner.actor(0, 0), "q1".to_string());
        let mut table = BodyTable::new();
        table.write(
            &actor,
            BodyState {
                origin: vec3(10.0, 0.0, 0.0),
                angles: vec3(0.0, 0.0, 0.0),
                velocity: vec3(0.0, 0.0, 0.0),
                bounds: Bounds {
                    min: vec3(-8.0, -8.0, -24.0),
                    max: vec3(8.0, 8.0, 24.0),
                },
                ground: None,
            },
        );
        table.link(&actor, None);
        let linked = table.linked(actor.id()).unwrap();
        assert_eq!(linked.absolute_bounds.min.x, 2.0);
        assert_eq!(linked.link_count, 1);
    }
}

/// Body projection (`BodyStateBinding` in `world/actors/body.ts`):
/// a QC entity row or a local record viewed as a [`BodyState`].
pub trait BodyStateBinding {
    /// Current state.
    fn read(&self) -> BodyState;
    /// Store the state.
    fn write(&mut self, state: BodyState) -> Result<(), String>;
    /// Copy the linked body's absolute bounds (`onLink` in TS).
    fn linked(&mut self, body: &LinkedBody) -> Result<(), String>;
}

// ---------------------------------------------------------------------------
// Entity shared view. Port of
// `src/content/q3/base/shared/entity-shared.ts` (`ServerEntityFlags`,
// `EntityShared`). The view forwards to a body binding in TS; RS
// keeps the metadata + override state locally.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityCollisionModel {
    Inline { index: i32 },
    Box,
    Capsule,
}

/// `EntityShared` metadata and view state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EntityShared {
    pub sv_flags: i32,
    pub single_client: i32,
    pub model: EntityCollisionModel,
    pub contents: i32,
    pub owner_num: i32,
    previous_link: Option<LinkedBody>,
    current_origin_view: Option<Vec3>,
    abs_min_override: Option<Vec3>,
    abs_max_override: Option<Vec3>,
}

impl Default for EntityCollisionModel {
    fn default() -> Self {
        EntityCollisionModel::Box
    }
}

impl EntityShared {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn linked(&self) -> bool {
        self.previous_link.is_some()
    }

    pub fn capture_link(&mut self, linked: Option<LinkedBody>) {
        if linked.is_some() {
            self.previous_link = linked;
        }
    }

    pub fn link_count(&self, linked: Option<&LinkedBody>) -> u32 {
        linked
            .map(|body| body.link_count)
            .or_else(|| self.previous_link.as_ref().map(|body| body.link_count))
            .unwrap_or(0)
    }

    pub fn with_current_origin<R>(&mut self, origin: Vec3, call: impl FnOnce() -> R) -> R {
        let previous = self.current_origin_view.replace(origin);
        let result = call();
        self.current_origin_view = previous;
        result
    }

    pub fn current_origin(&self, body: &BodyState) -> Vec3 {
        self.current_origin_view.unwrap_or(body.origin)
    }

    pub fn set_current_origin(&mut self, body: &mut BodyState, value: Vec3) {
        body.origin = value;
        if let Some(view) = &mut self.current_origin_view {
            *view = value;
        }
    }

    pub fn capture_private_state(&self) -> (Option<LinkedBody>, Option<Vec3>, Option<Vec3>) {
        assert!(
            self.current_origin_view.is_none(),
            "Cannot save inside a Q3 temporary origin view"
        );
        (
            self.previous_link.clone(),
            self.abs_min_override,
            self.abs_max_override,
        )
    }

    pub fn restore_private_state(
        &mut self,
        state: (Option<LinkedBody>, Option<Vec3>, Option<Vec3>),
    ) {
        assert!(
            self.current_origin_view.is_none(),
            "Cannot restore inside a Q3 temporary origin view"
        );
        self.previous_link = state.0;
        self.abs_min_override = state.1;
        self.abs_max_override = state.2;
    }

    pub fn clear_bounds_overrides(&mut self) {
        self.abs_min_override = None;
        self.abs_max_override = None;
    }

    pub fn set_absmin(&mut self, value: Vec3) {
        self.abs_min_override = Some(value);
    }

    pub fn set_absmax(&mut self, value: Vec3) {
        self.abs_max_override = Some(value);
    }

    pub fn absmin(&self, linked: Option<&LinkedBody>) -> Vec3 {
        self.abs_min_override
            .or_else(|| linked.map(|body| body.absolute_bounds.min))
            .or_else(|| {
                self.previous_link
                    .as_ref()
                    .map(|body| body.absolute_bounds.min)
            })
            .unwrap_or(Vec3::default())
    }

    pub fn absmax(&self, linked: Option<&LinkedBody>) -> Vec3 {
        self.abs_max_override
            .or_else(|| linked.map(|body| body.absolute_bounds.max))
            .or_else(|| {
                self.previous_link
                    .as_ref()
                    .map(|body| body.absolute_bounds.max)
            })
            .unwrap_or(Vec3::default())
    }
}

#[cfg(test)]
mod tests_entity_shared {
    use super::*;

    #[test]
    fn flags_and_overrides() {
        let mut shared = EntityShared::new();
        shared.sv_flags = ServerEntityFlags::Bot as i32;
        assert_eq!(shared.sv_flags, 8);
        shared.set_absmin(Vec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        });
        assert_eq!(shared.absmin(None).x, 1.0);
        shared.clear_bounds_overrides();
        assert_eq!(shared.absmin(None), Vec3::default());
        let (link, bmin, bmax) = shared.capture_private_state();
        assert!(link.is_none() && bmin.is_none() && bmax.is_none());
    }
}

#[cfg(test)]
mod translated_tests {
    use super::*;
    #[test]
    fn translated_bounds() {
        let state = BodyState {
            origin: quake_contracts::math::vec3(10.0, 20.0, 30.0),
            angles: quake_contracts::math::vec3(0.0, 0.0, 0.0),
            velocity: quake_contracts::math::vec3(0.0, 0.0, 0.0),
            bounds: quake_contracts::math::Bounds {
                min: quake_contracts::math::vec3(-5.0, -5.0, -5.0),
                max: quake_contracts::math::vec3(5.0, 5.0, 5.0),
            },
            ground: None,
        };
        let bounds = translated_body_bounds(&state);
        assert_eq!(bounds.min, quake_contracts::math::vec3(5.0, 15.0, 25.0));
        assert_eq!(bounds.max, quake_contracts::math::vec3(15.0, 25.0, 35.0));
    }
}

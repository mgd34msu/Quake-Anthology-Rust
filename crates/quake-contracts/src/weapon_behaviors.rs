// SPDX-License-Identifier: GPL-2.0-or-later
//! Weapon behavior contracts.
//! Port of `src/contracts/weapon-behavior.ts`.
//!
//! Note: `WeaponBehaviorDefinition` deliberately has no `title`
//! field — it travels in the per-artifact wrapper structs
//! (`qvm_weapon_profile` and friends) so the shared definition
//! stays comparable. `role` is `String` here; use
//! [`ProjectileRole`] for the typed spelling.

use crate::gameplay::ItemId;
use crate::identity::{ActorId, OwnedActor, ProviderId};
use crate::math::Vec3;
use crate::mods::ModuleIdentity;
use crate::session::SavedActorId;
use crate::world::BodyState;

/// `ProjectileRole` in `src/contracts/weapon-behavior.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProjectileRole {
    Rocket,
    Grenade,
    Nail,
    Bolt,
    Plasma,
    Energy,
    Grapple,
}

impl ProjectileRole {
    pub fn name(self) -> &'static str {
        match self {
            ProjectileRole::Rocket => "rocket",
            ProjectileRole::Grenade => "grenade",
            ProjectileRole::Nail => "nail",
            ProjectileRole::Bolt => "bolt",
            ProjectileRole::Plasma => "plasma",
            ProjectileRole::Energy => "energy",
            ProjectileRole::Grapple => "grapple",
        }
    }

    pub fn from_name(name: &str) -> Option<ProjectileRole> {
        match name {
            "rocket" => Some(ProjectileRole::Rocket),
            "grenade" => Some(ProjectileRole::Grenade),
            "nail" => Some(ProjectileRole::Nail),
            "bolt" => Some(ProjectileRole::Bolt),
            "plasma" => Some(ProjectileRole::Plasma),
            "energy" => Some(ProjectileRole::Energy),
            "grapple" => Some(ProjectileRole::Grapple),
            _ => None,
        }
    }

    /// Parse the free-form `role` spelling used on
    /// [`WeaponBehaviorDefinition`] into its typed role.
    pub fn parse_role(role: &str) -> Option<ProjectileRole> {
        ProjectileRole::from_name(role)
    }
}

/// A weapon behavior callback entrypoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WeaponBehaviorCallback {
    Quakec {
        module: ModuleIdentity,
        function_index: i64,
    },
    Qvm {
        module: ModuleIdentity,
        instruction_index: i64,
    },
    NativeArtifact {
        module: ModuleIdentity,
        image_offset: i64,
        abi_kind: String,
        abi_call: String,
        abi_image: String,
        abi_pointer_bytes: i64,
    },
}

/// A weapon behavior definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponBehaviorDefinition {
    pub id: String,
    pub role: String,
    pub aspect: String,
    pub module: ModuleIdentity,
    pub activate: Option<WeaponBehaviorCallback>,
    pub fire: WeaponBehaviorCallback,
}

fn same_module(a: &ModuleIdentity, b: &ModuleIdentity) -> bool {
    a.id == b.id
        && a.digest == b.digest
        && a.artifact_path == b.artifact_path
        && a.revision == b.revision
}

fn same_callback_one(a: &WeaponBehaviorCallback, b: &WeaponBehaviorCallback) -> bool {
    if !same_module(a.module(), b.module()) {
        return false;
    }
    match (a, b) {
        (
            WeaponBehaviorCallback::Quakec {
                function_index: fa, ..
            },
            WeaponBehaviorCallback::Quakec {
                function_index: fb, ..
            },
        ) => fa == fb,
        (
            WeaponBehaviorCallback::Qvm {
                instruction_index: ia,
                ..
            },
            WeaponBehaviorCallback::Qvm {
                instruction_index: ib,
                ..
            },
        ) => ia == ib,
        (
            WeaponBehaviorCallback::NativeArtifact {
                image_offset: oa,
                abi_kind: ka,
                abi_call: ca,
                abi_image: ia,
                abi_pointer_bytes: pa,
                ..
            },
            WeaponBehaviorCallback::NativeArtifact {
                image_offset: ob,
                abi_kind: kb,
                abi_call: cb,
                abi_image: ib,
                abi_pointer_bytes: pb,
                ..
            },
        ) => oa == ob && ka == kb && ca == cb && ia == ib && pa == pb,
        _ => false,
    }
}

fn same_callback(a: &Option<WeaponBehaviorCallback>, b: &Option<WeaponBehaviorCallback>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => same_callback_one(a, b),
        _ => false,
    }
}

impl WeaponBehaviorCallback {
    fn module(&self) -> &ModuleIdentity {
        match self {
            WeaponBehaviorCallback::Quakec { module, .. } => module,
            WeaponBehaviorCallback::Qvm { module, .. } => module,
            WeaponBehaviorCallback::NativeArtifact { module, .. } => module,
        }
    }
}

/// `sameWeaponBehavior`.
pub fn same_weapon_behavior(
    left: &WeaponBehaviorDefinition,
    right: &WeaponBehaviorDefinition,
) -> bool {
    left.id == right.id
        && left.role == right.role
        && left.aspect == right.aspect
        && same_module(&left.module, &right.module)
        && same_callback_one(&left.fire, &right.fire)
        && same_callback(&left.activate, &right.activate)
}

/// Author-declared private QVM layout, valid only for the exact artifact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmWeaponBehaviorLayout {
    pub entity_stride: i64,
    pub level_time: i64,
    pub allocate: i64,
    pub free: i64,
    pub fields_inuse: i64,
    pub fields_nextthink: i64,
    pub fields_think: i64,
    pub fields_health: i64,
    pub fire_abi: String,
}

/// `sameQvmWeaponLayout`.
pub fn same_qvm_weapon_layout(
    left: &QvmWeaponBehaviorLayout,
    right: &QvmWeaponBehaviorLayout,
) -> bool {
    left.entity_stride == right.entity_stride
        && left.level_time == right.level_time
        && left.allocate == right.allocate
        && left.free == right.free
        && left.fields_inuse == right.fields_inuse
        && left.fields_nextthink == right.fields_nextthink
        && left.fields_think == right.fields_think
        && left.fields_health == right.fields_health
        && left.fire_abi == right.fire_abi
}

/// `WeaponBehaviorLaunch` in `src/contracts/weapon-behavior.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponBehaviorLaunch {
    pub projectile: OwnedActor,
    pub shooter: ActorId,
    pub weapon: ItemId,
    pub role: ProjectileRole,
    pub time_seconds: f64,
    pub body: BodyState,
}

/// `WeaponTrajectoryUpdate` in `src/contracts/weapon-behavior.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponTrajectoryUpdate {
    pub origin: Vec3,
    pub velocity: Vec3,
    pub angles: Vec3,
}

/// `WeaponBehaviorInstance` in `src/contracts/weapon-behavior.ts`
/// ("The source keeps its private fields and nextthink; the selected
/// launcher keeps presentation and impact."). Implemented by the
/// attached launcher host.
pub trait WeaponBehaviorInstance {
    fn initial(&self) -> WeaponTrajectoryUpdate;
    fn definition(&self) -> &WeaponBehaviorDefinition;
    fn step(&mut self, body: &BodyState, time_seconds: f64) -> Option<WeaponTrajectoryUpdate>;
    fn close(&mut self);
}

/// `WeaponBehaviorSource` in `src/contracts/weapon-behavior.ts`.
pub trait WeaponBehaviorSource {
    fn definition(&self) -> &WeaponBehaviorDefinition;
    fn attach(&mut self, launch: WeaponBehaviorLaunch) -> Option<Box<dyn WeaponBehaviorInstance>>;
    fn resume(&mut self, projectile: &ActorId) -> Box<dyn WeaponBehaviorInstance>;
}

/// `WeaponBehaviorCompatibility` in `src/contracts/weapon-behavior.ts`.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum WeaponBehaviorCompatibility {
    Supported {
        definition: WeaponBehaviorDefinition,
    },
    Unsupported {
        reason: String,
    },
}

/// `WeaponBehaviorAttachmentCheckpoint` in
/// `src/contracts/weapon-behavior.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponBehaviorAttachmentCheckpoint {
    pub version: i64,
    pub attachments: Vec<WeaponBehaviorAttachment>,
}

/// One attachment row of [`WeaponBehaviorAttachmentCheckpoint`].
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponBehaviorAttachment {
    pub projectile: SavedActorId,
    pub owner: ProviderId,
    pub definition: WeaponBehaviorDefinition,
}

/// `WeaponBehaviorProjectilePort` in `src/contracts/weapon-behavior.ts`
/// (host-facing trajectory port).
pub trait WeaponBehaviorProjectilePort {
    fn controls_trajectory(&self, projectile: &ActorId) -> bool;
    fn launch(&mut self, input: WeaponBehaviorLaunch) -> Option<WeaponTrajectoryUpdate>;
    fn step(
        &mut self,
        projectile: &OwnedActor,
        body: &BodyState,
        time_seconds: f64,
    ) -> Option<WeaponTrajectoryUpdate>;
}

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
    a.id == b.id && a.digest == b.digest && a.artifact_path == b.artifact_path && a.revision == b.revision
}

fn same_callback_one(a: &WeaponBehaviorCallback, b: &WeaponBehaviorCallback) -> bool {
    if !same_module(a.module(), b.module()) {
        return false;
    }
    match (a, b) {
        (WeaponBehaviorCallback::Quakec { function_index: fa, .. }, WeaponBehaviorCallback::Quakec { function_index: fb, .. }) => fa == fb,
        (WeaponBehaviorCallback::Qvm { instruction_index: ia, .. }, WeaponBehaviorCallback::Qvm { instruction_index: ib, .. }) => ia == ib,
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
pub fn same_weapon_behavior(left: &WeaponBehaviorDefinition, right: &WeaponBehaviorDefinition) -> bool {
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
pub fn same_qvm_weapon_layout(left: &QvmWeaponBehaviorLayout, right: &QvmWeaponBehaviorLayout) -> bool {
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
pub enum WeaponBehaviorCompatibility {
    Supported { definition: WeaponBehaviorDefinition },
    Unsupported { reason: String },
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

#[cfg(test)]
mod tests {
    use super::*;

    fn module(id: &str) -> ModuleIdentity {
        ModuleIdentity {
            id: id.to_string(),
            artifact_path: "game.qvm".to_string(),
            digest: "sha256:x".to_string(),
            revision: "1".to_string(),
        }
    }

    fn definition() -> WeaponBehaviorDefinition {
        WeaponBehaviorDefinition {
            id: "id:rocket".to_string(),
            role: "rocket".to_string(),
            aspect: "trajectory".to_string(),
            module: module("game"),
            activate: None,
            fire: WeaponBehaviorCallback::Qvm {
                module: module("game"),
                instruction_index: 42,
            },
        }
    }

    #[test]
    fn identical_definitions_match() {
        assert!(same_weapon_behavior(&definition(), &definition()));
    }

    #[test]
    fn differing_callbacks_break_match() {
        let base = definition();
        let mut other = definition();
        other.fire = WeaponBehaviorCallback::Qvm {
            module: module("game"),
            instruction_index: 43,
        };
        assert!(!same_weapon_behavior(&base, &other));
        let mut other = definition();
        other.activate = Some(WeaponBehaviorCallback::Quakec {
            module: module("game"),
            function_index: 1,
        });
        assert!(!same_weapon_behavior(&base, &other));
    }

    #[test]
    fn native_abi_participates() {
        let native = |pointer_bytes: i64| WeaponBehaviorCallback::NativeArtifact {
            module: module("game"),
            image_offset: 16,
            abi_kind: "linux-x86-64".to_string(),
            abi_call: "system-v-x86-64".to_string(),
            abi_image: "elf64".to_string(),
            abi_pointer_bytes: pointer_bytes,
        };
        let mut left = definition();
        left.fire = native(8);
        let mut right = definition();
        right.fire = native(4);
        assert!(!same_weapon_behavior(&left, &right));
    }

    #[test]
    fn layouts_match() {
        let layout = QvmWeaponBehaviorLayout {
            entity_stride: 12,
            level_time: 4,
            allocate: 100,
            free: 104,
            fields_inuse: 0,
            fields_nextthink: 4,
            fields_think: 8,
            fields_health: 12,
            fire_abi: "entity-pointer-start-direction".to_string(),
        };
        assert!(same_qvm_weapon_layout(&layout, &layout.clone()));
        let mut other = layout.clone();
        other.allocate = 108;
        assert!(!same_qvm_weapon_layout(&layout, &other));
    }

    #[test]
    fn projectile_role_roundtrip() {
        for name in ["rocket", "grenade", "nail", "bolt", "plasma", "energy", "grapple"] {
            assert_eq!(ProjectileRole::from_name(name).unwrap().name(), name);
        }
        assert_eq!(ProjectileRole::from_name("bad"), None);
        assert_eq!(ProjectileRole::parse_role("rocket"), Some(ProjectileRole::Rocket));
    }

    #[test]
    fn compatibility_and_checkpoint_shapes() {
        let supported = WeaponBehaviorCompatibility::Supported { definition: definition() };
        assert!(matches!(supported, WeaponBehaviorCompatibility::Supported { .. }));
        let unsupported = WeaponBehaviorCompatibility::Unsupported { reason: "no qvm".to_string() };
        assert!(matches!(unsupported, WeaponBehaviorCompatibility::Unsupported { reason } if reason == "no qvm"));
        let checkpoint = WeaponBehaviorAttachmentCheckpoint { version: 1, attachments: vec![] };
        assert_eq!(checkpoint.version, 1);
    }
}

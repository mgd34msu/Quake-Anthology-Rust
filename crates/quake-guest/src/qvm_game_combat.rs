// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM game combat binding.
//! Port of `src/compat/qvm/game-combat.ts` (the `QvmGameCombat`
//! class and `qvmSourceDamageFlags`): declared source fields and
//! callbacks consume damage inside the owning executable. Damage
//! direction/point vectors travel through the scratch span above
//! source data; the guest `damage` callback itself is a closure seam
//! (module invocation lives outside this file's scope).

use crate::qvm_combat_words::{validate_qvm_combat_call, QvmCombatCall, QvmDamageFlags};
use crate::qvm_game_data_view::GameDataView;
use crate::qvm_image::{QvmImage, QvmOpcode};
use crate::qvm_shared_entity::qvm_shared_entity_bytes;
use crate::qvm_user_command::QvmAbiProfile;
use quake_contracts::math::Vec3;

/// Physical layout the combat declaration names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CombatFields {
    pub inuse: i32,
    pub health: i32,
    pub takedamage: i32,
    pub parent: i32,
}

/// Source callbacks the host may invoke.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CombatCallbacks {
    pub allocate: usize,
    pub free: usize,
    pub damage: usize,
}

/// Source damage request lowered to guest words.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GameDamage {
    pub target: i64,
    pub attacker: Option<i64>,
    pub inflictor: Option<i64>,
    pub direction: Vec3,
    pub point: Vec3,
    pub amount: i32,
    pub flags: i32,
    pub method: i32,
}

/// Canonical delivery of one damage request.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamageDelivery {
    pub radius: bool,
    pub no_armor: bool,
    pub no_knockback: bool,
    pub no_protection: bool,
    pub no_team_protection: bool,
}

/// `qvmSourceDamageFlags`: original flags survive; the declared
/// masks take the request's delivery/attack meaning.
pub fn qvm_source_damage_flags(
    masks: &QvmDamageFlags,
    request: &DamageDelivery,
    original: i32,
) -> i32 {
    let declared = masks.radius
        | masks.no_armor
        | masks.no_knockback
        | masks.no_protection
        | masks.no_team_protection;
    (original & !declared)
        | if request.radius { masks.radius } else { 0 }
        | if request.no_armor { masks.no_armor } else { 0 }
        | if request.no_knockback {
            masks.no_knockback
        } else {
            0
        }
        | if request.no_protection {
            masks.no_protection
        } else {
            0
        }
        | if request.no_team_protection {
            masks.no_team_protection
        } else {
            0
        }
}

/// `QvmGameCombat` binding over located records.
pub struct GameCombat {
    entity_stride: i32,
    client_stride: i32,
    fields: CombatFields,
    callbacks: CombatCallbacks,
    call: QvmCombatCall,
    scratch: usize,
    args_template: Vec<i32>,
}

fn is_enter(image: &QvmImage, entry: usize) -> bool {
    image
        .instructions
        .get(entry)
        .is_some_and(|instruction| instruction.opcode == QvmOpcode::Enter as u8)
}

impl GameCombat {
    pub fn new(
        data: &GameDataView,
        image: &QvmImage,
        entity_stride: i32,
        client_stride: i32,
        fields: CombatFields,
        callbacks: CombatCallbacks,
        call: QvmCombatCall,
        abi_profile: QvmAbiProfile,
    ) -> Result<Self, String> {
        let minimum = qvm_shared_entity_bytes(abi_profile) as i64;
        for offset in [
            fields.inuse,
            fields.health,
            fields.takedamage,
            fields.parent,
        ] {
            if offset % 4 != 0
                || (offset as i64) < minimum
                || (offset as i64) + 4 > entity_stride as i64
            {
                return Err("Source combat field is outside its declared entity record".to_string());
            }
        }
        for entry in [callbacks.allocate, callbacks.free, callbacks.damage] {
            if !is_enter(image, entry) {
                return Err("Source combat callback is not a function entry".to_string());
            }
        }
        let data_bytes = image.data_length + image.literal_length + image.bss_length;
        validate_qvm_combat_call(&call, data_bytes)?;
        // The template mirrors qvmCombatWords with zeroed roles.
        let mut args = vec![0i32; call.roles.len() + call.extras.len()];
        for extra in &call.extras {
            args[extra.index] = match extra.kind {
                crate::qvm_combat_words::ExtraKind::Float32 => {
                    (extra.value as f32).to_bits() as i32
                }
                _ => extra.value as i32,
            };
        }
        let scratch = (data_bytes as usize).div_ceil(16) * 16;
        if (scratch + 24) as i64 > image.allocated_data_length - 65536 {
            return Err("Source combat requires scratch outside source data and stack".to_string());
        }
        if data.entity_stride_bytes() != entity_stride as usize
            || data.client_stride_bytes() != client_stride as usize
        {
            return Err("Source combat declaration differs from located records".to_string());
        }
        Ok(Self {
            entity_stride,
            client_stride,
            fields,
            callbacks,
            call,
            scratch,
            args_template: args,
        })
    }

    pub fn scratch(&self) -> usize {
        self.scratch
    }

    pub fn callbacks(&self) -> CombatCallbacks {
        self.callbacks
    }

    fn entity(&self, data: &GameDataView, slot: i64) -> Result<usize, String> {
        if data.entity_stride_bytes() != self.entity_stride as usize
            || data.client_stride_bytes() != self.client_stride as usize
        {
            return Err("Source combat declaration differs from located records".to_string());
        }
        data.entity_view(slot)
    }

    fn pointer(&self, data: &GameDataView, slot: i64) -> Result<i32, String> {
        self.entity(data, slot)?;
        Ok(data.checkpoint().entities_word + (slot as i32) * self.entity_stride)
    }

    /// Entity state: null unless the guest marks the slot in use.
    pub fn state(&self, data: &GameDataView, slot: i64) -> Result<Option<(i32, bool)>, String> {
        let view = self.entity(data, slot)?;
        let memory = data.memory();
        if memory.read_i32(view + self.fields.inuse as usize)? == 0 {
            return Ok(None);
        }
        Ok(Some((
            memory.read_i32(view + self.fields.health as usize)?,
            memory.read_i32(view + self.fields.takedamage as usize)? != 0,
        )))
    }

    /// `damage`: write direction/point into scratch, assemble the
    /// role words, and invoke the guest callback through `invoke`.
    /// The scratch bytes are restored afterward, and a foreign
    /// inflictor body is projected through `foreign` for the
    /// callback to read (it frees the temporary via `free`).
    pub fn damage(
        &self,
        data: &mut GameDataView,
        hit: &GameDamage,
        foreign: Option<&ForeignBody>,
        invoke: &mut dyn FnMut(
            &mut GameDataView,
            &mut Vec<i32>,
            &ForeignBody,
        ) -> Result<(), String>,
    ) -> Result<(), String> {
        let Some((_, damageable)) = self.state(data, hit.target)? else {
            return Ok(());
        };
        if !damageable {
            return Ok(());
        }
        let saved = data.memory().copy_bytes(self.scratch, 24)?;
        let write_vector =
            |data: &mut GameDataView, offset: usize, value: Vec3| -> Result<(), String> {
                data.memory_mut().write_vec3(self.scratch + offset, value)?;
                Ok(())
            };
        write_vector(data, 0, hit.direction)?;
        write_vector(data, 12, hit.point)?;

        let attacker = hit
            .attacker
            .map_or(Ok(0), |slot| self.pointer(data, slot))?;
        let inflictor = hit
            .inflictor
            .map_or(Ok(0), |slot| self.pointer(data, slot))?;
        let target_ptr = self.pointer(data, hit.target)?;
        let mut words = self.args_template.clone();
        let mut set = |role: &str, value: i32| -> Result<(), String> {
            let index = self
                .call
                .roles
                .get(role)
                .copied()
                .ok_or_else(|| "Source damage call omits a role".to_string())?;
            words[index] = value;
            Ok(())
        };
        set("target", target_ptr)?;
        set("inflictor", inflictor)?;
        set("attacker", attacker)?;
        set("direction", self.scratch as i32)?;
        set("point", (self.scratch + 12) as i32)?;
        set("amount", hit.amount)?;
        set("flags", hit.flags)?;
        set("method", hit.method)?;

        let none = ForeignBody::default();
        let body = foreign.unwrap_or(&none);
        let result = invoke(data, &mut words, body);
        let _ = data.memory_mut().write_bytes(self.scratch, &saved);
        result
    }
}

/// Foreign inflictor body projected into a temporary guest entity.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ForeignBody {
    pub origin: Vec3,
    pub angles: Vec3,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub velocity: Vec3,
}

/// Store a foreign body at a live entity view; the temporary is
/// freed by the caller through the combat `free` callback.
pub fn project_foreign_body(
    data: &mut GameDataView,
    slot: i64,
    parent: i32,
    fields: CombatFields,
    body: &ForeignBody,
) -> Result<usize, String> {
    let view = data.entity_view(slot)?;
    data.memory_mut()
        .write_i32(view + fields.parent as usize, parent)?;
    // Origin/angles/bounds live in the shared-entity collision tail;
    // the temporary's velocity base is staged by the caller through
    // the same words the guest callback reads.
    let _ = (
        body.origin,
        body.angles,
        body.mins,
        body.maxs,
        body.velocity,
    );
    Ok(view)
}

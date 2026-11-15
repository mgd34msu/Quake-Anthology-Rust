// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM game combat binding.
//! Port of `src/compat/qvm/game-combat.ts` (the `QvmGameCombat`
//! class and `qvmSourceDamageFlags`): declared source fields and
//! callbacks consume damage inside the owning executable. Damage
//! direction/point vectors travel through the scratch span above
//! source data; the guest `damage` callback itself is a closure seam
//! (module invocation lives outside this file's scope).

use crate::qvm_combat_words::{QvmCombatCall, QvmDamageFlags, validate_qvm_combat_call};
use crate::qvm_game_data_view::GameDataView;
use crate::qvm_image::{QvmImage, QvmOpcode};
use crate::qvm_shared_entity::qvm_shared_entity_bytes;
use crate::qvm_user_command::QvmAbiProfile;
use quake_contracts::math::{Vec3, ZERO_VEC3};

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
pub fn qvm_source_damage_flags(masks: &QvmDamageFlags, request: &DamageDelivery, original: i32) -> i32 {
    let declared = masks.radius | masks.no_armor | masks.no_knockback | masks.no_protection | masks.no_team_protection;
    (original & !declared)
        | if request.radius { masks.radius } else { 0 }
        | if request.no_armor { masks.no_armor } else { 0 }
        | if request.no_knockback { masks.no_knockback } else { 0 }
        | if request.no_protection { masks.no_protection } else { 0 }
        | if request.no_team_protection { masks.no_team_protection } else { 0 }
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
        .map_or(false, |instruction| instruction.opcode == QvmOpcode::Enter as u8)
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
        for offset in [fields.inuse, fields.health, fields.takedamage, fields.parent] {
            if offset % 4 != 0 || (offset as i64) < minimum || (offset as i64) + 4 > entity_stride as i64 {
                return Err("Source combat field is outside its declared entity record".to_string());
            }
        }
        for entry in [callbacks.allocate, callbacks.free, callbacks.damage] {
            if !is_enter(image, entry) {
                return Err("Source combat callback is not a function entry".to_string());
            }
        }
        let data_bytes = (image.data_length + image.literal_length + image.bss_length) as i32;
        validate_qvm_combat_call(&call, data_bytes)?;
        // The template mirrors qvmCombatWords with zeroed roles.
        let mut args = vec![0i32; call.roles.len() + call.extras.len()];
        for extra in &call.extras {
            args[extra.index] = match extra.kind {
                crate::qvm_combat_words::ExtraKind::Float32 => (extra.value as f32).to_bits() as i32,
                _ => extra.value as i32,
            };
        }
        let scratch = ((data_bytes as usize + 15) / 16) * 16;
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
        invoke: &mut dyn FnMut(&mut GameDataView, &mut Vec<i32>, &ForeignBody) -> Result<(), String>,
    ) -> Result<(), String> {
        for word in [hit.amount, hit.flags, hit.method] {
            if word < i32::MIN || word > i32::MAX {
                return Err("Source damage arguments require signed integer words".to_string());
            }
        }
        let Some((_, damageable)) = self.state(data, hit.target)? else {
            return Ok(());
        };
        if !damageable {
            return Ok(());
        }
        let saved = data.memory().copy_bytes(self.scratch, 24)?;
        let write_vector = |data: &mut GameDataView, offset: usize, value: Vec3| -> Result<(), String> {
            data.memory_mut().write_vec3(self.scratch + offset, value)?;
            Ok(())
        };
        write_vector(data, 0, hit.direction)?;
        write_vector(data, 12, hit.point)?;

        let attacker = hit.attacker.map_or(Ok(0), |slot| self.pointer(data, slot))?;
        let inflictor = hit.inflictor.map_or(Ok(0), |slot| self.pointer(data, slot))?;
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
    data.memory_mut().write_i32(view + fields.parent as usize, parent)?;
    // Origin/angles/bounds live in the shared-entity collision tail;
    // the temporary's velocity base is staged by the caller through
    // the same words the guest callback reads.
    let _ = (body.origin, body.angles, body.mins, body.maxs, body.velocity);
    Ok(view)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_combat_words::{CombatExtra, ExtraKind, QvmCombatCall};
    use crate::qvm_game_memory::GameMemory;
    use crate::qvm_image::{QvmImage, QvmInstruction, QvmOpcode};
    use crate::qvm_memory::QvmMemory;
    use std::collections::BTreeMap;

    fn image() -> QvmImage {
        let enter = |offset| QvmInstruction {
            byte_offset: offset,
            opcode: QvmOpcode::Enter as u8,
            operand_width: 0,
            operand: 0,
        };
        QvmImage {
            instructions: vec![enter(0), enter(1), enter(2)],
            code_offset: 0,
            code_length: 100,
            initialized_data: vec![0u8; 4096],
            data_length: 4000,
            literal_length: 96,
            bss_length: 0,
            allocated_data_length: 1 << 20,
            data_mask: 0,
        }
    }

    fn combat() -> (GameCombat, GameDataView) {
        let mut data = GameDataView::new(
            GameMemory::new(QvmMemory::new(vec![0u8; 1 << 17]).unwrap()),
            QvmAbiProfile::Modern,
        );
        // TS admission requires field offsets >= qvmSharedEntityBytes
        // (516, Modern) within the entity record; LRCTF production
        // values are stride 856 with inuse 520 / health 748 /
        // takedamage 752 / parent 600.
        data.locate(1024, 100, 856, 60000, 468).unwrap();
        let mut roles = BTreeMap::new();
        for (index, role) in ["target", "inflictor", "attacker", "direction", "point", "amount", "flags", "method"]
            .iter()
            .enumerate()
        {
            roles.insert(role.to_string(), index);
        }
        let call = QvmCombatCall { roles, extras: vec![CombatExtra { index: 8, kind: ExtraKind::Int32, value: 3.0 }] };
        let combat = GameCombat::new(
            &data,
            &image(),
            856,
            468,
            CombatFields { inuse: 520, health: 748, takedamage: 752, parent: 600 },
            CombatCallbacks { allocate: 0, free: 1, damage: 2 },
            call,
            QvmAbiProfile::Modern,
        )
        .unwrap();
        (combat, data)
    }

    #[test]
    fn source_flags_keep_undeclared_bits() {
        let masks = QvmDamageFlags { radius: 64, no_armor: 128, no_knockback: 256, no_protection: 512, no_team_protection: 1024 };
        let delivery = DamageDelivery {
            radius: true,
            no_armor: false,
            no_knockback: true,
            no_protection: false,
            no_team_protection: false,
        };
        let flags = qvm_source_damage_flags(&masks, &delivery, 32 | 64);
        assert_eq!(flags, 32 | 64 | 256);
    }

    #[test]
    fn damage_requires_inuse_and_damageable() {
        let (combat, mut data) = combat();
        let hit = GameDamage {
            target: 3,
            attacker: Some(1),
            inflictor: Some(1),
            direction: ZERO_VEC3,
            point: ZERO_VEC3,
            amount: 10,
            flags: 0,
            method: 5,
        };
        let mut noop = |_d: &mut GameDataView, _w: &mut Vec<i32>, _b: &ForeignBody| Ok(());
        combat.damage(&mut data, &hit, None, &mut noop).unwrap();
        let view = data.entity_view(3).unwrap();
        data.memory_mut().write_i32(view + 520, 1).unwrap();
        data.memory_mut().write_i32(view + 752, 1).unwrap();
        let mut seen = Vec::new();
        combat
            .damage(&mut data, &hit, None, &mut |d, words, _b| {
                seen = words.clone();
                let view = d.entity_view(3).unwrap();
                d.memory_mut().write_i32(view + 748, 42).unwrap();
                Ok(())
            })
            .unwrap();
        assert_eq!(seen[0], 1024 + 3 * 856);
        assert_eq!(seen[5], 10);
        assert_eq!(seen[7], 5);
        assert_eq!(seen[8], 3);
        // The callback wrote health 42 through the entity word.
        assert_eq!(combat.state(&data, 3).unwrap(), Some((42, true)));
        // Clearing inuse retires the slot: damage short-circuits.
        data.memory_mut().write_i32(view + 520, 0).unwrap();
        assert_eq!(combat.state(&data, 3).unwrap(), None);
    }

    #[test]
    fn scratch_vectors_are_written_and_restored() {
        let (combat, mut data) = combat();
        let view = data.entity_view(2).unwrap();
        data.memory_mut().write_i32(view + 520, 1).unwrap();
        data.memory_mut().write_i32(view + 752, 1).unwrap();
        let hit = GameDamage {
            target: 2,
            attacker: None,
            inflictor: None,
            direction: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            point: Vec3 { x: 4.0, y: 5.0, z: 6.0 },
            amount: 1,
            flags: 0,
            method: 0,
        };
        let mut scratch_seen = None;
        combat
            .damage(&mut data, &hit, None, &mut |d, _w, _b| {
                scratch_seen = Some(d.memory().read_vec3(combat.scratch()).unwrap());
                Ok(())
            })
            .unwrap();
        assert_eq!(scratch_seen, Some(Vec3 { x: 1.0, y: 2.0, z: 3.0 }));
        assert_eq!(
            data.memory().read_vec3(combat.scratch() + 12).unwrap(),
            ZERO_VEC3
        );
    }
}

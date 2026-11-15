// SPDX-License-Identifier: GPL-2.0-or-later
//! Weapon slot checkpoints.
//! Port of `src/app/bootstrap/simulation/weapon-slot-checkpoint.ts`
//! (`readWeaponSlotState`, `readWeaponSlots`,
//! `readGrappleWeaponState`).

use crate::q1_foundation::read_saved_actor;
use crate::save_image::SavedActorId;
use crate::save_value::{namespaced, SaveFormatError, SaveReader};

/// `WeaponReference`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeaponReference {
    pub provider: String,
    pub item: String,
}

fn read_weapon_reference(reader: &SaveReader<'_>) -> Result<WeaponReference, SaveFormatError> {
    Ok(WeaponReference {
        provider: namespaced(&reader.field("provider")?)?,
        item: namespaced(&reader.field("item")?)?,
    })
}

/// `WeaponSlotRestoreState`
#[derive(Clone, Debug, PartialEq)]
pub enum WeaponSlotState {
    Active { provider: String },
    Switching { from: String, next: WeaponReference },
    Activating { from: String, next: WeaponReference, request: i64 },
    Primary,
    Equipment,
    HolsteringPrimary { next: WeaponReference },
    HolsteringEquipment { next: WeaponReference },
}

/// `readWeaponSlotState`
pub fn read_weapon_slot_state(reader: &SaveReader<'_>) -> Result<WeaponSlotState, SaveFormatError> {
    let kind = reader.field("kind")?.choice(&[
        "active",
        "switching",
        "activating",
        "primary",
        "equipment",
        "holstering-primary",
        "holstering-equipment",
    ])?;
    match kind.as_str() {
        "active" => Ok(WeaponSlotState::Active {
            provider: namespaced(&reader.field("provider")?)?,
        }),
        "switching" => Ok(WeaponSlotState::Switching {
            from: namespaced(&reader.field("from")?)?,
            next: read_weapon_reference(&reader.field("next")?)?,
        }),
        "activating" => Ok(WeaponSlotState::Activating {
            from: namespaced(&reader.field("from")?)?,
            next: read_weapon_reference(&reader.field("next")?)?,
            request: reader.field("request")?.integer(1)?,
        }),
        "primary" => Ok(WeaponSlotState::Primary),
        "equipment" => Ok(WeaponSlotState::Equipment),
        "holstering-primary" => Ok(WeaponSlotState::HolsteringPrimary {
            next: read_weapon_reference(&reader.field("next")?)?,
        }),
        _ => Ok(WeaponSlotState::HolsteringEquipment {
            next: read_weapon_reference(&reader.field("next")?)?,
        }),
    }
}

/// One weapon-slot checkpoint row.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponSlotCheckpoint {
    pub actor: SavedActorId,
    pub state: WeaponSlotState,
}

/// `readWeaponSlots`
pub fn read_weapon_slots(reader: &SaveReader<'_>) -> Result<Vec<WeaponSlotCheckpoint>, SaveFormatError> {
    reader.list(|entry| {
        Ok(WeaponSlotCheckpoint {
            actor: read_saved_actor(&entry.field("actor")?)?,
            state: read_weapon_slot_state(&entry.field("state")?)?,
        })
    })
}

/// `GrappleWeaponState`
#[derive(Clone, Debug, PartialEq)]
pub struct GrappleWeaponState {
    pub handoff: String,
    pub phase: String,
    pub frame: i64,
    pub latched_attack: bool,
    pub source_firing: bool,
    pub think_time: f64,
    pub fire_finished: f64,
    pub fire_buffered: bool,
    pub last_firing_time: f64,
}

/// `readGrappleWeaponState`
pub fn read_grapple_weapon_state(reader: &SaveReader<'_>) -> Result<GrappleWeaponState, SaveFormatError> {
    let state = reader.field("animation")?;
    Ok(GrappleWeaponState {
        handoff: reader.field("handoff")?.choice(&["active", "holstering", "holstered"])?,
        phase: state.field("phase")?.choice(&["activating", "ready", "firing", "dropping"])?,
        frame: state.field("frame")?.integer(0)?,
        latched_attack: state.field("latchedAttack")?.boolean()?,
        source_firing: state.field("sourceFiring")?.boolean()?,
        think_time: state.field("thinkTime")?.finite()?,
        fire_finished: state.field("fireFinished")?.finite()?,
        fire_buffered: state.field("fireBuffered")?.boolean()?,
        last_firing_time: state.field("lastFiringTime")?.finite()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_all_slot_kinds() {
        let value = json!({
            "kind": "switching", "from": "mod:shotgun",
            "next": {"provider": "mod:progs", "item": "mod:rocket"}
        });
        let state = read_weapon_slot_state(&SaveReader::with_path(&value, "slot")).unwrap();
        assert!(matches!(state, WeaponSlotState::Switching { .. }));
        let value = json!({"kind": "primary"});
        assert_eq!(
            read_weapon_slot_state(&SaveReader::with_path(&value, "slot")).unwrap(),
            WeaponSlotState::Primary
        );
        let value = json!({
            "kind": "activating", "from": "mod:shotgun",
            "next": {"provider": "mod:progs", "item": "mod:rocket"}, "request": 1
        });
        assert!(matches!(
            read_weapon_slot_state(&SaveReader::with_path(&value, "slot")).unwrap(),
            WeaponSlotState::Activating { request: 1, .. }
        ));
    }

    #[test]
    fn reads_grapple_state() {
        let value = json!({
            "handoff": "active",
            "animation": {
                "phase": "ready", "frame": 3, "latchedAttack": true, "sourceFiring": false,
                "thinkTime": 1.5, "fireFinished": 2.5, "fireBuffered": false, "lastFiringTime": 0.5
            }
        });
        let state = read_grapple_weapon_state(&SaveReader::with_path(&value, "grapple")).unwrap();
        assert_eq!(state.phase, "ready");
        assert_eq!(state.frame, 3);
        assert_eq!(state.think_time, 1.5);
    }

    #[test]
    fn reads_slot_rows() {
        let value = json!([
            {"actor": {"slot": 1, "generation": 0}, "state": {"kind": "active", "provider": "mod:progs"}}
        ]);
        let slots = read_weapon_slots(&SaveReader::with_path(&value, "slots")).unwrap();
        assert_eq!(slots.len(), 1);
        assert_eq!(slots[0].actor, SavedActorId { slot: 1, generation: 0 });
    }
}

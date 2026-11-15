// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 selected arsenal checkpoint reader.
//! Port of `readQ3SelectedArsenalCheckpoint` from
//! `src/app/bootstrap/simulation/arsenal/q3.ts`.

use quake_content::q3_arsenal::{ExternalSlot, Q3ArsenalRuntimeState};
use quake_contracts::movement::{ArsenalState, WeaponState};
use serde_json::json;

use crate::armor::read_inventory_entry;
use crate::save_value::{namespaced, SaveFormatError, SaveReader};

/// `Q3SelectedArsenalCheckpoint`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SelectedArsenalCheckpoint {
    pub supply_profile: Option<String>,
    pub arsenal: ArsenalState,
    pub runtime: Q3ArsenalRuntimeState,
    pub torso_animation: i32,
    pub last_fire_milliseconds: Option<f64>,
    pub pending_use: Option<String>,
}

fn read_external_slot(reader: &SaveReader<'_>) -> Result<ExternalSlot, SaveFormatError> {
    if reader.raw().is_none() {
        return Ok(ExternalSlot::Active);
    }
    match reader.choice(&["active", "holster-requested", "dropping", "holstered", "resume-requested"])?.as_str() {
        "holster-requested" => Ok(ExternalSlot::HolsterRequested),
        "holstered" => Ok(ExternalSlot::Holstered),
        "resume-requested" => Ok(ExternalSlot::ResumeRequested),
        _ => Ok(ExternalSlot::Active),
    }
}

/// `readQ3SelectedArsenalCheckpoint`.
pub fn read_q3_selected_arsenal_checkpoint(reader: &SaveReader<'_>) -> Result<Q3SelectedArsenalCheckpoint, SaveFormatError> {
    let arsenal = reader.field("arsenal")?;
    let state_reader = arsenal.field("state")?;
    state_reader.field("kind")?.literal_string("q3")?;
    let arsenal_state = ArsenalState {
        provider: namespaced(&arsenal.field("provider")?)?,
        active_weapon: arsenal.field("activeWeapon")?.nullable(|item| namespaced(&item))?,
        ammo: arsenal
            .field("ammo")?
            .list(|item| read_inventory_entry(&item))?
            .into_iter()
            .map(|entry| quake_contracts::gameplay::InventoryEntry {
                item: entry.item,
                count: entry.count as i32,
                capacity: entry.capacity as i32,
                count_policy: entry.count_policy.map(|policy| match policy {
                    crate::armor::InventoryCountPolicy::Stack => quake_contracts::gameplay::InventoryCountPolicy::Stack,
                    crate::armor::InventoryCountPolicy::SourceCounter { arithmetic } => {
                        quake_contracts::gameplay::InventoryCountPolicy::SourceCounter {
                            arithmetic: match arithmetic.as_str() {
                                "binary64" => quake_contracts::gameplay::SourceArithmetic::Binary64,
                                "int32" => quake_contracts::gameplay::SourceArithmetic::Int32,
                                _ => quake_contracts::gameplay::SourceArithmetic::Binary32,
                            },
                        }
                    }
                }),
            })
            .collect(),
        state: WeaponState::Q3 {
            source_weapon: state_reader.field("sourceWeapon")?.integer(0)? as i32,
            state: state_reader.field("state")?.integer(0)? as i32,
            time_milliseconds: state_reader.field("timeMilliseconds")?.number()? as i32,
        },
    };

    let runtime = reader.field("runtime")?;
    let product = runtime.field("product")?.choice(&["baseq3", "missionpack"])?;
    let runtime_state = Q3ArsenalRuntimeState {
        missionpack: product == "missionpack",
        max_health: runtime.field("maxHealth")?.number()? as i32,
        spectator: runtime.field("spectator")?.boolean()?,
        persistent_powerup_tag: runtime.field("persistentPowerupTag")?.integer(0)? as i32,
        holdable_item: runtime.field("holdableItem")?.integer(0)? as i32,
        holdable_tag: runtime.field("holdableTag")?.integer(0)? as i32,
        respawned: runtime.field("respawned")?.boolean()?,
        use_item_held: runtime.field("useItemHeld")?.boolean()?,
        event_sequence: runtime.field("eventSequence")?.integer(0)?,
        fractional_milliseconds: runtime.field("fractionalMilliseconds")?.number()?,
        external_slot: read_external_slot(&runtime.field("externalSlot")?)?,
        requested_weapon: runtime.field("requestedWeapon")?.nullable(|value| value.integer(0))?.map(|value| value as i32),
    };

    Ok(Q3SelectedArsenalCheckpoint {
        supply_profile: if reader.field("supplyProfile")?.raw().is_none() {
            None
        } else {
            reader.field("supplyProfile")?.nullable(|item| namespaced(&item))?
        },
        arsenal: arsenal_state,
        runtime: runtime_state,
        torso_animation: reader.field("torsoAnimation")?.integer(0)? as i32,
        last_fire_milliseconds: reader.field("lastFireMilliseconds")?.nullable(|value| value.finite())?,
        pending_use: if reader.field("pendingUse")?.raw().is_none() {
            None
        } else {
            reader.field("pendingUse")?.nullable(|item| namespaced(&item))?
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checkpoint() -> serde_json::Value {
        json!({
            "supplyProfile": null,
            "arsenal": {
                "provider": "q3:weapons",
                "activeWeapon": "q3:weapon/rocket",
                "state": { "kind": "q3", "sourceWeapon": 5, "state": 0, "timeMilliseconds": 12 },
                "ammo": [],
            },
            "runtime": {
                "product": "missionpack",
                "maxHealth": 100,
                "spectator": false,
                "persistentPowerupTag": 0,
                "holdableItem": 0,
                "holdableTag": 0,
                "respawned": false,
                "useItemHeld": false,
                "eventSequence": 7,
                "fractionalMilliseconds": 1.5,
                "externalSlot": "holstered",
                "requestedWeapon": 5,
            },
            "torsoAnimation": 3,
            "lastFireMilliseconds": 42.0,
            "pendingUse": null,
        })
    }

    #[test]
    fn reads_q3_arsenal_checkpoint() {
        let value = checkpoint();
        let decoded = read_q3_selected_arsenal_checkpoint(&SaveReader::with_path(&value, "arsenal")).unwrap();
        assert_eq!(decoded.arsenal.active_weapon.as_deref(), Some("q3:weapon/rocket"));
        assert_eq!(decoded.runtime.missionpack, true);
        assert_eq!(decoded.runtime.external_slot, ExternalSlot::Holstered);
        assert_eq!(decoded.arsenal.state, WeaponState::Q3 { source_weapon: 5, state: 0, time_milliseconds: 12 });
        assert_eq!(decoded.last_fire_milliseconds, Some(42.0));
    }

    #[test]
    fn rejects_missing_q3_state_kind() {
        let mut value = checkpoint();
        value["arsenal"]["state"]["kind"] = json!("q2");
        assert!(read_q3_selected_arsenal_checkpoint(&SaveReader::with_path(&value, "arsenal")).is_err());
    }
}

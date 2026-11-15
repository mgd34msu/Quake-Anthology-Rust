// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod actor validation.
//! Port of `src/compat/qvm/mod-actors.ts` (`validateQvmModActors`):
//! source-actor record field bounds, damage-entry OP_ENTER admission,
//! flag-mask single-bit rules, team mappings, and client armor checks.

use crate::qvm_combat_words::{validate_qvm_combat_call, QvmCombatCall};
use crate::qvm_image::{QvmImage, QvmOpcode};
use std::collections::HashSet;

/// One declared actor record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmActorRecord {
    pub id: String,
    pub stride: i32,
}

/// Source-actor reaction callback offsets (null where absent).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QvmActorCallbacks {
    pub touch: Option<i32>,
    pub use_: Option<i32>,
    pub pain: Option<i32>,
    pub die: Option<i32>,
}

/// Combat mass.
#[derive(Clone, Debug, PartialEq)]
pub enum QvmCombatMass {
    Constant(f64),
    Entity(i32),
}

/// Combat client layout.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmCombatClient {
    pub record: String,
    pub pointer: i32,
    pub health: i32,
    pub armor: i32,
    pub team: i32,
    pub protection: f64,
}

/// Combat declaration subset.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmModCombat {
    pub entry: usize,
    pub health: i32,
    pub takedamage: i32,
    pub flags: i32,
    pub godmode: i32,
    pub no_knockback: i32,
    pub abi: String,
    pub calls: Option<[QvmCombatCall; 5]>,
    pub damage_flags: Vec<i32>,
    pub mass: QvmCombatMass,
    pub client: Option<QvmCombatClient>,
    pub teams: Vec<(i32, String)>,
}

/// Narrow declaration view for actor validation.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmActorDeclaration {
    pub actor_records: Vec<QvmActorRecord>,
    pub entity_record: String,
    pub source_actors: Option<QvmActorCallbacks>,
    pub combat: Option<QvmModCombat>,
}

fn field(record: &QvmActorRecord, offset: i32) -> Result<(), String> {
    if offset < 0 || offset % 4 != 0 || offset + 4 > record.stride {
        return Err("QVM actor semantic field exceeds its declared record".to_string());
    }
    Ok(())
}

fn valid_team(team: &str) -> bool {
    // /^[^:]+:.+$/: one or more non-colon chars, a colon, then anything.
    match team.find(':') {
        Some(index) => index > 0 && index + 1 < team.len(),
        None => false,
    }
}

/// `validateQvmModActors`.
pub fn validate_qvm_mod_actors(
    image: &QvmImage,
    declaration: &QvmActorDeclaration,
) -> Result<(), String> {
    let callbacks = declaration.source_actors.as_ref();
    let combat = declaration.combat.as_ref();
    if callbacks.is_none() && combat.is_none() {
        return Ok(());
    }
    let record = declaration
        .actor_records
        .iter()
        .find(|record| record.id == declaration.entity_record);
    let Some(record) = record else {
        return Err("QVM actor callbacks and combat require declared source actors".to_string());
    };
    if declaration.source_actors.is_none() {
        return Err("QVM actor callbacks and combat require declared source actors".to_string());
    }
    if let Some(callbacks) = callbacks {
        for offset in [callbacks.touch, callbacks.use_, callbacks.pain, callbacks.die]
            .into_iter()
            .flatten()
        {
            field(record, offset)?;
        }
    }
    let Some(combat) = combat else { return Ok(()) };
    let is_enter = image
        .instructions
        .get(combat.entry)
        .map(|instruction| instruction.opcode == QvmOpcode::Enter as u8)
        .unwrap_or(false);
    if !is_enter {
        return Err("QVM damage entry is not a source function".to_string());
    }
    for offset in [combat.health, combat.takedamage, combat.flags] {
        field(record, offset)?;
    }
    let declared = combat.abi == "declared";
    let mask_max = if declared { 0xffff_ffffu64 } else { 0x7fff_ffffu64 };
    for mask in [combat.godmode, combat.no_knockback] {
        let mask = mask as i64;
        if mask <= 0 || mask as u64 > mask_max {
            return Err("Invalid QVM combat flag mask".to_string());
        }
    }
    if callbacks.is_none() {
        return Err("QVM source damage requires declared reaction fields".to_string());
    }
    if declared {
        let data_end = image.data_length + image.literal_length + image.bss_length;
        if let Some(calls) = &combat.calls {
            for call in calls {
                validate_qvm_combat_call(call, data_end)?;
            }
        }
        let mut used = 0i64;
        for mask in &combat.damage_flags {
            let mask = *mask as i64;
            if mask <= 0
                || mask > 0xffff_ffff
                || (mask & (mask - 1)) != 0
                || (used & mask) != 0
            {
                return Err("QVM source damage flag masks overlap or are not single positive bits".to_string());
            }
            used |= mask;
        }
        match &combat.mass {
            QvmCombatMass::Entity(offset) => field(record, *offset)?,
            QvmCombatMass::Constant(value) => {
                if !value.is_finite() || *value < 0.0 {
                    return Err("Invalid QVM source mass".to_string());
                }
            }
        }
        if combat.client.is_none() && !combat.teams.is_empty() {
            return Err("QVM source team mapping requires a client team field".to_string());
        }
        let mut seen = HashSet::new();
        for (value, team) in &combat.teams {
            if !(-0x8000_0000..=0x7fff_ffff).contains(value)
                || !seen.insert(*value)
                || !valid_team(team)
            {
                return Err("Invalid QVM source team mapping".to_string());
            }
        }
    }
    if let Some(client) = &combat.client {
        field(record, client.pointer)?;
        let client_record = declaration
            .actor_records
            .iter()
            .find(|record| record.id == client.record);
        let Some(client_record) = client_record else {
            return Err("QVM combat client has no declared record".to_string());
        };
        for offset in [client.health, client.armor, client.team] {
            field(client_record, offset)?;
        }
        if !client.protection.is_finite() || !(0.0..=1.0).contains(&client.protection) {
            return Err("Invalid QVM armor protection".to_string());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_image::QvmInstruction;

    fn fixture() -> QvmImage {
        QvmImage {
            instructions: vec![QvmInstruction {
                byte_offset: 0,
                opcode: QvmOpcode::Enter as u8,
                operand_width: 4,
                operand: 0,
            }],
            code_offset: 0,
            code_length: 0,
            initialized_data: vec![0u8; 1024],
            data_length: 1024,
            literal_length: 0,
            bss_length: 0,
            allocated_data_length: 1024,
            data_mask: 1023,
        }
    }

    fn declaration() -> QvmActorDeclaration {
        QvmActorDeclaration {
            actor_records: vec![
                QvmActorRecord { id: "entity".to_string(), stride: 512 },
                QvmActorRecord { id: "client".to_string(), stride: 512 },
            ],
            entity_record: "entity".to_string(),
            source_actors: Some(QvmActorCallbacks {
                touch: Some(100),
                use_: None,
                pain: Some(104),
                die: Some(108),
            }),
            combat: Some(QvmModCombat {
                entry: 0,
                health: 112,
                takedamage: 116,
                flags: 120,
                godmode: 1,
                no_knockback: 2,
                abi: "legacy".to_string(),
                calls: None,
                damage_flags: vec![],
                mass: QvmCombatMass::Constant(80.0),
                client: None,
                teams: vec![],
            }),
        }
    }

    #[test]
    fn accepts_legacy_combat() {
        assert!(validate_qvm_mod_actors(&fixture(), &declaration()).is_ok());
    }

    #[test]
    fn rejects_bad_offsets_and_entries() {
        let mut bad = declaration();
        bad.source_actors = Some(QvmActorCallbacks {
            touch: Some(510),
            use_: None,
            pain: None,
            die: None,
        });
        assert!(validate_qvm_mod_actors(&fixture(), &bad).is_err());
        let mut bad = declaration();
        bad.combat = Some(QvmModCombat { entry: 7, ..bad.combat.unwrap() });
        assert!(validate_qvm_mod_actors(&fixture(), &bad).is_err());
        let mut bad = declaration();
        bad.combat.as_mut().unwrap().godmode = 0;
        assert!(validate_qvm_mod_actors(&fixture(), &bad).is_err());
    }

    #[test]
    fn declared_abi_checks_flags_and_teams() {
        let mut declaration = declaration();
        declaration.combat.as_mut().unwrap().abi = "declared".to_string();
        declaration.combat.as_mut().unwrap().damage_flags = vec![1, 4, 0];
        assert!(validate_qvm_mod_actors(&fixture(), &declaration).is_err());
        declaration.combat.as_mut().unwrap().damage_flags = vec![1, 4];
        assert!(validate_qvm_mod_actors(&fixture(), &declaration).is_ok());
        declaration.combat.as_mut().unwrap().teams = vec![(1, "red:team".to_string())];
        assert!(validate_qvm_mod_actors(&fixture(), &declaration).is_err());
        declaration.combat.as_mut().unwrap().client = Some(QvmCombatClient {
            record: "client".to_string(),
            pointer: 124,
            health: 128,
            armor: 132,
            team: 136,
            protection: 0.5,
        });
        assert!(validate_qvm_mod_actors(&fixture(), &declaration).is_ok());
    }
}

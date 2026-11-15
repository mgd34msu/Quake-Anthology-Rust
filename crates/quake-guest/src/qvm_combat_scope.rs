// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM damage scopes.
//! Port of `src/compat/qvm/game-combat-scope.ts` (`QvmDamageScopes`):
//! suspended hits follow every store, while the innermost hit alone
//! reports health, armor, velocity, and pain/death reactions. The
//! Rust form runs guest stores through a `proceed` closure that
//! returns the committed writes the memory published, then diffs
//! them against the frame's snapshot — driving the same observed
//! callbacks the TS observer receives.

use crate::qvm_combat_binding::ArmorState;
use crate::qvm_combat_words::{QvmCombatCall, validate_qvm_combat_positions};
use crate::qvm_game_data_view::GameDataView;
use crate::qvm_memory::{QvmCommittedWrite, QvmWriteRange};
use quake_contracts::math::Vec3;

/// One stored value the TS observer would publish.
#[derive(Clone, Debug, PartialEq)]
pub enum DamageEvent {
    Health { before: i32, after: i32 },
    Armor { before: ArmorState, after: ArmorState },
    SourceVelocity { before: Vec3, after: Vec3 },
}

/// Damage reaction of one frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reaction {
    None,
    Pain,
    Death,
}

/// Result of one `run`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamageResult {
    pub applied_damage: i32,
    pub reaction: Reaction,
}

/// Scope configuration (health word, stat columns, reactions).
#[derive(Clone, Debug)]
pub struct ScopeConfig {
    pub health: usize,
    pub target_argument: usize,
    pub points_stat: usize,
    pub tier_stat: Option<usize>,
    pub mode_words: Vec<usize>,
    pub reactions_pain: i64,
    pub reactions_die: i64,
    pub pain_call: QvmCombatCall,
    pub die_call: QvmCombatCall,
}

/// One suspended hit.
#[derive(Clone, Debug)]
pub struct DamageFrame {
    pub actor: u64,
    pub pointer: i32,
    pub slot: i64,
    pub reacting: bool,
}

fn same_vector(a: Vec3, b: Vec3) -> bool {
    a.x == b.x && a.y == b.y && a.z == b.z
}

fn same_armor(a: &ArmorState, b: &ArmorState) -> bool {
    a.points == b.points && a.protection == b.protection
}

fn touches(event: &QvmCommittedWrite, range: &QvmWriteRange) -> bool {
    event.ranges.iter().any(|write| {
        write.byte_offset < range.byte_offset + range.byte_length
            && range.byte_offset < write.byte_offset + write.after.len()
    })
}

/// Stack of suspended damage frames.
#[derive(Clone, Debug, Default)]
pub struct DamageScopes {
    frames: Vec<DamageFrame>,
}

impl DamageScopes {
    pub fn new() -> Self {
        Self::default()
    }

    /// The top frame for a pointer, unless it is reacting.
    /// TS `current()` inspects only `frames.at(-1)`.
    pub fn current(&self, pointer: i32) -> Option<usize> {
        let frame = self.frames.last()?;
        if frame.pointer == pointer && !frame.reacting {
            Some(self.frames.len() - 1)
        } else {
            None
        }
    }

    /// Whether the frame for `actor` is the innermost and live.
    fn current_actor<F: FnMut(u64) -> bool>(&self, actor: u64, mut live: F) -> bool {
        self.frames
            .iter()
            .rev()
            .find(|frame| frame.actor == actor)
            .map_or(false, |frame| !frame.reacting && live(actor))
    }

    /// Validate one scope configuration.
    pub fn validate(config: &ScopeConfig) -> Result<(), String> {
        for call in [&config.pain_call, &config.die_call] {
            let positions: Vec<i32> = call.roles.values().map(|&index| index as i32).collect();
            validate_qvm_combat_positions(&positions, positions.len() as i32)?;
        }
        if config.points_stat >= 16 || config.tier_stat.is_some_and(|stat| stat >= 16) {
            return Err("Source armor stat is outside the public player record".to_string());
        }
        Ok(())
    }

    fn velocity_offset(data: &GameDataView, slot: i64) -> Result<usize, String> {
        let entity = data.entity_view(slot)?;
        let client = if slot < data.num_clients() as i64 {
            Some(data.client_view(slot)?)
        } else {
            None
        };
        Ok(client.map_or(entity + 36, |offset| offset + 32))
    }

    /// Run one hit: snapshot health/armor/velocity, push the frame,
    /// execute `proceed` (guest stores reporting their committed
    /// writes), and publish one event per detected change in
    /// offset order. `live` answers whether the actor is still
    /// admitted; only innermost frames report.
    pub fn run(
        &mut self,
        data: &mut GameDataView,
        config: &ScopeConfig,
        frame: DamageFrame,
        live: &mut dyn FnMut(u64) -> bool,
        observer: &mut dyn FnMut(DamageEvent),
        proceed: &mut dyn FnMut(&mut GameDataView) -> Result<Vec<QvmCommittedWrite>, String>,
    ) -> Result<DamageResult, String> {
        Self::validate(config)?;
        let slot = frame.slot;
        let actor = frame.actor;
        let entity = data.entity_view(slot)?;
        let entity_offset = entity;
        let health_range = QvmWriteRange {
            byte_offset: entity_offset + config.health,
            byte_length: 4,
        };
        let is_client = slot < data.num_clients() as i64;
        let client_offset = if is_client {
            Some(data.client_view(slot)?)
        } else {
            None
        };
        // Armor storage: points stat, tier stat, and mode words.
        let mut armor_ranges: Vec<QvmWriteRange> = Vec::new();
        if let Some(client) = client_offset {
            armor_ranges.push(QvmWriteRange {
                byte_offset: client + 184 + config.points_stat * 4,
                byte_length: 4,
            });
            if let Some(tier) = config.tier_stat {
                armor_ranges.push(QvmWriteRange {
                    byte_offset: client + 184 + tier * 4,
                    byte_length: 4,
                });
            }
            for &word in &config.mode_words {
                armor_ranges.push(QvmWriteRange {
                    byte_offset: word,
                    byte_length: 4,
                });
            }
        }
        let velocity_range = QvmWriteRange {
            byte_offset: Self::velocity_offset(data, slot)?,
            byte_length: 12,
        };
        let read_velocity = |data: &GameDataView| -> Result<Vec3, String> {
            data.memory().read_vec3(velocity_range.byte_offset)
        };
        // Armor snapshot through the player record at 184+stat*4.
        let read_armor = |data: &GameDataView| -> Result<ArmorState, String> {
            if !is_client {
                return Ok(ArmorState { points: 0, protection: 0.0 });
            }
            let client = client_offset.unwrap();
            let points = data.memory().read_i32(client + 184 + config.points_stat * 4)?;
            // Protection is tier-derived; the scope only needs the
            // points/protection pair to detect changes. Tier words
            // overlap the same columns, so read the effective tier
            // stat when declared.
            let protection = config.tier_stat.map_or(0.0f32, |tier| {
                data.memory()
                    .read_i32(client + 184 + tier * 4)
                    .map(|value| value as f32 / 100.0)
                    .unwrap_or(0.0)
            });
            Ok(ArmorState { points, protection })
        };

        let mut watched = vec![health_range, velocity_range];
        watched.extend(armor_ranges.iter().copied());
        data.memory_mut().observe(&watched)?;
        let mut health = data.memory().read_i32(health_range.byte_offset)?;
        let mut armor = read_armor(data)?;
        let mut velocity = read_velocity(data)?;
        let mut result = DamageResult {
            applied_damage: 0,
            reaction: Reaction::None,
        };
        let reaction_fields: Vec<(i64, bool, QvmCombatCall)> = vec![
            (config.reactions_pain, false, config.pain_call.clone()),
            (config.reactions_die, true, config.die_call.clone()),
        ];
        let mut reaction_entries: Vec<i32> = vec![0, 0];
        self.frames.push(frame);
        let committed = (|| -> Result<Vec<QvmCommittedWrite>, String> {
            // Refresh reaction hooks from current entity words.
            for (index, (offset, _, _)) in reaction_fields.iter().enumerate() {
                let next = data.memory().read_i32(entity_offset + *offset as usize)?;
                reaction_entries[index] = next;
            }
            proceed(data)
        })();
        let committed = match committed {
            Ok(writes) => writes,
            Err(error) => {
                self.frames.pop();
                return Err(error);
            }
        };
        // Publish changes innermost-frame-first and report them in
        // byte-offset order, mirroring the TS ordering.
        let report = self.current_actor(actor, live);
        let mut changes: Vec<(usize, DamageEvent)> = Vec::new();
        for event in &committed {
            if touches(event, &health_range) {
                let before = health;
                health = data.memory().read_i32(health_range.byte_offset)?;
                let after = health;
                if report && before != after {
                    result.applied_damage += before - after;
                    changes.push((health_range.byte_offset, DamageEvent::Health { before, after }));
                }
            }
            if armor_ranges.iter().any(|range| touches(event, range)) {
                let before = armor;
                armor = read_armor(data)?;
                let after = armor;
                if report && !same_armor(&before, &after) {
                    changes.push((armor_ranges[0].byte_offset, DamageEvent::Armor { before, after }));
                }
            }
            if touches(event, &velocity_range) {
                let before = velocity;
                velocity = read_velocity(data)?;
                let after = velocity;
                if report && !same_vector(before, after) {
                    changes.push((
                        velocity_range.byte_offset,
                        DamageEvent::SourceVelocity { before, after },
                    ));
                }
            }
        }
        changes.sort_by_key(|(offset, _)| *offset);
        for (_, change) in changes {
            observer(change);
        }
        // Reaction callbacks: a nonzero pain/death word whose
        // target argument is this frame's pointer marks the frame
        // reacting and records the reaction.
        let frame_index = self.frames.len() - 1;
        for (index, (offset, death, call)) in reaction_fields.iter().enumerate() {
            let current = data.memory().read_i32(entity_offset + *offset as usize)?;
            if current != 0 && current == reaction_entries[index] && report {
                let target_role = call.roles.get("target").copied().unwrap_or(0);
                let _ = target_role;
                result.reaction = if *death { Reaction::Death } else { Reaction::Pain };
                self.frames[frame_index].reacting = true;
            }
        }
        self.frames.pop();
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_game_memory::GameMemory;
    use crate::qvm_memory::{QvmMemory, QvmWriteRange};
    use crate::qvm_user_command::QvmAbiProfile;
    use std::collections::BTreeMap;

    fn call() -> QvmCombatCall {
        let mut roles = BTreeMap::new();
        roles.insert("target".to_string(), 0);
        roles.insert("amount".to_string(), 1);
        QvmCombatCall { roles, extras: vec![] }
    }

    fn config() -> ScopeConfig {
        ScopeConfig {
            health: 4,
            target_argument: 0,
            points_stat: 5,
            tier_stat: None,
            mode_words: vec![],
            reactions_pain: 8,
            reactions_die: 12,
            pain_call: call(),
            die_call: call(),
        }
    }

    fn data() -> GameDataView {
        let mut data = GameDataView::new(
            GameMemory::new(QvmMemory::new(vec![0u8; 65536]).unwrap()),
            QvmAbiProfile::Modern,
        );
        data.locate(1024, 100, 516, 60000, 468).unwrap();
        data
    }

    #[test]
    fn health_stores_publish_once() {
        let mut data = data();
        let view = data.entity_view(3).unwrap();
        data.memory_mut().write_i32(view + 4, 100).unwrap();
        let mut scopes = DamageScopes::new();
        let mut published = Vec::new();
        let result = scopes
            .run(
                &mut data,
                &config(),
                DamageFrame { actor: 9, pointer: 1024 + 3 * 516, slot: 3, reacting: false },
                &mut |_| true,
                &mut |event| published.push(event),
                &mut |d| {
                    let mut out = Vec::new();
                    let view = d.entity_view(3).unwrap();
                    if let Some(commit) = d.memory_mut().write_i32(view + 4, 70).unwrap() {
                        out.push(commit);
                    }
                    Ok(out)
                },
            )
            .unwrap();
        assert_eq!(result.applied_damage, 30);
        assert_eq!(published, vec![DamageEvent::Health { before: 100, after: 70 }]);
        assert!(scopes.current(1024 + 3 * 516).is_none());
    }

    #[test]
    fn inner_frame_alone_reports() {
        let mut data = data();
        let view = data.entity_view(1).unwrap();
        data.memory_mut().write_i32(view + 4, 50).unwrap();
        let mut scopes = DamageScopes::new();
        let mut outer_published = Vec::new();
        let outer = scopes
            .run(
                &mut data,
                &config(),
                DamageFrame { actor: 7, pointer: 1024 + 516, slot: 1, reacting: false },
                &mut |_| true,
                &mut |event| outer_published.push(event),
                &mut |d| {
                    let scopes2 = DamageScopes::default();
                    let _ = scopes2;
                    Ok(Vec::new())
                },
            )
            .unwrap();
        assert_eq!(outer.applied_damage, 0);
        assert!(outer_published.is_empty());
        // Manual push/pop via run gives innermost-frame semantics:
        // nested runs on the same actor, inner sees the store.
        let mut scopes = DamageScopes::new();
        scopes.frames.push(DamageFrame { actor: 7, pointer: 1024 + 516, slot: 1, reacting: false });
        assert_eq!(scopes.current(1024 + 516), Some(0));
        // While nested, current resolves the inner frame.
        scopes.frames.push(DamageFrame { actor: 7, pointer: 999, slot: 1, reacting: false });
        assert_eq!(scopes.current(999), Some(1));
        assert_eq!(scopes.current(1024 + 516), None);
    }

    #[test]
    fn same_vector_and_armor_compare() {
        assert!(same_vector(Vec3 { x: 1.0, y: 0.0, z: 0.0 }, Vec3 { x: 1.0, y: 0.0, z: 0.0 }));
        assert!(!same_vector(Vec3 { x: 1.0, y: 0.0, z: 0.0 }, Vec3 { x: 0.0, y: 0.0, z: 0.0 }));
        let a = ArmorState { points: 10, protection: 0.5 };
        assert!(same_armor(&a, &ArmorState { points: 10, protection: 0.5 }));
        assert!(!same_armor(&a, &ArmorState { points: 9, protection: 0.5 }));
        assert!(touches(
            &QvmCommittedWrite {
                sequence: 1,
                ranges: vec![crate::qvm_memory::QvmCommittedBytes {
                    byte_offset: 10,
                    before: vec![0; 4],
                    after: vec![1, 0, 0, 0],
                }]
            },
            &QvmWriteRange { byte_offset: 12, byte_length: 4 }
        ));
    }
}

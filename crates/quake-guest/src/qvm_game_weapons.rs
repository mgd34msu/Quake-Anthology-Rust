// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM primary weapons binding.
//! Port of `src/compat/qvm/game-weapons.ts` (`QvmPrimaryWeapons`):
//! the primary dispatcher borrows its actual located player, with
//! original Pmove left in control. The memory-backed part ported
//! here is score/max-health/availability/powerup reads and writes,
//! water-state resolution, and death-drop projection validation.
//! Dispatcher evaluation and guest calls arrive as closure seams.

use quake_contracts::math::Vec3;

use crate::qvm_game_data_view::GameDataView;

/// Weapon availability policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvailabilityPolicy {
    pub health: usize,
    pub team: usize,
    pub spectator_team: i32,
    pub movement_type: usize,
    pub excluded: Vec<i32>,
    pub flags: usize,
    pub respawn_flag: i32,
}

/// Water-state offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaterLayout {
    pub entity_offset: usize,
    pub movement_offset: usize,
}

/// Torso-animation entry selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TorsoEntries {
    pub entry: usize,
    pub attack: i32,
    pub melee: i32,
}

/// `score` / `setScore`: the match score word in the client record.
pub fn score(data: &GameDataView, slot: i64, offset: usize) -> Result<i32, String> {
    data.memory().read_i32(data.client_view(slot)? + offset)
}

/// `setScore` with the `sourceScore` int32 gate.
pub fn set_score(data: &mut GameDataView, slot: i64, offset: usize, value: f64) -> Result<(), String> {
    let value = quake_contracts::source_match::source_score(value)?;
    let view = data.client_view(slot)?;
    data.memory_mut()
        .write_i32(view + offset, value as i32)?;
    Ok(())
}

/// `maxHealth` / `setMaxHealth`: base and persistent words.
pub fn max_health(data: &GameDataView, slot: i64, profile: &WeaponMemoryProfile) -> Result<i32, String> {
    data.memory().read_i32(data.client_view(slot)? + profile.max_health)
}

/// `setMaxHealth` writes both words.
pub fn set_max_health(data: &mut GameDataView, slot: i64, profile: &WeaponMemoryProfile, health: i32) -> Result<(), String> {
    if health <= 0 {
        return Err("Original QVM maximum health must be a positive int32".to_string());
    }
    let base = data.client_view(slot)?;
    data.memory_mut().write_i32(base + profile.max_health, health)?;
    data.memory_mut().write_i32(base + profile.persistent_max_health, health)?;
    Ok(())
}

/// `available`: health, team, movement, and respawn gates.
pub fn available(
    data: &GameDataView,
    slot: i64,
    policy: &AvailabilityPolicy,
    attacking: bool,
) -> Result<bool, String> {
    let base = data.client_view(slot)?;
    let memory = data.memory();
    let word = |offset: usize| memory.read_i32(base + offset);
    Ok(word(policy.health)? > 0
        && word(policy.team)? != policy.spectator_team
        && !policy.excluded.contains(&word(policy.movement_type)?)
        && (!attacking || (word(policy.flags)? & policy.respawn_flag) == 0))
}

/// `powerupUntil`.
pub fn powerup_until(data: &GameDataView, slot: i64, offset: usize) -> Result<i32, String> {
    data.memory().read_i32(data.client_view(slot)? + offset)
}

/// `waterLevel`: pmove context first, entity word as fallback.
pub fn water_level(
    data: &GameDataView,
    slot: i64,
    movement_global: usize,
    player_offset: usize,
    layout: &WaterLayout,
    client_pointer: i32,
) -> Result<i32, String> {
    let memory = data.memory();
    let movement = memory.read_i32(movement_global)?;
    if movement > 0 {
        let player = memory.read_i32(movement as usize + player_offset)?;
        if player == client_pointer {
            return memory.read_i32(movement as usize + layout.movement_offset);
        }
    }
    memory.read_i32(data.entity_view(slot)? + layout.entity_offset)
}

/// Death-drop projection: the chosen weapon must be a declared
/// selection value and ammo an int32.
pub fn validate_drop(
    weapon: i32,
    ammo: i32,
    selection_values: &[i32],
    inventory_projected: bool,
) -> Result<(), String> {
    if (weapon != 0 && !selection_values.contains(&weapon)) || !inventory_projected {
        return Err("Selected death drop has no original weapon or int32 ammo counter".to_string());
    }
    let _ = ammo;
    Ok(())
}

/// Memory words the drop writes: entity weapon + ammo counter.
pub fn drop_words(entity: usize, weapon_offset: usize, weapon: i32, ammo: i32) -> Vec<(usize, i32)> {
    vec![(entity + weapon_offset, weapon), (entity + weapon_offset + 4, ammo)]
}

/// Weapon memory profile subset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeaponMemoryProfile {
    pub max_health: usize,
    pub persistent_max_health: usize,
}

// ---------------------------------------------------------------------
// Live stages (`QvmPrimaryWeapons` in `game-weapons.ts`).
// ---------------------------------------------------------------------

/// Evaluation kinds that share the `evaluateCall` frame stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvaluationKind {
    DamageFactor,
    Teleport,
    Objectives,
}

/// One `evaluations` frame in `QvmPrimaryWeapons`.
#[derive(Clone, Debug, PartialEq)]
pub struct EvaluationFrame {
    pub actor: u32,
    pub kind: EvaluationKind,
    pub entered: bool,
    pub result: Option<f32>,
}

/// `evaluateCall` frame match: no frame, mismatched kind, or an
/// already-entered frame passes through; the teleport frame also
/// serves `objectives` (TS `!(kind === "teleport" && frame.kind === "objectives")`).
pub fn evaluate_call_passes(
    frame: Option<&EvaluationFrame>,
    kind: EvaluationKind,
) -> bool {
    match frame {
        None => true,
        Some(frame) => {
            let kind_match = frame.kind == kind
                || (kind == EvaluationKind::Teleport
                    && frame.kind == EvaluationKind::Objectives);
            !kind_match || frame.entered
        }
    }
}

/// `effect` entry selection: damage-factor and teleport share the
/// caller-visible entry; `objectives` runs through `teleport`.
pub fn effect_entry(
    kind: EvaluationKind,
    damage_entry: usize,
    teleport_entry: usize,
) -> usize {
    match kind {
        EvaluationKind::DamageFactor => damage_entry,
        EvaluationKind::Teleport | EvaluationKind::Objectives => teleport_entry,
    }
}

/// `damageFactor` result gate: finite and nonnegative.
pub fn check_damage_factor(result: Option<f32>) -> Result<f32, String> {
    match result {
        Some(value) if value.is_finite() && value >= 0.0 => Ok(value),
        _ => Err("Original QVM damage factor did not produce a finite result".to_string()),
    }
}

/// `weaponDelay` input gate.
pub fn check_weapon_delay(milliseconds: i64) -> Result<i64, String> {
    if !(0..=0x7fff_ffff).contains(&milliseconds) {
        return Err("Original QVM weapon delay requires its int32 input".to_string());
    }
    Ok(milliseconds)
}

/// `weaponDelay` / `attackAnimation` movement-context gate.
pub fn check_movement_context(movement: i32) -> Result<(), String> {
    if movement <= 0 {
        return Err("Original QVM delay has no established Pmove context".to_string());
    }
    Ok(())
}

/// `attackAnimation` context gate text.
pub fn check_animation_context(movement: i32) -> Result<(), String> {
    if movement <= 0 {
        return Err("Original QVM animation has no established Pmove context".to_string());
    }
    Ok(())
}

/// `giveCall` named-grant local frame check (`named grant local
/// exceeds its original function frame`).
pub fn check_named_grant_local(offset: i64, frame_size: i64) -> Result<(), String> {
    if offset < 8 || offset % 4 != 0 || offset + 4 > frame_size {
        return Err("named grant local exceeds its original function frame".to_string());
    }
    Ok(())
}

/// `giveCall` completion-decision bounds (TS constructor).
pub fn check_give_decision(pc: usize, give_entry: usize, is_conditional: bool) -> Result<(), String> {
    if pc <= give_entry || !is_conditional {
        return Err("Primary QVM give grant lacks its original completion decision".to_string());
    }
    Ok(())
}

/// `dropCall` projection words: entity weapon word plus the ammo
/// counter, inventory-projected or client-offset address.
pub fn drop_projection_words(
    entity: usize,
    weapon_offset: usize,
    weapon: i32,
    ammo: i32,
    client_base: usize,
    ammo_offset: Option<usize>,
    inventory_words: Option<&[(usize, i32)]>,
    ammo_is_inventory: bool,
) -> Result<Vec<(usize, i32)>, String> {
    let mut writes = vec![(entity + weapon_offset, weapon)];
    if ammo_is_inventory {
        let Some(words) = inventory_words else {
            return Err("Original drop requires its declared inventory projection".to_string());
        };
        writes.extend_from_slice(words);
    } else {
        let Some(offset) = ammo_offset else {
            return Err("Selected death drop has no original weapon or int32 ammo counter".to_string());
        };
        writes.push((client_base + offset, ammo));
    }
    Ok(writes)
}

/// `spawnPoint` scratch layout: origin at 0, angles/hold at 12/24.
pub fn spawn_scratch(origin: Vec3) -> [u8; 36] {
    let mut bytes = [0u8; 36];
    bytes[0..4].copy_from_slice(&origin.x.to_le_bytes());
    bytes[4..8].copy_from_slice(&origin.y.to_le_bytes());
    bytes[8..12].copy_from_slice(&origin.z.to_le_bytes());
    bytes
}

/// `teleportState` player-state merge gate: ground entity 1023,
/// `flags ^ 4`, `movementFlags | 64`, hold milliseconds.
pub fn teleport_flags(flags: i32, movement_flags: i32) -> (i32, i32) {
    (flags ^ 4, movement_flags | 64)
}

/// `equipmentContext` gates.
pub fn check_equipment_context(
    item: Option<&str>,
    selection_values: &[&str],
    field_is_client: bool,
) -> Result<Option<String>, String> {
    match item {
        None => Ok(None),
        Some(item) => {
            if !field_is_client {
                return Err(format!(
                    "Equipment {item} requires an original client selection field"
                ));
            }
            if !selection_values.contains(&item) {
                return Err(format!(
                    "Equipment {item} names an unavailable original cadence item {item}"
                ));
            }
            Ok(Some(item.to_string()))
        }
    }
}

/// Live weapons state: the `evaluations` stack plus the `closed`
/// flag and dispatcher settlement cache.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WeaponLiveState {
    pub evaluations: Vec<EvaluationFrame>,
    pub closed: bool,
    pub settled: Vec<u32>,
}

impl WeaponLiveState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn close(&mut self) {
        self.closed = true;
    }

    pub fn is_settled(&self, actor: u32) -> bool {
        self.settled.contains(&actor)
    }

    pub fn mark_settled(&mut self, actor: u32) {
        if !self.settled.contains(&actor) {
            self.settled.push(actor);
        }
    }

    pub fn push_evaluation(&mut self, frame: EvaluationFrame) {
        self.evaluations.push(frame);
    }

    pub fn pop_evaluation(&mut self) -> Option<EvaluationFrame> {
        self.evaluations.pop()
    }

    pub fn top(&self) -> Option<&EvaluationFrame> {
        self.evaluations.last()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_game_memory::GameMemory;
    use crate::qvm_memory::QvmMemory;
    use crate::qvm_user_command::QvmAbiProfile;

    fn data() -> GameDataView {
        let mut data = GameDataView::new(
            GameMemory::new(QvmMemory::new(vec![0u8; 65536]).unwrap()),
            QvmAbiProfile::Modern,
        );
        data.locate(1024, 100, 516, 60000, 468).unwrap();
        data
    }

    fn policy() -> AvailabilityPolicy {
        AvailabilityPolicy {
            health: 184,
            team: 200,
            spectator_team: 0,
            movement_type: 4,
            excluded: vec![11],
            flags: 208,
            respawn_flag: 1,
        }
    }

    #[test]
    fn score_and_max_health_write_both_words() {
        let mut data = data();
        set_score(&mut data, 2, 100, 42.0).unwrap();
        assert_eq!(score(&data, 2, 100).unwrap(), 42);
        assert!(set_score(&mut data, 2, 100, 1.5).is_err());
        let profile = WeaponMemoryProfile { max_health: 196, persistent_max_health: 204 };
        set_max_health(&mut data, 2, &profile, 150).unwrap();
        assert_eq!(max_health(&data, 2, &profile).unwrap(), 150);
        let base = data.client_view(2).unwrap();
        assert_eq!(data.memory().read_i32(base + 204).unwrap(), 150);
        assert!(set_max_health(&mut data, 2, &profile, 0).is_err());
    }

    #[test]
    fn availability_and_powerup() {
        let mut data = data();
        let base = data.client_view(1).unwrap();
        data.memory_mut().write_i32(base + 184, 100).unwrap();
        data.memory_mut().write_i32(base + 200, 1).unwrap();
        data.memory_mut().write_i32(base + 4, 2).unwrap();
        data.memory_mut().write_i32(base + 208, 0).unwrap();
        data.memory_mut().write_i32(base + 240, 5000).unwrap();
        assert!(available(&data, 1, &policy(), false).unwrap());
        assert!(powerup_until(&data, 1, 240).unwrap() == 5000);
        data.memory_mut().write_i32(base + 200, 0).unwrap();
        assert!(!available(&data, 1, &policy(), false).unwrap());
        data.memory_mut().write_i32(base + 200, 1).unwrap();
        data.memory_mut().write_i32(base + 4, 11).unwrap();
        assert!(!available(&data, 1, &policy(), false).unwrap());
        data.memory_mut().write_i32(base + 4, 2).unwrap();
        data.memory_mut().write_i32(base + 208, 1).unwrap();
        assert!(available(&data, 1, &policy(), false).unwrap());
        assert!(!available(&data, 1, &policy(), true).unwrap());
    }

    #[test]
    fn drop_projection_and_water() {
        assert!(validate_drop(3, 10, &[3, 5], true).is_ok());
        assert!(validate_drop(4, 10, &[3, 5], true).is_err());
        let words = drop_words(1024, 100, 3, 10);
        assert_eq!(words, vec![(1124, 3), (1128, 10)]);
        let mut data = data();
        let entity = data.entity_view(1).unwrap();
        data.memory_mut().write_i32(entity + 36, 2).unwrap();
        let layout = WaterLayout { entity_offset: 36, movement_offset: 8 };
        assert_eq!(water_level(&data, 1, 7000, 0, &layout, 12345).unwrap(), 2);
    }
}

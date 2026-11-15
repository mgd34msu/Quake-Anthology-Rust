// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM primary weapons binding.
//! Port of `src/compat/qvm/game-weapons.ts` (`QvmPrimaryWeapons`):
//! the primary dispatcher borrows its actual located player, with
//! original Pmove left in control. The memory-backed part ported
//! here is score/max-health/availability/powerup reads and writes,
//! water-state resolution, and death-drop projection validation.
//! Dispatcher evaluation and guest calls arrive as closure seams.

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

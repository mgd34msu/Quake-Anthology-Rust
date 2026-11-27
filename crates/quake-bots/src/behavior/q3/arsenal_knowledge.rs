// SPDX-License-Identifier: GPL-2.0-or-later
//! Arsenal knowledge fuzzy profiles. Port of
//! `bots/behavior/q3/arsenal-knowledge.ts` (profile helpers +
//! `createBotArsenalKnowledge` pickup/activation/choose/
//! aggression over the library weapons).

use crate::behavior::q3::ai_definitions::{BotCharacteristic, BotInventory};

pub const DAMAGE_TYPE_RADIAL: i32 = 2;

pub const AGGRESSION_PROFILES: [(i32, i32, i32); 7] = [
    (9, 7, 100),
    (7, 5, 95),
    (6, 50, 90),
    (5, 5, 90),
    (8, 40, 85),
    (4, 10, 80),
    (3, 10, 50),
];

pub const WP_NONE: i32 = 0;
pub const WP_GAUNTLET: i32 = 1;
pub const WP_MACHINEGUN: i32 = 2;
pub const WP_SHOTGUN: i32 = 3;
pub const WP_GRENADE_LAUNCHER: i32 = 4;
pub const WP_ROCKET_LAUNCHER: i32 = 5;
pub const WP_LIGHTNING: i32 = 6;
pub const WP_RAILGUN: i32 = 7;
pub const WP_PLASMAGUN: i32 = 8;
pub const WP_BFG: i32 = 9;
pub const WP_GRAPPLING_HOOK: i32 = 10;
pub const WP_NAILGUN: i32 = 11;
pub const WP_PROX_LAUNCHER: i32 = 12;
pub const WP_CHAINGUN: i32 = 13;

pub struct WeaponInfoStub {
    pub damage: f64,
    pub gravity: f64,
    pub damage_type: i32,
    pub speed: f64,
    pub projectile_count: i32,
    pub horizontal_spread: f64,
    pub vertical_spread: f64,
    pub reload: f64,
    pub weapon_inventory_index: usize,
    pub ammo_inventory_index: usize,
    pub ammo_amount: i32,
    pub valid: bool,
    pub number: i32,
}

#[derive(Clone, Debug)]
pub struct WeaponAmmoCost {
    pub item: i64,
    pub per_shot: f64,
}

#[derive(Clone, Debug)]
pub struct WeaponSupply {
    pub owned: bool,
    pub weapon: i64,
    pub ammo: Option<WeaponAmmoCost>,
}

pub struct BotWeaponKnowledge {
    pub info: WeaponInfoStub,
    pub maximum_range: Option<f64>,
    pub melee: bool,
    pub personality_role: Option<i32>,
    pub supply: Option<WeaponSupply>,
}

pub struct BotWeaponTactics {
    pub melee: bool,
    pub maximum_range: Option<f64>,
    pub weakness: i32,
    pub close_range_aim_penalty: bool,
    pub predict_occluded_splash: bool,
    pub aim_accuracy: Option<i32>,
    pub aim_skill: Option<i32>,
}

pub fn personality_role(candidate: &BotWeaponKnowledge) -> i32 {
    if let Some(role) = candidate.personality_role {
        return role;
    }
    let info = &candidate.info;
    if candidate.melee {
        return WP_GAUNTLET;
    }
    if info.gravity > 0.0 {
        return WP_GRENADE_LAUNCHER;
    }
    if info.speed > 0.0 {
        return if (info.damage_type & DAMAGE_TYPE_RADIAL) != 0 {
            WP_ROCKET_LAUNCHER
        } else {
            WP_PLASMAGUN
        };
    }
    if info.projectile_count >= 4 {
        return WP_SHOTGUN;
    }
    if info.horizontal_spread > 0.0 || info.vertical_spread > 0.0 {
        return WP_MACHINEGUN;
    }
    if info.reload <= 0.2 {
        WP_LIGHTNING
    } else {
        WP_RAILGUN
    }
}

pub fn weapon_tactics(candidate: Option<&BotWeaponKnowledge>) -> BotWeaponTactics {
    let role = match candidate {
        None => WP_NONE,
        Some(c) => personality_role(c),
    };
    let melee = candidate.map(|c| c.melee).unwrap_or(false);
    let maximum_range = candidate.and_then(|c| c.maximum_range);
    let weakness = if role == WP_MACHINEGUN { 90 } else { 0 };
    let close_range_aim_penalty = match candidate {
        None => false,
        Some(c) => {
            if c.personality_role.is_none() {
                c.info.speed == 0.0 && !c.melee
            } else {
                role == WP_MACHINEGUN
                    || role == WP_SHOTGUN
                    || role == WP_LIGHTNING
                    || role == WP_RAILGUN
            }
        }
    };
    let predict_occluded_splash =
        role == WP_BFG || role == WP_ROCKET_LAUNCHER || role == WP_GRENADE_LAUNCHER;
    let aim_accuracy = match role {
        WP_MACHINEGUN => Some(BotCharacteristic::AIM_ACCURACY_MACHINEGUN as i32),
        WP_SHOTGUN => Some(BotCharacteristic::AIM_ACCURACY_SHOTGUN as i32),
        WP_GRENADE_LAUNCHER => Some(BotCharacteristic::AIM_ACCURACY_GRENADELAUNCHER as i32),
        WP_ROCKET_LAUNCHER => Some(BotCharacteristic::AIM_ACCURACY_ROCKETLAUNCHER as i32),
        WP_LIGHTNING => Some(BotCharacteristic::AIM_ACCURACY_LIGHTNING as i32),
        WP_RAILGUN => Some(BotCharacteristic::AIM_ACCURACY_RAILGUN as i32),
        WP_PLASMAGUN => Some(BotCharacteristic::AIM_ACCURACY_PLASMAGUN as i32),
        WP_BFG => Some(BotCharacteristic::AIM_ACCURACY_BFG10K as i32),
        _ => None,
    };
    let aim_skill = match role {
        WP_GRENADE_LAUNCHER => Some(BotCharacteristic::AIM_SKILL_GRENADELAUNCHER as i32),
        WP_ROCKET_LAUNCHER => Some(BotCharacteristic::AIM_SKILL_ROCKETLAUNCHER as i32),
        WP_PLASMAGUN => Some(BotCharacteristic::AIM_SKILL_PLASMAGUN as i32),
        WP_BFG => Some(BotCharacteristic::AIM_SKILL_BFG10K as i32),
        _ => None,
    };
    BotWeaponTactics {
        melee,
        maximum_range,
        weakness,
        close_range_aim_penalty,
        predict_occluded_splash,
        aim_accuracy,
        aim_skill,
    }
}

pub struct ProfileInventory {
    pub weapon: i32,
    pub ammo: Option<i32>,
}

pub fn profile_inventory(role: i32) -> Option<ProfileInventory> {
    let weapon = match role {
        WP_GAUNTLET => BotInventory::GAUNTLET as i32,
        WP_MACHINEGUN => BotInventory::MACHINEGUN as i32,
        WP_SHOTGUN => BotInventory::SHOTGUN as i32,
        WP_GRENADE_LAUNCHER => BotInventory::GRENADELAUNCHER as i32,
        WP_ROCKET_LAUNCHER => BotInventory::ROCKETLAUNCHER as i32,
        WP_LIGHTNING => BotInventory::LIGHTNING as i32,
        WP_RAILGUN => BotInventory::RAILGUN as i32,
        WP_PLASMAGUN => BotInventory::PLASMAGUN as i32,
        WP_BFG => BotInventory::BFG10K as i32,
        WP_GRAPPLING_HOOK => BotInventory::GRAPPLINGHOOK as i32,
        WP_NAILGUN => BotInventory::NAILGUN as i32,
        WP_PROX_LAUNCHER => BotInventory::PROXLAUNCHER as i32,
        WP_CHAINGUN => BotInventory::CHAINGUN as i32,
        _ => return None,
    };
    let ammo = match role {
        WP_GAUNTLET | WP_GRAPPLING_HOOK => None,
        WP_MACHINEGUN => Some(BotInventory::BULLETS as i32),
        WP_SHOTGUN => Some(BotInventory::SHELLS as i32),
        WP_GRENADE_LAUNCHER => Some(BotInventory::GRENADES as i32),
        WP_ROCKET_LAUNCHER => Some(BotInventory::ROCKETS as i32),
        WP_LIGHTNING => Some(BotInventory::LIGHTNINGAMMO as i32),
        WP_RAILGUN => Some(BotInventory::SLUGS as i32),
        WP_PLASMAGUN => Some(BotInventory::CELLS as i32),
        WP_BFG => Some(BotInventory::BFGAMMO as i32),
        WP_NAILGUN => Some(BotInventory::NAILS as i32),
        WP_PROX_LAUNCHER => Some(BotInventory::MINES as i32),
        WP_CHAINGUN => Some(BotInventory::BELT as i32),
        _ => return None,
    };
    Some(ProfileInventory { weapon, ammo })
}

/// The knowledge closure (`createBotArsenalKnowledge`): one
/// decision implementation consumes native and foreign source
/// facts through the same fuzzy profiles. Candidates refresh
/// from the library on every call.
pub struct BotArsenalKnowledge {
    candidates: Vec<BotWeaponKnowledge>,
    provider: Box<dyn FnMut(&mut BotLibrary, usize) -> Vec<BotWeaponKnowledge>>,
}

pub fn create_bot_arsenal_knowledge(
    provider: impl FnMut(&mut BotLibrary, usize) -> Vec<BotWeaponKnowledge> + 'static,
) -> BotArsenalKnowledge {
    BotArsenalKnowledge {
        candidates: Vec::new(),
        provider: Box::new(provider),
    }
}

use crate::behavior::q3::ai_state::BotState;
use crate::behavior::q3::library::BotLibrary;

impl BotArsenalKnowledge {
    fn refresh(&mut self, library: &mut BotLibrary, handle: usize) -> Vec<BotWeaponKnowledge> {
        self.candidates = (self.provider)(library, handle);
        self.candidates
            .iter()
            .map(|c| BotWeaponKnowledge {
                info: WeaponInfoStub {
                    damage: c.info.damage,
                    gravity: c.info.gravity,
                    damage_type: c.info.damage_type,
                    speed: c.info.speed,
                    projectile_count: c.info.projectile_count,
                    horizontal_spread: c.info.horizontal_spread,
                    vertical_spread: c.info.vertical_spread,
                    reload: c.info.reload,
                    weapon_inventory_index: c.info.weapon_inventory_index,
                    ammo_inventory_index: c.info.ammo_inventory_index,
                    ammo_amount: c.info.ammo_amount,
                    valid: c.info.valid,
                    number: c.info.number,
                },
                maximum_range: c.maximum_range,
                melee: c.melee,
                personality_role: c.personality_role,
                supply: c.supply.clone(),
            })
            .collect()
    }

    fn owned(state: &BotState, candidate: &BotWeaponKnowledge) -> bool {
        let index = match candidate.personality_role {
            None => candidate.info.weapon_inventory_index,
            Some(role) => match profile_inventory(role) {
                Some(p) => p.weapon as usize,
                None => return false,
            },
        };
        state.inventory.get(index).copied().unwrap_or(0) > 0
    }

    fn ammunition(state: &BotState, candidate: &BotWeaponKnowledge) -> i32 {
        match candidate.personality_role {
            None => {
                if candidate.info.ammo_amount == 0 {
                    999
                } else {
                    state
                        .inventory
                        .get(candidate.info.ammo_inventory_index)
                        .copied()
                        .unwrap_or(0)
                }
            }
            Some(role) => match profile_inventory(role) {
                None => 0,
                Some(p) => match p.ammo {
                    None => 999,
                    Some(index) => state.inventory.get(index as usize).copied().unwrap_or(0),
                },
            },
        }
    }

    /// Pickup utility of a previewed receipt set (`preview.weapons`
    /// as `(item, before, given)`, `preview.ammo` as `(item, given)`).
    pub fn pickup_utility(
        &mut self,
        library: &mut BotLibrary,
        handle: usize,
        accepted: bool,
        weapons: &[(i64, i32, i32)],
        ammo: &[(i64, i32)],
    ) -> f64 {
        if !accepted {
            return 0.0;
        }
        let candidates = self.refresh(library, handle);
        let supplies: Vec<&WeaponSupply> = candidates
            .iter()
            .filter(|c| c.info.valid)
            .filter_map(|c| c.supply.as_ref())
            .collect();
        let mut new_weapons: std::collections::HashSet<i64> = std::collections::HashSet::new();
        for (item, before, given) in weapons {
            if *before <= 0 && *given > 0 && supplies.iter().any(|s| s.weapon == *item) {
                new_weapons.insert(*item);
            }
        }
        let mut ammo_costs: std::collections::HashMap<i64, f64> = std::collections::HashMap::new();
        for supply in &supplies {
            if !supply.owned && !new_weapons.contains(&supply.weapon) {
                continue;
            }
            let Some(cost) = &supply.ammo else {
                continue;
            };
            if cost.per_shot <= 0.0 {
                continue;
            }
            let entry = ammo_costs.entry(cost.item).or_insert(f64::INFINITY);
            *entry = (*entry).min(cost.per_shot);
        }
        let mut ammo_given: std::collections::HashMap<i64, i32> = std::collections::HashMap::new();
        for (item, given) in ammo {
            if *given > 0 {
                *ammo_given.entry(*item).or_insert(0) += *given;
            }
        }
        let mut utility = new_weapons.len() as f64 * 100.0;
        for (item, given) in &ammo_given {
            if let Some(cost) = ammo_costs.get(item) {
                utility += *given as f64 / cost;
            }
        }
        utility
    }

    /// `weaponInfo` port: refresh, then the ballistics of the
    /// candidate carrying `weapon`, if any.
    pub fn weapon_info(
        &mut self,
        library: &mut BotLibrary,
        handle: usize,
        weapon: i32,
    ) -> Option<WeaponInfoStub> {
        self.refresh(library, handle);
        self.candidates
            .iter()
            .find(|c| c.info.number == weapon)
            .map(|c| {
                let info = &c.info;
                WeaponInfoStub {
                    damage: info.damage,
                    gravity: info.gravity,
                    damage_type: info.damage_type,
                    speed: info.speed,
                    projectile_count: info.projectile_count,
                    horizontal_spread: info.horizontal_spread,
                    vertical_spread: info.vertical_spread,
                    reload: info.reload,
                    weapon_inventory_index: info.weapon_inventory_index,
                    ammo_inventory_index: info.ammo_inventory_index,
                    ammo_amount: info.ammo_amount,
                    valid: info.valid,
                    number: info.number,
                }
            })
    }

    pub fn tactics_for(&self, weapon: i32) -> BotWeaponTactics {
        weapon_tactics(self.candidates.iter().find(|c| c.info.number == weapon))
    }

    /// First owned, ammo-fed, non-melee hitscan candidate in
    /// fixed preference order.
    pub fn activation_weapon(&mut self, library: &mut BotLibrary, state: &BotState) -> i32 {
        let handle = state.ws as usize;
        let candidates = self.refresh(library, handle);
        let available: Vec<&BotWeaponKnowledge> = candidates
            .iter()
            .filter(|candidate| {
                candidate.info.valid
                    && !candidate.melee
                    && candidate.info.gravity == 0.0
                    && Self::owned(state, candidate)
                    && (match candidate.personality_role {
                        None => Self::ammunition(state, candidate) >= candidate.info.ammo_amount,
                        Some(_) => Self::ammunition(state, candidate) > 0,
                    })
            })
            .collect();
        let mut order = vec![WP_MACHINEGUN, WP_SHOTGUN, WP_PLASMAGUN, WP_LIGHTNING];
        if state.product == "missionpack" {
            order.push(WP_CHAINGUN);
            order.push(WP_NAILGUN);
        }
        order.extend([WP_RAILGUN, WP_ROCKET_LAUNCHER, WP_BFG]);
        for role in order {
            if let Some(candidate) = available.iter().find(|c| personality_role(c) == role) {
                return candidate.info.number;
            }
        }
        -1
    }

    pub fn choose_weapon(&mut self, library: &mut BotLibrary, state: &BotState) -> i32 {
        use crate::behavior::library::weights::WeightInventory;
        let handle = state.ws as usize;
        let candidates = self.refresh(library, handle);
        let mut best_weight = 0.0f64;
        let mut best_weapon = 0;
        let mut best_role: Option<i32> = None;
        let mut best_rate = 0.0f64;
        for candidate in &candidates {
            let role = personality_role(candidate);
            if candidate.personality_role.is_some() {
                if let Some(weight) = library.weapons.evaluate_fight_weapon(
                    handle,
                    role,
                    &WeightInventory::List(&state.inventory),
                ) {
                    Self::consider(
                        candidate,
                        role,
                        weight,
                        &mut best_weight,
                        &mut best_weapon,
                        &mut best_role,
                        &mut best_rate,
                    );
                }
                continue;
            }
            if !Self::owned(state, candidate)
                || Self::ammunition(state, candidate) < candidate.info.ammo_amount
            {
                continue;
            }
            let distance = ((state.inventory[BotInventory::ENEMY_HORIZONTAL_DIST as usize] as f64)
                .powi(2)
                + (state.inventory[BotInventory::ENEMY_HEIGHT as usize] as f64).powi(2))
            .sqrt();
            if let Some(maximum) = candidate.maximum_range {
                if distance > maximum {
                    continue;
                }
            }
            let Some(profile) = profile_inventory(role) else {
                continue;
            };
            let mut projected = state.inventory.clone();
            projected[profile.weapon as usize] = 1;
            if let Some(ammo) = profile.ammo {
                projected[ammo as usize] = Self::ammunition(state, candidate);
            }
            if let Some(weight) = library.weapons.evaluate_fight_weapon(
                handle,
                role,
                &WeightInventory::List(&projected),
            ) {
                Self::consider(
                    candidate,
                    role,
                    weight,
                    &mut best_weight,
                    &mut best_weapon,
                    &mut best_role,
                    &mut best_rate,
                );
            }
        }
        if best_weapon == 0 {
            let fallback = candidates
                .iter()
                .find(|c| c.info.valid && c.melee && Self::owned(state, c))
                .or_else(|| {
                    candidates.iter().find(|c| {
                        c.info.valid
                            && Self::owned(state, c)
                            && Self::ammunition(state, c) >= c.info.ammo_amount
                    })
                })
                .or_else(|| candidates.iter().find(|c| c.info.valid));
            if let Some(candidate) = fallback {
                best_weapon = candidate.info.number;
            }
        }
        best_weapon
    }

    fn consider(
        candidate: &BotWeaponKnowledge,
        role: i32,
        weight: f64,
        best_weight: &mut f64,
        best_weapon: &mut i32,
        best_role: &mut Option<i32>,
        best_rate: &mut f64,
    ) {
        if weight.is_nan() {
            return;
        }
        let info = &candidate.info;
        let rate = if info.reload > 0.0 {
            (info.damage * info.projectile_count as f64) / info.reload
        } else {
            0.0
        };
        if weight > *best_weight
            || (weight > 0.0
                && weight == *best_weight
                && *best_role == Some(role)
                && rate > *best_rate)
        {
            *best_weight = weight;
            *best_weapon = info.number;
            *best_role = Some(role);
            *best_rate = rate;
        }
    }

    pub fn aggression(&self, state: &BotState) -> i32 {
        let current = self
            .candidates
            .iter()
            .find(|c| c.info.number == state.weapon_num);
        if state.inventory[BotInventory::QUAD as usize] != 0
            && (current.map(|c| c.melee) != Some(true)
                || state.inventory[BotInventory::ENEMY_HORIZONTAL_DIST as usize] < 80)
        {
            return 70;
        }
        let health = state.inventory[BotInventory::HEALTH as usize];
        let armor = state.inventory[BotInventory::ARMOR as usize];
        if state.inventory[BotInventory::ENEMY_HEIGHT as usize] > 200
            || health < 60
            || (health < 80 && armor < 40)
        {
            return 0;
        }
        for (role, minimum, value) in AGGRESSION_PROFILES {
            if self.candidates.iter().any(|c| {
                personality_role(c) == role
                    && Self::owned(state, c)
                    && Self::ammunition(state, c) > minimum
            }) {
                return value;
            }
        }
        0
    }
}

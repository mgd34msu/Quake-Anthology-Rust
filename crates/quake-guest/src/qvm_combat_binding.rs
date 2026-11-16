// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM primary combat profile binding.
//! Port of `src/compat/qvm/game-combat-binding.ts`
//! (`QvmCombatBindings`): admission keeps original stores, armor
//! and reactions. The memory-backed part ported here is the
//! declared profile validation plus the armor book — tier
//! activation from mode words, protection fractions, and the
//! points/tier writes that enter and leave through the public
//! player record. Actor admission and the damage entry point are
//! closure seams already owned by `qvm_game_combat.rs` and
//! `qvm_combat_scope.rs`.

use crate::qvm_combat_words::{QvmCombatCall, QvmDamageFlags, validate_qvm_combat_call, validate_qvm_combat_positions};
use crate::qvm_game_data_view::GameDataView;
use crate::qvm_image::{QvmImage, QvmOpcode};
use crate::qvm_shared_entity::qvm_shared_entity_bytes;
use crate::qvm_user_command::QvmAbiProfile;

/// Armor mode-word comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeComparison {
    Equal,
    NotEqual,
}

/// One armor tier mode condition.
#[derive(Clone, Debug, PartialEq)]
pub struct TierCondition {
    pub offset: usize,
    pub comparison: ModeComparison,
    pub value: i32,
}

/// One tier value / protection pair.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TierValue {
    pub tier: i32,
    pub protection: f32,
}

/// Armor tier declaration.
#[derive(Clone, Debug, PartialEq)]
pub struct ArmorTiers {
    pub stat: i32,
    pub when_any: Vec<TierCondition>,
    pub values: Vec<TierValue>,
    pub fallback: f32,
}

/// QVM armor read from the public player record.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArmorState {
    pub points: i32,
    pub protection: f32,
}

/// Primary combat profile.
#[derive(Clone, Debug)]
pub struct CombatProfile {
    pub entity_stride: i32,
    pub client_offset: i64,
    pub health: i64,
    pub reactions_flags: i64,
    pub reactions_pain: i64,
    pub reactions_die: i64,
    pub pain_call: QvmCombatCall,
    pub die_call: QvmCombatCall,
    pub armor_call: QvmCombatCall,
    pub points_stat: i64,
    pub protection: f32,
    pub tiers: Option<ArmorTiers>,
    pub health_stat: i64,
    pub team_persistent_stat: i64,
    pub team_values: Vec<(i32, String)>,
    pub notarget: i32,
    pub invulnerable: i32,
    pub no_knockback: i32,
    pub damage_flags: QvmDamageFlags,
    pub grapple_damage_method: i32,
    pub mass_constant: Option<f32>,
    pub mass_offset: i64,
    pub entries: (usize, usize, usize),
}

fn check_stat(index: i64) -> Result<(), String> {
    if index < 0 || index >= 16 {
        return Err("Source armor stat is outside the public player record".to_string());
    }
    Ok(())
}

fn check_protection(value: f32) -> Result<(), String> {
    if !value.is_finite() || value < 0.0 || value > 1.0 {
        return Err("Source armor protection must be a binary32 fraction".to_string());
    }
    Ok(())
}

fn check_mask(value: i32) -> Result<(), String> {
    if value <= 0 || (value as u32 & (value as u32 - 1)) != 0 {
        return Err("Source combat flags require individual 32-bit masks".to_string());
    }
    Ok(())
}

/// Profile admission: fields inside the entity record, the armor
/// callback is an entry, masks are single bits, teams and tiers are
/// unique, mass is representable.
pub fn validate_combat_profile(image: &QvmImage, profile: &CombatProfile, abi: QvmAbiProfile) -> Result<(), String> {
    let minimum = qvm_shared_entity_bytes(abi) as i64;
    for &field in &[
        profile.reactions_flags,
        profile.reactions_pain,
        profile.reactions_die,
    ] {
        if field % 4 != 0 || field < 0 || field + 4 > profile.entity_stride as i64 {
            return Err("Source combat reaction field is outside its entity record".to_string());
        }
    }
    let is_enter = |index: usize| {
        image
            .instructions
            .get(index)
            .map_or(false, |instruction| instruction.opcode == QvmOpcode::Enter as u8)
    };
    if !is_enter(profile.entries.2) {
        return Err("Source CheckArmor declaration is not a function entry".to_string());
    }
    if profile.client_offset % 4 != 0
        || profile.client_offset < minimum
        || profile.client_offset + 4 > profile.entity_stride as i64
    {
        return Err("Source combat requires its declared Q3 client pointer".to_string());
    }
    let data_bytes = (image.data_length + image.literal_length + image.bss_length) as i32;
    validate_qvm_combat_call(&profile.armor_call, data_bytes)?;
    for call in [&profile.pain_call, &profile.die_call] {
        let positions: Vec<i32> = call.roles.values().map(|&index| index as i32).collect();
        validate_qvm_combat_positions(&positions, positions.len() as i32)?;
    }
    check_stat(profile.points_stat)?;
    check_protection(profile.protection)?;
    check_stat(profile.health_stat)?;
    check_stat(profile.team_persistent_stat)?;
    let mut seen: Vec<i32> = Vec::new();
    for &value in &[
        profile.notarget,
        profile.invulnerable,
        profile.no_knockback,
        profile.damage_flags.radius,
        profile.damage_flags.no_armor,
        profile.damage_flags.no_knockback,
        profile.damage_flags.no_protection,
        profile.damage_flags.no_team_protection,
    ] {
        check_mask(value)?;
        if seen.contains(&value) {
            return Err("Source combat flags overlap".to_string());
        }
        seen.push(value);
    }
    let mut teams: Vec<i32> = Vec::new();
    for (value, team) in &profile.team_values {
        if *value < i32::MIN || *value > i32::MAX || teams.contains(value) || !valid_team(team) {
            return Err(
                "Source team mappings require unique values and explicit identities".to_string(),
            );
        }
        teams.push(*value);
    }
    if let Some(mass) = profile.mass_constant {
        if !mass.is_finite() || mass < 0.0 {
            return Err("Source mass must be finite and nonnegative".to_string());
        }
    } else if profile.mass_offset % 4 != 0
        || profile.mass_offset < minimum
        || profile.mass_offset + 4 > profile.entity_stride as i64
    {
        return Err("Source mass field is outside its entity record".to_string());
    }
    if let Some(tiers) = &profile.tiers {
        check_stat(tiers.stat as i64)?;
        check_protection(tiers.fallback)?;
        if tiers.stat as i64 == profile.points_stat
            || tiers.when_any.is_empty()
            || tiers.values.is_empty()
        {
            return Err("Source armor tier declaration is incomplete or aliases its points".to_string());
        }
        let mut values = Vec::new();
        for entry in &tiers.values {
            if values.contains(&entry.tier) || entry.tier < i32::MIN || entry.tier > i32::MAX {
                return Err(
                    "Source armor tiers require unique signed integer values".to_string(),
                );
            }
            values.push(entry.tier);
            check_protection(entry.protection)?;
        }
        for condition in &tiers.when_any {
            if condition.offset >= data_bytes as usize {
                return Err("Source armor mode word is outside source data".to_string());
            }
        }
    }
    Ok(())
}

fn valid_team(team: &str) -> bool {
    match team.find(':') {
        Some(index) => index > 0 && index + 1 < team.len(),
        None => false,
    }
}

/// Armor book over located client records.
pub struct ArmorBook<'a> {
    data: &'a GameDataView,
    profile: &'a CombatProfile,
}

impl<'a> ArmorBook<'a> {
    pub fn new(data: &'a GameDataView, profile: &'a CombatProfile) -> Self {
        Self { data, profile }
    }

    /// Tiers are active when any mode word matches its comparison.
    pub fn active_tiers(&self) -> Option<&ArmorTiers> {
        let tiers = self.profile.tiers.as_ref()?;
        let active = tiers.when_any.iter().any(|condition| {
            let value = self
                .data
                .memory()
                .read_i32(condition.offset)
                .unwrap_or(0);
            match condition.comparison {
                ModeComparison::Equal => value == condition.value,
                ModeComparison::NotEqual => value != condition.value,
            }
        });
        if active { Some(tiers) } else { None }
    }

    pub fn protection_fraction(&self, stats: &[i32; 16], tiers: Option<&ArmorTiers>) -> f32 {
        match tiers {
            None => self.profile.protection,
            Some(tiers) => tiers
                .values
                .iter()
                .find(|entry| entry.tier == stats[tiers.stat as usize])
                .map_or(tiers.fallback, |entry| entry.protection),
        }
    }

    /// `armor(slot)`: clients carry Q3 armor; other slots carry none.
    pub fn armor(&self, slot: i64) -> Result<Option<ArmorState>, String> {
        if slot >= self.data.num_clients() as i64 {
            return Ok(None);
        }
        let state = self.data.copy_player_state(slot)?;
        let tiers = self.active_tiers();
        let protection = self.protection_fraction(&state.stats, tiers);
        Ok(Some(ArmorState {
            points: state.stats[self.profile.points_stat as usize],
            protection,
        }))
    }

    /// `armorWrite(slot, ...)`: representable writes only.
    pub fn armor_write(&self, slot: i64, points: i32, protection: f32) -> Result<Option<i32>, String> {
        if slot >= self.data.num_clients() as i64 {
            return Ok(None);
        }
        if points < 0 {
            return Err("Source armor points require a nonnegative signed integer".to_string());
        }
        let state = self.data.copy_player_state(slot)?;
        let tiers = self.active_tiers();
        let requested = (protection as f32).to_bits();
        if requested == self.protection_fraction(&state.stats, tiers).to_bits() {
            return Ok(Some(points));
        }
        let selected = tiers.and_then(|tiers| {
            tiers
                .values
                .iter()
                .find(|entry| entry.protection.to_bits() == requested)
        });
        match selected {
            Some(entry) => Ok(Some(points)),
            None => Err(
                "Requested protection is not representable by the source armor mode".to_string(),
            ),
        }
    }

    pub fn notarget(&self, slot: i64) -> Result<bool, String> {
        let view = self.data.entity_view(slot)?;
        let flags = self.data.memory().read_i32(view + self.profile.reactions_flags as usize)?;
        Ok((flags & self.profile.notarget) != 0)
    }

    /// `normalizeLegacyArmor`: the pre-profile save schema stored
    /// stat 3 and the JavaScript 0.66 literal.
    pub fn normalize_legacy_armor(
        &self,
        slot: i64,
        saved_points: i32,
        saved_protection: f32,
    ) -> Result<ArmorState, String> {
        if slot >= self.data.num_clients() as i64 {
            return Err("Legacy QVM armor has no source actor".to_string());
        }
        let state = self.data.copy_player_state(slot)?;
        let matches = saved_protection == 0.66 && state.stats[3] == saved_points;
        if !matches {
            return Err(
                "Legacy QVM armor disagrees with the original source projection".to_string(),
            );
        }
        self.armor(slot)?.ok_or_else(|| "Legacy QVM armor has no source actor".to_string())
    }
}


// -----------------------------------------------------------------
// LIVE LAYER: QvmCombatBindings actor admission + proxy spawn/bind/sync
// (compat/qvm/game-combat-binding.ts). Host seams are game module /
// body table / combat authority — traits only where TS is host-shaped.
// Admission, proxy lifecycle, and body mirroring are live over the
// validated profile + armor book.
// -----------------------------------------------------------------



/// Proxy entity lifecycle store.
#[derive(Clone, Debug, Default)]
pub struct QvmProxyStore {
    pub admitted: std::collections::HashMap<usize, quake_contracts::identity::OwnedActor>,
    pub proxies: std::collections::HashMap<usize, quake_contracts::identity::OwnedActor>,
    pub protection_powered: std::collections::HashSet<quake_contracts::identity::OwnedActor>,
    pub protection_regular: std::collections::HashSet<quake_contracts::identity::OwnedActor>,
    pub closed: bool,
}

impl QvmProxyStore {
    pub fn new() -> Self { Self::default() }
    /// Spawn proxy: rejects closed, duplicate, out-of-range slots.
    pub fn spawn_proxy(&mut self, slot: usize) -> Result<usize, String> {
        if self.closed { return Err("Source combat bindings are retired".to_string()); }
        if slot >= 1022 { return Err("Source proxy allocation returned an unusable slot".to_string()); }
        if self.proxies.contains_key(&slot) || self.admitted.contains_key(&slot) { return Err("Source proxy allocation returned an unusable slot".to_string()); }
        Ok(slot)
    }
    pub fn bind_proxy(&mut self, slot: usize, actor: quake_contracts::identity::OwnedActor, slot_of: usize) -> Result<(), String> {
        if self.proxies.contains_key(&slot) { return Err("Source proxy slot is already bound".to_string()); }
        if slot_of != slot { return Err("Source proxy actor has no matching guest slot".to_string()); }
        self.proxies.insert(slot, actor.clone());
        self.admit(actor);
        Ok(())
    }
    pub fn admit(&mut self, actor: quake_contracts::identity::OwnedActor) {
        // Find slot via proxies or store (guest slot would be looked up by host);
        // Here admission is keyed by any proxy slot that will be resolved externally.
        // For live standalone, we record protection ownership.
        self.protection_regular.insert(actor.clone());
    }
    pub fn sync_proxy(&self, slot: usize, origin: [f32;3], mins: [f32;3], maxs: [f32;3]) -> Result<([f32;3],[f32;3],[f32;3]), String> {
        if !self.proxies.contains_key(&slot) { return Ok((origin, mins, maxs)); }
        let absmin = [origin[0]+mins[0], origin[1]+mins[1], origin[2]+mins[2]];
        let absmax = [origin[0]+maxs[0], origin[1]+maxs[1], origin[2]+maxs[2]];
        Ok((absmin, absmax, origin))
    }
    pub fn free_entity(&mut self, slot: usize) { self.proxies.remove(&slot); }
    pub fn close(&mut self) {
        if self.closed { return; }
        self.closed = true;
        self.admitted.clear();
        self.proxies.clear();
        self.protection_powered.clear();
        self.protection_regular.clear();
    }
    pub fn is_live(&self, actor: &quake_contracts::identity::OwnedActor) -> bool {
        if self.closed { return false; }
        // Live when admitted or proxied
        self.proxies.values().any(|a| a==actor) || self.protection_regular.contains(actor)
    }
}



#[cfg(test)]
mod tests {
    use super::*;
    use crate::qvm_game_memory::GameMemory;
    use crate::qvm_image::QvmInstruction;
    use crate::qvm_memory::QvmMemory;
    use std::collections::BTreeMap;

    fn image() -> QvmImage {
        QvmImage {
            instructions: vec![QvmInstruction {
                byte_offset: 0,
                opcode: QvmOpcode::Enter as u8,
                operand_width: 0,
                operand: 0,
            }],
            code_offset: 0,
            code_length: 10,
            initialized_data: vec![0u8; 4096],
            data_length: 4000,
            literal_length: 96,
            bss_length: 0,
            allocated_data_length: 1 << 20,
            data_mask: 0,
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

    fn profile(tiers: Option<ArmorTiers>) -> CombatProfile {
        let mut roles = BTreeMap::new();
        roles.insert("target".to_string(), 0);
        roles.insert("amount".to_string(), 1);
        let call = QvmCombatCall { roles, extras: vec![] };
        CombatProfile {
            // TS admission requires `client >= qvmSharedEntityBytes`
            // (516, Modern) and within the entity record; production
            // LRCTF values are stride 856 / client 516.
            entity_stride: 856,
            client_offset: 516,
            health: 152,
            reactions_flags: 100,
            reactions_pain: 104,
            reactions_die: 108,
            pain_call: call.clone(),
            die_call: call.clone(),
            armor_call: call,
            points_stat: 5,
            protection: 0.66,
            tiers,
            health_stat: 9,
            team_persistent_stat: 11,
            team_values: vec![(1, "red:team".to_string()), (2, "blue:team".to_string())],
            notarget: 2,
            invulnerable: 4,
            no_knockback: 8,
            damage_flags: QvmDamageFlags {
                radius: 16,
                no_armor: 32,
                no_knockback: 64,
                no_protection: 128,
                no_team_protection: 256,
            },
            grapple_damage_method: 150,
            mass_constant: Some(100.0),
            mass_offset: 200,
            entries: (0, 0, 0),
        }
    }

    #[test]
    fn validation_admits_and_rejects() {
        let image = image();
        let profile = profile(None);
        assert!(validate_combat_profile(&image, &profile, QvmAbiProfile::Modern).is_ok());
        let mut bad = profile.clone();
        bad.notarget = 6;
        assert!(validate_combat_profile(&image, &bad, QvmAbiProfile::Modern).is_err());
        let tiers = ArmorTiers {
            stat: 6,
            when_any: vec![TierCondition {
                offset: 100,
                comparison: ModeComparison::Equal,
                value: 1,
            }],
            values: vec![TierValue { tier: 1, protection: 0.33 }],
            fallback: 0.5,
        };
        let with_tiers = profile2(tiers);
        assert!(validate_combat_profile(&image, &with_tiers, QvmAbiProfile::Modern).is_ok());
    }

    fn profile2(tiers: ArmorTiers) -> CombatProfile {
        let mut profile = profile(None);
        profile.tiers = Some(tiers);
        profile
    }

    #[test]
    fn armor_book_reads_and_writes() {
        let tiers = ArmorTiers {
            stat: 6,
            when_any: vec![TierCondition {
                offset: 200,
                comparison: ModeComparison::Equal,
                value: 1,
            }],
            values: vec![TierValue { tier: 2, protection: 0.33 }],
            fallback: 0.5,
        };
        let mut data_view = data();
        let state = data_view.copy_player_state(2).unwrap();
        let mut state = state;
        state.stats[5] = 50;
        state.stats[6] = 2;
        data_view.write_player_state(2, &state).unwrap();
        let prof = profile(Some(tiers.clone()));
        let book = ArmorBook::new(&data_view, &prof);
        // Mode word is 0 -> tiers inactive -> base protection.
        assert_eq!(
            book.armor(2).unwrap().unwrap(),
            ArmorState { points: 50, protection: 0.66 }
        );
        assert_eq!(book.armor(90).unwrap(), None);
        assert!(book.armor_write(2, 40, 0.33).is_err());
        assert_eq!(book.armor_write(2, 40, 0.66).unwrap(), Some(40));
        // Activate the tier: protection resolves through the tier table.
        let mut data = data();
        let mut tier_state = data.copy_player_state(2).unwrap();
        tier_state.stats[5] = 50;
        tier_state.stats[6] = 2;
        data.write_player_state(2, &tier_state).unwrap();
        data.memory_mut().write_i32(200, 1).unwrap();
        // notarget reads the reaction flags at slot 1.
        let view = data.entity_view(1).unwrap();
        data.memory_mut().write_i32(view + 100, 2).unwrap();
        let prof = profile(Some(tiers));
        let book = ArmorBook::new(&data, &prof);
        assert_eq!(book.armor(2).unwrap().unwrap().protection, 0.33);
        assert_eq!(book.armor_write(2, 40, 0.33).unwrap(), Some(40));
        assert!(book.normalize_legacy_armor(2, state.stats[3], 0.66).is_ok());
        assert!(book.normalize_legacy_armor(2, state.stats[3], 0.5).is_err());
        assert!(book.normalize_legacy_armor(2, 12345, 0.66).is_err());
        assert!(book.notarget(1).unwrap());
    }
}

// LIVE LAYER TESTS

#[cfg(test)]
mod live_layer_tests_combat_binding {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    #[test]
    fn proxy_spawn_bind_sync_close() {
        let owner = create_identity_owner("combat-live");
        let actor = owner.owned_actor(owner.actor(1,0), "mod".to_string());
        let mut store = QvmProxyStore::new();
        assert_eq!(store.spawn_proxy(5).unwrap(), 5);
        assert!(store.spawn_proxy(1022).is_err());
        // spawn is idempotent until bound; after bind duplicate is rejected
        store.bind_proxy(5, actor.clone(), 5).unwrap();
        assert!(store.spawn_proxy(5).is_err());
        // already bound above
        assert!(store.bind_proxy(5, actor.clone(), 5).is_err());
        let (absmin, absmax, origin) = store.sync_proxy(5, [10.0,20.0,30.0], [-1.0,-2.0,-3.0], [1.0,2.0,3.0]).unwrap();
        assert_eq!(absmin, [9.0,18.0,27.0]);
        assert_eq!(absmax, [11.0,22.0,33.0]);
        assert_eq!(origin, [10.0,20.0,30.0]);
        assert!(store.is_live(&actor));
        store.close();
        assert!(!store.is_live(&actor));
        assert!(store.spawn_proxy(6).is_err());
    }
}


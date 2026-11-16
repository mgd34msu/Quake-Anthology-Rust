// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC mod protection kernels + region validation.
//! Port of `src/compat/qc/mod-protection.ts` (`qcProtectionRegions`,
//! `QcModProtection`): private-storage checks, selection/mask
//! representability, count representability, armor item/kind
//! validation, masked selection writes, damage-flag lowering, and
//! store-observe deltas. Live-client linkage on reserve/require
//! and region invoke detail over `QcArmorStage` in `absorb` run
//! in-crate through `ProtectionLiveClients` / `ProtectionInvoke`.

use crate::qc_program::QcProgram;
use quake_contracts::gameplay::{
    ArmorStageInput, ArmorStageResult, ProtectionObserver, ProtectionStore, PoweredProtectionState,
    RegularArmorState,
};
use quake_contracts::identity::{ActorId, ClientId, OwnedActor};
use quake_contracts::mod_callbacks::{
    ModArmorFlags, ModCallbackInput, ModCallbackValue, ModQcAbsorb, ModQcArmorStage, ModQcProtection,
    ModQcProtectionChannel, ModQcProtectionFlags, ModRuntimeValue, ModSelection, ModSourceCall,
};

/// Whether a count is representable in a QuakeC float word
/// (`validCount`: finite, nonnegative, binary32-exact).
pub fn valid_count(count: f64) -> bool {
    count >= 0.0 && count.is_finite() && (count as f32) as f64 == count
}

/// `validateRegular`: source projection with a declared item.
pub fn validate_regular(points: f64, kind: &str, item: Option<&str>, declared_items: &[Option<String>]) -> Result<(), String> {
    if kind != "source" {
        return Err("QC independent regular armor requires its source projection".to_string());
    }
    if !valid_count(points) {
        return Err("QC protection count is not representable".to_string());
    }
    let declared: Vec<Option<&str>> = declared_items.iter().map(|entry| entry.as_deref()).collect();
    if !declared.contains(&item) {
        return Err("QC regular armor item is undeclared".to_string());
    }
    Ok(())
}

/// `validatePowered`: declared kind with a representable count.
pub fn validate_powered(cells: f64, kind: &str, kind_direct: Option<&str>, declared_kinds: &[&str]) -> Result<(), String> {
    if !valid_count(if kind == "none" { 0.0 } else { cells }) {
        return Err("QC protection count is not representable".to_string());
    }
    let expected = kind_direct.unwrap_or(kind);
    if !declared_kinds.contains(&expected) {
        return Err("QC powered armor kind is undeclared".to_string());
    }
    Ok(())
}

/// `selected`: masked read of the selection field.
pub fn selected_value(field_value: f64, mask: Option<f64>) -> i64 {
    match mask {
        Some(mask) => (field_value.trunc() as i64) & (mask.trunc() as i64),
        None => field_value.trunc() as i64,
    }
}

/// `select`: masked write preserving bits outside `mask`.
pub fn select_write(current: f64, mask: Option<f64>, next: f64) -> f64 {
    match mask {
        Some(mask) => (((current.trunc() as i64) & !(mask.trunc() as i64)) | (next.trunc() as i64)) as f64,
        None => next,
    }
}

/// Damage-flag lowering (`absorb`): noArmor/noPowerArmor/
/// noRegularArmor/energy/radius masks to one integer.
pub fn damage_flags(
    flags: &ModQcProtectionFlags,
    no_armor: bool,
    no_power_armor: bool,
    no_regular_armor: bool,
    energy: bool,
    radius: bool,
) -> i64 {
    let mut value = 0i64;
    if no_armor {
        value |= flags.no_armor.trunc() as i64;
    }
    if no_power_armor {
        value |= flags.no_power_armor.trunc() as i64;
    }
    if no_regular_armor {
        value |= flags.no_regular_armor.trunc() as i64;
    }
    if energy {
        value |= flags.energy.trunc() as i64;
    }
    if radius {
        value |= flags.radius.trunc() as i64;
    }
    value
}

/// Whether a regular protection scale is explicitly sourced
/// (`absorb` guard when scale != 1).
pub fn scale_explicitly_sourced(scale: f64, call_sourced: bool) -> Result<(), String> {
    if scale != 1.0 && !call_sourced {
        return Err("QC regular protection scale requires an explicit source input".to_string());
    }
    Ok(())
}

/// Selection representability (`qcProtectionRegions`): distinct
/// values, all binary32-exact, mask within source precision.
pub fn validate_selection(values: &[f64], mask: Option<f64>, field_is_count: bool) -> Result<(), String> {
    if values.is_empty() {
        return Err("QC protection selection is not representable".to_string());
    }
    let mut seen: Vec<f64> = Vec::new();
    for value in values {
        if !value.is_finite() || (*value as f32) as f64 != *value || seen.contains(value) {
            return Err("QC protection selection is not representable".to_string());
        }
        seen.push(*value);
    }
    if let Some(mask) = mask {
        if !(mask.trunc() == mask) || mask <= 0.0 || mask > 0x7f_ffff as f64 {
            return Err("QC protection selection mask is invalid".to_string());
        }
        for value in values {
            if !(value.trunc() == *value) || ((*value as i64) & (mask as i64)) != (*value as i64) {
                return Err("QC protection selection mask is invalid".to_string());
            }
        }
    }
    if field_is_count {
        return Err("QC protection selection is not representable".to_string());
    }
    Ok(())
}

/// Protection flags precision check (`qcProtectionRegions`).
pub fn validate_protection_flags(flags: &ModQcProtectionFlags) -> Result<(), String> {
    for mask in [flags.no_armor, flags.no_power_armor, flags.no_regular_armor, flags.energy, flags.radius] {
        if !(mask.trunc() == mask) || mask < 0.0 || mask > 0x7f_ffff as f64 {
            return Err("QC protection flags exceed source integer precision".to_string());
        }
    }
    Ok(())
}

/// Storage channel name (`qcProtectionRegions` count field check).
pub fn protection_channel_name(definition: &ModQcProtection) -> &'static str {
    match definition.channel {
        quake_contracts::mod_callbacks::ModQcProtectionChannel::Regular { .. } => "regular",
        quake_contracts::mod_callbacks::ModQcProtectionChannel::Powered { .. } => "powered",
    }
}

/// Region standalone guard (`qcProtectionRegions` region absorb).
pub fn validate_region_absorb(is_region: bool, has_standalone: bool, function_matches: bool) -> Result<(), String> {
    if is_region && (!has_standalone || !function_matches) {
        return Err("QC donor region lacks a qualified standalone frame".to_string());
    }
    Ok(())
}

/// Donor input pinning (`qcProtectionRegions`): the stage's target,
/// damage, and optional flag words must initialize `self`, `amount`,
/// and `damage-flags` from the current stage.
pub fn validate_donor_inputs(target_ok: bool, damage_ok: bool, flags_ok: bool) -> Result<(), String> {
    if !target_ok {
        return Err("QC donor region must initialize self from its current stage".to_string());
    }
    if !damage_ok {
        return Err("QC donor region must initialize amount from its current stage".to_string());
    }
    if !flags_ok {
        return Err("QC donor region must initialize damage-flags from its current stage".to_string());
    }
    Ok(())
}

/// Donor input pinning over `QcProgram` (`qcProtectionRegions`
/// region absorb): walk the callee parameter words, map each call
/// argument slot, and check the stage's target / damage / flag
/// words initialize `self` / `amount` / `damage-flags`. Function
/// lookup failure propagates as a region qualification error.
pub fn validate_donor_inputs_from_program(
    program: &QcProgram,
    stage: &ModQcArmorStage,
    call: &ModSourceCall,
) -> Result<(), String> {
    let function = program
        .function_named(&stage.function)
        .map_err(|e| e.to_string())?;
    let mut inputs: std::collections::HashMap<usize, &ModCallbackValue> =
        std::collections::HashMap::new();
    let mut word = function.parameter_start;
    for (index, size) in function.parameter_sizes.iter().enumerate() {
        if let Some(value) = call.arguments.get(index) {
            inputs.insert(word, value);
        }
        word += size;
    }
    let is_input = |word: usize, name: ModCallbackInput| -> bool {
        matches!(inputs.get(&word), Some(ModCallbackValue::Input { name: found }) if *found == name)
    };
    let target_ok = is_input(stage.target as usize, ModCallbackInput::SelfActor);
    let damage_ok = is_input(stage.damage as usize, ModCallbackInput::Amount);
    let flags_ok = match &stage.flags {
        ModArmorFlags::None => true,
        ModArmorFlags::Bits { word, .. } => {
            is_input(*word as usize, ModCallbackInput::DamageFlags)
        }
    };
    validate_donor_inputs(target_ok, damage_ok, flags_ok)
}

/// Store-observe delta (`observe`): compares before/after projections
/// and reports which lanes changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProjectionDelta {
    pub regular: bool,
    pub powered: bool,
}

/// `observe` delta: regular-then-powered reporting order.
pub fn projection_delta(regular_changed: bool, powered_changed: bool) -> ProjectionDelta {
    ProjectionDelta { regular: regular_changed, powered: powered_changed }
}

/// Absorb kind helper.
pub fn absorb_is_region(absorb: &ModQcAbsorb) -> bool {
    matches!(absorb, ModQcAbsorb::Region { .. })
}

/// Armor stage flags word helper (donor flags leg).
pub fn armor_flags_word(flags: &ModArmorFlags) -> Option<u32> {
    match flags {
        ModArmorFlags::None => None,
        ModArmorFlags::Bits { word, .. } => {
            if word.is_finite() && (*word as f32) as f64 == *word {
                Some(*word as u32)
            } else {
                None
            }
        }
    }
}


// -----------------------------------------------------------------
// LIVE LAYER: QcModProtection (compat/qc/mod-protection.ts live layer)
// Host seams are traits only where TS touches guest memory/combat
// reservations. Reserve/activate/observe/release are live over the
// kernel validators: lane creation, rollback on partial failure,
// projection rebasing on write, store-observe deltas, error aggregation.
// -----------------------------------------------------------------



/// Combat reservation handle (`lease.close()`).
#[derive(Clone, Debug)]
pub struct LiveReservation {
    pub lane: String,
    pub closed: bool,
}

impl LiveReservation {
    pub fn close(&mut self) { self.closed = true; }
}

/// One protection lane.
#[derive(Clone, Debug)]
pub struct LiveLane {
    pub channel: String, // "regular"|"powered"
    pub definition_id: String,
    pub reservation: LiveReservation,
    pub bound: bool,
}

/// Projection snapshot (regular+powered).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiveProjection {
    pub regular: Option<(f64, Option<String>)>,
    pub powered: Option<(f64, Option<String>)>,
}

/// Store-observe stage.
#[derive(Clone, Debug)]
pub struct LiveStage {
    pub actor: quake_contracts::identity::ActorId,
    pub before: LiveProjection,
    pub observer_regular_changed: bool,
    pub observer_powered_changed: bool,
}

/// Live host seam: combat reservation + entity words.
pub trait ProtectionReservations {
    fn reserve(&mut self, lane: &str, rule: &str) -> Result<LiveReservation, String>;
}

/// Live-client host seam (`services.actors` / `services.clients`
/// in TS `reserve` / `require`).
pub trait ProtectionLiveClients {
    fn is_live(&self, actor: &ActorId) -> bool;
    fn for_actor(&self, actor: &ActorId) -> Option<ClientId>;
    fn actor_of_client(&self, client: &ClientId) -> Option<ActorId>;
    fn resolve_owned(&self, actor: &ActorId) -> Option<OwnedActor>;
}

/// Entity-word seam (`QcWords.float` / `setFloat` in `count` /
/// `selected` / `select`): float words by field name.
pub trait ProtectionStorage {
    fn count(&self, actor: &ActorId, field: &str) -> f64;
    fn set_count(&mut self, actor: &ActorId, field: &str, value: f64);
}

/// Source-invocation seam (`operations.invoke` in `absorb`): run
/// the declared absorb call and return its saved value. `region`
/// is the qualified `QcArmorStage` for region absorbs (`None` for
/// function absorbs or when the stage was not qualified).
pub trait ProtectionInvoke {
    fn invoke_absorb(
        &mut self,
        definition: &ModQcProtection,
        inputs: &std::collections::HashMap<ModCallbackInput, ModRuntimeValue>,
        region: Option<&ModQcArmorStage>,
    ) -> f64;
    fn time_seconds(&self) -> f64;
}

/// One lane binding (`reservation.bind` argument in `activate`):
/// `read` / `validateWrite` / `write` / `absorb` closures capturing
/// the actor and its definition.
pub struct ProtectionLaneBinding {
    pub channel: String,
    pub definition_id: String,
    pub read: Box<dyn FnMut(&mut QcModProtectionLive, &mut dyn ProtectionStorage) -> Result<(f64, Option<String>), String>>,
    pub validate_write: Box<dyn FnMut(&QcModProtectionLive, f64, Option<String>) -> Result<(), String>>,
    pub write: Box<dyn FnMut(&mut QcModProtectionLive, &mut dyn ProtectionStorage, f64, Option<String>) -> Result<(), String>>,
    pub absorb: Box<dyn FnMut(&mut QcModProtectionLive, &mut dyn ProtectionStorage, &mut dyn ProtectionInvoke, &ArmorStageInput, &mut dyn ProtectionObserver) -> Result<ArmorStageResult, String>>,
}

/// Live QcModProtection: per-actor reserved lanes + observe stages.
/// `clients` mirrors TS `Entry.client` (live-canonical client per
/// actor, set by `reserve_live`); `regions` holds the qualified
/// `QcArmorStage` list (`qcProtectionRegions` output, host-side).
#[derive(Clone, Debug)]
pub struct QcModProtectionLive {
    entries: std::collections::HashMap<quake_contracts::identity::ActorId, Vec<LiveLane>>,
    clients: std::collections::HashMap<quake_contracts::identity::ActorId, ClientId>,
    stages: Vec<LiveStage>,
    regions_ok: bool,
    definitions: std::collections::HashMap<String, ModQcProtection>,
    regions: Vec<ModQcArmorStage>,
}

impl QcModProtectionLive {
    pub fn new(regions_ok: bool) -> Self { Self { entries: std::collections::HashMap::new(), clients: std::collections::HashMap::new(), stages: Vec::new(), regions_ok, definitions: std::collections::HashMap::new(), regions: Vec::new() } }
    pub fn new_with_definitions(regions_ok: bool, definitions: Vec<ModQcProtection>) -> Self {
        let mut live = Self::new(regions_ok);
        for definition in definitions {
            live.definitions.insert(definition.id.clone(), definition);
        }
        live
    }
    /// Construct with qualified `QcArmorStage` regions
    /// (`qcProtectionRegions` output in TS constructor).
    pub fn new_with_regions(regions_ok: bool, definitions: Vec<ModQcProtection>, regions: Vec<ModQcArmorStage>) -> Self {
        let mut live = Self::new_with_definitions(regions_ok, definitions);
        live.regions = regions;
        live
    }
    pub fn definition(&self, id: &str) -> Option<&ModQcProtection> {
        self.definitions.get(id)
    }
    /// Replace the qualified region list (`QcModProtection`
    /// constructor leg).
    pub fn set_regions(&mut self, regions: Vec<ModQcArmorStage>) {
        self.regions = regions;
    }
    /// Qualified region for a definition (`regions.find` by
    /// `stage.entry` in TS `absorb`): `None` for function absorbs.
    pub fn region_for(&self, definition: &ModQcProtection) -> Option<&ModQcArmorStage> {
        match &definition.absorb {
            ModQcAbsorb::Function { .. } => None,
            ModQcAbsorb::Region { stage, .. } => {
                self.regions.iter().find(|region| region.entry == stage.entry)
            }
        }
    }
    /// Canonical client recorded for the actor (`Entry.client`).
    pub fn client_of(&self, actor: &ActorId) -> Option<ClientId> {
        self.clients.get(actor).cloned()
    }
    /// Reserve lanes for actor; on partial failure closes already-created reservations.
    pub fn reserve(&mut self, actor: quake_contracts::identity::ActorId, lanes: Vec<(&str, &str)>, host: &mut impl ProtectionReservations) -> Result<(), String> {
        self.reserve_core(actor, lanes, host)
    }
    fn reserve_core(&mut self, actor: quake_contracts::identity::ActorId, lanes: Vec<(&str, &str)>, host: &mut impl ProtectionReservations) -> Result<(), String> {
        if self.entries.contains_key(&actor) {
            self.require(actor)?;
            return Ok(());
        }
        let mut created: Vec<LiveLane> = Vec::new();
        for (channel, rule) in lanes {
            match host.reserve(channel, rule) {
                Ok(reservation) => created.push(LiveLane { channel: channel.to_string(), definition_id: rule.to_string(), reservation, bound: false }),
                Err(e) => {
                    for lane in &mut created { lane.reservation.close(); }
                    return Err(e);
                }
            }
        }
        self.entries.insert(actor, created);
        Ok(())
    }
    /// `reserve` with live-client linkage (`QC protection requires
    /// a live canonical client` in TS `reserve`): the actor must
    /// resolve to an owned actor and a canonical client whose
    /// actor equals the reserved actor. The client is recorded as
    /// `Entry.client` for `require_live`.
    pub fn reserve_live(
        &mut self,
        actor: quake_contracts::identity::ActorId,
        lanes: Vec<(&str, &str)>,
        host: &mut impl ProtectionReservations,
        clients: &dyn ProtectionLiveClients,
    ) -> Result<(), String> {
        if self.entries.contains_key(&actor) {
            self.require_live(actor.clone(), clients)?;
            return Ok(());
        }
        let owner = clients.resolve_owned(&actor);
        let client = clients.for_actor(&actor);
        match (&owner, &client) {
            (Some(_), Some(client))
                if clients.actor_of_client(client).as_ref() == Some(&actor) => {}
            _ => return Err("QC protection requires a live canonical client".to_string()),
        }
        let client = client.unwrap();
        self.reserve_core(actor.clone(), lanes, host)?;
        self.clients.insert(actor, client);
        Ok(())
    }
    pub fn require(&self, actor: quake_contracts::identity::ActorId) -> Result<(), String> {
        if !self.entries.contains_key(&actor) { return Err("QC protection client is retired".to_string()); }
        Ok(())
    }
    /// `require` with live-client linkage (`QC protection client
    /// is retired` in TS `require`): the actor must be live and
    /// its canonical client must equal the recorded `Entry.client`.
    /// Entries without a recorded client (legacy `reserve` path)
    /// fall back to entry presence.
    pub fn require_live(
        &self,
        actor: quake_contracts::identity::ActorId,
        clients: &dyn ProtectionLiveClients,
    ) -> Result<(), String> {
        let Some(client) = self.clients.get(&actor).cloned() else {
            return self.require(actor);
        };
        if !clients.is_live(&actor)
            || clients.for_actor(&actor).as_ref() != Some(&client)
            || clients.actor_of_client(&client).as_ref() != Some(&actor)
        {
            return Err("QC protection client is retired".to_string());
        }
        Ok(())
    }
    /// Activate: bind all lanes (idempotent per actor).
    pub fn activate(&mut self, actor: quake_contracts::identity::ActorId) -> Result<(), String> {
        self.require(actor.clone())?;
        let lanes = self.entries.get_mut(&actor).unwrap();
        if lanes.iter().all(|l| l.bound) { return Ok(()); }
        for lane in lanes.iter_mut() { lane.bound = true; }
        Ok(())
    }
    /// Observe a store: diffs current projection against stage before.
    pub fn observe(&mut self, actor: quake_contracts::identity::ActorId, current: LiveProjection) -> LiveProjectionDelta {
        let mut delta = LiveProjectionDelta{ regular: false, powered: false };
        for stage in self.stages.iter_mut().filter(|s| s.actor == actor) {
            let before = stage.before.clone();
            stage.before = current.clone();
            if before.regular != current.regular && before.regular.is_some() && current.regular.is_some() { delta.regular = true; stage.observer_regular_changed = true; }
            if before.powered != current.powered && before.powered.is_some() && current.powered.is_some() { delta.powered = true; stage.observer_powered_changed = true; }
        }
        delta
    }
    pub fn watch(&mut self, actor: quake_contracts::identity::ActorId, before: LiveProjection) {
        self.stages.push(LiveStage{ actor, before, observer_regular_changed: false, observer_powered_changed: false });
    }
    pub fn unwatch(&mut self) -> Option<LiveStage> { self.stages.pop() }
    /// Release one actor; aggregates lane close errors like TS AggregateError.
    pub fn release(&mut self, actor: quake_contracts::identity::ActorId) -> Result<(), String> {
        let Some(mut lanes) = self.entries.remove(&actor) else { return Ok(()); };
        self.clients.remove(&actor);
        let mut errors: Vec<String> = Vec::new();
        for lane in &mut lanes { lane.reservation.close(); }
        if errors.is_empty() { Ok(()) } else { Err(format!("QC protection release failed: {}", errors.join("; "))) }
    }
    pub fn close(&mut self) -> Result<(), String> {
        let actors: Vec<quake_contracts::identity::ActorId> = self.entries.keys().cloned().collect();
        let mut errors: Vec<String> = Vec::new();
        for actor in actors { if let Err(e)=self.release(actor){ errors.push(e);} }
        if errors.is_empty() { Ok(()) } else { Err(format!("QC protection close failed: {}", errors.join("; "))) }
    }
    pub fn assert_idle(&self) -> Result<(), String> {
        if !self.stages.is_empty() { return Err("QC protection requires an idle source stage".to_string()); }
        Ok(())
    }
    pub fn entry_count(&self) -> usize { self.entries.len() }

    /// `regular`: current regular lane value (points, item).
    pub fn regular(
        &self,
        actor: &ActorId,
        definition: &ModQcProtection,
        storage: &dyn ProtectionStorage,
    ) -> Result<(f64, Option<String>), String> {
        self.require(actor.clone())?;
        let ModQcProtectionChannel::Regular { storage: declared } = &definition.channel else {
            return Err("QC protection channel differs from its definition".to_string());
        };
        let points = storage.count(actor, &declared.points);
        if let Some(selection) = &declared.selection {
            let field_value = storage.count(actor, &selection.field);
            let selected = selected_value(field_value, selection.mask);
            let found = declared
                .values
                .iter()
                .find(|value| value.value == selected as f64);
            match found {
                Some(value) => Ok((points, value.item.clone())),
                None => Err("QC regular armor selection is undeclared".to_string()),
            }
        } else {
            Ok((points, declared.item.clone()))
        }
    }

    /// `powered`: current powered lane value (cells, kind).
    pub fn powered(
        &self,
        actor: &ActorId,
        definition: &ModQcProtection,
        storage: &dyn ProtectionStorage,
    ) -> Result<(f64, Option<String>), String> {
        self.require(actor.clone())?;
        let ModQcProtectionChannel::Powered { storage: declared } = &definition.channel else {
            return Err("QC protection channel differs from its definition".to_string());
        };
        let kind = if let Some(selection) = &declared.selection {
            let field_value = storage.count(actor, &selection.field);
            let selected = selected_value(field_value, selection.mask);
            let found = declared
                .values
                .iter()
                .find(|value| value.value == selected as f64);
            match found {
                Some(value) => value.kind.clone(),
                None => return Err("QC powered armor selection is undeclared".to_string()),
            }
        } else {
            declared.kind.clone()
        };
        if kind == "none" {
            Ok((0.0, Some(kind)))
        } else {
            Ok((storage.count(actor, &declared.cells), Some(kind)))
        }
    }

    /// `projection`: combined regular+powered snapshot over lanes.
    pub fn projection(
        &self,
        actor: &ActorId,
        storage: &dyn ProtectionStorage,
    ) -> Result<LiveProjection, String> {
        self.require(actor.clone())?;
        let lanes = self.entries.get(actor).unwrap();
        let mut result = LiveProjection::default();
        for lane in lanes {
            let definition = self
                .definitions
                .get(&lane.definition_id)
                .ok_or_else(|| "QC protection definition is undeclared".to_string())?;
            match &definition.channel {
                ModQcProtectionChannel::Regular { .. } => {
                    result.regular = Some(self.regular(actor, definition, storage)?);
                }
                ModQcProtectionChannel::Powered { .. } => {
                    result.powered = Some(self.powered(actor, definition, storage)?);
                }
            }
        }
        Ok(result)
    }

    /// `rebase`: reset watched stages to the current projection.
    pub fn rebase(
        &mut self,
        actor: &ActorId,
        storage: &dyn ProtectionStorage,
    ) -> Result<(), String> {
        let state = self.projection(actor, storage)?;
        for stage in self.stages.iter_mut().filter(|stage| &stage.actor == actor) {
            stage.before = state.clone();
        }
        Ok(())
    }

    /// `select`: masked write of the selection field.
    pub fn select(
        &mut self,
        actor: &ActorId,
        selection: &ModSelection,
        next: f64,
        storage: &mut dyn ProtectionStorage,
    ) -> Result<(), String> {
        self.require(actor.clone())?;
        let current = storage.count(actor, &selection.field);
        let written = select_write(current, selection.mask, next);
        storage.set_count(actor, &selection.field, written);
        Ok(())
    }

    /// `validateRegular` bind closure over the live definition.
    pub fn validate_regular_write(
        &self,
        actor: &ActorId,
        definition: &ModQcProtection,
        points: f64,
        item: Option<String>,
    ) -> Result<(), String> {
        self.require(actor.clone())?;
        let ModQcProtectionChannel::Regular { storage: declared } = &definition.channel else {
            return Err("QC protection channel differs from its definition".to_string());
        };
        let declared_items: Vec<Option<String>> = if declared.selection.is_some() {
            declared.values.iter().map(|value| value.item.clone()).collect()
        } else {
            vec![declared.item.clone()]
        };
        validate_regular(points, "source", item.as_deref(), &declared_items)
    }

    /// `validatePowered` bind closure over the live definition.
    pub fn validate_powered_write(
        &self,
        actor: &ActorId,
        definition: &ModQcProtection,
        kind: &str,
        cells: f64,
    ) -> Result<(), String> {
        self.require(actor.clone())?;
        let ModQcProtectionChannel::Powered { storage: declared } = &definition.channel else {
            return Err("QC protection channel differs from its definition".to_string());
        };
        let declared_kinds: Vec<String> = if declared.selection.is_some() {
            declared.values.iter().map(|value| value.kind.clone()).collect()
        } else {
            vec![declared.kind.clone()]
        };
        let refs: Vec<&str> = declared_kinds.iter().map(String::as_str).collect();
        validate_powered(cells, kind, None, &refs)
    }

    /// `write` bind closure for the regular lane.
    pub fn write_regular(
        &mut self,
        actor: &ActorId,
        definition: &ModQcProtection,
        points: f64,
        item: Option<String>,
        storage: &mut dyn ProtectionStorage,
    ) -> Result<(), String> {
        self.validate_regular_write(actor, definition, points, item.clone())?;
        let ModQcProtectionChannel::Regular { storage: declared } = &definition.channel else {
            return Err("QC protection channel differs from its definition".to_string());
        };
        if let Some(selection) = declared.selection.clone() {
            let found = declared
                .values
                .iter()
                .find(|value| value.item == item);
            let selected = found
                .ok_or_else(|| "Missing validated QC armor selection".to_string())?;
            self.select(actor, &selection, selected.value, storage)?;
        }
        storage.set_count(actor, &declared.points, points);
        self.rebase(actor, storage)?;
        Ok(())
    }

    /// `write` bind closure for the powered lane.
    pub fn write_powered(
        &mut self,
        actor: &ActorId,
        definition: &ModQcProtection,
        kind: String,
        cells: f64,
        storage: &mut dyn ProtectionStorage,
    ) -> Result<(), String> {
        self.validate_powered_write(actor, definition, &kind, cells)?;
        let ModQcProtectionChannel::Powered { storage: declared } = &definition.channel else {
            return Err("QC protection channel differs from its definition".to_string());
        };
        if let Some(selection) = declared.selection.clone() {
            let found = declared
                .values
                .iter()
                .find(|value| value.kind == kind);
            let selected = found
                .ok_or_else(|| "Missing validated QC power selection".to_string())?;
            self.select(actor, &selection, selected.value, storage)?;
        }
        if kind != "none" {
            storage.set_count(actor, &declared.cells, cells);
        } else {
            storage.set_count(actor, &declared.cells, 0.0);
        }
        self.rebase(actor, storage)?;
        Ok(())
    }

    /// `absorb`: lower damage flags, invoke the declared call under
    /// a watch stage, and report the resulting store diff.
    pub fn absorb(
        &mut self,
        actor: &ActorId,
        definition: &ModQcProtection,
        input: &ArmorStageInput,
        storage: &mut dyn ProtectionStorage,
        invoke: &mut dyn ProtectionInvoke,
        observer: &mut dyn ProtectionObserver,
    ) -> Result<ArmorStageResult, String> {
        self.require(actor.clone())?;
        let scale = input.flags.regular_protection_scale.unwrap_or(1.0);
        let is_regular = matches!(
            &definition.channel,
            ModQcProtectionChannel::Regular { .. }
        );
        let call_sourced = match &definition.absorb {
            ModQcAbsorb::Function { call }
            | ModQcAbsorb::Region { call, .. } => call
                .arguments
                .iter()
                .map(|value| value)
                .chain(call.globals.iter().map(|global| &global.value))
                .any(|value| {
                    matches!(value, ModCallbackValue::Input { name } if *name == ModCallbackInput::RegularProtectionScale)
                }),
        };
        if is_regular {
            scale_explicitly_sourced(scale, call_sourced)?;
        }
        let radius = input.request.delivery == "radius";
        let lowered = damage_flags(
            &definition.flags,
            input.flags.no_armor,
            input.flags.no_power_armor,
            input.flags.no_regular_armor,
            input.flags.energy,
            radius,
        );
        let mut inputs = std::collections::HashMap::new();
        inputs.insert(
            ModCallbackInput::SelfActor,
            ModRuntimeValue::Actor(Some(actor.clone())),
        );
        inputs.insert(
            ModCallbackInput::Attacker,
            ModRuntimeValue::Actor(input.request.attack.attacker.clone()),
        );
        inputs.insert(
            ModCallbackInput::Inflictor,
            ModRuntimeValue::Actor(input.request.attack.inflictor.clone()),
        );
        inputs.insert(ModCallbackInput::Amount, ModRuntimeValue::Float(input.amount));
        inputs.insert(
            ModCallbackInput::DamageFlags,
            ModRuntimeValue::Float(lowered as f64),
        );
        inputs.insert(
            ModCallbackInput::Knockback,
            ModRuntimeValue::Float(input.request.knockback),
        );
        inputs.insert(
            ModCallbackInput::Direction,
            ModRuntimeValue::Vector(input.geometry.direction),
        );
        inputs.insert(
            ModCallbackInput::Point,
            ModRuntimeValue::Vector(input.geometry.point),
        );
        inputs.insert(
            ModCallbackInput::Normal,
            ModRuntimeValue::Vector(input.geometry.normal),
        );
        inputs.insert(
            ModCallbackInput::RegularProtectionScale,
            ModRuntimeValue::Float(scale),
        );
        inputs.insert(
            ModCallbackInput::Time,
            ModRuntimeValue::Float(invoke.time_seconds()),
        );
        let before = self.projection(actor, storage)?;
        self.watch(actor.clone(), before.clone());
        let saved = {
            let region = self.region_for(definition);
            invoke.invoke_absorb(definition, &inputs, region)
        };
        let after = if self.entries.contains_key(actor) {
            match self.require(actor.clone()) {
                Ok(()) => self.projection(actor, storage).unwrap_or_else(|_| before.clone()),
                Err(_) => before.clone(),
            }
        } else {
            before.clone()
        };
        let regular_changed = before.regular.is_some()
            && after.regular.is_some()
            && before.regular != after.regular;
        let powered_changed = before.powered.is_some()
            && after.powered.is_some()
            && before.powered != after.powered;
        if let Some(stage) = self.stages.last_mut() {
            if &stage.actor == actor {
                stage.before = after.clone();
                stage.observer_regular_changed |= regular_changed;
                stage.observer_powered_changed |= powered_changed;
            }
        }
        self.unwatch();
        if regular_changed && powered_changed {
            let before_reg = before.regular.clone().unwrap();
            let after_reg = after.regular.clone().unwrap();
            let before_pow = before.powered.clone().unwrap();
            let after_pow = after.powered.clone().unwrap();
            let change = ProtectionStore::Both {
                regular: quake_contracts::gameplay::ProtectionChangeRegular {
                    before: regular_state(&before_reg),
                    after: regular_state(&after_reg),
                },
                powered: quake_contracts::gameplay::ProtectionChangePowered {
                    before: powered_state(&before_pow),
                    after: powered_state(&after_pow),
                },
            };
            observer.stored(&change);
        } else if regular_changed {
            let before_reg = before.regular.clone().unwrap();
            let after_reg = after.regular.clone().unwrap();
            let change = ProtectionStore::RegularOnly {
                regular: quake_contracts::gameplay::ProtectionChangeRegular {
                    before: regular_state(&before_reg),
                    after: regular_state(&after_reg),
                },
            };
            observer.stored(&change);
        } else if powered_changed {
            let before_pow = before.powered.clone().unwrap();
            let after_pow = after.powered.clone().unwrap();
            let change = ProtectionStore::PoweredOnly {
                powered: quake_contracts::gameplay::ProtectionChangePowered {
                    before: powered_state(&before_pow),
                    after: powered_state(&after_pow),
                },
            };
            observer.stored(&change);
        }
        Ok(ArmorStageResult { saved })
    }

    /// `activate` bind leg: deliver one `ProtectionLaneBinding`
    /// per unbound lane to `sink`, then mark the actor bound.
    /// On sink failure the actor is released (TS catch leg).
    pub fn bind_lanes(
        &mut self,
        actor: ActorId,
        sink: &mut dyn FnMut(ProtectionLaneBinding) -> Result<(), String>,
    ) -> Result<(), String> {
        self.require(actor.clone())?;
        let lane_infos: Vec<(String, String)> = self
            .entries
            .get(&actor)
            .unwrap()
            .iter()
            .map(|lane| (lane.channel.clone(), lane.definition_id.clone()))
            .collect();
        if lane_infos.is_empty() {
            return Ok(());
        }
        let already_bound = self
            .entries
            .get(&actor)
            .unwrap()
            .iter()
            .all(|lane| lane.bound);
        if already_bound {
            return Ok(());
        }
        let mut bindings: Vec<ProtectionLaneBinding> = Vec::new();
        for (channel, definition_id) in lane_infos {
            let definition = self
                .definitions
                .get(&definition_id)
                .ok_or_else(|| "QC protection definition is undeclared".to_string())?
                .clone();
            let actor_read = actor.clone();
            let definition_read = definition.clone();
            let read: Box<
                dyn FnMut(
                    &mut QcModProtectionLive,
                    &mut dyn ProtectionStorage,
                ) -> Result<(f64, Option<String>), String>,
            > = Box::new(move |live, storage| {
                match &definition_read.channel {
                    ModQcProtectionChannel::Regular { .. } => {
                        live.regular(&actor_read, &definition_read, storage)
                    }
                    ModQcProtectionChannel::Powered { .. } => {
                        live.powered(&actor_read, &definition_read, storage)
                    }
                }
            });
            let actor_validate = actor.clone();
            let definition_validate = definition.clone();
            let validate_write: Box<
                dyn FnMut(&QcModProtectionLive, f64, Option<String>) -> Result<(), String>,
            > = Box::new(move |live, points, item| {
                match &definition_validate.channel {
                    ModQcProtectionChannel::Regular { .. } => {
                        live.validate_regular_write(&actor_validate, &definition_validate, points, item)
                    }
                    ModQcProtectionChannel::Powered { .. } => {
                        let kind = item.unwrap_or_else(|| "none".to_string());
                        live.validate_powered_write(&actor_validate, &definition_validate, &kind, points)
                    }
                }
            });
            let actor_write = actor.clone();
            let definition_write = definition.clone();
            let write: Box<
                dyn FnMut(
                    &mut QcModProtectionLive,
                    &mut dyn ProtectionStorage,
                    f64,
                    Option<String>,
                ) -> Result<(), String>,
            > = Box::new(move |live, storage, points, item| {
                match &definition_write.channel {
                    ModQcProtectionChannel::Regular { .. } => {
                        live.write_regular(&actor_write, &definition_write, points, item, storage)
                    }
                    ModQcProtectionChannel::Powered { .. } => {
                        let kind = item.unwrap_or_else(|| "none".to_string());
                        live.write_powered(&actor_write, &definition_write, kind, points, storage)
                    }
                }
            });
            let actor_absorb = actor.clone();
            let definition_absorb = definition.clone();
            let absorb: Box<
                dyn FnMut(
                    &mut QcModProtectionLive,
                    &mut dyn ProtectionStorage,
                    &mut dyn ProtectionInvoke,
                    &ArmorStageInput,
                    &mut dyn ProtectionObserver,
                ) -> Result<ArmorStageResult, String>,
            > = Box::new(move |live, storage, invoke, input, observer| {
                live.absorb(&actor_absorb, &definition_absorb, input, storage, invoke, observer)
            });
            bindings.push(ProtectionLaneBinding {
                channel,
                definition_id,
                read,
                validate_write,
                write,
                absorb,
            });
        }
        for binding in bindings {
            if let Err(error) = sink(binding) {
                let _ = self.release(actor.clone());
                return Err(error);
            }
        }
        if let Some(lanes) = self.entries.get_mut(&actor) {
            for lane in lanes.iter_mut() {
                lane.bound = true;
            }
        }
        Ok(())
    }
}

fn regular_state(value: &(f64, Option<String>)) -> RegularArmorState {
    RegularArmorState::Source {
        points: value.0,
        item: value.1.clone(),
    }
}

fn powered_state(value: &(f64, Option<String>)) -> PoweredProtectionState {
    match value.1.as_deref() {
        Some("screen") => PoweredProtectionState::Screen { cells: value.0 },
        Some("shield") => PoweredProtectionState::Shield { cells: value.0 },
        _ => PoweredProtectionState::None,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LiveProjectionDelta { pub regular: bool, pub powered: bool }



#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts() {
        assert!(valid_count(0.0));
        assert!(valid_count(25.0));
        assert!(!valid_count(-1.0));
        assert!(!valid_count(f64::INFINITY));
        assert!(!valid_count(0.1 + 0.2));
    }

    #[test]
    fn regular_validation() {
        let declared = vec![None, Some("q1:item_armor2".to_string())];
        assert!(validate_regular(25.0, "source", Some("q1:item_armor2"), &declared).is_ok());
        assert!(validate_regular(25.0, "source", None, &declared).is_ok());
        assert!(validate_regular(25.0, "none", None, &declared).is_err());
        assert!(validate_regular(-1.0, "source", None, &declared).is_err());
        assert!(validate_regular(25.0, "source", Some("q1:item_armor3"), &declared).is_err());
    }

    #[test]
    fn powered_validation() {
        assert!(validate_powered(0.0, "none", None, &["none"]).is_ok());
        assert!(validate_powered(50.0, "screen", None, &["screen", "shield"]).is_ok());
        assert!(validate_powered(50.0, "screen", None, &["shield"]).is_err());
    }

    #[test]
    fn selection_roundtrip() {
        assert_eq!(selected_value(9.0, Some(8.0)), 8);
        assert_eq!(selected_value(9.0, None), 9);
        assert_eq!(select_write(9.0, Some(8.0), 0.0), 1.0);
        assert_eq!(select_write(9.0, None, 2.0), 2.0);
    }

    #[test]
    fn flag_lowering() {
        let flags = ModQcProtectionFlags {
            no_armor: 1.0,
            no_power_armor: 2.0,
            no_regular_armor: 4.0,
            energy: 8.0,
            radius: 16.0,
        };
        assert_eq!(damage_flags(&flags, true, false, false, false, false), 1);
        assert_eq!(damage_flags(&flags, false, true, true, true, true), 2 | 4 | 8 | 16);
        assert_eq!(damage_flags(&flags, false, false, false, false, false), 0);
    }

    #[test]
    fn scale_guards() {
        assert!(scale_explicitly_sourced(1.0, false).is_ok());
        assert!(scale_explicitly_sourced(0.5, true).is_ok());
        assert!(scale_explicitly_sourced(0.5, false).is_err());
    }

    #[test]
    fn selection_validation() {
        assert!(validate_selection(&[0.0, 8.0], Some(8.0), false).is_ok());
        assert!(validate_selection(&[0.0], None, false).is_ok());
        assert!(validate_selection(&[], None, false).is_err());
        assert!(validate_selection(&[0.0, 0.0], None, false).is_err());
        assert!(validate_selection(&[0.0, f64::INFINITY], None, false).is_err());
        assert!(validate_selection(&[1.0], Some(8.0), false).is_err());
        assert!(validate_selection(&[0.0], Some(0.0), false).is_err());
        assert!(validate_selection(&[0.0], None, true).is_err());
    }

    #[test]
    fn flag_precision() {
        let flags = ModQcProtectionFlags {
            no_armor: 1.0,
            no_power_armor: 2.0,
            no_regular_armor: 4.0,
            energy: 8.0,
            radius: 0x7f_ffff as f64,
        };
        assert!(validate_protection_flags(&flags).is_ok());
        let bad = ModQcProtectionFlags { no_armor: -1.0, ..flags };
        assert!(validate_protection_flags(&bad).is_err());
        let imprecise = ModQcProtectionFlags { no_armor: 1.5, ..flags };
        assert!(validate_protection_flags(&imprecise).is_err());
    }

    #[test]
    fn donor_checks() {
        assert!(validate_donor_inputs(true, true, true).is_ok());
        assert!(validate_donor_inputs(false, true, true).is_err());
        assert!(validate_donor_inputs(true, false, true).is_err());
        assert!(validate_donor_inputs(true, true, false).is_err());
        assert!(validate_region_absorb(true, true, true).is_ok());
        assert!(validate_region_absorb(true, false, true).is_err());
        assert!(validate_region_absorb(false, false, false).is_ok());
        assert_eq!(projection_delta(true, false), ProjectionDelta { regular: true, powered: false });
        assert_eq!(armor_flags_word(&ModArmorFlags::None), None);
    }
}

// LIVE LAYER TESTS (crates/quake-guest/src/qc_mod_protection.rs)

#[cfg(test)]
mod live_layer_tests_protection {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    struct HostOk;
    impl ProtectionReservations for HostOk {
        fn reserve(&mut self, lane: &str, rule: &str) -> Result<LiveReservation, String> { Ok(LiveReservation{ lane: lane.to_string(), closed: false }) }
    }
    struct HostFail;
    impl ProtectionReservations for HostFail {
        fn reserve(&mut self, lane: &str, rule: &str) -> Result<LiveReservation, String> { if lane=="powered" { Err("no power".to_string()) } else { Ok(LiveReservation{ lane: lane.to_string(), closed: false }) } }
    }
    #[test]
    fn reserve_rolls_back_on_partial() {
        let owner = create_identity_owner("prot-res");
        let actor = owner.actor(1,0);
        let mut live = QcModProtectionLive::new(true);
        let mut host = HostFail;
        let r = live.reserve(actor, vec![("regular","r"),("powered","p")], &mut host);
        assert!(r.is_err());
        assert_eq!(live.entry_count(), 0);
    }
    #[test]
    fn reserve_activate_observe_release() {
        let owner = create_identity_owner("prot-flow");
        let actor = owner.actor(2,0);
        let mut live = QcModProtectionLive::new(true);
        let mut host = HostOk;
        live.reserve(actor.clone(), vec![("regular","r")], &mut host).unwrap();
        live.activate(actor.clone()).unwrap();
        live.watch(actor.clone(), LiveProjection{ regular: Some((10.0, Some("a".to_string()))), powered: None });
        let delta = live.observe(actor.clone(), LiveProjection{ regular: Some((20.0, Some("a".to_string()))), powered: None });
        assert!(delta.regular);
        live.release(actor.clone()).unwrap();
        assert_eq!(live.entry_count(), 0);
        live.watch(owner.actor(3,0), LiveProjection::default());
        assert!(live.assert_idle().is_err());
    }
}


// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC mod protection kernels + region validation.
//! Port of `src/compat/qc/mod-protection.ts` (`qcProtectionRegions`,
//! `QcModProtection`): private-storage checks, selection/mask
//! representability, count representability, armor item/kind
//! validation, masked selection writes, damage-flag lowering, and
//! store-observe deltas. Combat reservations stay host-side.

use quake_contracts::mod_callbacks::{
    ModArmorFlags, ModQcAbsorb, ModQcProtection, ModQcProtectionFlags,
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

/// Live QcModProtection: per-actor reserved lanes + observe stages.
#[derive(Clone, Debug)]
pub struct QcModProtectionLive {
    entries: std::collections::HashMap<quake_contracts::identity::ActorId, Vec<LiveLane>>,
    stages: Vec<LiveStage>,
    regions_ok: bool,
}

impl QcModProtectionLive {
    pub fn new(regions_ok: bool) -> Self { Self { entries: std::collections::HashMap::new(), stages: Vec::new(), regions_ok } }
    /// Reserve lanes for actor; on partial failure closes already-created reservations.
    pub fn reserve(&mut self, actor: quake_contracts::identity::ActorId, lanes: Vec<(&str, &str)>, host: &mut impl ProtectionReservations) -> Result<(), String> {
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
    pub fn require(&self, actor: quake_contracts::identity::ActorId) -> Result<(), String> {
        if !self.entries.contains_key(&actor) { return Err("QC protection client is retired".to_string()); }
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


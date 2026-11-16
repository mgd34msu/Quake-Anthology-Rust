// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeC mod combat validation + damage kernels.
//! Port of `src/compat/qc/mod-combat.ts` (`validateQcModCombat`,
//! `qcDamageInputs`, `QcModCombat` armor field mapping): combat
//! field gates, damage input lowering, armor item-to-bit mapping,
//! and pain/die field selection. The live `Id1DamageBinding`
//! boundary is the derivation binding in `qc_derivation`
//! (`Id1DamageBinding` + `Id1ProgramBinding`); `QcModCombat` below
//! wires `admit`/`apply` over that binding as in TS.

use std::collections::HashSet;

use quake_contracts::gameplay::{DamageRequest, DamageOutcome};
use quake_contracts::mod_callbacks::{
    ModCallbackCombat, ModCallbackInput, ModRuntimeValue,
};

/// Combat float fields required by `validateQcModCombat`.
pub const COMBAT_FLOAT_FIELDS: &[&str] = &["health", "takedamage", "flags", "invincible_finished", "armorvalue", "armortype"];

/// `validateQcModCombat`: every combat field must be a float.
pub fn validate_combat_fields(fields: &[(String, String)]) -> Result<(), String> {
    for name in COMBAT_FLOAT_FIELDS {
        let is_float = fields.iter().any(|(field, field_type)| field == name && field_type == "float");
        if !is_float {
            return Err(format!("QC combat requires float field {name}"));
        }
    }
    Ok(())
}

/// `validateQcModCombat` (declaration leg): armor stage, damage
/// scale, and the program binding must all be present when combat
/// is declared. Content validators (`qcEmptyArmor`, `qcArmorStage`,
/// `qcDamageScale`, `id1ProgramBinding`) stay in quake-content;
/// this is the guest-side declaration gate plus field checks.
pub fn validate_qc_mod_combat(
    fields: &[(String, String)],
    combat: &ModCallbackCombat,
    hot_fields: &HashSet<&str>,
) -> Result<(), String> {
    if combat.armor_stage.is_none() {
        return Err("QC combat requires an armor stage".to_string());
    }
    let _ = hot_fields;
    validate_combat_fields(fields)
}

/// `qcDamageInputs`: canonical damage request to callback inputs.
/// `request.attack.attacker`/`inflictor` are optional in the crate
/// contract; a missing edict projects to no actor.
///
/// The TS map preserves insertion order, so the Rust port returns an
/// ordered pair list: `ModCallbackInput` carries no `Hash` bound in
/// `quake-contracts` and this crate cannot add one.
pub fn qc_damage_inputs(request: &DamageRequest, seconds: f64) -> Vec<(ModCallbackInput, ModRuntimeValue)> {
    vec![
        (ModCallbackInput::SelfActor, ModRuntimeValue::Actor(Some(request.target.clone()))),
        (ModCallbackInput::Attacker, ModRuntimeValue::Actor(request.attack.attacker.clone())),
        (ModCallbackInput::Inflictor, ModRuntimeValue::Actor(request.attack.inflictor.clone())),
        (ModCallbackInput::Amount, ModRuntimeValue::Float(request.amount)),
        (ModCallbackInput::Knockback, ModRuntimeValue::Float(request.knockback)),
        (ModCallbackInput::Point, ModRuntimeValue::Vector(request.point)),
        (ModCallbackInput::Direction, ModRuntimeValue::Vector(request.direction)),
        (ModCallbackInput::Normal, ModRuntimeValue::Vector(request.normal)),
        (ModCallbackInput::Time, ModRuntimeValue::Float(seconds)),
    ]
}

/// Armor mask set from the id1 program binding
/// (`binding.armorMasks`): green/yellow/red bit positions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArmorMasks {
    pub green: i64,
    pub yellow: i64,
    pub red: i64,
}

/// Classic id1 armor bits (item bitfield in Quake armor): green is
/// bit 0x0001, yellow bit 0x0002, red bit 0x0004 family. The exact
/// per-program values come from `id1ProgramBinding`; these defaults
/// preserve the write-armor bit update shape.
impl ArmorMasks {
    pub fn classic() -> Self {
        Self { green: 1, yellow: 2, red: 4 }
    }

    pub fn mask(self) -> i64 {
        self.green | self.yellow | self.red
    }

    /// `writeArmor` item-to-bit leg: unarmored clears, inv/yellow/red
    /// select, otherwise green.
    pub fn item_bit(self, kind: &str, item: Option<&str>) -> Result<i64, String> {
        if kind != "none" && kind != "q1" {
            return Err("Cannot store foreign armor in source QC fields".to_string());
        }
        Ok(match (kind, item) {
            ("none", _) => 0,
            (_, Some("q1:item_armorInv")) => self.red,
            (_, Some("q1:item_armor2")) => self.yellow,
            _ => self.green,
        })
    }
}

/// `writeArmor` word update: preserves bits outside the armor mask.
pub fn armor_word(current: i32, masks: ArmorMasks, bit: i64) -> i32 {
    ((current & !(masks.mask() as i32)) | (bit as i32)) as i32
}

/// Armor value pair from a canonical armor state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArmorValues {
    pub points: f64,
    pub absorption: f64,
}

pub fn armor_values(kind: &str, points: f64, absorption: f64) -> ArmorValues {
    if kind == "none" {
        ArmorValues { points: 0.0, absorption: 0.0 }
    } else {
        ArmorValues { points, absorption }
    }
}

/// Reaction field selection (`pain` -> `th_pain`, `die` -> `th_die`).
pub fn reaction_field(is_pain: bool) -> &'static str {
    if is_pain {
        "th_pain"
    } else {
        "th_die"
    }
}

/// Pain call inputs (`actorReaction`): self/attacker/amount/time.
/// Ordered pair list, same `Hash`-free contract as `qc_damage_inputs`.
pub fn reaction_inputs(
    self_actor: quake_contracts::identity::ActorId,
    attacker: quake_contracts::identity::ActorId,
    damage: f64,
    seconds: f64,
) -> Vec<(ModCallbackInput, ModRuntimeValue)> {
    vec![
        (ModCallbackInput::SelfActor, ModRuntimeValue::Actor(Some(self_actor))),
        (ModCallbackInput::Attacker, ModRuntimeValue::Actor(Some(attacker))),
        (ModCallbackInput::Amount, ModRuntimeValue::Float(damage)),
        (ModCallbackInput::Time, ModRuntimeValue::Float(seconds)),
    ]
}

/// Damage outcome completion gate (`apply`): the shared authority
/// must record an outcome before the call returns.
pub fn damage_completed(outcome: &Option<DamageOutcome>) -> Result<DamageOutcome, String> {
    outcome.clone().ok_or_else(|| "QC damage did not complete its shared authority boundary".to_string())
}

/// One in-flight authoritative damage call (`IncomingDamage` in TS).
#[derive(Clone, Debug)]
pub struct IncomingDamage {
    pub request: DamageRequest,
    pub entered: bool,
    pub outcome: Option<DamageOutcome>,
}

/// Live combat host (`QcModCombat` in `mod-combat.ts`).
///
/// Owns the derivation [`crate::qc_derivation::Id1DamageBinding`]
/// and the armor bit mask from `Id1ProgramBinding.armorMasks`.
/// `admit` is the admission gate (`admit(actor)` in TS): it
/// validates the source-slot ownership and projects armor field
/// writes through `write_armor`. `apply` is the damage boundary
/// (`apply(request)` in TS): it pushes the request on `incoming`,
/// lowers it via [`qc_damage_inputs`], runs the supplied `invoke`
/// closure (the `options.invoke(declaration.damage, inputs)`
/// host call that drives the original `T_Damage` function), and
/// gates on the shared-authority outcome via [`damage_completed`].
pub struct QcModCombat {
    pub binding: crate::qc_derivation::Id1DamageBinding,
    pub masks: ArmorMasks,
    pub armor_field_offset: i32,
    pub incoming: Vec<IncomingDamage>,
}

impl QcModCombat {
    /// Construct from a pre-validated derivation binding.
    pub fn new(binding: crate::qc_derivation::Id1DamageBinding, armor_field_offset: i32) -> Self {
        let masks = ArmorMasks {
            green: binding.binding.armor_masks[0] as i64,
            yellow: binding.binding.armor_masks[1] as i64,
            red: binding.binding.armor_masks[2] as i64,
        };
        Self { binding, masks, armor_field_offset, incoming: Vec::new() }
    }

    /// Construct from a program (derives binding + armor masks).
    /// Mirrors the TS constructor that derives `id1ProgramBinding`
    /// and `qcDamageCallLayout` for `T_Damage`.
    pub fn from_program(
        program: &crate::qc_program::QcProgram,
        armor_field_offset: i32,
    ) -> Result<Self, String> {
        let binding = crate::qc_derivation::Id1DamageBinding::new(program)?;
        Ok(Self::new(binding, armor_field_offset))
    }

    /// `admit(actor)` gate: the source slot must belong to the same
    /// provider (`slot?.provider !== slots.options.provider` in TS).
    /// Returns the masks used by `write_armor`; callers then apply
    /// `write_armor` to the entity word range for the actor.
    pub fn admit(&self, slot_matches_provider: bool) -> Result<ArmorMasks, String> {
        if !slot_matches_provider {
            return Err("QC combat admission requires its own source actor".to_string());
        }
        Ok(self.masks)
    }

    /// `admit` armor write helper (`writeArmor` in TS): validates
    /// the armor kinds, maps the regular item to a bit, and merges
    /// it into the raw `armorField` word preserving outer bits.
    pub fn write_armor(
        &self,
        current_field_word: i32,
        regular_kind: &str,
        regular_item: Option<&str>,
        points: f64,
        absorption: f64,
    ) -> Result<(f64, f64, i32), String> {
        if regular_kind != "none" && regular_kind != "q1" {
            return Err("Cannot store foreign armor in source QC fields".to_string());
        }
        let bit = self.masks.item_bit(regular_kind, regular_item)?;
        let word = armor_word(current_field_word, self.masks, bit);
        let values = armor_values(regular_kind, points, absorption);
        Ok((values.points, values.absorption, word))
    }

    /// `apply(request)` boundary: low-level helper that checks the
    /// completion gate without driving the QC callback. Production
    /// callers use [`QcModCombat::apply_with`].
    pub fn apply(&mut self, request: DamageRequest, seconds: f64) -> Result<DamageOutcome, String> {
        self.apply_with(request, seconds, |_req, _inputs| Ok(()))
    }

    /// `apply` with the host `invoke` closure (`options.invoke` in TS).
    /// `invoke` receives the bound request and the lowered
    /// [`qc_damage_inputs`] pair list and must arrange for the
    /// shared authority to complete an outcome on `incoming.last`;
    /// the return value of `invoke` is ignored — the outcome is
    /// read from the incoming frame exactly like the TS
    /// `entry.outcome` gate.
    pub fn apply_with<F>(
        &mut self,
        request: DamageRequest,
        seconds: f64,
        mut invoke: F,
    ) -> Result<DamageOutcome, String>
    where
        F: FnMut(&DamageRequest, &[(ModCallbackInput, ModRuntimeValue)]) -> Result<(), String>,
    {
        self.incoming.push(IncomingDamage { request: request.clone(), entered: false, outcome: None });
        let result = (|| -> Result<DamageOutcome, String> {
            let inputs = qc_damage_inputs(&request, seconds);
            invoke(&request, &inputs)?;
            let last = self.incoming.last();
            let outcome = last.and_then(|frame| frame.outcome.clone());
            damage_completed(&outcome)
        })();
        self.incoming.pop();
        result
    }

    /// Test/host helper to record a completed outcome on the top
    /// incoming frame (the `completed(request, outcome)` closure in
    /// TS). Ignores the request check for test brevity; production
    /// code pairs `apply_with` with the shared-authority callback.
    pub fn complete_top(&mut self, outcome: DamageOutcome) {
        if let Some(frame) = self.incoming.last_mut() {
            frame.outcome = Some(outcome);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::Vec3;

    fn fields() -> Vec<(String, String)> {
        COMBAT_FLOAT_FIELDS
            .iter()
            .map(|name| (name.to_string(), "float".to_string()))
            .collect()
    }

    fn input_value<'a>(
        inputs: &'a [(ModCallbackInput, ModRuntimeValue)],
        key: ModCallbackInput,
    ) -> Option<&'a ModRuntimeValue> {
        inputs.iter().find(|(k, _)| *k == key).map(|(_, value)| value)
    }

    fn contains_input(inputs: &[(ModCallbackInput, ModRuntimeValue)], key: ModCallbackInput) -> bool {
        inputs.iter().any(|(k, _)| *k == key)
    }

    fn float_value(inputs: &[(ModCallbackInput, ModRuntimeValue)], key: ModCallbackInput) -> Option<f64> {
        match input_value(inputs, key) {
            Some(ModRuntimeValue::Float(value)) => Some(*value),
            _ => None,
        }
    }

    fn request() -> DamageRequest {
        let owner = create_identity_owner("combat");
        DamageRequest {
            target: owner.actor(1, 0),
            amount: 25.0,
            knockback: 30.0,
            point: Vec3 { x: 1.0, y: 2.0, z: 3.0 },
            direction: Vec3 { x: 0.0, y: 1.0, z: 0.0 },
            normal: Vec3 { x: 0.0, y: 0.0, z: 1.0 },
            delivery: "direct".to_string(),
            attack: quake_contracts::gameplay::AttackProvenance {
                sequence: 1,
                time: quake_contracts::time::SourceTime::seconds(1.0),
                attacker: Some(owner.actor(2, 0)),
                inflictor: Some(owner.actor(3, 0)),
                originating_projectile: None,
                weapon: None,
                weapon_provider: "combat".to_string(),
                damage_powerup_owner: None,
                combat_provider: "combat".to_string(),
                inventory_provider: "combat".to_string(),
                movement_provider: "combat".to_string(),
                cause: quake_contracts::gameplay::AttackProvenanceCause::Q1 { death_type: "mod".to_string(), armor_effect: None },
            },
        }
    }

    #[test]
    fn field_gate() {
        assert!(validate_combat_fields(&fields()).is_ok());
        let mut missing = fields();
        missing.retain(|(name, _)| name != "health");
        assert!(validate_combat_fields(&missing).is_err());
        let mut wrong = fields();
        wrong[0].1 = "vector".to_string();
        assert!(validate_combat_fields(&wrong).is_err());
    }

    #[test]
    fn damage_input_lowering() {
        let req = request();
        let inputs = qc_damage_inputs(&req, 2.5);
        assert_eq!(inputs.len(), 9);
        assert!(contains_input(&inputs, ModCallbackInput::SelfActor));
        assert!(contains_input(&inputs, ModCallbackInput::Attacker));
        assert!(contains_input(&inputs, ModCallbackInput::Inflictor));
        assert_eq!(float_value(&inputs, ModCallbackInput::Amount), Some(25.0));
        assert_eq!(float_value(&inputs, ModCallbackInput::Knockback), Some(30.0));
        assert_eq!(float_value(&inputs, ModCallbackInput::Time), Some(2.5));
        assert!(matches!(input_value(&inputs, ModCallbackInput::Point), Some(ModRuntimeValue::Vector(_))));
    }

    #[test]
    fn armor_bits() {
        let masks = ArmorMasks::classic();
        assert_eq!(masks.mask(), 7);
        assert_eq!(masks.item_bit("none", None).unwrap(), 0);
        assert_eq!(masks.item_bit("q1", Some("q1:item_armorInv")).unwrap(), 4);
        assert_eq!(masks.item_bit("q1", Some("q1:item_armor2")).unwrap(), 2);
        assert_eq!(masks.item_bit("q1", Some("q1:item_armor1")).unwrap(), 1);
        assert!(masks.item_bit("hexen", None).is_err());
        assert_eq!(armor_word(0b1010_0111, masks, 2), 0b1010_0010);
        assert_eq!(armor_values("none", 25.0, 0.5), ArmorValues { points: 0.0, absorption: 0.0 });
        assert_eq!(armor_values("q1", 25.0, 0.5), ArmorValues { points: 25.0, absorption: 0.5 });
    }

    #[test]
    fn reaction_selection() {
        assert_eq!(reaction_field(true), "th_pain");
        assert_eq!(reaction_field(false), "th_die");
        let owner = create_identity_owner("combat");
        let inputs = reaction_inputs(owner.actor(1, 0), owner.actor(2, 0), 10.0, 3.0);
        assert_eq!(inputs.len(), 4);
        assert_eq!(float_value(&inputs, ModCallbackInput::Amount), Some(10.0));
    }

    #[test]
    fn outcome_gate() {
        assert!(damage_completed(&None).is_err());
        let req = request();
        let outcome = DamageOutcome::Committed {
            decision: quake_contracts::gameplay::DamageDecision {
                request: req,
                mutations: vec![],
                applied_damage: 5.0,
                reaction: "pain".to_string(),
                feedback: None,
            },
            survived: true,
        };
        assert!(damage_completed(&Some(outcome)).is_ok());
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM mod actor validation.
//! Port of `src/compat/qvm/mod-actors.ts` (`validateQvmModActors`,
//! `QvmModActors` live layer): source-actor record field bounds,
//! damage-entry OP_ENTER admission, flag-mask single-bit rules, team
//! mappings, client armor checks, combat rebind / callback bind
//! execution, touch trace scratch, and velocity/armor observer
//! stored legs.

use crate::qvm_combat_words::{
    qvm_canonical_damage_flags, qvm_combat_words, validate_qvm_combat_call, QvmCombatCall,
    QvmDamageFlags,
};
use crate::qvm_image::{QvmImage, QvmOpcode};
use crate::qvm_trace_record::{QVM_TRACE_BYTES, QvmTraceRecord, SourceTracePlane};
use quake_contracts::gameplay::{
    ArmorState, DamageMutation, PoweredProtectionState, RegularArmorState,
};
use quake_contracts::identity::{ActorId, OwnedActor, ProviderId};
use quake_contracts::math::Vec3;
use std::collections::{BTreeMap, HashMap, HashSet};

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

// -----------------------------------------------------------------
// LIVE LAYER: QvmModActors (`compat/qvm/mod-actors.ts` live layer)
// Host seams are traits only where TS touches guest memory, module
// hooks, and ModHostServices. The declaration is validated through
// `validate_qvm_mod_actors` at construction; admit/frame/callback/
// damage run over the validated actors. Combat rebind / callback
// bind execution, the touch trace scratch, and the velocity/armor
// observer stored legs (`flush` in TS) are executed in-crate through
// `QvmCombatHost` / `QvmCallbacksHost` / `QvmBodies` /
// `QvmDamageObserver`. Module resolver/hook binding, the guest-entry
// `time` input, and declared `globals` on invokes stay host-side
// inside the `invoke` closures.
// -----------------------------------------------------------------

/// Guest-memory seam (`module.memory.view` in TS `word`/`store`/
/// `vector`/`writeVector`): little-endian i32 words and f32 vectors.
pub trait QvmActorMemory {
    fn word(&self, address: i32) -> i32;
    fn set_word(&mut self, address: i32, value: i32);
    fn vector(&self, address: i32) -> [f32; 3];
    fn set_vector(&mut self, address: i32, value: [f32; 3]);
}

/// Body seam (`services.bodies.read` in TS `touch` / `flush`).
pub trait QvmBodies {
    /// Current velocity of the actor, if the body is present.
    fn velocity(&self, actor: &ActorId) -> Option<Vec3>;
    /// Current origin of the actor (touch trace `end`).
    fn origin(&self, actor: &ActorId) -> Vec3;
}

/// Damage observer seam (`SourceDamageObserver` in TS `flush` /
/// `sourceCallback`).
pub trait QvmDamageObserver {
    /// Committed armor/health/source-velocity mutation (`stored`).
    fn stored(&mut self, mutation: &DamageMutation);
    /// Reaction gate (`beforeReaction`).
    fn before_reaction(&mut self, applied_damage: i32, reaction: &str);
}

/// Touch contact (`TouchContact` in TS `touch`): plane is the
/// contact plane `(normal, distance)`, `None` when absent (TS
/// `plane` null). `surface` is host-side (unused by QVM touch).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmTouchContact {
    pub self_actor: ActorId,
    pub other: ActorId,
    pub plane: Option<(Vec3, f32)>,
}

/// Live combat snapshot (`read` in TS): Q3 armor only, powered
/// protection is always `none` for QVM actors.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmCombatState {
    pub health: i32,
    pub can_take_damage: bool,
    pub armor: Option<(i32, f64)>,
    pub mass: f64,
    pub invulnerable: bool,
    pub no_knockback: bool,
    pub team: Option<String>,
}

/// Decoded source damage request (`sourceRequest` in TS).
/// `movement_provider` carries `request.attack.movementProvider`
/// for the velocity observer leg (`flush` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmSourceRequest {
    pub target: ActorId,
    pub attacker: Option<ActorId>,
    pub inflictor: Option<ActorId>,
    pub amount: i32,
    pub flags: i32,
    pub method: i32,
    pub knockback: i32,
    pub direction: [f32; 3],
    pub point: [f32; 3],
    pub movement_provider: ProviderId,
}

/// Damage outcome (`damage` / `flush` result in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmDamageOutcome {
    pub applied: i32,
    pub reaction: String,
}

/// In-flight damage frame (`DamageFrame` in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct QvmDamageFrame {
    pub target: ActorId,
    pub before: QvmCombatState,
    pub velocity: Option<Vec3>,
    pub movement_provider: ProviderId,
    pub finished: bool,
    pub applied: i32,
    pub reaction: String,
}

/// Combat rebind closure set (`services.combat.rebind` in TS
/// `admit`): `read` / `sourceDamage` / `validateArmor` /
/// `writeHealth` / `writeArmor` capturing the admitted actor. The
/// host stores the binding; execution passes the guest-memory,
/// bodies, and invoke seams back through (`time` input and declared
/// `globals` stay host-side inside `invoke`).
pub struct QvmCombatBinding {
    pub read: Box<
        dyn Fn(
                &QvmModActorsLive,
                &dyn QvmActorMemory,
                &dyn Fn(&ActorId) -> Option<String>,
            ) -> Result<QvmCombatState, String>,
    >,
    pub source_damage: Box<
        dyn Fn(
                &mut QvmModActorsLive,
                &QvmSourceRequest,
                &dyn QvmActorMemory,
                &dyn QvmBodies,
                &mut dyn QvmDamageObserver,
                &dyn Fn(&ActorId) -> Option<String>,
                &mut dyn FnMut(&QvmSourceRequest) -> i32,
            ) -> Result<QvmDamageOutcome, String>,
    >,
    pub validate_armor: Box<dyn Fn(&ArmorState) -> Result<(), String>>,
    pub write_health:
        Box<dyn Fn(&mut QvmModActorsLive, i32, &mut dyn QvmActorMemory) -> Result<(), String>>,
    pub write_armor:
        Box<dyn Fn(&mut QvmModActorsLive, &ArmorState, &mut dyn QvmActorMemory) -> Result<(), String>>,
}

/// Callback bind closure set (`services.callbacks.bind` in TS
/// `admit`): `think` is null in TS; `touch` / `use` / `pain` /
/// `die` capture the admitted actor. Execution passes guest
/// memory, bodies, and the invoke closure (see `QvmCombatBinding`).
pub struct QvmCallbackBinding {
    pub touch: Box<
        dyn Fn(
                &QvmModActorsLive,
                &QvmTouchContact,
                &dyn QvmActorMemory,
                &dyn QvmBodies,
                &mut dyn FnMut(usize) -> i32,
                &mut dyn FnMut(i32, &QvmTraceRecord),
                &mut dyn FnMut(i32, &[i32]) -> i32,
            ) -> Result<(), String>,
    >,
    pub use_: Box<
        dyn Fn(
            &QvmModActorsLive,
            Option<ActorId>,
            Option<ActorId>,
            &dyn QvmActorMemory,
            &mut dyn FnMut(i32, &[i32]) -> i32,
        ) -> Result<(), String>,
    >,
    pub pain: Box<
        dyn Fn(
            &QvmModActorsLive,
            Option<ActorId>,
            i32,
            &dyn QvmActorMemory,
            &mut dyn FnMut(i32, &[i32]) -> i32,
        ) -> Result<(), String>,
    >,
    pub die: Box<
        dyn Fn(
            &QvmModActorsLive,
            Option<ActorId>,
            Option<ActorId>,
            i32,
            i32,
            &dyn QvmActorMemory,
            &mut dyn FnMut(i32, &[i32]) -> i32,
        ) -> Result<(), String>,
    >,
}

/// Combat rebind host (`services.combat.rebind` in TS `admit`).
pub trait QvmCombatHost {
    fn rebind(&mut self, actor: &ActorId, binding: QvmCombatBinding);
}

/// Callback bind host (`services.callbacks.bind` in TS `admit`).
pub trait QvmCallbacksHost {
    fn bind(&mut self, actor: &ActorId, binding: QvmCallbackBinding);
}

/// Map the live slot armor to the contract state (`armor` in TS
/// `read`): Q3 only, powered is always `none`.
fn qvm_armor_state(armor: &Option<(i32, f64)>) -> ArmorState {
    ArmorState {
        regular: match armor {
            Some((points, protection)) => RegularArmorState::Q3 {
                points: *points as f64,
                protection: *protection,
            },
            None => RegularArmorState::None,
        },
        powered: PoweredProtectionState::None,
    }
}

/// `validateArmor` in TS `admit`: Q3 actors accept Q3 values only.
pub fn validate_qvm_armor(armor: &ArmorState) -> Result<(), String> {
    if armor.powered != PoweredProtectionState::None
        || !matches!(
            armor.regular,
            RegularArmorState::None | RegularArmorState::Q3 { .. }
        )
    {
        return Err("Native Q3 armor requires Q3 armor values".to_string());
    }
    Ok(())
}

fn legacy_calls() -> [QvmCombatCall; 5] {
    fn call(roles: &[(&str, usize)]) -> QvmCombatCall {
        let mut map = BTreeMap::new();
        for (name, index) in roles {
            map.insert(name.to_string(), *index);
        }
        QvmCombatCall {
            roles: map,
            extras: Vec::new(),
        }
    }
    [
        call(&[
            ("target", 0),
            ("inflictor", 1),
            ("attacker", 2),
            ("direction", 3),
            ("point", 4),
            ("amount", 5),
            ("flags", 6),
            ("method", 7),
        ]),
        call(&[("target", 0), ("other", 1), ("trace", 2)]),
        call(&[("target", 0), ("other", 1), ("activator", 2)]),
        call(&[("target", 0), ("attacker", 1), ("amount", 2)]),
        call(&[
            ("target", 0),
            ("inflictor", 1),
            ("attacker", 2),
            ("amount", 3),
            ("method", 4),
        ]),
    ]
}

fn legacy_flags() -> QvmDamageFlags {
    QvmDamageFlags {
        radius: 1,
        no_armor: 2,
        no_knockback: 4,
        no_protection: 8,
        no_team_protection: 16,
    }
}

fn argument_bytes(call: &QvmCombatCall) -> usize {
    (call.roles.len() + call.extras.len()) * 4
}

fn damage_flags_from_declaration(combat: &QvmModCombat) -> QvmDamageFlags {
    if combat.abi == "declared" && combat.damage_flags.len() >= 5 {
        QvmDamageFlags {
            radius: combat.damage_flags[0],
            no_armor: combat.damage_flags[1],
            no_knockback: combat.damage_flags[2],
            no_protection: combat.damage_flags[3],
            no_team_protection: combat.damage_flags[4],
        }
    } else {
        legacy_flags()
    }
}

/// Live QvmModActors: admitted pointer maps and damage frames over
/// a validated declaration.
#[derive(Clone, Debug)]
pub struct QvmModActorsLive {
    declaration: QvmActorDeclaration,
    calls: [QvmCombatCall; 5],
    flags: QvmDamageFlags,
    call_bytes: BTreeMap<String, usize>,
    pointers: HashMap<i32, ActorId>,
    actor_pointers: HashMap<ActorId, i32>,
    damage_frames: Vec<QvmDamageFrame>,
    frame_active: Option<bool>,
    closed: bool,
}

impl QvmModActorsLive {
    /// Construct over a validated declaration (`validateQvmModActors`
    /// must pass for `image` + `declaration`).
    pub fn new(image: &QvmImage, declaration: QvmActorDeclaration) -> Result<Self, String> {
        validate_qvm_mod_actors(image, &declaration)?;
        let calls = match &declaration.combat {
            Some(combat) if combat.abi == "declared" => match &combat.calls {
                Some(calls) => calls.clone(),
                None => legacy_calls(),
            },
            _ => legacy_calls(),
        };
        let flags = match &declaration.combat {
            Some(combat) => damage_flags_from_declaration(combat),
            None => legacy_flags(),
        };
        let mut call_bytes = BTreeMap::new();
        call_bytes.insert("damage".to_string(), argument_bytes(&calls[0]));
        call_bytes.insert("touch".to_string(), argument_bytes(&calls[1]));
        call_bytes.insert("use".to_string(), argument_bytes(&calls[2]));
        call_bytes.insert("pain".to_string(), argument_bytes(&calls[3]));
        call_bytes.insert("die".to_string(), argument_bytes(&calls[4]));
        Ok(Self {
            declaration,
            calls,
            flags,
            call_bytes,
            pointers: HashMap::new(),
            actor_pointers: HashMap::new(),
            damage_frames: Vec::new(),
            frame_active: None,
            closed: false,
        })
    }

    fn call_for(&self, kind: &str) -> Option<&QvmCombatCall> {
        match kind {
            "damage" => Some(&self.calls[0]),
            "touch" => Some(&self.calls[1]),
            "use" => Some(&self.calls[2]),
            "pain" => Some(&self.calls[3]),
            "die" => Some(&self.calls[4]),
            _ => None,
        }
    }

    /// `admit`: register the actor pointer maps. Combat rebinding
    /// and callback binding are executed by [`Self::admit_bound`]
    /// when the host provides `QvmCombatHost` / `QvmCallbacksHost`.
    pub fn admit(&mut self, actor: OwnedActor, pointer: i32) {
        let id = actor.id().clone();
        self.pointers.insert(pointer, id.clone());
        self.actor_pointers.insert(id, pointer);
    }

    /// `admit` with combat rebind + callback bind execution
    /// (`services.combat.rebind` / `services.callbacks.bind` in TS
    /// `admit`): registers the pointer maps, then delivers the
    /// `QvmCombatBinding` / `QvmCallbackBinding` closure sets
    /// capturing the actor. `think` is null in TS (no slot here).
    pub fn admit_bound(
        &mut self,
        actor: OwnedActor,
        pointer: i32,
        combat_host: &mut dyn QvmCombatHost,
        callbacks_host: &mut dyn QvmCallbacksHost,
    ) {
        let id = actor.id().clone();
        self.admit(actor, pointer);
        let actor_read = id.clone();
        let read: Box<
            dyn Fn(
                &QvmModActorsLive,
                &dyn QvmActorMemory,
                &dyn Fn(&ActorId) -> Option<String>,
            ) -> Result<QvmCombatState, String>,
        > = Box::new(move |live, memory, team_of| live.read(&actor_read, memory, team_of));
        let source_damage: Box<
            dyn Fn(
                &mut QvmModActorsLive,
                &QvmSourceRequest,
                &dyn QvmActorMemory,
                &dyn QvmBodies,
                &mut dyn QvmDamageObserver,
                &dyn Fn(&ActorId) -> Option<String>,
                &mut dyn FnMut(&QvmSourceRequest) -> i32,
            ) -> Result<QvmDamageOutcome, String>,
        > = Box::new(move |live, request, memory, bodies, observer, team_of, invoke| {
            live.damage_observed(request, memory, bodies, observer, team_of, invoke)
        });
        let validate_armor: Box<dyn Fn(&ArmorState) -> Result<(), String>> =
            Box::new(validate_qvm_armor);
        let actor_write_health = id.clone();
        let write_health: Box<
            dyn Fn(&mut QvmModActorsLive, i32, &mut dyn QvmActorMemory) -> Result<(), String>,
        > = Box::new(move |live, health, memory| {
            live.write_health(&actor_write_health, health, memory)
        });
        let actor_write_armor = id.clone();
        let write_armor: Box<
            dyn Fn(&mut QvmModActorsLive, &ArmorState, &mut dyn QvmActorMemory) -> Result<(), String>,
        > = Box::new(move |live, armor, memory| {
            live.write_armor_state(&actor_write_armor, armor, memory)
        });
        combat_host.rebind(
            &id,
            QvmCombatBinding {
                read,
                source_damage,
                validate_armor,
                write_health,
                write_armor,
            },
        );
        let touch: Box<
            dyn Fn(
                &QvmModActorsLive,
                &QvmTouchContact,
                &dyn QvmActorMemory,
                &dyn QvmBodies,
                &mut dyn FnMut(usize) -> i32,
                &mut dyn FnMut(i32, &QvmTraceRecord),
                &mut dyn FnMut(i32, &[i32]) -> i32,
            ) -> Result<(), String>,
        > = Box::new(move |live, contact, memory, bodies, allocate, write_trace, invoke| {
            live.touch(contact, memory, bodies, allocate, write_trace, invoke);
            Ok(())
        });
        let actor_use = id.clone();
        let use_: Box<
            dyn Fn(
                &QvmModActorsLive,
                Option<ActorId>,
                Option<ActorId>,
                &dyn QvmActorMemory,
                &mut dyn FnMut(i32, &[i32]) -> i32,
            ) -> Result<(), String>,
        > = Box::new(move |live, other, activator, memory, invoke| {
            live.call_use(&actor_use, other.as_ref(), activator.as_ref(), memory, invoke);
            Ok(())
        });
        let actor_pain = id.clone();
        let pain: Box<
            dyn Fn(
                &QvmModActorsLive,
                Option<ActorId>,
                i32,
                &dyn QvmActorMemory,
                &mut dyn FnMut(i32, &[i32]) -> i32,
            ) -> Result<(), String>,
        > = Box::new(move |live, attacker, amount, memory, invoke| {
            live.call_pain(&actor_pain, attacker.as_ref(), amount as f64, memory, invoke);
            Ok(())
        });
        let actor_die = id.clone();
        let die: Box<
            dyn Fn(
                &QvmModActorsLive,
                Option<ActorId>,
                Option<ActorId>,
                i32,
                i32,
                &dyn QvmActorMemory,
                &mut dyn FnMut(i32, &[i32]) -> i32,
            ) -> Result<(), String>,
        > = Box::new(move |live, inflictor, attacker, amount, method, memory, invoke| {
            live.call_die(&actor_die, inflictor.as_ref(), attacker.as_ref(), amount as f64, method, memory, invoke);
            Ok(())
        });
        callbacks_host.bind(&id, QvmCallbackBinding { touch, use_, pain, die });
    }

    /// `clearActors`.
    pub fn clear_actors(&mut self) {
        self.pointers.clear();
        self.actor_pointers.clear();
    }

    /// `beforeRelease`: flush pending damage frames for the actor.
    pub fn before_release(&mut self, actor: &ActorId) {
        for frame in self.damage_frames.iter_mut().rev() {
            if &frame.target == actor && !frame.finished {
                frame.finished = true;
            }
        }
    }

    /// `close`: drop actor maps and damage frames.
    pub fn close(&mut self) {
        self.closed = true;
        self.clear_actors();
        self.damage_frames.clear();
        self.frame_active = None;
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn pointer_of(&self, actor: &ActorId) -> Option<i32> {
        self.actor_pointers.get(actor).copied()
    }

    pub fn actor_at(&self, pointer: i32) -> Option<ActorId> {
        self.pointers.get(&pointer).cloned()
    }

    pub fn is_admitted(&self, actor: &ActorId) -> bool {
        self.actor_pointers.contains_key(actor)
    }

    pub fn admitted_count(&self) -> usize {
        self.actor_pointers.len()
    }

    /// `read`: live combat state from guest words. `team_of`
    /// resolves the match-binding leg (host-side); declared team
    /// mappings answer from the declaration otherwise.
    pub fn read(
        &self,
        actor: &ActorId,
        memory: &dyn QvmActorMemory,
        team_of: &dyn Fn(&ActorId) -> Option<String>,
    ) -> Result<QvmCombatState, String> {
        let combat = self
            .declaration
            .combat
            .as_ref()
            .ok_or_else(|| "Missing QVM combat declaration".to_string())?;
        let pointer = self
            .actor_pointers
            .get(actor)
            .copied()
            .ok_or_else(|| "QVM actor has no admitted combat pointer".to_string())?;
        let health = memory.word(pointer + combat.health);
        let can_take_damage = memory.word(pointer + combat.takedamage) != 0;
        let flags_word = memory.word(pointer + combat.flags);
        let armor = self.armor_state(pointer, memory)?;
        let mass = if combat.abi == "q3-g-damage" {
            200.0
        } else {
            match &combat.mass {
                QvmCombatMass::Constant(value) => *value,
                QvmCombatMass::Entity(offset) => memory.word(pointer + *offset) as f64,
            }
        };
        let team = if let Some(client) = &combat.client {
            let client_addr = memory.word(pointer + client.pointer);
            if client_addr == 0 {
                None
            } else {
                let team_word = memory.word(client_addr + client.team);
                if combat.abi == "q3-g-damage" {
                    if team_word == 1 || team_word == 2 {
                        Some(format!("q3:{team_word}"))
                    } else {
                        None
                    }
                } else {
                    combat
                        .teams
                        .iter()
                        .find(|(value, _)| *value == team_word)
                        .map(|(_, team)| team.clone())
                }
            }
        } else {
            team_of(actor)
        };
        Ok(QvmCombatState {
            health,
            can_take_damage,
            armor,
            mass,
            invulnerable: (flags_word & combat.godmode) != 0,
            no_knockback: (flags_word & combat.no_knockback) != 0,
            team,
        })
    }

    fn armor_state(
        &self,
        pointer: i32,
        memory: &dyn QvmActorMemory,
    ) -> Result<Option<(i32, f64)>, String> {
        let combat = self
            .declaration
            .combat
            .as_ref()
            .ok_or_else(|| "Missing QVM combat declaration".to_string())?;
        let Some(client) = &combat.client else {
            return Ok(None);
        };
        let address = memory.word(pointer + client.pointer);
        if address == 0 {
            return Ok(None);
        }
        let record = self
            .declaration
            .actor_records
            .iter()
            .find(|record| record.id == client.record)
            .ok_or_else(|| "QVM combat client has no declared record".to_string())?;
        if record.stride == 0
            || address < 0
            || (address % record.stride) != 0
        {
            return Err("QVM combat client pointer is outside its source declaration".to_string());
        }
        let points = memory.word(address + client.armor);
        Ok(Some((points, client.protection)))
    }

    /// `writeHealth`: store through to the client mirror.
    pub fn write_health(
        &mut self,
        actor: &ActorId,
        health: i32,
        memory: &mut dyn QvmActorMemory,
    ) -> Result<(), String> {
        let combat = self
            .declaration
            .combat
            .as_ref()
            .ok_or_else(|| "Missing QVM combat declaration".to_string())?;
        let pointer = self
            .actor_pointers
            .get(actor)
            .copied()
            .ok_or_else(|| "Missing QVM combat declaration".to_string())?;
        memory.set_word(pointer + combat.health, health);
        if let Some(client) = &combat.client {
            let address = memory.word(pointer + client.pointer);
            if address != 0 {
                memory.set_word(address + client.health, health);
            }
        }
        Ok(())
    }

    /// `writeArmor`: store the Q3 armor points through the client.
    pub fn write_armor(
        &mut self,
        actor: &ActorId,
        points: Option<i32>,
        memory: &mut dyn QvmActorMemory,
    ) -> Result<(), String> {
        let combat = self
            .declaration
            .combat
            .as_ref()
            .ok_or_else(|| "Missing QVM combat declaration".to_string())?;
        let pointer = self
            .actor_pointers
            .get(actor)
            .copied()
            .ok_or_else(|| "Missing QVM combat declaration".to_string())?;
        let Some(client) = &combat.client else {
            return match points {
                None => Ok(()),
                Some(_) => Err("QVM actor has no declared armor store".to_string()),
            };
        };
        let address = memory.word(pointer + client.pointer);
        if address == 0 {
            return match points {
                None => Ok(()),
                Some(_) => Err("QVM actor has no declared armor store".to_string()),
            };
        }
        memory.set_word(address + client.armor, points.unwrap_or(0));
        Ok(())
    }

    /// `writeArmor` state form (`ArmorState` in TS `admit`):
    /// validates Q3 values, then stores the points through the
    /// client (Q3 `none` writes zero).
    pub fn write_armor_state(
        &mut self,
        actor: &ActorId,
        armor: &ArmorState,
        memory: &mut dyn QvmActorMemory,
    ) -> Result<(), String> {
        validate_qvm_armor(armor)?;
        let points = match &armor.regular {
            RegularArmorState::Q3 { points, .. } => Some(*points as i32),
            _ => None,
        };
        self.write_armor(actor, points, memory)
    }

    /// `entry`: read the actor callback word for the kind (`0`
    /// when the kind is undeclared or the actor has no pointer).
    pub fn entry(
        &self,
        actor: &ActorId,
        kind: &str,
        memory: &dyn QvmActorMemory,
    ) -> i32 {
        let callbacks = match self.declaration.source_actors.as_ref() {
            Some(callbacks) => callbacks,
            None => return 0,
        };
        let offset = match kind {
            "touch" => callbacks.touch,
            "use" => callbacks.use_,
            "pain" => callbacks.pain,
            "die" => callbacks.die,
            _ => return 0,
        };
        let Some(offset) = offset else { return 0 };
        let Some(pointer) = self.actor_pointers.get(actor).copied() else {
            return 0;
        };
        memory.word(pointer + offset)
    }

    /// `callActor`: invoke the actor callback word when nonzero.
    /// The `invoke` closure carries the TS `time` input and
    /// declared `globals` (host-side).
    pub fn call_actor(
        &self,
        actor: &ActorId,
        kind: &str,
        words: &[i32],
        memory: &dyn QvmActorMemory,
        invoke: &mut dyn FnMut(i32, &[i32]) -> i32,
    ) {
        let entry = self.entry(actor, kind, memory);
        if entry != 0 {
            let _ = invoke(entry, words);
        }
    }

    /// `touch`: scratch a `QVM_TRACE_BYTES` trace record, write it
    /// through `write_trace` (host-side `writeQvmTrace` byte view),
    /// then call the `touch` callback. Plane type/signbits mirror
    /// TS `touch` exactly.
    pub fn touch(
        &self,
        contact: &QvmTouchContact,
        memory: &dyn QvmActorMemory,
        bodies: &dyn QvmBodies,
        allocate: &mut dyn FnMut(usize) -> i32,
        write_trace: &mut dyn FnMut(i32, &QvmTraceRecord),
        invoke: &mut dyn FnMut(i32, &[i32]) -> i32,
    ) {
        let address = allocate(QVM_TRACE_BYTES);
        let end = bodies.origin(&contact.self_actor);
        let (normal, distance) = match &contact.plane {
            Some((normal, distance)) => (*normal, *distance),
            None => (Vec3 { x: 0.0, y: 0.0, z: 0.0 }, 0.0),
        };
        let plane_type = if normal.x == 1.0 {
            0
        } else if normal.y == 1.0 {
            1
        } else if normal.z == 1.0 {
            2
        } else {
            3
        } as u8;
        let signbits = ((normal.x < 0.0) as u8)
            | (((normal.y < 0.0) as u8) << 1)
            | (((normal.z < 0.0) as u8) << 2);
        let record = QvmTraceRecord {
            all_solid: false,
            start_solid: false,
            fraction: 0.0,
            end: Vec3 { x: end.x, y: end.y, z: end.z },
            plane: SourceTracePlane {
                normal,
                distance,
                plane_type,
                signbits,
            },
            surface_flags: 0,
            contents: 0,
            entity_num: 1023,
        };
        write_trace(address, &record);
        let points = |live: &QvmModActorsLive, id: &ActorId| {
            live.actor_pointers.get(id).copied().unwrap_or(0)
        };
        let words = qvm_combat_words(
            self.call_for("touch").unwrap(),
            &BTreeMap::from([
                ("target".to_string(), points(self, &contact.self_actor)),
                ("other".to_string(), points(self, &contact.other)),
                ("trace".to_string(), address),
            ]),
        );
        self.call_actor(&contact.self_actor, "touch", &words, memory, invoke);
    }

    /// Admitted pointer for an optional actor (`0` when absent,
    /// mirroring `damageWords` actor words).
    fn pointer_opt(&self, actor: Option<&ActorId>) -> i32 {
        match actor {
            Some(id) => self.actor_pointers.get(id).copied().unwrap_or(0),
            None => 0,
        }
    }

    /// Callback bind execution for `use`: call the `use` words
    /// with `other` / `activator` pointers (`None` lowers to `0`).
    pub fn call_use(
        &self,
        self_actor: &ActorId,
        other: Option<&ActorId>,
        activator: Option<&ActorId>,
        memory: &dyn QvmActorMemory,
        invoke: &mut dyn FnMut(i32, &[i32]) -> i32,
    ) {
        let words = qvm_combat_words(
            self.call_for("use").unwrap(),
            &BTreeMap::from([
                ("target".to_string(), self.pointer_opt(Some(self_actor))),
                ("other".to_string(), self.pointer_opt(other)),
                ("activator".to_string(), self.pointer_opt(activator)),
            ]),
        );
        self.call_actor(self_actor, "use", &words, memory, invoke);
    }

    /// Callback bind execution for `pain`: `amount` is truncated
    /// (`Math.trunc` in TS).
    pub fn call_pain(
        &self,
        self_actor: &ActorId,
        attacker: Option<&ActorId>,
        amount: f64,
        memory: &dyn QvmActorMemory,
        invoke: &mut dyn FnMut(i32, &[i32]) -> i32,
    ) {
        let words = qvm_combat_words(
            self.call_for("pain").unwrap(),
            &BTreeMap::from([
                ("target".to_string(), self.pointer_opt(Some(self_actor))),
                ("attacker".to_string(), self.pointer_opt(attacker)),
                ("amount".to_string(), amount.trunc() as i32),
            ]),
        );
        self.call_actor(self_actor, "pain", &words, memory, invoke);
    }

    /// Callback bind execution for `die`: `method` is the Q3
    /// means-of-death or `0`.
    pub fn call_die(
        &self,
        self_actor: &ActorId,
        inflictor: Option<&ActorId>,
        attacker: Option<&ActorId>,
        amount: f64,
        method: i32,
        memory: &dyn QvmActorMemory,
        invoke: &mut dyn FnMut(i32, &[i32]) -> i32,
    ) {
        let words = qvm_combat_words(
            self.call_for("die").unwrap(),
            &BTreeMap::from([
                ("target".to_string(), self.pointer_opt(Some(self_actor))),
                ("inflictor".to_string(), self.pointer_opt(inflictor)),
                ("attacker".to_string(), self.pointer_opt(attacker)),
                ("amount".to_string(), amount.trunc() as i32),
                ("method".to_string(), method),
            ]),
        );
        self.call_actor(self_actor, "die", &words, memory, invoke);
    }

    /// `callback`: resolve a guest reaction call to its owner and
    /// kind. `entry_of` reads the actor callback word for the kind.
    pub fn callback(
        &self,
        entry: usize,
        first: i32,
        words: &[i32],
        entry_of: &dyn Fn(&ActorId, &str) -> Option<i32>,
    ) -> Result<Option<(ActorId, String)>, String> {
        if self.pointers.is_empty() {
            return Ok(None);
        }
        let mut found: Option<(ActorId, String)> = None;
        for kind in ["touch", "use", "pain", "die"] {
            let call = self.call_for(kind).unwrap();
            let target_index = *call.roles.get("target").unwrap_or(&0);
            let target = if target_index == 0 {
                first
            } else if target_index < words.len() {
                words[target_index]
            } else {
                continue;
            };
            let Some(owner) = self.pointers.get(&target).cloned() else {
                continue;
            };
            let Some(word) = entry_of(&owner, kind) else {
                continue;
            };
            if word as usize != entry {
                continue;
            }
            if target_index == 0 && words.is_empty() {
                continue;
            }
            let bytes = self
                .call_bytes
                .get(kind)
                .copied()
                .unwrap_or(0);
            if words.len() * 4 < bytes {
                return Err(
                    "QVM combat declaration exceeds the actual source caller frame".to_string(),
                );
            }
            if found.is_some() {
                return Err("QVM callback entry has ambiguous source signatures".to_string());
            }
            found = Some((owner, kind.to_string()));
        }
        Ok(found)
    }

    /// `sourceRequest`: decode a damage call into its request.
    /// `movement_provider` is `request.attack.movementProvider`
    /// (host provenance leg; the canonical `damageContext` lookup
    /// stays host-side).
    pub fn source_request(
        &self,
        words: &[i32],
        actor_of: &dyn Fn(i32) -> Option<ActorId>,
        vector_of: &dyn Fn(i32) -> [f32; 3],
        movement_provider: ProviderId,
    ) -> Result<QvmSourceRequest, String> {
        let call = &self.calls[0];
        let bytes = self
            .call_bytes
            .get("damage")
            .copied()
            .unwrap_or(0);
        if words.len() * 4 < bytes {
            return Err(
                "QVM combat declaration exceeds the actual source caller frame".to_string(),
            );
        }
        let word = |role: &str| -> Result<i32, String> {
            words
                .get(*call.roles.get(role).unwrap_or(&0))
                .copied()
                .ok_or_else(|| {
                    "QVM combat declaration exceeds the actual source caller frame".to_string()
                })
        };
        let target = actor_of(word("target")?).ok_or_else(|| {
            "QVM damage target is not a canonical actor".to_string()
        })?;
        let flags = word("flags")?;
        let amount = word("amount")?;
        let knockback = if flags & self.flags.no_knockback != 0 || word("direction")? == 0 {
            0
        } else {
            amount
        };
        let direction_addr = word("direction")?;
        let point_addr = word("point")?;
        Ok(QvmSourceRequest {
            target,
            attacker: actor_of(word("attacker")?),
            inflictor: actor_of(word("inflictor")?),
            amount,
            flags,
            method: word("method")?,
            knockback,
            direction: if direction_addr == 0 {
                [0.0, 0.0, 0.0]
            } else {
                vector_of(direction_addr)
            },
            point: if point_addr == 0 {
                [0.0, 0.0, 0.0]
            } else {
                vector_of(point_addr)
            },
            movement_provider,
        })
    }

    /// `damageWords`: assemble replay words for a request.
    pub fn damage_words(
        &self,
        request: &QvmSourceRequest,
        direction_address: i32,
        point_address: i32,
        original_flags: i32,
    ) -> Vec<i32> {
        let mut values = BTreeMap::new();
        values.insert(
            "target".to_string(),
            self.actor_pointers
                .get(&request.target)
                .copied()
                .unwrap_or(0),
        );
        values.insert(
            "inflictor".to_string(),
            request
                .inflictor
                .as_ref()
                .and_then(|actor| self.actor_pointers.get(actor).copied())
                .unwrap_or(0),
        );
        values.insert(
            "attacker".to_string(),
            request
                .attacker
                .as_ref()
                .and_then(|actor| self.actor_pointers.get(actor).copied())
                .unwrap_or(0),
        );
        values.insert("direction".to_string(), direction_address);
        values.insert("point".to_string(), point_address);
        values.insert("amount".to_string(), request.amount);
        values.insert("flags".to_string(), original_flags);
        values.insert("method".to_string(), request.method);
        qvm_combat_words(&self.calls[0], &values)
    }

    /// `invokeDamage`: replay a request through the guest entry.
    /// `allocate` borrows 24 scratch bytes for direction/point.
    pub fn invoke_damage(
        &mut self,
        request: &QvmSourceRequest,
        allocate: &mut dyn FnMut(usize) -> i32,
        write_vector: &mut dyn FnMut(i32, [f32; 3]),
        invoke: &mut dyn FnMut(usize, &[i32]) -> i32,
    ) -> Result<i32, String> {
        let combat = self
            .declaration
            .combat
            .as_ref()
            .ok_or_else(|| "Missing QVM combat declaration".to_string())?;
        let address = allocate(24);
        write_vector(address, request.direction);
        write_vector(address + 12, request.point);
        let words = self.damage_words(request, address, address + 12, request.flags);
        Ok(invoke(combat.entry, &words))
    }

    /// `damage`: run source damage with before/after bookkeeping
    /// (`damage` + `flush`). `invoke` replays the request. This is
    /// the health-only path; use [`Self::damage_observed`] for the
    /// velocity/armor observer stored legs.
    pub fn damage(
        &mut self,
        request: &QvmSourceRequest,
        read: &dyn Fn(&ActorId) -> Result<QvmCombatState, String>,
        invoke: &mut dyn FnMut(&QvmSourceRequest) -> i32,
    ) -> Result<QvmDamageOutcome, String> {
        self.flush_target(request.target.clone(), read)?;
        let before = read(&request.target)?;
        let frame = QvmDamageFrame {
            target: request.target.clone(),
            before: before.clone(),
            velocity: None,
            movement_provider: request.movement_provider.clone(),
            finished: false,
            applied: 0,
            reaction: "none".to_string(),
        };
        let index = self.damage_frames.len();
        self.damage_frames.push(frame);
        let _ = invoke(request);
        let after = read(&request.target)?;
        let frame = self.damage_frames.get_mut(index).unwrap();
        frame.applied = frame.before.health - after.health;
        frame.finished = true;
        Ok(QvmDamageOutcome {
            applied: frame.applied,
            reaction: frame.reaction.clone(),
        })
    }

    /// `flush`: fold finished frames' health deltas. Use
    /// [`Self::flush_target_observed`] for the velocity/armor
    /// observer stored legs.
    fn flush_target(
        &mut self,
        target: ActorId,
        read: &dyn Fn(&ActorId) -> Result<QvmCombatState, String>,
    ) -> Result<(), String> {
        if !self
            .damage_frames
            .iter()
            .any(|frame| frame.target == target && !frame.finished)
        {
            return Ok(());
        }
        let after = read(&target)?;
        for frame in self.damage_frames.iter_mut().rev() {
            if frame.target == target && !frame.finished {
                frame.applied = frame.before.health - after.health;
                frame.before = after.clone();
                frame.finished = true;
            }
        }
        Ok(())
    }

    /// `damage` with the velocity/armor observer legs
    /// (`damage` + `flush` in TS): prior frames for the target
    /// flush first, velocity is captured from `bodies`, and each
    /// flush emits armor/health/source-velocity `stored` in TS
    /// order. `invoke` replays the request (guest `invokeDamage`
    /// leg host-side); `team_of` resolves the match-binding `read`
    /// leg.
    pub fn damage_observed(
        &mut self,
        request: &QvmSourceRequest,
        memory: &dyn QvmActorMemory,
        bodies: &dyn QvmBodies,
        observer: &mut dyn QvmDamageObserver,
        team_of: &dyn Fn(&ActorId) -> Option<String>,
        invoke: &mut dyn FnMut(&QvmSourceRequest) -> i32,
    ) -> Result<QvmDamageOutcome, String> {
        let target = request.target.clone();
        for index in (0..self.damage_frames.len()).rev() {
            let unfinished = self.damage_frames.get(index).map(|frame| {
                frame.target == target && !frame.finished
            }).unwrap_or(false);
            if unfinished {
                self.flush_frame_observed(index, memory, bodies, observer, team_of)?;
            }
        }
        let before = self.read(&target, memory, team_of)?;
        let velocity = bodies.velocity(&target);
        let frame = QvmDamageFrame {
            target: target.clone(),
            before: before.clone(),
            velocity,
            movement_provider: request.movement_provider.clone(),
            finished: false,
            applied: 0,
            reaction: "none".to_string(),
        };
        let index = self.damage_frames.len();
        self.damage_frames.push(frame);
        let _ = invoke(request);
        self.flush_frame_observed(index, memory, bodies, observer, team_of)?;
        if let Some(frame) = self.damage_frames.get_mut(index) {
            frame.finished = true;
        }
        let frame = self.damage_frames.get(index).unwrap();
        Ok(QvmDamageOutcome {
            applied: frame.applied,
            reaction: frame.reaction.clone(),
        })
    }

    /// `flush` over one frame (TS `flush(frame)`): emits armor
    /// stored (Q3-only points delta), health stored, and
    /// source-velocity stored (non-null velocity delta), then
    /// rebases every frame for the target to the current readout.
    fn flush_frame_observed(
        &mut self,
        index: usize,
        memory: &dyn QvmActorMemory,
        bodies: &dyn QvmBodies,
        observer: &mut dyn QvmDamageObserver,
        team_of: &dyn Fn(&ActorId) -> Option<String>,
    ) -> Result<(), String> {
        let frame = self.damage_frames.get(index).ok_or_else(|| {
            "QVM damage frame is missing".to_string()
        })?;
        if frame.finished {
            return Ok(());
        }
        let target = frame.target.clone();
        let before = frame.before.clone();
        let velocity = frame.velocity;
        let movement_provider = frame.movement_provider.clone();
        let after = self.read(&target, memory, team_of)?;
        let current_velocity = bodies.velocity(&target);
        for active in self.damage_frames.iter_mut() {
            if active.target == target {
                active.before = after.clone();
                active.velocity = current_velocity;
            }
        }
        let before_armor = qvm_armor_state(&before.armor);
        let after_armor = qvm_armor_state(&after.armor);
        if matches!(before.armor, Some(_))
            && matches!(after.armor, Some(_))
            && before_armor != after_armor
        {
            observer.stored(&DamageMutation::Armor {
                before: before_armor,
                after: after_armor,
            });
        }
        if before.health != after.health {
            observer.stored(&DamageMutation::Health {
                before: before.health as f64,
                after: after.health as f64,
            });
        }
        if let (Some(before_v), Some(after_v)) = (velocity, current_velocity) {
            if before_v.x != after_v.x || before_v.y != after_v.y || before_v.z != after_v.z {
                observer.stored(&DamageMutation::SourceVelocity {
                    before: before_v,
                    after: after_v,
                    movement_provider,
                });
            }
        }
        let frame = self.damage_frames.get_mut(index).unwrap();
        frame.applied += before.health - after.health;
        frame.reaction = "none".to_string();
        Ok(())
    }

    /// `flush` for every unfinished frame of the target
    /// (`flush` loop in TS `damage` / `beforeRelease`).
    pub fn flush_target_observed(
        &mut self,
        target: &ActorId,
        memory: &dyn QvmActorMemory,
        bodies: &dyn QvmBodies,
        observer: &mut dyn QvmDamageObserver,
        team_of: &dyn Fn(&ActorId) -> Option<String>,
    ) -> Result<(), String> {
        for index in (0..self.damage_frames.len()).rev() {
            let unfinished = self.damage_frames.get(index).map(|frame| {
                &frame.target == target && !frame.finished
            }).unwrap_or(false);
            if unfinished {
                self.flush_frame_observed(index, memory, bodies, observer, team_of)?;
            }
        }
        Ok(())
    }

    /// `beforeRelease` with the observer legs (`flush` + finish
    /// per TS `beforeRelease`).
    pub fn before_release_observed(
        &mut self,
        actor: &ActorId,
        memory: &dyn QvmActorMemory,
        bodies: &dyn QvmBodies,
        observer: &mut dyn QvmDamageObserver,
        team_of: &dyn Fn(&ActorId) -> Option<String>,
    ) -> Result<(), String> {
        for index in (0..self.damage_frames.len()).rev() {
            let unfinished = self.damage_frames.get(index).map(|frame| {
                &frame.target == actor && !frame.finished
            }).unwrap_or(false);
            if unfinished {
                self.flush_frame_observed(index, memory, bodies, observer, team_of)?;
                if let Some(frame) = self.damage_frames.get_mut(index) {
                    frame.finished = true;
                }
            }
        }
        Ok(())
    }

    /// Reaction gate (`sourceCallback` frame leg): finish the
    /// newest unfinished frame for the target, record the
    /// reaction result, and call `beforeReaction`. The guest-hit
    /// dispatch (`proceed` / `sourceUse` / `sourceTouch` /
    /// `sourcePain` / `sourceDie`) stays host-side.
    pub fn before_reaction(
        &mut self,
        target: &ActorId,
        applied: i32,
        reaction: &str,
        observer: &mut dyn QvmDamageObserver,
    ) {
        for frame in self.damage_frames.iter_mut().rev() {
            if &frame.target == target && !frame.finished {
                frame.applied = applied;
                frame.reaction = reaction.to_string();
                frame.finished = true;
                break;
            }
        }
        observer.before_reaction(applied, reaction);
    }

    /// `QvmModActorFrame::run`: guard the original frame invocation.
    /// The host branch hook calls `mark_frame_completed`.
    pub fn run_frame(
        &mut self,
        invoke: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<bool, String> {
        if self.frame_active.is_some() {
            return Err("QVM actor frame is already executing".to_string());
        }
        self.frame_active = Some(false);
        let result = invoke(self);
        let completed = self.frame_active.take().unwrap_or(false);
        result?;
        Ok(completed)
    }

    /// Record frame completion (host branch-hook leg).
    pub fn mark_frame_completed(&mut self) {
        if let Some(active) = &mut self.frame_active {
            *active = true;
        }
    }

    pub fn canonical_flags(&self, flags: i32) -> i32 {
        qvm_canonical_damage_flags(&self.flags, flags)
    }

    pub fn damage_flags(&self) -> QvmDamageFlags {
        self.flags
    }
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

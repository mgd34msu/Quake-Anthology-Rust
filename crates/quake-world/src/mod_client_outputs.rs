// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod client output publication.
//! Port of `src/world/session/mod-client-outputs.ts`.

use std::collections::{HashMap, HashSet};

use quake_contracts::identity::{ActorId, ProviderId};

use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::mod_client_outputs::{
    ModClientMovementOutputs, ModClientOutput, ModClientOutputChannel, ModClientOutputDeclaration,
};

pub trait ModClientOutputLease {
    /// Publish detached values after an original invocation commits its source fields.
    fn publish(&mut self, actor: &ActorId, outputs: &[ModClientOutput]) -> Result<(), String>;
    fn release(&mut self, actor: &ActorId);
    fn close(&mut self);
}

fn to_int32(value: f64) -> i32 {
    ((value.trunc() as i64) as u32) as i32
}

pub fn read_mod_client_outputs<S, V>(
    declarations: &[ModClientOutputDeclaration<S, V>],
    scalar: &mut impl FnMut(&S) -> f64,
    vector: &mut impl FnMut(&V) -> Vec3,
) -> Result<Vec<ModClientOutput>, String> {
    let mut outputs = Vec::new();
    for declaration in declarations {
        match declaration {
            ModClientOutputDeclaration::BodyShape { min, max } => {
                outputs.push(ModClientOutput::BodyShape {
                    value: Bounds {
                        min: vector(min),
                        max: vector(max),
                    },
                });
            }
            ModClientOutputDeclaration::ViewOffset { field } => {
                outputs.push(ModClientOutput::ViewOffset {
                    value: vector(field),
                });
            }
            ModClientOutputDeclaration::ViewOffsetHeight { height } => {
                outputs.push(ModClientOutput::ViewOffset {
                    value: Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: scalar(height) as f32,
                    },
                });
            }
            ModClientOutputDeclaration::MovementMode {
                field,
                mask,
                values,
            } => {
                let raw = scalar(field);
                check_raw(raw, *mask)?;
                let value = mask_value(raw, *mask);
                match values.iter().find(|entry| entry.value == value) {
                    Some(selected) => outputs.push(ModClientOutput::MovementMode {
                        value: selected.mode,
                    }),
                    None => {
                        return Err(format!("Undeclared source movement mode {value}"));
                    }
                }
            }
            ModClientOutputDeclaration::Stance {
                field,
                mask,
                values,
            } => {
                let raw = scalar(field);
                check_raw(raw, *mask)?;
                let value = mask_value(raw, *mask);
                match values.iter().find(|entry| entry.value == value) {
                    Some(selected) => outputs.push(ModClientOutput::Stance {
                        value: selected.crouched,
                    }),
                    None => {
                        return Err(format!("Undeclared source client stance {value}"));
                    }
                }
            }
        }
    }
    Ok(outputs)
}

fn check_raw(raw: f64, mask: Option<f64>) -> Result<(), String> {
    if !raw.is_finite()
        || mask.is_some_and(|_mask| {
            raw.fract() != 0.0 || raw < -0x8000_0000_i64 as f64 || raw > 0xffff_ffff_i64 as f64
        })
    {
        return Err(
            "Client output requires a finite source value, integral when masked".to_string(),
        );
    }
    Ok(())
}

fn mask_value(raw: f64, mask: Option<f64>) -> f64 {
    match mask {
        None => raw,
        Some(mask) => ((to_int32(raw) & to_int32(mask)) as u32) as f64,
    }
}

pub fn validate_mod_client_outputs<S, V>(
    declarations: &[ModClientOutputDeclaration<S, V>],
    check_scalar: &impl Fn(&S) -> Result<(), String>,
    check_vector: &impl Fn(&V) -> Result<(), String>,
) -> Result<(), String> {
    let mut kinds: HashSet<&str> = HashSet::new();
    for declaration in declarations {
        if !kinds.insert(declaration.channel().kind()) {
            return Err("Duplicate source client output channel".to_string());
        }
    }
    for declaration in declarations {
        match declaration {
            ModClientOutputDeclaration::BodyShape { min, max } => {
                check_vector(min)?;
                check_vector(max)?;
            }
            ModClientOutputDeclaration::ViewOffset { field } => {
                check_vector(field)?;
            }
            ModClientOutputDeclaration::ViewOffsetHeight { height } => {
                check_scalar(height)?;
            }
            ModClientOutputDeclaration::MovementMode {
                field,
                mask,
                values,
            } => {
                check_scalar(field)?;
                let mask = match mask {
                    None => None,
                    Some(mask) => {
                        let mask = *mask;
                        if mask.fract() != 0.0 || mask <= 0.0 || mask > 0xffff_ffff_i64 as f64 {
                            return Err("Invalid source client output mask".to_string());
                        }
                        Some(mask)
                    }
                };
                if let Some(mask) = mask {
                    mask_values_escape(values.iter().map(|entry| entry.value), mask)?;
                }
                check_values(values.iter().map(|entry| entry.value))?;
            }
            ModClientOutputDeclaration::Stance {
                field,
                mask,
                values,
            } => {
                check_scalar(field)?;
                let mask = match mask {
                    None => None,
                    Some(mask) => {
                        let mask = *mask;
                        if mask.fract() != 0.0 || mask <= 0.0 || mask > 0xffff_ffff_i64 as f64 {
                            return Err("Invalid source client output mask".to_string());
                        }
                        Some(mask)
                    }
                };
                if let Some(mask) = mask {
                    mask_values_escape(values.iter().map(|entry| entry.value), mask)?;
                }
                check_values(values.iter().map(|entry| entry.value))?;
            }
        }
    }
    Ok(())
}

fn mask_values_escape(values: impl Iterator<Item = f64>, mask: f64) -> Result<(), String> {
    for entry in values {
        if entry.fract() != 0.0
            || entry < 0.0
            || entry > 0xffff_ffff_i64 as f64
            || (((to_int32(entry) & to_int32(mask)) as u32) as f64) != entry
        {
            return Err("Source output values escape their declared mask".to_string());
        }
    }
    Ok(())
}

fn check_values(values: impl Iterator<Item = f64>) -> Result<(), String> {
    let values: Vec<f64> = values.collect();
    if values.is_empty()
        || values.iter().any(|value| !value.is_finite())
        || (0..values.len()).any(|i| (0..i).any(|j| values[i] == values[j]))
    {
        return Err("Ambiguous source client output values".to_string());
    }
    Ok(())
}

fn vector(value: Vec3) -> Result<Vec3, String> {
    if ![value.x, value.y, value.z]
        .iter()
        .all(|component| component.is_finite())
    {
        return Err("Client output vector must be finite".to_string());
    }
    Ok(value)
}

/// Detached copies for publication; movement-mode and stance pass through.
fn detached(output: ModClientOutput) -> Result<ModClientOutput, String> {
    match output {
        ModClientOutput::BodyShape { value } => {
            let min = vector(value.min)?;
            let max = vector(value.max)?;
            if min.x > max.x || min.y > max.y || min.z > max.z {
                return Err("Client body output has backwards bounds".to_string());
            }
            Ok(ModClientOutput::BodyShape {
                value: Bounds { min, max },
            })
        }
        ModClientOutput::ViewOffset { value } => Ok(ModClientOutput::ViewOffset {
            value: vector(value)?,
        }),
        other => Ok(other),
    }
}

struct Entry {
    owner: ProviderId,
    token: u64,
    values: HashMap<ActorId, ModClientOutput>,
}

/// Original component checkpoints own the fields; leases retain only their live publication.
pub struct ModClientOutputs<'a> {
    live: &'a dyn Fn(&ActorId) -> bool,
    owners: HashMap<ModClientOutputChannel, Entry>,
    leases: HashMap<u64, Vec<ModClientOutputChannel>>,
    next_lease: u64,
}

impl<'a> ModClientOutputs<'a> {
    pub fn new(live: &'a dyn Fn(&ActorId) -> bool) -> Self {
        Self {
            live,
            owners: HashMap::new(),
            leases: HashMap::new(),
            next_lease: 1,
        }
    }

    fn lease_entries(&self, lease: u64) -> Option<&Vec<ModClientOutputChannel>> {
        let channels = self.leases.get(&lease)?;
        if channels
            .iter()
            .any(|channel| !self.owners.contains_key(channel))
        {
            return None;
        }
        Some(channels)
    }

    pub fn claim(
        &mut self,
        owner: ProviderId,
        channels: &[ModClientOutputChannel],
    ) -> Result<u64, String> {
        let unique: HashSet<ModClientOutputChannel> = channels.iter().copied().collect();
        if unique.len() != channels.len() {
            return Err("Duplicate component client output channel".to_string());
        }
        for channel in channels {
            if let Some(previous) = self.owners.get(channel) {
                return Err(format!(
                    "Client {} is already owned by {}; {owner} cannot also claim it",
                    channel.kind(),
                    previous.owner
                ));
            }
        }
        let lease = self.next_lease;
        self.next_lease += 1;
        for channel in channels {
            self.owners.insert(
                *channel,
                Entry {
                    owner: owner.clone(),
                    token: lease,
                    values: HashMap::new(),
                },
            );
        }
        self.leases.insert(lease, channels.to_vec());
        Ok(lease)
    }

    pub fn publish(
        &mut self,
        lease: u64,
        actor: &ActorId,
        outputs: &[ModClientOutput],
    ) -> Result<(), String> {
        let channels = self.lease_entries(lease).cloned().unwrap_or_default();
        if !self.lease_current(lease) {
            return Err("Component client output owner is retired".to_string());
        }
        if !(self.live)(actor) {
            return Err("Component client output requires the current client actor".to_string());
        }
        if outputs.len() != channels.len() {
            return Err("Client output publication differs from its declared channels".to_string());
        }
        let mut kinds: HashSet<ModClientOutputChannel> = HashSet::new();
        for output in outputs {
            if !kinds.insert(output.channel()) {
                return Err(
                    "Client output publication differs from its declared channels".to_string(),
                );
            }
        }
        let mut validated = Vec::new();
        for output in outputs {
            let channel = output.channel();
            if !channels.contains(&channel) {
                return Err("Undeclared component client output".to_string());
            }
            validated.push((channel, detached(output.clone())?));
        }
        for (channel, value) in validated {
            if let Some(entry) = self.owners.get_mut(&channel) {
                entry.values.insert(actor.clone(), value);
            }
        }
        Ok(())
    }

    pub fn release(&mut self, lease: u64, actor: &ActorId) {
        if let Some(channels) = self.leases.get(&lease).cloned() {
            for channel in channels {
                if let Some(entry) = self.owners.get_mut(&channel) {
                    entry.values.remove(actor);
                }
            }
        }
    }

    pub fn close_lease(&mut self, lease: u64) {
        if let Some(channels) = self.leases.remove(&lease) {
            for channel in channels {
                if let Some(entry) = self.owners.get(&channel) {
                    if entry.token == lease {
                        self.owners.remove(&channel);
                    }
                }
            }
        }
    }

    fn lease_current(&self, lease: u64) -> bool {
        match self.leases.get(&lease) {
            None => false,
            Some(channels) => channels.iter().all(|channel| {
                self.owners
                    .get(channel)
                    .is_some_and(|entry| entry.token == lease)
            }),
        }
    }

    pub fn read(&self, actor: &ActorId) -> Option<ModClientMovementOutputs> {
        if self.owners.is_empty() {
            return None;
        }
        let view = self
            .owners
            .get(&ModClientOutputChannel::ViewOffset)
            .and_then(|entry| entry.values.get(actor));
        let mode = self
            .owners
            .get(&ModClientOutputChannel::MovementMode)
            .and_then(|entry| entry.values.get(actor));
        let stance = self
            .owners
            .get(&ModClientOutputChannel::Stance)
            .and_then(|entry| entry.values.get(actor));
        let body = self
            .owners
            .get(&ModClientOutputChannel::BodyShape)
            .and_then(|entry| entry.values.get(actor));
        if view.is_none() && mode.is_none() && stance.is_none() && body.is_none() {
            return None;
        }
        if !(self.live)(actor) {
            return None;
        }
        Some(ModClientMovementOutputs {
            view_offset: match view {
                Some(ModClientOutput::ViewOffset { value }) => Some(*value),
                _ => None,
            },
            mode: match mode {
                Some(ModClientOutput::MovementMode { value }) => Some(*value),
                _ => None,
            },
            stance: match stance {
                Some(ModClientOutput::Stance { value }) => Some(*value),
                _ => None,
            },
            body_bounds: match body {
                Some(ModClientOutput::BodyShape { value }) => Some(*value),
                _ => None,
            },
        })
    }

    pub fn release_actor(&mut self, actor: &ActorId) {
        for entry in self.owners.values_mut() {
            entry.values.remove(actor);
        }
    }

    pub fn close(&mut self) {
        for entry in self.owners.values_mut() {
            entry.values.clear();
        }
        self.owners.clear();
    }
}

pub struct SourceModClientOutputs<S, V, L> {
    owner: ProviderId,
    declarations: Vec<ModClientOutputDeclaration<S, V>>,
    claim: Option<Box<dyn FnMut(&ProviderId, &[ModClientOutputChannel]) -> L>>,
    read_scalar: Box<dyn FnMut(&ActorId, &S) -> f64>,
    read_vector: Box<dyn FnMut(&ActorId, &V) -> Vec3>,
    lease: Option<L>,
    actors: HashSet<ActorId>,
}

impl<S, V, L> SourceModClientOutputs<S, V, L>
where
    L: ModClientOutputLease,
{
    pub fn new(
        owner: ProviderId,
        declarations: Vec<ModClientOutputDeclaration<S, V>>,
        claim: Option<Box<dyn FnMut(&ProviderId, &[ModClientOutputChannel]) -> L>>,
        read_scalar: Box<dyn FnMut(&ActorId, &S) -> f64>,
        read_vector: Box<dyn FnMut(&ActorId, &V) -> Vec3>,
    ) -> Result<Self, String> {
        if !declarations.is_empty() && claim.is_none() {
            return Err("Declared client outputs require a destination output owner".to_string());
        }
        Ok(Self {
            owner,
            declarations,
            claim,
            read_scalar,
            read_vector,
            lease: None,
            actors: HashSet::new(),
        })
    }

    pub fn enabled(&self) -> bool {
        !self.declarations.is_empty()
    }

    pub fn has(&self, actor: &ActorId) -> bool {
        self.actors.contains(actor)
    }

    pub fn publish(&mut self, actor: &ActorId) -> Result<(), String> {
        if self.declarations.is_empty() {
            return Ok(());
        }
        let values = {
            let scalar = &mut self.read_scalar;
            let vector = &mut self.read_vector;
            read_mod_client_outputs(
                &self.declarations,
                &mut |field| scalar(actor, field),
                &mut |field| vector(actor, field),
            )?
        };
        if self.lease.is_none() {
            let Some(claim) = self.claim.as_mut() else {
                return Err("Client output admission is unavailable".to_string());
            };
            let channels: Vec<ModClientOutputChannel> = self
                .declarations
                .iter()
                .map(|declaration| declaration.channel())
                .collect();
            self.lease = Some(claim(&self.owner, &channels));
        }
        if let Some(lease) = self.lease.as_mut() {
            lease.publish(actor, &values)?;
        }
        self.actors.insert(actor.clone());
        Ok(())
    }

    pub fn release(&mut self, actor: &ActorId) {
        if let Some(lease) = self.lease.as_mut() {
            lease.release(actor);
        }
        self.actors.remove(actor);
    }

    pub fn clear(&mut self) {
        let actors: Vec<ActorId> = self.actors.iter().cloned().collect();
        for actor in actors {
            if let Some(lease) = self.lease.as_mut() {
                lease.release(&actor);
            }
        }
        self.actors.clear();
    }

    pub fn close(&mut self) {
        if let Some(lease) = self.lease.as_mut() {
            lease.close();
        }
        self.lease = None;
        self.actors.clear();
    }
}

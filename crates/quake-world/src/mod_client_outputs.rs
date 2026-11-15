// SPDX-License-Identifier: GPL-2.0-or-later
//! Mod client output publication.
//! Port of `src/world/session/mod-client-outputs.ts`.

use std::collections::{HashMap, HashSet};

use quake_contracts::identity::{ActorId, ProviderId};

#[path = "clientoutputs_goldens.rs"]
mod clientoutputs_goldens;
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
        || mask.is_some_and(|mask| {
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

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::vec3;
    use quake_contracts::mod_client_outputs::{
        ModClientMovementMode, MovementModeValue, StanceValue,
    };

    fn render_outputs(outputs: &[ModClientOutput]) -> String {
        outputs
            .iter()
            .map(|output| match output {
                ModClientOutput::ViewOffset { value } => {
                    format!("view-offset={},{},{}", value.x, value.y, value.z)
                }
                ModClientOutput::MovementMode { value } => match value {
                    ModClientMovementMode::Normal => "movement-mode=normal".to_string(),
                    ModClientMovementMode::Noclip => "movement-mode=noclip".to_string(),
                    ModClientMovementMode::Freeze => "movement-mode=freeze".to_string(),
                },
                ModClientOutput::Stance { value } => format!("stance={value}"),
                ModClientOutput::BodyShape { value } => format!(
                    "body-shape={},{},{}|{},{},{}",
                    value.min.x, value.min.y, value.min.z, value.max.x, value.max.y, value.max.z
                ),
            })
            .collect::<Vec<_>>()
            .join(";")
    }

    fn render_read(read: Option<ModClientMovementOutputs>) -> String {
        match read {
            None => "null".to_string(),
            Some(read) => {
                let view = match read.view_offset {
                    Some(value) => format!("{},{},{}", value.x, value.y, value.z),
                    None => "-".to_string(),
                };
                let mode = match read.mode {
                    Some(ModClientMovementMode::Normal) => "normal".to_string(),
                    Some(ModClientMovementMode::Noclip) => "noclip".to_string(),
                    Some(ModClientMovementMode::Freeze) => "freeze".to_string(),
                    None => "-".to_string(),
                };
                let stance = match read.stance {
                    Some(value) => value.to_string(),
                    None => "-".to_string(),
                };
                let bounds = match read.body_bounds {
                    Some(value) => format!(
                        " bounds={},{},{}|{},{},{}",
                        value.min.x,
                        value.min.y,
                        value.min.z,
                        value.max.x,
                        value.max.y,
                        value.max.z
                    ),
                    None => String::new(),
                };
                format!("view={view} mode={mode} stance={stance}{bounds}")
            }
        }
    }

    fn wrapped(result: Result<Vec<ModClientOutput>, String>) -> String {
        match result {
            Ok(outputs) => render_outputs(&outputs),
            Err(error) => error,
        }
    }

    fn err_str<T>(result: Result<T, String>) -> String {
        match result {
            Ok(_) => "{}".to_string(),
            Err(error) => format!("{{\"error\":{}}}", error),
        }
    }

    struct RecordingLease {
        log: std::rc::Rc<std::cell::RefCell<Vec<(ActorId, Vec<ModClientOutput>)>>>,
    }

    impl ModClientOutputLease for RecordingLease {
        fn publish(&mut self, actor: &ActorId, outputs: &[ModClientOutput]) -> Result<(), String> {
            self.log
                .borrow_mut()
                .push((actor.clone(), outputs.to_vec()));
            Ok(())
        }
        fn release(&mut self, actor: &ActorId) {
            self.log.borrow_mut().retain(|(id, _)| id != actor);
        }
        fn close(&mut self) {}
    }

    fn run_case(case: &clientoutputs_goldens::ClientOutputsCase) -> Vec<(String, String)> {
        let mut obs: Vec<(String, String)> = Vec::new();
        match case.name {
            "read-body-shape" => {
                obs.push((
                    "value".to_string(),
                    wrapped(read_mod_client_outputs(
                        &[ModClientOutputDeclaration::BodyShape {
                            min: "min",
                            max: "max",
                        }],
                        &mut |_: &&str| 0.0,
                        &mut |field: &&str| {
                            if *field == "min" {
                                vec3(-16.0, -16.0, -16.0)
                            } else {
                                vec3(16.0, 16.0, 16.0)
                            }
                        },
                    )),
                ));
            }
            "read-view-offset-field" => {
                obs.push((
                    "value".to_string(),
                    wrapped(read_mod_client_outputs(
                        &[ModClientOutputDeclaration::ViewOffset { field: "off" }],
                        &mut |_: &&str| 0.0,
                        &mut |_: &&str| vec3(1.0, 2.0, 3.0),
                    )),
                ));
            }
            "read-view-offset-height" => {
                obs.push((
                    "value".to_string(),
                    wrapped(read_mod_client_outputs(
                        &[ModClientOutputDeclaration::ViewOffsetHeight { height: "h" }],
                        &mut |_: &&str| 56.5,
                        &mut |_: &&str| vec3(0.0, 0.0, 0.0),
                    )),
                ));
            }
            "read-movement-mode" => {
                obs.push((
                    "value".to_string(),
                    wrapped(read_mod_client_outputs(
                        &[ModClientOutputDeclaration::MovementMode {
                            field: "mode",
                            mask: Some(3.0),
                            values: vec![
                                MovementModeValue {
                                    value: 0.0,
                                    mode: ModClientMovementMode::Normal,
                                },
                                MovementModeValue {
                                    value: 1.0,
                                    mode: ModClientMovementMode::Noclip,
                                },
                                MovementModeValue {
                                    value: 2.0,
                                    mode: ModClientMovementMode::Freeze,
                                },
                            ],
                        }],
                        &mut |_: &&str| 5.0,
                        &mut |_: &&str| vec3(0.0, 0.0, 0.0),
                    )),
                ));
            }
            "read-movement-mode-undeclared" => {
                obs.push((
                    "error".to_string(),
                    match read_mod_client_outputs(
                        &[ModClientOutputDeclaration::MovementMode {
                            field: "mode",
                            mask: Some(3.0),
                            values: vec![MovementModeValue {
                                value: 0.0,
                                mode: ModClientMovementMode::Normal,
                            }],
                        }],
                        &mut |_: &&str| 2.0,
                        &mut |_: &&str| vec3(0.0, 0.0, 0.0),
                    ) {
                        Ok(_) => "ok".to_string(),
                        Err(error) => error,
                    },
                ));
            }
            "read-stance" => {
                obs.push((
                    "value".to_string(),
                    wrapped(read_mod_client_outputs(
                        &[ModClientOutputDeclaration::Stance {
                            field: "stance",
                            mask: Some(4.0),
                            values: vec![
                                StanceValue {
                                    value: 0.0,
                                    crouched: false,
                                },
                                StanceValue {
                                    value: 4.0,
                                    crouched: true,
                                },
                            ],
                        }],
                        &mut |_: &&str| 4.0,
                        &mut |_: &&str| vec3(0.0, 0.0, 0.0),
                    )),
                ));
            }
            "read-masked-nonintegral" => {
                obs.push((
                    "error".to_string(),
                    match read_mod_client_outputs(
                        &[ModClientOutputDeclaration::MovementMode {
                            field: "mode",
                            mask: Some(3.0),
                            values: vec![MovementModeValue {
                                value: 0.0,
                                mode: ModClientMovementMode::Normal,
                            }],
                        }],
                        &mut |_: &&str| 1.5,
                        &mut |_: &&str| vec3(0.0, 0.0, 0.0),
                    ) {
                        Ok(_) => "ok".to_string(),
                        Err(error) => error,
                    },
                ));
            }
            "validate-dup-channel" => {
                obs.push((
                    "error".to_string(),
                    match validate_mod_client_outputs(
                        &[
                            ModClientOutputDeclaration::ViewOffset { field: "a" },
                            ModClientOutputDeclaration::ViewOffsetHeight { height: "b" },
                        ],
                        &|_: &&str| Err("scalar".to_string()),
                        &|_: &&str| Err("vector".to_string()),
                    ) {
                        Ok(()) => "ok".to_string(),
                        Err(error) => error,
                    },
                ));
            }
            "validate-mask-bad" => {
                obs.push((
                    "error".to_string(),
                    match validate_mod_client_outputs(
                        &[ModClientOutputDeclaration::MovementMode {
                            field: "m",
                            mask: Some(0.0),
                            values: vec![MovementModeValue {
                                value: 0.0,
                                mode: ModClientMovementMode::Normal,
                            }],
                        }],
                        &|_: &&str| Ok(()),
                        &|_: &&str| Ok(()),
                    ) {
                        Ok(()) => "ok".to_string(),
                        Err(error) => error,
                    },
                ));
            }
            "validate-values-escape" => {
                obs.push((
                    "error".to_string(),
                    match validate_mod_client_outputs(
                        &[ModClientOutputDeclaration::MovementMode {
                            field: "m",
                            mask: Some(255.0),
                            values: vec![MovementModeValue {
                                value: 256.0,
                                mode: ModClientMovementMode::Normal,
                            }],
                        }],
                        &|_: &&str| Ok(()),
                        &|_: &&str| Ok(()),
                    ) {
                        Ok(()) => "ok".to_string(),
                        Err(error) => error,
                    },
                ));
            }
            "validate-ambiguous" => {
                obs.push((
                    "error".to_string(),
                    match validate_mod_client_outputs(
                        &[ModClientOutputDeclaration::MovementMode {
                            field: "m",
                            mask: None,
                            values: vec![
                                MovementModeValue {
                                    value: 1.0,
                                    mode: ModClientMovementMode::Normal,
                                },
                                MovementModeValue {
                                    value: 1.0,
                                    mode: ModClientMovementMode::Noclip,
                                },
                            ],
                        }],
                        &|_: &&str| Ok(()),
                        &|_: &&str| Ok(()),
                    ) {
                        Ok(()) => "ok".to_string(),
                        Err(error) => error,
                    },
                ));
            }
            "claim-publish-read" => {
                let live = |_: &ActorId| true;
                let mut outputs = ModClientOutputs::new(&live);
                let owner = create_identity_owner("clientout-oracle");
                let actor = owner.actor(3, 0);
                let lease = outputs
                    .claim(
                        "test:mod".to_string(),
                        &[ModClientOutputChannel::ViewOffset],
                    )
                    .expect("claim");
                outputs
                    .publish(
                        lease,
                        &actor,
                        &[ModClientOutput::ViewOffset {
                            value: vec3(1.0, 2.0, 3.0),
                        }],
                    )
                    .expect("publish");
                obs.push(("value".to_string(), render_read(outputs.read(&actor))));
            }
            "claim-conflict" => {
                let live = |_: &ActorId| true;
                let mut outputs = ModClientOutputs::new(&live);
                outputs
                    .claim(
                        "test:mod".to_string(),
                        &[ModClientOutputChannel::ViewOffset],
                    )
                    .expect("claim");
                obs.push((
                    "error".to_string(),
                    match outputs.claim(
                        "other:mod".to_string(),
                        &[ModClientOutputChannel::ViewOffset],
                    ) {
                        Ok(_) => "ok".to_string(),
                        Err(error) => error,
                    },
                ));
            }
            "claim-dup-channel" => {
                let live = |_: &ActorId| true;
                let mut outputs = ModClientOutputs::new(&live);
                obs.push((
                    "error".to_string(),
                    match outputs.claim(
                        "test:mod".to_string(),
                        &[
                            ModClientOutputChannel::ViewOffset,
                            ModClientOutputChannel::ViewOffset,
                        ],
                    ) {
                        Ok(_) => "ok".to_string(),
                        Err(error) => error,
                    },
                ));
            }
            "publish-backwards" => {
                let live = |_: &ActorId| true;
                let mut outputs = ModClientOutputs::new(&live);
                let owner = create_identity_owner("clientout-oracle");
                let actor = owner.actor(3, 0);
                let lease = outputs
                    .claim("test:mod".to_string(), &[ModClientOutputChannel::BodyShape])
                    .expect("claim");
                obs.push((
                    "error".to_string(),
                    match outputs.publish(
                        lease,
                        &actor,
                        &[ModClientOutput::BodyShape {
                            value: Bounds {
                                min: vec3(16.0, -16.0, -16.0),
                                max: vec3(-16.0, 16.0, 16.0),
                            },
                        }],
                    ) {
                        Ok(()) => "ok".to_string(),
                        Err(error) => error,
                    },
                ));
            }
            "publish-nan" => {
                let live = |_: &ActorId| true;
                let mut outputs = ModClientOutputs::new(&live);
                let owner = create_identity_owner("clientout-oracle");
                let actor = owner.actor(3, 0);
                let lease = outputs
                    .claim(
                        "test:mod".to_string(),
                        &[ModClientOutputChannel::ViewOffset],
                    )
                    .expect("claim");
                obs.push((
                    "error".to_string(),
                    match outputs.publish(
                        lease,
                        &actor,
                        &[ModClientOutput::ViewOffset {
                            value: vec3(f32::NAN, 0.0, 0.0),
                        }],
                    ) {
                        Ok(()) => "ok".to_string(),
                        Err(error) => error,
                    },
                ));
            }
            "publish-dead-actor" => {
                let live = |_: &ActorId| false;
                let mut outputs = ModClientOutputs::new(&live);
                let owner = create_identity_owner("clientout-oracle");
                let actor = owner.actor(3, 0);
                let lease = outputs
                    .claim(
                        "test:mod".to_string(),
                        &[ModClientOutputChannel::ViewOffset],
                    )
                    .expect("claim");
                obs.push((
                    "error".to_string(),
                    match outputs.publish(
                        lease,
                        &actor,
                        &[ModClientOutput::ViewOffset {
                            value: vec3(0.0, 0.0, 0.0),
                        }],
                    ) {
                        Ok(()) => "ok".to_string(),
                        Err(error) => error,
                    },
                ));
            }
            "publish-wrong-len" => {
                let live = |_: &ActorId| true;
                let mut outputs = ModClientOutputs::new(&live);
                let owner = create_identity_owner("clientout-oracle");
                let actor = owner.actor(3, 0);
                let lease = outputs
                    .claim(
                        "test:mod".to_string(),
                        &[ModClientOutputChannel::ViewOffset],
                    )
                    .expect("claim");
                obs.push((
                    "error".to_string(),
                    match outputs.publish(lease, &actor, &[]) {
                        Ok(()) => "ok".to_string(),
                        Err(error) => error,
                    },
                ));
            }
            "publish-undeclared" => {
                let live = |_: &ActorId| true;
                let mut outputs = ModClientOutputs::new(&live);
                let owner = create_identity_owner("clientout-oracle");
                let actor = owner.actor(3, 0);
                let lease = outputs
                    .claim(
                        "test:mod".to_string(),
                        &[ModClientOutputChannel::ViewOffset],
                    )
                    .expect("claim");
                obs.push((
                    "error".to_string(),
                    match outputs.publish(lease, &actor, &[ModClientOutput::Stance { value: true }])
                    {
                        Ok(()) => "ok".to_string(),
                        Err(error) => error,
                    },
                ));
            }
            "source-publish" => {
                let owner = create_identity_owner("clientout-oracle");
                let actor = owner.actor(3, 0);
                let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
                let claim_log = log.clone();
                let mut source = SourceModClientOutputs::new(
                    "test:mod".to_string(),
                    vec![
                        ModClientOutputDeclaration::ViewOffset { field: "off" },
                        ModClientOutputDeclaration::Stance {
                            field: "stance",
                            mask: Some(4.0),
                            values: vec![StanceValue {
                                value: 4.0,
                                crouched: true,
                            }],
                        },
                    ],
                    Some(Box::new(
                        move |_: &ProviderId, _: &[ModClientOutputChannel]| RecordingLease {
                            log: claim_log.clone(),
                        },
                    )),
                    Box::new(
                        |_: &ActorId, field: &&str| if *field == "stance" { 4.0 } else { 0.0 },
                    ),
                    Box::new(|_: &ActorId, _: &&str| vec3(9.0, 8.0, 7.0)),
                )
                .expect("source");
                source.publish(&actor).expect("publish");
                let logged = log
                    .borrow()
                    .last()
                    .map(|(_, outputs)| {
                        render_read(Some(ModClientMovementOutputs {
                            view_offset: match outputs.iter().find_map(|output| match output {
                                ModClientOutput::ViewOffset { value } => Some(*value),
                                _ => None,
                            }) {
                                Some(value) => Some(value),
                                None => None,
                            },
                            mode: None,
                            stance: outputs.iter().find_map(|output| match output {
                                ModClientOutput::Stance { value } => Some(*value),
                                _ => None,
                            }),
                            body_bounds: None,
                        }))
                    })
                    .unwrap_or_else(|| "null".to_string());
                obs.push((
                    "value".to_string(),
                    format!("{}:{}:{logged}", source.enabled(), source.has(&actor)),
                ));
            }
            _ => {}
        }
        obs.sort();
        obs
    }

    #[test]
    fn clientoutputs_goldens() {
        for &case in clientoutputs_goldens::CLIENTOUTPUTS_CASES {
            let mut expected: Vec<(String, String)> = case
                .obs
                .iter()
                .map(|obs| (obs.key.to_string(), obs.value.to_string()))
                .collect();
            expected.sort();
            assert_eq!(run_case(case), expected, "clientoutputs case {}", case.name);
        }
    }
}

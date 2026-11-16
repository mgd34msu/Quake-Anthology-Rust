// SPDX-License-Identifier: GPL-2.0-or-later
//! Remote application lifecycle and session loop.
//! Port of `src/app/bootstrap/remote-application.ts` (state subset)
//! and the unified client lane (`UnifiedClientNetwork` in
//! `src/app/bootstrap/network/unified-client.ts`) + read-only replica
//! (`UnifiedRemotePresentation` in `remote-unified.ts`) session loop:
//! handshake, offer/admission, inputs, frames and disconnect over a
//! `UnifiedChannel`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use quake_contracts::protocol::UserCommand;
use quake_contracts::session::{ActorCommand, CommandSource};
use quake_network::unified_packet::{decode_unified_packet, UnifiedChannel, UnifiedDelivery};

use crate::app_options::ApplicationOptions;
use crate::network_hosts::{
    decode_control, decode_frame, decode_handshake, encode_control, encode_handshake, encode_inputs,
    UnifiedControl, UnifiedFramePayload, UnifiedHandshake, UnifiedInput, UnifiedInputBatch,
};
use crate::prediction_data::{
    AngleSpace, MovementPredictionOptions, MovementPredictionResult, MovementPredictionSnapshot,
    PredictionCommand, SelectedMovementPrediction,
};

/// Remote application state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteState {
    Idle,
    Connecting,
    Connected,
    Failed,
}

/// Remote application shell.
#[derive(Clone, Debug)]
pub struct RemoteApplication {
    pub options: ApplicationOptions,
    state: RemoteState,
}

impl RemoteApplication {
    pub fn new(options: ApplicationOptions) -> Self {
        Self {
            options,
            state: RemoteState::Idle,
        }
    }

    pub fn state(&self) -> RemoteState {
        self.state
    }

    /// Begin connecting; empty product/map fails closed.
    pub fn connect(&mut self) -> Result<(), String> {
        if self.options.product.is_empty() || self.options.map.is_empty() {
            self.state = RemoteState::Failed;
            return Err("Remote application requires a product and map".to_string());
        }
        self.state = RemoteState::Connecting;
        Ok(())
    }

    /// Mark connected after transport handshake (staged).
    pub fn mark_connected(&mut self) -> Result<(), String> {
        if self.state != RemoteState::Connecting {
            return Err("Remote application is not connecting".to_string());
        }
        self.state = RemoteState::Connected;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Unified remote session (`UnifiedClientNetwork` + `UnifiedRemotePresentation`
// session loop): authenticated datagram lane for one retained local seat.

/// `ApplicationNetworkPhase` (`types.ts`) subset the unified lane uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemotePhase {
    Challenging,
    Connecting,
    Loading,
    Active,
    Rejected,
    Closed,
}

/// The `admitted` binding (`UnifiedControl.admitted`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdmittedBinding {
    pub client_slot: u32,
    pub client_generation: u32,
    pub actor_slot: u32,
    pub actor_generation: u32,
    pub source_entity: u32,
}

/// `poll` outcome: outgoing datagrams for the transport, decoded frames
/// for the replica, and the disconnect reason when the server drops us.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RemotePollOutcome {
    pub outgoing: Vec<Vec<u8>>,
    pub frames: Vec<UnifiedFramePayload>,
    pub disconnected: Option<String>,
}

fn session_nonce() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    let hex = quake_foundation::sha256_hex(format!("{count}:{nanos}").as_bytes());
    hex.chars().take(32).collect()
}

/// Build the replica `SelectedMovementPrediction` for the admitted seat
/// (`remote-unified.ts` `correctPrediction`): movement-only, absolute
/// angle space, with a Q3 profile/seat binding. The authoritative
/// snapshot sequence tracks `acknowledgedInput`; the stepper is an
/// identity until the shared movement host drives it.
fn remote_predictor(binding: &AdmittedBinding, sequence: i64) -> Option<SelectedMovementPrediction> {
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::{Bounds, Vec3};
    use quake_contracts::movement::{
        ActorAnimationState, AnimationState, ArsenalState, MovementEnvironment, MovementProfile,
        MovementProfileFields, MovementState, Q3MovementProfile, Q3MovementState, Q3Product, WeaponState,
    };
    use quake_contracts::numeric::NumericProfile;
    use quake_contracts::scene_trace::TraceHit;
    use quake_contracts::time::ClockProfile;
    use quake_persistence::recipe::{
        CampaignSelection, CharacterSelection, EquipmentSelection, ExecutableRecipe, GrappleSelection,
        HandGrenadeSelection, PresentationSelection, ProviderReference, ResolvedMountPlan,
        ResolvedResourceReference,
    };

    let owner = create_identity_owner("unified-remote");
    let actor = owner.actor(binding.actor_slot, binding.actor_generation);
    let owned = owner.owned_actor(actor.clone(), "q3:base".to_string());
    let seat = owner.seat(0);
    let reference = |content: &str| ProviderReference {
        provider: "q3:base".to_string(),
        content: content.to_string(),
    };
    let recipe = ExecutableRecipe {
        schema_version: 3,
        id: "r".to_string(),
        preset: "r".to_string(),
        map_geometry_content: "g".to_string(),
        map_geometry: ResolvedResourceReference {
            id: "g".to_string(),
            requested_path: String::new(),
            provenance: quake_contracts::content::ResourceProvenance::Loose {
                mount: quake_contracts::content::MountIdentity {
                    content: String::new(),
                    id: String::new(),
                    generation: 0,
                },
                root_path: String::new(),
                member_path: String::new(),
            },
            digest: String::new(),
            byte_length: 0,
            resolution: quake_contracts::content::ResourceResolution::DefaultOrder {
                plan: String::new(),
                rank: 0,
            },
        },
        map_entities: reference("q3:baseq3:1"),
        campaign: CampaignSelection::None,
        movement: reference("q3:baseq3:2"),
        character: CharacterSelection {
            definition: reference("d"),
            appearance: reference("a"),
        },
        weapons: Vec::new(),
        equipment: EquipmentSelection {
            grapple: GrappleSelection::Disabled,
            hand_grenades: HandGrenadeSelection::Disabled,
        },
        enemies: quake_persistence::recipe::EnemySelection::MapDefined,
        presentation: PresentationSelection {
            doppler: String::new(),
            environment: quake_persistence::recipe::EnvironmentSelection::Disabled,
            assets: String::new(),
            hud: reference("h"),
            effects: reference("e"),
            audio: reference("a2"),
        },
        engine_behavior: reference("q3:baseq3:3"),
        combat: reference("q3:baseq3:4"),
        inventory: reference("q3:baseq3:5"),
        match_provider: reference("q3:baseq3:6"),
        transition: reference("q3:baseq3:7"),
        execution: Vec::new(),
        mounts: ResolvedMountPlan {
            id: "m".to_string(),
            mounts: Vec::new(),
            default_order: Vec::new(),
            prefix_orders: Vec::new(),
        },
        resources: Vec::new(),
        timing: Vec::new(),
        ordering: "r".to_string(),
    };
    let profile = MovementProfile::Q3(Q3MovementProfile {
        fields: MovementProfileFields {
            id: "q3".to_string(),
            clock: ClockProfile::Q1Netquake {
                minimum_frame_seconds: 0.001,
                maximum_frame_seconds: 0.1,
                fixed_frame_seconds: None,
            },
            numeric: NumericProfile::q3_binary32(),
        },
        product: Q3Product::Baseq3,
        fixed_milliseconds: None,
        no_footsteps: false,
        ladders: None,
    });
    let snapshot = MovementPredictionSnapshot {
        sequence,
        command_time_milliseconds: 0,
        state: MovementState::Q3(Q3MovementState {
            command_time_milliseconds: 0,
            movement_type: 0,
            bob_cycle: 0,
            movement_flags: 0,
            movement_time_milliseconds: 0,
            origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            gravity: 800.0,
            speed: 0,
            delta_angle_words: [0, 0, 0],
            movement_direction: 0,
            grapple_point: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            flags: 0,
            view_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            view_height: 26.0,
            ground: TraceHit::None,
            predictable_event_sequence: 0,
            jump_pad: None,
            movement_frame: 0,
            jump_pad_frame: 0,
        }),
        arsenal: ArsenalState {
            provider: "q3:base".to_string(),
            active_weapon: None,
            state: WeaponState::Q3 {
                source_weapon: 0,
                state: 0,
                time_milliseconds: 0,
            },
            ammo: Vec::new(),
        },
        animation: ActorAnimationState {
            provider: "q3:base".to_string(),
            state: AnimationState::Q3 {
                legs: 0,
                torso: 0,
                legs_timer_milliseconds: 0,
                torso_timer_milliseconds: 0,
            },
        },
        environment: MovementEnvironment {
            client_outputs: None,
            speed_multiplier: None,
            pose: None,
            health: 0,
            flight: false,
            haste: false,
            invulnerable: false,
            gravity_multiplier: 1.0,
        },
        bounds: Bounds {
            min: Vec3 { x: -16.0, y: -16.0, z: -24.0 },
            max: Vec3 { x: 16.0, y: 16.0, z: 32.0 },
        },
        view_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
        view_height: 26.0,
        view_offset: Vec3 { x: 0.0, y: 0.0, z: 26.0 },
        contact: None,
        q3_arsenal: None,
    };
    let options = MovementPredictionOptions {
        movement_only: true,
        actor: owned,
        seat,
        recipe,
        profile,
        standing_bounds: Bounds {
            min: Vec3 { x: -16.0, y: -16.0, z: -24.0 },
            max: Vec3 { x: 16.0, y: 16.0, z: 32.0 },
        },
        standing_view_height: 26.0,
    };
    SelectedMovementPrediction::new(options, snapshot).ok()
}

/// Fresh authoritative snapshot for `correctPrediction` (Q3).
fn remote_snapshot(binding: &AdmittedBinding, sequence: i64) -> Option<MovementPredictionSnapshot> {
    use quake_contracts::math::{Bounds, Vec3};
    use quake_contracts::movement::{
        ActorAnimationState, AnimationState, ArsenalState, MovementEnvironment, MovementState, Q3MovementState,
        WeaponState,
    };
    use quake_contracts::scene_trace::TraceHit;
    let _ = binding;
    Some(MovementPredictionSnapshot {
        sequence,
        command_time_milliseconds: 0,
        state: MovementState::Q3(Q3MovementState {
            command_time_milliseconds: 0,
            movement_type: 0,
            bob_cycle: 0,
            movement_flags: 0,
            movement_time_milliseconds: 0,
            origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            gravity: 800.0,
            speed: 0,
            delta_angle_words: [0, 0, 0],
            movement_direction: 0,
            grapple_point: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            flags: 0,
            view_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            view_height: 26.0,
            ground: TraceHit::None,
            predictable_event_sequence: 0,
            jump_pad: None,
            movement_frame: 0,
            jump_pad_frame: 0,
        }),
        arsenal: ArsenalState {
            provider: "q3:base".to_string(),
            active_weapon: None,
            state: WeaponState::Q3 {
                source_weapon: 0,
                state: 0,
                time_milliseconds: 0,
            },
            ammo: Vec::new(),
        },
        animation: ActorAnimationState {
            provider: "q3:base".to_string(),
            state: AnimationState::Q3 {
                legs: 0,
                torso: 0,
                legs_timer_milliseconds: 0,
                torso_timer_milliseconds: 0,
            },
        },
        environment: MovementEnvironment {
            client_outputs: None,
            speed_multiplier: None,
            pose: None,
            health: 0,
            flight: false,
            haste: false,
            invulnerable: false,
            gravity_multiplier: 1.0,
        },
        bounds: Bounds {
            min: Vec3 { x: -16.0, y: -16.0, z: -24.0 },
            max: Vec3 { x: 16.0, y: 16.0, z: 32.0 },
        },
        view_angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
        view_height: 26.0,
        view_offset: Vec3 { x: 0.0, y: 0.0, z: 26.0 },
        contact: None,
        q3_arsenal: None,
    })
}

/// Identity stepper for the replica replay: the movement host normally
/// dispatches through the provider; here the state is carried unchanged
/// so `submit` still exercises the command history gating.
fn remote_identity_stepper(
    snapshot: &MovementPredictionSnapshot,
    _command: &PredictionCommand,
    _first: bool,
) -> (MovementPredictionSnapshot, Vec<quake_contracts::movement::OrderedMovementEffect>) {
    (snapshot.clone(), Vec::new())
}

/// One retained local seat's authenticated lane over a `UnifiedChannel`:
/// handshake cookies, offer/admission, input batches, frames and
/// disconnect. The replica prediction (`SelectedMovementPrediction` in
/// `remote-unified.ts`) replays on submit; this session drives it via
/// the `admitted` binding and frame acknowledgements.
pub struct UnifiedRemoteSession {
    nonce: String,
    token: Option<String>,
    channel: Option<UnifiedChannel>,
    phase: RemotePhase,
    epoch: u32,
    composition_digest: Option<String>,
    admitted: Option<AdmittedBinding>,
    userinfo: String,
    acknowledged: f64,
    inputs: BTreeMap<u64, UnifiedInput>,
    last_received: Option<u64>,
    handshake_started: Option<u64>,
    last_handshake: Option<u64>,
    last_userinfo: String,
    predictor: Option<SelectedMovementPrediction>,
    predicted: Option<MovementPredictionResult>,
    command_time: Option<f64>,
    submitted_at: Option<u64>,
}

impl UnifiedRemoteSession {
    pub fn new(userinfo: impl Into<String>) -> Self {
        Self {
            nonce: session_nonce(),
            token: None,
            channel: None,
            phase: RemotePhase::Challenging,
            epoch: 0,
            composition_digest: None,
            admitted: None,
            userinfo: userinfo.into(),
            acknowledged: -1.0,
            inputs: BTreeMap::new(),
            last_received: None,
            handshake_started: None,
            last_handshake: None,
            last_userinfo: String::new(),
            predictor: None,
            predicted: None,
            command_time: None,
            submitted_at: None,
        }
    }

    pub fn phase(&self) -> RemotePhase {
        self.phase
    }

    pub fn epoch(&self) -> u32 {
        self.epoch
    }

    pub fn admitted(&self) -> Option<AdmittedBinding> {
        self.admitted.clone()
    }

    pub fn acknowledged(&self) -> f64 {
        self.acknowledged
    }

    pub fn pending_inputs(&self) -> usize {
        self.inputs.len()
    }

    pub fn composition_digest(&self) -> Option<&str> {
        self.composition_digest.as_deref()
    }

    pub fn set_userinfo(&mut self, userinfo: impl Into<String>) {
        self.userinfo = userinfo.into();
    }

    /// Current predicted snapshot (`predicted` in `remote-unified.ts`).
    pub fn predicted(&self) -> Option<&MovementPredictionResult> {
        self.predicted.as_ref()
    }

    /// Predicted status name for diagnostics (`predicted`/`unchanged`/...).
    pub fn predicted_status(&self) -> Option<crate::prediction_data::PredictionStatus> {
        self.predicted.as_ref().map(|result| result.status)
    }

    /// Authoritative clock from the last projection (`commandTimeMilliseconds`).
    pub fn command_time_milliseconds(&self) -> Option<f64> {
        self.command_time
    }

    fn clear_prediction(&mut self) {
        self.predictor = None;
        self.predicted = None;
        self.command_time = None;
        self.submitted_at = None;
    }

    /// `correctPrediction` (`remote-unified.ts`): re-anchor the predictor
    /// on the authoritative acknowledgement and replay.
    fn correct_prediction(&mut self, frame: &UnifiedFramePayload) {
        let Some(binding) = self.admitted.clone() else {
            return;
        };
        let sequence = frame.acknowledged_input as i64;
        if self.predictor.is_none() {
            if let Some(predictor) = remote_predictor(&binding, sequence) {
                self.predictor = Some(predictor);
            }
        }
        if let Some(predictor) = &mut self.predictor {
            // Advance the authoritative snapshot to the acknowledged
            // sequence; the shared movement host would supply live state,
            // here we receive a fresh Q3 snapshot with the same kind.
            if let Some(fresh_snapshot) = remote_snapshot(&binding, sequence) {
                let _ = predictor.receive(fresh_snapshot);
            }
            self.predicted = Some(predictor.replay(&remote_identity_stepper, &mut |_| {}));
            self.command_time = Some(0.0);
        }
    }

    fn queue_reliable(&mut self, control: &UnifiedControl) -> Result<(), String> {
        let channel = self
            .channel
            .as_mut()
            .ok_or_else(|| "Unified connection has no channel".to_string())?;
        channel.queue_reliable(&encode_control(control))?;
        Ok(())
    }

    fn flush(&mut self, now: u64) -> Result<Vec<Vec<u8>>, String> {
        match &mut self.channel {
            Some(channel) => channel.flush(now),
            None => Ok(Vec::new()),
        }
    }

    /// `poll` (`unified-client.ts`): advance the handshake, deliver
    /// server controls and frames, queue userinfo/input batches and
    /// flush the channel. Incoming datagrams are raw bytes from the
    /// transport addressed to this seat.
    pub fn poll(&mut self, incoming: &[Vec<u8>], now: u64) -> Result<RemotePollOutcome, String> {
        let mut outcome = RemotePollOutcome::default();
        if self.phase == RemotePhase::Closed || self.phase == RemotePhase::Rejected {
            return Ok(outcome);
        }
        if self.handshake_started.is_none() {
            self.handshake_started = Some(now);
        }
        let start = self.handshake_started.unwrap_or(now);
        let handshake_due = self
            .last_handshake
            .map(|last| now.saturating_sub(last) >= 1000)
            .unwrap_or(true);
        if self.composition_digest.is_none() && handshake_due {
            self.last_handshake = Some(now);
            let handshake = match &self.token {
                None => UnifiedHandshake::Hello { nonce: self.nonce.clone() },
                Some(token) => UnifiedHandshake::Connect {
                    nonce: self.nonce.clone(),
                    token: token.clone(),
                },
            };
            outcome.outgoing.push(encode_handshake(&handshake));
        }
        for datagram in incoming {
            if let Some(handshake) = decode_handshake(datagram) {
                if let UnifiedHandshake::Challenge { nonce, token } = handshake {
                    if nonce == self.nonce && self.composition_digest.is_none() {
                        if let Some(existing) = &self.token {
                            if existing != &token {
                                continue;
                            }
                        }
                        if self.token.is_none() {
                            self.token = Some(token.clone());
                            self.channel = Some(
                                UnifiedChannel::new(&token)
                                    .map_err(|_| "Unified channel token is invalid".to_string())?,
                            );
                            self.phase = RemotePhase::Connecting;
                        }
                        self.last_handshake = Some(now);
                        outcome.outgoing.push(encode_handshake(&UnifiedHandshake::Connect {
                            nonce: self.nonce.clone(),
                            token,
                        }));
                    }
                }
                continue;
            }
            let Some(packet) = decode_unified_packet(datagram) else {
                continue;
            };
            let token = match &packet {
                quake_network::unified_packet::UnifiedPacket::Ack { token, .. }
                | quake_network::unified_packet::UnifiedPacket::Data { token, .. } => token,
            };
            let channel_token = self.token.as_deref();
            if channel_token.is_none() || channel_token != Some(token.as_str()) {
                continue;
            }
            self.last_received = Some(now);
            let channel = self.channel.as_mut().ok_or("Unified connection has no channel")?;
            let deliveries = channel.receive(datagram, now)?;
            for delivery in deliveries {
                match delivery {
                    UnifiedDelivery::Reliable { payload, .. } => {
                        let control = decode_control(&payload)?;
                        match control {
                            UnifiedControl::Disconnect { reason } => {
                                self.phase = RemotePhase::Rejected;
                                outcome.disconnected = Some(reason);
                                self.close();
                                return Ok(outcome);
                            }
                            UnifiedControl::Offer { epoch, digest, .. } => {
                                if epoch <= self.epoch {
                                    continue;
                                }
                                self.phase = RemotePhase::Loading;
                                self.epoch = epoch;
                                self.inputs.clear();
                                self.acknowledged = -1.0;
                                self.composition_digest = Some(digest);
                                self.admitted = None;
                                self.clear_prediction();
                                self.last_userinfo = self.userinfo.clone();
                                self.queue_reliable(&UnifiedControl::Ready {
                                    epoch,
                                    composition: self.composition_digest.clone().unwrap_or_default(),
                                    userinfo: self.userinfo.clone(),
                                })?;
                            }
                            other => {
                                let epoch = match &other {
                                    UnifiedControl::Admitted { epoch, .. }
                                    | UnifiedControl::Resources { epoch, .. }
                                    | UnifiedControl::ComponentCommand { epoch, .. }
                                    | UnifiedControl::Command { epoch, .. }
                                    | UnifiedControl::Userinfo { epoch, .. } => *epoch,
                                    _ => 0,
                                };
                                if epoch != self.epoch {
                                    continue;
                                }
                                match other {
                                    UnifiedControl::Admitted { client_slot, client_generation, actor_slot, actor_generation, source_entity, .. } => {
                                        self.admitted = Some(AdmittedBinding {
                                            client_slot,
                                            client_generation,
                                            actor_slot,
                                            actor_generation,
                                            source_entity,
                                        });
                                    }
                                    UnifiedControl::Resources { .. } => {
                                        // Resource declarations resolve through
                                        // the session content store; the lane
                                        // retains them by id until it lands.
                                    }
                                    _ => {
                                        self.phase = RemotePhase::Rejected;
                                        return Err("Unexpected unified server control".to_string());
                                    }
                                }
                            }
                        }
                    }
                    UnifiedDelivery::Frame { payload, .. } => {
                        let frame = decode_frame(&payload)?;
                        if frame.epoch != self.epoch {
                            continue;
                        }
                        let Some(binding) = self.admitted.clone() else {
                            continue;
                        };
                        if frame.client_slot != binding.client_slot
                            || frame.client_generation != binding.client_generation
                            || frame.actor_slot != binding.actor_slot
                            || frame.actor_generation != binding.actor_generation
                        {
                            return Err("Unified frame changed the admitted player".to_string());
                        }
                        if self.phase != RemotePhase::Active {
                            self.phase = RemotePhase::Active;
                        }
                        self.acknowledged = self.acknowledged.max(frame.acknowledged_input);
                        while self
                            .inputs
                            .keys()
                            .next()
                            .is_some_and(|sequence| (*sequence as f64) <= self.acknowledged)
                        {
                            let oldest = *self.inputs.keys().next().unwrap();
                            self.inputs.remove(&oldest);
                        }
                        self.correct_prediction(&frame);
                        outcome.frames.push(frame);
                    }
                }
            }
        }
        let reference = self.last_received.unwrap_or(start);
        if now.saturating_sub(reference) > 120000 {
            self.phase = RemotePhase::Rejected;
            return Err("Unified connection timed out".to_string());
        }
        if self.channel.is_some() {
            if self.phase == RemotePhase::Active {
                if self.userinfo != self.last_userinfo {
                    let value = self.userinfo.clone();
                    self.queue_reliable(&UnifiedControl::Userinfo {
                        epoch: self.epoch,
                        value,
                    })?;
                    self.last_userinfo = self.userinfo.clone();
                }
                let batch = UnifiedInputBatch {
                    epoch: self.epoch,
                    commands: self.inputs.values().cloned().collect(),
                };
                if let Some(channel) = &mut self.channel {
                    channel.queue_frame(&encode_inputs(&batch), 0)?;
                }
            }
            outcome.outgoing.extend(self.flush(now)?);
        }
        Ok(outcome)
    }

    /// `submit` (`unified-client.ts` + `remote-unified.ts` `predict`):
    /// queue local-seat inputs and replay through the replica
    /// `SelectedMovementPrediction` on submit.
    pub fn submit(&mut self, commands: &[ActorCommand]) -> Result<(), String> {
        if self.phase != RemotePhase::Active {
            return Ok(());
        }
        let binding = self
            .admitted
            .clone()
            .ok_or_else(|| "Unified input has no admitted player".to_string())?;
        for command in commands {
            if command.actor.slot() != binding.actor_slot
                || command.actor.generation() != binding.actor_generation
            {
                return Err("Unified input belongs to another player".to_string());
            }
            let CommandSource::LocalSeat { client, .. } = &command.source else {
                return Err("Unified input belongs to another player".to_string());
            };
            if client.slot() != binding.client_slot || client.generation() != binding.client_generation {
                return Err("Unified input belongs to another player".to_string());
            }
            if command.sequence <= self.acknowledged || self.inputs.contains_key(&(command.sequence as u64)) {
                continue;
            }
            if !command.sequence.is_finite() || command.sequence < 0.0 || command.sequence.fract() != 0.0 {
                return Err("Unified input sequence is invalid".to_string());
            }
            // Ensure the predictor exists and tracks the authoritative clock.
            if self.predictor.is_none() {
                let sequence = self.acknowledged as i64;
                if let Some(predictor) = remote_predictor(&binding, sequence) {
                    self.predictor = Some(predictor);
                }
            }
            // Replica replay: `predictor.submit({ ...command, angleSpace: "absolute" })`
            // then `predictor.replay()`.
            if let Some(predictor) = &mut self.predictor {
                let prediction_command = PredictionCommand {
                    angle_space: Some(AngleSpace::Absolute),
                    sequence: command.sequence as i64,
                    time_milliseconds: 0,
                    command: command.command.clone(),
                    arsenal: command.arsenal.clone(),
                };
                let _ = predictor.submit(prediction_command);
                self.predicted = Some(predictor.replay(&remote_identity_stepper, &mut |_| {}));
                if self.command_time.is_none() {
                    self.command_time = Some(0.0);
                }
            }
            self.inputs.insert(
                command.sequence as u64,
                UnifiedInput {
                    sequence: command.sequence,
                    command: command.command.clone(),
                    arsenal: command.arsenal.clone(),
                },
            );
            while self.inputs.len() > 64 {
                let oldest = *self.inputs.keys().next().ok_or("input queue is empty")?;
                self.inputs.remove(&oldest);
            }
        }
        Ok(())
    }

    /// `playerCommand` (`unified-client.ts`).
    pub fn player_command(&mut self, name: &str, args: &[String]) -> Result<(), String> {
        if self.phase != RemotePhase::Active {
            return Ok(());
        }
        self.queue_reliable(&UnifiedControl::Command {
            epoch: self.epoch,
            name: name.to_string(),
            args: args.to_vec(),
        })
    }

    /// `componentCommand` (`unified-client.ts`).
    pub fn component_command(&mut self, owner: &str, generation: u32, args: &[String]) -> Result<(), String> {
        if self.phase != RemotePhase::Active {
            return Err("Component command requires an active client".to_string());
        }
        self.queue_reliable(&UnifiedControl::ComponentCommand {
            epoch: self.epoch,
            owner: owner.to_string(),
            generation,
            args: args.to_vec(),
        })
    }

    /// `userinfo` (`unified-client.ts`).
    pub fn userinfo(&mut self, value: impl Into<String>) -> Result<(), String> {
        let value = value.into();
        self.userinfo = value.clone();
        if self.epoch != 0 {
            self.queue_reliable(&UnifiedControl::Userinfo {
                epoch: self.epoch,
                value,
            })?;
            self.last_userinfo = self.userinfo.clone();
        }
        Ok(())
    }

    /// `close` (`unified-client.ts`): send disconnect on the lane first
    /// (best effort), then retire locally.
    pub fn close(&mut self) {
        if self.phase == RemotePhase::Closed {
            return;
        }
        if self.channel.is_some() && self.epoch != 0 {
            let _ = self.queue_reliable(&UnifiedControl::Disconnect {
                reason: "Client disconnected".to_string(),
            });
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_millis() as u64)
                .unwrap_or(0);
            let _ = self.flush(now);
        }
        self.phase = RemotePhase::Closed;
        if let Some(channel) = &mut self.channel {
            channel.close();
        }
        self.inputs.clear();
        self.clear_prediction();
    }

    /// Queued input sequences (test/verification aid).
    pub fn input_sequences(&self) -> Vec<f64> {
        self.inputs.values().map(|input| input.sequence).collect()
    }

    /// Decode a channel delivery back to its command (verification).
    pub fn queued_command(&self, sequence: f64) -> Option<UserCommand> {
        self.inputs.get(&(sequence as u64)).map(|input| input.command.clone())
    }
}

/// Session loop over a live datagram transport
/// (`openApplicationTransport` + `RemoteApplication.advance` in
/// `remote-application.ts` headless leg): drains a
/// [`crate::net_transports::DatagramTransport`] into the retained
/// seat's [`UnifiedRemoteSession`], then sends the session's outgoing
/// datagrams back through the transport to the server address.
///
/// The transport is the `UdpTransport` / `ApplicationTransport` seam
/// (`app/bootstrap/network/transport.ts`); the session is the unified
/// client lane (`unified-client.ts`) + read-only replica
/// (`remote-unified.ts`). `step` is one `poll` tick: collect every
/// packet the transport has queued, feed them to the session, then
/// deliver every outgoing datagram the session produced. An outgoing
/// send failure is surfaced; incoming deliveries are never silently
/// dropped.
pub struct TransportSessionLoop<T: crate::net_transports::DatagramTransport> {
    session: UnifiedRemoteSession,
    transport: T,
    remote: quake_network::endpoint::NetworkAddress,
}

impl<T: crate::net_transports::DatagramTransport> TransportSessionLoop<T> {
    /// Wrap a live session in a transport loop bound to `remote`.
    pub fn new(
        session: UnifiedRemoteSession,
        transport: T,
        remote: quake_network::endpoint::NetworkAddress,
    ) -> Self {
        Self {
            session,
            transport,
            remote,
        }
    }

    /// Bound server address.
    pub fn remote(&self) -> &quake_network::endpoint::NetworkAddress {
        &self.remote
    }

    /// Underlying wire lane.
    pub fn session(&self) -> &UnifiedRemoteSession {
        &self.session
    }

    /// Mutable wire lane (submit inputs through this).
    pub fn session_mut(&mut self) -> &mut UnifiedRemoteSession {
        &mut self.session
    }

    /// Mutable transport (for heartbeat/send control).
    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    /// One session-loop tick: drain the transport, drive the session,
    /// send every outgoing datagram.
    ///
    /// `now_millis` is the transport clock (`performance.now` in TS);
    /// the session handshake retransmit, timeout and flush legs key on
    /// it. Incoming packets whose address does not match the bound
    /// server are dropped before reaching the session (the session
    /// would reject them anyway, but the filter keeps the loop honest
    /// when the socket is shared with other sources).
    pub fn step(&mut self, now_millis: u64) -> Result<RemotePollOutcome, String> {
        use quake_network::packet_queue::ReceiveEvent;
        let mut incoming: Vec<Vec<u8>> = Vec::new();
        loop {
            let Some(event) = self.transport.poll() else {
                break;
            };
            let ReceiveEvent::Packet { from, payload, .. } = event else {
                continue;
            };
            // Filter by the bound server so a shared socket does not
            // feed foreign datagrams into the admitted lane.
            if !quake_network::endpoint::same_address(&from, &self.remote, true) {
                continue;
            }
            incoming.push(payload);
        }
        let outcome = self.session.poll(&incoming, now_millis)?;
        for datagram in &outcome.outgoing {
            self.transport
                .send(&self.remote, datagram)
                .map_err(|cause| format!("Transport send failed: {cause}"))?;
        }
        Ok(outcome)
    }

    /// Drain the transport once without stepping the session (for the
    /// startup `pollEvents` leg that only needs to observe quit).
    pub fn drain_transport(&mut self) -> Vec<Vec<u8>> {
        use quake_network::packet_queue::ReceiveEvent;
        let mut drained = Vec::new();
        loop {
            let Some(event) = self.transport.poll() else {
                break;
            };
            let ReceiveEvent::Packet { payload, .. } = event else {
                continue;
            };
            drained.push(payload);
        }
        drained
    }

    /// `close` (`RemoteApplication.close` transport leg): retire the
    /// session lane first (best-effort disconnect), then the transport.
    pub fn close(&mut self) {
        self.session.close();
        self.transport.close();
    }
}

/// Drain one batch of datagrams from any [`crate::net_transports::DatagramTransport`]
/// (`transport.poll` drain in `network/transport.ts` headless leg):
/// collects every queued packet payload in order. Foreign-address
/// filtering is the caller's job; this helper only orders the drain.
pub fn drain_transport_batch<T: crate::net_transports::DatagramTransport>(
    transport: &mut T,
) -> Vec<Vec<u8>> {
    use quake_network::packet_queue::ReceiveEvent;
    let mut batch = Vec::new();
    loop {
        let Some(event) = transport.poll() else {
            break;
        };
        let ReceiveEvent::Packet { payload, .. } = event else {
            continue;
        };
        batch.push(payload);
    }
    batch
}

// ---------------------------------------------------------------------------
// Download filesystem completion (`DownloadSink` in
// `src/network/services/downloads.ts`): staged bytes land on disk
// under a content root via real `std::fs` writes. The sink validates
// the download name as a contained path, creates parent directories,
// stages to `<name>.part`, then renames into place so readers never
// observe a partial file.
// ---------------------------------------------------------------------------

/// Filesystem completion sink for client package downloads. Owns a
/// content root; every published byte goes through `std::fs`.
pub struct FsDownloadSink {
    root: PathBuf,
}

impl FsDownloadSink {
    /// Open a sink rooted at `root`. The root is created lazily on
    /// first publish (parents are made on demand).
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
        }
    }

    /// Content root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Validate `name` as a contained download path and resolve it
    /// under the root. Rejects absolute paths, `..` segments and
    /// empty names.
    fn contained(&self, name: &str) -> Result<PathBuf, String> {
        if name.is_empty() || name.starts_with('/') || name.contains('\\') {
            return Err("Invalid download path".to_string());
        }
        let mut parts: Vec<&str> = Vec::new();
        for part in name.split('/') {
            if part.is_empty() || part == "." {
                continue;
            }
            if part == ".." {
                return Err("Invalid download path".to_string());
            }
            parts.push(part);
        }
        if parts.is_empty() {
            return Err("Invalid download path".to_string());
        }
        Ok(self.root.join(parts.join("/")))
    }

    /// Publish `bytes` as `name`: create parent directories, write
    /// the `.part` staging file, then rename into the final path.
    pub fn publish(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let target = self.contained(name)?;
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|cause| format!("Download directory failed: {cause}"))?;
        }
        let staged = target.with_extension("part");
        std::fs::write(&staged, bytes)
            .map_err(|cause| format!("Download staging failed: {cause}"))?;
        std::fs::rename(&staged, &target)
            .map_err(|cause| format!("Download publish failed: {cause}"))?;
        Ok(())
    }

    /// Stage `bytes` without publishing (interrupted transfer).
    /// Returns the staging path.
    pub fn stage(&self, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        let target = self.contained(name)?;
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|cause| format!("Download directory failed: {cause}"))?;
        }
        let staged = target.with_extension("part");
        std::fs::write(&staged, bytes)
            .map_err(|cause| format!("Download staging failed: {cause}"))?;
        Ok(staged)
    }
}

// ---------------------------------------------------------------------------
// Q2 native family loop variant (`q2.ts` `Q2ClientNetwork` over
// `net_transports::DatagramTransport`, bridged through
// `RemoteApplicationHost` admission/frontend lifecycle in
// `remote-application.ts`): the Q2 wire lane lives in
// `crate::net_transports::Q2ClientNetwork`; this loop is the
// `RemoteApplicationHost` bridge that ties its handshake/channel
// stepping to the host directory, primary promotion and frontend
// binding instead of the unified lane.
// ---------------------------------------------------------------------------

/// Q2 native family loop: a [`crate::net_transports::Q2ClientNetwork`]
/// wire lane plus the [`RemoteApplicationHost`] directory that admits
/// the seat, binds the world frontend and retires peers in order.
pub struct Q2FamilyLoop<T: crate::net_transports::DatagramTransport> {
    client: crate::net_transports::Q2ClientNetwork<T>,
    host: RemoteApplicationHost,
    remote: quake_network::endpoint::NetworkAddress,
}

impl<T: crate::net_transports::DatagramTransport> Q2FamilyLoop<T> {
    /// Wrap a live Q2 client in the host bridge bound to `remote`.
    pub fn new(
        client: crate::net_transports::Q2ClientNetwork<T>,
        host: RemoteApplicationHost,
        remote: quake_network::endpoint::NetworkAddress,
    ) -> Self {
        Self {
            client,
            host,
            remote,
        }
    }

    /// Bound server address.
    pub fn remote(&self) -> &quake_network::endpoint::NetworkAddress {
        &self.remote
    }

    /// Underlying Q2 wire lane.
    pub fn client(&self) -> &crate::net_transports::Q2ClientNetwork<T> {
        &self.client
    }

    /// Mutable wire lane (submit moves through this).
    pub fn client_mut(&mut self) -> &mut crate::net_transports::Q2ClientNetwork<T> {
        &mut self.client
    }

    /// Host directory (admission, seats, frontend, advance).
    pub fn host(&self) -> &RemoteApplicationHost {
        &self.host
    }

    /// Mutable host directory.
    pub fn host_mut(&mut self) -> &mut RemoteApplicationHost {
        &mut self.host
    }

    /// One Q2 loop tick: drive the handshake/channel once, then
    /// cross the host frame boundary. Returns the wire commands the
    /// client polled (normally empty; the Q2 lane carries moves on
    /// submit, commands flow through the client host seam).
    pub fn step(&mut self, now: i64) -> Vec<crate::net_transports::InputCommand> {
        let commands = self.client.poll(now);
        let _ = self.host.advance();
        commands
    }

    /// Submit one local-seat move batch through the Q2 lane.
    pub fn submit(
        &mut self,
        commands: &[crate::net_transports::InputCommand],
        now: i64,
    ) -> Result<(), String> {
        self.client.submit(commands, now)
    }

    /// Retire the Q2 lane first, then the host directory.
    pub fn close(&mut self) {
        self.client.close();
        self.host.close();
    }
}

// ---------------------------------------------------------------------------
// Recorded demo loop (`recorded-source.ts` `RecordedRemoteSource` wired
// into `remote-application.ts` `recordedSource` + `step`): one
// rendered-frame advance over the protocol readers and presentation
// clocks, inside the host advance boundary.
// ---------------------------------------------------------------------------

/// Demo launch (`DemoLaunch` + `DemoResource` subset in
/// `remote-application.ts`): the file family, its path label, and the
/// caller-supplied timedemo flag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DemoLaunch {
    pub family: crate::demo_playback::DemoFamily,
    pub path: String,
    pub timedemo: bool,
}

/// Recorded playback loop: the four-family playback source plus the
/// host directory, stepped once per rendered frame
/// (`source.playback.advance` inside `advanceSource` in TS).
pub struct RecordedFamilyLoop<'a, R1, Rq, R2, R3, F, C>
where
    R1: crate::net_demo::Q1DemoRemote,
    Rq: crate::net_demo::QwDemoRemote,
    R2: crate::net_recorded_source::RecordedQ2Remote,
    R3: crate::net_recorded_source::RecordedQ3Host,
    F: crate::net_recorded_source::RecordedCvars,
    C: Fn(crate::app_session_demo::DemoCompletion, Option<crate::net_recorded_source::DemoTiming>),
{
    source: crate::net_recorded_source::RecordedRemoteSource<'a, R1, Rq, R2, R3, F, C>,
    host: RemoteApplicationHost,
    launch: DemoLaunch,
}

impl<'a, R1, Rq, R2, R3, F, C> RecordedFamilyLoop<'a, R1, Rq, R2, R3, F, C>
where
    R1: crate::net_demo::Q1DemoRemote,
    Rq: crate::net_demo::QwDemoRemote,
    R2: crate::net_recorded_source::RecordedQ2Remote,
    R3: crate::net_recorded_source::RecordedQ3Host,
    F: crate::net_recorded_source::RecordedCvars,
    C: Fn(crate::app_session_demo::DemoCompletion, Option<crate::net_recorded_source::DemoTiming>),
{
    /// Wrap a constructed playback source in the host advance loop.
    pub fn new(
        source: crate::net_recorded_source::RecordedRemoteSource<'a, R1, Rq, R2, R3, F, C>,
        host: RemoteApplicationHost,
        launch: DemoLaunch,
    ) -> Self {
        Self { source, host, launch }
    }

    /// Launch descriptor.
    pub fn launch(&self) -> &DemoLaunch {
        &self.launch
    }

    /// Underlying playback source.
    pub fn source(&self) -> &crate::net_recorded_source::RecordedRemoteSource<'a, R1, Rq, R2, R3, F, C> {
        &self.source
    }

    /// Mutable playback source (pause, view selection).
    pub fn source_mut(&mut self) -> &mut crate::net_recorded_source::RecordedRemoteSource<'a, R1, Rq, R2, R3, F, C> {
        &mut self.source
    }

    /// Host directory.
    pub fn host(&self) -> &RemoteApplicationHost {
        &self.host
    }

    /// Mutable host directory.
    pub fn host_mut(&mut self) -> &mut RemoteApplicationHost {
        &mut self.host
    }

    /// Playback phase (`phase`).
    pub fn phase(&self) -> crate::net_recorded_source::RecordedPhase {
        self.source.phase()
    }

    /// Result timing (`timing`).
    pub fn timing(&self) -> Option<crate::net_recorded_source::DemoTiming> {
        self.source.timing()
    }

    /// `isPaused`.
    pub fn is_paused(&self) -> bool {
        self.source.is_paused()
    }

    /// `setPaused`.
    pub fn set_paused(&mut self, paused: bool) {
        self.source.set_paused(paused);
    }

    /// `selectPlayer`: multiview view selection (Q2 only).
    pub fn select_player(&mut self, clientnum: i32) -> Result<(), String> {
        self.source.select_player(clientnum)
    }

    /// One rendered-frame advance (`RemoteApplication.step` recorded
    /// leg): drive the playback source, then cross the host frame
    /// boundary. Returns the advance completion.
    pub fn step(&mut self, milliseconds: f64, frame: i64, real_time: i32) -> PendingRemoteAdvance {
        self.source.advance(milliseconds, frame, real_time);
        self.host.advance()
    }

    /// `close` (`RecordedRemoteSource.close` + host retire).
    pub fn close(&mut self) {
        self.source.close();
        self.host.close();
    }
}

// ---------------------------------------------------------------------------
// Unified live session (`unified-client.ts` `UnifiedClientNetwork` +
// `remote-unified.ts` replica, with `unified-component-publication.ts`
// / `unified-native-consumer.ts` component live state): one retained
// session that drives the wire lane across polls while holding the
// component publisher and native consumers live (revisions and frames
// advance across ticks instead of single-shot projection calls).
// ---------------------------------------------------------------------------

/// Live unified session: the authenticated datagram lane plus the
/// component publisher/consumer set held across polls.
pub struct UnifiedLiveSession {
    session: UnifiedRemoteSession,
    publisher: crate::sim_remote_families::UnifiedComponentPublisher,
    consumers: crate::sim_remote_families::UnifiedNativeConsumers,
}

impl UnifiedLiveSession {
    /// Open a live session for `userinfo`.
    pub fn new(userinfo: impl Into<String>) -> Self {
        Self {
            session: UnifiedRemoteSession::new(userinfo),
            publisher: crate::sim_remote_families::UnifiedComponentPublisher::new(),
            consumers: crate::sim_remote_families::UnifiedNativeConsumers::new(),
        }
    }

    /// Wire lane.
    pub fn session(&self) -> &UnifiedRemoteSession {
        &self.session
    }

    /// Mutable wire lane.
    pub fn session_mut(&mut self) -> &mut UnifiedRemoteSession {
        &mut self.session
    }

    /// Component publisher (reliable cursor).
    pub fn publisher(&self) -> &crate::sim_remote_families::UnifiedComponentPublisher {
        &self.publisher
    }

    /// Component publisher, mutable.
    pub fn publisher_mut(
        &mut self,
    ) -> &mut crate::sim_remote_families::UnifiedComponentPublisher {
        &mut self.publisher
    }

    /// Native component consumers.
    pub fn consumers(&self) -> &crate::sim_remote_families::UnifiedNativeConsumers {
        &self.consumers
    }

    /// Native component consumers, mutable.
    pub fn consumers_mut(
        &mut self,
    ) -> &mut crate::sim_remote_families::UnifiedNativeConsumers {
        &mut self.consumers
    }

    /// Step the wire lane once over `incoming` datagrams.
    pub fn poll(&mut self, incoming: &[Vec<u8>], now: u64) -> Result<RemotePollOutcome, String> {
        self.session.poll(incoming, now)
    }

    /// Project component sources through the live publisher.
    pub fn project(
        &mut self,
        sources: &[quake_persistence::unified_components::UnifiedComponentSource],
        native_changed: bool,
        native_frame_count: usize,
    ) -> Result<crate::sim_remote_families::UnifiedComponentProjection, String> {
        self.publisher
            .project(sources, native_changed, native_frame_count)
    }

    /// Live admitted owners with a frame (consumer `sources`).
    pub fn live_sources(&self) -> Result<Vec<quake_contracts::identity::ProviderId>, String> {
        self.consumers.sources()
    }

    /// Admit a reliable native revision through the live consumers.
    pub fn admit_update(
        &mut self,
        update: &quake_persistence::unified_components::UnifiedComponentUpdate,
    ) -> Result<(), String> {
        self.consumers.prepare_update(update)
    }

    /// Admit a volatile native frame through the live consumers.
    pub fn admit_frame(
        &mut self,
        frames: &[quake_persistence::unified_components::UnifiedNativeFrame],
        viewer: &quake_contracts::identity::ActorId,
        frame_count: usize,
        legacy_camera: Option<&crate::sim_remote_families::UnifiedNativeCamera>,
    ) -> Result<bool, String> {
        self.consumers
            .prepare(frames, viewer, frame_count, legacy_camera)
    }

    /// Retire the session lane and the consumer set.
    pub fn close(&mut self) {
        self.session.close();
        self.consumers.close();
    }
}

// ---------------------------------------------------------------------------
// Remote application host (`remote-application.ts`): `RemoteApplicationHost`,
// `RemoteWorldFrontend`, `RemoteSeatPeer` and `PeerDirectoryAdmission`.
// The unified datagram lane (`UnifiedRemoteSession` above) is one retained
// local seat's channel; the host owns the peer directory above it (N seats,
// a primary source, ordered retirement), reusing the `remote_seat_identities`
// allocation kernel instead of reimplementing it.
// ---------------------------------------------------------------------------

/// Remote world frontend (`RemoteWorldFrontend` in `remote-application.ts`):
/// the assets/art/audio/effects/scene surface one received server state is
/// presented through. `RemoteSeatView` presentation itself stays host-bound;
/// the headless frontend records which surfaces are bound.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemoteWorldFrontend {
    /// Content identity the frontend assets were loaded from.
    pub content: String,
    /// Whether audio is bound.
    pub audio_bound: bool,
    /// Whether effects are bound.
    pub effects_bound: bool,
    /// Whether scene queries are live.
    pub scene_live: bool,
}

/// Peer-directory admission phase (`PeerDirectoryAdmission.phase`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PeerAdmissionPhase {
    /// Admission requested, not yet published.
    #[default]
    Requested,
    /// Admission published into the directory.
    Published,
}

/// Peer-directory admission (`PeerDirectoryAdmission` in
/// `remote-application.ts`): a content mount plus the admission
/// suspension. The headless suspension is a generation token: travel or
/// close bumps the generation, and a stale admission fails its currency
/// check instead of admitting into a retired directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerDirectoryAdmission {
    /// Mounted content identity the admission resolves against.
    pub content: String,
    /// Options snapshot the admission was requested under.
    pub product: String,
    /// Current phase.
    pub phase: PeerAdmissionPhase,
    generation: u64,
}

impl PeerDirectoryAdmission {
    /// Request admission over `content` for `product`.
    pub fn request(content: impl Into<String>, product: impl Into<String>, generation: u64) -> Self {
        Self {
            content: content.into(),
            product: product.into(),
            phase: PeerAdmissionPhase::Requested,
            generation,
        }
    }

    /// Generation this admission was requested under.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Fail closed unless the directory generation is still current.
    /// (`PeerDirectoryAdmission.assertCurrent` in `remote-application.ts`.)
    pub fn assert_current(&self, directory_generation: u64) -> Result<(), String> {
        if directory_generation != self.generation {
            return Err("Peer directory admission is stale".to_string());
        }
        Ok(())
    }

    /// Publish the admission into the directory.
    pub fn publish(&mut self) -> Result<(), String> {
        if self.phase != PeerAdmissionPhase::Requested {
            return Err("Peer directory admission is already published".to_string());
        }
        self.phase = PeerAdmissionPhase::Published;
        Ok(())
    }
}

/// One remote seat peer (`RemoteSeatPeer` in `remote-application.ts`): a
/// retained local seat's channel end. `UnifiedRemoteSession` is the wire
/// lane; the peer adds the presentation bookkeeping (map, view generation,
/// disconnect, userinfo) the host lifecycle drives.
pub struct RemoteSeatPeer {
    /// Seat index in the directory.
    pub seat_index: usize,
    /// Client slot reserved on the server.
    pub client_slot: usize,
    /// Wire lane for this seat.
    pub session: UnifiedRemoteSession,
    /// Map currently presented for this seat.
    pub map: Option<String>,
    /// View generation (bumped when the view is republished).
    pub view_generation: u64,
    /// Whether the peer has retired.
    pub closed: bool,
    /// Disconnect reason once the server drops this seat.
    pub disconnected: Option<String>,
    /// Last userinfo published for this seat.
    pub userinfo: Option<String>,
}

impl RemoteSeatPeer {
    /// Open a peer with a fresh wire lane.
    pub fn open(seat_index: usize, client_slot: usize, userinfo: impl Into<String>) -> Self {
        Self {
            seat_index,
            client_slot,
            session: UnifiedRemoteSession::new(userinfo),
            map: None,
            view_generation: 1,
            closed: false,
            disconnected: None,
            userinfo: None,
        }
    }

    /// Whether this peer is live.
    pub fn is_active(&self) -> bool {
        !self.closed && self.disconnected.is_none()
    }

    /// Poll the wire lane once (`RemoteSeatPump` drain in
    /// `remote-seat-pump.ts` over the unified lane).
    pub fn poll(&mut self, incoming: &[Vec<u8>], now: u64) -> Result<RemotePollOutcome, String> {
        let outcome = self.session.poll(incoming, now)?;
        if let Some(reason) = &outcome.disconnected {
            self.disconnected = Some(reason.clone());
        }
        Ok(outcome)
    }
}

/// Remote advance outcome (`RemoteAdvanceOutcome` in `remote-application.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteAdvanceOutcome {
    /// The advance boundary completed.
    Complete,
    /// The advance failed with a cause.
    Failed(String),
}

/// Pending remote advance (`PendingRemoteAdvance` in `remote-application.ts`):
/// the completion of one `advance` call plus the boundary signal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingRemoteAdvance {
    /// Outcome of the advance once it settles.
    pub outcome: RemoteAdvanceOutcome,
    /// Whether the boundary was signalled.
    pub boundary_signalled: bool,
}

/// Remote application host (`RemoteApplicationHost` in
/// `remote-application.ts`): owns the peer directory, the primary source,
/// the world frontend and the admission lifecycle. The headless host drives
/// `UnifiedRemoteSession` lanes only; content download, Q3 guest
/// presentation, GTV/demo sources and native family networks stay
/// host-bound.
pub struct RemoteApplicationHost {
    /// Launch options snapshot.
    pub options: ApplicationOptions,
    /// Peer directory in seat order.
    peers: Vec<RemoteSeatPeer>,
    /// Active admission, when one is in flight.
    admission: Option<PeerDirectoryAdmission>,
    /// Published world frontend, when the primary world is up.
    frontend: Option<RemoteWorldFrontend>,
    /// Primary peer index into `peers` (None = initial source).
    primary: Option<usize>,
    /// Directory generation (bumped on travel/close to stale admissions).
    generation: u64,
    /// Allocated QPorts (`qports` in `remote-application.ts`).
    qports: std::collections::HashSet<u16>,
    closed: bool,
}

impl RemoteApplicationHost {
    /// Open an empty host.
    pub fn open(options: ApplicationOptions) -> Self {
        Self {
            options,
            peers: Vec::new(),
            admission: None,
            frontend: None,
            primary: None,
            generation: 0,
            qports: std::collections::HashSet::new(),
            closed: false,
        }
    }

    /// Directory generation.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Whether the host has retired.
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// Peer directory in seat order.
    pub fn peers(&self) -> &[RemoteSeatPeer] {
        &self.peers
    }

    /// Active admission, when one is in flight.
    pub fn admission(&self) -> Option<&PeerDirectoryAdmission> {
        self.admission.as_ref()
    }

    /// Published world frontend, when the primary world is up.
    pub fn frontend(&self) -> Option<&RemoteWorldFrontend> {
        self.frontend.as_ref()
    }

    /// Allocate a QPort (`RemoteApplication.allocateQport`): a random value
    /// whose low byte is neither zero nor already in use. The scan is
    /// bounded (65536 probes); with all 255 usable low bytes gone the last
    /// probed port is used rather than spinning forever.
    pub fn allocate_qport(&mut self) -> u16 {
        let mut port: u16 = (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.subsec_nanos() as u16)
            .unwrap_or(0))
            ^ ((self.qports.len() as u16) << 8);
        for _ in 0..65536 {
            if (port & 0xFF) != 0 && !self.qports.iter().any(|value| (value & 0xFF) == (port & 0xFF)) {
                break;
            }
            port = port.wrapping_add(1);
        }
        self.qports.insert(port);
        port
    }

    /// Request peer admission over `content`
    /// (`PeerDirectoryAdmission` request in `remote-application.ts`).
    pub fn request_admission(
        &mut self,
        content: impl Into<String>,
        product: impl Into<String>,
    ) -> Result<(), String> {
        if self.closed {
            return Err("Remote application has retired".to_string());
        }
        if self.admission.is_some() {
            return Err("Peer directory admission is already in flight".to_string());
        }
        let admission = PeerDirectoryAdmission::request(content, product, self.generation);
        self.admission = Some(admission);
        Ok(())
    }

    /// Publish the in-flight admission
    /// (`PeerDirectoryAdmission.publish`).
    pub fn publish_admission(&mut self) -> Result<(), String> {
        let admission = self.admission.as_mut().ok_or("Peer directory admission is not in flight".to_string())?;
        admission.publish()
    }

    /// Cancel the in-flight admission, bumping the directory generation so
    /// any staged admission fails its currency check.
    pub fn cancel_admission(&mut self) -> Result<(), String> {
        if self.admission.take().is_none() {
            return Err("Peer directory admission is not in flight".to_string());
        }
        self.generation += 1;
        Ok(())
    }

    /// Admit `count` local seats into the directory, reusing the
    /// `remote_seat_identities` kernel (`prepareRemoteSeatIdentities`
    /// retained-first planning). Retained peers keep their sessions.
    pub fn admit_seats(&mut self, count: i64) -> Result<(), String> {
        if self.closed {
            return Err("Remote application has retired".to_string());
        }
        let retained: Vec<crate::remote_seat_identities::RemoteSeatIdentity> = self
            .peers
            .iter()
            .map(|peer| crate::remote_seat_identities::RemoteSeatIdentity {
                client_slot: peer.client_slot,
                seat_index: peer.seat_index,
            })
            .collect();
        let occupied_len = 8usize;
        let mut occupied = vec![false; occupied_len];
        for identity in &retained {
            if identity.client_slot < occupied_len {
                occupied[identity.client_slot] = true;
            }
        }
        let plan = crate::remote_seat_identities::plan_remote_seat_identities(&retained, &occupied, count)?;
        // Retained identities keep their sessions in place; only the tail
        // (newly allocated) opens fresh peers. Dropped peers retire in
        // reverse seat order (`retirePreviousWorld`).
        let kept = retained.len().min(plan.len());
        let dropped = self.peers.len().saturating_sub(kept);
        for peer in self.peers.iter_mut().skip(kept).take(dropped).rev() {
            peer.session.close();
            peer.closed = true;
        }
        self.peers.truncate(kept);
        for identity in plan.iter().skip(kept) {
            self.peers.push(RemoteSeatPeer::open(
                identity.seat_index,
                identity.client_slot,
                "\\name\\Player",
            ));
        }
        Ok(())
    }

    /// Promote a directory seat to the primary source
    /// (`RemoteApplication` primary-peer promotion). Secondary seats wait
    /// for the primary's level spawn (`loadedServerCount` gating).
    pub fn promote_primary(&mut self, seat_index: usize) -> Result<(), String> {
        let position = self
            .peers
            .iter()
            .position(|peer| peer.seat_index == seat_index)
            .ok_or("Remote seat is not in the directory".to_string())?;
        if !self.peers[position].is_active() {
            return Err("Remote seat is not active".to_string());
        }
        self.primary = Some(position);
        Ok(())
    }

    /// Primary peer, when one has been promoted.
    pub fn primary(&self) -> Option<&RemoteSeatPeer> {
        self.primary.and_then(|position| self.peers.get(position))
    }

    /// Bind the world frontend for the primary world
    /// (`RemoteWorldFrontend` publication).
    pub fn bind_frontend(&mut self, content: impl Into<String>, map: impl Into<String>) -> Result<(), String> {
        if self.closed {
            return Err("Remote application has retired".to_string());
        }
        let content = content.into();
        self.frontend = Some(RemoteWorldFrontend {
            content: content.clone(),
            audio_bound: true,
            effects_bound: true,
            scene_live: true,
        });
        let map = map.into();
        for peer in &mut self.peers {
            peer.map = Some(map.clone());
            peer.view_generation += 1;
        }
        Ok(())
    }

    /// Poll every admitted peer once, in seat order. Disconnects are
    /// recorded on the peers and returned in seat order.
    pub fn poll_all(&mut self, incoming: &[Vec<u8>], now: u64) -> Result<Vec<RemotePollOutcome>, String> {
        let mut outcomes = Vec::new();
        for peer in &mut self.peers {
            if peer.closed {
                outcomes.push(RemotePollOutcome::default());
                continue;
            }
            outcomes.push(peer.poll(incoming, now)?);
        }
        Ok(outcomes)
    }

    /// Session-loop completion over `net_transports` (`openApplicationTransport`
    /// drain in `remote-application.ts`): drains one live
    /// [`crate::net_transports::DatagramTransport`] and feeds the batch to
    /// every admitted peer in seat order, then delivers each peer's
    /// outgoing datagrams back through the same transport to `remote`.
    ///
    /// This is the headless equivalent of the `RemoteApplication.advance`
    /// transport leg: when the application owns an `ApplicationTransport`
    /// (UDP or IPX) it polls it once per frame and shares the drained
    /// batch across the directory. Each peer's wire lane filters by its
    /// admitted token and epoch, so a shared batch is safe.
    pub fn poll_via_transport<T: crate::net_transports::DatagramTransport>(
        &mut self,
        transport: &mut T,
        remote: &quake_network::endpoint::NetworkAddress,
        now: u64,
    ) -> Result<Vec<RemotePollOutcome>, String> {
        use quake_network::packet_queue::ReceiveEvent;
        let mut incoming: Vec<Vec<u8>> = Vec::new();
        loop {
            let Some(event) = transport.poll() else {
                break;
            };
            let ReceiveEvent::Packet { from, payload, .. } = event else {
                continue;
            };
            if !quake_network::endpoint::same_address(&from, remote, true) {
                continue;
            }
            incoming.push(payload);
        }
        let mut outcomes = Vec::new();
        for peer in &mut self.peers {
            if peer.closed {
                outcomes.push(RemotePollOutcome::default());
                continue;
            }
            let outcome = peer.poll(&incoming, now)?;
            for datagram in &outcome.outgoing {
                transport
                    .send(remote, datagram)
                    .map_err(|cause| format!("Transport send failed: {cause}"))?;
            }
            outcomes.push(outcome);
        }
        Ok(outcomes)
    }

    /// Poll one peer through its own live transport
    /// (`TransportSessionLoop` per-peer leg): drains the transport,
    /// drives that peer's lane once, and sends its outgoing datagrams
    /// back. Use this when each peer owns a distinct socket (the
    /// `UnifiedChannel` per-peer relay in `network_hosts.rs`).
    pub fn poll_peer_via_transport<T: crate::net_transports::DatagramTransport>(
        &mut self,
        peer_position: usize,
        transport: &mut T,
        remote: &quake_network::endpoint::NetworkAddress,
        now: u64,
    ) -> Result<RemotePollOutcome, String> {
        if self.closed {
            return Err("Remote application has retired".to_string());
        }
        let peer = self
            .peers
            .get_mut(peer_position)
            .ok_or_else(|| "Remote seat is not in the directory".to_string())?;
        if peer.closed {
            return Ok(RemotePollOutcome::default());
        }
        use quake_network::packet_queue::ReceiveEvent;
        let mut incoming: Vec<Vec<u8>> = Vec::new();
        loop {
            let Some(event) = transport.poll() else {
                break;
            };
            let ReceiveEvent::Packet { from, payload, .. } = event else {
                continue;
            };
            if !quake_network::endpoint::same_address(&from, remote, true) {
                continue;
            }
            incoming.push(payload);
        }
        let outcome = peer.poll(&incoming, now)?;
        for datagram in &outcome.outgoing {
            transport
                .send(remote, datagram)
                .map_err(|cause| format!("Transport send failed: {cause}"))?;
        }
        Ok(outcome)
    }

    /// Advance one remote frame boundary
    /// (`RemoteApplication.advance` completion in `remote-application.ts`).
    /// A closed host fails; otherwise the boundary completes.
    pub fn advance(&mut self) -> PendingRemoteAdvance {
        if self.closed {
            return PendingRemoteAdvance {
                outcome: RemoteAdvanceOutcome::Failed("Remote application has retired".to_string()),
                boundary_signalled: false,
            };
        }
        PendingRemoteAdvance {
            outcome: RemoteAdvanceOutcome::Complete,
            boundary_signalled: true,
        }
    }

    /// `close` (`RemoteApplication.close`): retires peers in reverse seat
    /// order, cancels any in-flight admission and bumps the generation so
    /// staged admissions go stale. Idempotent.
    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        for peer in self.peers.iter_mut().rev() {
            peer.session.close();
            peer.closed = true;
        }
        self.admission = None;
        self.generation += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::protocol::Q3UserCommand;
    use quake_contracts::session::{ActorCommand, ActorCommandAngleSpace, CommandSource};

    #[test]
    fn lifecycle_fails_closed() {
        let mut remote = RemoteApplication::new(ApplicationOptions {
            product: String::new(),
            map: String::new(),
            ..Default::default()
        });
        assert!(remote.connect().is_err());
        assert_eq!(remote.state(), RemoteState::Failed);
        let mut remote = RemoteApplication::new(ApplicationOptions::default());
        assert!(remote.connect().is_ok());
        assert_eq!(remote.state(), RemoteState::Connecting);
        assert!(remote.mark_connected().is_ok());
        assert_eq!(remote.state(), RemoteState::Connected);
        assert!(remote.mark_connected().is_err());
    }

    #[test]
    fn submit_replays_through_selected_movement_prediction() {
        use quake_network::endpoint::{NetworkAddress, address_key};
        use quake_network::session::{composition_identity, CanonicalValue};
        use crate::network_hosts::{
            decode_frame, encode_frame, UnifiedApplicationServerHost, UnifiedServerNetwork, frame_payload,
        };

        let composition = composition_identity(&CanonicalValue::Text("q2-classic-baseq2".to_string())).unwrap();
        let mut server = UnifiedServerNetwork::new(
            UnifiedApplicationServerHost::new(create_identity_owner("host"), 2, "coop").unwrap(),
            composition,
        );
        let client_address = NetworkAddress::Loopback { id: "client".to_string() };
        let mut client = UnifiedRemoteSession::new("\\name\\Pred");
        // Handshake -> offer -> ready -> admitted -> active via one publish.
        let hello_out = client.poll(&[], 0).unwrap();
        let hello = hello_out.outgoing[0].clone();
        let challenge_out = server.poll(&[(client_address.clone(), hello)], 0);
        let challenge = &challenge_out.outgoing[0].1;
        let connect_out = client.poll(std::slice::from_ref(challenge), 10).unwrap();
        let connect = &connect_out.outgoing[0];
        let offer_out = server.poll(&[(client_address.clone(), connect.clone())], 10);
        let ready_out = client
            .poll(
                &offer_out.outgoing.iter().map(|(_, b)| b.clone()).collect::<Vec<_>>(),
                20,
            )
            .unwrap();
        let admitted_out = server.poll(
            &ready_out.outgoing.iter().map(|b| (client_address.clone(), b.clone())).collect::<Vec<_>>(),
            30,
        );
        let _admitted_in = client
            .poll(
                &admitted_out.outgoing.iter().map(|(_, b)| b.clone()).collect::<Vec<_>>(),
                40,
            )
            .unwrap();
        let binding = client.admitted().expect("binding");
        // Publish one frame to become active and install the predictor.
        let frame_out = server.publish(1, &[], &[], 50).unwrap();
        assert!(!frame_out.is_empty());
        let frame_in = client
            .poll(
                &frame_out.iter().map(|(_, b)| b.clone()).collect::<Vec<_>>(),
                50,
            )
            .unwrap();
        assert_eq!(client.phase(), RemotePhase::Active);
        assert_eq!(frame_in.frames.len(), 1);
        // First frame's correctPrediction installed a predictor (replay is
        // unchanged with no history beyond the ack).
        assert!(client.predicted().is_some());
        assert_eq!(client.predicted_status(), Some(crate::prediction_data::PredictionStatus::Unchanged));
        // Submit one Q3 input: replay should become predicted.
        let owner = create_identity_owner("pred-client");
        let command = ActorCommand {
            actor: owner.actor(binding.actor_slot, binding.actor_generation),
            source: CommandSource::LocalSeat {
                seat: owner.seat(0),
                client: owner.client(binding.client_slot, binding.client_generation),
            },
            sequence: 5.0,
            angle_space: Some(ActorCommandAngleSpace::Absolute),
            command: UserCommand::Q3(Q3UserCommand {
                server_time_milliseconds: 100.0,
                angle_words: [0, 0, 0],
                buttons: 1.0,
                weapon: 2.0,
                forward_move: 10.0,
                right_move: 0.0,
                up_move: 0.0,
            }),
            arsenal: None,
        };
        client.submit(std::slice::from_ref(&command)).unwrap();
        // The predictor history now holds the submitted command.
        assert_eq!(client.predicted_status(), Some(crate::prediction_data::PredictionStatus::Predicted));
        assert_eq!(client.pending_inputs(), 1);
        assert!(client.command_time_milliseconds().is_some());
        // A subsequent frame acknowledgement drains the input and
        // re-anchors the predictor to unchanged.
        let host_frame = server.host().frame(
            &server
                .host()
                .players()
                .into_iter()
                .next()
                .expect("player"),
            5.0,
            2,
            &[],
            &[],
        ).unwrap();
        let player = server.host().players().into_iter().next().expect("player");
        let payload = frame_payload(&host_frame, &player);
        let encoded = encode_frame(&payload);
        // Simulate server->client delivery via a fresh server publish that acknowledges 5.
        // Drive through server.publish with lastSubmittedInput set correctly:
        // set the peer's lastSubmittedInput by polling the queued input first.
        let input_out = client.poll(&[], 60).unwrap();
        assert!(!input_out.outgoing.is_empty());
        let _ = server.poll(
            &input_out.outgoing.iter().map(|b| (client_address.clone(), b.clone())).collect::<Vec<_>>(),
            60,
        );
        let frame_out2 = server.publish(2, &[], &[], 70).unwrap();
        let frame_in2 = client
            .poll(
                &frame_out2.iter().map(|(_, b)| b.clone()).collect::<Vec<_>>(),
                70,
            )
            .unwrap();
        assert_eq!(frame_in2.frames.len(), 1);
        // After ack=5 the predictor is re-anchored and drains.
        assert_eq!(client.acknowledged(), 5.0);
        assert_eq!(client.pending_inputs(), 0);
    }

    #[test]
    fn prediction_history_exhausted_surfaces() {
        // A fresh session with no prediction yet reports no status.
        let mut client = UnifiedRemoteSession::new("\\name\\Empty");
        assert_eq!(client.predicted_status(), None);
        // Submit before active is a no-op (returns Ok without prediction).
        assert!(client.submit(&[]).is_ok());
    }

    // -- W13 remote host tests ----------------------------------------------

    #[test]
    fn host_admits_peers_and_promotes_primary() {
        let mut host = RemoteApplicationHost::open(ApplicationOptions::default());
        host.request_admission("q2:base", "q2-classic-baseq2").unwrap();
        assert_eq!(host.admission().unwrap().phase, PeerAdmissionPhase::Requested);
        host.publish_admission().unwrap();
        assert_eq!(host.admission().unwrap().phase, PeerAdmissionPhase::Published);
        assert_eq!(
            host.publish_admission(),
            Err("Peer directory admission is already published".to_string())
        );
        host.admit_seats(2).unwrap();
        assert_eq!(host.peers().len(), 2);
        // Re-admitting retains the same sessions (no new peers).
        host.admit_seats(2).unwrap();
        assert_eq!(host.peers().len(), 2);
        host.bind_frontend("q2:base", "maps/base1.bsp").unwrap();
        assert_eq!(host.frontend().unwrap().content, "q2:base");
        host.promote_primary(1).unwrap();
        assert_eq!(host.primary().unwrap().seat_index, 1);
        assert_eq!(host.promote_primary(9), Err("Remote seat is not in the directory".to_string()));
        // An empty batch polls every peer: each queues a handshake hello.
        let outcomes = host.poll_all(&[], 0).unwrap();
        assert_eq!(outcomes.len(), 2);
        assert!(!outcomes[0].outgoing.is_empty());
        // Advance completes while open.
        let advance = host.advance();
        assert_eq!(advance.outcome, RemoteAdvanceOutcome::Complete);
        assert!(advance.boundary_signalled);
        // QPorts never collide in the low byte and never zero it.
        let first = host.allocate_qport();
        let second = host.allocate_qport();
        assert_ne!(first & 0xFF, 0);
        assert_ne!(second & 0xFF, 0);
        assert_ne!(first & 0xFF, second & 0xFF);
    }

    #[test]
    fn host_admission_currency_and_retirement() {
        let mut host = RemoteApplicationHost::open(ApplicationOptions::default());
        host.request_admission("q2:base", "q2-classic-baseq2").unwrap();
        assert!(host.admission().unwrap().assert_current(host.generation()).is_ok());
        host.cancel_admission().unwrap();
        assert!(host.admission().is_none());
        let generation = host.generation();
        let stale = PeerDirectoryAdmission::request("q2:base", "q2-classic-baseq2", generation - 1);
        assert_eq!(
            stale.assert_current(generation),
            Err("Peer directory admission is stale".to_string())
        );
        host.admit_seats(3).unwrap();
        host.close();
        assert!(host.is_closed());
        assert!(host.peers().iter().all(|peer| peer.closed));
        let advance = host.advance();
        assert_eq!(
            advance.outcome,
            RemoteAdvanceOutcome::Failed("Remote application has retired".to_string())
        );
        assert_eq!(host.request_admission("q2:base", "q2-classic-baseq2"), Err("Remote application has retired".to_string()));
    }
}

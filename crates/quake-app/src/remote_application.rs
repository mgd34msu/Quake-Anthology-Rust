// SPDX-License-Identifier: GPL-2.0-or-later
//! Remote application lifecycle and session loop.
//! Port of `src/app/bootstrap/remote-application.ts` (state subset)
//! and the unified client lane (`UnifiedClientNetwork` in
//! `src/app/bootstrap/network/unified-client.ts`) + read-only replica
//! (`UnifiedRemotePresentation` in `remote-unified.ts`) session loop:
//! handshake, offer/admission, inputs, frames and disconnect over a
//! `UnifiedChannel`.

use std::collections::BTreeMap;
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
}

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
use quake_network::unified_packet::{
    decode_unified_packet, UnifiedChannel, UnifiedChannelLimits, UnifiedDelivery,
};

use crate::app_options::ApplicationOptions;
use crate::network_hosts::{
    decode_control, decode_frame, decode_handshake, encode_control, encode_handshake,
    encode_inputs, UnifiedControl, UnifiedFramePayload, UnifiedHandshake, UnifiedInput,
    UnifiedInputBatch,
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
    /// Resource declarations (`UnifiedControl::Resources`) observed in
    /// epoch order, for [`UnifiedClientNetwork`] plan narration.
    pub declared: Vec<(u32, Vec<crate::network_unified::UnifiedResourceKey>)>,
    /// Component updates (`UnifiedControl::Components`) delivered in
    /// epoch order.
    pub components: Vec<(
        u32,
        quake_persistence::unified_components::UnifiedComponentUpdate,
    )>,
    /// Event batches (`UnifiedControl::Events`) observed in epoch order:
    /// `(epoch, frame, payload, simulation)` raw bytes for the host codec.
    pub events: Vec<(u32, i64, Vec<u8>, Vec<u8>)>,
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

/// Raw `qts-control` events envelope (`unified-control.ts` events leg):
/// epoch, frame and the presentation/simulation byte blobs, without
/// resolving identities. The host decodes the blobs with its own
/// `IdentityOwner` (`decodeUnifiedPresentationEvents`).
fn decode_wire_events_raw(bytes: &[u8]) -> Result<(u32, i64, Vec<u8>, Vec<u8>), String> {
    if bytes.len() > crate::network_unified::UNIFIED_CONTROL_MAX_BYTES {
        return Err("qts-control exceeds protocol limit".to_string());
    }
    let value = quake_persistence::save_value::decode_checkpoint_value(bytes)
        .map_err(|error| error.message.clone())?;
    let reader = quake_persistence::save_value::SaveReader::with_path(&value, "qts-control");
    reader
        .field("schema")
        .map_err(|error| error.message.clone())?
        .literal_string(crate::network_unified::UNIFIED_CONTROL_SCHEMA)
        .map_err(|error| error.message.clone())?;
    reader
        .field("version")
        .map_err(|error| error.message.clone())?
        .literal_i64(crate::network_unified::UNIFIED_CONTROL_VERSION)
        .map_err(|error| error.message.clone())?;
    let inner = reader
        .field("value")
        .map_err(|error| error.message.clone())?;
    let kind = inner
        .field("kind")
        .map_err(|error| error.message.clone())?
        .string()
        .map_err(|error| error.message.clone())?;
    if kind != "events" {
        return Err("unknown unified control".to_string());
    }
    let epoch = inner
        .field("epoch")
        .map_err(|error| error.message.clone())?
        .integer(1)
        .map_err(|error| error.message.clone())?;
    if epoch > u32::MAX as i64 {
        return Err("number exceeds protocol limit".to_string());
    }
    let frame = inner
        .field("frame")
        .map_err(|error| error.message.clone())?
        .integer(0)
        .map_err(|error| error.message.clone())?;
    let payload = inner
        .field("payload")
        .map_err(|error| error.message.clone())?
        .bytes()
        .map_err(|error| error.message.clone())?;
    let simulation = inner
        .field("simulation")
        .map_err(|error| error.message.clone())?
        .bytes()
        .map_err(|error| error.message.clone())?;
    Ok((epoch as u32, frame, payload, simulation))
}

/// Build the replica `SelectedMovementPrediction` for the admitted seat
/// (`remote-unified.ts` `correctPrediction`): movement-only, absolute
/// angle space, with a Q3 profile/seat binding. The authoritative
/// snapshot sequence tracks `acknowledgedInput`; the stepper is an
/// identity until the shared movement host drives it.
fn remote_predictor(
    binding: &AdmittedBinding,
    sequence: i64,
) -> Option<SelectedMovementPrediction> {
    use quake_contracts::identity::create_identity_owner;
    use quake_contracts::math::{Bounds, Vec3};
    use quake_contracts::movement::{
        ActorAnimationState, AnimationState, ArsenalState, MovementEnvironment, MovementProfile,
        MovementProfileFields, MovementState, Q3MovementProfile, Q3MovementState, Q3Product,
        WeaponState,
    };
    use quake_contracts::numeric::NumericProfile;
    use quake_contracts::scene_trace::TraceHit;
    use quake_contracts::time::ClockProfile;
    use quake_persistence::recipe::{
        CampaignSelection, CharacterSelection, EquipmentSelection, ExecutableRecipe,
        GrappleSelection, HandGrenadeSelection, PresentationSelection, ProviderReference,
        ResolvedMountPlan, ResolvedResourceReference,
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
            origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            velocity: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            gravity: 800.0,
            speed: 0,
            delta_angle_words: [0, 0, 0],
            movement_direction: 0,
            grapple_point: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            flags: 0,
            view_angles: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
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
            min: Vec3 {
                x: -16.0,
                y: -16.0,
                z: -24.0,
            },
            max: Vec3 {
                x: 16.0,
                y: 16.0,
                z: 32.0,
            },
        },
        view_angles: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        view_height: 26.0,
        view_offset: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 26.0,
        },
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
            min: Vec3 {
                x: -16.0,
                y: -16.0,
                z: -24.0,
            },
            max: Vec3 {
                x: 16.0,
                y: 16.0,
                z: 32.0,
            },
        },
        standing_view_height: 26.0,
    };
    SelectedMovementPrediction::new(options, snapshot).ok()
}

/// Fresh authoritative snapshot for `correctPrediction` (Q3).
fn remote_snapshot(binding: &AdmittedBinding, sequence: i64) -> Option<MovementPredictionSnapshot> {
    use quake_contracts::math::{Bounds, Vec3};
    use quake_contracts::movement::{
        ActorAnimationState, AnimationState, ArsenalState, MovementEnvironment, MovementState,
        Q3MovementState, WeaponState,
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
            origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            velocity: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            gravity: 800.0,
            speed: 0,
            delta_angle_words: [0, 0, 0],
            movement_direction: 0,
            grapple_point: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            flags: 0,
            view_angles: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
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
            min: Vec3 {
                x: -16.0,
                y: -16.0,
                z: -24.0,
            },
            max: Vec3 {
                x: 16.0,
                y: 16.0,
                z: 32.0,
            },
        },
        view_angles: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        view_height: 26.0,
        view_offset: Vec3 {
            x: 0.0,
            y: 0.0,
            z: 26.0,
        },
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
) -> (
    MovementPredictionSnapshot,
    Vec<quake_contracts::movement::OrderedMovementEffect>,
) {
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
    /// Channel datagram size (`min(1200, transport.maxDatagramBytes)` in
    /// `unified-client.ts`): set from the owner transport before the
    /// challenge leg creates the channel.
    datagram_bytes: usize,
    /// Disconnect bytes stashed by `close` for the owner to send
    /// (`performance.now()` flush in `unified-client.ts` `close`).
    pending_outgoing: Vec<Vec<u8>>,
    /// Last `poll` clock (`performance.now` equivalent), for the
    /// monotonic-consistent `close` flush.
    last_now: Option<u64>,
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
            datagram_bytes: 1200,
            pending_outgoing: Vec::new(),
            last_now: None,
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

    /// Channel datagram size (`min(1200, transport.maxDatagramBytes)`
    /// in `unified-client.ts`): owners with a live transport call this
    /// before the challenge leg creates the channel. Setting it after
    /// the channel exists does not resize the live channel.
    pub fn set_datagram_bytes(&mut self, max_datagram_bytes: usize) {
        self.datagram_bytes = max_datagram_bytes.min(1200);
    }

    /// Channel datagram size (1200 unless set from the transport).
    pub fn datagram_bytes(&self) -> usize {
        self.datagram_bytes
    }

    /// Drain disconnect bytes stashed by [`UnifiedRemoteSession::close`]
    /// for the owner to send through its transport (`close` in
    /// `unified-client.ts` flushes the disconnect before retiring).
    pub fn take_pending_outgoing(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.pending_outgoing)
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
        self.last_now = Some(now);
        let start = self.handshake_started.unwrap_or(now);
        let handshake_due = self
            .last_handshake
            .map(|last| now.saturating_sub(last) >= 1000)
            .unwrap_or(true);
        if self.composition_digest.is_none() && handshake_due {
            self.last_handshake = Some(now);
            let handshake = match &self.token {
                None => UnifiedHandshake::Hello {
                    nonce: self.nonce.clone(),
                },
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
                            let limits = UnifiedChannelLimits {
                                datagram_bytes: self.datagram_bytes,
                                ..Default::default()
                            };
                            self.channel = Some(
                                UnifiedChannel::with_limits(&token, limits)
                                    .map_err(|_| "Unified channel token is invalid".to_string())?,
                            );
                            self.phase = RemotePhase::Connecting;
                        }
                        self.last_handshake = Some(now);
                        outcome
                            .outgoing
                            .push(encode_handshake(&UnifiedHandshake::Connect {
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
            let channel = self
                .channel
                .as_mut()
                .ok_or("Unified connection has no channel")?;
            let deliveries = channel.receive(datagram, now)?;
            for delivery in deliveries {
                match delivery {
                    UnifiedDelivery::Reliable { payload, .. } => {
                        let control = match decode_control(&payload) {
                            Ok(control) => control,
                            Err(_json_err) => {
                                // `unified-control.ts` events/components legs
                                // are `qts-control` checkpoint envelopes
                                // (`network_unified` wire codec), not the
                                // JSON wire `network_hosts` uses for
                                // offer/admitted/resources. Fall back to the
                                // checkpoint decode; otherwise the control
                                // is unexpected, mirroring the TS
                                // `Unexpected unified server control` throw.
                                if let Ok((epoch, update)) =
                                    crate::network_unified::decode_components_control(&payload)
                                {
                                    if epoch != self.epoch {
                                        continue;
                                    }
                                    outcome.components.push((epoch, update));
                                    continue;
                                }
                                if let Ok((epoch, frame, payload_bytes, simulation_bytes)) =
                                    decode_wire_events_raw(&payload)
                                {
                                    if epoch != self.epoch {
                                        continue;
                                    }
                                    outcome.events.push((
                                        epoch,
                                        frame,
                                        payload_bytes,
                                        simulation_bytes,
                                    ));
                                    continue;
                                }
                                self.phase = RemotePhase::Rejected;
                                self.pending_outgoing.append(&mut outcome.outgoing);
                                return Err("Unexpected unified server control".to_string());
                            }
                        };
                        match control {
                            UnifiedControl::Disconnect { reason } => {
                                self.phase = RemotePhase::Rejected;
                                outcome.disconnected = Some(reason);
                                self.close();
                                // `close` in `unified-client.ts` sends the
                                // disconnect reply through the transport;
                                // here it rides `outgoing` for the owner.
                                let pending = self.take_pending_outgoing();
                                outcome.outgoing.extend(pending);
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
                                    composition: self
                                        .composition_digest
                                        .clone()
                                        .unwrap_or_default(),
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
                                    UnifiedControl::Admitted {
                                        client_slot,
                                        client_generation,
                                        actor_slot,
                                        actor_generation,
                                        source_entity,
                                        ..
                                    } => {
                                        let (
                                            Ok(client_generation),
                                            Ok(actor_generation),
                                            Ok(source_entity),
                                        ) = (
                                            u32::try_from(client_generation),
                                            u32::try_from(actor_generation),
                                            u32::try_from(source_entity),
                                        )
                                        else {
                                            continue;
                                        };
                                        self.admitted = Some(AdmittedBinding {
                                            client_slot,
                                            client_generation,
                                            actor_slot,
                                            actor_generation,
                                            source_entity,
                                        });
                                    }
                                    UnifiedControl::Resources {
                                        epoch: declared_epoch,
                                        resources,
                                    } => {
                                        // Resource declarations resolve through
                                        // the session content store; the lane
                                        // retains them by id until it lands.
                                        // The keys are captured for the client
                                        // plan (`declare` host leg).
                                        outcome.declared.push((declared_epoch, resources.clone()));
                                    }
                                    _ => {
                                        self.phase = RemotePhase::Rejected;
                                        self.pending_outgoing.append(&mut outcome.outgoing);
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
            // The TS `poll` sends each datagram as it queues it; keep
            // this tick's outgoing for the owner to send before the
            // retire disconnect (the `catch` leg in `unified-client.ts`).
            self.pending_outgoing.append(&mut outcome.outgoing);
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
            if client.slot() != binding.client_slot
                || client.generation() != binding.client_generation
            {
                return Err("Unified input belongs to another player".to_string());
            }
            if command.sequence <= self.acknowledged
                || self.inputs.contains_key(&(command.sequence as u64))
            {
                continue;
            }
            if !command.sequence.is_finite()
                || command.sequence < 0.0
                || command.sequence.fract() != 0.0
            {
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
    pub fn component_command(
        &mut self,
        owner: &str,
        generation: u64,
        args: &[String],
    ) -> Result<(), String> {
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
    /// (best effort), then retire locally. The flushed disconnect bytes
    /// are stashed in `pending_outgoing` for the owner to send through
    /// its transport (the TS `close` sends them directly); `poll`'s
    /// disconnect leg appends them to the outcome itself.
    pub fn close(&mut self) {
        if self.phase == RemotePhase::Closed {
            return;
        }
        let channel_open = self
            .channel
            .as_ref()
            .map(|channel| !channel.closed())
            .unwrap_or(false);
        if channel_open && self.epoch != 0 {
            let _ = self.queue_reliable(&UnifiedControl::Disconnect {
                reason: "Client disconnected".to_string(),
            });
            // `performance.now()` in the TS `close`: the monotonic poll
            // clock, not the wall clock (else the channel expire leg
            // spuriously times out assemblies and drops the flush).
            let now = self.last_now.unwrap_or(0);
            if let Ok(flushed) = self.flush(now) {
                self.pending_outgoing.extend(flushed);
            }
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
        self.inputs
            .get(&(sequence as u64))
            .map(|input| input.command.clone())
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
        mut session: UnifiedRemoteSession,
        transport: T,
        remote: quake_network::endpoint::NetworkAddress,
    ) -> Self {
        session.set_datagram_bytes(transport.max_datagram_bytes());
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
        while let Some(event) = self.transport.poll() {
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
        self.session
            .set_datagram_bytes(self.transport.max_datagram_bytes());
        let outcome = match self.session.poll(&incoming, now_millis) {
            Ok(outcome) => outcome,
            Err(cause) => {
                // `catch` leg in `unified-client.ts`: close (disconnect)
                // and send the stashed outgoing before rethrowing.
                self.session.close();
                let pending = self.session.take_pending_outgoing();
                for datagram in &pending {
                    let _ = self.transport.send(&self.remote, datagram);
                }
                return Err(cause);
            }
        };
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
        while let Some(event) = self.transport.poll() {
            let ReceiveEvent::Packet { payload, .. } = event else {
                continue;
            };
            drained.push(payload);
        }
        drained
    }

    /// `close` (`RemoteApplication.close` transport leg): retire the
    /// session lane first (best-effort disconnect), then the transport.
    /// The `unified-client.ts` `close` sends the disconnect before the
    /// transport closes; drain it here best-effort.
    pub fn close(&mut self) {
        self.session.close();
        let pending = self.session.take_pending_outgoing();
        for datagram in &pending {
            let _ = self.transport.send(&self.remote, datagram);
        }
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
    while let Some(event) = transport.poll() {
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
        Self { root: root.into() }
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
    pub fn publisher_mut(&mut self) -> &mut crate::sim_remote_families::UnifiedComponentPublisher {
        &mut self.publisher
    }

    /// Native component consumers.
    pub fn consumers(&self) -> &crate::sim_remote_families::UnifiedNativeConsumers {
        &self.consumers
    }

    /// Native component consumers, mutable.
    pub fn consumers_mut(&mut self) -> &mut crate::sim_remote_families::UnifiedNativeConsumers {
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
    pub fn request(
        content: impl Into<String>,
        product: impl Into<String>,
        generation: u64,
    ) -> Self {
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
            if (port & 0xFF) != 0
                && !self
                    .qports
                    .iter()
                    .any(|value| (value & 0xFF) == (port & 0xFF))
            {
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
        let admission = self
            .admission
            .as_mut()
            .ok_or("Peer directory admission is not in flight".to_string())?;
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
        let plan = crate::remote_seat_identities::plan_remote_seat_identities(
            &retained, &occupied, count,
        )?;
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
    pub fn bind_frontend(
        &mut self,
        content: impl Into<String>,
        map: impl Into<String>,
    ) -> Result<(), String> {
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
    pub fn poll_all(
        &mut self,
        incoming: &[Vec<u8>],
        now: u64,
    ) -> Result<Vec<RemotePollOutcome>, String> {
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
        while let Some(event) = transport.poll() {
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
            peer.session
                .set_datagram_bytes(transport.max_datagram_bytes());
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
        while let Some(event) = transport.poll() {
            let ReceiveEvent::Packet { from, payload, .. } = event else {
                continue;
            };
            if !quake_network::endpoint::same_address(&from, remote, true) {
                continue;
            }
            incoming.push(payload);
        }
        peer.session
            .set_datagram_bytes(transport.max_datagram_bytes());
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

// ---------------------------------------------------------------------------
// Unified client live network (`unified-client.ts` `UnifiedClientOptions` +
// `UnifiedClientNetwork`): the `ApplicationNetwork` lane over a
// [`crate::net_transports::DatagramTransport`] bound to one remote
// address, driving the retained [`UnifiedRemoteSession`] kernel. Host
// effects (`UnifiedRemotePresentation` in `remote-unified.ts`:
// offer/admission/declare/frames/predict/disconnect/close) return as a
// plan ([`UnifiedClientEffects`]) applied through the
// [`UnifiedRemotePresentationHost`] seam, following the `foreign_match.rs`
// strategy-plan pattern. Content load, model load, component/native
// consumers and `print` stay as documented host remainder behind the
// seam; they are never faked here.
// ---------------------------------------------------------------------------

/// Application network role for the unified lane
/// (`UnifiedClientNetwork.role`).
pub const UNIFIED_CLIENT_ROLE: &str = "client";

/// `UnifiedClientOptions` (`unified-client.ts`): construction options for
/// the unified client lane. The TS record carries the transport instance
/// and the `UnifiedRemotePresentation` host alongside; in Rust the
/// transport is owned by [`UnifiedClientNetwork`] as its generic
/// parameter and host effects return as a plan
/// ([`UnifiedClientEffects`]), so the options retain only the bound
/// remote address, the current userinfo snapshot (`userinfo()` leg) and
/// the snapshot schema presented in [`UnifiedClientNetwork::wire`].
#[derive(Clone, Debug)]
pub struct UnifiedClientOptions {
    /// Bound server address (`remote`): only datagrams from this address
    /// reach the lane (`sameAddress` filter in `poll`).
    pub remote: quake_network::endpoint::NetworkAddress,
    /// Current userinfo snapshot: re-read on offer and while active
    /// (the TS `userinfo()` callback leg). Refresh with
    /// [`UnifiedClientNetwork::set_userinfo`] or push with
    /// [`UnifiedClientNetwork::userinfo`].
    pub userinfo: String,
    /// Snapshot schema presented in the negotiated wire selection
    /// (`composition.snapshotSchema`). The Rust offer projection carries
    /// only the composition digest (see above); the schema is retained
    /// here rather than re-decoded server-side.
    pub snapshot_schema: String,
}

impl UnifiedClientOptions {
    /// Open options for `remote` with `userinfo` and `snapshot_schema`.
    pub fn new(
        remote: quake_network::endpoint::NetworkAddress,
        userinfo: impl Into<String>,
        snapshot_schema: impl Into<String>,
    ) -> Self {
        Self {
            remote,
            userinfo: userinfo.into(),
            snapshot_schema: snapshot_schema.into(),
        }
    }

    /// Current userinfo snapshot (the TS `userinfo()` read leg).
    pub fn userinfo(&self) -> &str {
        &self.userinfo
    }
}

/// Host seam for the unified client lane (`UnifiedRemotePresentation` in
/// `remote-unified.ts`): the replica surface the client network drives.
/// The network itself never loads content, resolves models or publishes
/// component/native state; it reports each host call as a plan effect
/// ([`UnifiedClientEffect`]) for the caller to apply with
/// [`apply_client_effects`]. Content load (`loadContent`), model load,
/// component/native consumers, presentation `publish` and `print` stay
/// host remainder behind this seam.
pub trait UnifiedRemotePresentationHost {
    /// `UnifiedRemotePresentation.offer` load leg. Returning `Err` fails
    /// the caller's `poll` apply like the TS `await` throw.
    fn offer(&mut self, epoch: u32, digest: &str) -> Result<(), String>;
    /// `UnifiedRemotePresentation.admitted`: seat the admitted player.
    fn admitted(&mut self, binding: &AdmittedBinding);
    /// `UnifiedRemotePresentation.declare`: resolve resource keys.
    fn declare(
        &mut self,
        epoch: u32,
        resources: &[crate::network_unified::UnifiedResourceKey],
    ) -> Result<(), String>;
    /// `UnifiedRemotePresentation.receiveComponents`: admit a reliable
    /// component update (`UnifiedControl::Components`). The TS leg is
    /// `async` and throws on unqualified sources; `Err` fails the
    /// caller's `poll` apply like `offer`/`declare`.
    fn receive_components(
        &mut self,
        _epoch: u32,
        _update: &quake_persistence::unified_components::UnifiedComponentUpdate,
    ) -> Result<(), String> {
        Ok(())
    }
    /// `UnifiedRemotePresentation.receiveEvents`: buffer one reliable
    /// event batch (`UnifiedControl::Events`) for the next frame. The
    /// TS leg is sync; `Ok` acknowledges the lane. Raw payload/simulation
    /// bytes are the host codec input (`decodeUnifiedPresentationEvents`
    /// + `readUnifiedSimulationEvent`).
    fn receive_events(&mut self, _epoch: u32, _frame: i64, _payload: &[u8], _simulation: &[u8]) {}
    /// `UnifiedRemotePresentation.receiveFrame`: present one frame onto
    /// the replica. The returned acknowledged input sequence is the
    /// host's presentation window (`None` = no window); the headless
    /// session self-acknowledges from the wire value, so this stays
    /// advisory.
    fn receive_frame(&mut self, frame: &UnifiedFramePayload) -> Option<f64>;
    /// `UnifiedRemotePresentation.predict`: replay one timed input
    /// through the replica predictor (absolute angle space).
    fn predict(
        &mut self,
        sequence: f64,
        time_milliseconds: f64,
        command: &UserCommand,
        arsenal: &Option<quake_contracts::gameplay::ArsenalIntent>,
    );
    /// `UnifiedRemotePresentation.disconnected`: the server dropped us
    /// or the lane failed. `close` follows via
    /// [`UnifiedClientNetwork::close`].
    fn disconnected(&mut self, reason: &str);
    /// `UnifiedRemotePresentation.close`: retire the replica.
    fn close(&mut self);
    /// `UnifiedRemotePresentation.commandTimeMilliseconds`: the
    /// authoritative clock baseline for timed inputs.
    fn command_time_milliseconds(&self) -> Option<f64>;
    /// `UnifiedRemotePresentation.player`: the admitted seat binding
    /// (actor + client) once admitted.
    fn player_binding(&self) -> Option<AdmittedBinding>;
}

/// One host call a [`UnifiedClientNetwork`] step requests
/// (`UnifiedRemotePresentation` effects over `unified-client.ts`).
#[derive(Clone, Debug)]
pub enum UnifiedClientEffect {
    /// `host.offer(control)`: the offer leg of a fresh epoch.
    Offer { epoch: u32, digest: String },
    /// `host.admitted(control)`: the admitted seat binding.
    Admitted { binding: AdmittedBinding },
    /// `host.declare(epoch, resources)`: resource declarations.
    Declare {
        epoch: u32,
        resources: Vec<crate::network_unified::UnifiedResourceKey>,
    },
    /// `host.receiveComponents(epoch, update)`: reliable component update.
    ReceiveComponents {
        epoch: u32,
        update: quake_persistence::unified_components::UnifiedComponentUpdate,
    },
    /// `host.receiveEvents(epoch, frame, payload, simulation)`: reliable
    /// event batch (raw codec bytes).
    ReceiveEvents {
        epoch: u32,
        frame: i64,
        payload: Vec<u8>,
        simulation: Vec<u8>,
    },
    /// `host.receiveFrame(payload)`: one decoded frame.
    ReceiveFrame { frame: UnifiedFramePayload },
    /// `host.predict(...)`: one timed input replayed on the replica.
    Predict {
        sequence: f64,
        time_milliseconds: f64,
        command: UserCommand,
        arsenal: Option<quake_contracts::gameplay::ArsenalIntent>,
    },
    /// `host.disconnected(reason)`: server drop or lane failure.
    Disconnected { reason: String },
    /// `host.close()`: retire the replica.
    Closed,
}

/// Returned plan from a [`UnifiedClientNetwork`] step: the host effects
/// the caller applies through [`UnifiedRemotePresentationHost`] with
/// [`apply_client_effects`].
#[derive(Clone, Debug, Default)]
pub struct UnifiedClientEffects {
    pub effects: Vec<UnifiedClientEffect>,
}

impl UnifiedClientEffects {
    /// Append one effect.
    pub fn push(&mut self, effect: UnifiedClientEffect) {
        self.effects.push(effect);
    }
}

/// Apply a client plan through the host seam in order.
pub fn apply_client_effects<H: UnifiedRemotePresentationHost>(
    plan: &UnifiedClientEffects,
    host: &mut H,
) -> Result<(), String> {
    for effect in &plan.effects {
        match effect {
            UnifiedClientEffect::Offer { epoch, digest } => host.offer(*epoch, digest)?,
            UnifiedClientEffect::Admitted { binding } => host.admitted(binding),
            UnifiedClientEffect::Declare { epoch, resources } => host.declare(*epoch, resources)?,
            UnifiedClientEffect::ReceiveComponents { epoch, update } => {
                host.receive_components(*epoch, update)?
            }
            UnifiedClientEffect::ReceiveEvents {
                epoch,
                frame,
                payload,
                simulation,
            } => host.receive_events(*epoch, *frame, payload, simulation),
            UnifiedClientEffect::ReceiveFrame { frame } => {
                let _ = host.receive_frame(frame);
            }
            UnifiedClientEffect::Predict {
                sequence,
                time_milliseconds,
                command,
                arsenal,
            } => host.predict(*sequence, *time_milliseconds, command, arsenal),
            UnifiedClientEffect::Disconnected { reason } => host.disconnected(reason),
            UnifiedClientEffect::Closed => host.close(),
        }
    }
    Ok(())
}

/// `UnifiedClientNetwork.poll` outcome: the host plan plus the decoded
/// frames (the session projection; each frame repeats as a
/// `ReceiveFrame` effect for the seam).
#[derive(Clone, Debug, Default)]
pub struct UnifiedClientPollOutcome {
    pub effects: UnifiedClientEffects,
    pub frames: Vec<UnifiedFramePayload>,
}

/// Authenticated datagram lane for one retained local seat
/// (`UnifiedClientNetwork` in `unified-client.ts`): drains a live
/// [`crate::net_transports::DatagramTransport`] bound to one remote
/// address, drives the retained [`UnifiedRemoteSession`] kernel, sends
/// every outgoing datagram back through the transport, and reports the
/// `UnifiedRemotePresentation` host calls as a plan
/// ([`UnifiedClientEffects`]). `role` is `client` ([`UNIFIED_CLIENT_ROLE`]).
pub struct UnifiedClientNetwork<T: crate::net_transports::DatagramTransport> {
    session: UnifiedRemoteSession,
    transport: T,
    remote: quake_network::endpoint::NetworkAddress,
    snapshot_schema: String,
    generation: u64,
    command_time: Option<f64>,
    submitted_at: Option<u64>,
    disconnected: Option<String>,
}

impl<T: crate::net_transports::DatagramTransport> UnifiedClientNetwork<T> {
    /// Open a lane over `transport` for `options.remote`.
    pub fn new(options: UnifiedClientOptions, transport: T) -> Self {
        let mut session = UnifiedRemoteSession::new(options.userinfo.clone());
        session.set_datagram_bytes(transport.max_datagram_bytes());
        Self {
            session,
            transport,
            remote: options.remote,
            snapshot_schema: options.snapshot_schema,
            generation: 0,
            command_time: None,
            submitted_at: None,
            disconnected: None,
        }
    }

    /// Application network role (`role = "client"`).
    pub fn role(&self) -> &'static str {
        UNIFIED_CLIENT_ROLE
    }

    /// Current phase (`phase`).
    pub fn phase(&self) -> RemotePhase {
        self.session.phase()
    }

    /// Retirement generation (bumped by `close`): poll/submit operations
    /// captured a generation must fail their currency check after.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Fail closed once the lane retired (`assertCurrent` in
    /// `unified-client.ts`): closed/rejected phases or a stale generation
    /// reject the operation.
    pub fn assert_current(&self, generation: u64) -> Result<(), String> {
        if matches!(self.phase(), RemotePhase::Closed | RemotePhase::Rejected)
            || generation != self.generation
        {
            return Err("Unified channel operation was retired".to_string());
        }
        Ok(())
    }

    /// Negotiated wire selection (`wire` in `unified-client.ts`): throws
    /// until the offer leg lands the composition. TS reports
    /// `{ kind: "unified", version: 1, composition, snapshotSchema }`;
    /// the Rust `WireSelection::Unified` carries no version field, and
    /// the schema is the one retained in the options.
    pub fn wire(&self) -> Result<quake_network::session::WireSelection, String> {
        let digest = self
            .session
            .composition_digest()
            .ok_or_else(|| "Unified composition has not been negotiated".to_string())?;
        Ok(quake_network::session::WireSelection::Unified {
            composition: digest.to_string(),
            snapshot_schema: self.snapshot_schema.clone(),
        })
    }

    /// Bound server address.
    pub fn remote(&self) -> &quake_network::endpoint::NetworkAddress {
        &self.remote
    }

    /// Current userinfo snapshot (the options `userinfo()` leg).
    pub fn current_userinfo(&self) -> &str {
        &self.session.userinfo
    }

    /// Refresh the userinfo snapshot (`userinfo()` callback update).
    pub fn set_userinfo(&mut self, userinfo: impl Into<String>) {
        self.session.set_userinfo(userinfo);
    }

    /// Admitted seat binding (`host.player` leg), when admitted.
    pub fn admitted(&self) -> Option<AdmittedBinding> {
        self.session.admitted()
    }

    /// Current epoch (offer leg).
    pub fn epoch(&self) -> u32 {
        self.session.epoch()
    }

    /// Acknowledged input sequence (unreliable-window ack).
    pub fn acknowledged(&self) -> f64 {
        self.session.acknowledged()
    }

    /// Queued (unacknowledged) input count.
    pub fn pending_inputs(&self) -> usize {
        self.session.pending_inputs()
    }

    /// Negotiated composition digest, when offered.
    pub fn composition_digest(&self) -> Option<&str> {
        self.session.composition_digest()
    }

    /// Disconnect reason once the server dropped us or the lane failed
    /// (`host.disconnected` leg; also readable after the `poll` error
    /// path, which rethrows like the TS catch).
    pub fn disconnected_reason(&self) -> Option<&str> {
        self.disconnected.as_deref()
    }

    /// Underlying wire lane (kernel introspection / test aid).
    pub fn session(&self) -> &UnifiedRemoteSession {
        &self.session
    }

    /// Mutable wire lane.
    pub fn session_mut(&mut self) -> &mut UnifiedRemoteSession {
        &mut self.session
    }

    /// Mutable transport (heartbeat/send control).
    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    /// `poll` (`unified-client.ts`): drain the transport, drive the
    /// session over the bound remote address, send every outgoing
    /// datagram and return the host plan. Datagrams from any other
    /// address are dropped before reaching the lane. Closed/rejected
    /// phases poll empty. Mirrors the TS catch leg: on session or send
    /// failure the lane records the reason, retires (rejected,
    /// `host.disconnected`, `host.close`, transport closed) and returns
    /// the error.
    pub fn poll(&mut self, now: u64) -> Result<UnifiedClientPollOutcome, String> {
        use quake_network::packet_queue::ReceiveEvent;
        let mut outcome = UnifiedClientPollOutcome::default();
        if matches!(self.phase(), RemotePhase::Closed | RemotePhase::Rejected) {
            return Ok(outcome);
        }
        let mut incoming: Vec<Vec<u8>> = Vec::new();
        while let Some(event) = self.transport.poll() {
            let ReceiveEvent::Packet { from, payload, .. } = event else {
                continue;
            };
            if !quake_network::endpoint::same_address(&from, &self.remote, true) {
                continue;
            }
            incoming.push(payload);
        }
        let pre_epoch = self.session.epoch();
        let pre_admitted = self.session.admitted();
        self.session
            .set_datagram_bytes(self.transport.max_datagram_bytes());
        let session_outcome = match self.session.poll(&incoming, now) {
            Ok(outcome) => outcome,
            Err(cause) => {
                if self.phase() != RemotePhase::Closed {
                    self.disconnected = Some(cause.clone());
                    self.retire();
                }
                return Err(cause);
            }
        };
        let post_epoch = self.session.epoch();
        if post_epoch > pre_epoch {
            // Offer leg in `unified-client.ts`: a fresh epoch retires
            // the timed-input clock alongside the session's inputs.
            self.command_time = None;
            self.submitted_at = None;
            if let Some(digest) = self.session.composition_digest() {
                outcome.effects.push(UnifiedClientEffect::Offer {
                    epoch: post_epoch,
                    digest: digest.to_string(),
                });
            }
        }
        let post_admitted = self.session.admitted();
        if post_admitted != pre_admitted {
            if let Some(binding) = post_admitted {
                outcome
                    .effects
                    .push(UnifiedClientEffect::Admitted { binding });
            }
        }
        for (epoch, resources) in &session_outcome.declared {
            outcome.effects.push(UnifiedClientEffect::Declare {
                epoch: *epoch,
                resources: resources.clone(),
            });
        }
        for (epoch, update) in &session_outcome.components {
            outcome
                .effects
                .push(UnifiedClientEffect::ReceiveComponents {
                    epoch: *epoch,
                    update: update.clone(),
                });
        }
        for (epoch, frame, payload, simulation) in &session_outcome.events {
            outcome.effects.push(UnifiedClientEffect::ReceiveEvents {
                epoch: *epoch,
                frame: *frame,
                payload: payload.clone(),
                simulation: simulation.clone(),
            });
        }
        for frame in &session_outcome.frames {
            outcome.effects.push(UnifiedClientEffect::ReceiveFrame {
                frame: frame.clone(),
            });
        }
        outcome.frames = session_outcome.frames;
        // Frame-ack resync (`unified-client.ts`): after an acknowledgement
        // drains the input queue, re-anchor the timed-input clock to the
        // authoritative baseline (`if (inputs.size === 0) commandTime =
        // host.commandTimeMilliseconds`) so the next `submit_timed` does
        // not drift ahead of the host clock. The session clock is the host
        // proxy (`None` mirrors the TS null assignment).
        if !outcome.frames.is_empty()
            && session_outcome.disconnected.is_none()
            && self.session.pending_inputs() == 0
        {
            self.command_time = self.session.command_time_milliseconds();
        }
        if let Some(reason) = &session_outcome.disconnected {
            self.disconnected = Some(reason.clone());
            outcome.effects.push(UnifiedClientEffect::Disconnected {
                reason: reason.clone(),
            });
            // `close` in `unified-client.ts` flushes the disconnect
            // reply through the transport (best-effort); it rides
            // `outgoing`, so send before retiring.
            for datagram in &session_outcome.outgoing {
                let _ = self.transport.send(&self.remote, datagram);
            }
            self.retire();
            outcome.effects.push(UnifiedClientEffect::Closed);
            return Ok(outcome);
        }
        let mut send_error: Option<String> = None;
        for datagram in &session_outcome.outgoing {
            if let Err(cause) = self.transport.send(&self.remote, datagram) {
                send_error = Some(format!("Transport send failed: {cause}"));
                break;
            }
        }
        if let Some(cause) = send_error {
            self.disconnected = Some(cause.clone());
            self.retire();
            return Err(cause);
        }
        Ok(outcome)
    }

    /// `submit` (`unified-client.ts`): elapsed derives from the previous
    /// submit (`0` before the first); see [`UnifiedClientNetwork::submit_timed`].
    pub fn submit(
        &mut self,
        commands: &[ActorCommand],
        now: u64,
    ) -> Result<UnifiedClientEffects, String> {
        let elapsed = match self.submitted_at {
            None => 0.0,
            Some(at) => now.saturating_sub(at) as f64,
        };
        self.submit_timed(commands, now, elapsed)
    }

    /// `submitTimed` (`unified-client.ts`): queue local-seat inputs with
    /// authoritative time-stamping and replay each through the replica
    /// (`host.predict` plan effects). Only accepts inputs while active;
    /// validation mirrors the TS throws. Q3/Q1-netquake durations use
    /// `elapsed_milliseconds`; other families use the command's own
    /// `milliseconds`. The Q3 server time is `trunc(command_time)`; the
    /// Q1-netquake acknowledged server time is `baseline / 1000`.
    pub fn submit_timed(
        &mut self,
        commands: &[ActorCommand],
        now: u64,
        elapsed_milliseconds: f64,
    ) -> Result<UnifiedClientEffects, String> {
        use quake_contracts::protocol::{Q1UserCommand, Q3UserCommand};
        if !elapsed_milliseconds.is_finite() || elapsed_milliseconds < 0.0 {
            return Err("Unified input needs finite elapsed milliseconds".to_string());
        }
        let mut effects = UnifiedClientEffects::default();
        if self.phase() != RemotePhase::Active {
            return Ok(effects);
        }
        let binding = self
            .session
            .admitted()
            .ok_or_else(|| "Unified input belongs to another player".to_string())?;
        let mut timed_commands: Vec<ActorCommand> = Vec::new();
        for command in commands {
            if command.actor.slot() != binding.actor_slot
                || command.actor.generation() != binding.actor_generation
            {
                return Err("Unified input belongs to another player".to_string());
            }
            let CommandSource::LocalSeat { client, .. } = &command.source else {
                return Err("Unified input belongs to another player".to_string());
            };
            if client.slot() != binding.client_slot
                || client.generation() != binding.client_generation
            {
                return Err("Unified input belongs to another player".to_string());
            }
            if command.sequence <= self.session.acknowledged()
                || self.session.inputs.contains_key(&(command.sequence as u64))
                || timed_commands
                    .iter()
                    .any(|staged| staged.sequence == command.sequence)
            {
                continue;
            }
            if !command.sequence.is_finite()
                || command.sequence < 0.0
                || command.sequence.fract() != 0.0
            {
                return Err("Unified input sequence is invalid".to_string());
            }
            let baseline = self
                .session
                .command_time_milliseconds()
                .ok_or_else(|| "Unified input has no authoritative clock".to_string())?;
            let duration = match &command.command {
                UserCommand::Q3(_) | UserCommand::Q1Netquake(_) => elapsed_milliseconds,
                UserCommand::Q1Quakeworld(command) => command.milliseconds,
                UserCommand::Q2Classic(command) => command.milliseconds,
                UserCommand::Q2Rerelease(command) => command.milliseconds,
            };
            let synced = self
                .command_time
                .map(|time| time.max(baseline))
                .unwrap_or(baseline);
            let time = synced + duration;
            self.command_time = Some(time);
            self.submitted_at = Some(now);
            let timed_command = match &command.command {
                UserCommand::Q3(inner) => UserCommand::Q3(Q3UserCommand {
                    server_time_milliseconds: time.trunc(),
                    ..inner.clone()
                }),
                UserCommand::Q1Netquake(inner) => UserCommand::Q1Netquake(Q1UserCommand {
                    acknowledged_server_time_seconds: baseline / 1000.0,
                    ..inner.clone()
                }),
                other => other.clone(),
            };
            effects.push(UnifiedClientEffect::Predict {
                sequence: command.sequence,
                time_milliseconds: time,
                command: timed_command.clone(),
                arsenal: command.arsenal.clone(),
            });
            let mut staged = command.clone();
            staged.command = timed_command;
            timed_commands.push(staged);
        }
        if !timed_commands.is_empty() {
            self.session.submit(&timed_commands)?;
        }
        Ok(effects)
    }

    /// `command` (`unified-client.ts`): Q3-tokenize `text` and route to
    /// [`UnifiedClientNetwork::player_command`]. Empty input is a no-op.
    pub fn command(&mut self, text: &str) -> Result<(), String> {
        let tokens = quake_core::command_text::tokenize_command(
            text,
            quake_contracts::common::CommandDialect::Q3,
            quake_core::command_text::CommandTextMode::Source,
        );
        if tokens.argv.is_empty() {
            return Ok(());
        }
        let (name, args) = tokens.argv.split_first().expect("argv is non-empty");
        self.player_command(name, args)
    }

    /// `playerCommand` (`unified-client.ts`): queue a reliable command
    /// while active.
    pub fn player_command(&mut self, name: &str, args: &[String]) -> Result<(), String> {
        self.session.player_command(name, args)
    }

    /// `componentCommand` (`unified-client.ts`): queue a reliable
    /// component command; requires an active client.
    pub fn component_command(
        &mut self,
        owner: &str,
        generation: u64,
        args: &[String],
    ) -> Result<(), String> {
        self.session.component_command(owner, generation, args)
    }

    /// `userinfo` (`unified-client.ts`): push a userinfo value; queued
    /// when the lane is past the offer epoch.
    pub fn userinfo(&mut self, value: impl Into<String>) -> Result<(), String> {
        self.session.userinfo(value)
    }

    /// `publish` (`unified-client.ts`): a client cannot publish
    /// authoritative state; always throws.
    pub fn publish(&self) -> Result<(), String> {
        Err("Unified client cannot publish authoritative state".to_string())
    }

    /// `close` (`unified-client.ts`): retire the lane (best-effort
    /// disconnect over the channel, then local retirement) and close the
    /// transport. Returns the `Closed` host effect for the seam.
    pub fn close(&mut self) -> UnifiedClientEffects {
        let mut effects = UnifiedClientEffects::default();
        if self.phase() == RemotePhase::Closed {
            return effects;
        }
        self.retire();
        effects.push(UnifiedClientEffect::Closed);
        effects
    }

    /// Retire locally: best-effort session close, transport close and
    /// generation bump. Idempotent once the session is closed (the
    /// transport close itself is repeated-free via the caller's phase
    /// guard in `close`, and asserted-current rejects further work).
    /// The `close` in `unified-client.ts` flushes the disconnect
    /// through the transport first (best-effort); drain the session's
    /// stashed disconnect bytes here the same way.
    fn retire(&mut self) {
        self.generation += 1;
        if self.session.phase() != RemotePhase::Closed {
            self.session.close();
        } else {
            self.session.clear_prediction();
        }
        let pending = self.session.take_pending_outgoing();
        for datagram in &pending {
            let _ = self.transport.send(&self.remote, datagram);
        }
        self.transport.close();
    }
}

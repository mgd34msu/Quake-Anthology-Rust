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

/// One retained local seat's authenticated lane over a `UnifiedChannel`:
/// handshake cookies, offer/admission, input batches, frames and
/// disconnect. Content loading, prediction replay and component
/// consumers belong to the replica (`UnifiedRemotePresentation` in TS)
/// and its prediction seam, which this session drives via the
/// `admitted` binding and frame acknowledgements.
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

    /// `submit` (`unified-client.ts`): queue local-seat inputs for the
    /// authoritative server. The replica-side movement prediction that
    /// TS applies on submit (`SelectedMovementPrediction`) has no
    /// session seam in Rust yet; inputs queue unreplayed.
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
}

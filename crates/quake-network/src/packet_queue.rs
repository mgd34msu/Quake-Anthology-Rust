// SPDX-License-Identifier: GPL-2.0-or-later
//! Receive-side packet dispatch queue.
//! Port of `PacketQueue` from `src/network/common/transport.ts`
//! (the Bun socket pump itself is not ported; limits reuse `transport.rs`).

use std::collections::VecDeque;

use crate::endpoint::NetworkAddress;
use crate::transport::DatagramLimits;

/// Drop reason (`ReceiveEvent` `"dropped"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropReason {
    Oversize,
    Overflow,
}

/// Receive-side dispatch event (`transport.ts` `ReceiveEvent`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReceiveEvent {
    Packet {
        from: NetworkAddress,
        payload: Vec<u8>,
        received_at: u64,
    },
    Error {
        message: String,
    },
    Dropped {
        reason: DropReason,
        from: NetworkAddress,
    },
}

impl ReceiveEvent {
    pub fn is_packet(&self) -> bool {
        matches!(self, Self::Packet { .. })
    }

    pub fn is_dropped(&self) -> bool {
        matches!(self, Self::Dropped { .. })
    }
}

/// `PacketQueue` construction errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PacketQueueError {
    /// Limits violate the TS constructor guard (`maxBytes >= 1`, `queuePackets >= 1`).
    InvalidLimits,
    /// `subscribe` after `close`.
    Closed,
}

impl std::fmt::Display for PacketQueueError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidLimits => write!(f, "Invalid datagram limits"),
            Self::Closed => write!(f, "Packet queue is closed"),
        }
    }
}

impl std::error::Error for PacketQueueError {}

/// Bounded receive queue; at capacity the oldest event is discarded.
pub struct PacketQueue {
    limits: DatagramLimits,
    events: VecDeque<ReceiveEvent>,
    dropped: u64,
    ended: bool,
    listeners: Vec<Box<dyn FnMut()>>,
    next_listener: usize,
    now_ms: u64,
}

impl PacketQueue {
    pub fn new(limits: DatagramLimits, now_ms: u64) -> Result<Self, PacketQueueError> {
        if limits.max_bytes == 0 || limits.queue_packets == 0 {
            return Err(PacketQueueError::InvalidLimits);
        }
        Ok(Self {
            limits,
            events: VecDeque::new(),
            dropped: 0,
            ended: false,
            listeners: Vec::new(),
            next_listener: 0,
            now_ms,
        })
    }

    pub fn limits(&self) -> DatagramLimits {
        self.limits.clone()
    }

    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn closed(&self) -> bool {
        self.ended
    }

    /// Sets the stamp used for accepted packets.
    pub fn set_now(&mut self, now_ms: u64) {
        self.now_ms = now_ms;
    }

    /// Accepts one inbound datagram; oversize/truncated payloads dispatch a
    /// `dropped` event instead of a packet.
    pub fn accept(&mut self, from: NetworkAddress, payload: &[u8], truncated: bool) {
        if self.ended {
            return;
        }
        if truncated || payload.len() > self.limits.max_bytes {
            self.dropped += 1;
            self.push(ReceiveEvent::Dropped {
                reason: DropReason::Oversize,
                from,
            });
            return;
        }
        self.push(ReceiveEvent::Packet {
            from,
            payload: payload.to_vec(),
            received_at: self.now_ms,
        });
    }

    /// Enqueues an event; at capacity the oldest event is discarded.
    pub fn push(&mut self, event: ReceiveEvent) {
        if self.ended {
            return;
        }
        if self.events.len() == self.limits.queue_packets {
            self.dropped += 1;
        }
        self.events.push_back(event);
        if self.events.len() > self.limits.queue_packets {
            self.events.pop_front();
        }
        for listener in &mut self.listeners {
            listener();
        }
    }

    /// Returns the oldest event, or `None` when the queue is empty.
    pub fn poll(&mut self) -> Option<ReceiveEvent> {
        self.events.pop_front()
    }

    /// Subscribes a readable listener; returns its handle.
    pub fn subscribe(&mut self, listener: Box<dyn FnMut()>) -> Result<usize, PacketQueueError> {
        if self.ended {
            return Err(PacketQueueError::Closed);
        }
        let handle = self.next_listener;
        self.next_listener += 1;
        self.listeners.push(listener);
        Ok(handle)
    }

    /// Closes the queue, drops buffered events, and fires remaining listeners.
    pub fn close(&mut self) {
        if self.ended {
            return;
        }
        self.ended = true;
        self.events.clear();
        let mut listeners = std::mem::take(&mut self.listeners);
        for listener in &mut listeners {
            listener();
        }
    }
}

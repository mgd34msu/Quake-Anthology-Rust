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

#[cfg(test)]
mod tests {
    use super::*;

    fn sender() -> NetworkAddress {
        NetworkAddress::Ipv4 {
            host: [10, 0, 0, 1],
            port: 27910,
        }
    }

    fn small_limits() -> DatagramLimits {
        DatagramLimits {
            max_bytes: 8,
            queue_packets: 2,
        }
    }

    #[test]
    fn rejects_invalid_limits() {
        assert_eq!(
            PacketQueue::new(
                DatagramLimits {
                    max_bytes: 0,
                    queue_packets: 1
                },
                0
            )
            .err(),
            Some(PacketQueueError::InvalidLimits)
        );
        assert_eq!(
            PacketQueue::new(
                DatagramLimits {
                    max_bytes: 1,
                    queue_packets: 0
                },
                0
            )
            .err(),
            Some(PacketQueueError::InvalidLimits)
        );
    }

    #[test]
    fn accepts_and_polls_packets_in_order() {
        let mut queue = PacketQueue::new(small_limits(), 100).unwrap();
        queue.accept(sender(), &[1, 2, 3], false);
        queue.set_now(200);
        queue.accept(sender(), &[4, 5], false);
        assert_eq!(queue.len(), 2);
        let first = queue.poll().unwrap();
        assert_eq!(
            first,
            ReceiveEvent::Packet {
                from: sender(),
                payload: vec![1, 2, 3],
                received_at: 100,
            }
        );
        assert!(first.is_packet());
        assert!(queue.poll().unwrap().is_packet());
        assert_eq!(queue.poll(), None);
    }

    #[test]
    fn oversize_payload_dispatches_dropped() {
        let mut queue = PacketQueue::new(small_limits(), 0).unwrap();
        queue.accept(sender(), &[0u8; 9], false);
        assert_eq!(queue.dropped(), 1);
        let event = queue.poll().unwrap();
        assert_eq!(
            event,
            ReceiveEvent::Dropped {
                reason: DropReason::Oversize,
                from: sender(),
            }
        );
        assert!(event.is_dropped());
    }

    #[test]
    fn truncated_payload_dispatches_dropped() {
        let mut queue = PacketQueue::new(small_limits(), 0).unwrap();
        queue.accept(sender(), &[1], true);
        assert_eq!(queue.dropped(), 1);
        assert!(queue.poll().unwrap().is_dropped());
    }

    #[test]
    fn full_queue_discards_oldest_and_counts() {
        let mut queue = PacketQueue::new(small_limits(), 0).unwrap();
        queue.accept(sender(), &[1], false);
        queue.accept(sender(), &[2], false);
        assert_eq!(queue.dropped(), 0);
        queue.accept(sender(), &[3], false);
        assert_eq!(queue.dropped(), 1);
        match queue.poll().unwrap() {
            ReceiveEvent::Packet { payload, .. } => assert_eq!(payload, vec![2]),
            other => panic!("unexpected {other:?}"),
        }
        match queue.poll().unwrap() {
            ReceiveEvent::Packet { payload, .. } => assert_eq!(payload, vec![3]),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn listeners_fire_on_push() {
        use std::cell::Cell;
        use std::rc::Rc;
        let mut queue = PacketQueue::new(small_limits(), 0).unwrap();
        let count = Rc::new(Cell::new(0u32));
        let seen = Rc::clone(&count);
        queue
            .subscribe(Box::new(move || seen.set(seen.get() + 1)))
            .unwrap();
        queue.accept(sender(), &[1], false);
        queue.accept(sender(), &[2], false);
        assert_eq!(count.get(), 2);
    }

    #[test]
    fn close_drops_buffer_and_fires_listeners() {
        use std::cell::Cell;
        use std::rc::Rc;
        let mut queue = PacketQueue::new(small_limits(), 0).unwrap();
        queue.accept(sender(), &[1], false);
        let count = Rc::new(Cell::new(0u32));
        let seen = Rc::clone(&count);
        queue
            .subscribe(Box::new(move || seen.set(seen.get() + 1)))
            .unwrap();
        queue.close();
        assert!(queue.closed());
        assert!(queue.is_empty());
        assert_eq!(count.get(), 1);
        // Late subscribe fails; late accepts are ignored.
        assert_eq!(
            queue.subscribe(Box::new(|| {})),
            Err(PacketQueueError::Closed)
        );
        queue.accept(sender(), &[9], false);
        assert!(queue.poll().is_none());
        queue.close();
        assert_eq!(count.get(), 1);
    }
}

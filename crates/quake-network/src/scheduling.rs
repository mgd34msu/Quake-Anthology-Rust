// SPDX-License-Identifier: GPL-2.0-or-later
//! QuakeWorld clear-time pacing.
//! Port of `PacketRate` from `src/network/common/scheduling.ts`.

/// `PacketRate` construction errors.
#[derive(Debug, Clone, PartialEq)]
pub enum SchedulingError {
    /// `bytesPerSecond` was not finite and positive.
    InvalidRate,
}

impl std::fmt::Display for SchedulingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidRate => write!(f, "Network rate must be positive"),
        }
    }
}

impl std::error::Error for SchedulingError {}

/// Token-bucket style send pacing; `backup_bytes` is the burst credit
/// (default 200 in TS).
pub struct PacketRate {
    bytes_per_second: f64,
    backup_bytes: f64,
    clear_time_ms: f64,
}

impl PacketRate {
    pub fn new(bytes_per_second: f64, backup_bytes: f64) -> Result<Self, SchedulingError> {
        if !bytes_per_second.is_finite() || bytes_per_second <= 0.0 {
            return Err(SchedulingError::InvalidRate);
        }
        Ok(Self {
            bytes_per_second,
            backup_bytes,
            clear_time_ms: 0.0,
        })
    }

    /// `canSend`.
    pub fn can_send(&self, now_ms: f64, paused: bool) -> bool {
        paused || self.clear_time_ms < now_ms + (self.backup_bytes * 1000.0) / self.bytes_per_second
    }

    /// `sent`.
    pub fn sent(&mut self, bytes: f64, now_ms: f64, paused: bool) {
        if paused {
            self.clear_time_ms = now_ms;
        } else {
            self.clear_time_ms =
                self.clear_time_ms.max(now_ms) + (bytes * 1000.0) / self.bytes_per_second;
        }
    }

    /// `nextSendMilliseconds`.
    pub fn next_send_ms(&self) -> f64 {
        self.clear_time_ms
    }

    /// `reset`.
    pub fn reset(&mut self) {
        self.clear_time_ms = 0.0;
    }
}

impl Default for PacketRate {
    fn default() -> Self {
        Self {
            bytes_per_second: 1.0,
            backup_bytes: 200.0,
            clear_time_ms: 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pacing_matches_source_arithmetic() {
        let mut rate = PacketRate::new(1000.0, 200.0).unwrap();
        // Idle pacing always permits.
        assert!(rate.can_send(0.0, false));
        // Sending 1000 bytes at 1000/s advances the clear time by 1000ms.
        rate.sent(1000.0, 0.0, false);
        assert_eq!(rate.next_send_ms(), 1000.0);
        // At t=500 the 200-byte backup (200ms) covers only until 700ms.
        assert!(!rate.can_send(500.0, false));
        // At t=900 backup covers until 1100ms; clear time 1000 < 1100.
        assert!(rate.can_send(900.0, false));
        // Paused connections always send and on send reset the clear time.
        assert!(rate.can_send(0.0, true));
        rate.sent(1000.0, 50.0, true);
        assert_eq!(rate.next_send_ms(), 50.0);
        rate.reset();
        assert_eq!(rate.next_send_ms(), 0.0);
    }

    #[test]
    fn rejects_nonpositive_rate() {
        assert_eq!(
            PacketRate::new(0.0, 200.0).err(),
            Some(SchedulingError::InvalidRate)
        );
        assert_eq!(
            PacketRate::new(-5.0, 200.0).err(),
            Some(SchedulingError::InvalidRate)
        );
        assert_eq!(
            PacketRate::new(f64::INFINITY, 200.0).err(),
            Some(SchedulingError::InvalidRate)
        );
        assert_eq!(
            PacketRate::new(f64::NAN, 200.0).err(),
            Some(SchedulingError::InvalidRate)
        );
    }

    #[test]
    fn send_after_idle_accrues_from_now() {
        let mut rate = PacketRate::new(100.0, 200.0).unwrap();
        rate.sent(100.0, 5000.0, false);
        // max(0, 5000) + 100*1000/100 = 6000.
        assert_eq!(rate.next_send_ms(), 6000.0);
    }
}

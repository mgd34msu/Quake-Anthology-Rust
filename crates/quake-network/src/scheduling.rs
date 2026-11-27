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

    /// Update the pacing rate in bytes per second.
    pub fn set_rate(&mut self, bytes_per_second: f64) -> Result<(), SchedulingError> {
        if !bytes_per_second.is_finite() || bytes_per_second <= 0.0 {
            return Err(SchedulingError::InvalidRate);
        }
        self.bytes_per_second = bytes_per_second;
        Ok(())
    }

    /// `bytes_per_second` accessor.
    pub fn bytes_per_second(&self) -> f64 {
        self.bytes_per_second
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

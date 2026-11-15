// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client clock.
//! Port of `src/network/q3/clock.ts` (`Q3ClientClock`):
//! `CL_SetCGameTime` and `CL_AdjustTimeDelta` from cl_cgame.c.
//! All arithmetic wraps through signed 32-bit words.

/// `Q3ClockOptions` (`paused` leg).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3ClockOptions {
    pub paused: bool,
    pub time_nudge: i32,
    pub timescale: i32,
    pub demo: bool,
    pub freeze_demo: bool,
    pub timedemo: bool,
}

fn source_clock(value: i64) -> Result<i32, String> {
    if value < -0x8000_0000 || value > 0x7fff_ffff {
        return Err("Q3 source clock arithmetic exceeds signed int32".to_string());
    }
    Ok(value as i32)
}

fn wrap(value: i64) -> i32 {
    (value as i32)
}

/// `Q3ClientClock`.
#[derive(Clone, Debug, Default)]
pub struct Q3ClientClock {
    pub time: i32,
    pub delta: i32,
    old_time: i32,
    old_frame_server_time: i32,
    pending: bool,
    extrapolated: bool,
    has_snapshot: bool,
    active: bool,
    demo_base_time: i32,
    demo_frames: i32,
    demo_start: i32,
    snapshot_server_time: i32,
    snapshot_flags: i32,
}

impl Q3ClientClock {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn publish(&mut self, server_time: i32, flags: i32) {
        self.snapshot_server_time = server_time;
        self.snapshot_flags = flags;
        self.has_snapshot = true;
        self.pending = true;
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// `advance`: real-time clock; `Ok(None)` until the first
    /// active snapshot.
    pub fn advance(
        &mut self,
        real_time: i32,
        options: &Q3ClockOptions,
    ) -> Result<Option<i32>, String> {
        if !self.active {
            if !self.pending || !self.has_snapshot || (self.snapshot_flags & 2) != 0 {
                return Ok(None);
            }
            self.pending = false;
            self.active = true;
            self.delta = self.snapshot_server_time - real_time;
            self.old_time = self.snapshot_server_time;
            self.demo_base_time = self.snapshot_server_time;
        }
        if !self.has_snapshot {
            return Err("CL_SetCGameTime: !cl.snap.valid".to_string());
        }
        if options.paused {
            return Ok(Some(self.time));
        }
        if self.snapshot_server_time < self.old_frame_server_time {
            return Err("cl.snap.serverTime < cl.oldFrameServerTime".to_string());
        }
        self.old_frame_server_time = self.snapshot_server_time;
        if !options.demo || !options.freeze_demo {
            let nudge = options.time_nudge.clamp(-30, 30);
            self.time = wrap(wrap(real_time as i64 + self.delta as i64) as i64 - nudge as i64);
            if self.time < self.old_time {
                self.time = self.old_time;
            }
            self.old_time = self.time;
            if wrap(real_time as i64 + self.delta as i64)
                >= wrap(self.snapshot_server_time as i64 - 5)
            {
                self.extrapolated = true;
            }
        }
        if self.pending {
            self.pending = false;
            if !options.demo {
                let next = self.snapshot_server_time - real_time;
                let distance = (next - self.delta).abs();
                if distance > 500 {
                    self.delta = next;
                    self.old_time = self.snapshot_server_time;
                    self.time = self.snapshot_server_time;
                } else if distance > 100 {
                    self.delta = wrap((self.delta as i64 + next as i64) / 2);
                } else if options.timescale == 0 || options.timescale == 1 {
                    if self.extrapolated {
                        self.extrapolated = false;
                        self.delta = wrap(self.delta as i64 - 2);
                    } else {
                        self.delta = wrap(self.delta as i64 + 1);
                    }
                }
            }
        }
        if options.demo && options.timedemo {
            if self.demo_start == 0 {
                self.demo_start = real_time;
            }
            self.demo_frames = wrap(self.demo_frames as i64 + 1);
            self.time = wrap(self.demo_base_time as i64 + self.demo_frames as i64 * 50);
        }
        Ok(Some(self.time))
    }

    /// Demo message readiness.
    pub fn needs_demo_message(&self) -> bool {
        self.has_snapshot && self.time >= self.snapshot_server_time
    }

    /// Demo timing.
    pub fn demo_timing(&self, milliseconds: i32) -> Option<(i32, i32)> {
        let elapsed = milliseconds - self.demo_start;
        if elapsed > 0 {
            Some((self.demo_frames, elapsed))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> Q3ClockOptions {
        Q3ClockOptions {
            paused: false,
            time_nudge: 0,
            timescale: 1,
            demo: false,
            freeze_demo: false,
            timedemo: false,
        }
    }

    #[test]
    fn client_clock() {
        let mut clock = Q3ClientClock::new();
        let opts = options();
        assert_eq!(clock.advance(0, &opts).unwrap(), None);
        clock.publish(1000, 0);
        assert_eq!(clock.advance(100, &opts).unwrap(), Some(1000));
        assert!(clock.needs_demo_message());
        clock.clear();
        assert_eq!(clock.advance(0, &opts).unwrap(), None);
    }
}

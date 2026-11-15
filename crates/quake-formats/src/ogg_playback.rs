// SPDX-License-Identifier: GPL-2.0-or-later
//! OGV playback descriptor.
//! Pure core of `src/media/ogv-playback.ts`: frame-count timing with
//! loop/hold states over an `OggMovie`. Theora and Vorbis decode itself
//! stays host-side.

use crate::ogg::OggMovie;

/// Playback status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OgvStatus {
    Playing,
    Looped,
    Held,
    Ended,
}

/// Playback tick.
#[derive(Clone, Debug)]
pub struct OgvTick {
    pub status: OgvStatus,
    pub frame_index: i64,
    pub changed: bool,
}

/// OGV playback descriptor.
pub struct OgvPlayback {
    movie: OggMovie,
    epoch: f64,
    pass: i64,
    next_index: i64,
    state: OgvStatus,
    closed: bool,
    frame_milliseconds: f64,
    width: u32,
    height: u32,
}

impl OgvPlayback {
    /// New playback over a movie. Frame timing defaults to 33 ms.
    pub fn new(movie: OggMovie, frame_milliseconds: f64, width: u32, height: u32, now: f64) -> Result<Self, String> {
        if !now.is_finite() || now < 0.0 {
            return Err("OGV clock must be finite and monotonic".to_string());
        }
        Ok(OgvPlayback { movie, epoch: now, pass: 0, next_index: 0, state: OgvStatus::Playing, closed: false, frame_milliseconds, width, height })
    }

    /// Dimensions.
    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Next frame index.
    pub fn next_index(&self) -> i64 {
        self.next_index
    }

    /// Closes playback.
    pub fn close(&mut self) {
        self.closed = true;
        self.state = OgvStatus::Ended;
    }

    /// Runs playback up to a clock reading.
    pub fn run(&mut self, now: f64, should_loop: bool, hold: bool) -> Result<OgvTick, String> {
        if self.closed || self.state != OgvStatus::Playing {
            return Ok(OgvTick { status: self.state, frame_index: self.next_index, changed: false });
        }
        if !now.is_finite() || now < self.epoch {
            return Err("OGV clock must be finite and monotonic".to_string());
        }
        let count = (self.movie.video.len() - 3) as i64;
        let duration = count as f64 * self.frame_milliseconds;
        let mut elapsed = now - self.epoch;
        let mut looped = false;
        if elapsed >= duration {
            if hold {
                self.next_index = count;
                self.state = OgvStatus::Held;
                return Ok(OgvTick { status: self.state, frame_index: self.next_index, changed: true });
            }
            if !should_loop {
                self.state = OgvStatus::Ended;
                return Ok(OgvTick { status: self.state, frame_index: self.next_index, changed: false });
            }
            let passes = (elapsed / duration).floor();
            self.pass += passes as i64;
            self.epoch += passes * duration;
            elapsed = now - self.epoch;
            self.next_index = 0;
            looped = true;
        }
        let target = (elapsed / self.frame_milliseconds).floor().clamp(0.0, (count - 1) as f64) as i64;
        let changed = self.next_index <= target;
        self.next_index = target + 1;
        Ok(OgvTick { status: if looped { OgvStatus::Looped } else { OgvStatus::Playing }, frame_index: self.next_index, changed })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ogg::OggPacket;

    fn movie(count: usize) -> OggMovie {
        OggMovie {
            video: (0..count)
                .map(|index| OggPacket { data: vec![0u8; 4], first: index == 0, last: false, granule: -1, index })
                .collect(),
            audio: None,
        }
    }

    #[test]
    fn advances_frames() {
        let mut playback = OgvPlayback::new(movie(6), 40.0, 320, 240, 1000.0).unwrap();
        let tick = playback.run(1080.0, false, false).unwrap();
        assert!(tick.changed);
        assert_eq!(playback.next_index(), 3);
        assert_eq!(playback.dimensions(), (320, 240));
    }

    #[test]
    fn holds_at_end() {
        let mut playback = OgvPlayback::new(movie(4), 40.0, 10, 10, 0.0).unwrap();
        let tick = playback.run(1000.0, false, true).unwrap();
        assert_eq!(tick.status, OgvStatus::Held);
        assert_eq!(playback.next_index(), 1);
    }
}

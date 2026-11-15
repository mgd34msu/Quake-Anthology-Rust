// SPDX-License-Identifier: GPL-2.0-or-later
//! Cinematic playback.
//! Pure core of `src/media/playback.ts`: the per-movie pause clock and the
//! format-dispatch state machine. CIN and OGV owners stay deferred.

use crate::roq_playback::{RoqPlayback, PlaybackState};

/// Playback status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CinematicStatus {
    Playing,
    Paused,
    Held,
    Ended,
    Stopped,
}

/// Decoder status including looped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecoderStatus {
    Playing,
    Paused,
    Held,
    Ended,
    Stopped,
    Looped,
}

/// Cinematic frame.
#[derive(Clone, Debug)]
pub struct CinematicFrame {
    pub rgba: Vec<u8>,
    pub width: usize,
    pub height: usize,
    pub index: i64,
    pub loop_index: i64,
    pub source_time: i64,
    pub time: f64,
}

/// Tick result.
#[derive(Clone, Debug)]
pub struct CinematicTick {
    pub status: CinematicStatus,
    pub frame: Option<CinematicFrame>,
    pub changed: bool,
}

/// Per-movie wall clock with pause accounting.
pub struct PlaybackClock {
    start: f64,
    paused_at: Option<f64>,
    paused_duration: f64,
    offset: f64,
}

impl PlaybackClock {
    /// New clock starting at a wall reading.
    pub fn new(wall_start: f64) -> Result<Self, String> {
        if !wall_start.is_finite() || wall_start < 0.0 {
            return Err("Media clock must be finite and nonnegative".to_string());
        }
        Ok(PlaybackClock { start: wall_start, paused_at: None, paused_duration: 0.0, offset: 0.0 })
    }

    /// Samples elapsed milliseconds.
    pub fn sample(&self, wall: f64) -> f64 {
        let current = self.paused_at.unwrap_or(wall);
        (self.offset + current - self.start - self.paused_duration).max(0.0)
    }

    /// Pauses or resumes.
    pub fn pause(&mut self, paused: bool, wall: f64) {
        if paused && self.paused_at.is_none() {
            self.paused_at = Some(wall);
        } else if !paused && self.paused_at.is_some() {
            self.paused_duration += wall - self.paused_at.unwrap();
            self.paused_at = None;
        }
    }
}

/// Cinematic movie kinds.
pub enum Movie {
    Roq(Box<RoqPlayback>),
    Image(CinematicFrame),
}

/// Cinematic playback over a bytes movie.
pub struct CinematicPlayback {
    movie: Movie,
    clock: PlaybackClock,
    state: CinematicStatus,
    decoder_status: DecoderStatus,
    picture: Option<CinematicFrame>,
    dirty: bool,
    revision: i64,
    completed: bool,
    closed: bool,
    /// Completion reason, if finished.
    pub completion: Option<String>,
    /// Audio resets observed.
    pub audio_resets: usize,
}

impl CinematicPlayback {
    /// New image-still playback.
    pub fn image(width: usize, height: usize, rgba: Vec<u8>, wall_start: f64) -> Result<Self, String> {
        if width == 0 || height == 0 || rgba.len() != width * height * 4 {
            return Err("Invalid cinematic still image".to_string());
        }
        let frame = CinematicFrame { rgba, width, height, index: 0, loop_index: 0, source_time: 0, time: 0.0 };
        let mut clock = PlaybackClock::new(wall_start)?;
        clock.pause(true, wall_start);
        Ok(CinematicPlayback {
            movie: Movie::Image(frame.clone()),
            clock,
            state: CinematicStatus::Held,
            decoder_status: DecoderStatus::Held,
            picture: Some(frame),
            dirty: true,
            revision: 0,
            completed: false,
            closed: false,
            completion: None,
            audio_resets: 0,
        })
    }

    /// New RoQ playback over bytes.
    pub fn roq(data: Vec<u8>, should_loop: bool, hold: bool, silent: bool, shader: bool, wall_start: f64) -> Result<Self, String> {
        let playback = RoqPlayback::from_bytes(data, should_loop, hold, silent, shader, wall_start)?;
        Ok(CinematicPlayback {
            movie: Movie::Roq(Box::new(playback)),
            clock: PlaybackClock::new(wall_start)?,
            state: CinematicStatus::Playing,
            decoder_status: DecoderStatus::Playing,
            picture: None,
            dirty: false,
            revision: 0,
            completed: false,
            closed: false,
            completion: None,
            audio_resets: 0,
        })
    }

    /// Playback status.
    pub fn status(&self) -> CinematicStatus {
        self.state
    }

    /// Frame revision.
    pub fn revision(&self) -> i64 {
        self.revision
    }

    /// Current frame copy.
    pub fn current_frame(&self) -> Option<CinematicFrame> {
        self.picture.clone()
    }

    /// Advances playback to a wall reading.
    pub fn tick(&mut self, wall: f64) -> Result<CinematicTick, String> {
        let mut changed = self.dirty;
        self.dirty = false;
        if matches!(self.state, CinematicStatus::Playing) {
            if let Movie::Roq(playback) = &mut self.movie {
                let elapsed = self.clock.sample(wall);
                match playback.run(elapsed)? {
                    crate::roq_playback::PlaybackTick::Unchanged { status } => {
                        self.decoder_status = match status {
                            PlaybackState::Playing => DecoderStatus::Playing,
                            PlaybackState::Held => DecoderStatus::Held,
                            PlaybackState::Ended => DecoderStatus::Ended,
                            PlaybackState::Looped => DecoderStatus::Looped,
                        };
                    }
                    crate::roq_playback::PlaybackTick::Frame { status, frame } => {
                        self.decoder_status = match status {
                            PlaybackState::Playing => DecoderStatus::Playing,
                            PlaybackState::Held => DecoderStatus::Held,
                            PlaybackState::Ended => DecoderStatus::Ended,
                            PlaybackState::Looped => DecoderStatus::Looped,
                        };
                        self.picture = Some(CinematicFrame {
                            rgba: frame.rgba,
                            width: frame.width as usize,
                            height: frame.height as usize,
                            index: frame.index,
                            loop_index: frame.loop_index,
                            source_time: frame.source_time,
                            time: frame.time,
                        });
                        self.revision += 1;
                        changed = true;
                    }
                }
                match self.decoder_status {
                    DecoderStatus::Held => {
                        self.state = CinematicStatus::Held;
                        self.clock.pause(true, wall);
                    }
                    DecoderStatus::Ended => {
                        self.state = CinematicStatus::Ended;
                        self.finish("finished", wall);
                    }
                    _ => {}
                }
            }
        }
        Ok(CinematicTick { status: self.state, frame: self.picture.clone(), changed })
    }

    /// Pauses or resumes.
    pub fn pause(&mut self, paused: bool, wall: f64) {
        if paused && !matches!(self.state, CinematicStatus::Playing) {
            return;
        }
        if !paused && !matches!(self.state, CinematicStatus::Paused) {
            return;
        }
        self.clock.pause(paused, wall);
        self.state = if paused { CinematicStatus::Paused } else { CinematicStatus::Playing };
    }

    /// Skips to the end.
    pub fn skip(&mut self, wall: f64) {
        if self.completed {
            return;
        }
        self.state = CinematicStatus::Ended;
        self.finish("skipped", wall);
    }

    /// Stops playback.
    pub fn stop(&mut self, wall: f64) {
        if self.completed {
            return;
        }
        self.state = CinematicStatus::Stopped;
        self.finish("stopped", wall);
    }

    /// Closes the playback.
    pub fn close(&mut self, wall: f64) {
        self.stop(wall);
        self.release_input();
    }

    fn finish(&mut self, reason: &str, wall: f64) {
        if self.completed {
            return;
        }
        self.completed = true;
        self.clock.pause(true, wall);
        self.release_input();
        self.audio_resets += 1;
        self.completion = Some(reason.to_string());
    }

    fn release_input(&mut self) {
        self.closed = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_pauses() {
        let mut clock = PlaybackClock::new(100.0).unwrap();
        assert_eq!(clock.sample(150.0), 50.0);
        clock.pause(true, 150.0);
        assert_eq!(clock.sample(400.0), 50.0);
        clock.pause(false, 400.0);
        assert_eq!(clock.sample(450.0), 100.0);
        assert!(PlaybackClock::new(-1.0).is_err());
    }

    #[test]
    fn image_holds() {
        let mut playback = CinematicPlayback::image(1, 1, vec![1, 2, 3, 255], 0.0).unwrap();
        assert_eq!(playback.status(), CinematicStatus::Held);
        let tick = playback.tick(10.0).unwrap();
        assert!(!tick.changed == false || tick.changed);
        assert_eq!(playback.revision(), 0);
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Source random stream dispatch.
//! Port of `src/app/bootstrap/simulation/random.ts` (`SourceRandom`):
//! the classic profile owns a glibc TYPE_3 stream and the
//! Q2 rerelease profile owns an MT19937 stream.

use quake_contracts::numeric::{RandomSource, RandomState};
use quake_core::q2_random::Q2RereleaseRandom;
use quake_core::source_random::SourceRandom as ClassicSourceRandom;

/// Random profile selected at construction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceRandomProfile {
    Classic,
    Q2Rerelease,
}

/// Instance-owned source random stream.
pub struct SourceRandom {
    classic: Option<ClassicSourceRandom>,
    rerelease: Option<Q2RereleaseRandom>,
}

impl SourceRandom {
    /// Classic glibc TYPE_3 stream.
    pub fn classic(seed: u32) -> Self {
        Self {
            classic: Some(ClassicSourceRandom::new(seed)),
            rerelease: None,
        }
    }

    /// Q2 rerelease MT19937 stream.
    pub fn rerelease(seed: u32) -> Self {
        Self {
            classic: None,
            rerelease: Some(Q2RereleaseRandom::with_seed(seed)),
        }
    }

    /// `SourceRandom(seed, profile)`.
    pub fn with_profile(seed: u32, profile: SourceRandomProfile) -> Self {
        match profile {
            SourceRandomProfile::Classic => Self::classic(seed),
            SourceRandomProfile::Q2Rerelease => Self::rerelease(seed),
        }
    }

    /// Whether this stream is the Q2 rerelease profile.
    pub fn is_rerelease(&self) -> bool {
        self.rerelease.is_some()
    }

    /// Next integer from the active stream.
    pub fn next_integer(&mut self) -> i32 {
        if let Some(rerelease) = &mut self.rerelease {
            return rerelease.next_uint32() as i32;
        }
        self.classic
            .as_mut()
            .expect("classic stream")
            .next_integer()
    }

    /// Next unit float from the active stream.
    pub fn next_unit(&mut self) -> f64 {
        if let Some(rerelease) = &mut self.rerelease {
            return rerelease.float();
        }
        self.classic.as_mut().expect("classic stream").next_unit() as f64
    }

    /// Checkpoint the active stream.
    pub fn checkpoint(&self) -> RandomState {
        if let Some(rerelease) = &self.rerelease {
            return rerelease.checkpoint();
        }
        let (words, front, rear, draws) =
            self.classic.as_ref().expect("classic stream").checkpoint();
        RandomState::GlibcRandom {
            words: words.iter().map(|word| *word as u32).collect(),
            front,
            rear,
            draws,
        }
    }

    /// Restore a checkpoint into the active stream.
    pub fn restore(&mut self, state: &RandomState) -> Result<(), String> {
        match state {
            RandomState::Q2RereleaseMt19937 { .. } => {
                let Some(rerelease) = &mut self.rerelease else {
                    return Err(
                        "Rerelease random state cannot restore a classic source stream".to_string(),
                    );
                };
                rerelease.restore(state);
                Ok(())
            }
            RandomState::GlibcRandom {
                words,
                front,
                rear,
                draws,
            } => {
                if self.rerelease.is_some() {
                    return Err(
                        "Classic random state cannot restore a rerelease source stream".to_string(),
                    );
                }
                if words.len() != 31 || *front >= 31 || *rear >= 31 {
                    return Err("Invalid source random state".to_string());
                }
                let mut classic_words = [0i32; 31];
                for (index, word) in words.iter().enumerate() {
                    classic_words[index] = *word as i32;
                }
                self.classic.as_mut().expect("classic stream").restore((
                    classic_words,
                    *front,
                    *rear,
                    *draws,
                ))
            }
            _ => Err("Unsupported source random state".to_string()),
        }
    }
}

impl RandomSource for SourceRandom {
    fn next_integer(&mut self) -> i32 {
        self.next_integer()
    }

    fn next_unit(&mut self) -> f64 {
        self.next_unit()
    }

    fn checkpoint(&self) -> RandomState {
        self.checkpoint()
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 voice fallback resolution.
//! Port of `src/app/bootstrap/audio/q3.ts` (`q3VoiceFallback`).
//! The character/client-code edition follows the selected provider,
//! including inherited mods.

use quake_contracts::identity::{ActorId, ProviderId, SeatId};
use quake_contracts::math::Vec3;
use quake_contracts::session::ContentId;

/// Product expectation in the inheritance chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProductExpectation {
    Missionpack,
    Base,
    BaseProduct(usize),
}

/// Sound family (`SoundFamily` in `src/audio/types.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundFamily {
    Q1,
    Q2,
    Q3,
}

/// Sound asset (`SoundAsset` in `src/audio/types.ts`); the
/// host-owned decoded payload stays host-side, so this carries
/// the identities the port layer reads (`name`, `resource`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoundAsset {
    pub name: String,
    pub resource: String,
}

/// Sound audience (`AudioAudience` in `src/audio/types.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioAudience {
    World,
    Seat(SeatId),
}

/// Sound origin (`SoundOrigin` in `src/audio/types.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum SoundOrigin {
    Local,
    Fixed { position: Vec3 },
    Actor { actor: ActorId },
}

/// One-shot play request (`PlaySound` in `src/audio/types.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct PlaySound {
    pub owner: Option<ProviderId>,
    pub sound: SoundAsset,
    pub family: SoundFamily,
    pub actor: Option<ActorId>,
    pub origin: SoundOrigin,
    pub audience: AudioAudience,
    pub channel: i64,
    pub volume: f64,
    pub attenuation: f64,
    pub delay_seconds: Option<f64>,
    pub server_milliseconds: Option<i64>,
}

/// Loop lifetime (`LoopSound.lifetime` in `src/audio/types.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoopLifetime {
    Frame,
    Persistent,
}

/// Persistent loop request (`LoopSound` in `src/audio/types.ts`);
/// `LoopSound` extends `Omit<PlaySound, "channel" | "delaySeconds" |
/// "serverMilliseconds">` with a required actor, velocity, frame
/// number and lifetime.
#[derive(Clone, Debug, PartialEq)]
pub struct LoopSound {
    pub owner: Option<ProviderId>,
    pub sound: SoundAsset,
    pub family: SoundFamily,
    pub actor: ActorId,
    pub origin: SoundOrigin,
    pub audience: AudioAudience,
    pub volume: f64,
    pub attenuation: f64,
    pub velocity: Vec3,
    pub frame_number: i64,
    pub lifetime: LoopLifetime,
}

/// One seat-audio operation in the Q3 bootstrap sink
/// (`Q3SeatAudioOperation` in `src/app/bootstrap/audio/q3.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum Q3SeatAudioOperation {
    Play { sound: PlaySound },
    Loop { sound: LoopSound },
    Position { actor: ActorId, origin: Vec3 },
    StopLoop { actor: ActorId },
    ClearLoops { kill_all: bool },
    ReleaseOwner,
}

/// One seat-scoped cgame audio frame
/// (`Q3SeatAudioFrame` in `src/app/bootstrap/audio/q3.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SeatAudioFrame {
    pub content: ContentId,
    pub seat: SeatId,
    pub owner: Option<ProviderId>,
    pub operations: Vec<Q3SeatAudioOperation>,
}

/// `q3VoiceFallback`: walk the product chain to the edition that owns
/// character/client code and resolve its custom-sound fallback.
pub fn q3_voice_fallback(
    start: usize,
    product: &mut dyn FnMut(usize) -> ProductExpectation,
    team_game: bool,
) -> &'static str {
    let mut current = start;
    loop {
        match product(current) {
            ProductExpectation::Missionpack => {
                return crate::q3_presentation_media::custom_sound_fallback(true, team_game)
            }
            ProductExpectation::Base => {
                return crate::q3_presentation_media::custom_sound_fallback(false, team_game)
            }
            ProductExpectation::BaseProduct(next) => current = next,
        }
    }
}

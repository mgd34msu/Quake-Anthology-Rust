// SPDX-License-Identifier: GPL-2.0-or-later
//! Audio wire types used by the mixer (`audio/types.ts` subset).
//! All math is f64 to match TS exactly.

use crate::wav::PcmSound;

/// Double-precision 3D vector for mixer math.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3f64 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// `Axis` in `contracts/math.ts` (f64 flavor): three unit vectors.
pub type Axis = [Vec3f64; 3];

fn sub(a: Vec3f64, b: Vec3f64) -> Vec3f64 {
    // sub3: plain f64.
    Vec3f64 {
        x: a.x - b.x,
        y: a.y - b.y,
        z: a.z - b.z,
    }
}

pub fn fround(value: f64) -> f64 {
    value as f32 as f64
}

/// `dot3` in `core/math.ts`: fround at every step (Q float math).
pub fn dot3(a: Vec3f64, b: Vec3f64) -> f64 {
    fround(fround(fround(a.x * b.x) + fround(a.y * b.y)) + fround(a.z * b.z))
}

/// `length3` in `core/math.ts`.
pub fn length3(value: Vec3f64) -> f64 {
    fround(dot3(value, value).sqrt())
}

/// `normalize3` in `core/math.ts`: zero input returns the input unchanged.
pub fn normalize3(value: Vec3f64) -> Vec3f64 {
    let magnitude = length3(value);
    if magnitude == 0.0 {
        return value;
    }
    let scale = fround(1.0 / magnitude);
    Vec3f64 {
        x: value.x * scale,
        y: value.y * scale,
        z: value.z * scale,
    }
}

/// `SoundFamily` in `audio/types.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SoundFamily {
    Q1,
    Q2,
    Q3,
}

/// `SharedSoundChannel` in `audio/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum SharedSoundChannel {
    Weapon,
    Voice,
    Item,
    Body,
    Local,
    LocalSound,
    Announcer,
    Extension { family: SoundFamily, channel: i32 },
}

/// `SoundChannelCommand` in `audio/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum SoundChannelCommand {
    Auto,
    ReplaceActor,
    Channel(SharedSoundChannel),
}

/// `SoundAsset` in `audio/types.ts` (resource identities as integers).
pub type SoundAsset = PcmSound;

/// `sourceSoundChannel` in `audio/types.ts`.
pub fn source_sound_channel(family: SoundFamily, channel: i64) -> SoundChannelCommand {
    if !(-1_000_000..=1_000_000).contains(&channel) {
        panic!("Invalid source sound channel");
    }
    if channel == -1 {
        return SoundChannelCommand::ReplaceActor;
    }
    if channel == 0 {
        return SoundChannelCommand::Auto;
    }
    let names: &[SharedSoundChannel] = match family {
        SoundFamily::Q3 => &[
            SharedSoundChannel::Local,
            SharedSoundChannel::Weapon,
            SharedSoundChannel::Voice,
            SharedSoundChannel::Item,
            SharedSoundChannel::Body,
            SharedSoundChannel::LocalSound,
            SharedSoundChannel::Announcer,
        ],
        _ => &[
            SharedSoundChannel::Weapon,
            SharedSoundChannel::Voice,
            SharedSoundChannel::Item,
            SharedSoundChannel::Body,
        ],
    };
    match names.get((channel - 1) as usize) {
        Some(name) => SoundChannelCommand::Channel(name.clone()),
        None => SoundChannelCommand::Channel(SharedSoundChannel::Extension {
            family,
            channel: channel as i32,
        }),
    }
}

/// `AudioVoiceEvent` in `audio/types.ts` (seat id omitted from the mixer
/// event, matching the TS Omit).
#[derive(Clone, Debug, PartialEq)]
pub enum AudioVoiceEvent {
    Start {
        voice_id: u64,
        sound: PcmSound,
        output_sample: i64,
        sample_rate: u32,
        source_offset_seconds: f64,
    },
    Stop {
        voice_id: u64,
        output_sample: i64,
        reason: VoiceStopReason,
    },
}

/// `reason` in `AudioVoiceEvent` (stop form).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VoiceStopReason {
    Ended,
    Stopped,
    Replaced,
}

pub const SOUND_FULLVOLUME: f64 = 80.0;

/// `S_SpatializeOrigin, including the source mono-output branch.`
pub fn spatialize_sound_origin(
    position: Vec3f64,
    listener_origin: Vec3f64,
    listener_axis: Axis,
    volume: f64,
    channels: u32,
) -> (f64, f64) {
    let source = sub(position, listener_origin);
    let distance = length3(source);
    let direction = normalize3(source);
    let pan = -dot3(direction, listener_axis[1]);
    // Math.fround on every intermediate: the donor computes in f32.
    let sound_attenuate = fround(0.0008);
    let distance_beyond_full_volume = (distance - SOUND_FULLVOLUME).max(0.0);
    let distance_loss = fround(fround(distance_beyond_full_volume) * sound_attenuate);
    let right_scale = if channels == 1 {
        1.0
    } else {
        fround(0.5 * (1.0 + pan)).max(0.0)
    };
    let left_scale = if channels == 1 {
        1.0
    } else {
        fround(0.5 * (1.0 - pan)).max(0.0)
    };
    let right = (fround(volume * fround((1.0 - distance_loss) * right_scale)).trunc()).max(0.0);
    let left = (fround(volume * fround((1.0 - distance_loss) * left_scale)).trunc()).max(0.0);
    (left, right)
}

#[cfg(test)]
mod audio_types_tests {
    use super::*;

    fn axis() -> Axis {
        [
            Vec3f64 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            Vec3f64 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            Vec3f64 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
        ]
    }

    fn vec(x: f64, y: f64, z: f64) -> Vec3f64 {
        Vec3f64 { x, y, z }
    }

    #[test]
    fn spatialize_at_listener() {
        let (left, right) =
            spatialize_sound_origin(vec(0.0, 0.0, 0.0), vec(0.0, 0.0, 0.0), axis(), 80.0, 2);
        assert_eq!(left, 40.0);
        assert_eq!(right, 40.0);
    }

    #[test]
    fn spatialize_mono() {
        let (left, right) =
            spatialize_sound_origin(vec(80.0, 0.0, 0.0), vec(0.0, 0.0, 0.0), axis(), 60.0, 1);
        assert_eq!(left, 60.0);
        assert_eq!(right, 60.0);
    }

    #[test]
    fn spatialize_far() {
        let (left, right) =
            spatialize_sound_origin(vec(480.0, 0.0, 0.0), vec(0.0, 0.0, 0.0), axis(), 100.0, 2);
        assert!(left >= 0.0 && right >= 0.0);
        assert!(left < 100.0 && right < 100.0);
        assert_eq!(SOUND_FULLVOLUME, 80.0);
    }
}

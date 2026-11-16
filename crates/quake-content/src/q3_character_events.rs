// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 character events presenter kernels. Pure core of
//! `src/content/q3/foundation/events.ts`: pain debounce/levels, footstep
//! materials, fall/land effects, step prediction, and event dispatch.

/// Character sounds (name, path).
pub const CHARACTER_SOUNDS: [(&str, &str); 10] = [
    ("selectSound", "sound/weapons/change.wav"),
    ("gibSound", "sound/player/gibsplt1.wav"),
    ("teleInSound", "sound/world/telein.wav"),
    ("teleOutSound", "sound/world/teleout.wav"),
    ("respawnSound", "sound/items/respawn1.wav"),
    ("landSound", "sound/player/land1.wav"),
    ("watrInSound", "sound/player/watr_in.wav"),
    ("watrOutSound", "sound/player/watr_out.wav"),
    ("watrUnSound", "sound/player/watr_un.wav"),
    ("jumpPadSound", "sound/world/jumppad.wav"),
];
/// Custom sound fallback: missionpack team game is james, else sarge.
pub fn custom_sound_fallback(missionpack: bool, team_game: bool) -> &'static str {
    if missionpack && team_game { "james" } else { "sarge" }
}

/// Event values (EV_*).
pub const EV_NONE: i32 = 0;
pub const EV_FOOTSTEP: i32 = 1;
pub const EV_FOOTSTEP_METAL: i32 = 2;
pub const EV_FOOTSPLASH: i32 = 3;
pub const EV_FOOTWADE: i32 = 4;
pub const EV_SWIM: i32 = 5;
pub const EV_STEP_4: i32 = 6;
pub const EV_STEP_8: i32 = 7;
pub const EV_STEP_12: i32 = 8;
pub const EV_STEP_16: i32 = 9;
pub const EV_FALL_SHORT: i32 = 10;
pub const EV_FALL_MEDIUM: i32 = 11;
pub const EV_FALL_FAR: i32 = 12;
pub const EV_JUMP_PAD: i32 = 13;
pub const EV_JUMP: i32 = 14;
pub const EV_WATER_TOUCH: i32 = 15;
pub const EV_WATER_LEAVE: i32 = 16;
pub const EV_WATER_UNDER: i32 = 17;
pub const EV_WATER_CLEAR: i32 = 18;
pub const EV_NOAMMO: i32 = 21;
pub const EV_CHANGE_WEAPON: i32 = 22;
pub const EV_FIRE_WEAPON: i32 = 23;
pub const EV_PLAYER_TELEPORT_IN: i32 = 42;
pub const EV_PLAYER_TELEPORT_OUT: i32 = 43;
pub const EV_PAIN: i32 = 56;
pub const EV_DEATH1: i32 = 57;
pub const EV_DEATH2: i32 = 58;
pub const EV_DEATH3: i32 = 59;
pub const EV_GIB_PLAYER: i32 = 64;
pub const EV_STOPLOOPINGSOUND: i32 = 75;
pub const EV_TAUNT: i32 = 76;
/// Event bits masked off before dispatch.
pub const EVENT_BITS: i32 = 0x300;
/// Pain debounce in ms.
pub const PAIN_DEBOUNCE: i32 = 500;
/// Step prediction window in ms.
pub const STEP_WINDOW: i32 = 200;
/// Step change cap.
pub const STEP_CAP: f64 = 32.0;
/// Jump pad smoke radius.
pub const JUMP_PAD_RADIUS: i32 = 32;
/// Jump pad smoke duration.
pub const JUMP_PAD_DURATION: i32 = 1000;
/// Initial muzzle flash time.
pub const MUZZLE_FLASH_INITIAL: i32 = -99999;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Masked event value.
pub fn masked_event(event: i32) -> i32 {
    event & !EVENT_BITS
}

/// Pain debounce: suppress within 500ms of the last pain.
pub fn pain_debounced(time_ms: i32, last_pain_time: i32) -> bool {
    time_ms - last_pain_time < PAIN_DEBOUNCE
}

/// Pain sound level from health: 25/50/75/100 thresholds.
pub fn pain_level(health: i32) -> i32 {
    if health < 25 {
        25
    } else if health < 50 {
        50
    } else if health < 75 {
        75
    } else {
        100
    }
}

/// Pain sound name.
pub fn pain_sound(health: i32) -> String {
    format!("*pain{}_1.wav", pain_level(health))
}

/// Footstep material: default, metal, or splash.
pub fn footstep_material(event: i32, default: &str) -> &'static str {
    match event {
        EV_FOOTSTEP => {
            // caller supplies the model default; marker kept for parity
            let _ = default;
            "default"
        }
        EV_FOOTSTEP_METAL => "metal",
        _ => "splash",
    }
}

/// Is a footstep-family event.
pub fn is_footstep(event: i32) -> bool {
    (EV_FOOTSTEP..=EV_SWIM).contains(&event)
}

/// Land change for a fall event: -8 * (event - FALL_SHORT + 1).
pub fn land_change(event: i32) -> i32 {
    -8 * (event - EV_FALL_SHORT + 1)
}

/// Fall sound: short land, medium pain, far fall.
pub fn fall_sound(event: i32) -> &'static str {
    match event {
        EV_FALL_MEDIUM => "*pain100_1.wav",
        EV_FALL_FAR => "*fall1.wav",
        _ => "sound/player/land1.wav",
    }
}

/// Is a fall event.
pub fn is_fall(event: i32) -> bool {
    (EV_FALL_SHORT..=EV_FALL_FAR).contains(&event)
}

/// Is a step event.
pub fn is_step(event: i32) -> bool {
    (EV_STEP_4..=EV_STEP_16).contains(&event)
}

/// Step change accumulation, capped at 32.
pub fn step_change(previous: f64, elapsed: i32, event: i32) -> f64 {
    let decayed = if elapsed < STEP_WINDOW {
        f(f(previous * f((STEP_WINDOW - elapsed) as f64)) / 200.0)
    } else {
        0.0
    };
    f(decayed + 4.0 * (event - EV_STEP_4 + 1) as f64).min(STEP_CAP)
}

/// Death sound index: 1..3 for EV_DEATH1..3.
pub fn death_sound(event: i32) -> Option<i32> {
    if (EV_DEATH1..=EV_DEATH3).contains(&event) {
        Some(event - EV_DEATH1 + 1)
    } else {
        None
    }
}

/// Gib split sound unless the kamikaze flag suppresses it.
pub fn gib_splits(source_flags: i32) -> bool {
    (source_flags & 0x200) == 0
}

/// Jump-pad smoke radius.
pub const JUMPPAD_RADIUS: i32 = 32;

/// Jump-pad smoke duration in ms.
pub const JUMPPAD_DURATION: i32 = 1000;

// --- Live presenter ---
// `Q3CharacterEventPresenter` from `src/content/q3/foundation/events.ts`:
// owns the pose plus cgame-clock short-term timers and maps one
// character event to presentation effects. The random stream is the
// seat's cgame stream (injected), independent of simulation RNG.

/// `Q3CharacterEvent` (`foundation/character.ts`) input subset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3CharacterEvent {
    pub event: i32,
    pub parameter: i32,
    pub time_milliseconds: i32,
}

/// Presentation effect (`Q3CharacterPresentationEffect`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Q3CharacterPresentationEffect {
    CustomSound { channel: String, name: String },
    Sound { channel: String, path: String },
    Footstep { material: String, variant: i32 },
    JumpPadSmoke { radius: i32, duration_milliseconds: i32 },
    Teleport { direction: String },
    WeaponFire,
    OutOfAmmo,
    GibPlayer,
    StopLoopingSound,
    SourceEvent { event: Q3CharacterEvent },
}

/// `Q3CharacterEventOptions`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3CharacterEventOptions {
    pub local: bool,
    pub footsteps: bool,
    pub predict_steps: bool,
    pub source_flags: i32,
}

/// Per-seat event presenter state.
pub struct Q3CharacterEventPresenter {
    pub step_time: i32,
    pub step_change: f64,
    pub land_time: i32,
    pub land_change: i32,
    pub muzzle_flash_time: i32,
    pub pose: crate::q3_pose::PlayerPoseState,
    pub footsteps: String,
}

impl Q3CharacterEventPresenter {
    pub fn new(footsteps: String) -> Self {
        Self {
            step_time: 0,
            step_change: 0.0,
            land_time: 0,
            land_change: 0,
            muzzle_flash_time: MUZZLE_FLASH_INITIAL,
            pose: crate::q3_pose::create_player_pose_state(),
            footsteps,
        }
    }

    /// `pain(timeMilliseconds, health)`.
    pub fn pain(&mut self, time_milliseconds: i32, health: i32) -> Vec<Q3CharacterPresentationEffect> {
        if pain_debounced(time_milliseconds, self.pose.pain_time) {
            return Vec::new();
        }
        self.pose.pain_time = time_milliseconds;
        self.pose.pain_direction = !self.pose.pain_direction;
        vec![Q3CharacterPresentationEffect::CustomSound {
            channel: "voice".to_string(),
            name: pain_sound(health),
        }]
    }

    /// `event(source, options)`.
    pub fn event(
        &mut self,
        source: Q3CharacterEvent,
        options: Q3CharacterEventOptions,
        random: &mut dyn FnMut() -> i32,
    ) -> Vec<Q3CharacterPresentationEffect> {
        let event = masked_event(source.event);
        let time = source.time_milliseconds;
        let sound = |path: &str, channel: Option<&str>| Q3CharacterPresentationEffect::Sound {
            channel: channel.unwrap_or("auto").to_string(),
            path: path.to_string(),
        };
        let custom = |name: &str, channel: Option<&str>| Q3CharacterPresentationEffect::CustomSound {
            channel: channel.unwrap_or("voice").to_string(),
            name: name.to_string(),
        };
        match event {
            EV_NONE => Vec::new(),
            EV_FOOTSTEP | EV_FOOTSTEP_METAL | EV_FOOTSPLASH | EV_FOOTWADE | EV_SWIM => {
                if !options.footsteps {
                    Vec::new()
                } else {
                    vec![Q3CharacterPresentationEffect::Footstep {
                        material: footstep_material(event, &self.footsteps).to_string(),
                        variant: random() & 3,
                    }]
                }
            }
            EV_FALL_SHORT | EV_FALL_MEDIUM | EV_FALL_FAR => {
                if event == EV_FALL_FAR {
                    self.pose.pain_time = time;
                }
                if options.local {
                    self.land_change = land_change(event);
                    self.land_time = time;
                }
                vec![if event == EV_FALL_SHORT {
                    sound("sound/player/land1.wav", None)
                } else if event == EV_FALL_MEDIUM {
                    custom("*pain100_1.wav", Some("voice"))
                } else {
                    custom("*fall1.wav", None)
                }]
            }
            EV_STEP_4 | EV_STEP_8 | EV_STEP_12 | EV_STEP_16 => {
                if !options.local || !options.predict_steps {
                    Vec::new()
                } else {
                    let elapsed = time - self.step_time;
                    self.step_change = step_change(self.step_change, elapsed, event);
                    self.step_time = time;
                    Vec::new()
                }
            }
            EV_JUMP_PAD => vec![
                Q3CharacterPresentationEffect::JumpPadSmoke {
                    radius: JUMP_PAD_RADIUS,
                    duration_milliseconds: JUMP_PAD_DURATION,
                },
                sound("sound/world/jumppad.wav", Some("voice")),
                custom("*jump1.wav", None),
            ],
            EV_JUMP => vec![custom("*jump1.wav", None)],
            EV_TAUNT => vec![custom("*taunt.wav", None)],
            EV_WATER_TOUCH => vec![sound("sound/player/watr_in.wav", None)],
            EV_WATER_LEAVE => vec![sound("sound/player/watr_out.wav", None)],
            EV_WATER_UNDER => vec![sound("sound/player/watr_un.wav", None)],
            EV_WATER_CLEAR => vec![custom("*gasp.wav", Some("auto"))],
            EV_NOAMMO => {
                if options.local {
                    vec![Q3CharacterPresentationEffect::OutOfAmmo]
                } else {
                    Vec::new()
                }
            }
            EV_CHANGE_WEAPON => vec![sound("sound/weapons/change.wav", None)],
            EV_FIRE_WEAPON => {
                self.muzzle_flash_time = time;
                vec![Q3CharacterPresentationEffect::WeaponFire]
            }
            EV_PLAYER_TELEPORT_IN => vec![
                sound("sound/world/telein.wav", None),
                Q3CharacterPresentationEffect::Teleport {
                    direction: "in".to_string(),
                },
            ],
            EV_PLAYER_TELEPORT_OUT => vec![
                sound("sound/world/teleout.wav", None),
                Q3CharacterPresentationEffect::Teleport {
                    direction: "out".to_string(),
                },
            ],
            EV_PAIN => {
                if options.local {
                    Vec::new()
                } else {
                    self.pain(time, source.parameter)
                }
            }
            EV_DEATH1 | EV_DEATH2 | EV_DEATH3 => {
                let index = death_sound(event).unwrap_or(1);
                vec![custom(&format!("*death{index}.wav"), None)]
            }
            EV_GIB_PLAYER => {
                if (options.source_flags & 0x200) != 0 {
                    vec![Q3CharacterPresentationEffect::GibPlayer]
                } else {
                    vec![
                        sound("sound/player/gibsplt1.wav", Some("body")),
                        Q3CharacterPresentationEffect::GibPlayer,
                    ]
                }
            }
            EV_STOPLOOPINGSOUND => vec![Q3CharacterPresentationEffect::StopLoopingSound],
            _ => vec![Q3CharacterPresentationEffect::SourceEvent { event: source }],
        }
    }

    /// Remote (non-local) pain shortcut matching `EV_PAIN` handling.
    pub fn remote_pain(
        &mut self,
        time_milliseconds: i32,
        health: i32,
        local: bool,
    ) -> Vec<Q3CharacterPresentationEffect> {
        if local {
            Vec::new()
        } else {
            self.pain(time_milliseconds, health)
        }
    }
}

#[cfg(test)]
mod q3_character_events_tests {
    use super::*;

    #[test]
    fn pain_and_fall() {
        assert_eq!(masked_event(EV_PAIN | 0x100), EV_PAIN);
        assert_eq!(CHARACTER_SOUNDS.len(), 10);
        assert_eq!(custom_sound_fallback(true, true), "james");
        assert_eq!(custom_sound_fallback(true, false), "sarge");
        assert!(pain_debounced(400, 0));
        assert!(!pain_debounced(600, 0));
        assert_eq!(pain_level(10), 25);
        assert_eq!(pain_level(30), 50);
        assert_eq!(pain_level(60), 75);
        assert_eq!(pain_level(90), 100);
        assert_eq!(pain_sound(10), "*pain25_1.wav");
        assert!(is_footstep(EV_FOOTSTEP));
        assert!(is_footstep(EV_SWIM));
        assert!(!is_footstep(EV_STEP_4));
        assert_eq!(footstep_material(EV_FOOTSTEP_METAL, "normal"), "metal");
        assert_eq!(footstep_material(EV_FOOTSPLASH, "normal"), "splash");
        assert!(is_fall(EV_FALL_MEDIUM));
        assert!(!is_fall(EV_JUMP));
        assert_eq!(land_change(EV_FALL_SHORT), -8);
        assert_eq!(land_change(EV_FALL_FAR), -24);
        assert_eq!(fall_sound(EV_FALL_SHORT), "sound/player/land1.wav");
        assert_eq!(fall_sound(EV_FALL_MEDIUM), "*pain100_1.wav");
        assert_eq!(fall_sound(EV_FALL_FAR), "*fall1.wav");
    }

    #[test]
    fn steps_and_gibs() {
        assert!(is_step(EV_STEP_16));
        assert!(!is_step(EV_FALL_SHORT));
        assert_eq!(step_change(0.0, 300, EV_STEP_4), 4.0);
        assert_eq!(step_change(100.0, 300, EV_STEP_4), 4.0);
        assert_eq!(death_sound(EV_DEATH2), Some(2));
        assert_eq!(death_sound(EV_JUMP), None);
        assert!(gib_splits(0));
        assert!(!gib_splits(0x200));
        assert_eq!(MUZZLE_FLASH_INITIAL, -99999);
        assert_eq!(JUMPPAD_RADIUS, 32);
        assert_eq!(JUMPPAD_DURATION, 1000);
    }
}

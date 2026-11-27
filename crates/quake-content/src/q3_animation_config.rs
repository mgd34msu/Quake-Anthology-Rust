// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 player `animation.cfg` parsing.
//! Port of `parsePlayerAnimationConfig` from
//! `src/content/q3/foundation/animation-config.ts`, translated from
//! Quake III Arena's `CG_ParseAnimationFile`.
//!
//! The TS parse context types are exposed below; the entry-point
//! parse still narrows to an owned config, and
//! `PlayerAnimationParseError` surfaces as `TextParseError` with the
//! same source/line/column.

use quake_contracts::math::Vec3;
use quake_core::common_parse::{CommonParseCursor, CommonParseState, TextParseError};
use quake_core::game_numeric::{game_atof, game_atoi};
use quake_core::numeric::qvm_float_to_int;
use quake_movement::player_animation as anim;

use crate::q3_animation::Animation;

const MAX_TEXT_BYTES: usize = 19_998;

/// `PlayerFootsteps` in `src/content/q3/foundation/animation-config.ts`.
/// String union `"normal" | "boot" | "flesh" | "mech" | "energy"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PlayerFootsteps {
    #[default]
    Normal,
    Boot,
    Flesh,
    Mech,
    Energy,
}

impl PlayerFootsteps {
    /// Canonical config spelling.
    pub fn name(self) -> &'static str {
        match self {
            PlayerFootsteps::Normal => "normal",
            PlayerFootsteps::Boot => "boot",
            PlayerFootsteps::Flesh => "flesh",
            PlayerFootsteps::Mech => "mech",
            PlayerFootsteps::Energy => "energy",
        }
    }

    /// Alias for [`PlayerFootsteps::name`].
    pub fn as_str(self) -> &'static str {
        self.name()
    }

    /// `footsteps <value>` directive spelling, case-insensitive.
    /// `default` and `normal` both map to [`PlayerFootsteps::Normal`];
    /// `None` means the parser warns (`Bad footsteps parm`) and keeps
    /// the current value, exactly like the TS prelude handler.
    pub fn from_directive(value: &str) -> Option<PlayerFootsteps> {
        match value.to_lowercase().as_str() {
            "default" | "normal" => Some(PlayerFootsteps::Normal),
            "boot" => Some(PlayerFootsteps::Boot),
            "flesh" => Some(PlayerFootsteps::Flesh),
            "mech" => Some(PlayerFootsteps::Mech),
            "energy" => Some(PlayerFootsteps::Energy),
            _ => None,
        }
    }
}

/// `PlayerGender` in `src/content/q3/foundation/animation-config.ts`.
/// String union `"male" | "female" | "neuter"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PlayerGender {
    #[default]
    Male,
    Female,
    Neuter,
}

impl PlayerGender {
    /// Canonical config spelling.
    pub fn name(self) -> &'static str {
        match self {
            PlayerGender::Male => "male",
            PlayerGender::Female => "female",
            PlayerGender::Neuter => "neuter",
        }
    }

    /// Alias for [`PlayerGender::name`].
    pub fn as_str(self) -> &'static str {
        self.name()
    }

    /// `sex <value>` directive spelling: the lowercased first
    /// character decides (`f` -> `Female`, `n` -> `Neuter`, anything
    /// else including empty -> `Male`), exactly like the TS prelude.
    pub fn from_sex_token(value: &str) -> PlayerGender {
        let first = value
            .chars()
            .next()
            .and_then(|c| c.to_lowercase().next())
            .unwrap_or(' ');
        if first == 'f' {
            PlayerGender::Female
        } else if first == 'n' {
            PlayerGender::Neuter
        } else {
            PlayerGender::Male
        }
    }
}

/// `AnimationCell` in `src/content/q3/foundation/animation-config.ts`:
/// the mutable view of `Animation` (`-readonly` over every field).
/// `Animation` is already writable in Rust, so the cell is an alias
/// over the canonical definition in [`crate::q3_animation`].
pub type AnimationCell = crate::q3_animation::Animation;

/// `PlayerAnimationTarget` in `src/content/q3/foundation/animation-config.ts`:
/// the retained mutable `clientInfo_t` cells mutated by the parser.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerAnimationTarget {
    pub footsteps: PlayerFootsteps,
    pub head_offset: Vec3,
    pub gender: PlayerGender,
    pub fixed_legs: bool,
    pub fixed_torso: bool,
    pub animations: Vec<AnimationCell>,
}

impl Default for PlayerAnimationTarget {
    /// TS standalone default: `normal` footsteps, zero head offset,
    /// `male`, unfixed legs/torso, and zeroed cells over the full
    /// `FLAG_STAND2RUN + 1` table.
    fn default() -> Self {
        let total_count = (anim::FLAG_STAND2RUN + 1) as usize;
        let zero = Animation {
            first_frame: 0,
            num_frames: 0,
            loop_frames: 0,
            frame_lerp: 0,
            initial_lerp: 0,
            reversed_flag: false,
            flipflop: false,
        };
        PlayerAnimationTarget {
            footsteps: PlayerFootsteps::default(),
            head_offset: Vec3::default(),
            gender: PlayerGender::default(),
            fixed_legs: false,
            fixed_torso: false,
            animations: vec![zero; total_count],
        }
    }
}

/// `PlayerAnimationParseContext` in `src/content/q3/foundation/animation-config.ts`:
/// retained target plus the shared [`CommonParseState`] and the
/// `CG_Printf` hook (`print(message)`).
pub struct PlayerAnimationParseContext {
    pub target: PlayerAnimationTarget,
    pub parser: CommonParseState,
    pub print: Box<dyn FnMut(&str)>,
}

/// Parsed animation configuration.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerAnimationConfig {
    pub footsteps: String,
    pub head_offset: (f64, f64, f64),
    pub gender: String,
    pub fixed_legs: bool,
    pub fixed_torso: bool,
    /// Indexed by `PlayerAnimation`; the MAX_ANIMATIONS sentinel at
    /// index 31 is `None`.
    pub animations: Vec<Option<Animation>>,
    pub warnings: Vec<AnimationWarning>,
}

/// One parse warning.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimationWarning {
    pub line: usize,
    pub column: usize,
    pub message: String,
}

fn parse_error(source: &str, line: usize, detail: &str) -> TextParseError {
    TextParseError::new(source, line, 1, detail)
}

fn format_message(
    format: &str,
    args: &[&str],
    source: &str,
    line: usize,
) -> Result<String, TextParseError> {
    // `%s` substitution, positional (single pass).
    let mut message = String::with_capacity(format.len());
    let parts: Vec<&str> = format.split("%s").collect();
    for (index, part) in parts.iter().enumerate() {
        message.push_str(part);
        if index + 1 < parts.len() {
            message.push_str(args.get(index).copied().unwrap_or(""));
        }
    }
    if message.len() >= 1024 {
        return Err(parse_error(
            source,
            line,
            "CG_Printf exceeds its 1024-byte source buffer",
        ));
    }
    Ok(message)
}

/// `parsePlayerAnimationConfig`.
pub fn parse_player_animation_config(
    text: &str,
    source: &str,
) -> Result<PlayerAnimationConfig, TextParseError> {
    let mut parser = CommonParseState::default();
    let mut cursor = CommonParseCursor::new(text);
    let mut warnings: Vec<AnimationWarning> = Vec::new();
    fn warn(
        parser: &CommonParseState,
        warnings: &mut Vec<AnimationWarning>,
        format: &str,
        args: &[&str],
        source: &str,
    ) -> Result<(), TextParseError> {
        let message = format_message(format, args, source, (parser.line() + 1) as usize)?;
        warnings.push(AnimationWarning {
            line: (parser.line() + 1) as usize,
            column: 1,
            message,
        });
        Ok(())
    }
    if text.is_empty() {
        return Err(parse_error(source, 1, "empty animation file"));
    }
    if text.len() > MAX_TEXT_BYTES {
        let message = format_message("File %s too long\n", &[source], source, 1)?;
        return Err(parse_error(source, 1, &message));
    }
    let mut footsteps = "normal".to_string();
    let mut head_offset = (0.0f64, 0.0f64, 0.0f64);
    let mut gender = "male".to_string();
    let mut fixed_legs = false;
    let mut fixed_torso = false;
    let source_count = (anim::TORSO_NEGATIVE + 1) as usize;
    let total_count = (anim::FLAG_STAND2RUN + 1) as usize;
    let mut animations: Vec<Animation> = (0..total_count)
        .map(|_| Animation {
            first_frame: 0,
            num_frames: 0,
            loop_frames: 0,
            frame_lerp: 0,
            initial_lerp: 0,
            reversed_flag: false,
            flipflop: false,
        })
        .collect();
    loop {
        let previous = cursor.offset();
        let token = parser.parse(&mut cursor, true);
        let directive = token.to_lowercase();
        if directive == "footsteps" {
            let value = parser.parse(&mut cursor, true);
            let footstep = value.to_lowercase();
            if footstep == "default" || footstep == "normal" {
                footsteps = "normal".to_string();
            } else if ["boot", "flesh", "mech", "energy"].contains(&footstep.as_str()) {
                footsteps = footstep;
            } else {
                warn(
                    &parser,
                    &mut warnings,
                    "Bad footsteps parm in %s: %s\n",
                    &[source, &value],
                    source,
                )?;
            }
        } else if directive == "headoffset" {
            let x = game_atof(&parser.parse(&mut cursor, true));
            let y = game_atof(&parser.parse(&mut cursor, true));
            let z = game_atof(&parser.parse(&mut cursor, true));
            head_offset = (x, y, z);
        } else if directive == "sex" {
            let first = parser
                .parse(&mut cursor, true)
                .chars()
                .next()
                .unwrap_or(' ')
                .to_lowercase()
                .next()
                .unwrap_or(' ');
            gender = if first == 'f' {
                "female".to_string()
            } else if first == 'n' {
                "neuter".to_string()
            } else {
                "male".to_string()
            };
        } else if directive == "fixedlegs" {
            fixed_legs = true;
        } else if directive == "fixedtorso" {
            fixed_torso = true;
        } else {
            let first = token.chars().next().unwrap_or(' ');
            if first.is_ascii_digit() {
                cursor.set_offset(previous);
                break;
            }
            warn(
                &parser,
                &mut warnings,
                "unknown token '%s' is %s\n",
                &[&token, source],
                source,
            )?;
            if previous == cursor.offset() {
                let message = format_message(
                    "animation prelude reached the source nonprogress cycle",
                    &[],
                    source,
                    (parser.line() + 1) as usize,
                )?;
                return Err(parse_error(source, (parser.line() + 1) as usize, &message));
            }
        }
    }
    let mut skip: i32 = 0;
    let mut index = 0usize;
    while index < source_count {
        let first_token = parser.parse(&mut cursor, true);
        if first_token.is_empty() {
            if index >= anim::TORSO_GETFLAG as usize && index <= anim::TORSO_NEGATIVE as usize {
                let gesture = animations[anim::TORSO_GESTURE as usize];
                let animation = &mut animations[index];
                animation.first_frame = gesture.first_frame;
                animation.frame_lerp = gesture.frame_lerp;
                animation.initial_lerp = gesture.initial_lerp;
                animation.loop_frames = gesture.loop_frames;
                animation.num_frames = gesture.num_frames;
                animation.reversed_flag = false;
                animation.flipflop = false;
                index += 1;
                continue;
            }
            break;
        }
        let mut animation = animations[index];
        animation.first_frame = game_atoi(&first_token);
        if index == anim::LEGS_WALKCR as usize {
            skip = animation.first_frame - animations[anim::TORSO_GESTURE as usize].first_frame;
        }
        if index >= anim::LEGS_WALKCR as usize && index < anim::TORSO_GETFLAG as usize {
            animation.first_frame -= skip;
        }
        let count_token = parser.parse(&mut cursor, true);
        if count_token.is_empty() {
            break;
        }
        animation.num_frames = game_atoi(&count_token);
        animation.reversed_flag = false;
        animation.flipflop = false;
        if animation.num_frames < 0 {
            animation.num_frames = -animation.num_frames;
            animation.reversed_flag = true;
        }
        let loop_token = parser.parse(&mut cursor, true);
        if loop_token.is_empty() {
            break;
        }
        animation.loop_frames = game_atoi(&loop_token);
        let fps_token = parser.parse(&mut cursor, true);
        if fps_token.is_empty() {
            break;
        }
        let mut fps = game_atof(&fps_token);
        if fps == 0.0 {
            fps = 1.0;
        }
        animation.frame_lerp = qvm_float_to_int(1000.0 / fps);
        animation.initial_lerp = animation.frame_lerp;
        animations[index] = animation;
        index += 1;
    }
    if index != source_count {
        let message = format_message(
            "Error parsing animation file: %s",
            &[source],
            source,
            (parser.line() + 1) as usize,
        )?;
        return Err(parse_error(source, (parser.line() + 1) as usize, &message));
    }
    let walkcr = animations[anim::LEGS_WALKCR as usize];
    let backcr = &mut animations[anim::LEGS_BACKCR as usize];
    *backcr = Animation {
        reversed_flag: true,
        ..walkcr
    };
    let walk = animations[anim::LEGS_WALK as usize];
    let backwalk = &mut animations[anim::LEGS_BACKWALK as usize];
    *backwalk = Animation {
        reversed_flag: true,
        ..walk
    };
    animations[anim::FLAG_RUN as usize] = Animation {
        first_frame: 0,
        num_frames: 16,
        loop_frames: 16,
        frame_lerp: 66,
        initial_lerp: 66,
        reversed_flag: false,
        flipflop: false,
    };
    animations[anim::FLAG_STAND as usize] = Animation {
        first_frame: 16,
        num_frames: 5,
        loop_frames: 0,
        frame_lerp: 50,
        initial_lerp: 50,
        reversed_flag: false,
        flipflop: false,
    };
    animations[anim::FLAG_STAND2RUN as usize] = Animation {
        first_frame: 16,
        num_frames: 5,
        loop_frames: 1,
        frame_lerp: 66,
        initial_lerp: 66,
        reversed_flag: true,
        flipflop: false,
    };
    Ok(PlayerAnimationConfig {
        footsteps,
        head_offset,
        gender,
        fixed_legs,
        fixed_torso,
        animations: animations
            .into_iter()
            .enumerate()
            .map(|(index, animation)| {
                if index == source_count {
                    None
                } else {
                    Some(animation)
                }
            })
            .collect(),
        warnings,
    })
}

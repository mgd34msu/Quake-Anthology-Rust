// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client info slot.
//! Port of `src/content/q3/presentation/client-info.ts`
//! (structure; media columns keep their own loaders).

use crate::q3_animation::{Animation, MAX_TOTAL_ANIMATIONS, SOURCE_ANIMATION_COUNT};
use quake_contracts::math::Vec3;

/// `PlayerFootsteps` in `src/content/q3/foundation/animation-config.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerFootsteps {
    Normal,
    Quiet,
    Clank,
    Booted,
}

impl PlayerFootsteps {
    pub fn name(self) -> &'static str {
        match self {
            PlayerFootsteps::Normal => "normal",
            PlayerFootsteps::Quiet => "quiet",
            PlayerFootsteps::Clank => "clank",
            PlayerFootsteps::Booted => "booted",
        }
    }
}

/// `PlayerGender` in `src/content/q3/foundation/animation-config.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerGender {
    Male,
    Female,
}

impl PlayerGender {
    pub fn name(self) -> &'static str {
        match self {
            PlayerGender::Male => "male",
            PlayerGender::Female => "female",
        }
    }
}

/// `ClientInfo` in `src/content/q3/presentation/client-info.ts`
/// (source `clientInfo_t` from `cg_local.h`). One stable slot; a
/// configstring publication replaces its values, not its identity.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientInfo {
    pub info_valid: bool,
    pub name: String,
    pub team: i32,
    pub bot_skill: i32,
    pub color1: Vec3,
    pub color2: Vec3,
    pub score: i32,
    pub location: i32,
    pub health: i32,
    pub armor: i32,
    pub cur_weapon: i32,
    pub handicap: i32,
    pub wins: i32,
    pub losses: i32,
    pub team_task: i32,
    pub team_leader: bool,
    pub powerups: i32,
    pub medkit_usage_time: i32,
    pub invulnerability_start_time: i32,
    pub invulnerability_stop_time: i32,
    pub breath_puff_time: i32,
    pub model_name: String,
    pub skin_name: String,
    pub head_model_name: String,
    pub head_skin_name: String,
    pub red_team: String,
    pub blue_team: String,
    pub deferred: bool,
    pub new_anims: bool,
    pub fixed_legs: bool,
    pub fixed_torso: bool,
    pub head_offset: Vec3,
    pub footsteps: PlayerFootsteps,
    pub gender: PlayerGender,
    pub legs_model: String,
    pub torso_model: String,
    pub head_model: String,
    pub legs_skin: Option<String>,
    pub torso_skin: Option<String>,
    pub head_skin: Option<String>,
    pub model_icon: Option<String>,
    pub animations: Vec<Animation>,
    pub sounds: Vec<Option<String>>,
}

impl Default for ClientInfo {
    fn default() -> Self {
        Self {
            info_valid: false,
            name: String::new(),
            team: 0,
            bot_skill: 0,
            color1: Vec3::default(),
            color2: Vec3::default(),
            score: 0,
            location: 0,
            health: 0,
            armor: 0,
            cur_weapon: 0,
            handicap: 0,
            wins: 0,
            losses: 0,
            team_task: 0,
            team_leader: false,
            powerups: 0,
            medkit_usage_time: 0,
            invulnerability_start_time: 0,
            invulnerability_stop_time: 0,
            breath_puff_time: 0,
            model_name: String::new(),
            skin_name: String::new(),
            head_model_name: String::new(),
            head_skin_name: String::new(),
            red_team: String::new(),
            blue_team: String::new(),
            deferred: false,
            new_anims: false,
            fixed_legs: false,
            fixed_torso: false,
            head_offset: Vec3::default(),
            footsteps: PlayerFootsteps::Normal,
            gender: PlayerGender::Male,
            legs_model: String::new(),
            torso_model: String::new(),
            head_model: String::new(),
            legs_skin: None,
            torso_skin: None,
            head_skin: None,
            model_icon: None,
            animations: vec![
                Animation {
                    first_frame: 0,
                    num_frames: 0,
                    loop_frames: 0,
                    frame_lerp: 0,
                    initial_lerp: 0,
                    reversed_flag: false,
                    flipflop: false,
                };
                MAX_TOTAL_ANIMATIONS as usize
            ],
            sounds: vec![None; 32],
        }
    }
}

impl ClientInfo {
    /// `setAnimations` in `src/content/q3/presentation/client-info.ts`.
    /// Source animation pointers keep addressing these cells after a
    /// value copy; the `TORSO_NEGATIVE + 1` cell tolerates a null.
    pub fn set_animations(&mut self, animations: &[Option<Animation>]) -> Result<(), String> {
        if animations.len() != self.animations.len() {
            return Err("Client animation table has the wrong length".to_string());
        }
        for (index, source) in animations.iter().enumerate() {
            if source.is_none() && index == SOURCE_ANIMATION_COUNT as usize {
                continue;
            }
            let Some(source) = source else {
                return Err(format!("Missing client animation cell {}", index));
            };
            let Some(target) = self.animations.get_mut(index) else {
                return Err(format!("Missing client animation cell {}", index));
            };
            *target = *source;
        }
        Ok(())
    }

    /// `copyFrom` in `src/content/q3/presentation/client-info.ts`.
    pub fn copy_from(&mut self, source: &ClientInfo) -> Result<(), String> {
        let animations: Vec<Option<Animation>> =
            source.animations.iter().map(|cell| Some(*cell)).collect();
        *self = source.clone();
        self.set_animations(&animations)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_info_defaults() {
        let mut info = ClientInfo::default();
        assert!(!info.info_valid);
        assert_eq!(info.animations.len(), MAX_TOTAL_ANIMATIONS as usize);
        assert_eq!(info.sounds.len(), 32);
        let cells: Vec<Option<Animation>> =
            (0..MAX_TOTAL_ANIMATIONS).map(|_| Some(info.animations[0])).collect();
        info.set_animations(&cells).unwrap();
        let mut bad = vec![None; MAX_TOTAL_ANIMATIONS as usize];
        bad[3] = None;
        assert!(info.set_animations(&bad).is_err());
        let mut other = ClientInfo::default();
        other.name = "x".to_string();
        info.copy_from(&other).unwrap();
        assert_eq!(info.name, "x");
        assert_eq!(PlayerFootsteps::Quiet.name(), "quiet");
        assert_eq!(PlayerGender::Female.name(), "female");
    }
}

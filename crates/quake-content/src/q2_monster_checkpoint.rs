// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 monster checkpoint shapes.
//! Port of `src/content/q2/foundation/monsters/checkpoint.ts`
//! (`Q2MonsterStateCheckpoint`, `Q2MonsterDamageCheckpoint`):
//! actor-reference state that captures as plain actor IDs.

/// `Q2MonsterStateCheckpoint` in
/// `src/content/q2/foundation/monsters/checkpoint.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2MonsterStateCheckpoint {
    pub flyer_next_move: String,
    pub hunting: bool,
    pub next_touch_time: f64,
    pub jump_height: f64,
    pub flyer_run: bool,
    pub unseen_time: f64,
    pub sighting_cooldown: f64,
}

/// `Q2MonsterDamageCheckpoint` state.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2MonsterDamageCheckpoint {
    pub react_to_damage_time: f64,
    pub damaged_by: Option<(u32, u32)>,
}

/// Saved sighting.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedSighting {
    pub actor: (u32, u32),
    pub time: f64,
}

/// Saved noise: sighting plus owner and origin.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedNoise {
    pub actor: (u32, u32),
    pub owner: (u32, u32),
    pub origin: [f64; 3],
    pub time: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monster_checkpoint_shapes() {
        let state = Q2MonsterStateCheckpoint {
            flyer_next_move: "run".to_string(),
            hunting: true,
            next_touch_time: 1.0,
            jump_height: 0.0,
            flyer_run: true,
            unseen_time: 0.0,
            sighting_cooldown: 0.0,
        };
        assert!(state.hunting);
        let damage = Q2MonsterDamageCheckpoint {
            react_to_damage_time: 2.0,
            damaged_by: None,
        };
        assert_eq!(damage.damaged_by, None);
        let noise = SavedNoise {
            actor: (1, 0),
            owner: (2, 0),
            origin: [1.0, 2.0, 3.0],
            time: 4.0,
        };
        assert_eq!(noise.origin[2], 3.0);
    }
}

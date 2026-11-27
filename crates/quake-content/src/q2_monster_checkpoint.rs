// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 monster checkpoint shapes.
//! Port of `src/content/q2/foundation/monsters/checkpoint.ts`
//! (`Q2MonsterStateCheckpoint`, `Q2MonsterDamageCheckpoint`,
//! `Q2MonsterPerceptionCheckpoint`, `Q2MonstersCheckpoint`):
//! actor-reference state that captures as plain actor IDs.

/// Saved actor reference (`SavedActorId`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SavedActorId {
    pub slot: i32,
    pub generation: i32,
}

/// Saved pathing (`Q2AlternateFlyState.pathing`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedPathing {
    pub first_move_point: [f64; 3],
    pub second_move_point: [f64; 3],
    pub traversal_pending: bool,
}

/// Alternate-fly state (`Q2AlternateFlyState`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedAlternateFlyState {
    pub alternate_fly: bool,
    pub fly_min_distance: f64,
    pub fly_max_distance: f64,
    pub fly_acceleration: f64,
    pub fly_speed: f64,
    pub fly_ideal_position: [f64; 3],
    pub fly_position_time: f64,
    pub fly_buzzard: bool,
    pub fly_above: bool,
    pub fly_pinned: bool,
    pub fly_thrusters: bool,
    pub fly_recovery_time: f64,
    pub fly_recovery_direction: [f64; 3],
    pub hint_path: bool,
    pub pathing: Option<SavedPathing>,
}

/// `Q2MonsterStateCheckpoint` in
/// `src/content/q2/foundation/monsters/checkpoint.ts`:
/// `MonsterState` minus `move`/`nextMove`/`soundTarget`/`oldEnemy`/
/// `moveTarget`/`commander`, which capture as move names and saved ids.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2MonsterStateCheckpoint {
    pub fly: SavedAlternateFlyState,
    pub kind: String,
    pub weapon: String,
    pub locomotion: String,
    pub has_melee: bool,
    pub has_ranged_attack: bool,
    pub has_idle: bool,
    pub has_search: bool,
    pub blind_fire: bool,
    pub good_guy: bool,
    pub target_anger: bool,
    pub ignore_shots: bool,
    pub do_not_count: bool,
    pub spawned_by: String,
    pub monster_slots: i32,
    pub monster_used: i32,
    pub brutal: bool,
    pub medic: bool,
    pub resurrecting: bool,
    pub r#move: String,
    pub next_move: Option<String>,
    pub next_frame: i32,
    pub next_move_time: f64,
    pub scale: f64,
    pub gib_health: f64,
    pub initial_power_armor_type: String,
    pub max_power_armor_power: f64,
    pub base_health: f64,
    pub health_scaling: i64,
    pub can_take_damage: bool,
    pub dead: bool,
    pub corpse: bool,
    pub gibbed: bool,
    pub stand_ground: bool,
    pub temporary_stand_ground: bool,
    pub hold_frame: bool,
    pub ducked: bool,
    pub dodging: bool,
    pub charging: bool,
    pub manual_steering: bool,
    pub combat_point: bool,
    pub attack_state: String,
    pub lefty: bool,
    pub ideal_yaw: f64,
    pub yaw_speed: f64,
    pub pause_time: f64,
    pub idle_time: f64,
    pub pain_time: f64,
    pub fire_wait: f64,
    pub duck_wait: f64,
    pub next_duck_time: f64,
    pub dodge_time: f64,
    pub attack_finished: f64,
    pub check_attack_time: f64,
    pub strafe_time: f64,
    pub had_visibility: bool,
    pub close_sight_tripped: bool,
    pub bad_move_time: f64,
    pub reached_hold_combat: bool,
    pub third_eye: bool,
    pub bump_time: f64,
    pub no_step: bool,
    pub random_change_time: f64,
    pub melee_time: f64,
    pub search_time: f64,
    pub trail_time: f64,
    pub show_hostile: i32,
    pub last_sighting: [f64; 3],
    pub saved_goal: Option<[f64; 3]>,
    pub lost_sight: bool,
    pub pursue_next: bool,
    pub pursue_temporary: bool,
    pub pursuit_last_seen: bool,
    pub blind_fire_target: [f64; 3],
    pub blind_fire_delay: f64,
    pub sound_target: Option<SavedNoise>,
    pub old_enemy: Option<SavedActorId>,
    pub move_target: Option<SavedActorId>,
    pub combat_target: String,
    pub cocked: bool,
    pub force_refire: bool,
    pub normal_height: f64,
    pub water_level: i32,
    pub water_type: i32,
    pub last_link_count: i32,
    pub air_finished: f64,
    pub environmental_damage_time: f64,
    pub jump_time: f64,
    pub flies_time: Option<f64>,
    pub commander: Option<SavedActorId>,
}

/// `Q2MonsterDamageCheckpoint` state: saved death reaction plus attack.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2MonsterDamageCheckpoint {
    pub kick: f64,
    pub damage: f64,
    pub point: [f64; 3],
    pub attacker: Option<SavedActorId>,
    pub inflictor: Option<SavedActorId>,
    pub attack: Option<crate::q2_checkpoint::SavedAttack>,
}

/// Saved sighting.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedSighting {
    pub actor: SavedActorId,
    pub time: f64,
}

/// Saved noise: sighting plus owner and origin.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedNoise {
    pub actor: SavedActorId,
    pub owner: SavedActorId,
    pub origin: [f64; 3],
    pub time: f64,
}

/// Saved noise link row (`noises`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedNoiseLink {
    pub actor: SavedActorId,
    pub primary: SavedActorId,
    pub secondary: SavedActorId,
    pub primary_record: Option<SavedNoise>,
    pub secondary_record: Option<SavedNoise>,
}

/// Saved trail row (`trails`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedTrail {
    pub actor: SavedActorId,
    pub points: Vec<SavedTrailPoint>,
}

/// Saved trail point.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedTrailPoint {
    pub origin: [f64; 3],
    pub time: f64,
    pub yaw: f64,
}

/// Saved player origin row.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedPlayerOrigin {
    pub actor: SavedActorId,
    pub origin: [f64; 3],
}

/// Saved hostile row.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedHostile {
    pub actor: SavedActorId,
    pub time: f64,
}

/// `Q2MonsterPerceptionCheckpoint`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2MonsterPerceptionCheckpoint {
    pub sight_client: Option<SavedActorId>,
    pub sight: Option<SavedSighting>,
    pub alerted: Vec<SavedAlerted>,
    pub primary: Option<SavedNoise>,
    pub secondary: Option<SavedNoise>,
    pub noises: Vec<SavedNoiseLink>,
    pub trails: Vec<SavedTrail>,
    pub player_origins: Vec<SavedPlayerOrigin>,
    pub hostile: Vec<SavedHostile>,
    pub last_frame: Option<i32>,
}

/// Saved alerted row.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedAlerted {
    pub actor: SavedActorId,
    pub sighting: SavedSighting,
}

/// One saved monster row (`Q2MonstersCheckpoint.actors`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedMonster {
    pub actor: SavedActorId,
    pub definition: String,
    pub state: Q2MonsterStateCheckpoint,
    pub pending_damage: Option<Q2MonsterDamageCheckpoint>,
}

/// `Q2MonstersCheckpoint`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2MonstersCheckpoint {
    pub version: i32,
    pub actors: Vec<SavedMonster>,
    pub perception: Q2MonsterPerceptionCheckpoint,
}

/// Monsters checkpoint version valid: only 1.
pub fn monsters_version_valid(version: i32) -> bool {
    version == 1
}

/// Save an actor option.
pub fn save_actor(actor: Option<(i32, i32)>) -> Option<SavedActorId> {
    actor.map(|(slot, generation)| SavedActorId { slot, generation })
}

/// Restore an actor reference.
pub fn restore_actor(saved: &SavedActorId) -> (i32, i32) {
    (saved.slot, saved.generation)
}

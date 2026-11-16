// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 foundation checkpoint kernels. Pure core of
//! `src/content/q2/foundation/checkpoint.ts`.

/// Foundation checkpoint version.
pub const CHECKPOINT_VERSION: i32 = 1;
/// Checkpoint links: 10 actor links.
pub const CHECKPOINT_LINKS: usize = 10;
/// Checkpoint callbacks: 8 named callbacks.
pub const CHECKPOINT_CALLBACKS: usize = 8;

/// Saved actor id.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SavedActor {
    pub slot: i32,
    pub generation: i32,
}
/// Save an actor option.
pub fn save_actor(actor: Option<(i32, i32)>) -> Option<SavedActor> {
    actor.map(|(slot, generation)| SavedActor { slot, generation })
}
/// Restore validity: non-negative slot + generation.
pub fn actor_valid(saved: &SavedActor) -> bool {
    saved.slot >= 0 && saved.generation >= 0
}
/// Checkpoint error: missing actor reference.
pub fn checkpoint_error(saved: &SavedActor) -> String {
    format!(
        "Q2 checkpoint references missing actor {}:{}",
        saved.slot, saved.generation
    )
}
/// Decode a saved actor (`restoreQ2Actor`): the host resolves the saved
/// id through `actors.resolveSaved`; a missing actor is an error.
pub fn restore_actor(
    saved: &SavedActor,
    resolve_saved: &impl Fn(&SavedActor) -> Option<(i32, i32)>,
) -> Result<(i32, i32), String> {
    resolve_saved(saved).ok_or_else(|| checkpoint_error(saved))
}
/// Counter presence rule (pure count of checkpoint counters).
pub fn counters_len(counters: usize) -> usize {
    counters
}

/// Player / character checkpoint version (`version: 1` literal).
pub const PLAYER_CHECKPOINT_VERSION: i32 = 1;

/// Saved inventory entry (`InventoryEntry`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedInventoryEntry {
    pub item: String,
    pub count: f64,
    pub capacity: f64,
}

/// Saved armor (`ArmorState`): kind tags plus points/cells.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedArmor {
    pub regular_kind: String,
    pub powered_kind: String,
    pub points: f64,
    pub cells: f64,
}

/// Saved player carry (`Q2PlayerCarry`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedPlayerCarry {
    pub health: f64,
    pub maximum_health: f64,
    pub armor: SavedArmor,
    pub inventory: Vec<SavedInventoryEntry>,
    pub weapon: Option<String>,
    pub selected_item: Option<String>,
    pub score: i32,
    pub flags: i32,
    pub power_cubes: i32,
}

/// Live player state (`Q2PlayerState`); the checkpoint swaps the
/// `chaseTarget` actor for a saved reference.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PlayerState {
    pub use_q2_weapons: bool,
    pub use_q2_inventory: bool,
    pub spawn_inventory: Vec<SavedInventoryEntry>,
    pub userinfo: String,
    pub name: String,
    pub skin: String,
    pub gender: String,
    pub fov: f64,
    pub hand: String,
    pub spectator: bool,
    pub requested_spectator: bool,
    pub connected: bool,
    pub dead: bool,
    pub gibbed: bool,
    pub noclip: bool,
    pub god: bool,
    pub notarget: bool,
    pub score: i32,
    pub ping: i32,
    pub respawn_time: f64,
    pub air_finished: f64,
    pub next_drown_time: f64,
    pub drown_damage: f64,
    pub old_water_level: i32,
    pub breather_sound: i32,
    pub pain_debounce: i32,
    pub damage_blood: f64,
    pub damage_armor: f64,
    pub damage_power_armor: f64,
    pub damage_knockback: f64,
    pub damage_from: [f64; 3],
    pub damage_blend: [f64; 3],
    pub damage_alpha: f64,
    pub bonus_alpha: f64,
    pub damage_pitch: f64,
    pub damage_roll: f64,
    pub damage_time: f64,
    pub power_armor_time: f64,
    pub fall_time: f64,
    pub fall_value: f64,
    pub help_changed: i32,
    pub game_help_changed: i32,
    pub landmark_free_fall: bool,
    pub landmark_noise_time: f64,
    pub old_velocity: [f64; 3],
    pub old_view_angles: [f64; 3],
    pub killer_yaw: f64,
    pub buttons: i32,
    pub latched_buttons: i32,
    pub weapon_thunk: bool,
    pub bob_time: f64,
    pub bob_move: f64,
    pub event: String,
    pub animation_priority: i32,
    pub animation_end: i32,
    pub animation_duck: bool,
    pub animation_run: bool,
    pub loop_sound: String,
    pub selected_item: Option<String>,
    pub jump_held: bool,
    pub show_scores: bool,
    pub show_inventory: bool,
    pub show_help: bool,
    pub chase_target: Option<(i32, i32)>,
    pub coop_respawn: Option<SavedPlayerCarry>,
    pub flood_times: Vec<f64>,
    pub flood_lock_until: f64,
    pub slot: i32,
    pub entered_at: f64,
}

/// `Q2PlayerStateCheckpoint`: `Q2PlayerState` with a saved chase target.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PlayerStateCheckpoint {
    pub state: Q2PlayerState,
    /// `chaseTarget` as a saved actor reference.
    pub chase_target: Option<SavedActor>,
}

/// Encode: capture a live player state as a checkpoint.
pub fn save_player_state(state: &Q2PlayerState) -> Q2PlayerStateCheckpoint {
    Q2PlayerStateCheckpoint {
        state: Q2PlayerState {
            chase_target: None,
            ..state.clone()
        },
        chase_target: save_actor(state.chase_target),
    }
}

/// Decode: restore a checkpoint into a live state.
pub fn restore_player_state(
    cp: &Q2PlayerStateCheckpoint,
    resolve: &impl Fn(&SavedActor) -> (i32, i32),
) -> Q2PlayerState {
    Q2PlayerState {
        chase_target: cp.chase_target.map(|s| resolve(&s)),
        ..cp.state.clone()
    }
}

/// Saved landmark carry (`Q2LandmarkCarry` with a saved player).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedLandmarkCarry {
    pub player: SavedActor,
    pub name: String,
    pub relative_origin: [f64; 3],
    pub relative_velocity: [f64; 3],
    pub relative_view_angles: [f64; 3],
}

/// `Q2PlayerIntermissionCheckpoint`: playing vs. intermission.
#[derive(Clone, Debug, PartialEq)]
pub enum IntermissionCheckpoint {
    Playing,
    Intermission {
        map: String,
        started: f64,
        exit: bool,
        landmark: Option<SavedLandmarkCarry>,
    },
}

/// `Q2PlayerRules`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PlayerRules {
    pub password: String,
    pub spectator_password: String,
    pub max_spectators: i32,
    pub cheats: bool,
    pub time_limit_minutes: i32,
    pub frag_limit: i32,
    pub map_list: Vec<String>,
    pub map_list_shuffle: bool,
    pub next_map: String,
    pub spawn_point: String,
    pub flood_messages: i32,
    pub flood_seconds: i32,
    pub flood_wait_seconds: i32,
    pub roll_speed: f64,
    pub roll_angle: f64,
    pub run_pitch: f64,
    pub run_roll: f64,
    pub bob_up: f64,
    pub bob_pitch: f64,
    pub bob_roll: f64,
    pub gun_offset: [f64; 3],
}

/// One saved player row (`Q2PlayersCheckpoint.players`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedPlayer {
    pub actor: SavedActor,
    pub state: Q2PlayerStateCheckpoint,
}

/// `Q2PlayersCheckpoint`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PlayersCheckpoint {
    pub version: i32,
    pub corpse_index: i32,
    pub death_animation: i32,
    pub pain_animation: i32,
    pub rules: Q2PlayerRules,
    pub intermission: IntermissionCheckpoint,
    pub players: Vec<SavedPlayer>,
}

/// Players checkpoint version valid: only 1.
pub fn players_version_valid(version: i32) -> bool {
    version == PLAYER_CHECKPOINT_VERSION
}

/// Capture intermission: the landmark player is saved.
pub fn save_intermission(inter: &IntermissionCheckpoint) -> IntermissionCheckpoint {
    inter.clone()
}

/// Live landmark carry (`Q2LandmarkCarry`); the checkpoint swaps the
/// `player` actor for a saved reference.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveLandmarkCarry {
    pub player: (i32, i32),
    pub name: String,
    pub relative_origin: [f64; 3],
    pub relative_velocity: [f64; 3],
    pub relative_view_angles: [f64; 3],
}

/// Live intermission (`Q2Intermission`): playing vs. intermission.
#[derive(Clone, Debug, PartialEq)]
pub enum LiveIntermission {
    Playing,
    Intermission {
        map: String,
        started: f64,
        exit: bool,
        landmark: Option<LiveLandmarkCarry>,
    },
}

/// Encode: capture a live intermission as a checkpoint (the landmark
/// player is saved as a slot/generation pair).
pub fn save_live_intermission(inter: &LiveIntermission) -> IntermissionCheckpoint {
    match inter {
        LiveIntermission::Playing => IntermissionCheckpoint::Playing,
        LiveIntermission::Intermission {
            map,
            started,
            exit,
            landmark,
        } => IntermissionCheckpoint::Intermission {
            map: map.clone(),
            started: *started,
            exit: *exit,
            landmark: landmark.as_ref().map(|carry| SavedLandmarkCarry {
                player: SavedActor {
                    slot: carry.player.0,
                    generation: carry.player.1,
                },
                name: carry.name.clone(),
                relative_origin: carry.relative_origin,
                relative_velocity: carry.relative_velocity,
                relative_view_angles: carry.relative_view_angles,
            }),
        },
    }
}

/// Decode: restore a checkpoint intermission into a live one. The
/// landmark player resolves through `restoreQ2Actor`, so a missing
/// actor is an error.
pub fn restore_live_intermission(
    cp: &IntermissionCheckpoint,
    resolve_saved: &impl Fn(&SavedActor) -> Option<(i32, i32)>,
) -> Result<LiveIntermission, String> {
    Ok(match cp {
        IntermissionCheckpoint::Playing => LiveIntermission::Playing,
        IntermissionCheckpoint::Intermission {
            map,
            started,
            exit,
            landmark,
        } => LiveIntermission::Intermission {
            map: map.clone(),
            started: *started,
            exit: *exit,
            landmark: match landmark {
                None => None,
                Some(carry) => Some(LiveLandmarkCarry {
                    player: restore_actor(&carry.player, resolve_saved)?,
                    name: carry.name.clone(),
                    relative_origin: carry.relative_origin,
                    relative_velocity: carry.relative_velocity,
                    relative_view_angles: carry.relative_view_angles,
                }),
            },
        },
    })
}

/// Restored players module state (`Q2Players.restore` result).
#[derive(Clone, Debug, PartialEq)]
pub struct RestoredPlayers {
    pub corpse_index: i32,
    pub death_animation: i32,
    pub pain_animation: i32,
    pub rules: Q2PlayerRules,
    pub intermission: LiveIntermission,
    pub players: Vec<((i32, i32), Q2PlayerState)>,
}

/// Encode: capture the live players module (`Q2Players.capture`).
/// Each live `(actor, state)` row saves its actor and chase target.
pub fn capture_players_checkpoint(
    corpse_index: i32,
    death_animation: i32,
    pain_animation: i32,
    rules: &Q2PlayerRules,
    intermission: &LiveIntermission,
    players: &[((i32, i32), Q2PlayerState)],
) -> Q2PlayersCheckpoint {
    Q2PlayersCheckpoint {
        version: PLAYER_CHECKPOINT_VERSION,
        corpse_index,
        death_animation,
        pain_animation,
        rules: rules.clone(),
        intermission: save_live_intermission(intermission),
        players: players
            .iter()
            .map(|(actor, state)| SavedPlayer {
                actor: SavedActor {
                    slot: actor.0,
                    generation: actor.1,
                },
                state: save_player_state(state),
            })
            .collect(),
    }
}

/// Decode: restore a players checkpoint (`Q2Players.restore`). The
/// landmark player and each player actor resolve through
/// `restoreQ2Actor`; a player whose actor has no live source entity
/// (`game.entity(owner.id) === null`) is an error. Chase targets are
/// plain saved references (`actors.referenceSaved`).
pub fn restore_players_checkpoint(
    cp: &Q2PlayersCheckpoint,
    resolve_saved: &impl Fn(&SavedActor) -> Option<(i32, i32)>,
    reference_saved: &impl Fn(&SavedActor) -> (i32, i32),
    has_source_wrapper: &impl Fn(&(i32, i32)) -> bool,
) -> Result<RestoredPlayers, String> {
    let intermission = restore_live_intermission(&cp.intermission, resolve_saved)?;
    let mut players: Vec<((i32, i32), Q2PlayerState)> = Vec::new();
    for entry in &cp.players {
        let owner = restore_actor(&entry.actor, resolve_saved)?;
        if !has_source_wrapper(&owner) {
            return Err(
                "Q2 player checkpoint references missing source wrapper".to_string(),
            );
        }
        players.push((owner, restore_player_state(&entry.state, reference_saved)));
    }
    Ok(RestoredPlayers {
        corpse_index: cp.corpse_index,
        death_animation: cp.death_animation,
        pain_animation: cp.pain_animation,
        rules: cp.rules.clone(),
        intermission,
        players,
    })
}

/// Character entity pick (`Q2Entity` subset in `Q2CharacterCheckpoint`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedCharacterEntity {
    pub model: String,
    pub model2: String,
    pub model3: String,
    pub model4: String,
    pub skin: i32,
    pub frame: i32,
    pub old_frame: i32,
    pub scale: f64,
    pub effects: i32,
    pub render_flags: i32,
    pub flags: i32,
    pub server_flags: i32,
    pub view_height: f64,
    pub max_health: f64,
    pub sound: String,
    pub visible: bool,
}

/// Live attack provenance (`AttackProvenance`); the checkpoint saves
/// attacker, inflictor, and originating projectile as actor ids.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveAttack {
    pub sequence: i64,
    pub time: f64,
    pub attacker: Option<(i32, i32)>,
    pub inflictor: Option<(i32, i32)>,
    pub originating_projectile: Option<(i32, i32)>,
    pub weapon: Option<String>,
    pub weapon_provider: String,
    pub damage_powerup_owner: Option<String>,
    pub combat_provider: String,
    pub inventory_provider: String,
    pub movement_provider: String,
    pub cause_kind: String,
    pub means_of_death: i32,
    pub damage_flags: i32,
}

/// `Q2AttackCheckpoint`.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedAttack {
    pub sequence: i64,
    pub time: f64,
    pub attacker: Option<SavedActor>,
    pub inflictor: Option<SavedActor>,
    pub originating_projectile: Option<SavedActor>,
    pub weapon: Option<String>,
    pub weapon_provider: String,
    pub damage_powerup_owner: Option<String>,
    pub combat_provider: String,
    pub inventory_provider: String,
    pub movement_provider: String,
    pub cause_kind: String,
    pub means_of_death: i32,
    pub damage_flags: i32,
}

/// Encode an attack (`saveQ2Attack`).
pub fn save_attack(attack: &LiveAttack) -> SavedAttack {
    SavedAttack {
        sequence: attack.sequence,
        time: attack.time,
        attacker: save_actor(attack.attacker),
        inflictor: save_actor(attack.inflictor),
        originating_projectile: save_actor(attack.originating_projectile),
        weapon: attack.weapon.clone(),
        weapon_provider: attack.weapon_provider.clone(),
        damage_powerup_owner: attack.damage_powerup_owner.clone(),
        combat_provider: attack.combat_provider.clone(),
        inventory_provider: attack.inventory_provider.clone(),
        movement_provider: attack.movement_provider.clone(),
        cause_kind: attack.cause_kind.clone(),
        means_of_death: attack.means_of_death,
        damage_flags: attack.damage_flags,
    }
}

/// Decode an attack (`restoreQ2Attack`).
pub fn restore_attack(
    cp: &SavedAttack,
    resolve: &impl Fn(&SavedActor) -> (i32, i32),
) -> LiveAttack {
    LiveAttack {
        sequence: cp.sequence,
        time: cp.time,
        attacker: cp.attacker.map(|s| resolve(&s)),
        inflictor: cp.inflictor.map(|s| resolve(&s)),
        originating_projectile: cp.originating_projectile.map(|s| resolve(&s)),
        weapon: cp.weapon.clone(),
        weapon_provider: cp.weapon_provider.clone(),
        damage_powerup_owner: cp.damage_powerup_owner.clone(),
        combat_provider: cp.combat_provider.clone(),
        inventory_provider: cp.inventory_provider.clone(),
        movement_provider: cp.movement_provider.clone(),
        cause_kind: cp.cause_kind.clone(),
        means_of_death: cp.means_of_death,
        damage_flags: cp.damage_flags,
    }
}

/// `Q2CharacterCheckpoint`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2CharacterCheckpoint {
    pub version: i32,
    pub pain_index: i32,
    pub death_index: i32,
    pub state: Q2PlayerStateCheckpoint,
    pub rules: Q2PlayerRules,
    pub entity: SavedCharacterEntity,
    pub last_attack: Option<SavedAttack>,
}

/// Character checkpoint version valid: only 1.
pub fn character_version_valid(version: i32) -> bool {
    version == PLAYER_CHECKPOINT_VERSION
}

/// Restored character actor state (`Q2CharacterActor.restore` result).
#[derive(Clone, Debug, PartialEq)]
pub struct RestoredCharacter {
    pub pain_index: i32,
    pub death_index: i32,
    pub state: Q2PlayerState,
    pub rules: Q2PlayerRules,
    pub entity: SavedCharacterEntity,
    pub last_attack: Option<LiveAttack>,
}

/// Encode: capture a live character (`Q2CharacterActor.capture`). The
/// entity pick, player state, rules, and last attack are cloned; the
/// chase target and attack actors are saved as actor references.
pub fn capture_character_checkpoint(
    pain_index: i32,
    death_index: i32,
    state: &Q2PlayerState,
    rules: &Q2PlayerRules,
    entity: &SavedCharacterEntity,
    last_attack: Option<&LiveAttack>,
) -> Q2CharacterCheckpoint {
    Q2CharacterCheckpoint {
        version: PLAYER_CHECKPOINT_VERSION,
        pain_index,
        death_index,
        state: save_player_state(state),
        rules: rules.clone(),
        entity: entity.clone(),
        last_attack: last_attack.map(save_attack),
    }
}

/// Decode: restore a character checkpoint (`Q2CharacterActor.restore`).
/// The caller-supplied actor resolver restores the chase target and
/// the last-attack actors; all other values are cloned as saved.
pub fn restore_character_checkpoint(
    cp: &Q2CharacterCheckpoint,
    resolve: &impl Fn(&SavedActor) -> (i32, i32),
) -> RestoredCharacter {
    RestoredCharacter {
        pain_index: cp.pain_index,
        death_index: cp.death_index,
        state: restore_player_state(&cp.state, resolve),
        rules: cp.rules.clone(),
        entity: cp.entity.clone(),
        last_attack: cp
            .last_attack
            .as_ref()
            .map(|attack| restore_attack(attack, resolve)),
    }
}

// ---------------------------------------------------------------------------
// Q2EntityCheckpoint / Q2FoundationCheckpoint (`foundation/checkpoint.ts`).
// Capture/restore round-trips over plain data; the host owns the live
// entity table and resolves saved actors via `restoreQ2Actor`.
// ---------------------------------------------------------------------------

/// `Q2Entity` value fields (omit actor/spawn/flare/links/callbacks/etc).
/// Matches `Omit<Q2Entity, "flare"|"actor"|"spawn"|...|"blocked">` in
/// `foundation/checkpoint.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2EntityValues {
    pub classname: String,
    pub target: String,
    pub targetname: String,
    pub killtarget: String,
    pub combat_target: String,
    pub death_target: String,
    pub health_target: String,
    pub item_target: String,
    pub message: String,
    pub model: String,
    pub model2: String,
    pub model3: String,
    pub model4: String,
    pub spawnflags: i32,
    pub delay: f64,
    pub wait: f64,
    pub speed: f64,
    pub accel: f64,
    pub decel: f64,
    pub damage: f64,
    pub damage_radius: f64,
    pub radius_damage: f64,
    pub count: i32,
    pub max_health: f64,
    pub view_height: f64,
    pub frame: i32,
    pub old_frame: i32,
    pub scale: f64,
    pub alpha: f64,
    pub skin: i32,
    pub effects: i32,
    pub render_flags: i32,
    pub flags: i32,
    pub server_flags: i32,
    pub light_level: f64,
    pub power_cubes: i32,
    pub timestamp: f64,
    pub noise: String,
    pub sound: String,
    pub volume: f64,
    pub attenuation: f64,
    pub random: f64,
    pub map: String,
    pub style: i32,
    pub transition_started: bool,
    pub item_dropped: bool,
    pub clip_mask: i32,
    pub projectile: bool,
    pub dodgeable: bool,
    pub laser_immune: bool,
    pub damageable_target: bool,
    pub visible: bool,
    pub solid: String,
    pub motion: String,
    pub gravity: f64,
    pub gravity_vector: [f64; 3],
    pub angular_velocity: [f64; 3],
    pub movedir: [f64; 3],
    pub pos1: [f64; 3],
    pub pos2: [f64; 3],
    pub next_think: Option<f64>,
}

impl Default for Q2EntityValues {
    fn default() -> Self {
        Self {
            classname: String::new(),
            target: String::new(),
            targetname: String::new(),
            killtarget: String::new(),
            combat_target: String::new(),
            death_target: String::new(),
            health_target: String::new(),
            item_target: String::new(),
            message: String::new(),
            model: String::new(),
            model2: String::new(),
            model3: String::new(),
            model4: String::new(),
            spawnflags: 0,
            delay: 0.0,
            wait: 0.0,
            speed: 0.0,
            accel: 0.0,
            decel: 0.0,
            damage: 0.0,
            damage_radius: 0.0,
            radius_damage: 0.0,
            count: 0,
            max_health: 0.0,
            view_height: 0.0,
            frame: 0,
            old_frame: -1,
            scale: 1.0,
            alpha: 1.0,
            skin: 0,
            effects: 0,
            render_flags: 0,
            flags: 0,
            server_flags: 0,
            light_level: 128.0,
            power_cubes: 0,
            timestamp: 0.0,
            noise: String::new(),
            sound: String::new(),
            volume: 0.0,
            attenuation: 0.0,
            random: 0.0,
            map: String::new(),
            style: 0,
            transition_started: false,
            item_dropped: false,
            clip_mask: 0x6000003,
            projectile: false,
            dodgeable: false,
            laser_immune: false,
            damageable_target: false,
            visible: true,
            solid: "none".to_string(),
            motion: "stationary".to_string(),
            gravity: 1.0,
            gravity_vector: [0.0, 0.0, -1.0],
            angular_velocity: [0.0, 0.0, 0.0],
            movedir: [0.0, 0.0, 0.0],
            pos1: [0.0, 0.0, 0.0],
            pos2: [0.0, 0.0, 0.0],
            next_think: None,
        }
    }
}

/// Saved actor links (`Q2EntityCheckpoint.links`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2EntityLinks {
    pub activator: Option<SavedActor>,
    pub enemy: Option<SavedActor>,
    pub owner: Option<SavedActor>,
    pub goal: Option<SavedActor>,
    pub team_master: Option<SavedActor>,
    pub team_chain: Option<SavedActor>,
    pub chain: Option<SavedActor>,
    pub beam: Option<SavedActor>,
    pub beam2: Option<SavedActor>,
    pub proboscus: Option<SavedActor>,
}

/// Named callbacks (`Q2EntityCheckpoint.callbacks`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2EntityCallbacks {
    pub think: Option<String>,
    pub prethink: Option<String>,
    pub postthink: Option<String>,
    pub use_: Option<String>,
    pub touch: Option<String>,
    pub pain: Option<String>,
    pub die: Option<String>,
    pub blocked: Option<String>,
}

impl Default for Q2EntityCallbacks {
    fn default() -> Self {
        Self {
            think: None,
            prethink: None,
            postthink: None,
            use_: None,
            touch: None,
            pain: None,
            die: None,
            blocked: None,
        }
    }
}

/// Spawn capture (`Q2EntityCheckpoint.spawn`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2EntitySpawn {
    pub classname: String,
    pub ordinal: i32,
    pub values: Vec<(String, String)>,
}

/// `Q2EntityCheckpoint` (`foundation/checkpoint.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2EntityCheckpoint {
    pub actor: SavedActor,
    pub source_slot: Option<i32>,
    pub spawn: Q2EntitySpawn,
    pub values: Q2EntityValues,
    pub links: Q2EntityLinks,
    pub last_attack: Option<SavedAttack>,
    pub callbacks: Q2EntityCallbacks,
}

/// `Q2FoundationCheckpoint` (`foundation/checkpoint.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2FoundationCheckpoint {
    pub version: i32,
    pub next_source_slot: i32,
    pub sequence: i64,
    pub freed_slots: Vec<(i32, f64)>,
    pub counters: Vec<(String, i64)>,
    pub entities: Vec<Q2EntityCheckpoint>,
}

/// Foundation checkpoint version valid: only 1.
pub fn foundation_version_valid(version: i32) -> bool {
    version == 1
}

/// Capture an entity checkpoint. The host supplies the live value/link/callback
/// snapshots; this is the pure clone the save path stores.
pub fn capture_entity_checkpoint(
    actor: SavedActor,
    source_slot: Option<i32>,
    spawn: Q2EntitySpawn,
    values: Q2EntityValues,
    links: Q2EntityLinks,
    last_attack: Option<SavedAttack>,
    callbacks: Q2EntityCallbacks,
) -> Q2EntityCheckpoint {
    Q2EntityCheckpoint {
        actor,
        source_slot,
        spawn,
        values,
        links,
        last_attack,
        callbacks,
    }
}

/// Resolve a saved actor for restore (host seam). Pure lookup mirrors
/// `restoreQ2Actor`: missing actor yields `None` so the caller can raise
/// `Q2 checkpoint references missing actor {slot}:{generation}`.
pub fn restore_entity_actor(
    checkpoint: &Q2EntityCheckpoint,
    resolve: &impl Fn(&SavedActor) -> Option<(i32, i32)>,
) -> Option<(i32, i32)> {
    resolve(&checkpoint.actor)
}

#[cfg(test)]
mod q2_checkpoint_tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(CHECKPOINT_VERSION, 1);
        assert_eq!(CHECKPOINT_LINKS, 10);
        assert_eq!(CHECKPOINT_CALLBACKS, 8);
    }

    #[test]
    fn actors() {
        assert_eq!(save_actor(None), None);
        assert_eq!(
            save_actor(Some((3, 2))),
            Some(SavedActor {
                slot: 3,
                generation: 2
            })
        );
        assert!(actor_valid(&SavedActor {
            slot: 0,
            generation: 0
        }));
        assert!(!actor_valid(&SavedActor {
            slot: -1,
            generation: 0
        }));
        assert_eq!(
            checkpoint_error(&SavedActor {
                slot: 3,
                generation: 2
            }),
            "Q2 checkpoint references missing actor 3:2"
        );
        assert_eq!(counters_len(4), 4);
    }

    fn sample_state() -> Q2PlayerState {
        Q2PlayerState {
            use_q2_weapons: true,
            use_q2_inventory: true,
            spawn_inventory: vec![SavedInventoryEntry {
                item: "q2:weapon_blaster".to_string(),
                count: 1.0,
                capacity: 1.0,
            }],
            userinfo: "name\\Tester".to_string(),
            name: "Tester".to_string(),
            skin: "male/grunt".to_string(),
            gender: "male".to_string(),
            fov: 90.0,
            hand: "right".to_string(),
            spectator: false,
            requested_spectator: false,
            connected: true,
            dead: false,
            gibbed: false,
            noclip: false,
            god: false,
            notarget: false,
            score: 7,
            ping: 12,
            respawn_time: 0.0,
            air_finished: 12.0,
            next_drown_time: 0.0,
            drown_damage: 2.0,
            old_water_level: 0,
            breather_sound: 0,
            pain_debounce: 0,
            damage_blood: 5.0,
            damage_armor: 0.0,
            damage_power_armor: 0.0,
            damage_knockback: 30.0,
            damage_from: [1.0, 2.0, 3.0],
            damage_blend: [0.0, 0.0, 0.0],
            damage_alpha: 0.0,
            bonus_alpha: 0.0,
            damage_pitch: 0.0,
            damage_roll: 0.0,
            damage_time: 0.0,
            power_armor_time: 0.0,
            fall_time: 0.0,
            fall_value: 0.0,
            help_changed: 0,
            game_help_changed: 0,
            landmark_free_fall: false,
            landmark_noise_time: 0.0,
            old_velocity: [0.0, 0.0, 0.0],
            old_view_angles: [0.0, 0.0, 0.0],
            killer_yaw: 0.0,
            buttons: 0,
            latched_buttons: 0,
            weapon_thunk: false,
            bob_time: 0.0,
            bob_move: 0.0,
            event: String::new(),
            animation_priority: 0,
            animation_end: 39,
            animation_duck: false,
            animation_run: false,
            loop_sound: String::new(),
            selected_item: Some("q2:weapon_blaster".to_string()),
            jump_held: false,
            show_scores: false,
            show_inventory: false,
            show_help: false,
            chase_target: Some((4, 1)),
            coop_respawn: None,
            flood_times: vec![1.0, 2.0],
            flood_lock_until: 0.0,
            slot: 0,
            entered_at: 5.0,
        }
    }

    fn sample_rules() -> Q2PlayerRules {
        Q2PlayerRules {
            password: String::new(),
            spectator_password: String::new(),
            max_spectators: 4,
            cheats: false,
            time_limit_minutes: 0,
            frag_limit: 0,
            map_list: vec!["b1".to_string()],
            map_list_shuffle: false,
            next_map: String::new(),
            spawn_point: String::new(),
            flood_messages: 4,
            flood_seconds: 4,
            flood_wait_seconds: 10,
            roll_speed: 200.0,
            roll_angle: 2.0,
            run_pitch: 0.002,
            run_roll: 0.005,
            bob_up: 0.005,
            bob_pitch: 0.002,
            bob_roll: 0.002,
            gun_offset: [0.0, 0.0, 0.0],
        }
    }

    #[test]
    fn player_state_round_trip() {
        let live = sample_state();
        let cp = save_player_state(&live);
        assert_eq!(cp.chase_target, Some(SavedActor { slot: 4, generation: 1 }));
        let restored = restore_player_state(&cp, &|s: &SavedActor| (s.slot, s.generation));
        assert_eq!(restored, live);
        // Null chase target round-trips as null.
        let mut no_target = sample_state();
        no_target.chase_target = None;
        let cp2 = save_player_state(&no_target);
        assert_eq!(cp2.chase_target, None);
        let restored2 = restore_player_state(&cp2, &|s: &SavedActor| (s.slot, s.generation));
        assert_eq!(restored2, no_target);
    }

    #[test]
    fn players_checkpoint_round_trip() {
        assert!(players_version_valid(1));
        assert!(!players_version_valid(2));
        assert!(character_version_valid(1));
        let cp = Q2PlayersCheckpoint {
            version: 1,
            corpse_index: 2,
            death_animation: 1,
            pain_animation: 0,
            rules: sample_rules(),
            intermission: IntermissionCheckpoint::Intermission {
                map: "b1".to_string(),
                started: 3.0,
                exit: true,
                landmark: Some(SavedLandmarkCarry {
                    player: SavedActor { slot: 0, generation: 0 },
                    name: "lm1".to_string(),
                    relative_origin: [1.0, 0.0, 0.0],
                    relative_velocity: [0.0, 0.0, 0.0],
                    relative_view_angles: [0.0, 0.0, 0.0],
                }),
            },
            players: vec![SavedPlayer {
                actor: SavedActor { slot: 0, generation: 0 },
                state: save_player_state(&sample_state()),
            }],
        };
        assert_eq!(cp.players.len(), 1);
        assert_eq!(cp.corpse_index, 2);
        assert_eq!(save_intermission(&IntermissionCheckpoint::Playing), IntermissionCheckpoint::Playing);
        match &cp.intermission {
            IntermissionCheckpoint::Intermission { map, .. } => assert_eq!(map, "b1"),
            _ => panic!("intermission"),
        }
    }

    #[test]
    fn attack_round_trip() {
        let live = LiveAttack {
            sequence: 9,
            time: 2.5,
            attacker: Some((1, 0)),
            inflictor: None,
            originating_projectile: Some((7, 2)),
            weapon: Some("q2:weapon_railgun".to_string()),
            weapon_provider: "base".to_string(),
            damage_powerup_owner: None,
            combat_provider: "base".to_string(),
            inventory_provider: "base".to_string(),
            movement_provider: "base".to_string(),
            cause_kind: "q2".to_string(),
            means_of_death: 12,
            damage_flags: 0,
        };
        let cp = save_attack(&live);
        assert_eq!(cp.attacker, Some(SavedActor { slot: 1, generation: 0 }));
        assert_eq!(cp.inflictor, None);
        let restored = restore_attack(&cp, &|s: &SavedActor| (s.slot, s.generation));
        assert_eq!(restored, live);
    }

    #[test]
    fn character_checkpoint_shapes() {
        let cp = Q2CharacterCheckpoint {
            version: 1,
            pain_index: 0,
            death_index: 0,
            state: save_player_state(&sample_state()),
            rules: sample_rules(),
            entity: SavedCharacterEntity {
                model: "players/male/tris.md2".to_string(),
                model2: String::new(),
                model3: String::new(),
                model4: String::new(),
                skin: 0,
                frame: 0,
                old_frame: 0,
                scale: 1.0,
                effects: 0,
                render_flags: 0,
                flags: 0,
                server_flags: 0,
                view_height: 22.0,
                max_health: 100.0,
                sound: String::new(),
                visible: true,
            },
            last_attack: None,
        };
        assert_eq!(cp.version, 1);
        assert_eq!(cp.entity.view_height, 22.0);
        assert_eq!(cp.last_attack, None);
    }

    #[test]
    fn entity_foundation_round_trip() {
        assert!(foundation_version_valid(1));
        assert!(!foundation_version_valid(2));
        let mut vals = Q2EntityValues::default();
        vals.classname = "monster_berserk".to_string();
        vals.model = "models/monsters/berserk/tris.md2".to_string();
        vals.frame = 42;
        vals.max_health = 240.0;
        vals.view_height = 22.0;
        let links = Q2EntityLinks {
            activator: Some(SavedActor { slot: 1, generation: 0 }),
            enemy: Some(SavedActor { slot: 2, generation: 1 }),
            owner: None,
            goal: None,
            team_master: None,
            team_chain: None,
            chain: None,
            beam: None,
            beam2: None,
            proboscus: None,
        };
        let callbacks = Q2EntityCallbacks {
            think: Some("berserk_stand".to_string()),
            pain: Some("berserk_pain".to_string()),
            die: Some("berserk_die".to_string()),
            ..Default::default()
        };
        let cp = capture_entity_checkpoint(
            SavedActor { slot: 5, generation: 0 },
            Some(12),
            Q2EntitySpawn {
                classname: "monster_berserk".to_string(),
                ordinal: 3,
                values: vec![("spawnflags".to_string(), "0".to_string())],
            },
            vals.clone(),
            links.clone(),
            None,
            callbacks.clone(),
        );
        assert_eq!(cp.actor, SavedActor { slot: 5, generation: 0 });
        assert_eq!(cp.source_slot, Some(12));
        assert_eq!(cp.spawn.ordinal, 3);
        assert_eq!(cp.values.frame, 42);
        assert_eq!(cp.links.enemy, Some(SavedActor { slot: 2, generation: 1 }));
        assert_eq!(cp.callbacks.think, Some("berserk_stand".to_string()));
        // restore resolves the saved actor
        let resolved = restore_entity_actor(&cp, &|s| Some((s.slot, s.generation)));
        assert_eq!(resolved, Some((5, 0)));
        let missing = restore_entity_actor(&cp, &|_| None::<(i32, i32)>);
        assert_eq!(missing, None);
        // Foundation aggregates the entity
        let foundation = Q2FoundationCheckpoint {
            version: 1,
            next_source_slot: 99,
            sequence: 7,
            freed_slots: vec![(3, 1.5)],
            counters: vec![("monsters".to_string(), 5)],
            entities: vec![cp.clone()],
        };
        assert_eq!(foundation.entities.len(), 1);
        assert_eq!(foundation.next_source_slot, 99);
        assert_eq!(foundation.counters[0].0, "monsters");
    }
}
